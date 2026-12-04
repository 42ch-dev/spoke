import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";

import type {
  ExtractRequest,
  CheckRequest,
  ConnectInvokeRequest,
  HostCapabilityManifest,
  HydrationHandle,
  KnowledgeAdoptRequest,
  KnowledgeEntry,
  KnowledgeHydrateRequest,
  KnowledgeViewRequest,
  Principal,
  Scope,
  UpsertRequest,
} from "@42ch/spoke-schemas";
import {
  orchestrateCheck,
  orchestrateUpsert,
  SpokeRejectCode,
  spokeOk,
  type BaselinePorts,
} from "@42ch/spoke-operations";
import { asBaselineOnly, ToyWorldAdapter } from "@42ch/spoke-fixture-toy-world";
import {
  connectRemoteAdapter,
  connectResponder,
  loopbackTransportPair,
  RemoteAdapter,
  type EnvelopeBytes,
  type Transport,
} from "@42ch/spoke-connect/remote";

import { isValidSuccessPayload } from "../../src/remote/payload.js";
import { getPublicKeyEd25519 } from "../../src/crypto.js";
import { issueCapabilityToken } from "../../src/core/capability-token.js";
import { signHelloEd25519 } from "../../src/core/hello.js";
import { authenticateSession } from "../../src/core/envelope-auth.js";
import { generateNonce } from "../../src/core/nonce.js";
import { schemaConformantManifest } from "../fixtures/golden.js";
import { CAPABILITY_KE_EXTRACTION } from "../../src/core/dispatch.js";
import { MAX_SEQUENCE } from "../../src/core/sequence.js";
import { decodeJsonMessage, encodeJsonMessage } from "../../src/framing.js";
import { derivePeerIdFromEd25519Pubkey } from "../../src/identity.js";
import { __resetAcceptedServerHellosForTest } from "../../src/remote/remote-adapter.js";
import { startLoopbackHost, type LoopbackHost } from "./loopback-host.js";

function seed(base: number): Uint8Array {
  return Uint8Array.from({ length: 32 }, (_, i) => base + i);
}

function clientManifest(): HostCapabilityManifest {
  return {
    ...schemaConformantManifest(),
    host_id: "test-client",
    capabilities: ["spoke-baseline", "spoke-knowledge"],
  };
}

function freshEntry(entryId: string, canonicalName: string): KnowledgeEntry {
  return {
    schema_version: 1,
    entry_id: entryId,
    entry_type: "character",
    canonical_name: canonicalName,
    status: "provisional",
    body: { summary: `Upserted over the loopback: ${entryId}` },
    extensions: {},
  };
}

async function dial(
  hostAdapter: ToyWorldAdapter,
  options: {
    allowlist?: readonly string[];
    clientManifest?: HostCapabilityManifest;
    invokeTimeoutMs?: number;
    hostDelay?: (request: { sequence: number }) => number;
    hostAllowlist?: readonly string[];
    hostManifest?: HostCapabilityManifest;
    hostResponseOverride?: (request: ConnectInvokeRequest) => unknown;
    opCapabilityRequirements?: Record<string, string>;
    attachToken?: boolean;
    clientTransport?: (clientEnd: Transport) => Transport;
  } = {},
): Promise<{
  client: RemoteAdapter;
  host: LoopbackHost;
  pair: ReturnType<typeof loopbackTransportPair>;
  peerIdHost: string;
  peerIdClient: string;
}> {
  const seedHost = seed(0xa0);
  const seedClient = seed(0x10);
  const pubkeyHost = getPublicKeyEd25519(seedHost);
  const pubkeyClient = getPublicKeyEd25519(seedClient);
  const peerIdHost = derivePeerIdFromEd25519Pubkey(pubkeyHost);
  const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);

  const pair = loopbackTransportPair();
  const host = await startLoopbackHost({
    transport: pair.server,
    seed: seedHost,
    clientPubkey: pubkeyClient,
    allowlist: options.hostAllowlist ?? [peerIdClient],
    adapter: hostAdapter,
    hostManifest: options.hostManifest,
    delay: options.hostDelay,
    responseOverride: options.hostResponseOverride,
    opCapabilityRequirements: options.opCapabilityRequirements,
  });
  const capabilityToken =
    options.attachToken === true
      ? await issueCapabilityToken(seedClient, {
          iss: peerIdClient,
          sub: peerIdClient,
          aud: peerIdHost,
          capabilities: ["spoke-baseline"],
          exp: Math.floor(Date.now() / 1000) + 3600,
        })
      : undefined;
  const client = await connectRemoteAdapter({
    transport: options.clientTransport?.(pair.client) ?? pair.client,
    localIdentity: { seed: seedClient },
    localManifest: options.clientManifest ?? clientManifest(),
    remotePubkey: pubkeyHost,
    allowlist: options.allowlist ?? [peerIdHost],
    invokeTimeoutMs: options.invokeTimeoutMs,
    capabilityToken,
  });
  return { client, host, pair, peerIdHost, peerIdClient };
}

function decodeWire(bytes: EnvelopeBytes): Record<string, unknown> {
  return decodeJsonMessage(bytes) as Record<string, unknown>;
}

function encodeWire(doc: unknown): EnvelopeBytes {
  return new TextEncoder().encode(encodeJsonMessage(doc));
}

function tamperOutboundRequests(
  clientEnd: Transport,
  mutate: (doc: Record<string, unknown>) => Record<string, unknown>,
): Transport {
  return {
    send: async (envelope) => {
      const doc = decodeWire(envelope);
      if ("op" in doc) {
        await clientEnd.send(encodeWire(mutate(doc)));
        return;
      }
      await clientEnd.send(envelope);
    },
    recv: () => clientEnd.recv(),
    close: () => clientEnd.close?.(),
  };
}

function tamperInboundResponses(
  clientEnd: Transport,
  mutate: (doc: Record<string, unknown>) => Record<string, unknown>,
): Transport {
  return {
    send: (envelope) => clientEnd.send(envelope),
    recv: async () => {
      const bytes = await clientEnd.recv();
      const doc = decodeWire(bytes);
      if ("request_id" in doc && ("payload" in doc || "error" in doc)) {
        return encodeWire(mutate(doc));
      }
      return bytes;
    },
    close: () => clientEnd.close?.(),
  };
}

describe("RemoteAdapter loopback interop", () => {
  it(
    "encapsulates connect verification and is a drop-in async BaselinePorts for orchestrateUpsert",
    async () => {
      const hostAdapter = new ToyWorldAdapter();
      const localAdapter = new ToyWorldAdapter();
      const { client, host, peerIdHost } = await dial(hostAdapter);
      try {
        const ports: BaselinePorts = client;
        expect(ports).toBe(client);
        const runtime = client as unknown as Record<string, unknown>;
        for (const hidden of [
          "allocateOutboundSequence",
          "acceptInboundSequence",
          "generateNonce",
          "signHelloEd25519",
          "verifyHelloEd25519",
          "checkResponseCorrelation",
          "isAllowlisted",
          "correlationFromRequest",
          // Envelope-auth helpers are module-internal imports (contract §9):
          // absent from the instance at runtime, exactly like the
          // session-core helpers above.
          "authenticateSession",
          "verifySessionAuth",
          "authenticateInvokeRequest",
          "verifyInvokeRequestAuth",
          "authenticateInvokeResponse",
          "verifyInvokeResponseAuth",
          "beginHandshake",
          "sendEnvelope",
          "recvEnvelope",
          "establish",
          "closeSession",
          "stateInternal",
          "session",
          "remoteManifestInternal",
          "receiveLoopRunning",
          "pending",
          "transport",
          "invokeTimeoutMs",
          "capabilityToken",
          "failAllPending",
          "runReceiveLoop",
          "receiveLoop",
          "invokeOp",
          "invokeMapped",
        ]) {
          expect(runtime[hidden], `verification helper ${hidden} must not leak`).toBeUndefined();
        }

        expect(host.stats.hellosVerified).toBe(1);
        expect(client.sessionId).toBe(host.sessionId);
        expect(client.remotePeerId).toBe(peerIdHost);
        expect(client.state).toBe("Established");
        expect(client.remoteManifest.host_id).toBe("test-host");

        const candidate = freshEntry("kb_tw_remote_cartographer", "Remote Cartographer");
        const request: UpsertRequest = { knowledge_entries: [candidate] };
        const localUpsert = await orchestrateUpsert(localAdapter, request);
        const remoteUpsert = await orchestrateUpsert(client, request);
        expect(remoteUpsert).toEqual(localUpsert);
        expect(remoteUpsert).toEqual({
          ok: true,
          value: { knowledge_entries: [candidate] },
        });
        expect(hostAdapter.store.entries.has("kb_tw_remote_cartographer")).toBe(true);

        const localConflict = await orchestrateUpsert(localAdapter, request);
        const remoteConflict = await orchestrateUpsert(client, request);
        expect(remoteConflict.ok).toBe(false);
        expect(remoteConflict).toEqual(localConflict);

        const checkRequest: CheckRequest = {
          scope: { scope_id: "toy-scope-001" },
        };
        const checker = () => ({ ok: true as const, value: [] as never[] });
        const localCheck = await orchestrateCheck(localAdapter, checkRequest, checker);
        const remoteCheck = await orchestrateCheck(client, checkRequest, checker);
        expect(remoteCheck).toEqual(localCheck);
        expect(remoteCheck.ok).toBe(true);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "rejects a forged Established state — verification-gating fields are ECMAScript #private (Greptile #2)",
    async () => {
      const pair = loopbackTransportPair();
      const adapter = new RemoteAdapter(
        pair.client,
        seed(0x10),
        getPublicKeyEd25519(seed(0xa0)),
        100,
      );
      const raw = adapter as unknown as Record<string, unknown>;
      raw.stateInternal = "Established";
      raw.session = {
        session_id: "forged-session",
        initiator_peer_id: "forged-initiator",
        responder_peer_id: "forged-responder",
        negotiated_capabilities: ["spoke-baseline"],
      };
      raw.remoteManifestInternal = {
        ...schemaConformantManifest(),
        host_id: "forged-host",
      };
      raw.receiveLoopRunning = true;
      raw.pending = new Map();

      expect(adapter.state).toBe("Disconnected");
      const result = await adapter.getKnowledgeEntry("kb_tw_mira");
      expect(result).toEqual({
        ok: false,
        code: SpokeRejectCode.INTERNAL_ERROR,
        message: expect.stringContaining("connect session is not established"),
        details: { kind: "session_closed" },
      });
    },
    15000,
  );

  it(
    "does not leak an unhandled rejection when Transport.close() rejects (Greptile #3)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const unhandled: unknown[] = [];
      const onUnhandled = (reason: unknown): void => {
        unhandled.push(reason);
      };
      process.on("unhandledRejection", onUnhandled);
      let host: LoopbackHost | undefined;
      try {
        const pair = loopbackTransportPair();
        const rejectingClose: Transport = {
          send: (envelope) => pair.client.send(envelope),
          recv: () => pair.client.recv(),
          close: () => Promise.reject(new Error("close boom")),
        };
        host = await startLoopbackHost({
          transport: pair.server,
          seed: seed(0xa0),
          clientPubkey: getPublicKeyEd25519(seed(0x10)),
          allowlist: [
            derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0x10))),
          ],
          adapter: hostAdapter,
        });
        const client = await connectRemoteAdapter({
          transport: rejectingClose,
          localIdentity: { seed: seed(0x10) },
          localManifest: clientManifest(),
          remotePubkey: getPublicKeyEd25519(seed(0xa0)),
          allowlist: [
            derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0xa0))),
          ],
        });
        expect(client.state).toBe("Established");

        client.close();
        await new Promise((resolve) => setTimeout(resolve, 25));
        expect(unhandled, "close() rejection must be handled").toEqual([]);
        expect(client.state).toBe("Closed");
      } finally {
        process.off("unhandledRejection", onUnhandled);
        host?.close();
      }
    },
    15000,
  );

  it(
    "does not leak an unhandled rejection when Transport.close() returns a rejecting non-native thenable (Greptile #4)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const unhandled: unknown[] = [];
      const onUnhandled = (reason: unknown): void => {
        unhandled.push(reason);
      };
      process.on("unhandledRejection", onUnhandled);
      let host: LoopbackHost | undefined;
      try {
        const pair = loopbackTransportPair();
        const rejectingThenableClose = (): unknown => {
          const inner = Promise.reject(new Error("close boom"));
          return {
            then(
              onFulfilled?: (value: never) => unknown,
              onRejected?: (reason: unknown) => unknown,
            ) {
              inner.then(onFulfilled, onRejected);
            },
          };
        };
        const thenableClose: Transport = {
          send: (envelope) => pair.client.send(envelope),
          recv: () => pair.client.recv(),
          close: rejectingThenableClose as () => void,
        };
        host = await startLoopbackHost({
          transport: pair.server,
          seed: seed(0xa0),
          clientPubkey: getPublicKeyEd25519(seed(0x10)),
          allowlist: [
            derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0x10))),
          ],
          adapter: hostAdapter,
        });
        const client = await connectRemoteAdapter({
          transport: thenableClose,
          localIdentity: { seed: seed(0x10) },
          localManifest: clientManifest(),
          remotePubkey: getPublicKeyEd25519(seed(0xa0)),
          allowlist: [
            derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0xa0))),
          ],
        });
        expect(client.state).toBe("Established");

        client.close();
        await new Promise((resolve) => setTimeout(resolve, 25));
        expect(
          unhandled,
          "thenable close() rejection must be handled",
        ).toEqual([]);
        expect(client.state).toBe("Closed");
      } finally {
        process.off("unhandledRejection", onUnhandled);
        host?.close();
      }
    },
    15000,
  );

  it(
    "does not let a synchronous Transport.close() throw escape (Greptile #5)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      let host: LoopbackHost | undefined;
      try {
        const pair = loopbackTransportPair();
        const throwingClose: Transport = {
          send: (envelope) => pair.client.send(envelope),
          recv: () => pair.client.recv(),
          close: () => {
            throw new Error("close boom");
          },
        };
        host = await startLoopbackHost({
          transport: pair.server,
          seed: seed(0xa0),
          clientPubkey: getPublicKeyEd25519(seed(0x10)),
          allowlist: [
            derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0x10))),
          ],
          adapter: hostAdapter,
        });
        const client = await connectRemoteAdapter({
          transport: throwingClose,
          localIdentity: { seed: seed(0x10) },
          localManifest: clientManifest(),
          remotePubkey: getPublicKeyEd25519(seed(0xa0)),
          allowlist: [
            derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0xa0))),
          ],
        });
        expect(client.state).toBe("Established");

        expect(() => client.close()).not.toThrow();
        expect(client.state).toBe("Closed");
      } finally {
        host?.close();
      }
    },
    15000,
  );

  it(
    "rejects a replayed server hello — accepted (peer_id, nonce) pairs are single-use (Greptile #1)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const seedHost = seed(0xa0);
      const seedClient = seed(0x10);
      const pubkeyHost = getPublicKeyEd25519(seedHost);
      const pubkeyClient = getPublicKeyEd25519(seedClient);
      const peerIdHost = derivePeerIdFromEd25519Pubkey(pubkeyHost);
      const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);

      const pair1 = loopbackTransportPair();
      const captured: EnvelopeBytes[] = [];
      const recording: Transport = {
        send: (envelope) => pair1.client.send(envelope),
        recv: async () => {
          const bytes = await pair1.client.recv();
          captured.push(bytes);
          return bytes;
        },
        close: () => pair1.client.close(),
      };
      const host = await startLoopbackHost({
        transport: pair1.server,
        seed: seedHost,
        clientPubkey: pubkeyClient,
        allowlist: [peerIdClient],
        adapter: hostAdapter,
      });
      const client = await connectRemoteAdapter({
        transport: recording,
        localIdentity: { seed: seedClient },
        localManifest: clientManifest(),
        remotePubkey: pubkeyHost,
        allowlist: [peerIdHost],
      });
      expect(client.state).toBe("Established");
      client.close();
      host.close();
      expect(captured.length).toBeGreaterThanOrEqual(2);
      const [replayHello, replaySession] = captured;

      let replayIndex = 0;
      const replayTransport: Transport = {
        send: async () => {},
        recv: async () => {
          if (replayIndex === 0) {
            replayIndex += 1;
            return replayHello;
          }
          if (replayIndex === 1) {
            replayIndex += 1;
            return replaySession;
          }
          throw new Error("scripted replay transport closed");
        },
        close: () => {},
      };
      await expect(
        connectRemoteAdapter({
          transport: replayTransport,
          localIdentity: { seed: seedClient },
          localManifest: clientManifest(),
          remotePubkey: pubkeyHost,
          allowlist: [peerIdHost],
        }),
      ).rejects.toThrow(/replay|dial binding/);
    },
    15000,
  );

  it(
    "rejects a replayed server hello across a simulated restart — responder peer_nonce no longer matches (Greptile P1 dial binding)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const seedHost = seed(0xa0);
      const seedClient = seed(0x10);
      const pubkeyHost = getPublicKeyEd25519(seedHost);
      const pubkeyClient = getPublicKeyEd25519(seedClient);
      const peerIdHost = derivePeerIdFromEd25519Pubkey(pubkeyHost);
      const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);

      const pair1 = loopbackTransportPair();
      const captured: EnvelopeBytes[] = [];
      const recording: Transport = {
        send: (envelope) => pair1.client.send(envelope),
        recv: async () => {
          const bytes = await pair1.client.recv();
          captured.push(bytes);
          return bytes;
        },
        close: () => pair1.client.close(),
      };
      const host = await startLoopbackHost({
        transport: pair1.server,
        seed: seedHost,
        clientPubkey: pubkeyClient,
        allowlist: [peerIdClient],
        adapter: hostAdapter,
      });
      const client = await connectRemoteAdapter({
        transport: recording,
        localIdentity: { seed: seedClient },
        localManifest: clientManifest(),
        remotePubkey: pubkeyHost,
        allowlist: [peerIdHost],
      });
      expect(client.state).toBe("Established");
      client.close();
      host.close();
      expect(captured.length).toBeGreaterThanOrEqual(2);
      const [replayHello] = captured;

      __resetAcceptedServerHellosForTest();

      let replayIndex = 0;
      const replayTransport: Transport = {
        send: async () => {},
        recv: async () => {
          if (replayIndex === 0) {
            replayIndex += 1;
            return replayHello;
          }
          throw new Error("scripted replay transport closed");
        },
        close: () => {},
      };
      await expect(
        connectRemoteAdapter({
          transport: replayTransport,
          localIdentity: { seed: seedClient },
          localManifest: clientManifest(),
          remotePubkey: pubkeyHost,
          allowlist: [peerIdHost],
        }),
      ).rejects.toThrow(/dial binding/);
    },
    15000,
  );

  it(
    "fails the dial fail-closed when the responder hello omits peer_nonce (mixed-version downgrade)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const seedHost = seed(0xa0);
      const seedClient = seed(0x10);
      const pubkeyHost = getPublicKeyEd25519(seedHost);
      const pubkeyClient = getPublicKeyEd25519(seedClient);
      const peerIdHost = derivePeerIdFromEd25519Pubkey(pubkeyHost);
      const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);

      const legacyHello = await signHelloEd25519(
        seedHost,
        "legacy-host-nonce-1234567",
        schemaConformantManifest(),
      );
      const legacyBytes = new TextEncoder().encode(encodeJsonMessage(legacyHello));

      const legacyTransport: Transport = {
        send: async () => {},
        recv: async () => legacyBytes,
        close: () => {},
      };
      await expect(
        connectRemoteAdapter({
          transport: legacyTransport,
          localIdentity: { seed: seedClient },
          localManifest: clientManifest(),
          remotePubkey: pubkeyHost,
          allowlist: [peerIdHost],
        }),
      ).rejects.toThrow(/dial binding/);
    },
    15000,
  );

  it(
    "fails the dial when the session snapshot opened_at is not a strict timestamp (qc1 F-005)",
    async () => {
      const seedHost = seed(0xa0);
      const seedClient = seed(0x10);
      const pubkeyHost = getPublicKeyEd25519(seedHost);
      const peerIdHost = derivePeerIdFromEd25519Pubkey(pubkeyHost);
      const peerIdClient = derivePeerIdFromEd25519Pubkey(
        getPublicKeyEd25519(seedClient),
      );
      const textEncoder = new TextEncoder();

      let capturedInitiatorNonce: string | undefined;
      let received = 0;
      const openedAtCases: unknown[] = [
        "2026-07-23T09:00:00",
        ["2026-07-23T09:00:00Z"],
      ];
      for (const [index, openedAt] of openedAtCases.entries()) {
        capturedInitiatorNonce = undefined;
        received = 0;
        const scriptedTransport: Transport = {
          send: async (bytes) => {
            const doc: unknown = decodeJsonMessage(bytes);
            if (
              typeof doc === "object" &&
              doc !== null &&
              "nonce" in doc &&
              typeof doc.nonce === "string"
            ) {
              capturedInitiatorNonce = doc.nonce;
            }
          },
          recv: async () => {
            received += 1;
            if (received === 1) {
              if (capturedInitiatorNonce === undefined) {
                throw new Error("initiator hello was not observed");
              }
              const hello = await signHelloEd25519(
                seedHost,
                generateNonce(),
                schemaConformantManifest(),
                capturedInitiatorNonce,
              );
              return textEncoder.encode(encodeJsonMessage(hello));
            }
            if (received === 2) {
              const session = await authenticateSession(seedHost, {
                session_id: `sess-invalid-opened-at-${index}`,
                initiator_peer_id: peerIdClient,
                responder_peer_id: peerIdHost,
                opened_at: openedAt as string,
                negotiated_capabilities: ["spoke-baseline"],
                initial_sequence: 0,
              });
              return textEncoder.encode(encodeJsonMessage(session));
            }
            throw new Error("scripted transport closed");
          },
          close: () => {},
        };

        await expect(
          connectRemoteAdapter({
            transport: scriptedTransport,
            localIdentity: { seed: seedClient },
            localManifest: clientManifest(),
            remotePubkey: pubkeyHost,
            allowlist: [peerIdHost],
          }),
        ).rejects.toThrow(/opened_at/);
      }
    },
    15000,
  );

  it(
    "propagates protocol_version_mismatch through the dial when the responder hello version mismatches",
    async () => {
      const seedHost = seed(0xa0);
      const seedClient = seed(0x10);
      const pubkeyHost = getPublicKeyEd25519(seedHost);
      const peerIdHost = derivePeerIdFromEd25519Pubkey(pubkeyHost);

      const hello = await signHelloEd25519(
        seedHost,
        "mixed-version-host-nonce-1234",
        schemaConformantManifest(),
        "initiator-nonce-12345678",
      );
      const mismatched = { ...hello, protocol_version: 2 };
      const bytes = new TextEncoder().encode(encodeJsonMessage(mismatched));

      const mixedVersionTransport: Transport = {
        send: async () => {},
        recv: async () => bytes,
        close: () => {},
      };
      await expect(
        connectRemoteAdapter({
          transport: mixedVersionTransport,
          localIdentity: { seed: seedClient },
          localManifest: clientManifest(),
          remotePubkey: pubkeyHost,
          allowlist: [peerIdHost],
        }),
      ).rejects.toThrowError(
        expect.objectContaining({
          name: "CoreError",
          code: "protocol_version_mismatch",
        }),
      );
    },
    15000,
  );

  it(
    "demuxes concurrent invokes by request_id with out-of-order responses",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter, {
        hostDelay: (req) => (req.sequence === 0 ? 30 : 0),
      });
      try {
        const [first, second] = await Promise.all([
          client.getKnowledgeEntry("kb_tw_mira"),
          client.getKnowledgeEntry("kb_tw_harbor"),
        ]);
        expect(first.ok && first.value.entry_id).toBe("kb_tw_mira");
        expect(second.ok && second.value.entry_id).toBe("kb_tw_harbor");
        expect(host.stats.responseOrder).toEqual([1, 0]);
        expect(host.stats.invokesDispatched).toBe(2);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "maps an invoke timeout to INTERNAL_ERROR kind timeout without closing the session",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      let delayMs = 200;
      const { client, host } = await dial(hostAdapter, {
        invokeTimeoutMs: 100,
        hostDelay: () => delayMs,
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("timed out after 100ms"),
          details: { kind: "timeout" },
        });
        expect(client.state).toBe("Established");
        delayMs = 0;
        const retry = await client.getKnowledgeEntry("kb_tw_mira");
        expect(retry.ok).toBe(true);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "closes the session when a timed-out queued invoke's send is skipped (never transmitted, no silent poisoning)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const sentSequences: number[] = [];
      const receivedSequences: number[] = [];
      let firstSendDelayed = false;
      const { client, host } = await dial(hostAdapter, {
        invokeTimeoutMs: 100,
        clientTransport: (clientEnd) => ({
          send: async (envelope) => {
            const doc = decodeWire(envelope);
            if ("op" in doc) {
              if (!firstSendDelayed) {
                firstSendDelayed = true;
                await new Promise((resolve) => setTimeout(resolve, 200));
              }
              sentSequences.push(doc.sequence as number);
            }
            await clientEnd.send(envelope);
          },
          recv: async () => {
            const bytes = await clientEnd.recv();
            const doc = decodeWire(bytes);
            if ("request_id" in doc && ("payload" in doc || "error" in doc)) {
              receivedSequences.push(doc.sequence as number);
            }
            return bytes;
          },
          close: () => clientEnd.close?.(),
        }),
      });
      try {
        const [first, second] = await Promise.all([
          client.getKnowledgeEntry("kb_tw_mira"),
          client.getKnowledgeEntry("kb_tw_harbor"),
        ]);
        expect(first).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("timed out after 100ms"),
          details: { kind: "timeout" },
        });
        expect(second).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("timed out after 100ms"),
          details: { kind: "timeout" },
        });
        const closeDeadline = Date.now() + 5000;
        while (
          client.state !== "Closed" ||
          host.stats.responseOrder.length === 0
        ) {
          if (Date.now() >= closeDeadline) {
            throw new Error(
              "adapter never closed / host never finished processing after the skipped send",
            );
          }
          await new Promise((resolve) => setTimeout(resolve, 10));
        }
        expect(sentSequences).toEqual([0]);
        expect(receivedSequences).toEqual([]);
        expect(client.state).toBe("Closed");
        expect(host.stats.invokesDispatched).toBe(1);
        const after = await client.getKnowledgeEntry("kb_tw_mira");
        expect(after).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("connect session is not established"),
          details: { kind: "session_closed" },
        });
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "fails pending invokes with INTERNAL_ERROR kind session_closed when the transport closes mid-flight",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter, {
        hostDelay: () => 100,
      });
      try {
        const pending = client.getKnowledgeEntry("kb_tw_mira");
        host.close();
        const result = await pending;
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("connect session closed"),
          details: { kind: "session_closed" },
        });
        expect(client.state).toBe("Closed");
        const after = await client.getKnowledgeEntry("kb_tw_mira");
        expect(after.ok).toBe(false);
        expect(after).toMatchObject({ code: SpokeRejectCode.INTERNAL_ERROR });
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "maps host dispatch denials to CAPABILITY_PORT_MISSING",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const noBaseline: HostCapabilityManifest = {
        ...schemaConformantManifest(),
        host_id: "test-client",
        capabilities: ["spoke-baseline"],
      };
      const { client, host } = await dial(hostAdapter, {
        clientManifest: noBaseline,
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("not authorized"),
          details: { wire_code: "op_unsupported" },
        });
        expect(host.stats.dispatchDenials).toBe(1);
        expect(host.stats.invokesDispatched).toBe(0);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "HostManifestPort: get returns the remote hello host from cache; listPeer proxies",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter);
      try {
        const self = await client.getHostCapabilityManifest();
        expect(self.ok && self.value.host_id).toBe("test-host");
        expect(host.stats.invokesDispatched).toBe(0);

        const peers = await client.listPeerHostCapabilityManifests();
        expect(peers.ok && peers.value.map((m) => m.host_id)).toEqual([
          "host_tw_peer",
        ]);
        expect(host.stats.invokesDispatched).toBe(1);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "attaches a configured capability token as auth on outbound invokes",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter, { attachToken: true });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result.ok).toBe(true);
        expect(host.stats.authSeen).toBe(true);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "fails dial fail-closed when the remote peer is not on the allowlist",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const pair = loopbackTransportPair();
      const foreignPeer = derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0x70)));
      const host = await startLoopbackHost({
        transport: pair.server,
        seed: seed(0xa0),
        clientPubkey: getPublicKeyEd25519(seed(0x10)),
        allowlist: [derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0x10)))],
        adapter: hostAdapter,
      });
      try {
        await expect(
          connectRemoteAdapter({
            transport: pair.client,
            localIdentity: { seed: seed(0x10) },
            localManifest: clientManifest(),
            remotePubkey: getPublicKeyEd25519(seed(0xa0)),
            allowlist: [foreignPeer],
          }),
        ).rejects.toThrow(/not on the allowlist/);
      } finally {
        host.close();
      }
    },
    15000,
  );

  it(
    "fails dial when the host rejects the client hello (host-side allowlist)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const pubkeyClient = getPublicKeyEd25519(seed(0x10));
      const clientPeerId = derivePeerIdFromEd25519Pubkey(pubkeyClient);
      const otherPeerId = derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0x20)));
      const pair = loopbackTransportPair();
      const host = await startLoopbackHost({
        transport: pair.server,
        seed: seed(0xa0),
        clientPubkey: pubkeyClient,
        allowlist: [otherPeerId],
        adapter: hostAdapter,
      }).catch(() => null);
      try {
        await expect(
          connectRemoteAdapter({
            transport: pair.client,
            localIdentity: { seed: seed(0x10) },
            localManifest: clientManifest(),
            remotePubkey: getPublicKeyEd25519(seed(0xa0)),
            allowlist: [derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0xa0)))],
            invokeTimeoutMs: 2000,
          }),
        ).rejects.toThrow();
      } finally {
        host?.close();
      }
    },
    15000,
  );

  it(
    "rejects a malformed success payload with INTERNAL_ERROR kind transport (Rust §8.2 parity)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter, {
        hostResponseOverride: (request) => ({
          session_id: request.session_id,
          sequence: request.sequence,
          request_id: request.request_id,
          payload: { garbage: true },
          extensions: {},
        }),
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("payload decode failed"),
          details: { kind: "transport" },
        });
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "rejects an ordinary knowledge/relation get response outside the shared scalar domains (qc1 F-003)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const entry = {
        schema_version: 1,
        entry_id: "kb_tw_mira",
        entry_type: "character",
        canonical_name: "Mira Vale",
        status: "confirmed",
        body: {},
        extensions: {},
      };
      const relation = {
        schema_version: 1,
        relation_id: "rel_boundary",
        relation_type: "related_to",
        from_id: "kb_from",
        to_id: "kb_to",
        extensions: {},
      };
      const malformed: Record<string, unknown> = {
        kb_schema_version_zero: { ...entry, schema_version: 0 },
        kb_revision_negative: { ...entry, revision: -1 },
        kb_revision_over: { ...entry, revision: 1e20 },
        kb_created_at_naive: {
          ...entry,
          created_at: "2026-07-23T09:00:00",
        },
        rel_revision_negative: { ...relation, revision: -1 },
        rel_updated_at_naive: {
          ...relation,
          updated_at: "2026-07-23 09:00:00Z",
        },
      };
      const { client, host } = await dial(hostAdapter, {
        hostResponseOverride: (request) => {
          const requestPayload = request.payload as {
            entry_id?: string;
            relation_id?: string;
          };
          const requestedId =
            requestPayload.entry_id ?? requestPayload.relation_id ?? "";
          return {
            session_id: request.session_id,
            sequence: request.sequence,
            request_id: request.request_id,
            payload: malformed[requestedId] ?? entry,
            extensions: {},
          };
        },
      });
      try {
        for (const requestedId of Object.keys(malformed)) {
          const isRelation = requestedId.startsWith("rel_");
          const result = isRelation
            ? await client.getRelation(requestedId)
            : await client.getKnowledgeEntry(requestedId);
          expect(result, requestedId).toEqual({
            ok: false,
            code: SpokeRejectCode.INTERNAL_ERROR,
            message: expect.stringContaining("payload decode failed"),
            details: { kind: "transport" },
          });
        }
        const valid = await client.getKnowledgeEntry("kb_tw_mira");
        expect(valid.ok).toBe(true);
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it("validates schema-owned wire scalars on the declared response shapes (qc1 F-003 / R1-001)", () => {
    const receipt = {
      schema_version: 1,
      receipt_id: "rcpt_1",
      op: "memory.capture",
      space_id: "space_1",
      requester_principal_id: "prn_1",
      payload_digest: "sha256:00",
      status: "committed",
      created_at: "2026-07-23T09:00:00Z",
      extensions: {},
    };
    expect(
      isValidSuccessPayload("memory.receipts.get", {
        receipt: { ...receipt, completed_at: "2026-07-23T09:00:00" },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("memory.receipts.get", {
        receipt: { ...receipt, completed_at: "2026-07-23T09:00:00+02:00" },
      }),
    ).toBe(true);

    const grant = {
      schema_version: 1,
      grant_id: "grant_1",
      space_id: "space_1",
      principal_id: "prn_1",
      capabilities: [],
      context_ids: [],
      created_at: "2026-07-23T09:00:00Z",
      revision: 1,
      extensions: {},
    };
    expect(
      isValidSuccessPayload("memory.grants.list", {
        grants: [{ ...grant, expires_at: "2026-07-23T09:00:00" }],
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("memory.grants.list", {
        grants: [{ ...grant, expires_at: "2026-07-23T09:00:00Z" }],
      }),
    ).toBe(true);

    const candidate = {
      schema_version: 1,
      entry_id: "kb_candidate",
      entry_type: "character",
      canonical_name: "Candidate",
      status: "provisional",
      body: {},
      extensions: {},
    };
    expect(
      isValidSuccessPayload("extract", {
        candidates: [{ ...candidate, revision: 2 ** 53 + 2 }],
        run: { run_id: "run_1" },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("extract", {
        candidates: [{ ...candidate, created_at: "2026-07-23T09:00:00" }],
        run: { run_id: "run_1" },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("extract", {
        candidates: [
          { ...candidate, created_at: "2026-07-23T09:00:00Z", revision: 2 ** 53 },
        ],
        run: { run_id: "run_1" },
      }),
    ).toBe(true);

    expect(
      isValidSuccessPayload("port.knowledge.put", {
        ...candidate,
        adoption_anchor: {
          schema_version: 1,
          source_scope_id: "scope_src",
          source_entry_id: "kb_src",
          source_revision: 2 ** 53 + 2,
          extensions: {},
        },
      }),
    ).toBe(false);

    const finding = {
      schema_version: 1,
      finding_id: "fnd_1",
      severity: "minor",
      status: "open",
      title: "Title",
      description: "Description",
      extensions: {},
    };
    expect(
      isValidSuccessPayload("port.finding.put", [
        { ...finding, text_position: { revision: "draft", schema_version: "x" } },
      ]),
    ).toBe(true);
    expect(
      isValidSuccessPayload("port.finding.put", [
        { ...finding, extensions: { ns: { revision: "draft" } } },
      ]),
    ).toBe(true);

    const chunk = {
      export_id: "exp_1",
      chunk_ordinal: 1,
      chunk_count: 2,
      bundle_digest: "a".repeat(64),
      chunk_digest: "b".repeat(64),
      bytes: 2,
    };
    expect(isValidSuccessPayload("memory.exports.get", { chunk })).toBe(true);
    expect(
      isValidSuccessPayload("memory.exports.get", {
        chunk: {
          ...chunk,
          chunk_ordinal: 0,
          header: { schema_version: 2 ** 53 },
        },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("memory.exports.get", {
        chunk: { ...chunk, chunk_ordinal: 0, header: { schema_version: 1 } },
      }),
    ).toBe(true);
    expect(
      isValidSuccessPayload("memory.exports.get", {
        chunk: { ...chunk, records: [{ revision: 2 ** 53 + 2 }] },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("memory.exports.get", {
        chunk: { ...chunk, records: [{ revision: 2 ** 53 }] },
      }),
    ).toBe(true);

    const record = {
      schema_version: 1,
      occurred_at: "2026-07-23T09:00:00Z",
      created_at: "2026-07-23T09:00:00Z",
      updated_at: "2026-07-23T09:00:00Z",
      revision: 1,
      provenance: { captured_at: "2026-07-23T09:00:00Z" },
    };
    expect(isValidSuccessPayload("memory.records.get", { record })).toBe(true);
    expect(
      isValidSuccessPayload("memory.records.get", {
        record: { ...record, revision: 0 },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("memory.records.get", {
        record: {
          ...record,
          import_ref: {
            import_id: "imp_1",
            source_record_id: "rec_src",
            source_revision: 2 ** 53 + 2,
          },
        },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("memory.records.get", {
        record: {
          ...record,
          import_ref: {
            import_id: "imp_1",
            source_record_id: "rec_src",
            source_revision: 2 ** 53,
          },
        },
      }),
    ).toBe(true);
    expect(
      isValidSuccessPayload("memory.records.get", {
        record: {
          ...record,
          tombstone: { deleted_at: "2026-07-23T09:00:00", deleted_by: "prn_1" },
        },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("memory.records.get", {
        record: {
          ...record,
          tombstone: { deleted_at: "2026-07-23T09:00:00Z", deleted_by: "prn_1" },
        },
      }),
    ).toBe(true);
  });

  it(
    "refuses a mixed knowledge.adopt payload (success members + error) as INTERNAL_ERROR kind transport (qc1 F-032)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const adoptionCapabilities: [string, ...string[]] = [
        "spoke-baseline",
        "spoke-knowledge",
        "spoke-knowledge-adoption",
      ];
      const { client, host } = await dial(hostAdapter, {
        clientManifest: {
          ...clientManifest(),
          capabilities: adoptionCapabilities,
        },
        hostManifest: {
          ...schemaConformantManifest(),
          capabilities: adoptionCapabilities,
        },
        hostResponseOverride: (request) => ({
          session_id: request.session_id,
          sequence: request.sequence,
          request_id: request.request_id,
          payload: {
            outcome: "adopted",
            entry: { entry_id: "ke_mixed" },
            error: {
              code: "REVISION_CONFLICT",
              message: "conflict",
              extensions: {},
            },
          },
          extensions: {},
        }),
      });
      try {
        const principal: Principal = {
          principal_id: "prn_client",
          extensions: {},
        };
        const scope: Scope = { scope_id: "spc_dst", extensions: {} };
        const request: KnowledgeAdoptRequest = {
          source_scope_id: "spc_src",
          source_entry_id: "ke_src",
          source_revision: 1,
          destination_scope_id: "spc_dst",
          idempotency_key: "k-mixed",
          extensions: {},
        };
        const result = await client.adoptKnowledgeEntry(
          principal,
          scope,
          request,
        );
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("payload decode failed"),
          details: { kind: "transport" },
        });
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "validates the knowledge.adopt success branch against the published schema (entry completeness, outcome vocabulary, closed members, extensions) (qc1 F-033)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const adoptionCapabilities: [string, ...string[]] = [
        "spoke-baseline",
        "spoke-knowledge",
        "spoke-knowledge-adoption",
      ];
      const dialWithPayload = (payload: unknown) =>
        dial(hostAdapter, {
          clientManifest: {
            ...clientManifest(),
            capabilities: adoptionCapabilities,
          },
          hostManifest: {
            ...schemaConformantManifest(),
            capabilities: adoptionCapabilities,
          },
          hostResponseOverride: (request) => ({
            session_id: request.session_id,
            sequence: request.sequence,
            request_id: request.request_id,
            payload,
            extensions: {},
          }),
        });
      const principal: Principal = {
        principal_id: "prn_client",
        extensions: {},
      };
      const scope: Scope = { scope_id: "spc_dst", extensions: {} };
      const request: KnowledgeAdoptRequest = {
        source_scope_id: "spc_src",
        source_entry_id: "ke_src",
        source_revision: 1,
        destination_scope_id: "spc_dst",
        idempotency_key: "k-f033",
        extensions: {},
      };
      const anchoredEntry: KnowledgeEntry = {
        ...freshEntry("ke_dst", "dst"),
        adoption_anchor: {
          schema_version: 1,
          source_scope_id: "spc_src",
          source_entry_id: "ke_src",
          source_revision: 1,
          extensions: {},
        },
      };

      // (a) entry without `adoption_anchor` → INTERNAL_ERROR transport.
      const unanchored = await dialWithPayload({
        outcome: "adopted",
        entry: freshEntry("ke_dst", "dst"),
      });
      try {
        const result = await unanchored.client.adoptKnowledgeEntry(
          principal,
          scope,
          request,
        );
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("payload decode failed"),
          details: { kind: "transport" },
        });
      } finally {
        unanchored.client.close();
        unanchored.host.close();
      }

      // (b) a complete anchored entry serves verbatim.
      const valid = await dialWithPayload({
        outcome: "adopted",
        entry: anchoredEntry,
      });
      try {
        const result = await valid.client.adoptKnowledgeEntry(
          principal,
          scope,
          request,
        );
        expect(result.ok).toBe(true);
        if (result.ok) {
          expect(result.value).toEqual({
            outcome: "adopted",
            entry: anchoredEntry,
          });
        }
      } finally {
        valid.client.close();
        valid.host.close();
      }

      // (c) schema-level success rules — closed outcome vocabulary, closed
      // top-level member set, ExtensionMap extensions — each refused
      // (qc1 round-15; the typed Rust decode enforces the same rules).
      const refuse = async (payload: unknown, label: string) => {
        const dialed = await dialWithPayload(payload);
        try {
          const result = await dialed.client.adoptKnowledgeEntry(
            principal,
            scope,
            request,
          );
          expect(result, label).toEqual({
            ok: false,
            code: SpokeRejectCode.INTERNAL_ERROR,
            message: expect.stringContaining("payload decode failed"),
            details: { kind: "transport" },
          });
        } finally {
          dialed.client.close();
          dialed.host.close();
        }
      };
      await refuse(
        { outcome: "unexpected", entry: anchoredEntry },
        "outcome outside the closed vocabulary",
      );
      await refuse(
        { outcome: "adopted", entry: anchoredEntry, surprise: true },
        "unknown top-level member",
      );
      await refuse(
        { outcome: "adopted", entry: anchoredEntry, extensions: [] },
        "extensions is not an ExtensionMap",
      );

      // (d) a valid `extensions` member serves verbatim.
      const extended = await dialWithPayload({
        outcome: "already_present",
        entry: anchoredEntry,
        extensions: { product: { v: 1 } },
      });
      try {
        const result = await extended.client.adoptKnowledgeEntry(
          principal,
          scope,
          request,
        );
        expect(result.ok).toBe(true);
        if (result.ok) {
          expect(result.value).toEqual({
            outcome: "already_present",
            entry: anchoredEntry,
            extensions: { product: { v: 1 } },
          });
        }
      } finally {
        extended.client.close();
        extended.host.close();
      }
    },
    15000,
  );

  it(
    "maps a correlation mismatch to INTERNAL_ERROR kind correlation_mismatch without closing the session",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      let mangled = true;
      const { client, host } = await dial(hostAdapter, {
        hostResponseOverride: (request) => {
          if (!mangled) {
            return undefined;
          }
          mangled = false;
          return {
            session_id: request.session_id,
            sequence: request.sequence + 1,
            request_id: request.request_id,
            payload: {},
            extensions: {},
          };
        },
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: "response echo fields do not match the request",
          details: { kind: "correlation_mismatch" },
        });
        expect(client.state).toBe("Established");
        const retry = await client.getKnowledgeEntry("kb_tw_mira");
        expect(retry.ok).toBe(true);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "maps outbound sequence exhaustion to INTERNAL_ERROR kind sequence_exhausted and closes the session",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter);
      try {
        client.setOutboundNextForTest(MAX_SEQUENCE + 1);

        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("sequence"),
          details: { kind: "sequence_exhausted" },
        });
        expect(client.state).toBe("Closed");
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "round-trips an authenticated invoke (host verifies client request signatures; client verifies host response signatures)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter);
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result.ok).toBe(true);
        expect(host.stats.authRejections).toBe(0);
        expect(host.stats.invokesDispatched).toBe(1);
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "rejects a wire-tampered invoke response with envelope_auth_invalid (fail-closed, session stays usable)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      let tampered = false;
      const { client, host } = await dial(hostAdapter, {
        clientTransport: (clientEnd) =>
          tamperInboundResponses(clientEnd, (doc) => {
            if (!tampered && "payload" in doc) {
              tampered = true;
              (doc.payload as Record<string, unknown>).tampered = true;
            }
            return doc;
          }),
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("signature does not verify"),
          details: { kind: "envelope_auth_invalid" },
        });
        expect(client.state).toBe("Established");
        const retry = await client.getKnowledgeEntry("kb_tw_mira");
        expect(retry.ok).toBe(true);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "rejects an invoke response with a stripped signature (envelope_auth_missing)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter, {
        clientTransport: (clientEnd) =>
          tamperInboundResponses(clientEnd, (doc) => {
            delete doc.signature;
            return doc;
          }),
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("signature"),
          details: { kind: "envelope_auth_missing" },
        });
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "host rejects a wire-tampered invoke request with auth_failed envelope_auth_invalid",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter, {
        clientTransport: (clientEnd) =>
          tamperOutboundRequests(clientEnd, (doc) => {
            (doc.payload as Record<string, unknown>).tampered = true;
            return doc;
          }),
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("signature does not verify"),
          details: { kind: "envelope_auth_invalid" },
        });
        expect(host.stats.authRejections).toBe(1);
        expect(host.stats.invokesDispatched).toBe(0);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "host rejects an invoke request with a stripped signature (auth_failed envelope_auth_missing)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const { client, host } = await dial(hostAdapter, {
        // Wire-level injector: strip the request signature — the host must
        // treat the unauthenticated envelope as missing its authenticator
        // (mixed-version fail-closed, contract §8).
        clientTransport: (clientEnd) =>
          tamperOutboundRequests(clientEnd, (doc) => {
            delete doc.signature;
            return doc;
          }),
      });
      try {
        const result = await client.getKnowledgeEntry("kb_tw_mira");
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("signature"),
          details: { kind: "envelope_auth_missing" },
        });
        expect(host.stats.authRejections).toBe(1);
        expect(host.stats.invokesDispatched).toBe(0);
      } finally {
        client.close();
        host.close();
      }
    },
    15000,
  );

  it(
    "fails the dial when the session snapshot signature is stripped (verify before establish)",
    async () => {
      const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
      const pair = loopbackTransportPair();
      const host = await startLoopbackHost({
        transport: pair.server,
        seed: seed(0xa0),
        clientPubkey: getPublicKeyEd25519(seed(0x10)),
        allowlist: [
          derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0x10))),
        ],
        adapter: hostAdapter,
      });
      try {
        const stripping: Transport = {
          send: (envelope) => pair.client.send(envelope),
          recv: async () => {
            const bytes = await pair.client.recv();
            const doc = decodeWire(bytes);
            if ("initiator_peer_id" in doc) {
              delete doc.signature;
              return encodeWire(doc);
            }
            return bytes;
          },
          close: () => pair.client.close(),
        };
        await expect(
          connectRemoteAdapter({
            transport: stripping,
            localIdentity: { seed: seed(0x10) },
            localManifest: clientManifest(),
            remotePubkey: getPublicKeyEd25519(seed(0xa0)),
            allowlist: [
              derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed(0xa0))),
            ],
          }),
        ).rejects.toThrow(/missing a signature/);
      } finally {
        host.close();
      }
    },
    15000,
  );

  it.each<[string, string[], RegExp]>([
    [
      "a signed capability outside the local intersection",
      ["spoke-baseline", "l2-computable"],
      /was not negotiated/,
    ],
    ["an empty signed set", [], /signed negotiated capabilities empty/],
  ])("rejects the dial on %s", async (_label, signedCapabilities, error) => {
    const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
    const pair = loopbackTransportPair();
    const clientSeed = seed(0x10);
    const hostSeed = seed(0xa0);
    const host = await startLoopbackHost({
      transport: pair.server,
      seed: hostSeed,
      clientPubkey: getPublicKeyEd25519(clientSeed),
      allowlist: [
        derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(clientSeed)),
      ],
      adapter: hostAdapter,
      signedCapabilities,
    });
    try {
      await expect(
        connectRemoteAdapter({
          transport: pair.client,
          localIdentity: { seed: clientSeed },
          localManifest: clientManifest(),
          remotePubkey: getPublicKeyEd25519(hostSeed),
          allowlist: [
            derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(hostSeed)),
          ],
        }),
      ).rejects.toThrow(error);
    } finally {
      host.close();
    }
  }, 15000);
});

function sampleExtractRequestAdapter(runId = "run-adapter-ke"): ExtractRequest {
  return {
    run_id: runId,
    sources: [
      {
        schema_version: 1,
        source_id: "src-adapter",
        extensions: {},
      },
    ],
  };
}

function manifestWithExtract(hostId: string): HostCapabilityManifest {
  const base = schemaConformantManifest();
  const caps = [...new Set([...base.capabilities, CAPABILITY_KE_EXTRACTION])] as [
    string,
    ...string[],
  ];
  return { ...base, host_id: hostId, capabilities: caps };
}

describe("ke remote", () => {
  it("rejects malformed extract success payloads with INTERNAL_ERROR transport kind", async () => {
    const seedResponder = seed(0xb0);
    const seedClient = seed(0x20);
    const pubkeyResponder = getPublicKeyEd25519(seedResponder);
    const pubkeyClient = getPublicKeyEd25519(seedClient);
    const peerIdResponder = derivePeerIdFromEd25519Pubkey(pubkeyResponder);
    const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);
    const pair = loopbackTransportPair();
    const ports = {
      ...asBaselineOnly(new ToyWorldAdapter()),
      extract: async () =>
        spokeOk({ not_extract: true } as unknown as {
          candidates: never[];
          run: { run_id: string };
        }),
    };
    const responder = await connectResponder({
      transport: pair.server,
      identity: { seed: seedResponder },
      manifest: manifestWithExtract("responder-malformed"),
      allowlist: [peerIdClient],
      peerKeys: { [peerIdClient]: pubkeyClient },
      ports,
    });
    const client = await connectRemoteAdapter({
      transport: pair.client,
      localIdentity: { seed: seedClient },
      localManifest: manifestWithExtract("client-malformed"),
      remotePubkey: pubkeyResponder,
      allowlist: [peerIdResponder],
    });
    try {
      const result = await client.extract(sampleExtractRequestAdapter());
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("rejects extract success payloads with unknown top-level keys", () => {
    expect(
      isValidSuccessPayload("extract", {
        candidates: [],
        run: { run_id: "run-1" },
        junk: true,
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("extract", {
        candidates: [],
        run: { run_id: "run-1" },
      }),
    ).toBe(true);
  });

  it("rejects extract success payloads whose candidates are not objects", () => {
    expect(
      isValidSuccessPayload("extract", {
        candidates: ["not-an-object"],
        run: { run_id: "run-1" },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("extract", {
        candidates: [
          {
            schema_version: 1,
            entry_id: "e1",
            entry_type: "note",
            canonical_name: "n",
            status: "provisional",
            body: {},
            extensions: {},
          },
        ],
        run: { run_id: "run-1", method: "demo" },
      }),
    ).toBe(true);
  });

  it("rejects malformed extract success payloads with INTERNAL_ERROR transport kind for non-object candidates on the wire", async () => {
    const seedResponder = seed(0xb1);
    const seedClient = seed(0x21);
    const pubkeyResponder = getPublicKeyEd25519(seedResponder);
    const pubkeyClient = getPublicKeyEd25519(seedClient);
    const peerIdResponder = derivePeerIdFromEd25519Pubkey(pubkeyResponder);
    const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);
    const pair = loopbackTransportPair();
    const ports = {
      ...asBaselineOnly(new ToyWorldAdapter()),
      extract: async () =>
        spokeOk({
          candidates: ["bad"],
          run: { run_id: "run-adapter-ke" },
        } as unknown as {
          candidates: never[];
          run: { run_id: string };
        }),
    };
    const responder = await connectResponder({
      transport: pair.server,
      identity: { seed: seedResponder },
      manifest: manifestWithExtract("responder-malformed-candidate"),
      allowlist: [peerIdClient],
      peerKeys: { [peerIdClient]: pubkeyClient },
      ports,
    });
    const client = await connectRemoteAdapter({
      transport: pair.client,
      localIdentity: { seed: seedClient },
      localManifest: manifestWithExtract("client-malformed-candidate"),
      remotePubkey: pubkeyResponder,
      allowlist: [peerIdResponder],
    });
    try {
      const result = await client.extract(sampleExtractRequestAdapter());
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });
});
describe("assemble remote (M3)", () => {
  const EXCLUSION = "spoke-assemble-exclusion";
  const ASSEMBLE_SCOPE: Scope = { scope_id: "toy-scope-001" };

  function assembleCapsManifest(
    hostId: string,
    capabilities: string[],
  ): HostCapabilityManifest {
    return {
      ...schemaConformantManifest(),
      host_id: hostId,
      capabilities: capabilities as [string, ...string[]],
    };
  }

  function versionedEntry(entryId: string, revision: number): KnowledgeEntry {
    return {
      schema_version: 1,
      entry_id: entryId,
      entry_type: "character",
      canonical_name: `Entry ${entryId}`,
      status: "confirmed",
      body: { summary: `Summary of ${entryId}` },
      extensions: {},
      revision,
    };
  }

  function assembleStubPorts(entries: KnowledgeEntry[]): BaselinePorts {
    const unexpected = (method: string) => () => {
      throw new Error(`assemble must not call ${method}`);
    };
    return {
      getKnowledgeEntry: unexpected("getKnowledgeEntry"),
      putKnowledgeEntry: unexpected("putKnowledgeEntry"),
      listKnowledgeEntries: () => Promise.resolve(spokeOk(entries)),
      getRelation: unexpected("getRelation"),
      putRelation: unexpected("putRelation"),
      listTimelineEvents: () => Promise.resolve(spokeOk([])),
      putFindings: unexpected("putFindings"),
      listRules: unexpected("listRules"),
      getHostCapabilityManifest: unexpected("getHostCapabilityManifest"),
      listPeerHostCapabilityManifests: unexpected(
        "listPeerHostCapabilityManifests",
      ),
    };
  }

  async function dialAssembleResponder(options: {
    entries: KnowledgeEntry[];
    capabilities: string[];
  }): Promise<{ client: RemoteAdapter; responder: { close(): void } }> {
    const seedResponder = seed(0xa0);
    const seedClient = seed(0x10);
    const pubkeyResponder = getPublicKeyEd25519(seedResponder);
    const pubkeyClient = getPublicKeyEd25519(seedClient);
    const peerIdResponder = derivePeerIdFromEd25519Pubkey(pubkeyResponder);
    const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);
    const pair = loopbackTransportPair();
    const responder = await connectResponder({
      transport: pair.server,
      identity: { seed: seedResponder },
      manifest: assembleCapsManifest("assemble-responder", options.capabilities),
      allowlist: [peerIdClient],
      peerKeys: { [peerIdClient]: pubkeyClient },
      ports: {
        baseline: assembleStubPorts(options.entries),
        knowledge: {
          store: {
            getScopedKnowledgeEntry: () => {
              throw new Error("assemble must not read the knowledge store");
            },
            putScopedKnowledgeEntry: () => {
              throw new Error("assemble must not write the knowledge store");
            },
            listScopedKnowledgeEntries: () => {
              throw new Error("assemble must not list the knowledge store");
            },
          },
          admission: () => spokeOk(ASSEMBLE_SCOPE),
        },
      },
    });
    const client = await connectRemoteAdapter({
      transport: pair.client,
      localIdentity: { seed: seedClient },
      localManifest: assembleCapsManifest("assemble-client", options.capabilities),
      remotePubkey: pubkeyResponder,
      allowlist: [peerIdResponder],
    });
    return { client, responder };
  }

  it("passes the request through and returns the validated packet end to end", async () => {
    const { client, responder } = await dialAssembleResponder({
      entries: [versionedEntry("entry-a", 4), versionedEntry("entry-b", 2)],
      capabilities: ["spoke-baseline", EXCLUSION],
    });
    try {
      const result = await client.assemble({
        scope: ASSEMBLE_SCOPE,
        exclude_injected: [{ entry_id: "entry-a", revision: 4 }],
      });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-b",
      ]);
      expect(response.packet.entries[0]?.revision).toBe(2);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("maps the responder's capability_missing refusal through the D7 row", async () => {
    const { client, responder } = await dialAssembleResponder({
      entries: [versionedEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
    });
    try {
      const result = await client.assemble({
        scope: ASSEMBLE_SCOPE,
        exclude_injected: [{ entry_id: "entry-a", revision: 4 }],
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("capability_missing");
    } finally {
      client.close();
      responder.close();
    }
  });

  it("accepts a baseline packet without revisions when neither composing capability is negotiated", async () => {
    const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
    const { client, host } = await dial(hostAdapter, {
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: {
          packet: {
            schema_version: 1,
            packet_id: "assemble:toy-scope-001",
            entries: [
              {
                entry_id: "entry-a",
                entry_type: "character",
                canonical_name: "Entry entry-a",
              },
            ],
            extensions: {},
          },
        },
        extensions: {},
      }),
    });
    try {
      const result = await client.assemble({ scope: ASSEMBLE_SCOPE });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries[0]?.entry_id).toBe("entry-a");
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a malformed assemble success with INTERNAL_ERROR transport kind", async () => {
    const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
    const wellFormedEntry = {
      entry_id: "entry-a",
      entry_type: "character",
      canonical_name: "Entry entry-a",
    };
    const wellFormedPacket = {
      schema_version: 1,
      packet_id: "assemble:toy-scope-001",
      entries: [wellFormedEntry],
      extensions: {},
    };
    const malformedPayloads: Record<string, unknown>[] = [
      // Entry member of the wrong JSON kind.
      { packet: { ...wellFormedPacket, entries: [{ entry_id: 42 }] } },
      // Response-level extensions must be an ExtensionMap when present.
      { packet: wellFormedPacket, extensions: null },
      // Packet-level extensions must be an ExtensionMap.
      { packet: { ...wellFormedPacket, extensions: null } },
      // Packet modules must be a ModuleMap when present.
      { packet: { ...wellFormedPacket, modules: { BAD: {} } } },
      // A served cognition projection must carry its required members.
      { packet: { ...wellFormedPacket, cognition: {} } },
      // canonical_name is minLength 1 on the wire.
      { packet: { ...wellFormedPacket, entries: [{ ...wellFormedEntry, canonical_name: "" }] } },
      // Entries are closed: an unknown member is a provider fault.
      { packet: { ...wellFormedPacket, entries: [{ ...wellFormedEntry, junk: true }] } },
    ];
    let next = 0;
    const { client, host } = await dial(hostAdapter, {
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: malformedPayloads[next] ?? {},
        extensions: {},
      }),
    });
    try {
      for (const [index, payload] of malformedPayloads.entries()) {
        next = index;
        const result = await client.assemble({ scope: ASSEMBLE_SCOPE });
        expect(result.ok, JSON.stringify(payload)).toBe(false);
        if (result.ok) continue;
        expect(result.code, JSON.stringify(payload)).toBe(
          SpokeRejectCode.INTERNAL_ERROR,
        );
        expect(result.details?.kind, JSON.stringify(payload)).toBe("transport");
      }
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a baseline-session packet whose entries carry revisions", async () => {
    const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
    const { client, host } = await dial(hostAdapter, {
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: {
          packet: {
            schema_version: 1,
            packet_id: "assemble:toy-scope-001",
            entries: [
              {
                entry_id: "entry-a",
                entry_type: "character",
                canonical_name: "Entry entry-a",
                revision: 4,
              },
            ],
            extensions: {},
          },
        },
        extensions: {},
      }),
    });
    try {
      // Neither composing capability negotiated: an injected revision on
      // the wire is a provider fault, not a servable baseline packet.
      const result = await client.assemble({ scope: ASSEMBLE_SCOPE });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a capability-gated packet whose entries lack revisions", async () => {
    const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
    const manifest = assembleCapsManifest("assemble-host", [
      "spoke-baseline",
      EXCLUSION,
    ]);
    const { client, host } = await dial(hostAdapter, {
      clientManifest: assembleCapsManifest("assemble-client", [
        "spoke-baseline",
        EXCLUSION,
      ]),
      hostManifest: manifest,
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: {
          packet: {
            schema_version: 1,
            packet_id: "assemble:toy-scope-001",
            entries: [
              {
                entry_id: "entry-a",
                entry_type: "character",
                canonical_name: "Entry entry-a",
              },
            ],
            extensions: {},
          },
        },
        extensions: {},
      }),
    });
    try {
      const result = await client.assemble({ scope: ASSEMBLE_SCOPE });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("revision.malformed-success.client: matches the shared vector outcome", async () => {
    // Shared parity harness: the remote-adapter surface vector in
    // fixtures/knowledge-ops/assemble-exclusion-vectors.json binds the
    // client-side verdict for a signed success missing the negotiated
    // revision; the Rust adapter asserts the same expected values.
    const fixture = JSON.parse(
      readFileSync(
        fileURLToPath(
          new URL(
            "../../../../fixtures/knowledge-ops/assemble-exclusion-vectors.json",
            import.meta.url,
          ),
        ),
        "utf8",
      ),
    ) as {
      vectors: {
        id: string;
        surface: string;
        expected: {
          success: boolean;
          error?: { code: string; details?: Record<string, unknown> };
          partial_result?: boolean;
        };
      }[];
    };
    const vector = fixture.vectors.find(
      (row) => row.id === "revision.malformed-success.client",
    );
    if (vector === undefined) throw new Error("missing adapter vector");
    expect(vector.surface).toBe("remote-adapter");
    expect(vector.expected.partial_result).toBe(false);

    const hostAdapter = ToyWorldAdapter.withCommittedFixtures();
    const manifest = assembleCapsManifest("assemble-host", [
      "spoke-baseline",
      EXCLUSION,
    ]);
    const { client, host } = await dial(hostAdapter, {
      clientManifest: assembleCapsManifest("assemble-client", [
        "spoke-baseline",
        EXCLUSION,
      ]),
      hostManifest: manifest,
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: {
          packet: {
            schema_version: 1,
            packet_id: "assemble:toy-scope-001",
            entries: [
              {
                entry_id: "entry-a",
                entry_type: "character",
                canonical_name: "Entry entry-a",
              },
            ],
            extensions: {},
          },
        },
        extensions: {},
      }),
    });
    try {
      const result = await client.assemble({ scope: ASSEMBLE_SCOPE });
      expect(result.ok, vector.id).toBe(vector.expected.success);
      if (result.ok) return;
      expect(result.code, vector.id).toBe(vector.expected.error?.code);
      expect(result.details, vector.id).toEqual(vector.expected.error?.details);
    } finally {
      client.close();
      host.close();
    }
  });

  it("validates the assemble success shape directly", () => {
    const baseEntry = {
      entry_id: "entry-a",
      entry_type: "character",
      canonical_name: "Entry entry-a",
    };
    const packet = {
      schema_version: 1,
      packet_id: "assemble:s",
      entries: [baseEntry],
      extensions: {},
    };
    const versionedPacket = {
      ...packet,
      entries: [{ ...baseEntry, revision: 4 }],
    };
    // Revision composition is negotiated: the versioned packet is valid
    // only when a composing capability was negotiated, the unversioned one
    // only under neither.
    expect(isValidSuccessPayload("assemble", { packet })).toBe(true);
    expect(isValidSuccessPayload("assemble", { packet, extensions: {} })).toBe(
      true,
    );
    expect(isValidSuccessPayload("assemble", { packet: versionedPacket })).toBe(
      false,
    );
    expect(
      isValidSuccessPayload(
        "assemble",
        { packet: versionedPacket },
        { kind: "assemble", requireRevisions: true },
      ),
    ).toBe(true);
    expect(
      isValidSuccessPayload(
        "assemble",
        { packet },
        { kind: "assemble", requireRevisions: true },
      ),
    ).toBe(false);
    expect(
      isValidSuccessPayload(
        "assemble",
        { packet: versionedPacket },
        { kind: "assemble", requireRevisions: false },
      ),
    ).toBe(false);
    // Unknown top-level and packet members are refused (closed shapes).
    expect(
      isValidSuccessPayload("assemble", { packet, junk: true }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("assemble", {
        packet: { ...packet, junk: true },
      }),
    ).toBe(false);
    // Required packet members and entry members.
    expect(
      isValidSuccessPayload("assemble", {
        packet: { schema_version: 1, packet_id: "p", extensions: {} },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("assemble", {
        packet: {
          ...packet,
          entries: [{ entry_id: "entry-a", entry_type: "character" }],
        },
      }),
    ).toBe(false);
    // A present revision obeys the shared exact-integer domain.
    expect(
      isValidSuccessPayload(
        "assemble",
        {
          packet: {
            ...versionedPacket,
            entries: [{ ...baseEntry, revision: 1.5 }],
          },
        },
        { kind: "assemble", requireRevisions: true },
      ),
    ).toBe(false);
    // Response and packet extensions must be ExtensionMaps when present.
    expect(
      isValidSuccessPayload("assemble", { packet, extensions: null }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("assemble", {
        packet: { ...packet, extensions: null },
      }),
    ).toBe(false);
    // Optional packet members keep their wire shapes.
    expect(
      isValidSuccessPayload("assemble", {
        packet: { ...packet, modules: { BAD: {} } },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("assemble", {
        packet: { ...packet, cognition: null },
      }),
    ).toBe(false);
    // A served cognition projection must satisfy the full projection
    // contract — required view/items/extensions — not merely be an object.
    expect(
      isValidSuccessPayload("assemble", {
        packet: { ...packet, cognition: {} },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("assemble", {
        packet: {
          ...packet,
          cognition: { view: "current", items: [], extensions: {} },
        },
      }),
    ).toBe(true);
    // canonical_name is minLength 1 and entries are closed.
    expect(
      isValidSuccessPayload("assemble", {
        packet: {
          ...packet,
          entries: [{ ...baseEntry, canonical_name: "" }],
        },
      }),
    ).toBe(false);
    expect(
      isValidSuccessPayload("assemble", {
        packet: {
          ...packet,
          entries: [{ ...baseEntry, junk: true }],
        },
      }),
    ).toBe(false);
    // A negotiated view binds every outline to one handle per section id.
    const viewOutline = {
      entry_id: "entry-a",
      revision: 4,
      section_id: "intro",
      label: "Intro",
      byte_size: 5,
      digest: { algorithm: "sha256", value: "a".repeat(64) },
    };
    const viewEntry = {
      ...baseEntry,
      revision: 4,
      layers: ["l0", "l1"],
      outline: [viewOutline],
    };
    const viewContext = {
      kind: "assemble" as const,
      requireRevisions: true,
      knowledgeView: {
        layers: ["l0", "l1"] as ("l0" | "l1")[],
        negotiated: true,
      },
    };
    expect(
      isValidSuccessPayload(
        "assemble",
        { packet: { ...packet, entries: [viewEntry] } },
        viewContext,
      ),
    ).toBe(true);
    expect(
      isValidSuccessPayload(
        "assemble",
        {
          packet: {
            ...packet,
            entries: [
              {
                ...viewEntry,
                outline: [viewOutline, { ...viewOutline, section_id: "intro" }],
              },
            ],
          },
        },
        viewContext,
      ),
    ).toBe(false);
    expect(
      isValidSuccessPayload(
        "assemble",
        {
          packet: {
            ...packet,
            entries: [
              {
                ...viewEntry,
                outline: [
                  {
                    ...viewOutline,
                    digest: { ...viewOutline.digest, extra: "x" },
                  },
                ],
              },
            ],
          },
        },
        viewContext,
      ),
    ).toBe(false);
  });
});

describe("knowledge view remote (M4)", () => {
  const VIEW = "spoke-knowledge-view";

  function viewManifest(hostId: string): HostCapabilityManifest {
    const base = schemaConformantManifest();
    return {
      ...base,
      host_id: hostId,
      capabilities: [
        ...new Set([...base.capabilities, "spoke-knowledge", VIEW]),
      ] as [string, ...string[]],
    };
  }

  function viewPayload(entryId = "ke-view"): Record<string, unknown> {
    return {
      entry_id: entryId,
      entry_type: "note",
      canonical_name: "View",
      revision: 3,
      summary: "verbatim",
      layers: ["l0", "l1"],
      outline: [
        {
          entry_id: entryId,
          revision: 3,
          section_id: "intro",
          label: "Intro",
          byte_size: 5,
        },
      ],
    };
  }

  it("validates and binds the bare view success shape to the request", () => {
    const viewContext = {
      kind: "knowledgeView" as const,
      layers: ["l0", "l1"] as ("l0" | "l1")[],
      negotiated: true,
      entryId: "ke-view",
    };
    expect(
      isValidSuccessPayload("port.knowledge.get", viewPayload(), viewContext),
    ).toBe(true);
    expect(
      isValidSuccessPayload(
        "port.scope.list_knowledge_entries",
        [viewPayload("a"), viewPayload("b")],
        { kind: "knowledgeView", layers: ["l0", "l1"], negotiated: true },
      ),
    ).toBe(true);
    expect(
      isValidSuccessPayload("port.knowledge.get", [viewPayload()], viewContext),
    ).toBe(false);

    const digestHandle = {
      entry_id: "ke-view",
      revision: 3,
      section_id: "intro",
      label: "Intro",
      byte_size: 5,
      digest: { algorithm: "sha256", value: "a".repeat(64) },
    };
    expect(
      isValidSuccessPayload(
        "port.knowledge.get",
        { ...viewPayload(), outline: [digestHandle] },
        viewContext,
      ),
    ).toBe(true);
    // Two distinct sections are one valid outline; the same section twice
    // is a conflicting section map.
    const duplicateHandles = [
      {
        entry_id: "ke-view",
        revision: 3,
        section_id: "intro",
        label: "Intro",
        byte_size: 5,
      },
      {
        entry_id: "ke-view",
        revision: 3,
        section_id: "intro",
        label: "Intro",
        byte_size: 5,
      },
    ];
    expect(
      isValidSuccessPayload(
        "port.knowledge.get",
        {
          ...viewPayload(),
          outline: [duplicateHandles[0], { ...duplicateHandles[1], section_id: "body" }],
        },
        viewContext,
      ),
    ).toBe(true);

    for (const malformed of [
      // missing required revision
      { ...viewPayload(), revision: undefined },
      // non-canonical layer list
      { ...viewPayload(), layers: ["l1"] },
      // response layers disagree with the requested set
      { ...viewPayload(), layers: ["l0"] },
      // L1 without its outline
      { ...viewPayload(), outline: undefined },
      // closed member set
      { ...viewPayload(), status: "confirmed" },
      // handle requires a section id
      {
        ...viewPayload(),
        outline: [
          {
            entry_id: "ke-view",
            revision: 3,
            section_id: "",
            label: "Intro",
            byte_size: 5,
          },
        ],
      },
      // incomplete range
      {
        ...viewPayload(),
        outline: [
          {
            entry_id: "ke-view",
            revision: 3,
            section_id: "intro",
            label: "Intro",
            byte_size: 5,
            byte_range: { start: 0 },
          },
        ],
      },
      // range width disagrees with byte_size
      {
        ...viewPayload(),
        outline: [
          {
            entry_id: "ke-view",
            revision: 3,
            section_id: "intro",
            label: "Intro",
            byte_size: 5,
            byte_range: { start: 0, end: 9 },
          },
        ],
      },
      // handle pinned to another entry
      {
        ...viewPayload(),
        outline: [
          {
            entry_id: "other-entry",
            revision: 3,
            section_id: "intro",
            label: "Intro",
            byte_size: 5,
          },
        ],
      },
      // handle pinned to another revision
      {
        ...viewPayload(),
        outline: [
          {
            entry_id: "ke-view",
            revision: 4,
            section_id: "intro",
            label: "Intro",
            byte_size: 5,
          },
        ],
      },
      // digest is closed to algorithm and value
      {
        ...viewPayload(),
        outline: [
          { ...digestHandle, digest: { ...digestHandle.digest, extra: "x" } },
        ],
      },
      // repeated section handles conflict
      { ...viewPayload(), outline: duplicateHandles },
    ]) {
      expect(
        isValidSuccessPayload("port.knowledge.get", malformed, viewContext),
      ).toBe(false);
    }
    expect(
      isValidSuccessPayload(
        "port.scope.list_knowledge_entries",
        [{ ...viewPayload(), outline: duplicateHandles }],
        { kind: "knowledgeView", layers: ["l0", "l1"], negotiated: true },
      ),
    ).toBe(false);
    expect(
      isValidSuccessPayload(
        "port.scope.list_knowledge_entries",
        [viewPayload(), { ...viewPayload(), revision: 1.5 }],
        { kind: "knowledgeView", layers: ["l0", "l1"], negotiated: true },
      ),
    ).toBe(false);
    // An entry selector swap is never a success for the requested read.
    expect(
      isValidSuccessPayload("port.knowledge.get", viewPayload("other"), viewContext),
    ).toBe(false);
    // L0 requested: an L1 outline is not accepted.
    expect(
      isValidSuccessPayload("port.knowledge.get", viewPayload(), {
        kind: "knowledgeView",
        layers: ["l0"],
        negotiated: true,
        entryId: "ke-view",
      }),
    ).toBe(false);
    // An invalid (L2/unsupported) request binds to an empty layer list, so
    // even a revision-bearing baseline full entry is refused.
    expect(
      isValidSuccessPayload(
        "port.knowledge.get",
        freshEntry("ke-view", "View"),
        { kind: "knowledgeView", layers: [], negotiated: true, entryId: "ke-view" },
      ),
    ).toBe(false);
  });

  async function viewResultWithOverride(
    payload: unknown,
    request: { layers: ["l0"] | ["l0", "l1"] | ["l2"] },
    entryId = "ke-view",
  ) {
    const dialed = await dial(new ToyWorldAdapter(), {
      clientManifest: viewManifest("view-client-binding"),
      hostManifest: viewManifest("view-host-binding"),
      hostResponseOverride: (req) => ({
        session_id: req.session_id,
        sequence: req.sequence,
        request_id: req.request_id,
        payload,
      }),
    });
    try {
      return await dialed.client.getKnowledgeEntryView(entryId, request);
    } finally {
      dialed.client.close();
      dialed.host.close();
      dialed.pair.client.close();
      dialed.pair.server.close();
    }
  }

  function expectTransportReject(result: Awaited<ReturnType<typeof viewResultWithOverride>>): void {
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
    expect(result.details?.kind).toBe("transport");
  }

  it("rejects a baseline full-entry success for a view request", async () => {
    expectTransportReject(
      await viewResultWithOverride(freshEntry("ke-view", "View"), {
        layers: ["l0"],
      }),
    );
  });

  it("rejects success whose layers or selector disagree with the request", async () => {
    // L1 requested, L0 card served.
    const l0Card = { ...viewPayload(), layers: ["l0"], outline: undefined };
    expectTransportReject(
      await viewResultWithOverride(l0Card, { layers: ["l0", "l1"] }),
    );
    // One entry requested, another entry's card served.
    expectTransportReject(
      await viewResultWithOverride(viewPayload("other-entry"), {
        layers: ["l0", "l1"],
      }),
    );
    // Negotiated L2: a revision-bearing baseline full entry is not success.
    expectTransportReject(
      await viewResultWithOverride(freshEntry("ke-view", "View"), {
        layers: ["l2"],
      }),
    );
  });

  it("rejects malformed outline ranges, cross-entry pins and open digests at the client boundary", async () => {
    const baseHandle = {
      entry_id: "ke-view",
      revision: 3,
      section_id: "intro",
      label: "Intro",
      byte_size: 5,
    };
    for (const outline of [
      [{ ...baseHandle, byte_range: { start: 0 } }],
      [{ ...baseHandle, byte_range: { start: 0, end: 9 } }],
      [{ ...baseHandle, byte_range: { start: 4, end: 2 } }],
      [{ ...baseHandle, entry_id: "other-entry" }],
      [{ ...baseHandle, revision: 4 }],
      [baseHandle, baseHandle],
      [
        {
          ...baseHandle,
          digest: {
            algorithm: "sha256",
            value: "a".repeat(64),
            extra: "x",
          },
        },
      ],
    ]) {
      expectTransportReject(
        await viewResultWithOverride(
          { ...viewPayload(), outline },
          { layers: ["l0", "l1"] },
        ),
      );
    }
  });

  it("maps a malformed capability-gated get success to INTERNAL_ERROR transport", async () => {
    const dialed = await dial(new ToyWorldAdapter(), {
      clientManifest: viewManifest("view-client"),
      hostManifest: viewManifest("view-host"),
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: {
          entry_id: "ke-view",
          entry_type: "note",
          canonical_name: "View",
          layers: ["l0", "l1"],
        },
      }),
    });
    try {
      const result = await dialed.client.getKnowledgeEntryView("ke-view", {
        layers: ["l0"],
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      dialed.client.close();
      dialed.host.close();
      dialed.pair.client.close();
      dialed.pair.server.close();
    }
  });

  it("maps a malformed capability-gated list success to INTERNAL_ERROR transport", async () => {
    const dialed = await dial(new ToyWorldAdapter(), {
      clientManifest: viewManifest("view-client-list"),
      hostManifest: viewManifest("view-host-list"),
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: [viewPayload(), "not-an-entry"],
      }),
    });
    try {
      const result = await dialed.client.listKnowledgeEntriesView(
        { scope_id: "toy-scope-001" },
        { layers: ["l0"] },
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      dialed.client.close();
      dialed.host.close();
      dialed.pair.client.close();
      dialed.pair.server.close();
    }
  });

  const EMPTY_PACKET = {
    packet: {
      schema_version: 1,
      packet_id: "empty-packet",
      entries: [],
      extensions: {},
    },
  };

  function unnegotiatedManifest(hostId: string): HostCapabilityManifest {
    return {
      ...viewManifest(hostId),
      capabilities: ["spoke-baseline", "spoke-knowledge"] as [string, ...string[]],
    };
  }

  it("fails closed on the response layer for unnegotiated or empty-layer requests", () => {
    expect(
      isValidSuccessPayload("port.scope.list_knowledge_entries", [], {
        kind: "knowledgeView",
        layers: ["l0"],
        negotiated: true,
      }),
    ).toBe(true);
    for (const context of [
      { kind: "knowledgeView" as const, layers: [] as ("l0" | "l1")[], negotiated: true },
      { kind: "knowledgeView" as const, layers: ["l0"] as ("l0" | "l1")[], negotiated: false },
    ]) {
      expect(
        isValidSuccessPayload("port.scope.list_knowledge_entries", [], context),
      ).toBe(false);
      expect(
        isValidSuccessPayload("port.knowledge.get", viewPayload(), context),
      ).toBe(false);
    }
    const assembleContext = (layers: ("l0" | "l1")[], negotiated: boolean) => ({
      kind: "assemble" as const,
      requireRevisions: true,
      knowledgeView: { layers, negotiated },
    });
    expect(
      isValidSuccessPayload("assemble", EMPTY_PACKET, assembleContext(["l0"], true)),
    ).toBe(true);
    expect(
      isValidSuccessPayload("assemble", EMPTY_PACKET, assembleContext([], true)),
    ).toBe(false);
    expect(
      isValidSuccessPayload("assemble", EMPTY_PACKET, assembleContext(["l0"], false)),
    ).toBe(false);
  });

  it("rejects an empty view success when the view was not negotiated", async () => {
    const dialed = await dial(new ToyWorldAdapter(), {
      clientManifest: unnegotiatedManifest("unnegotiated-list-client"),
      hostManifest: viewManifest("unnegotiated-list-host"),
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: [],
      }),
    });
    try {
      const result = await dialed.client.listKnowledgeEntriesView(
        { scope_id: "toy-scope-001" },
        { layers: ["l0"] },
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      dialed.client.close();
      dialed.host.close();
      dialed.pair.client.close();
      dialed.pair.server.close();
    }
  });

  it("rejects an empty L2 view success on the client boundary", async () => {
    const dialed = await dial(new ToyWorldAdapter(), {
      clientManifest: viewManifest("l2-list-client"),
      hostManifest: viewManifest("l2-list-host"),
      hostResponseOverride: (request) => ({
        session_id: request.session_id,
        sequence: request.sequence,
        request_id: request.request_id,
        payload: [],
      }),
    });
    try {
      const result = await dialed.client.listKnowledgeEntriesView(
        { scope_id: "toy-scope-001" },
        { layers: ["l2"] },
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      dialed.client.close();
      dialed.host.close();
      dialed.pair.client.close();
      dialed.pair.server.close();
    }
  });

  it("rejects an empty assemble packet for an unnegotiated or L2 view request", async () => {
    for (const [client, layers] of [
      [unnegotiatedManifest("assemble-unnegotiated-client"), ["l0"]],
      [viewManifest("assemble-l2-client"), ["l2"]],
    ] as const) {
      const dialed = await dial(new ToyWorldAdapter(), {
        clientManifest: client,
        hostManifest: viewManifest("assemble-empty-host"),
        hostResponseOverride: (request) => ({
          session_id: request.session_id,
          sequence: request.sequence,
          request_id: request.request_id,
          payload: EMPTY_PACKET,
        }),
      });
      try {
        const result = await dialed.client.assemble({
          scope: { scope_id: "toy-scope-001" },
          knowledge_view: { layers } as unknown as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.details?.kind).toBe("transport");
      } finally {
        dialed.client.close();
        dialed.host.close();
        dialed.pair.client.close();
        dialed.pair.server.close();
      }
    }
  });

});

describe("hydration remote (M5)", () => {
  const VIEW = "spoke-knowledge-view";

  function hydrationManifest(
    hostId: string,
    negotiated: boolean,
  ): HostCapabilityManifest {
    const base = schemaConformantManifest();
    const capabilities = negotiated
      ? ([...new Set([...base.capabilities, "spoke-knowledge", VIEW])] as [
          string,
          ...string[],
        ])
      : base.capabilities;
    return { ...base, host_id: hostId, capabilities };
  }

  function sha256Hex(text: string): string {
    return createHash("sha256").update(Buffer.from(text, "utf8")).digest("hex");
  }

  function handle(sectionId: string, text: string): HydrationHandle {
    return {
      entry_id: "entry-a",
      revision: 2,
      section_id: sectionId,
      label: sectionId,
      byte_size: Buffer.byteLength(text, "utf8"),
      digest: { algorithm: "sha256", value: sha256Hex(text) },
    };
  }

  function successOverride(
    spans: readonly { handle: HydrationHandle; text: string }[],
  ) {
    return (request: ConnectInvokeRequest) => ({
      session_id: request.session_id,
      sequence: request.sequence,
      request_id: request.request_id,
      payload: { spans },
      extensions: {},
    });
  }

  async function dialHydration(options: {
    negotiated?: boolean;
    spans: readonly { handle: HydrationHandle; text: string }[];
    clientTransport?: (clientEnd: Transport) => Transport;
  }) {
    const negotiated = options.negotiated ?? true;
    return dial(ToyWorldAdapter.withCommittedFixtures(), {
      clientManifest: hydrationManifest("hydration-client", negotiated),
      hostManifest: hydrationManifest("hydration-host", negotiated),
      hostResponseOverride: successOverride(options.spans),
      clientTransport: options.clientTransport,
      ...(negotiated
        ? {}
        : { opCapabilityRequirements: { "knowledge.hydrate": "spoke-baseline" } }),
    });
  }

  it("binds success to the snapshot captured before later caller mutation", async () => {
    const intro = handle("intro", "alpha");
    const original = JSON.parse(JSON.stringify(intro)) as HydrationHandle;
    let armed = false;
    let mutated = false;
    const { client, host } = await dialHydration({
      spans: [{ handle: original, text: "alpha" }],
      clientTransport: (clientEnd) => ({
        send: async (envelope) => {
          if (armed && !mutated) {
            mutated = true;
            intro.section_id = "mutated";
            intro.label = "Mutated";
          }
          await clientEnd.send(envelope);
        },
        recv: () => clientEnd.recv(),
        close: () => clientEnd.close?.(),
      }),
    });
    try {
      armed = true;
      const result = await client.hydrateKnowledge({ handles: [intro] });
      expect(mutated).toBe(true);
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      expect(result.value.spans).toEqual([{ handle: original, text: "alpha" }]);
    } finally {
      client.close();
      host.close();
    }
  });

  it("keeps distinct NUL-bearing handle identities apart", () => {
    const entryNul: HydrationHandle = {
      entry_id: "a\u00001",
      revision: 2,
      section_id: "3",
      label: "Entry",
      byte_size: 1,
    };
    const sectionNul: HydrationHandle = {
      entry_id: "a",
      revision: 1,
      section_id: "2\u00003",
      label: "Section",
      byte_size: 1,
    };
    expect(
      isValidSuccessPayload(
        "knowledge.hydrate",
        { spans: [{ handle: entryNul, text: "x" }] },
        {
          kind: "knowledgeHydrate",
          handles: [entryNul, sectionNul],
          negotiated: true,
        },
      ),
    ).toBe(true);
  });

  it("accepts requested spans in request order as a subsequence", async () => {
    const intro = handle("intro", "alpha");
    const body = handle("body", "beta");
    const { client, host } = await dialHydration({
      spans: [{ handle: intro, text: "alpha" }],
    });
    try {
      const result = await client.hydrateKnowledge({
        handles: [intro, body],
      });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      expect(result.value.spans).toEqual([{ handle: intro, text: "alpha" }]);
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects duplicate returned handle identities in a fake success", async () => {
    const intro = handle("intro", "alpha");
    const { client, host } = await dialHydration({
      spans: [
        { handle: intro, text: "alpha" },
        { handle: intro, text: "alpha" },
      ],
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [intro] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a bound request carrying duplicate handle identities", async () => {
    const intro = handle("intro", "alpha");
    const { client, host } = await dialHydration({
      spans: [{ handle: intro, text: "alpha" }],
    });
    try {
      const result = await client.hydrateKnowledge({
        handles: [intro, JSON.parse(JSON.stringify(intro)) as HydrationHandle],
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("accepts a matching span for the requested handle and digest", async () => {
    const intro = handle("intro", "alpha");
    const { client, host } = await dialHydration({
      spans: [{ handle: intro, text: "alpha" }],
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [intro] });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      expect(result.value.spans).toEqual([{ handle: intro, text: "alpha" }]);
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a matching SHA-256 value carrying a non-sha256 tag", () => {
    const intro = handle("intro", "alpha");
    const tagged = {
      ...intro,
      digest: { algorithm: "sha512", value: sha256Hex("alpha") },
    } as unknown as HydrationHandle;
    const accepted = isValidSuccessPayload(
      "knowledge.hydrate",
      { spans: [{ handle: tagged, text: "alpha" }] },
      { kind: "knowledgeHydrate", handles: [tagged], negotiated: true },
    );
    expect(accepted).toBe(false);
  });

  it("rejects a success whose text disagrees with the carried digest", async () => {
    const intro = handle("intro", "alpha");
    const { client, host } = await dialHydration({
      spans: [{ handle: intro, text: "bravo" }],
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [intro] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a success carrying a handle the request never named", async () => {
    const intro = handle("intro", "alpha");
    const { client, host } = await dialHydration({
      spans: [{ handle: handle("body", "alpha"), text: "alpha" }],
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [intro] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects spans that are not a subsequence of the request order", async () => {
    const intro = handle("intro", "alpha");
    const body = handle("body", "beta");
    const { client, host } = await dialHydration({
      spans: [
        { handle: body, text: "beta" },
        { handle: intro, text: "alpha" },
      ],
    });
    try {
      const result = await client.hydrateKnowledge({
        handles: [intro, body],
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a success payload for an unnegotiated session", async () => {
    const intro = handle("intro", "alpha");
    const { client, host } = await dialHydration({
      negotiated: false,
      spans: [{ handle: intro, text: "alpha" }],
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [intro] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });

  it("rejects a signed empty-spans success for an empty typed request", async () => {
    const { client, host } = await dialHydration({ spans: [] });
    try {
      const result = await client.hydrateKnowledge({
        handles: [],
      } as unknown as KnowledgeHydrateRequest);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
    } finally {
      client.close();
      host.close();
    }
  });
});
