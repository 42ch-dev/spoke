import { describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";

import type {
  AssembleRequest,
  ExtractRequest,
  MemoryCandidatesReviewRequest,
  MemoryCaptureRequest,
  MemoryDescribeRequest,
  MemoryExportsGetRequest,
  MemoryImportsStageRequest,
  MemoryReceiptsGetRequest,
  ComputeRequest,
  ConnectHello,
  ConnectInvokeRequest,
  ForkId,
  HostCapabilityManifest,
  HydrationHandle,
  KnowledgeEntry,
  KnowledgeHydrateSpan,
  Principal,
  KnowledgeHydrateRequest,
  KnowledgeViewRequest,
  ProjectRequest,
  Scope,
  ToolDescriptor,
} from "@42ch/spoke-schemas";
import {
  orchestrateExtract,
  SpokeRejectCode,
  spokeOk,
  spokeReject,
  validateManifestTools,
  type BaselinePorts,
  type ExtractionPort,
  type KnowledgeHydrationPort,
  type KnowledgeViewPort,
  type KnowledgeViewSectionCatalog,
  type SpokeReject,
  type SpokeResult,
} from "@42ch/spoke-operations";
import {
  connectRemoteAdapter,
  isConnectInvokeResponse,
  loopbackTransportPair,
  RemoteAdapter,
  type EnvelopeBytes,
  type Transport,
} from "@42ch/spoke-connect/remote";
import {
  asBaselineOnly,
  ToyWorldAdapter,
} from "@42ch/spoke-fixture-toy-world";
import {
  CAPABILITY_KE_EXTRACTION,
  CAPABILITY_SPOKE_KNOWLEDGE_VIEW,
  requiredCapability,
  reservedPrefixOp,
} from "../../src/core/dispatch.js";
import {
  CAPABILITY_KE_OWNERSHIP,
  testActiveServeBudgetWaits,
  validateAssembleRequestPayload,
  validateExtractRequestPayload,
  validateScopeOpPayload,
} from "../../src/remote/responder.js";

import { getPublicKeyEd25519 } from "../../src/crypto.js";
import {
  authenticateInvokeRequest,
  authenticateInvokeResponse,
} from "../../src/core/envelope-auth.js";
import { verifyHelloEd25519 } from "../../src/core/hello.js";
import { generateNonce } from "../../src/core/nonce.js";
import { signHelloEd25519 } from "../../src/core/hello.js";
import {
  goldenWithModulePacksManifest,
  schemaConformantManifest,
} from "../fixtures/golden.js";
import { decodeJsonMessage, encodeJsonMessage } from "../../src/framing.js";
import { derivePeerIdFromEd25519Pubkey } from "../../src/identity.js";
import {
  connectResponder,
  HydrationPortService,
  KNOWLEDGE_OP_HYDRATE,
  knowledgeOnlyServePorts,
  withKnowledge,
  type ConnectResponder,
  type ConnectResponderState,
  type RemoteExtractService,
  type RemoteHydrationService,
  type RemoteKnowledgeFace,
  type RemoteMemoryService,
  type RemoteServePorts,
} from "@42ch/spoke-connect/remote";

const ADMITTED_SCOPE: Scope = { scope_id: "toy-scope-001" };

function knowledgeFaceAdmitting(
  ports: BaselinePorts,
  scope: Scope = ADMITTED_SCOPE,
  onAdmission?: () => void,
  admission?: () => SpokeResult<Scope>,
): RemoteKnowledgeFace {
  return {
    store: {
      getScopedKnowledgeEntry: (_scope, entryId) =>
        ports.getKnowledgeEntry(entryId),
      putScopedKnowledgeEntry: (_scope, entry, expectedBaseRevision) =>
        ports.putKnowledgeEntry(entry, expectedBaseRevision),
      listScopedKnowledgeEntries: (admitted) =>
        ports.listKnowledgeEntries(admitted),
    },
    admission: () => {
      onAdmission?.();
      return admission === undefined ? spokeOk(scope) : admission();
    },
  };
}

function toServePorts(
  ports: BaselinePorts & Partial<RemoteExtractService> & Partial<RemoteMemoryService>,
  admitted?: Scope,
  onAdmission?: () => void,
  knowledgeView?: KnowledgeViewPort,
  knowledgeViewAccessor?: () => KnowledgeViewPort | undefined,
  knowledgeAdmission?: () => SpokeResult<Scope>,
): RemoteServePorts & Partial<RemoteExtractService> & Partial<RemoteMemoryService> {
  return {
    baseline: ports,
    knowledge: knowledgeFaceAdmitting(
      ports,
      admitted ?? ADMITTED_SCOPE,
      onAdmission,
      knowledgeAdmission,
    ),
    extract: ports.extract,
    invoke: ports.invoke,
    ...(knowledgeViewAccessor !== undefined
      ? { asKnowledgeView: knowledgeViewAccessor }
      : knowledgeView !== undefined
        ? { asKnowledgeView: () => knowledgeView }
        : {}),
  };
}

function seed(base: number): Uint8Array {
  return Uint8Array.from({ length: 32 }, (_, i) => base + i);
}

const ADD_DESCRIPTOR: ToolDescriptor = {
  schema_version: 1,
  capability_id: "tools.math.add",
  op: "tools.math.add",
  description: "Add two numbers",
  input: {},
  output: {},
};

const ECHO_DESCRIPTOR: ToolDescriptor = {
  schema_version: 1,
  capability_id: "tools.echo.echo",
  op: "tools.echo.echo",
  description: "Echo the arguments back",
  input: {},
  output: {},
};

const BOOM_DESCRIPTOR: ToolDescriptor = {
  schema_version: 1,
  capability_id: "tools.echo.boom",
  op: "tools.echo.boom",
  description: "Handler that throws",
  input: {},
  output: {},
};

function toolManifest(hostId: string): HostCapabilityManifest {
  return {
    ...schemaConformantManifest(),
    host_id: hostId,
    namespaces: ["toy_world", "math", "echo"],
    capabilities: [
      "spoke-baseline",
      "spoke-knowledge",
      "tools.math.add",
      "tools.echo.echo",
      "tools.echo.boom",
    ],
    tools: [ADD_DESCRIPTOR, ECHO_DESCRIPTOR, BOOM_DESCRIPTOR],
  };
}

function addHandler(calls: { args: Record<string, unknown> }[]): {
  (args: Record<string, unknown>): Promise<SpokeResult<unknown>>;
} {
  return async (args) => {
    calls.push({ args });
    return spokeOk({ sum: (args.a as number) + (args.b as number) });
  };
}

interface DialResponderOptions {
  clientManifest?: HostCapabilityManifest;
  responderManifest?: HostCapabilityManifest;
  ports?: BaselinePorts &
    Partial<RemoteExtractService> &
    Partial<RemoteMemoryService>;
  admittedScope?: Scope;
  onAdmission?: () => void;
  knowledgeView?: KnowledgeViewPort;
  knowledgeViewAccessor?: () => KnowledgeViewPort | undefined;
  knowledgeAdmission?: () => SpokeResult<Scope>;
  hydration?: RemoteHydrationService;
  responderTimeoutMs?: number;
  clientTimeoutMs?: number;
  clientTransport?: (clientEnd: Transport) => Transport;
  responderTransport?: (serverEnd: Transport) => Transport;
}

async function dialWithResponder(
  options: DialResponderOptions = {},
): Promise<{
  responder: ConnectResponder;
  client: RemoteAdapter;
  pair: ReturnType<typeof loopbackTransportPair>;
  peerIdResponder: string;
  peerIdClient: string;
  seedClient: Uint8Array;
}> {
  const seedResponder = seed(0xa0);
  const seedClient = seed(0x10);
  const pubkeyResponder = getPublicKeyEd25519(seedResponder);
  const pubkeyClient = getPublicKeyEd25519(seedClient);
  const peerIdResponder = derivePeerIdFromEd25519Pubkey(pubkeyResponder);
  const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);

  const clientManifest = options.clientManifest ?? toolManifest("test-client");
  const responderManifest =
    options.responderManifest ?? toolManifest("test-responder");
  for (const manifest of [clientManifest, responderManifest]) {
    const validated = validateManifestTools(manifest);
    expect(validated.ok, `manifest tools must validate: ${manifest.host_id}`).toBe(
      true,
    );
  }

  const pair = loopbackTransportPair();
  const responder = await connectResponder({
    transport: options.responderTransport?.(pair.server) ?? pair.server,
    identity: { seed: seedResponder },
    manifest: responderManifest,
    allowlist: [peerIdClient],
    peerKeys: { [peerIdClient]: pubkeyClient },
    ports:
      options.ports &&
      {
        ...toServePorts(
          options.ports,
          options.admittedScope,
          options.onAdmission,
          options.knowledgeView,
          options.knowledgeViewAccessor,
          options.knowledgeAdmission,
        ),
        ...(options.hydration !== undefined
          ? { asHydration: () => options.hydration }
          : {}),
      },
    invokeTimeoutMs: options.responderTimeoutMs,
  });
  const client = await connectRemoteAdapter({
    transport: options.clientTransport?.(pair.client) ?? pair.client,
    localIdentity: { seed: seedClient },
    localManifest: clientManifest,
    remotePubkey: pubkeyResponder,
    allowlist: [peerIdResponder],
    invokeTimeoutMs: options.clientTimeoutMs,
  });
  return { responder, client, pair, peerIdResponder, peerIdClient, seedClient };
}

function decodeWire(bytes: EnvelopeBytes): Record<string, unknown> {
  return decodeJsonMessage(bytes) as Record<string, unknown>;
}

function delay(ms: number): Promise<void> {
  return new Promise<void>((resolve) => {
    setTimeout(resolve, ms);
  });
}

async function untilState(
  target: { state: ConnectResponderState | string },
  state: string,
  what: string,
): Promise<void> {
  const deadline = Date.now() + 5000;
  while (target.state !== state) {
    if (Date.now() >= deadline) {
      throw new Error(`${what} never reached ${state} (state ${target.state})`);
    }
    await delay(10);
  }
}

const textEncoder = new TextEncoder();

function encodeEnvelope(doc: unknown): EnvelopeBytes {
  return textEncoder.encode(encodeJsonMessage(doc));
}

function decodeEnvelope(bytes: EnvelopeBytes): unknown {
  return decodeJsonMessage(bytes);
}

function recordWireResponses(): {
  transport: (end: Transport) => Transport;
  responses: unknown[];
} {
  const responses: unknown[] = [];
  return {
    responses,
    transport: (end) => ({
      send: (bytes) => end.send(bytes),
      recv: async () => {
        const bytes = await end.recv();
        responses.push(decodeEnvelope(bytes));
        return bytes;
      },
      close: () => end.close?.(),
    }),
  };
}

async function startRawResponder(options: {
  ports?: BaselinePorts | null;
  manifest?: HostCapabilityManifest;
  invokeTimeoutMs?: number;
  hydration?: RemoteHydrationService;
} = {}): Promise<{
  responder: ConnectResponder;
  clientEnd: Transport;
  seedClient: Uint8Array;
  pubkeyResponder: Uint8Array;
  peerIdResponder: string;
  peerIdClient: string;
}> {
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
    manifest: options.manifest ?? toolManifest("test-responder"),
    allowlist: [peerIdClient],
    peerKeys: { [peerIdClient]: pubkeyClient },
    ports:
      options.ports === null
        ? undefined
        : {
            ...toServePorts(
              options.ports ?? ToyWorldAdapter.withCommittedFixtures(),
            ),
            ...(options.hydration !== undefined
              ? { asHydration: () => options.hydration }
              : {}),
          },
    invokeTimeoutMs: options.invokeTimeoutMs,
  });
  return {
    responder,
    clientEnd: pair.client,
    seedClient,
    pubkeyResponder,
    peerIdResponder,
    peerIdClient,
  };
}

async function rawHandshake(
  client: Transport,
  options: {
    seed: Uint8Array;
    manifest: HostCapabilityManifest;
    pubkeyResponder: Uint8Array;
    peerIdResponder: string;
  },
): Promise<{ session_id: string }> {
  const initiatorNonce = generateNonce();
  await client.send(
    encodeEnvelope(
      await signHelloEd25519(options.seed, initiatorNonce, options.manifest),
    ),
  );
  const serverHello = decodeEnvelope(await client.recv()) as ConnectHello;
  await verifyHelloEd25519(
    options.pubkeyResponder,
    options.peerIdResponder,
    serverHello,
    initiatorNonce,
  );
  const sessionDoc = decodeEnvelope(await client.recv()) as {
    session_id: string;
  };
  return { session_id: sessionDoc.session_id };
}

async function signInvokeRequest(
  seed: Uint8Array,
  request: {
    session_id: string;
    sequence: number;
    request_id: string;
    op: string;
    payload: unknown;
  },
): Promise<ConnectInvokeRequest> {
  return authenticateInvokeRequest(seed, request);
}

const MIRA_ENTRY_ID = "kb_tw_mira";

describe("connectResponder handshake and session", () => {
  it(
    "establishes a session with a real connectRemoteAdapter dial (discovery after auth)",
    async () => {
      const { responder, client, peerIdResponder, peerIdClient } =
        await dialWithResponder();
      try {
        expect(responder.state).toBe("Established");
        expect(client.state).toBe("Established");
        expect(responder.sessionId.length).toBeGreaterThan(0);
        expect(responder.sessionId).toBe(client.sessionId);
        expect(responder.remotePeerId).toBe(peerIdClient);
        expect(client.remotePeerId).toBe(peerIdResponder);
        expect(responder.remoteManifest).toEqual(toolManifest("test-client"));
        expect(responder.remoteManifest.tools?.map((t) => t.capability_id)).toEqual([
          "tools.math.add",
          "tools.echo.echo",
          "tools.echo.boom",
        ]);
        expect(client.remoteManifest).toEqual(toolManifest("test-responder"));
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "caches a known module_packs manifest and rejects an unknown member on the production dial",
    async () => {
      // I-000257: the TS dial runs no schema validation, so the production
      // handshake must cache the wire host verbatim — checking the parsed
      // value the guard/verifier saw would stay green even if the dial path
      // stripped members before `#establish` or the getter stopped returning
      // the stored host.
      const known = goldenWithModulePacksManifest();
      const unknown = {
        ...known,
        module_packs: { ...(known.module_packs ?? {}), future_pack: [7] },
        future_member: true,
      };
      const knownDial = await dialWithResponder({ responderManifest: known });
      try {
        expect(knownDial.client.state).toBe("Established");
        expect(knownDial.client.remoteManifest).toEqual(known);
        expect(knownDial.client.remoteManifest.module_packs?.participant).toEqual(
          [1],
        );
      } finally {
        knownDial.client.close();
        knownDial.responder.close();
      }

      const raw = await startRawResponder({ manifest: unknown });
      let failedClient: RemoteAdapter | undefined;
      const originalClose = RemoteAdapter.prototype.close;
      const closeSpy = vi
        .spyOn(RemoteAdapter.prototype, "close")
        .mockImplementation(function (this: RemoteAdapter) {
          failedClient = this;
          originalClose.call(this);
        });
      try {
        await expect(
          connectRemoteAdapter({
            transport: raw.clientEnd,
            localIdentity: { seed: raw.seedClient },
            localManifest: toolManifest("test-client"),
            remotePubkey: raw.pubkeyResponder,
            allowlist: [raw.peerIdResponder],
          }),
        ).rejects.toThrowError(
          expect.objectContaining({
            code: "handshake_failed",
            message: expect.stringContaining("future_member"),
          }),
        );
        const closedClient = failedClient;
        if (closedClient === undefined) {
          throw new Error("expected the failed dial to close its client adapter");
        }
        expect(closedClient.state).toBe("Closed");
        expect(() => closedClient.remoteManifest).toThrow(/not established/);
      } finally {
        closeSpy.mockRestore();
        raw.responder.close();
      }
    },
    15000,
  );

  it(
    "rejects a non-allowlisted peer during the handshake (fail-closed)",
    async () => {
      const seedStranger = seed(0x70);
      const pair = loopbackTransportPair();
      const seedResponder = seed(0xa0);
      const pubkeyResponder = getPublicKeyEd25519(seedResponder);
      const peerIdResponder = derivePeerIdFromEd25519Pubkey(pubkeyResponder);
      const peerIdStranger = derivePeerIdFromEd25519Pubkey(
        getPublicKeyEd25519(seedStranger),
      );
      const strangerManifest: HostCapabilityManifest = {
        ...toolManifest("test-stranger"),
        host_id: "test-stranger",
      };
      const responder = await connectResponder({
        transport: pair.server,
        identity: { seed: seedResponder },
        manifest: toolManifest("test-responder"),
        allowlist: [peerIdStranger],
        peerKeys: {
          [peerIdStranger]: getPublicKeyEd25519(seedStranger),
        },
        ports: { baseline: new ToyWorldAdapter() },
      });
      try {
        await expect(
          connectRemoteAdapter({
            transport: pair.client,
            localIdentity: { seed: seed(0x10) },
            localManifest: strangerManifest,
            remotePubkey: pubkeyResponder,
            allowlist: [peerIdResponder],
          }),
        ).rejects.toThrow();
        await untilState(responder, "Closed", "responder");
      } finally {
        responder.close();
      }
    },
    15000,
  );
});

describe("connectResponder port serving (D4 catalogue)", () => {
  it(
    "round-trips port.* ops through the responder into the injected BaselinePorts",
    async () => {
      const { responder, client } = await dialWithResponder({
        ports: ToyWorldAdapter.withCommittedFixtures(),
      });
      try {
        const mira = await client.getKnowledgeEntry(MIRA_ENTRY_ID);
        expect(mira.ok).toBe(true);
        if (mira.ok) {
          expect(mira.value.entry_id).toBe(MIRA_ENTRY_ID);
        }

        const compass: KnowledgeEntry = {
          schema_version: 1,
          entry_id: "test-harbor/item/compass",
          entry_type: "item",
          canonical_name: "Compass",
          status: "provisional",
          body: { summary: "A brass compass." },
          extensions: {},
        };
        const created = await client.putKnowledgeEntry(compass, null);
        expect(created.ok).toBe(true);
        if (created.ok) {
          expect(created.value.entry_id).toBe(compass.entry_id);
        }
        const updated = await client.putKnowledgeEntry(
          { ...compass, status: "confirmed" },
          0,
        );
        expect(updated.ok).toBe(true);
        if (updated.ok) {
          expect(updated.value.status).toBe("confirmed");
        }

        const conflicted = await client.putKnowledgeEntry(compass, null);
        expect(conflicted.ok).toBe(false);
        if (!conflicted.ok) {
          expect(conflicted.code).toBe(SpokeRejectCode.REVISION_CONFLICT);
        }

        const listed = await client.listKnowledgeEntries({
          scope_id: "toy-scope-001",
        });
        expect(listed.ok).toBe(true);
        if (listed.ok) {
          expect(
            listed.value.some((entry) => entry.entry_id === compass.entry_id),
          ).toBe(true);
        }

        const peers = await client.listPeerHostCapabilityManifests();
        expect(peers.ok).toBe(true);
        if (peers.ok) {
          expect(peers.value.map((m) => m.host_id)).toEqual(["host_tw_peer"]);
        }

        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "validates the nullable relation.put CAS fence before the provider (qc1 F-004)",
    async () => {
      const baseline = asBaselineOnly(ToyWorldAdapter.withCommittedFixtures());
      const bases: (number | null)[] = [];
      const ports: BaselinePorts = {
        ...baseline,
        putRelation: async (relation, expectedBaseRevision) => {
          bases.push(expectedBaseRevision);
          return spokeOk(relation);
        },
      };
      const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
        await startRawResponder({ ports });
      try {
        const { session_id: sessionId } = await rawHandshake(clientEnd, {
          seed: seedClient,
          manifest: toolManifest("test-client"),
          pubkeyResponder,
          peerIdResponder,
        });
        const relation = {
          schema_version: 1,
          relation_id: "rel_boundary",
          relation_type: "related_to",
          from_id: "kb_from",
          to_id: "kb_to",
          extensions: {},
        };
        const accepted = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "relation-put-ceiling",
          op: "port.relation.put",
          payload: { relation, expected_base_revision: 2 ** 53 },
        });
        await clientEnd.send(encodeEnvelope(accepted));
        const acceptedResponse = decodeEnvelope(await clientEnd.recv()) as {
          error?: unknown;
        };
        expect(acceptedResponse.error).toBeUndefined();
        expect(bases).toEqual([2 ** 53]);

        const refused = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 1,
          request_id: "relation-put-over-ceiling",
          op: "port.relation.put",
          payload: { relation, expected_base_revision: 1e20 },
        });
        await clientEnd.send(encodeEnvelope(refused));
        const refusedResponse = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string };
        };
        expect(refusedResponse.error.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(bases).toEqual([2 ** 53]);

        const badRevision = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 2,
          request_id: "relation-put-bad-revision",
          op: "port.relation.put",
          payload: {
            relation: { ...relation, revision: 1e20 },
            expected_base_revision: 0,
          },
        });
        await clientEnd.send(encodeEnvelope(badRevision));
        const badRevisionResponse = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string };
        };
        expect(badRevisionResponse.error.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(bases).toEqual([2 ** 53]);

        const missingCas = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 3,
          request_id: "relation-put-missing-cas",
          op: "port.relation.put",
          payload: { relation },
        });
        await clientEnd.send(encodeEnvelope(missingCas));
        const missingCasResponse = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string };
        };
        expect(missingCasResponse.error.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(bases).toEqual([2 ** 53]);
      } finally {
        responder.close();
      }
    },
    15000,
  );

  it(
    "answers an unknown port method with the dispatch-deny branch (op_unsupported)",
    async () => {
      const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
        await startRawResponder();
      try {
        const { session_id: sessionId } = await rawHandshake(clientEnd, {
          seed: seedClient,
          manifest: toolManifest("test-client"),
          pubkeyResponder,
          peerIdResponder,
        });
        const unknownOp = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "unknown-port-op",
          op: "port.nope",
          payload: {},
        });
        await clientEnd.send(encodeEnvelope(unknownOp));
        const response = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string; message: string };
          signature: string;
        };
        expect(response.error.code).toBe("op_unsupported");
        expect(response.error.message).toContain("port.nope");
        expect(response.signature).toHaveLength(86);
      } finally {
        responder.close();
      }
    },
    15000,
  );

  it(
    "denies port.* invokes with the dispatch-deny branch when ports are absent",
    async () => {
      const { responder, client } = await dialWithResponder();
      try {
        const result = await client.getKnowledgeEntry(MIRA_ENTRY_ID);
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("no ports face configured"),
          details: { wire_code: "op_unsupported" },
        });
        expect(responder.state).toBe("Established");
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );
});

describe("connectResponder optional-port serving (gate → probe → serve/deny)", () => {
  function optionalManifest(hostId: string): HostCapabilityManifest {
    return {
      ...toolManifest(hostId),
      capabilities: [
        ...toolManifest(hostId).capabilities,
        "l2-computable",
        "l5-fork",
      ],
    };
  }

  const fullPorts = () => ToyWorldAdapter.withCommittedFixtures();

  const optionalDial = () =>
    dialWithResponder({
      ports: fullPorts(),
      clientManifest: optionalManifest("test-client"),
      responderManifest: optionalManifest("test-responder"),
    });

  it(
    "round-trips project through the responder (port.computable.project, snake_case payload) while baseline serving stays green",
    async () => {
      const { responder, client } = await optionalDial();
      try {
        const mira = await client.getKnowledgeEntry(MIRA_ENTRY_ID);
        expect(mira.ok).toBe(true);
        if (mira.ok) {
          expect(mira.value.entry_id).toBe(MIRA_ENTRY_ID);
        }

        const request: ProjectRequest = {
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          state: { tide_level: 2.1, cargo_tons: 40 },
        };
        const result = await client.project(request);
        expect(result.ok).toBe(true);
        if (result.ok) {
          expect(result.value).toEqual({
            session_id: "sess_tw_dawn_arrival",
            entry_id: "kb_tw_harbor",
            computable: { tide_level: 2.4, cargo_tons: 38 },
          });
        }
        expect(responder.state).toBe("Established");
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "round-trips compute through the responder (port.computable.compute, settle response carries state)",
    async () => {
      const { responder, client } = await optionalDial();
      try {
        const request: ComputeRequest = {
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          computable: { tide_level: 2.5, cargo_tons: 37 },
          settle: true,
        };
        const result = await client.compute(request);
        expect(result.ok).toBe(true);
        if (result.ok) {
          expect(result.value).toEqual({
            session_id: "sess_tw_dawn_arrival",
            entry_id: "kb_tw_harbor",
            computable: { tide_level: 2.5, cargo_tons: 37 },
            state: { tide_level: 2.5, cargo_tons: 37 },
          });
        }
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "round-trips listForkTimelineEvents through the responder (port.fork.list_timeline_events, fork_id-scoped)",
    async () => {
      const { responder, client } = await optionalDial();
      try {
        const scope: Scope & { fork_id: ForkId } = {
          scope_id: "pkt_tw_scope",
          fork_id: "fork_tw_storm_branch",
        };
        const result = await client.listForkTimelineEvents(scope);
        expect(result.ok).toBe(true);
        if (result.ok) {
          expect(result.value).toHaveLength(1);
          expect(result.value[0]).toMatchObject({
            timeline_event_id: "evt_tw_harbor_storm_delay",
            fork_id: "fork_tw_storm_branch",
          });
        }
        const empty = await client.listForkTimelineEvents({
          scope_id: "pkt_tw_scope",
          fork_id: "fork_tw_unknown",
        });
        expect(empty.ok).toBe(true);
        if (empty.ok) {
          expect(empty.value).toEqual([]);
        }
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "denies port.computable.project when l2-computable is not negotiated (gate deny → op_unsupported → CAPABILITY_PORT_MISSING + wire_code)",
    async () => {
      const { responder, client } = await dialWithResponder({
        ports: fullPorts(),
      });
      try {
        const request: ProjectRequest = {
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          state: { tide_level: 2.1, cargo_tons: 40 },
        };
        const result = await client.project(request);
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("not authorized"),
          details: { wire_code: "op_unsupported" },
        });
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "denies port.computable.compute when l2-computable is not negotiated (gate deny → op_unsupported → CAPABILITY_PORT_MISSING + wire_code)",
    async () => {
      const { responder, client } = await dialWithResponder({
        ports: fullPorts(),
      });
      try {
        const request: ComputeRequest = {
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          computable: { tide_level: 2.5, cargo_tons: 37 },
          settle: true,
        };
        const result = await client.compute(request);
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("not authorized"),
          details: { wire_code: "op_unsupported" },
        });
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "denies port.fork.list_timeline_events when l5-fork is not negotiated (gate deny → op_unsupported → CAPABILITY_PORT_MISSING + wire_code)",
    async () => {
      const { responder, client } = await dialWithResponder({
        ports: fullPorts(),
      });
      try {
        const scope: Scope & { fork_id: ForkId } = {
          scope_id: "pkt_tw_scope",
          fork_id: "fork_tw_storm_branch",
        };
        const result = await client.listForkTimelineEvents(scope);
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("not authorized"),
          details: { wire_code: "op_unsupported" },
        });
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "denies all three optional ops when the capability is declared but the provider is baseline-only (probe deny → op_unsupported → CAPABILITY_PORT_MISSING + wire_code)",
    async () => {
      const { responder, client } = await dialWithResponder({
        ports: asBaselineOnly(ToyWorldAdapter.withCommittedFixtures()),
        clientManifest: optionalManifest("test-client"),
        responderManifest: optionalManifest("test-responder"),
      });
      try {
        const projectResult = await client.project({
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          state: { tide_level: 2.1, cargo_tons: 40 },
        });
        expect(projectResult).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining(
            "requires optional port method project",
          ),
          details: { wire_code: "op_unsupported" },
        });

        const computeResult = await client.compute({
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          computable: { tide_level: 2.5, cargo_tons: 37 },
          settle: true,
        });
        expect(computeResult).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining(
            "requires optional port method compute",
          ),
          details: { wire_code: "op_unsupported" },
        });

        const forkResult = await client.listForkTimelineEvents({
          scope_id: "pkt_tw_scope",
          fork_id: "fork_tw_storm_branch",
        });
        expect(forkResult).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining(
            "requires optional port method listForkTimelineEvents",
          ),
          details: { wire_code: "op_unsupported" },
        });

        const mira = await client.getKnowledgeEntry(MIRA_ENTRY_ID);
        expect(mira.ok).toBe(true);
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "serves computable ops and probe-denies fork ops on a mixed composite (computable face present, fork face absent)",
    async () => {
      const full = ToyWorldAdapter.withCommittedFixtures();
      const mixedComposite = {
        ...asBaselineOnly(full),
        project: (request: ProjectRequest) => full.project(request),
        compute: (request: ComputeRequest) => full.compute(request),
      };
      const { responder, client } = await dialWithResponder({
        ports: mixedComposite,
        clientManifest: optionalManifest("test-client"),
        responderManifest: optionalManifest("test-responder"),
      });
      try {
        const projectResult = await client.project({
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          state: { tide_level: 2.1, cargo_tons: 40 },
        });
        expect(projectResult.ok).toBe(true);
        const forkResult = await client.listForkTimelineEvents({
          scope_id: "pkt_tw_scope",
          fork_id: "fork_tw_storm_branch",
        });
        expect(forkResult).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining(
            "requires optional port method listForkTimelineEvents",
          ),
          details: { wire_code: "op_unsupported" },
        });
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );
});

describe("connectResponder reverse invoke (invokeTool)", () => {
  it(
    "issues a reverse invoke served by the dialer's registered handler (signed result)",
    async () => {
      const calls: { args: Record<string, unknown> }[] = [];
      const { responder, client } = await dialWithResponder();
      try {
        client.registerToolHandler("tools.math.add", addHandler(calls));
        const result = await responder.invokeTool("tools.math.add", {
          a: 2,
          b: 3,
        });
        expect(result).toEqual({ ok: true, value: { sum: 5 } });
        expect(calls).toEqual([{ args: { a: 2, b: 3 } }]);
        expect(responder.state).toBe("Established");
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "maps a deny (no handler) to CAPABILITY_PORT_MISSING with the wire code preserved",
    async () => {
      const { responder, client } = await dialWithResponder();
      try {
        const result = await responder.invokeTool("tools.math.add", {
          a: 1,
          b: 2,
        });
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("no handler registered"),
          details: { wire_code: "op_unsupported" },
        });
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "maps a deny (not negotiated) to CAPABILITY_PORT_MISSING (dispatch gate)",
    async () => {
      const noTools: HostCapabilityManifest = {
        ...schemaConformantManifest(),
        host_id: "test-client",
        capabilities: ["spoke-baseline"],
      };
      const { responder, client } = await dialWithResponder({
        clientManifest: noTools,
      });
      try {
        const result = await responder.invokeTool("tools.math.add", {
          a: 1,
          b: 2,
        });
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("not authorized"),
          details: { wire_code: "op_unsupported" },
        });
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "fails fast with INVALID_INPUT on a non-tool capability id (invokeTool grammar gate)",
    async () => {
      const { responder, client } = await dialWithResponder();
      try {
        const result = await responder.invokeTool("spoke-baseline", {});
        expect(result).toEqual({
          ok: false,
          code: SpokeRejectCode.INVALID_INPUT,
          message: expect.stringContaining('must start with "tools." prefix'),
          details: { capability_id: "spoke-baseline" },
        });
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "rejects a reverse invokeTool whose dialer success payload lacks a result key (INTERNAL_ERROR kind transport)",
    async () => {
      const malformedPayloads: Record<string, unknown>[] = [
        {},
        { not_result: 1 },
      ];
      let served = 0;
      const { responder, client, seedClient } = await dialWithResponder({
        clientTransport: (clientEnd) => ({
          send: async (envelope) => {
            const doc = decodeWire(envelope);
            if (isConnectInvokeResponse(doc)) {
              const payload = malformedPayloads[served];
              if (payload !== undefined) {
                served += 1;
                await clientEnd.send(
                  encodeEnvelope(
                    await authenticateInvokeResponse(seedClient, {
                      session_id: doc.session_id,
                      sequence: doc.sequence,
                      request_id: doc.request_id,
                      payload,
                    }),
                  ),
                );
                return;
              }
            }
            await clientEnd.send(envelope);
          },
          recv: () => clientEnd.recv(),
          close: () => clientEnd.close?.(),
        }),
      });
      try {
        client.registerToolHandler("tools.math.add", addHandler([]));
        for (const malformed of malformedPayloads) {
          const result = await responder.invokeTool("tools.math.add", {
            a: 1,
            b: 2,
          });
          expect(result).toEqual({
            ok: false,
            code: SpokeRejectCode.INTERNAL_ERROR,
            message: expect.stringContaining("payload decode failed"),
            details: { kind: "transport" },
          });
          expect(responder.state).toBe("Established");
          expect(client.state).toBe("Established");
        }
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "times out the waiter without closing the session (waiter-only timeout)",
    async () => {
      const { responder, client } = await dialWithResponder({
        responderTimeoutMs: 100,
      });
      try {
        client.registerToolHandler(
          "tools.echo.boom",
          () => new Promise<never>(() => {}),
        );
        const timedOut = await responder.invokeTool("tools.echo.boom", {});
        expect(timedOut).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("timed out after 100ms"),
          details: { kind: "timeout" },
        });
        client.registerToolHandler("tools.math.add", async (args) =>
          spokeOk({ sum: (args.a as number) + (args.b as number) }),
        );
        const retry = await responder.invokeTool("tools.math.add", {
          a: 40,
          b: 2,
        });
        expect(retry).toEqual({ ok: true, value: { sum: 42 } });
        expect(responder.state).toBe("Established");
        expect(client.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "closes the session when a timed-out queued reverse invoke's send is skipped (poison-close mirror)",
    async () => {
      const sentSequences: number[] = [];
      let firstSendDelayed = false;
      const { responder, client } = await dialWithResponder({
        responderTimeoutMs: 100,
        responderTransport: (serverEnd) => ({
          send: async (envelope) => {
            const doc = decodeWire(envelope);
            if ("op" in doc) {
              if (!firstSendDelayed) {
                firstSendDelayed = true;
                await delay(200);
              }
              sentSequences.push(doc.sequence as number);
            }
            await serverEnd.send(envelope);
          },
          recv: () => serverEnd.recv(),
          close: () => serverEnd.close?.(),
        }),
      });
      try {
        client.registerToolHandler("tools.math.add", async (args) =>
          spokeOk({ sum: (args.a as number) + (args.b as number) }),
        );
        const [first, second] = await Promise.all([
          responder.invokeTool("tools.math.add", { a: 1, b: 2 }),
          responder.invokeTool("tools.math.add", { a: 3, b: 4 }),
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
        await untilState(responder, "Closed", "responder");
        expect(sentSequences).toEqual([0]);
        const after = await responder.invokeTool("tools.math.add", {
          a: 5,
          b: 6,
        });
        expect(after).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: expect.stringContaining("connect session is not established"),
          details: { kind: "session_closed" },
        });
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );
});

describe("connectResponder forward tool serving", () => {
  it(
    "serves a forward invokeTool from the dialer through a registered handler",
    async () => {
      const responderCalls: { args: Record<string, unknown> }[] = [];
      const { responder, client } = await dialWithResponder();
      try {
        responder.registerToolHandler("tools.math.add", addHandler(responderCalls));
        const result = await client.invokeTool("tools.math.add", {
          a: 21,
          b: 21,
        });
        expect(result).toEqual({ ok: true, value: { sum: 42 } });
        expect(responderCalls).toEqual([{ args: { a: 21, b: 21 } }]);
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "keeps the error path for a tools.* invoke whose any-JSON payload is null",
    async () => {
      const responderCalls: { args: Record<string, unknown> }[] = [];
      const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
        await startRawResponder();
      try {
        responder.registerToolHandler("tools.math.add", addHandler(responderCalls));
        const { session_id: sessionId } = await rawHandshake(clientEnd, {
          seed: seedClient,
          manifest: toolManifest("test-client"),
          pubkeyResponder,
          peerIdResponder,
        });
        const nullPayload = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "null-payload-tool-invoke",
          op: "tools.math.add",
          payload: null,
        });
        await clientEnd.send(encodeEnvelope(nullPayload));
        const response = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string; message: string };
          payload?: unknown;
        };
        expect(response.error.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(response.error.message).toContain("invoke failed");
        expect(response).not.toHaveProperty("payload");
        expect(responderCalls).toEqual([]);
        expect(responder.state).toBe("Established");
      } finally {
        responder.close();
      }
    },
    15000,
  );

  it(
    "answers the error branch when a served handler throws, without loop damage",
    async () => {
      const boomCalls: string[] = [];
      const { responder, client } = await dialWithResponder();
      try {
        responder.registerToolHandler("tools.echo.boom", async () => {
          boomCalls.push("boom");
          throw new Error("provider exploded");
        });
        const thrown = await client.invokeTool("tools.echo.boom", {});
        expect(thrown).toEqual({
          ok: false,
          code: SpokeRejectCode.INTERNAL_ERROR,
          message: "provider exploded",
        });
        expect(boomCalls).toEqual(["boom"]);
        responder.registerToolHandler("tools.math.add", async (args) =>
          spokeOk({ sum: (args.a as number) + (args.b as number) }),
        );
        const healthy = await client.invokeTool("tools.math.add", { a: 40, b: 2 });
        expect(healthy).toEqual({ ok: true, value: { sum: 42 } });
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );

  it(
    "rejects registerToolHandler for a non-tool capability id (grammar gate)",
    async () => {
      const { responder, client } = await dialWithResponder();
      try {
        expect(() =>
          responder.registerToolHandler("spoke-baseline", async () =>
            spokeOk({}),
          ),
        ).toThrow(/must start with "tools." prefix/);
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );
});

describe("connectResponder carried-over demo behaviors", () => {
  it(
    "fails closed on an empty capabilities intersection (no snapshot)",
    async () => {
      const clientOnly: HostCapabilityManifest = {
        ...schemaConformantManifest(),
        host_id: "test-client",
        namespaces: ["toy_world"],
        capabilities: ["client-only-capability"],
      };
      const responderOnly: HostCapabilityManifest = {
        ...schemaConformantManifest(),
        host_id: "test-responder",
        namespaces: ["toy_world"],
        capabilities: ["responder-only-capability"],
      };
      const seedResponder = seed(0xa0);
      const seedClient = seed(0x10);
      const pubkeyResponder = getPublicKeyEd25519(seedResponder);
      const pubkeyClient = getPublicKeyEd25519(seedClient);
      const peerIdResponder = derivePeerIdFromEd25519Pubkey(pubkeyResponder);
      const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);
      const pair = loopbackTransportPair();
      const sent: Record<string, unknown>[] = [];
      const responder = await connectResponder({
        transport: sentCapture(sent)(pair.server),
        identity: { seed: seedResponder },
        manifest: responderOnly,
        allowlist: [peerIdClient],
        peerKeys: { [peerIdClient]: pubkeyClient },
      });
      try {
        await expect(
          connectRemoteAdapter({
            transport: pair.client,
            localIdentity: { seed: seedClient },
            localManifest: clientOnly,
            remotePubkey: pubkeyResponder,
            allowlist: [peerIdResponder],
          }),
        ).rejects.toThrow();
        await untilState(responder, "Closed", "responder");
        expect(
          sent.filter((frame) => "negotiated_capabilities" in frame),
        ).toEqual([]);
      } finally {
        responder.close();
      }
    },
    15000,
  );

  it(
    "closes the connection on an unparseable inbound frame",
    async () => {
      const { responder, client, pair } = await dialWithResponder();
      try {
        await pair.client.send(new TextEncoder().encode("not json {{{"));
        await untilState(responder, "Closed", "responder");
        await untilState(client, "Closed", "client");
      } finally {
        client.close();
        responder.close();
      }
    },
    15000,
  );
});

describe("connectResponder per-invoke gate (peek → verify → advance)", () => {
  it(
    "rejects a sequence-gap invoke with invalid_sequence and does NOT advance the counter",
    async () => {
      const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
        await startRawResponder();
      try {
        const { session_id: sessionId } = await rawHandshake(clientEnd, {
          seed: seedClient,
          manifest: toolManifest("test-client"),
          pubkeyResponder,
          peerIdResponder,
        });
        const gap = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 5,
          request_id: "seq-gap",
          op: "port.knowledge.get",
          payload: { entry_id: MIRA_ENTRY_ID },
        });
        await clientEnd.send(encodeEnvelope(gap));
        const rejection = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string };
        };
        expect(rejection.error.code).toBe("invalid_sequence");

        const valid = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "valid-after-gap",
          op: "port.knowledge.get",
          payload: { entry_id: MIRA_ENTRY_ID },
        });
        await clientEnd.send(encodeEnvelope(valid));
        const okResponse = decodeEnvelope(await clientEnd.recv()) as {
          payload: { entry_id: string };
        };
        expect(okResponse.payload.entry_id).toBe(MIRA_ENTRY_ID);
      } finally {
        responder.close();
      }
    },
    15000,
  );

  it(
    "answers invalid_sequence for a present but non-numeric sequence (deny observability)",
    async () => {
      const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
        await startRawResponder();
      try {
        const { session_id: sessionId } = await rawHandshake(clientEnd, {
          seed: seedClient,
          manifest: toolManifest("test-client"),
          pubkeyResponder,
          peerIdResponder,
        });
        const malformed = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: "5" as unknown as number,
          request_id: "non-numeric-seq",
          op: "port.knowledge.get",
          payload: { entry_id: MIRA_ENTRY_ID },
        });
        await clientEnd.send(encodeEnvelope(malformed));
        const rejection = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string };
        };
        expect(rejection.error.code).toBe("invalid_sequence");

        const valid = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "valid-after-non-numeric",
          op: "port.knowledge.get",
          payload: { entry_id: MIRA_ENTRY_ID },
        });
        await clientEnd.send(encodeEnvelope(valid));
        const okResponse = decodeEnvelope(await clientEnd.recv()) as {
          payload: { entry_id: string };
        };
        expect(okResponse.payload.entry_id).toBe(MIRA_ENTRY_ID);
      } finally {
        responder.close();
      }
    },
    15000,
  );

  it(
    "rejects a tampered invoke with auth_failed and does NOT advance the counter",
    async () => {
      const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
        await startRawResponder();
      try {
        const { session_id: sessionId } = await rawHandshake(clientEnd, {
          seed: seedClient,
          manifest: toolManifest("test-client"),
          pubkeyResponder,
          peerIdResponder,
        });
        const tampered = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "tampered",
          op: "port.knowledge.get",
          payload: { entry_id: MIRA_ENTRY_ID },
        });
        (tampered.payload as Record<string, unknown>).tampered = true;
        await clientEnd.send(encodeEnvelope(tampered));
        const rejection = decodeEnvelope(await clientEnd.recv()) as {
          error: { code: string; details?: Record<string, unknown> };
        };
        expect(rejection.error.code).toBe("auth_failed");
        expect(rejection.error.details?.kind).toBe("envelope_auth_invalid");

        const retry = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "valid-after-tamper",
          op: "port.knowledge.get",
          payload: { entry_id: MIRA_ENTRY_ID },
        });
        await clientEnd.send(encodeEnvelope(retry));
        const okResponse = decodeEnvelope(await clientEnd.recv()) as {
          payload: { entry_id: string };
        };
        expect(okResponse.payload.entry_id).toBe(MIRA_ENTRY_ID);
      } finally {
        responder.close();
      }
    },
    15000,
  );
});

const LOADER_CANARY = "LOADER_ONLY_CANARY_ke_remote_ts";

function manifestWithCaps(
  hostId: string,
  capabilities: readonly string[],
): HostCapabilityManifest {
  const base = schemaConformantManifest();
  const caps = [
    ...new Set([...base.capabilities, "spoke-knowledge", ...capabilities]),
  ] as [string, ...string[]];
  return { ...base, host_id: hostId, capabilities: caps };
}

function sampleExtractRequest(runId = "run-ke-remote-1"): ExtractRequest {
  return {
    run_id: runId,
    sources: [
      {
        schema_version: 1,
        source_id: "src-ke-remote",
        extensions: {},
      },
    ],
  };
}

function extractionPortsWithCanary(): ExtractionPort {
  return {
    loadExtractionInput: async () => spokeOk({ secret: LOADER_CANARY }),
  };
}

function toyBaselinePorts(): BaselinePorts & Partial<RemoteExtractService> {
  return asBaselineOnly(new ToyWorldAdapter()) as BaselinePorts &
    Partial<RemoteExtractService>;
}

describe("ke remote", () => {
  it(
    "extract round-trip echoes run_id, keeps candidates provisional, and omits loader canary from wire",
    async () => {
      const wireRequests: string[] = [];
      const wireResponses: string[] = [];
      const ports = toyBaselinePorts();
      const extract = (request: ExtractRequest) =>
        orchestrateExtract(extractionPortsWithCanary(), request, async () =>
          spokeOk({
            candidates: [
              {
                schema_version: 1,
                entry_id: "cand-1",
                entry_type: "character",
                canonical_name: "Cand",
                status: "provisional",
                body: { summary: "x" },
                extensions: {},
              },
            ],
          }),
        );
      ports.extract = extract;
      const { client, responder, pair } = await dialWithResponder({
        clientManifest: manifestWithCaps("client-extract", [
          CAPABILITY_KE_EXTRACTION,
        ]),
        responderManifest: manifestWithCaps("responder-extract", [
          CAPABILITY_KE_EXTRACTION,
          "input-source",
        ]),
        ports,
        clientTransport: (transport) => ({
          send: async (bytes) => {
            wireRequests.push(new TextDecoder().decode(bytes));
            return transport.send(bytes);
          },
          recv: async () => {
            const bytes = await transport.recv();
            wireResponses.push(new TextDecoder().decode(bytes));
            return bytes;
          },
          close: () => {
            transport.close?.();
          },
        }),
      });
      try {
        const result = await client.extract(sampleExtractRequest());
        expect(result.ok).toBe(true);
        if (!result.ok) return;
        if (!("run" in result.value)) {
          throw new Error("expected extract success branch");
        }
        expect(result.value.run.run_id).toBe("run-ke-remote-1");
        expect(result.value.candidates).toHaveLength(1);
        expect(result.value.candidates[0]?.status).toBe("provisional");
        const joined = wireRequests.join("\n");
        expect(joined).not.toContain(LOADER_CANARY);
        expect(joined).toContain("run-ke-remote-1");
        const joinedResponses = wireResponses.join("\n");
        expect(joinedResponses).toContain("run-ke-remote-1");
        expect(joinedResponses).not.toContain(LOADER_CANARY);
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it("denies extract when ke-extraction is missing from negotiated capabilities", async () => {
    const ports = toyBaselinePorts();
    ports.extract = async () =>
      spokeOk({ candidates: [], run: { run_id: "x" } });
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-no-extract", []),
      responderManifest: manifestWithCaps("responder-extract-ad", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports,
    });
    try {
      const result = await client.extract(sampleExtractRequest());
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("op_unsupported");
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("probe-denies extract when capability is negotiated but extract service is absent", async () => {
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-extract-probe", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      responderManifest: manifestWithCaps("responder-extract-probe", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports: toyBaselinePorts(),
    });
    try {
      const result = await client.extract(sampleExtractRequest());
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("op_unsupported");
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("probe-denies malformed extract payload when extract service is absent", async () => {
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-extract-probe-malformed", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      responderManifest: manifestWithCaps("responder-extract-probe-malformed", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports: toyBaselinePorts(),
    });
    try {
      const result = await client.extract({} as unknown as ExtractRequest);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("op_unsupported");
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("maps service application reject separately from probe-deny", async () => {
    const ports = toyBaselinePorts();
    ports.extract = async () =>
      spokeReject(SpokeRejectCode.CAPABILITY_PORT_MISSING, "declined", {
        capability: "ke-extraction",
      });
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-extract-app", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      responderManifest: manifestWithCaps("responder-extract-app", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports,
    });
    try {
      const result = await client.extract(sampleExtractRequest());
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBeUndefined();
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("normalizes an injected ExtractResponse error branch through the application reject path", async () => {
    const ports = toyBaselinePorts();
    ports.extract = async () =>
      spokeOk({
        error: {
          code: SpokeRejectCode.INVALID_INPUT,
          message: "bad request",
          extensions: {},
        },
      });
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-extract-err", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      responderManifest: manifestWithCaps("responder-extract-err", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports,
    });
    try {
      const result = await client.extract(sampleExtractRequest());
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("allows listKnowledgeEntries without viewpoint when spoke-knowledge is negotiated", async () => {
    const scope: Scope = { scope_id: "s1" };
    const calls: Scope[] = [];
    const ports = toyBaselinePorts();
    const original = ports.listKnowledgeEntries.bind(ports);
    ports.listKnowledgeEntries = async (s) => {
      calls.push(s);
      return original(s);
    };
    const { client, responder, pair } = await dialWithResponder({
      ports,
      admittedScope: { scope_id: "s1" },
    });
    try {
      const result = await client.listKnowledgeEntries(scope);
      expect(result.ok).toBe(true);
      expect(calls).toHaveLength(1);
      expect(calls[0]).toEqual(scope);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("requires ke-ownership for non-empty viewpoint and preserves scope fields", async () => {
    const scope: Scope = {
      scope_id: "s-own",
      viewpoint: "holder-a",
      extensions: { x: { flag: true } },
    };
    const calls: Scope[] = [];
    const ports = toyBaselinePorts();
    const original = ports.listKnowledgeEntries.bind(ports);
    ports.listKnowledgeEntries = async (s) => {
      calls.push(s);
      return original(s);
    };
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-own", [CAPABILITY_KE_OWNERSHIP]),
      responderManifest: manifestWithCaps("responder-own", [
        CAPABILITY_KE_OWNERSHIP,
      ]),
      ports,
      admittedScope: { scope_id: "s-own", viewpoint: "holder-a" },
    });
    try {
      const result = await client.listKnowledgeEntries(scope);
      expect(result.ok).toBe(true);
      expect(calls[0]?.viewpoint).toBe("holder-a");
      expect(calls[0]?.extensions).toEqual({ x: { flag: true } });
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("denies viewpoint-bearing list when ke-ownership is not negotiated", async () => {
    const scope: Scope = {
      scope_id: "s-deny",
      viewpoint: "holder-a",
    };
    const { client, responder, pair } = await dialWithResponder({
      ports: toyBaselinePorts(),
    });
    try {
      const result = await client.listKnowledgeEntries(scope);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("op_unsupported");
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("serves a successful empty candidate batch", async () => {
    const ports = toyBaselinePorts();
    ports.extract = (request: ExtractRequest) =>
      orchestrateExtract(extractionPortsWithCanary(), request, async () =>
        spokeOk({ candidates: [] }),
      );
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-extract-empty", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      responderManifest: manifestWithCaps("responder-extract-empty", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports,
    });
    try {
      const result = await client.extract(sampleExtractRequest("run-empty"));
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      if (!("run" in result.value)) {
        throw new Error("expected extract success branch");
      }
      expect(result.value.run.run_id).toBe("run-empty");
      expect(result.value.candidates).toEqual([]);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("rejects malformed declared scope payloads before the provider", () => {
    const op = "port.scope.list_knowledge_entries";
    const malformedPayloads: Record<string, unknown>[] = [
      { scope: { scope_id: "s1", viewpoint: "" } },
      { scope: { scope_id: "s1", viewpoint: null } },
      { scope: { scope_id: "s1", viewpoint: 3 } },
      { scope: { scope_id: "s1", viewpoint: [] } },
      { scope: { scope_id: "s1", viewpoint: {} } },
      { scope: { viewpoint: "holder-a" } },
      { scope: { scope_id: "s1", viewpoint: "holder-a", unknown_field: 1 } },
      {
        scope: {
          scope_id: "s1",
          viewpoint: "holder-a",
          entry_ids: "not-an-array",
        },
      },
      {},
      { scope: "not-an-object" },
    ];
    for (const payload of malformedPayloads) {
      const reject = validateScopeOpPayload(op, payload);
      expect(reject).not.toBeNull();
      expect(reject?.code).toBe(SpokeRejectCode.INVALID_INPUT);
    }
    expect(
      validateScopeOpPayload(op, { scope: { scope_id: "s1" } }),
    ).toBeNull();
    expect(
      validateScopeOpPayload(op, {
        scope: { scope_id: "s1", viewpoint: "holder-a" },
      }),
    ).toBeNull();
  });

  it("rejects schema-invalid declared scope with valid viewpoint before provider call", async () => {
    let called = 0;
    const ports = toyBaselinePorts();
    ports.listKnowledgeEntries = async () => {
      called += 1;
      return spokeOk([]);
    };
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-scope-schema", [
        CAPABILITY_KE_OWNERSHIP,
      ]),
      responderManifest: manifestWithCaps("responder-scope-schema", [
        CAPABILITY_KE_OWNERSHIP,
      ]),
      ports,
      admittedScope: { scope_id: "s1", viewpoint: "holder-a" },
    });
    try {
      const malformedScopes = [
        { viewpoint: "holder-a" },
        { scope_id: "s1", viewpoint: "holder-a", unknown_field: 1 },
        {
          scope_id: "s1",
          viewpoint: "holder-a",
          entry_ids: "not-an-array",
        },
      ] as unknown as Scope[];
      for (const badScope of malformedScopes) {
        const result = await client.listKnowledgeEntries(badScope);
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      }
      expect(called).toBe(0);

      const validScope: Scope = {
        scope_id: "s1",
        viewpoint: "holder-a",
      };
      const okResult = await client.listKnowledgeEntries(validScope);
      expect(okResult.ok).toBe(true);
      expect(called).toBe(1);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("rejects malformed viewpoint with INVALID_INPUT before provider call", async () => {
    let called = false;
    const ports = toyBaselinePorts();
    ports.listKnowledgeEntries = async () => {
      called = true;
      return spokeOk([]);
    };
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-malformed", [
        CAPABILITY_KE_OWNERSHIP,
      ]),
      responderManifest: manifestWithCaps("responder-malformed", [
        CAPABILITY_KE_OWNERSHIP,
      ]),
      ports,
    });
    try {
      const badScope = {
        scope_id: "bad",
        viewpoint: "",
      } as Scope;
      const result = await client.listKnowledgeEntries(badScope);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(called).toBe(false);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });



  it("rejects malformed declared scope with non-empty viewpoint as INVALID_INPUT before ownership gate when ke-ownership is not negotiated", async () => {
    let called = false;
    const ports = toyBaselinePorts();
    ports.listKnowledgeEntries = async () => {
      called = true;
      return spokeOk([]);
    };
    const { client, responder, pair } = await dialWithResponder({ ports });
    try {
      const badScope = {
        scope_id: "s1",
        viewpoint: "holder-a",
        unknown_field: 1,
      } as unknown as Scope;
      const result = await client.listKnowledgeEntries(badScope);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(result.details?.wire_code).toBeUndefined();
      expect(called).toBe(false);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("rejects malformed declared scope with INVALID_INPUT when ke-ownership is not negotiated", async () => {
    let called = false;
    const ports = toyBaselinePorts();
    ports.listKnowledgeEntries = async () => {
      called = true;
      return spokeOk([]);
    };
    const { client, responder, pair } = await dialWithResponder({ ports });
    try {
      const badScope = {
        scope_id: "bad",
        viewpoint: null,
      } as unknown as Scope;
      const result = await client.listKnowledgeEntries(badScope);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(result.details?.wire_code).toBeUndefined();
      expect(called).toBe(false);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("rejects malformed extract request payloads before the provider", () => {
    const malformedPayloads: unknown[] = [
      null,
      { run_id: "", sources: [{ schema_version: 1, source_id: "s", extensions: {} }] },
      { run_id: "run-1", sources: [] },
      {
        run_id: "run-1",
        sources: [{ schema_version: 0, source_id: "s", extensions: {} }],
      },
      {
        run_id: "run-1",
        sources: [{ schema_version: 1, source_id: "s" }],
      },
      {
        run_id: "run-1",
        sources: [{ schema_version: 1, source_id: "s", extensions: {} }],
        reuqest_id: "x",
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            unknown_anchor_key: 1,
          },
        ],
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            span: "not-an-object",
          },
        ],
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            span: { start: "bad", end: 4 },
          },
        ],
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            span_digest: null,
          },
        ],
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            source_snapshot: null,
          },
        ],
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            source_snapshot: { system: null, revision: "abc" },
          },
        ],
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            span_digest: { algorithm: "sha256", value: "A".repeat(64) },
          },
        ],
      },
      {
        run_id: "run-1",
        sources: [
          {
            schema_version: 1,
            source_id: "s",
            extensions: {},
            span_digest: { algorithm: "sha256", value: "a".repeat(64), salt: "x" },
          },
        ],
      },
    ];
    for (const payload of malformedPayloads) {
      const reject = validateExtractRequestPayload(payload);
      expect(reject).not.toBeNull();
      expect(reject?.code).toBe(SpokeRejectCode.INVALID_INPUT);
    }
    expect(
      validateExtractRequestPayload(sampleExtractRequest("run-valid")),
    ).toBeNull();
  });

  it("accepts extract sources carrying a digest and snapshot pin", () => {
    const request: ExtractRequest = {
      run_id: "run-pinned",
      sources: [
        {
          schema_version: 1,
          source_id: "src-pinned",
          span: { start: 0, end: 12 },
          span_digest: { algorithm: "sha256", value: "a".repeat(64) },
          source_snapshot: { system: "git", revision: "4f3c1a0" },
          extensions: {},
        },
        {
          schema_version: 1,
          source_id: "src-snapshot-only",
          source_snapshot: { revision: "v1.2.3" },
          extensions: {},
        },
      ],
    };
    expect(validateExtractRequestPayload(request)).toBeNull();
  });

  it("distinguishes missing scope from present-but-non-object scope in reject messages", () => {
    const op = "port.scope.list_knowledge_entries";
    const missing = validateScopeOpPayload(op, {});
    expect(missing).not.toBeNull();
    expect(missing?.message).toContain("missing scope");

    const nonObject = validateScopeOpPayload(op, { scope: "s1" });
    expect(nonObject).not.toBeNull();
    expect(nonObject?.code).toBe(SpokeRejectCode.INVALID_INPUT);
    expect(nonObject?.message).toContain("scope must be an object");
    expect(nonObject?.message).not.toContain("missing scope");
  });

  it("rejects extract payloads with unknown top-level keys before the provider", async () => {
    let called = false;
    const ports = toyBaselinePorts();
    ports.extract = async () => {
      called = true;
      return spokeOk({ candidates: [], run: { run_id: "x" } });
    };
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-extract-junk-key", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      responderManifest: manifestWithCaps("responder-extract-junk-key", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports,
    });
    try {
      const badRequest = {
        run_id: "run-1",
        sources: [{ schema_version: 1, source_id: "s", extensions: {} }],
        reuqest_id: "x",
      } as unknown as ExtractRequest;
      const result = await client.extract(badRequest);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(result.message).toContain("unknown property");
      expect(called).toBe(false);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("rejects malformed extract request with INVALID_INPUT before provider call", async () => {
    let called = false;
    const ports = toyBaselinePorts();
    ports.extract = async () => {
      called = true;
      return spokeOk({ candidates: [], run: { run_id: "x" } });
    };
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-extract-malformed", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      responderManifest: manifestWithCaps("responder-extract-malformed", [
        CAPABILITY_KE_EXTRACTION,
      ]),
      ports,
    });
    try {
      const badRequest = {
        run_id: "",
        sources: [],
      } as unknown as ExtractRequest;
      const result = await client.extract(badRequest);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(called).toBe(false);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("rejects malformed fork scope with INVALID_INPUT before the missing fork-face probe", async () => {
    const { client, responder, pair } = await dialWithResponder({
      clientManifest: manifestWithCaps("client-fork-malformed", ["l5-fork"]),
      responderManifest: manifestWithCaps("responder-fork-malformed", [
        "l5-fork",
      ]),
      ports: toyBaselinePorts(),
    });
    try {
      const badScope = {
        scope_id: "pkt-scope",
        fork_id: "fork-1",
        viewpoint: null,
      } as unknown as Scope & { fork_id: ForkId };
      const result = await client.listForkTimelineEvents(badScope);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(result.details?.wire_code).toBeUndefined();
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });
});

describe("scope-bearing ops refuse a non-object payload", () => {
  const REQUIRED_SCOPE_OPS = [
    "port.scope.list_knowledge_entries",
    "port.scope.list_timeline_events",
    "port.fork.list_timeline_events",
  ];
  const KNOWLEDGE_SCOPE_OPS = ["port.knowledge.get", "port.knowledge.put"];
  const NON_OBJECT_PAYLOADS: unknown[] = [null, "payload", 7, []];

  function spyPorts(): { ports: BaselinePorts; calls: string[] } {
    const calls: string[] = [];
    const base = ToyWorldAdapter.withCommittedFixtures();
    const ports: BaselinePorts & {
      listForkTimelineEvents: (scope: Scope & { fork_id: ForkId }) => Promise<
        SpokeResult<unknown>
      >;
    } = {
      ...asBaselineOnly(base),
      listTimelineEvents: (scope) => {
        calls.push("listTimelineEvents");
        return base.listTimelineEvents(scope);
      },
      listForkTimelineEvents: (scope) => {
        calls.push("listForkTimelineEvents");
        return base.listForkTimelineEvents(scope);
      },
      getKnowledgeEntry: (entryId) => {
        calls.push("getKnowledgeEntry");
        return base.getKnowledgeEntry(entryId);
      },
      putKnowledgeEntry: (entry, expectedBaseRevision) => {
        calls.push("putKnowledgeEntry");
        return base.putKnowledgeEntry(entry, expectedBaseRevision);
      },
      listKnowledgeEntries: (scope) => {
        calls.push("listKnowledgeEntries");
        return base.listKnowledgeEntries(scope);
      },
    };
    return { ports, calls };
  }

  function withFork(hostId: string): HostCapabilityManifest {
    const base = toolManifest(hostId);
    return { ...base, capabilities: [...base.capabilities, "l5-fork"] };
  }

  async function dialRaw(ports: BaselinePorts | null): Promise<{
    responder: ConnectResponder;
    clientEnd: Transport;
    seedClient: Uint8Array;
    sessionId: string;
    sequence: { next: number };
  }> {
    const host = await startRawResponder({
      ports,
      manifest: withFork("test-responder"),
    });
    const { session_id: sessionId } = await rawHandshake(host.clientEnd, {
      seed: host.seedClient,
      manifest: withFork("test-client"),
      pubkeyResponder: host.pubkeyResponder,
      peerIdResponder: host.peerIdResponder,
    });
    return {
      responder: host.responder,
      clientEnd: host.clientEnd,
      seedClient: host.seedClient,
      sessionId,
      sequence: { next: 0 },
    };
  }

  async function rawErrorCode(
    clientEnd: Transport,
    seedClient: Uint8Array,
    sessionId: string,
    sequence: { next: number },
    op: string,
    payload: unknown,
  ): Promise<string | undefined> {
    const request = await signInvokeRequest(seedClient, {
      session_id: sessionId,
      sequence: sequence.next,
      request_id: `${op}-${sequence.next}`,
      op,
      payload,
    });
    sequence.next += 1;
    await clientEnd.send(encodeEnvelope(request));
    const response = decodeEnvelope(await clientEnd.recv()) as {
      error?: { code?: string };
    };
    return response.error?.code;
  }

  it("refuses a non-object payload on the required-scope ops before the provider", async () => {
    const { ports, calls } = spyPorts();
    const { responder, clientEnd, seedClient, sessionId, sequence } =
      await dialRaw(ports);
    try {
      for (const op of REQUIRED_SCOPE_OPS) {
        for (const payload of NON_OBJECT_PAYLOADS) {
          expect(
            await rawErrorCode(
              clientEnd,
              seedClient,
              sessionId,
              sequence,
              op,
              payload,
            ),
            `${op} with payload ${JSON.stringify(payload)}`,
          ).toBe(SpokeRejectCode.INVALID_INPUT);
        }
      }
      expect(calls).toEqual([]);
      expect(responder.state).toBe("Established");
    } finally {
      responder.close();
    }
  }, 15000);

  it("keeps probe-then-decode for a non-object payload on knowledge get/put", async () => {
    // no ports face: the `0.18.1` order answers the dispatch-deny branch.
    const portless = await dialRaw(null);
    try {
      for (const op of KNOWLEDGE_SCOPE_OPS) {
        for (const payload of NON_OBJECT_PAYLOADS) {
          expect(
            await rawErrorCode(
              portless.clientEnd,
              portless.seedClient,
              portless.sessionId,
              portless.sequence,
              op,
              payload,
            ),
            `${op} with payload ${JSON.stringify(payload)} (no ports)`,
          ).toBe("op_unsupported");
        }
      }
      expect(portless.responder.state).toBe("Established");
    } finally {
      portless.responder.close();
    }

    // ports present: the payload decode answers INVALID_INPUT, no provider call.
    const { ports, calls } = spyPorts();
    const { responder, clientEnd, seedClient, sessionId, sequence } =
      await dialRaw(ports);
    try {
      for (const op of KNOWLEDGE_SCOPE_OPS) {
        for (const payload of NON_OBJECT_PAYLOADS) {
          expect(
            await rawErrorCode(
              clientEnd,
              seedClient,
              sessionId,
              sequence,
              op,
              payload,
            ),
            `${op} with payload ${JSON.stringify(payload)}`,
          ).toBe(SpokeRejectCode.INVALID_INPUT);
        }
      }
      expect(calls).toEqual([]);
      expect(responder.state).toBe("Established");
    } finally {
      responder.close();
    }
  }, 15000);
});

function parkingGate(): {
  promise: Promise<void>;
  release: () => void;
  fail: (error: unknown) => void;
} {
  let release!: () => void;
  let fail!: (error: unknown) => void;
  const promise = new Promise<void>((resolve, reject) => {
    release = () => resolve();
    fail = (error) => reject(error);
  });
  return { promise, release, fail };
}

interface ParkedProvider {
  ports: BaselinePorts & Partial<RemoteExtractService>;
  calls: string[];
  release: () => void;
  fail: (error: unknown) => void;
}

function parkedProvider(): ParkedProvider {
  const full = ToyWorldAdapter.withCommittedFixtures();
  const gate = parkingGate();
  const calls: string[] = [];
  const ports = {
    ...asBaselineOnly(full),
    listKnowledgeEntries: async (scope: Scope) => {
      calls.push("listKnowledgeEntries");
      await gate.promise;
      return full.listKnowledgeEntries(scope);
    },
    compute: async (request: ComputeRequest) => {
      calls.push("compute");
      await gate.promise;
      return full.compute(request);
    },
    extract: async (request: ExtractRequest) => {
      calls.push("extract");
      await gate.promise;
      return spokeOk({ candidates: [], run: { run_id: request.run_id } });
    },
  };
  return { ports, calls, release: gate.release, fail: gate.fail };
}

function wireCapture(
  frames: Record<string, unknown>[],
): (transport: Transport) => Transport {
  return (transport) => ({
    send: (bytes) => transport.send(bytes),
    recv: async () => {
      const bytes = await transport.recv();
      frames.push(decodeWire(bytes));
      return bytes;
    },
    close: () => {
      transport.close?.();
    },
  });
}

function framesWith(
  frames: Record<string, unknown>[],
  field: string,
): Record<string, unknown>[] {
  return frames.filter((frame) => frame[field] !== undefined);
}

function sentCapture(
  frames: Record<string, unknown>[],
): (transport: Transport) => Transport {
  return (transport) => ({
    send: (bytes) => {
      frames.push(decodeWire(bytes));
      return transport.send(bytes);
    },
    recv: () => transport.recv(),
    close: () => {
      transport.close?.();
    },
  });
}

async function untilParked(
  parked: ParkedProvider,
  method: string,
): Promise<void> {
  const deadline = Date.now() + 5000;
  while (!parked.calls.includes(method)) {
    if (Date.now() >= deadline) {
      throw new Error(
        `${method} never reached the parked provider (calls ${parked.calls.join(",")})`,
      );
    }
    await delay(5);
  }
}

async function untilServeBudgetDrained(
  responder: ConnectResponder,
): Promise<void> {
  const deadline = Date.now() + 500;
  while (testActiveServeBudgetWaits(responder) > 0) {
    if (Date.now() >= deadline) {
      throw new Error(
        `serve budget wait still in flight (${testActiveServeBudgetWaits(responder)} active)`,
      );
    }
    await delay(5);
  }
}

function expectServedTimeout(
  frame: Record<string, unknown>,
  budgetMs: number,
): void {
  expect(frame.error).toEqual({
    code: SpokeRejectCode.INTERNAL_ERROR,
    message: expect.stringContaining(
      `serve wait exceeded the local budget of ${budgetMs}ms`,
    ),
    details: { kind: "timeout" },
    extensions: {},
  });
}

describe("serve timeout (local serve budget)", () => {
  it(
    "bounds a parked Scope port provider, answers one signed timeout and keeps the session usable",
    async () => {
      const parked = parkedProvider();
      const frames: Record<string, unknown>[] = [];
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        responderTimeoutMs: 25,
        clientTimeoutMs: 2000,
        clientTransport: wireCapture(frames),
      });
      try {
        const scope: Scope = { scope_id: "serve-timeout-scope" };
        const result = await client.listKnowledgeEntries(scope);
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.details?.kind).toBe("timeout");
        expect(result.message).toContain(
          "serve wait exceeded the local budget of 25ms",
        );

        expect(parked.calls).toEqual(["listKnowledgeEntries"]);
        const errors = framesWith(frames, "error");
        expect(errors).toHaveLength(1);
        expectServedTimeout(errors[0]!, 25);

        const payloads = framesWith(frames, "payload").length;
        parked.release();
        await delay(50);
        expect(framesWith(frames, "error")).toHaveLength(1);
        expect(framesWith(frames, "payload")).toHaveLength(payloads);

        expect(responder.state).toBe("Established");
        expect(client.state).toBe("Established");
        const followUp = await client.getKnowledgeEntry(MIRA_ENTRY_ID);
        expect(followUp.ok).toBe(true);
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "bounds a parked optional-family provider",
    async () => {
      const parked = parkedProvider();
      const frames: Record<string, unknown>[] = [];
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        clientManifest: manifestWithCaps("client-serve-compute", [
          "l2-computable",
        ]),
        responderManifest: manifestWithCaps("responder-serve-compute", [
          "l2-computable",
        ]),
        responderTimeoutMs: 25,
        clientTimeoutMs: 2000,
        clientTransport: wireCapture(frames),
      });
      try {
        const request: ComputeRequest = {
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          computable: { tide_level: 2.5, cargo_tons: 37 },
          settle: true,
        };
        const result = await client.compute(request);
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.details?.kind).toBe("timeout");
        expect(result.message).toContain(
          "serve wait exceeded the local budget of 25ms",
        );

        expect(parked.calls).toEqual(["compute"]);
        const errors = framesWith(frames, "error");
        expect(errors).toHaveLength(1);
        expectServedTimeout(errors[0]!, 25);
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "bounds a parked extract service and consumes the late rejection",
    async () => {
      const parked = parkedProvider();
      const frames: Record<string, unknown>[] = [];
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        clientManifest: manifestWithCaps("client-serve-extract", [
          CAPABILITY_KE_EXTRACTION,
        ]),
        responderManifest: manifestWithCaps("responder-serve-extract", [
          CAPABILITY_KE_EXTRACTION,
        ]),
        responderTimeoutMs: 25,
        clientTimeoutMs: 2000,
        clientTransport: wireCapture(frames),
      });
      try {
        const result = await client.extract(
          sampleExtractRequest("run-serve-timeout"),
        );
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.details?.kind).toBe("timeout");
        expect(result.message).toContain(
          "serve wait exceeded the local budget of 25ms",
        );

        expect(parked.calls).toEqual(["extract"]);
        const errors = framesWith(frames, "error");
        expect(errors).toHaveLength(1);
        expectServedTimeout(errors[0]!, 25);

        const payloads = framesWith(frames, "payload").length;
        parked.fail(new Error("late provider rejection"));
        await delay(50);
        expect(framesWith(frames, "error")).toHaveLength(1);
        expect(framesWith(frames, "payload")).toHaveLength(payloads);
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "zero budget answers the signed timeout before any provider call",
    async () => {
      const parked = parkedProvider();
      const frames: Record<string, unknown>[] = [];
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        responderTimeoutMs: 0,
        clientTimeoutMs: 2000,
        clientTransport: wireCapture(frames),
      });
      try {
        const result = await client.listKnowledgeEntries({
          scope_id: "serve-timeout-scope",
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.details?.kind).toBe("timeout");
        expect(result.message).toContain(
          "serve wait exceeded the local budget of 0ms",
        );

        expect(parked.calls).toEqual([]);
        const errors = framesWith(frames, "error");
        expect(errors).toHaveLength(1);
        expectServedTimeout(errors[0]!, 0);

        expect(responder.state).toBe("Established");
        const again = await client.getKnowledgeEntry(MIRA_ENTRY_ID);
        expect(again.ok).toBe(false);
        if (again.ok) return;
        expect(again.details?.kind).toBe("timeout");
        expect(parked.calls).toEqual([]);
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "zero budget keeps gate, probe and ownership denials ahead of the bound",
    async () => {
      const parked = parkedProvider();
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        clientManifest: manifestWithCaps("client-serve-deny", ["l5-fork"]),
        responderManifest: manifestWithCaps("responder-serve-deny", [
          "l5-fork",
        ]),
        responderTimeoutMs: 0,
        clientTimeoutMs: 2000,
      });
      try {
        const compute = await client.compute({
          session_id: "sess_tw_dawn_arrival",
          entry_id: "kb_tw_harbor",
          computable: { tide_level: 2.5 },
          settle: true,
        });
        expect(compute).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("not authorized"),
          details: { wire_code: "op_unsupported" },
        });

        const fork = await client.listForkTimelineEvents({
          scope_id: "serve-timeout-probe",
          fork_id: "fork_tw_storm_branch",
        });
        expect(fork).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining(
            "requires optional port method listForkTimelineEvents",
          ),
          details: { wire_code: "op_unsupported" },
        });

        const owned = await client.listKnowledgeEntries({
          scope_id: "serve-timeout-ownership",
          viewpoint: "holder-a",
        });
        expect(owned).toEqual({
          ok: false,
          code: SpokeRejectCode.CAPABILITY_PORT_MISSING,
          message: expect.stringContaining("requires capability ke-ownership"),
          details: { wire_code: "op_unsupported" },
        });

        expect(parked.calls).toEqual([]);
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "zero budget answers INVALID_INPUT for a malformed knowledge payload (Rust decode_knowledge_call parity)",
    async () => {
      const baseline = asBaselineOnly(ToyWorldAdapter.withCommittedFixtures());
      const calls: string[] = [];
      const ports: BaselinePorts = {
        ...baseline,
        getKnowledgeEntry: async (entryId: string) => {
          calls.push(`getKnowledgeEntry:${String(entryId)}`);
          return baseline.getKnowledgeEntry(entryId);
        },
      };
      const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
        await startRawResponder({ ports, invokeTimeoutMs: 0 });
      try {
        const { session_id: sessionId } = await rawHandshake(clientEnd, {
          seed: seedClient,
          manifest: toolManifest("test-client"),
          pubkeyResponder,
          peerIdResponder,
        });
        const malformed = await signInvokeRequest(seedClient, {
          session_id: sessionId,
          sequence: 0,
          request_id: "serve-timeout-malformed-baseline",
          op: "port.knowledge.get",
          payload: { entry_id: 7 },
        });
        await clientEnd.send(encodeEnvelope(malformed));
        const response = decodeEnvelope(await clientEnd.recv()) as {
          error?: {
            code?: string;
            message?: string;
            details?: Record<string, unknown>;
          };
        };
        expect(response.error?.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(calls).toEqual([]);
        expect(responder.state).toBe("Established");
      } finally {
        responder.close();
      }
    },
    15000,
  );

  it(
    "does not bound a provider call that completes inside the budget",
    async () => {
      const { responder, client, pair } = await dialWithResponder({
        ports: asBaselineOnly(ToyWorldAdapter.withCommittedFixtures()),
        responderTimeoutMs: 25,
        clientTimeoutMs: 2000,
      });
      try {
        const result = await client.listKnowledgeEntries({
          scope_id: "toy-scope-001",
        });
        expect(result.ok).toBe(true);
        if (!result.ok) return;
        expect(
          result.value.some((entry) => entry.entry_id === MIRA_ENTRY_ID),
        ).toBe(true);
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "answers nothing when the provider settles after the responder closed",
    async () => {
      const parked = parkedProvider();
      const sent: Record<string, unknown>[] = [];
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        responderTimeoutMs: 200,
        clientTimeoutMs: 2000,
        responderTransport: sentCapture(sent),
      });
      try {
        const scope: Scope = { scope_id: "serve-timeout-scope" };
        void client.listKnowledgeEntries(scope).catch(() => undefined);
        await untilParked(parked, "listKnowledgeEntries");
        expect(parked.calls).toEqual(["listKnowledgeEntries"]);

        responder.close();
        const attemptedAtClose = sent.length;
        parked.release();
        await delay(50);

        expect(responder.state).toBe("Closed");
        expect(sent).toHaveLength(attemptedAtClose);
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "settles the in-flight serve budget wait when the responder closes",
    async () => {
      const parked = parkedProvider();
      const sent: Record<string, unknown>[] = [];
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        responderTimeoutMs: 25,
        clientTimeoutMs: 2000,
        responderTransport: sentCapture(sent),
      });
      try {
        const scope: Scope = { scope_id: "serve-timeout-scope" };
        void client.listKnowledgeEntries(scope).catch(() => undefined);
        await untilParked(parked, "listKnowledgeEntries");
        expect(testActiveServeBudgetWaits(responder)).toBe(1);

        responder.close();
        await untilServeBudgetDrained(responder);
        const attemptedAtClose = sent.length;
        await delay(60);
        expect(sent).toHaveLength(attemptedAtClose);

        parked.release();
        await delay(50);
        expect(responder.state).toBe("Closed");
        expect(sent).toHaveLength(attemptedAtClose);
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );

  it(
    "disarms the serve budget when the responder closes mid-wait",
    async () => {
      const parked = parkedProvider();
      const sent: Record<string, unknown>[] = [];
      const { responder, client, pair } = await dialWithResponder({
        ports: parked.ports,
        admittedScope: { scope_id: "serve-timeout-scope" },
        responderTimeoutMs: 25,
        clientTimeoutMs: 2000,
        responderTransport: sentCapture(sent),
      });
      try {
        const scope: Scope = { scope_id: "serve-timeout-scope" };
        void client.listKnowledgeEntries(scope).catch(() => undefined);
        await untilParked(parked, "listKnowledgeEntries");

        responder.close();
        const attemptedAtClose = sent.length;
        await delay(60);
        expect(sent).toHaveLength(attemptedAtClose);

        parked.release();
        await delay(50);
        expect(responder.state).toBe("Closed");
        expect(sent).toHaveLength(attemptedAtClose);
      } finally {
        client.close();
        responder.close();
        pair.client.close();
        pair.server.close();
      }
    },
    15000,
  );
});

function memoryManifest(hostId: string): HostCapabilityManifest {
  const base = toolManifest(hostId);
  return {
    ...base,
    capabilities: [
      ...base.capabilities,
      "spoke-memory",
      "spoke-memory-reflection",
      "spoke-memory-transfer",
    ],
  };
}

interface MemoryVector {
  op: string;
  method: string;
  request: Record<string, unknown>;
  response: Record<string, unknown>;
}

function memoryVectors(): MemoryVector[] {
  const fixture = JSON.parse(
    readFileSync(
      new URL("../fixtures/memory-invoke-golden.json", import.meta.url),
      "utf8",
    ),
  ) as { vectors: MemoryVector[] };
  return fixture.vectors;
}

const MEMORY_VECTOR_OPS = [
  "memory.describe",
  "memory.capture",
  "memory.candidates.review",
  "memory.exports.get",
  "memory.imports.stage",
  "memory.receipts.get",
] as const;

describe("connectResponder memory.* seam (protocol §13)", () => {
  it("serves the representative golden vectors through the injected memory service", async () => {
    const vectors = memoryVectors().filter((vector) =>
      (MEMORY_VECTOR_OPS as readonly string[]).includes(vector.op),
    );
    expect(vectors).toHaveLength(MEMORY_VECTOR_OPS.length);
    const byOp = new Map(vectors.map((vector) => [vector.op, vector]));
    const invocations: {
      peerId: string;
      op: string;
      payload: Record<string, unknown>;
    }[] = [];

    const ports = {
      ...asBaselineOnly(new ToyWorldAdapter()),
      invoke: async (
        peerId: string,
        op: string,
        payload: Record<string, unknown>,
      ): Promise<SpokeResult<unknown>> => {
        invocations.push({ peerId, op, payload });
        const vector = byOp.get(op);
        if (vector === undefined) {
          return spokeReject(
            SpokeRejectCode.INTERNAL_ERROR,
            `no golden vector for ${op}`,
          );
        }
        return spokeOk(vector.response);
      },
    };

    const { responder, client, peerIdClient } = await dialWithResponder({
      ports,
      clientManifest: memoryManifest("test-client"),
      responderManifest: memoryManifest("test-responder"),
    });
    const principal = { principal_id: "prn_local_caller", extensions: {} };

    try {
      for (const vector of vectors) {
        const request = vector.request;
        let result: SpokeResult<unknown>;
        switch (vector.op) {
          case "memory.describe":
            result = await client.describe(
              principal,
              request as unknown as MemoryDescribeRequest,
            );
            break;
          case "memory.capture":
            result = await client.capture(
              principal,
              request as unknown as MemoryCaptureRequest,
            );
            break;
          case "memory.candidates.review":
            result = await client.reviewCandidate(
              principal,
              request as unknown as MemoryCandidatesReviewRequest,
            );
            break;
          case "memory.exports.get":
            result = await client.getExport(
              principal,
              request as unknown as MemoryExportsGetRequest,
            );
            break;
          case "memory.imports.stage":
            result = await client.stageImport(
              principal,
              request as unknown as MemoryImportsStageRequest,
            );
            break;
          case "memory.receipts.get":
            result = await client.getReceipt(
              principal,
              request as unknown as MemoryReceiptsGetRequest,
            );
            break;
          default:
            throw new Error(`no adapter arm for ${vector.op}`);
        }
        expect(result.ok, `${vector.op} must succeed`).toBe(true);
        if (result.ok) {
          expect(result.value, `${vector.op} response`).toEqual(vector.response);
        }
      }

      expect(invocations).toHaveLength(vectors.length);
      for (const [index, vector] of vectors.entries()) {
        expect(invocations[index].op).toBe(vector.op);
        expect(invocations[index].peerId).toBe(peerIdClient);
        expect(invocations[index].payload).toEqual(vector.request);
        expect(invocations[index].payload.requester_principal_id).toBeUndefined();
      }
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers capability_missing for an unnegotiated memory op without calling the service", async () => {
    const captureVector = memoryVectors().find(
      (vector) => vector.op === "memory.capture",
    );
    expect(captureVector).toBeDefined();
    const vector = captureVector as MemoryVector;
    let calls = 0;
    const ports = {
      ...asBaselineOnly(new ToyWorldAdapter()),
      invoke: async (): Promise<SpokeResult<unknown>> => {
        calls += 1;
        return spokeOk(vector.response);
      },
    };
    const { responder, client } = await dialWithResponder({ ports });

    try {
      const result = await client.capture(
        { principal_id: "prn_local_caller", extensions: {} },
        vector.request as unknown as MemoryCaptureRequest,
      );
      expect(result.ok).toBe(false);
      if (!result.ok) {
        expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
        expect(result.details?.wire_code).toBe("capability_missing");
        expect(result.details?.retry_class).toBe("terminal");
      }
      expect(calls).toBe(0);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers an unknown memory op with op_unsupported plus the terminal retry class", async () => {
    const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
      await startRawResponder({ manifest: memoryManifest("test-responder") });
    try {
      const { session_id: sessionId } = await rawHandshake(clientEnd, {
        seed: seedClient,
        manifest: memoryManifest("test-client"),
        pubkeyResponder,
        peerIdResponder,
      });
      const unknownMemory = await signInvokeRequest(seedClient, {
        session_id: sessionId,
        sequence: 0,
        request_id: "unknown-memory-op",
        op: "memory.not_an_op",
        payload: {},
      });
      await clientEnd.send(encodeEnvelope(unknownMemory));
      const memoryDeny = decodeEnvelope(await clientEnd.recv()) as {
        error: { code: string; details?: { retry_class?: string } };
      };
      expect(memoryDeny.error.code).toBe("op_unsupported");
      expect(memoryDeny.error.details?.retry_class).toBe("terminal");

      const unknownOther = await signInvokeRequest(seedClient, {
        session_id: sessionId,
        sequence: 1,
        request_id: "unknown-non-memory-op",
        op: "photosynthesis.derive",
        payload: {},
      });
      await clientEnd.send(encodeEnvelope(unknownOther));
      const otherDeny = decodeEnvelope(await clientEnd.recv()) as {
        error: { code: string; details?: unknown };
      };
      expect(otherDeny.error.code).toBe("op_unsupported");
      expect(otherDeny.error.details).toBeUndefined();
    } finally {
      responder.close();
    }
  }, 15000);

  it("reports OUTCOME_UNCERTAIN when the memory budget expires mid-service and recovers on replay", async () => {
    const vector = memoryVectors().find((entry) => entry.op === "memory.capture");
    expect(vector).toBeDefined();
    const capture = vector as MemoryVector;
    const request = {
      ...capture.request,
      idempotency_key: "cap-uncertain",
    } as unknown as MemoryCaptureRequest;
    const committed = { ...capture.response, idempotency_key: "cap-uncertain" };
    let commits = 0;
    const ports = {
      ...asBaselineOnly(new ToyWorldAdapter()),
      invoke: async (
        _peerId: string,
        op: string,
        payload: Record<string, unknown>,
      ): Promise<SpokeResult<unknown>> => {
        expect(op).toBe("memory.capture");
        expect(payload.idempotency_key).toBe("cap-uncertain");
        if (commits === 0) {
          await delay(150);
          commits += 1;
        }
        return spokeOk(committed);
      },
    };
    const { responder, client } = await dialWithResponder({
      ports,
      responderTimeoutMs: 30,
      clientManifest: memoryManifest("test-client"),
      responderManifest: memoryManifest("test-responder"),
    });

    try {
      const timedOut = await client.capture(
        { principal_id: "prn_local_caller", extensions: {} },
        request,
      );
      expect(timedOut.ok).toBe(false);
      if (!timedOut.ok) {
        expect(timedOut.code).toBe(SpokeRejectCode.OUTCOME_UNCERTAIN);
        expect(timedOut.details?.retry_class).toBe("uncertain");
      }

      await delay(250);
      const recovered = await client.capture(
        { principal_id: "prn_local_caller", extensions: {} },
        request,
      );
      expect(recovered.ok).toBe(true);
      if (recovered.ok) {
        expect(recovered.value).toEqual(committed);
      }
    } finally {
      client.close();
      responder.close();
    }
  });

  it("reports OUTCOME_UNCERTAIN when the memory service throws after invocation", async () => {
    const vector = memoryVectors().find((entry) => entry.op === "memory.capture");
    expect(vector).toBeDefined();
    const request = {
      ...(vector as MemoryVector).request,
      idempotency_key: "cap-panic",
    } as unknown as MemoryCaptureRequest;
    const ports = {
      ...asBaselineOnly(new ToyWorldAdapter()),
      invoke: async (): Promise<SpokeResult<unknown>> => {
        throw new Error("provider exploded after admission");
      },
    };
    const { responder, client } = await dialWithResponder({
      ports,
      clientManifest: memoryManifest("test-client"),
      responderManifest: memoryManifest("test-responder"),
    });

    try {
      const failed = await client.capture(
        { principal_id: "prn_local_caller", extensions: {} },
        request,
      );
      expect(failed.ok).toBe(false);
      if (!failed.ok) {
        expect(failed.code).toBe(SpokeRejectCode.OUTCOME_UNCERTAIN);
        expect(failed.details?.retry_class).toBe("uncertain");
        expect(failed.details?.kind).toBe("panic");
      }
    } finally {
      client.close();
      responder.close();
    }
  });
});

describe("validateAssembleRequestPayload (M3 raw request shape)", () => {
  const scope = { scope_id: "toy-scope-001" };

  it("accepts absent and empty exclusion lists and the revision domain endpoints", () => {
    expect(validateAssembleRequestPayload({ scope })).toBeNull();
    expect(
      validateAssembleRequestPayload({ scope, exclude_injected: [] }),
    ).toBeNull();
    expect(
      validateAssembleRequestPayload({
        scope,
        max_entries: 1,
        exclude_injected: [
          { entry_id: "entry-a", revision: 0 },
          { entry_id: "entry-a", revision: 2 ** 53 },
        ],
        extensions: {},
      }),
    ).toBeNull();
    // The wire hint spans the JSON-safe integer domain inclusively.
    expect(
      validateAssembleRequestPayload({
        scope,
        max_entries: Number.MAX_SAFE_INTEGER,
      }),
    ).toBeNull();
    // A shape-valid cognition selection passes shape validation; the
    // capability and availability gates judge it later.
    expect(
      validateAssembleRequestPayload({
        scope: { scope_id: "s", cognition: { view: "recorded_at", filter: {} } },
      }),
    ).toBeNull();
  });

  it("rejects malformed requests the wire cannot carry from a TS client", () => {
    for (const payload of [
      "not-an-object",
      { scope, unknown_member: true },
      { scope: null },
      { scope: { scope_id: "s", viewpoint: "" } },
      { scope, max_entries: 0 },
      { scope, max_entries: 1.5 },
      { scope, max_entries: 2 ** 53 },
      { scope, exclude_injected: null },
      { scope, exclude_injected: [{ entry_id: "entry-a", revision: 2 ** 53 + 2 }] },
      { scope, extensions: { BAD: {} } },
      { scope: { scope_id: "s", cognition: null } },
      { scope: { scope_id: "s", cognition: { bogus: 1 } } },
    ] as unknown[]) {
      const reject = validateAssembleRequestPayload(payload);
      expect(reject, JSON.stringify(payload)).not.toBeNull();
      expect(reject?.code, JSON.stringify(payload)).toBe(
        SpokeRejectCode.INVALID_INPUT,
      );
    }
    // Missing scope is malformed (the request schema requires it).
    expect(validateAssembleRequestPayload({})).not.toBeNull();
  });
});

describe("connectResponder assemble serving (M3)", () => {
  const EXCLUSION = "spoke-assemble-exclusion";
  const VIEW = "spoke-knowledge-view";

  function assembleManifest(
    hostId: string,
    capabilities: string[],
  ): HostCapabilityManifest {
    return {
      ...schemaConformantManifest(),
      host_id: hostId,
      capabilities: capabilities as [string, ...string[]],
    };
  }

  function assembleEntry(entryId: string, revision?: number): KnowledgeEntry {
    return {
      schema_version: 1,
      entry_id: entryId,
      entry_type: "character",
      canonical_name: `Entry ${entryId}`,
      status: "confirmed",
      body: { summary: `Summary of ${entryId}` },
      extensions: {},
      ...(revision !== undefined ? { revision } : {}),
    };
  }

  function assembleStubPorts(entries: KnowledgeEntry[]): {
    ports: BaselinePorts;
    listedScopes: Scope[];
    eventScopes: Scope[];
  } {
    const listedScopes: Scope[] = [];
    const eventScopes: Scope[] = [];
    const unexpected = (method: string) => () => {
      throw new Error(`assemble must not call ${method}`);
    };
    const ports: BaselinePorts = {
      getKnowledgeEntry: unexpected("getKnowledgeEntry"),
      putKnowledgeEntry: unexpected("putKnowledgeEntry"),
      listKnowledgeEntries: (scope) => {
        listedScopes.push(scope);
        return Promise.resolve(spokeOk(entries));
      },
      getRelation: unexpected("getRelation"),
      putRelation: unexpected("putRelation"),
      listTimelineEvents: (scope) => {
        eventScopes.push(scope);
        return Promise.resolve(spokeOk([]));
      },
      putFindings: unexpected("putFindings"),
      listRules: unexpected("listRules"),
      getHostCapabilityManifest: unexpected("getHostCapabilityManifest"),
      listPeerHostCapabilityManifests: unexpected(
        "listPeerHostCapabilityManifests",
      ),
    };
    return { ports, listedScopes, eventScopes };
  }

  function expectZeroPortReads(stub: {
    listedScopes: Scope[];
    eventScopes: Scope[];
  }): void {
    expect(stub.listedScopes).toEqual([]);
    expect(stub.eventScopes).toEqual([]);
  }

  async function dialAssemble(options: {
    entries: KnowledgeEntry[];
    capabilities: string[];
    admittedScope?: Scope;
    responderTimeoutMs?: number;
    onAdmission?: () => void;
    knowledgeView?: KnowledgeViewPort;
    knowledgeViewAccessor?: () => KnowledgeViewPort | undefined;
    clientTransport?: DialResponderOptions["clientTransport"];
  }): Promise<{
    responder: ConnectResponder;
    client: RemoteAdapter;
    stub: ReturnType<typeof assembleStubPorts>;
  }> {
    const stub = assembleStubPorts(options.entries);
    const { responder, client } = await dialWithResponder({
      ports: stub.ports,
      admittedScope: options.admittedScope,
      onAdmission: options.onAdmission,
      responderTimeoutMs: options.responderTimeoutMs,
      knowledgeView: options.knowledgeView,
      knowledgeViewAccessor: options.knowledgeViewAccessor,
      clientTransport: options.clientTransport,
      clientManifest: assembleManifest("test-client", options.capabilities),
      responderManifest: assembleManifest("test-responder", options.capabilities),
    });
    return { responder, client, stub };
  }

  it("serves a baseline assemble under the admitted scope (absent list)", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4), assembleEntry("entry-b", 2)],
      capabilities: ["spoke-baseline"],
    });
    try {
      const result = await client.assemble({ scope: ADMITTED_SCOPE });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-a",
        "entry-b",
      ]);
      // Neither composing capability negotiated: baseline packet, no
      // injected revisions (byte-identical baseline shape).
      expect(
        response.packet.entries.every((entry) => !("revision" in entry)),
      ).toBe(true);
      expect(stub.listedScopes).toHaveLength(1);
      expect(stub.listedScopes[0]).toEqual(ADMITTED_SCOPE);
      expect(stub.eventScopes).toHaveLength(1);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("serves an empty exclude_injected as baseline", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
    });
    try {
      const result = await client.assemble({
        scope: ADMITTED_SCOPE,
        exclude_injected: [],
      });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-a",
      ]);
      expect(
        response.packet.entries.every((entry) => !("revision" in entry)),
      ).toBe(true);
      expect(stub.listedScopes).toHaveLength(1);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("refuses a shape-valid non-empty exclude_injected without the capability, with zero port reads", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
    });
    try {
      const result = await client.assemble({
        scope: ADMITTED_SCOPE,
        exclude_injected: [{ entry_id: "entry-a", revision: 4 }],
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("capability_missing");
      expectZeroPortReads(stub);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("refuses a declared viewpoint without ke-ownership, before admission or any port read", async () => {
    let admissions = 0;
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
      onAdmission: () => {
        admissions += 1;
      },
    });
    try {
      const result = await client.assemble({
        scope: { ...ADMITTED_SCOPE, viewpoint: "reader-x" },
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("op_unsupported");
      expect(admissions).toBe(0);
      expectZeroPortReads(stub);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("serves a declared viewpoint under negotiated ke-ownership", async () => {
    const admittedScope: Scope = {
      ...ADMITTED_SCOPE,
      viewpoint: "reader-x",
    };
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline", "ke-ownership"],
      admittedScope,
    });
    try {
      const result = await client.assemble({
        scope: { ...ADMITTED_SCOPE, viewpoint: "reader-x" },
      });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-a",
      ]);
      expect(stub.listedScopes[0]?.viewpoint).toBe("reader-x");
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers INVALID_INPUT for malformed exclude_injected pairs with zero port reads, capability or not", async () => {
    // Note: a revision above 2^53 never reaches the responder from a TS
    // client — the signing layer's exact-integer domain refuses it first —
    // so the wire-driven cases stay inside what JCS can carry and the
    // validator's own domain check is asserted directly below.
    const malformedPairs: unknown[] = [
      [{ entry_id: "entry-a", revision: -1 }],
      [{ entry_id: "entry-a", revision: 1.5 }],
      [{ entry_id: "", revision: 4 }],
      [{ entry_id: "entry-a" }],
      [{ entry_id: "entry-a", revision: 4, extra: true }],
      ["entry-a:4"],
    ];
    for (const capabilities of [
      ["spoke-baseline"],
      ["spoke-baseline", EXCLUSION],
    ]) {
      const { responder, client, stub } = await dialAssemble({
        entries: [assembleEntry("entry-a", 4)],
        capabilities,
      });
      try {
        for (const exclude_injected of malformedPairs) {
          const result = await client.assemble({
            scope: ADMITTED_SCOPE,
            exclude_injected,
          } as unknown as AssembleRequest);
          expect(result.ok, JSON.stringify(exclude_injected)).toBe(false);
          if (result.ok) continue;
          expect(
            result.code,
            `${JSON.stringify(exclude_injected)} under [${capabilities.join(", ")}]`,
          ).toBe(SpokeRejectCode.INVALID_INPUT);
        }
        expectZeroPortReads(stub);
      } finally {
        client.close();
        responder.close();
      }
    }
  });

  it("validates the full request shape before the cognition conjunct", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
    });
    try {
      const result = await client.assemble({
        scope: {
          scope_id: ADMITTED_SCOPE.scope_id,
          cognition: { view: "recorded_at", filter: {} },
        },
        exclude_injected: [{ entry_id: "entry-a", revision: -1 }],
      } as unknown as AssembleRequest);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      // Shape validation precedes both payload-dependent conjuncts: the
      // malformed pair wins over the unnegotiated cognition requirement.
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expectZeroPortReads(stub);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers INVALID_INPUT for a malformed cognition member on a baseline session, with zero port reads", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
    });
    try {
      for (const cognition of [null, { bogus: 1 }]) {
        const result = await client.assemble({
          scope: { scope_id: ADMITTED_SCOPE.scope_id, cognition },
        } as unknown as AssembleRequest);
        expect(result.ok, JSON.stringify(cognition)).toBe(false);
        if (result.ok) continue;
        // A malformed cognition member is a shape failure, never the
        // cognition conjunct's capability verdict.
        expect(result.code, JSON.stringify(cognition)).toBe(
          SpokeRejectCode.INVALID_INPUT,
        );
      }
      expectZeroPortReads(stub);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers capability_missing for a cognition selection without spoke-cognition, with zero port reads", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline", EXCLUSION],
    });
    try {
      const result = await client.assemble({
        scope: {
          scope_id: ADMITTED_SCOPE.scope_id,
          cognition: { view: "recorded_at", filter: {} },
        },
      } as unknown as AssembleRequest);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("capability_missing");
      expectZeroPortReads(stub);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("excludes an exact pair and composes revisions when the capability is negotiated", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4), assembleEntry("entry-b", 2)],
      capabilities: ["spoke-baseline", EXCLUSION],
    });
    try {
      const result = await client.assemble({
        scope: ADMITTED_SCOPE,
        exclude_injected: [{ entry_id: "entry-a", revision: 4 }],
      });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-b",
      ]);
      // Either composing capability injects revision exactly once.
      expect(response.packet.entries[0]?.revision).toBe(2);
      expect(stub.listedScopes).toHaveLength(1);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("keeps candidates for stale pairs and treats duplicate pairs as one", async () => {
    const { responder, client } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4), assembleEntry("entry-b", 2)],
      capabilities: ["spoke-baseline", EXCLUSION],
    });
    try {
      const stale = await client.assemble({
        scope: ADMITTED_SCOPE,
        exclude_injected: [{ entry_id: "entry-a", revision: 3 }],
      });
      expect(stale.ok).toBe(true);
      if (!stale.ok) return;
      if (!("packet" in stale.value)) throw new Error("expected a packet");
      expect(stale.value.packet.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-a",
        "entry-b",
      ]);
      expect(stale.value.packet.entries.map((entry) => entry.revision)).toEqual([
        4, 2,
      ]);

      const duplicated = await client.assemble({
        scope: ADMITTED_SCOPE,
        exclude_injected: [
          { entry_id: "entry-a", revision: 4 },
          { entry_id: "entry-a", revision: 4 },
        ],
      });
      expect(duplicated.ok).toBe(true);
      if (!duplicated.ok) return;
      if (!("packet" in duplicated.value)) throw new Error("expected a packet");
      expect(
        duplicated.value.packet.entries.map((entry) => entry.entry_id),
      ).toEqual(["entry-b"]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("composes revisions under the view capability alone", async () => {
    const { responder, client } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline", VIEW],
    });
    try {
      const result = await client.assemble({ scope: ADMITTED_SCOPE });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries[0]?.revision).toBe(4);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers NOT_AUTHORIZED for an out-of-admission scope with zero port reads, with or without a list", async () => {
    for (const exclude_injected of [
      undefined,
      [{ entry_id: "entry-a", revision: 4 }],
    ]) {
      const { responder, client, stub } = await dialAssemble({
        entries: [assembleEntry("entry-a", 4)],
        capabilities: ["spoke-baseline", EXCLUSION],
        admittedScope: { scope_id: "admitted-scope" },
      });
      try {
        const result = await client.assemble({
          scope: { scope_id: "other-scope", entry_ids: ["entry-a"] },
          ...(exclude_injected !== undefined ? { exclude_injected } : {}),
        });
        expect(result.ok).toBe(false);
        if (result.ok) continue;
        expect(result.code).toBe(SpokeRejectCode.NOT_AUTHORIZED);
        expect(result.message).toBe("knowledge scope not authorized");
        expectZeroPortReads(stub);
      } finally {
        client.close();
        responder.close();
      }
    }
  });

  it("narrows a matching selector to the admitted scope before serving", async () => {
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4), assembleEntry("entry-b", 2)],
      capabilities: ["spoke-baseline"],
      admittedScope: { scope_id: ADMITTED_SCOPE.scope_id, entry_ids: ["entry-a"] },
    });
    try {
      const result = await client.assemble({
        scope: {
          scope_id: ADMITTED_SCOPE.scope_id,
          entry_ids: ["entry-a", "entry-b"],
        },
      });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) throw new Error("expected a packet success");
      expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-a",
      ]);
      expect(stub.listedScopes).toHaveLength(1);
      expect(stub.listedScopes[0]?.entry_ids).toEqual(["entry-a"]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers NOT_AUTHORIZED with zero port reads when no admission face is configured", async () => {
    const seedResponder = seed(0xa0);
    const seedClient = seed(0x10);
    const pubkeyResponder = getPublicKeyEd25519(seedResponder);
    const pubkeyClient = getPublicKeyEd25519(seedClient);
    const peerIdResponder = derivePeerIdFromEd25519Pubkey(pubkeyResponder);
    const peerIdClient = derivePeerIdFromEd25519Pubkey(pubkeyClient);
    const pair = loopbackTransportPair();
    const stub = assembleStubPorts([assembleEntry("entry-a", 4)]);
    const responder = await connectResponder({
      transport: pair.server,
      identity: { seed: seedResponder },
      manifest: assembleManifest("test-responder", ["spoke-baseline"]),
      allowlist: [peerIdClient],
      peerKeys: { [peerIdClient]: pubkeyClient },
      ports: { baseline: stub.ports },
    });
    const client = await connectRemoteAdapter({
      transport: pair.client,
      localIdentity: { seed: seedClient },
      localManifest: assembleManifest("test-client", ["spoke-baseline"]),
      remotePubkey: pubkeyResponder,
      allowlist: [peerIdResponder],
    });
    try {
      const result = await client.assemble({
        scope: { scope_id: "any-scope" },
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.NOT_AUTHORIZED);
      expect(result.message).toBe("knowledge scope not authorized");
      expectZeroPortReads(stub);
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("answers op_unsupported when admission passes but no baseline face is configured", async () => {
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
      manifest: assembleManifest("test-responder", ["spoke-baseline", "spoke-knowledge"]),
      allowlist: [peerIdClient],
      peerKeys: { [peerIdClient]: pubkeyClient },
      ports: knowledgeOnlyServePorts({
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
        admission: () => spokeOk(ADMITTED_SCOPE),
      }),
    });
    const client = await connectRemoteAdapter({
      transport: pair.client,
      localIdentity: { seed: seedClient },
      localManifest: assembleManifest("test-client", ["spoke-baseline", "spoke-knowledge"]),
      remotePubkey: pubkeyResponder,
      allowlist: [peerIdResponder],
    });
    try {
      const result = await client.assemble({ scope: ADMITTED_SCOPE });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("op_unsupported");
    } finally {
      client.close();
      responder.close();
      pair.client.close();
      pair.server.close();
    }
  });

  it("fails closed when a capability-gated candidate lacks a revision", async () => {
    for (const capabilities of [
      ["spoke-baseline", EXCLUSION],
      ["spoke-baseline", VIEW],
      ["spoke-baseline", EXCLUSION, VIEW],
    ]) {
      const { responder, client } = await dialAssemble({
        entries: [assembleEntry("entry-a")],
        capabilities,
      });
      try {
        const result = await client.assemble({ scope: ADMITTED_SCOPE });
        expect(result.ok, capabilities.join(",")).toBe(false);
        if (result.ok) continue;
        expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
        expect(result.details).toMatchObject({
          entry_id: "entry-a",
          field: "revision",
          // Dual-capability precedence names the exclusion capability.
          capability: capabilities.includes(EXCLUSION) ? EXCLUSION : VIEW,
        });
      } finally {
        client.close();
        responder.close();
      }
    }
  });

  // Shared parity harness: every Connect-surface vector in
  // fixtures/knowledge-ops/assemble-exclusion-vectors.json runs through the
  // responder and asserts the frozen expected outcome, so the TypeScript and
  // Rust stacks sign the same canonical result per vector id.
  describe("knowledge-view assemble serving (M4)", () => {
    function sectionsCatalog(
      entryId: string,
      revision: number,
      sections: { section_id: string; label: string; text: string }[],
    ): KnowledgeViewSectionCatalog {
      return { entry_id: entryId, revision, sections };
    }

    function viewProvider(
      catalogs: Record<string, KnowledgeViewSectionCatalog>,
      calls: { entryId: string; revision: number }[],
    ): KnowledgeViewPort {
      return {
        getKnowledgeViewSectionCatalog: async (entryId, revision) => {
          calls.push({ entryId, revision });
          return spokeOk(
            catalogs[entryId] ?? { entry_id: entryId, revision, sections: [] },
          );
        },
      };
    }

    it("serves L0 without a provider but refuses L1 before any baseline read", async () => {
      const l0 = await dialAssemble({
        entries: [],
        capabilities: ["spoke-baseline", "spoke-knowledge", VIEW],
      });
      try {
        const result = await l0.client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: ["l0"] } as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(true);
        if (result.ok && "packet" in result.value) {
          expect(result.value.packet.entries).toEqual([]);
        }
        expect(l0.stub.listedScopes).toHaveLength(1);
        expect(l0.stub.eventScopes).toHaveLength(1);
      } finally {
        l0.client.close();
        l0.responder.close();
      }

      const l1 = await dialAssemble({
        entries: [],
        capabilities: ["spoke-baseline", "spoke-knowledge", VIEW],
      });
      try {
        const result = await l1.client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: ["l0", "l1"] } as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
        expect(result.details?.method).toBe("getKnowledgeViewSectionCatalog");
        expect(l1.stub.listedScopes).toEqual([]);
        expect(l1.stub.eventScopes).toEqual([]);
      } finally {
        l1.client.close();
        l1.responder.close();
      }
    });

    it("refuses before baseline reads when the accessor consumes the deadline", async () => {
      const { responder, client, stub } = await dialAssemble({
        entries: [],
        capabilities: ["spoke-baseline", "spoke-knowledge", VIEW],
        responderTimeoutMs: 5,
        knowledgeViewAccessor: () => {
          const end = Date.now() + 40;
          while (Date.now() < end) {
            // Synchronous stall: the serve budget is consumed before the
            // first baseline read may start.
          }
          return {
            getKnowledgeViewSectionCatalog: async (entryId, revision) =>
              spokeOk({ entry_id: entryId, revision, sections: [] }),
          };
        },
      });
      try {
        const result = await client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: ["l0"] } as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.details?.kind).toBe("timeout");
        expect(stub.listedScopes).toEqual([]);
        expect(stub.eventScopes).toEqual([]);
      } finally {
        client.close();
        responder.close();
      }
    });

    it("maps a throwing view accessor to a signed INTERNAL_ERROR", async () => {
      const { responder, client } = await dialAssemble({
        entries: [],
        capabilities: ["spoke-baseline", "spoke-knowledge", VIEW],
        knowledgeViewAccessor: () => {
          throw new Error("view accessor boom");
        },
      });
      try {
        const result = await client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: ["l0"] } as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.message).toContain("view accessor boom");
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    });

    it("composes view fields for a negotiated assemble request", async () => {
      const calls: { entryId: string; revision: number }[] = [];
      const { responder, client, stub } = await dialAssemble({
        entries: [assembleEntry("entry-a", 4), assembleEntry("entry-b", 2)],
        capabilities: ["spoke-baseline", "spoke-knowledge", VIEW],
        knowledgeView: viewProvider(
          {
            "entry-a": sectionsCatalog("entry-a", 4, [
              { section_id: "intro", label: "Intro", text: "alpha" },
            ]),
          },
          calls,
        ),
      });
      try {
        const result = await client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: ["l0", "l1"] } as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(true);
        if (!result.ok) return;
        const response = result.value;
        if (!("packet" in response)) throw new Error("expected a packet success");
        expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
          "entry-a",
          "entry-b",
        ]);
        expect(response.packet.entries[0]).toMatchObject({
          revision: 4,
          summary: "Summary of entry-a",
          layers: ["l0", "l1"],
        });
        expect(response.packet.entries[0]?.outline?.map((h) => h.label)).toEqual([
          "Intro",
        ]);
        expect(response.packet.entries[1]?.layers).toEqual(["l0", "l1"]);
        expect(response.packet.entries[1]?.outline).toEqual([]);
        expect(stub.listedScopes).toHaveLength(1);
        expect(calls).toEqual([
          { entryId: "entry-a", revision: 4 },
          { entryId: "entry-b", revision: 2 },
        ]);
      } finally {
        client.close();
        responder.close();
      }
    });

    it("reads no catalog for an excluded or max_entries-dropped candidate", async () => {
      const calls: { entryId: string; revision: number }[] = [];
      const provider: KnowledgeViewPort = {
        getKnowledgeViewSectionCatalog: async (entryId, revision) => {
          calls.push({ entryId, revision });
          if (entryId === "entry-a" || entryId === "entry-d") {
            return spokeReject(
              SpokeRejectCode.NOT_FOUND,
              `no catalog: ${entryId}`,
              { entry_id: entryId },
            );
          }
          return spokeOk(
            sectionsCatalog(entryId, revision, [
              { section_id: "body", label: "Body", text: "served" },
            ]),
          );
        },
      };
      const { responder, client } = await dialAssemble({
        entries: [
          assembleEntry("entry-a", 4),
          assembleEntry("entry-b", 5),
          assembleEntry("entry-c", 6),
          assembleEntry("entry-d", 7),
        ],
        capabilities: ["spoke-baseline", "spoke-knowledge", VIEW, EXCLUSION],
        knowledgeView: provider,
      });
      try {
        const result = await client.assemble({
          scope: ADMITTED_SCOPE,
          exclude_injected: [{ entry_id: "entry-a", revision: 4 }],
          max_entries: 2,
          knowledge_view: { layers: ["l0", "l1"] } as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(true);
        if (!result.ok) return;
        const response = result.value;
        if (!("packet" in response)) throw new Error("expected a packet success");
        expect(response.packet.entries.map((entry) => entry.entry_id)).toEqual([
          "entry-b",
          "entry-c",
        ]);
        expect(calls).toEqual([
          { entryId: "entry-b", revision: 5 },
          { entryId: "entry-c", revision: 6 },
        ]);
      } finally {
        client.close();
        responder.close();
      }
    });

    it("refuses an unnegotiated view with capability_missing and zero reads", async () => {
      const { responder, client, stub } = await dialAssemble({
        entries: [assembleEntry("entry-a", 4)],
        capabilities: ["spoke-baseline"],
      });
      try {
        const result = await client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: ["l0"] } as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
        expect(result.details?.wire_code).toBe("capability_missing");
        expectZeroPortReads(stub);
      } finally {
        client.close();
        responder.close();
      }
    });

    it("refuses a negotiated L2 view with unsupported_view_layer and zero reads", async () => {
      const wire = recordWireResponses();
      const { responder, client, stub } = await dialAssemble({
        entries: [assembleEntry("entry-a", 4)],
        capabilities: ["spoke-baseline", VIEW],
        clientTransport: wire.transport,
      });
      try {
        const result = await client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: ["l2"] } as unknown as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(result.details?.reason).toBe("unsupported_view_layer");
        expect(wire.responses.at(-1)).toMatchObject({
          error: {
            code: "invalid_input",
            details: { reason: "unsupported_view_layer", layer: "l2" },
          },
        });
        expectZeroPortReads(stub);
      } finally {
        client.close();
        responder.close();
      }
    });

    it("rejects a malformed view carrier before the capability gate and any read", async () => {
      const { responder, client, stub } = await dialAssemble({
        entries: [assembleEntry("entry-a", 4)],
        capabilities: ["spoke-baseline"],
      });
      try {
        const result = await client.assemble({
          scope: ADMITTED_SCOPE,
          knowledge_view: { layers: [] } as unknown as KnowledgeViewRequest,
        });
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(result.details?.field).toBe("layers");
        expectZeroPortReads(stub);
      } finally {
        client.close();
        responder.close();
      }
    });
  });

  describe("assemble-exclusion shared vectors (TypeScript responder parity)", () => {
    const FIXTURE = JSON.parse(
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
      subjects: Record<string, { revision?: number }>;
      vectors: ConnectVector[];
    };

    interface ConnectVector {
      id: string;
      surface: string;
      input: {
        capabilities: string[];
        candidate_ids: string[];
        scope_entry_ids?: string[];
        admission_scope?: Scope;
        request?: Record<string, unknown>;
      };
      expected: {
        success: boolean;
        entries?: { entry_id: string; revision?: number }[];
        error?: { code: string; details?: Record<string, unknown> };
        served_scope?: Scope;
        paths?: Record<string, { provider_calls: number; raw_handler_calls: number }>;
      };
    }

    const CONNECT_VECTORS = FIXTURE.vectors.filter(
      (vector) => vector.surface === "connect" || vector.surface === "connect.responder",
    );

    function expectWireError(
      vector: ConnectVector,
      result: { ok: boolean; code?: unknown; details?: Record<string, unknown> },
    ): void {
      const expectedError = vector.expected.error;
      if (expectedError === undefined) throw new Error(`${vector.id}: missing error`);
      expect(result.ok, vector.id).toBe(false);
      if (result.ok) return;
      if (expectedError.code === "capability_missing") {
        expect(result.code, vector.id).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
        expect(result.details?.wire_code, vector.id).toBe("capability_missing");
      } else {
        expect(result.code, vector.id).toBe(expectedError.code);
      }
      if (expectedError.details !== undefined) {
        expect(result.details, vector.id).toEqual(expectedError.details);
      }
    }

    it("covers every Connect-surface vector", () => {
      expect(CONNECT_VECTORS.map((vector) => vector.id).sort()).toEqual(
        [
          "connect.cognition.capability-missing",
          "connect.exclusion.absent-baseline",
          "connect.exclusion.capability-missing",
          "connect.exclusion.capability-present",
          "connect.exclusion.empty-baseline",
          "connect.exclusion.invalid-input",
          "connect.exclusion.invalid-input-cognition",
          "connect.scope.matching-selector-narrowing",
          "connect.scope.out-of-admission-baseline",
          "connect.scope.out-of-admission-exclusion",
          "revision.absent.connect",
        ].sort(),
      );
    });

    for (const vector of CONNECT_VECTORS) {
      it(vector.id, async () => {
        const entries = vector.input.candidate_ids.map((entryId) =>
          assembleEntry(entryId, FIXTURE.subjects[entryId]?.revision),
        );
        // spoke-baseline is the universal op-row precondition; the vector's
        // capability list names the flags under test.
        const capabilities = [
          ...new Set(["spoke-baseline", ...vector.input.capabilities]),
        ];
        // revision.absent.connect seeds scope_entry_ids instead of a wire
        // request; the served request is the plain scoped assemble. The
        // fixture is committed contract data, so its scope is a Scope carrier.
        const requestScope = (vector.input.request?.["scope"] ?? {
          scope_id: "fixture-scope",
          entry_ids: vector.input.scope_entry_ids,
        }) as Scope;
        const request = (vector.input.request ?? {
          scope: requestScope,
        }) as unknown as AssembleRequest;
        const admittedScope = vector.input.admission_scope ?? requestScope;
        const { responder, client, stub } = await dialAssemble({
          entries,
          capabilities,
          admittedScope,
        });
        try {
          const result = await client.assemble(request);
          const responderPath = vector.expected.paths?.["connect.responder"];
          if (!vector.expected.success) {
            expectWireError(vector, result);
            if (responderPath !== undefined) {
              expect(stub.listedScopes, vector.id).toHaveLength(responderPath.provider_calls);
              expect(stub.eventScopes, vector.id).toHaveLength(0);
            }
            return;
          }

          expect(result.ok, vector.id).toBe(true);
          if (!result.ok) return;
          const response = result.value;
          if (!("packet" in response)) throw new Error("expected a packet success");
          const expectedEntries = vector.expected.entries ?? [];
          expect(
            response.packet.entries.map((entry) => entry.entry_id),
            vector.id,
          ).toEqual(expectedEntries.map((entry) => entry.entry_id));
          for (const [index, expectedEntry] of expectedEntries.entries()) {
            const actual = response.packet.entries[index]!;
            if (Object.hasOwn(expectedEntry, "revision")) {
              expect(actual.revision, vector.id).toBe(expectedEntry.revision);
            } else {
              expect(Object.hasOwn(actual, "revision"), vector.id).toBe(false);
            }
          }
          // provider_calls binds the scoped knowledge read; the baseline
          // timeline read is the responder's own invariant.
          if (responderPath !== undefined) {
            expect(stub.listedScopes, vector.id).toHaveLength(responderPath.provider_calls);
          }
          if (vector.expected.served_scope !== undefined) {
            expect(stub.listedScopes[0], vector.id).toEqual(vector.expected.served_scope);
          }
        } finally {
          client.close();
          responder.close();
        }
      });
    }
  });

  it("serves assemble through a class-instance baseline without losing prototype methods", async () => {
    class ClassPorts {
      readonly listedScopes: Scope[] = [];
      readonly eventScopes: Scope[] = [];

      constructor(private readonly entries: KnowledgeEntry[]) {}

      listKnowledgeEntries(
        scope: Scope,
      ): Promise<SpokeResult<KnowledgeEntry[]>> {
        this.listedScopes.push(scope);
        return Promise.resolve(spokeOk(this.entries));
      }

      listTimelineEvents(scope: Scope): Promise<SpokeResult<never[]>> {
        this.eventScopes.push(scope);
        return Promise.resolve(spokeOk([]));
      }
    }

    const classPorts = new ClassPorts([assembleEntry("entry-a", 4)]);
    const { responder, client } = await dialWithResponder({
      ports: classPorts as unknown as BaselinePorts,
      admittedScope: ADMITTED_SCOPE,
      clientManifest: assembleManifest("test-client", ["spoke-baseline"]),
      responderManifest: assembleManifest("test-responder", ["spoke-baseline"]),
    });
    try {
      const result = await client.assemble({ scope: ADMITTED_SCOPE });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      const response = result.value;
      if (!("packet" in response)) {
        throw new Error("expected a packet success");
      }
      expect(
        response.packet.entries.map((entry) => entry.entry_id),
      ).toEqual(["entry-a"]);
      expect(classPorts.listedScopes).toHaveLength(1);
      expect(classPorts.eventScopes).toHaveLength(1);
    } finally {
      client.close();
      responder.close();
    }
  }, 15000);

  it("zero budget answers the signed timeout before admission runs", async () => {
    let admissionCalls = 0;
    const { responder, client, stub } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
      responderTimeoutMs: 0,
      onAdmission: () => {
        admissionCalls += 1;
      },
    });
    try {
      const result = await client.assemble({ scope: ADMITTED_SCOPE });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("timeout");
      expect(admissionCalls, "zero budget must not admit").toBe(0);
      expectZeroPortReads(stub);
    } finally {
      client.close();
      responder.close();
    }
  }, 15000);

  it("an admission that outlives the serve budget answers the signed timeout, not NOT_AUTHORIZED", async () => {
    let admissionRan = false;
    const { responder, client } = await dialAssemble({
      entries: [assembleEntry("entry-a", 4)],
      capabilities: ["spoke-baseline"],
      responderTimeoutMs: 1000,
      onAdmission: () => {
        admissionRan = true;
      },
    });
    const nowSpy = vi.spyOn(Date, "now");
    try {
      const base = Date.now();
      // Admission itself consumes the budget: the deadline check after it must
      // answer the signed timeout rather than report the peer unauthorized.
      nowSpy.mockImplementation(() => (admissionRan ? base + 2000 : base));
      const result = await client.assemble({ scope: ADMITTED_SCOPE });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("timeout");
    } finally {
      nowSpy.mockRestore();
      client.close();
      responder.close();
    }
  }, 15000);

  it("a knowledge read released before the original deadline still cannot start the timeline read after the timeout", async () => {
    let resolveEntries:
      | ((value: SpokeResult<KnowledgeEntry[]>) => void)
      | undefined;
    const entriesPromise = new Promise<SpokeResult<KnowledgeEntry[]>>(
      (resolve) => {
        resolveEntries = resolve;
      },
    );
    let timelineReads = 0;
    const stub = assembleStubPorts([]);
    const ports: BaselinePorts = {
      ...stub.ports,
      listKnowledgeEntries: () => entriesPromise,
      listTimelineEvents: (scope) => {
        timelineReads += 1;
        return Promise.resolve(spokeOk([]));
      },
    };
    const { responder, client } = await dialWithResponder({
      ports,
      admittedScope: ADMITTED_SCOPE,
      clientManifest: assembleManifest("test-client", ["spoke-baseline"]),
      responderManifest: assembleManifest("test-responder", ["spoke-baseline"]),
      responderTimeoutMs: 25,
    });
    const nowSpy = vi.spyOn(Date, "now");
    try {
      // Freeze wall time before the original deadline so the release looks
      // like it happened in time; only the cancelled flag protects the
      // timeline read.
      const frozen = Date.now();
      nowSpy.mockReturnValue(frozen);
      const resultPromise = client.assemble({ scope: ADMITTED_SCOPE });
      // The responder answers the signed timeout while the knowledge read is
      // still pending, so this resolves before the read is released.
      const result = await resultPromise;
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.details?.kind).toBe("timeout");
      resolveEntries?.(spokeOk([assembleEntry("entry-a", 4)]));
      await delay(100);
      expect(timelineReads, "no post-timeout timeline read").toBe(0);
    } finally {
      nowSpy.mockRestore();
      client.close();
      responder.close();
    }
  }, 15000);
});

describe("connectResponder knowledge view serving (M4)", () => {
  const VIEW = "spoke-knowledge-view";

  function viewManifest(
    hostId: string,
    capabilities: string[],
  ): HostCapabilityManifest {
    return {
      ...schemaConformantManifest(),
      host_id: hostId,
      capabilities: capabilities as [string, ...string[]],
    };
  }

  function viewEntry(entryId: string, revision?: number): KnowledgeEntry {
    return {
      schema_version: 1,
      entry_id: entryId,
      entry_type: "character",
      canonical_name: `Entry ${entryId}`,
      status: "confirmed",
      body: { summary: `Summary of ${entryId}` },
      extensions: {},
      ...(revision !== undefined ? { revision } : {}),
    };
  }

  function viewStub(
    entries: KnowledgeEntry[],
    catalogs: Record<string, KnowledgeViewSectionCatalog>,
  ): {
    ports: BaselinePorts;
    reads: string[];
    lists: Scope[];
    providerCalls: { entryId: string; revision: number }[];
    provider: KnowledgeViewPort;
  } {
    const reads: string[] = [];
    const lists: Scope[] = [];
    const providerCalls: { entryId: string; revision: number }[] = [];
    const unexpected = (method: string) => () => {
      throw new Error(`knowledge view serving must not call ${method}`);
    };
    const ports: BaselinePorts = {
      getKnowledgeEntry: (entryId) => {
        reads.push(entryId);
        const found = entries.find((entry) => entry.entry_id === entryId);
        return Promise.resolve(
          found === undefined
            ? spokeReject(
                SpokeRejectCode.KNOWLEDGE_ENTRY_NOT_FOUND,
                `no entry ${entryId}`,
              )
            : spokeOk(found),
        );
      },
      putKnowledgeEntry: unexpected("putKnowledgeEntry"),
      listKnowledgeEntries: (scope) => {
        lists.push(scope);
        return Promise.resolve(spokeOk(entries));
      },
      getRelation: unexpected("getRelation"),
      putRelation: unexpected("putRelation"),
      listTimelineEvents: unexpected("listTimelineEvents"),
      putFindings: unexpected("putFindings"),
      listRules: unexpected("listRules"),
      getHostCapabilityManifest: unexpected("getHostCapabilityManifest"),
      listPeerHostCapabilityManifests: unexpected(
        "listPeerHostCapabilityManifests",
      ),
    };
    const provider: KnowledgeViewPort = {
      getKnowledgeViewSectionCatalog: async (entryId, revision) => {
        providerCalls.push({ entryId, revision });
        return spokeOk(
          catalogs[entryId] ?? { entry_id: entryId, revision, sections: [] },
        );
      },
    };
    return { ports, reads, lists, providerCalls, provider };
  }

  function twoSections(entryId: string, revision: number) {
    return {
      entry_id: entryId,
      revision,
      sections: [
        { section_id: "intro", label: "Intro", text: "alpha" },
        { section_id: "body", label: "Body", text: "beta" },
      ],
    };
  }

  async function dialView(options: {
    entries: KnowledgeEntry[];
    catalogs?: Record<string, KnowledgeViewSectionCatalog>;
    capabilities: string[];
    knowledgeView?: boolean;
    provider?: KnowledgeViewPort;
    knowledgeViewAccessor?: () => KnowledgeViewPort | undefined;
    denyAdmission?: boolean;
    onAdmission?: () => void;
    admittedScope?: Scope;
    responderTimeoutMs?: number;
    clientTransport?: DialResponderOptions["clientTransport"];
  }) {
    const stub = viewStub(options.entries, options.catalogs ?? {});
    const { responder, client } = await dialWithResponder({
      ports: stub.ports,
      admittedScope: options.admittedScope,
      onAdmission: options.onAdmission,
      knowledgeView:
        options.knowledgeView === false
          ? undefined
          : options.provider ?? stub.provider,
      knowledgeViewAccessor: options.knowledgeViewAccessor,
      knowledgeAdmission: options.denyAdmission
        ? () => spokeReject(SpokeRejectCode.NOT_AUTHORIZED, "denied")
        : undefined,
      responderTimeoutMs: options.responderTimeoutMs,
      clientTransport: options.clientTransport,
      clientManifest: viewManifest("view-client", options.capabilities),
      responderManifest: viewManifest("view-responder", options.capabilities),
    });
    return { responder, client, stub };
  }

  it("serves bare L0/L1 views for get and list, preserving order and outline", async () => {
    const entries = [viewEntry("entry-a", 4), viewEntry("entry-b", 2)];
    const { responder, client, stub } = await dialView({
      entries,
      catalogs: { "entry-a": twoSections("entry-a", 4) },
      capabilities: ["spoke-knowledge", VIEW],
    });
    try {
      const one = await client.getKnowledgeEntryView(
        "entry-a",
        { layers: ["l0", "l1"] } as KnowledgeViewRequest,
      );
      expect(one.ok).toBe(true);
      if (!one.ok) return;
      expect(one.value).toMatchObject({
        entry_id: "entry-a",
        revision: 4,
        summary: "Summary of entry-a",
        layers: ["l0", "l1"],
      });
      expect(one.value.outline?.map((handle) => handle.label)).toEqual([
        "Intro",
        "Body",
      ]);
      expect(one.value.outline?.[0]?.byte_size).toBe(5);
      expect("body" in one.value).toBe(false);
      expect("status" in one.value).toBe(false);

      const all = await client.listKnowledgeEntriesView(
        ADMITTED_SCOPE,
        { layers: ["l0", "l1"] } as KnowledgeViewRequest,
      );
      expect(all.ok).toBe(true);
      if (!all.ok) return;
      expect(all.value.map((view) => view.entry_id)).toEqual([
        "entry-a",
        "entry-b",
      ]);
      // Section-less L1 succeeds with an explicitly present empty outline.
      expect(all.value[1]?.layers).toEqual(["l0", "l1"]);
      expect(all.value[1]?.outline).toEqual([]);
      expect(stub.reads).toEqual(["entry-a"]);
      expect(stub.lists).toEqual([ADMITTED_SCOPE]);
      expect(stub.providerCalls).toEqual([
        { entryId: "entry-a", revision: 4 },
        { entryId: "entry-a", revision: 4 },
        { entryId: "entry-b", revision: 2 },
      ]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("refuses an unnegotiated view before the handler or provider, with zero calls", async () => {
    let admissions = 0;
    const { responder, client, stub } = await dialView({
      entries: [viewEntry("entry-a", 4)],
      capabilities: ["spoke-knowledge"],
      onAdmission: () => {
        admissions += 1;
      },
    });
    try {
      const result = await client.getKnowledgeEntryView(
        "entry-a",
        { layers: ["l0"] } as KnowledgeViewRequest,
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("capability_missing");
      expect(admissions).toBe(0);
      expect(stub.reads).toEqual([]);
      expect(stub.lists).toEqual([]);
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("sends negotiated L2 get/list refusals as invalid_input with zero reads", async () => {
    for (const op of ["get", "list"] as const) {
      const wire = recordWireResponses();
      let admissions = 0;
      const { responder, client, stub } = await dialView({
        entries: [viewEntry("entry-a", 4)],
        capabilities: ["spoke-knowledge", VIEW],
        onAdmission: () => {
          admissions += 1;
        },
        clientTransport: wire.transport,
      });
      try {
        const result =
          op === "get"
            ? await client.getKnowledgeEntryView(
                "entry-a",
                { layers: ["l2"] } as unknown as KnowledgeViewRequest,
              )
            : await client.listKnowledgeEntriesView(ADMITTED_SCOPE, {
                layers: ["l2"],
              } as unknown as KnowledgeViewRequest);
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(result.details?.reason).toBe("unsupported_view_layer");
        expect(result.details?.layer).toBe("l2");
        expect(wire.responses.at(-1)).toMatchObject({
          error: {
            code: "invalid_input",
            details: { reason: "unsupported_view_layer", layer: "l2" },
          },
        });
        expect(admissions).toBe(0);
        expect(stub.reads).toEqual([]);
        expect(stub.lists).toEqual([]);
        expect(stub.providerCalls).toEqual([]);
      } finally {
        client.close();
        responder.close();
      }
    }
  });

  it("rejects a malformed layer set as invalid_input before the capability gate", async () => {
    const { responder, client, stub } = await dialView({
      entries: [viewEntry("entry-a", 4)],
      capabilities: ["spoke-knowledge"],
    });
    try {
      const result = await client.getKnowledgeEntryView(
        "entry-a",
        { layers: ["l0", "l0"] } as unknown as KnowledgeViewRequest,
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(result.details?.field).toBe("layers");
      expect(result.details?.reason).toBeUndefined();
      expect(stub.reads).toEqual([]);
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("keeps baseline get/list full entries when no view is requested", async () => {
    const { responder, client } = await dialView({
      entries: [viewEntry("entry-a", 4)],
      capabilities: ["spoke-knowledge", VIEW],
    });
    try {
      const full = await client.getKnowledgeEntry("entry-a");
      expect(full.ok).toBe(true);
      if (!full.ok) return;
      expect(full.value.body).toEqual({ summary: "Summary of entry-a" });
      expect(full.value.status).toBe("confirmed");
      expect("layers" in full.value).toBe(false);

      const listed = await client.listKnowledgeEntries(ADMITTED_SCOPE);
      expect(listed.ok).toBe(true);
      if (!listed.ok) return;
      expect("layers" in listed.value[0]!).toBe(false);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("fails the whole view read when a candidate has no revision", async () => {
    const { responder, client, stub } = await dialView({
      entries: [viewEntry("entry-a")],
      capabilities: ["spoke-knowledge", VIEW],
    });
    try {
      const result = await client.listKnowledgeEntriesView(
        ADMITTED_SCOPE,
        { layers: ["l0"] } as KnowledgeViewRequest,
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toEqual({
        entry_id: "entry-a",
        field: "revision",
        capability: VIEW,
      });
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("refuses a cross-scope view request before any read", async () => {
    const { responder, client, stub } = await dialView({
      entries: [viewEntry("entry-a", 4)],
      capabilities: ["spoke-knowledge", "spoke-knowledge-scoped", VIEW],
    });
    try {
      const result = await client.getKnowledgeEntryView(
        "entry-a",
        { layers: ["l0"] } as KnowledgeViewRequest,
        { ...ADMITTED_SCOPE, scope_id: "other-scope" },
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.NOT_AUTHORIZED);
      expect(stub.reads).toEqual([]);
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("never touches the view accessor for a baseline assemble", async () => {
    const stub = viewStub([viewEntry("entry-a", 4)], {});
    const { responder, client } = await dialWithResponder({
      ports: {
        ...stub.ports,
        listTimelineEvents: () => Promise.resolve(spokeOk([])),
      },
      knowledgeViewAccessor: () => {
        throw new Error("baseline assemble must not read the view accessor");
      },
      clientManifest: viewManifest("baseline-client", ["spoke-baseline"]),
      responderManifest: viewManifest("baseline-responder", ["spoke-baseline"]),
    });
    try {
      const result = await client.assemble({ scope: ADMITTED_SCOPE });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      expect("packet" in result.value).toBe(true);
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("decodes the get selector before the view capability and L2 verdicts", async () => {
    const cases = [
      { capabilities: ["spoke-knowledge"], layers: ["l0"] },
      { capabilities: ["spoke-knowledge", VIEW], layers: ["l2"] },
    ] as const;
    for (const row of cases) {
      let admissions = 0;
      const { responder, client, stub } = await dialView({
        entries: [viewEntry("entry-a", 4)],
        capabilities: [...row.capabilities],
        onAdmission: () => {
          admissions += 1;
        },
      });
      try {
        const result = await client.getKnowledgeEntryView(
          "",
          { layers: row.layers } as unknown as KnowledgeViewRequest,
        );
        expect(result.ok).toBe(false);
        if (result.ok) return;
        expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
        expect(result.message).toContain("entry_id");
        expect(result.details?.op).toBe("port.knowledge.get");
        expect(admissions).toBe(0);
        expect(stub.reads).toEqual([]);
        expect(stub.providerCalls).toEqual([]);
      } finally {
        client.close();
        responder.close();
      }
    }
  });

  it("preflights every list revision before any catalog read", async () => {
    const versioned = viewEntry("entry-a", 4);
    const unversioned = viewEntry("entry-b");
    const stub = viewStub([versioned, unversioned], {});
    // A catalog read for the versioned entry would fail; the frozen
    // missing-revision refusal must win without ever reading it.
    const provider: KnowledgeViewPort = {
      getKnowledgeViewSectionCatalog: async () => {
        throw new Error("catalog must not be read before the revision preflight");
      },
    };
    const { responder, client } = await dialWithResponder({
      ports: stub.ports,
      knowledgeView: provider,
      clientManifest: viewManifest("preflight-client", ["spoke-knowledge", VIEW]),
      responderManifest: viewManifest("preflight-responder", [
        "spoke-knowledge",
        VIEW,
      ]),
    });
    try {
      const result = await client.listKnowledgeEntriesView(
        ADMITTED_SCOPE,
        { layers: ["l0"] } as KnowledgeViewRequest,
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toEqual({
        entry_id: "entry-b",
        field: "revision",
        capability: VIEW,
      });
    } finally {
      client.close();
      responder.close();
    }
  });

  it("starts no get catalog read after the serve budget expires", async () => {
    const entry = viewEntry("entry-a", 4);
    const stub = viewStub([entry], {});
    const ports: BaselinePorts = {
      ...stub.ports,
      getKnowledgeEntry: async () => {
        await delay(60);
        return spokeOk(entry);
      },
    };
    const { responder, client } = await dialWithResponder({
      ports,
      responderTimeoutMs: 10,
      knowledgeView: stub.provider,
      clientManifest: viewManifest("slow-get-client", ["spoke-knowledge", VIEW]),
      responderManifest: viewManifest("slow-get-responder", [
        "spoke-knowledge",
        VIEW,
      ]),
    });
    try {
      const result = await client.getKnowledgeEntryView(
        "entry-a",
        { layers: ["l0", "l1"] } as KnowledgeViewRequest,
      );
      expect(result.ok).toBe(false);
      await delay(90);
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("starts no further list catalog read after the serve budget expires", async () => {
    const stub = viewStub(
      [viewEntry("entry-a", 4), viewEntry("entry-b", 2)],
      {},
    );
    let first = true;
    const provider: KnowledgeViewPort = {
      getKnowledgeViewSectionCatalog: async (entryId, revision) => {
        stub.providerCalls.push({ entryId, revision });
        if (first) {
          first = false;
          await delay(60);
        }
        return spokeOk({ entry_id: entryId, revision, sections: [] });
      },
    };
    const { responder, client } = await dialWithResponder({
      ports: stub.ports,
      responderTimeoutMs: 10,
      knowledgeView: provider,
      clientManifest: viewManifest("slow-list-client", [
        "spoke-knowledge",
        VIEW,
      ]),
      responderManifest: viewManifest("slow-list-responder", [
        "spoke-knowledge",
        VIEW,
      ]),
    });
    try {
      const result = await client.listKnowledgeEntriesView(
        ADMITTED_SCOPE,
        { layers: ["l0", "l1"] } as KnowledgeViewRequest,
      );
      expect(result.ok).toBe(false);
      await delay(90);
      expect(stub.providerCalls).toEqual([{ entryId: "entry-a", revision: 4 }]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("starts no further assemble catalog read after the serve budget expires", async () => {
    const stub = viewStub(
      [viewEntry("entry-a", 4), viewEntry("entry-b", 2)],
      {},
    );
    let first = true;
    const provider: KnowledgeViewPort = {
      getKnowledgeViewSectionCatalog: async (entryId, revision) => {
        stub.providerCalls.push({ entryId, revision });
        if (first) {
          first = false;
          await delay(60);
        }
        return spokeOk({ entry_id: entryId, revision, sections: [] });
      },
    };
    const { responder, client } = await dialWithResponder({
      ports: {
        ...stub.ports,
        listTimelineEvents: () => Promise.resolve(spokeOk([])),
      },
      responderTimeoutMs: 10,
      knowledgeView: provider,
      clientManifest: viewManifest("slow-assemble-client", [
        "spoke-baseline",
        "spoke-knowledge",
        VIEW,
      ]),
      responderManifest: viewManifest("slow-assemble-responder", [
        "spoke-baseline",
        "spoke-knowledge",
        VIEW,
      ]),
    });
    try {
      const result = await client.assemble({
        scope: ADMITTED_SCOPE,
        knowledge_view: { layers: ["l0", "l1"] } as KnowledgeViewRequest,
      });
      expect(result.ok).toBe(false);
      await delay(90);
      expect(stub.providerCalls).toEqual([{ entryId: "entry-a", revision: 4 }]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("refuses an L1 view request when the section provider face is absent", async () => {
    const { responder, client, stub } = await dialView({
      entries: [viewEntry("entry-a", 4)],
      capabilities: ["spoke-knowledge", VIEW],
      knowledgeView: false,
    });
    try {
      const result = await client.getKnowledgeEntryView(
        "entry-a",
        { layers: ["l0", "l1"] } as KnowledgeViewRequest,
      );
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.message).toContain("getKnowledgeViewSectionCatalog");
      expect(stub.reads).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("serves L0 get and list without a section provider", async () => {
    const { responder, client, stub } = await dialView({
      entries: [viewEntry("entry-a", 4)],
      capabilities: ["spoke-knowledge", VIEW],
      knowledgeView: false,
    });
    try {
      const one = await client.getKnowledgeEntryView(
        "entry-a",
        { layers: ["l0"] } as KnowledgeViewRequest,
      );
      expect(one.ok).toBe(true);
      if (one.ok) {
        expect(one.value).toMatchObject({
          entry_id: "entry-a",
          revision: 4,
          layers: ["l0"],
        });
        expect(one.value).not.toHaveProperty("outline");
      }

      const all = await client.listKnowledgeEntriesView(
        ADMITTED_SCOPE,
        { layers: ["l0"] } as KnowledgeViewRequest,
      );
      expect(all.ok).toBe(true);
      if (all.ok) {
        expect(all.value.map((view) => view.entry_id)).toEqual(["entry-a"]);
        expect(all.value[0]?.layers).toEqual(["l0"]);
      }
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers a uniform NOT_AUTHORIZED for a denied view request regardless of the provider face", async () => {
    const variants: {
      id: string;
      knowledgeView?: boolean;
      knowledgeViewAccessor?: () => KnowledgeViewPort | undefined;
    }[] = [
      // No accessor configured at all: the old ordering answered
      // CAPABILITY_PORT_MISSING here, before the denial was known.
      { id: "absent provider", knowledgeView: false },
      {
        id: "counting accessor",
        knowledgeViewAccessor: () => ({
          getKnowledgeViewSectionCatalog: async (entryId, revision) =>
            spokeOk({ entry_id: entryId, revision, sections: [] }),
        }),
      },
      {
        id: "throwing accessor",
        knowledgeViewAccessor: (): KnowledgeViewPort => {
          throw new Error("denied request must not run the accessor");
        },
      },
    ];
    for (const variant of variants) {
      for (const op of ["get", "list"] as const) {
        let accessorCalls = 0;
        let admissions = 0;
        const { responder, client, stub } = await dialView({
          entries: [viewEntry("entry-a", 4)],
          capabilities: ["spoke-knowledge", VIEW],
          denyAdmission: true,
          onAdmission: () => {
            admissions += 1;
          },
          ...(variant.knowledgeView === false
            ? { knowledgeView: false }
            : {}),
          ...(variant.knowledgeViewAccessor === undefined
            ? {}
            : {
                knowledgeViewAccessor: () => {
                  accessorCalls += 1;
                  return variant.knowledgeViewAccessor?.();
                },
              }),
        });
        try {
          const result =
            op === "get"
              ? await client.getKnowledgeEntryView(
                  "entry-a",
                  { layers: ["l0"] } as KnowledgeViewRequest,
                )
              : await client.listKnowledgeEntriesView(
                  ADMITTED_SCOPE,
                  { layers: ["l0"] } as KnowledgeViewRequest,
                );
          const label = `${variant.id}/${op}`;
          expect(result.ok, label).toBe(false);
          if (result.ok) continue;
          expect(result.code, label).toBe(SpokeRejectCode.NOT_AUTHORIZED);
          expect(result.message, label).toBe("knowledge scope not authorized");
          expect(admissions, `${label} admission`).toBe(1);
          expect(accessorCalls, `${label} accessor`).toBe(0);
          expect(stub.reads, `${label} reads`).toEqual([]);
          expect(stub.lists, `${label} lists`).toEqual([]);
          expect(stub.providerCalls, `${label} catalogs`).toEqual([]);
        } finally {
          client.close();
          responder.close();
        }
      }
    }
  });

  it("maps a throwing view accessor to a signed INTERNAL_ERROR for get and list", async () => {
    for (const op of ["get", "list"] as const) {
      const { responder, client, stub } = await dialView({
        entries: [viewEntry("entry-a", 4)],
        capabilities: ["spoke-knowledge", VIEW],
        knowledgeViewAccessor: () => {
          throw new Error("view accessor boom");
        },
      });
      try {
        const result =
          op === "get"
            ? await client.getKnowledgeEntryView(
                "entry-a",
                { layers: ["l0"] } as KnowledgeViewRequest,
              )
            : await client.listKnowledgeEntriesView(
                ADMITTED_SCOPE,
                { layers: ["l0"] } as KnowledgeViewRequest,
              );
        expect(result.ok, op).toBe(false);
        if (result.ok) continue;
        expect(result.code, op).toBe(SpokeRejectCode.INTERNAL_ERROR);
        // The accessor's own catch, not the generic `invoke failed:` wrapper.
        expect(result.message, op).toBe("view accessor boom");
        expect(stub.reads, `${op} reads`).toEqual([]);
        expect(stub.lists, `${op} lists`).toEqual([]);
        expect(stub.providerCalls, `${op} catalogs`).toEqual([]);
        expect(responder.state).toBe("Established");
      } finally {
        client.close();
        responder.close();
      }
    }
  });

  it("refuses before any store read when the accessor consumes the serve budget", async () => {
    for (const op of ["get", "list"] as const) {
      let providerCalls = 0;
      const { responder, client, stub } = await dialView({
        entries: [viewEntry("entry-a", 4)],
        capabilities: ["spoke-knowledge", VIEW],
        responderTimeoutMs: 5,
        knowledgeViewAccessor: () => {
          const end = Date.now() + 40;
          while (Date.now() < end) {
            // Synchronous stall: the accessor is charged to the serve budget.
          }
          return {
            getKnowledgeViewSectionCatalog: async (entryId, revision) => {
              providerCalls += 1;
              return spokeOk({ entry_id: entryId, revision, sections: [] });
            },
          };
        },
      });
      try {
        const result =
          op === "get"
            ? await client.getKnowledgeEntryView(
                "entry-a",
                { layers: ["l0"] } as KnowledgeViewRequest,
              )
            : await client.listKnowledgeEntriesView(
                ADMITTED_SCOPE,
                { layers: ["l0"] } as KnowledgeViewRequest,
              );
        expect(result.ok, op).toBe(false);
        if (result.ok) continue;
        expect(result.code, op).toBe(SpokeRejectCode.INTERNAL_ERROR);
        expect(result.details?.kind, op).toBe("timeout");
        expect(stub.reads, `${op} reads`).toEqual([]);
        expect(stub.lists, `${op} lists`).toEqual([]);
        expect(providerCalls, `${op} catalogs`).toBe(0);
      } finally {
        client.close();
        responder.close();
      }
    }
  });

  it("never touches the view accessor for a baseline get or list", async () => {
    const { responder, client, stub } = await dialView({
      entries: [viewEntry("entry-a", 4)],
      capabilities: ["spoke-knowledge", VIEW],
      knowledgeViewAccessor: () => {
        throw new Error("baseline get/list must not read the view accessor");
      },
    });
    try {
      const full = await client.getKnowledgeEntry("entry-a");
      expect(full.ok).toBe(true);
      if (!full.ok) return;
      expect(full.value.body).toEqual({ summary: "Summary of entry-a" });
      const listed = await client.listKnowledgeEntries(ADMITTED_SCOPE);
      expect(listed.ok).toBe(true);
      if (!listed.ok) return;
      expect(listed.value[0]?.entry_id).toBe("entry-a");
      expect(stub.providerCalls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });
});

describe("connectResponder hydration serving (M5)", () => {
  const VIEW = CAPABILITY_SPOKE_KNOWLEDGE_VIEW;
  const PRINCIPAL: Principal = { principal_id: "prn_hydration", extensions: {} };
  const HANDLE: HydrationHandle = {
    entry_id: "entry-a",
    revision: 2,
    section_id: "intro",
    label: "Intro",
    byte_size: 5,
  };

  function hydrationManifest(
    hostId: string,
    capabilities: readonly string[],
  ): HostCapabilityManifest {
    return manifestWithCaps(hostId, capabilities);
  }

  function stubPort(
    textFor: (handle: HydrationHandle) => string | undefined,
    calls: HydrationHandle[],
    rejection?: () => SpokeReject,
  ): KnowledgeHydrationPort {
    return {
      readKnowledgeHydrationSpan: async (_principal, _scope, handle) => {
        calls.push(handle);
        if (rejection !== undefined) {
          return rejection();
        }
        const text = textFor(handle);
        return text === undefined
          ? spokeOk<KnowledgeHydrateSpan | undefined>(undefined)
          : spokeOk<KnowledgeHydrateSpan | undefined>({ handle, text });
      },
    };
  }

  function service(
    port: KnowledgeHydrationPort,
    admitted: () => SpokeResult<{ principal: Principal; scope: Scope }> = () =>
      spokeOk({ principal: PRINCIPAL, scope: ADMITTED_SCOPE }),
  ): RemoteHydrationService {
    return new HydrationPortService(port, () => admitted());
  }

  async function dialHydration(options: {
    capabilities?: readonly string[];
    hydration?: RemoteHydrationService;
    responderTimeoutMs?: number;
  }) {
    const capabilities = options.capabilities ?? ["spoke-baseline"];
    return dialWithResponder({
      ports: asBaselineOnly(new ToyWorldAdapter()),
      hydration: options.hydration,
      responderTimeoutMs: options.responderTimeoutMs,
      clientManifest: hydrationManifest("hydration-client", capabilities),
      responderManifest: hydrationManifest("hydration-responder", capabilities),
    });
  }

  it("registers knowledge.hydrate on the view capability and preserves reserved names", () => {
    expect(requiredCapability(KNOWLEDGE_OP_HYDRATE)).toBe(VIEW);
    expect(reservedPrefixOp("knowledge.hydrate")).toBe(false);
    expect(reservedPrefixOp("knowledge.archive")).toBe(true);
  });

  it("answers a malformed handle set with INVALID_INPUT before the capability gate", async () => {
    const calls: HydrationHandle[] = [];
    const { responder, client } = await dialHydration({
      hydration: service(stubPort(() => "alpha", calls)),
    });
    try {
      const result = await client.hydrateKnowledge({
        handles: [],
      } as unknown as KnowledgeHydrateRequest);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(result.details?.field).toBe("handles");
      expect(calls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers capability_missing for an unnegotiated valid request before any port call", async () => {
    const calls: HydrationHandle[] = [];
    const { responder, client } = await dialHydration({
      hydration: service(stubPort(() => "alpha", calls)),
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [HANDLE] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.wire_code).toBe("capability_missing");
      expect(calls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers CAPABILITY_PORT_MISSING with the port method when no service face is attached", async () => {
    const { responder, client } = await dialHydration({ capabilities: [VIEW] });
    try {
      const result = await client.hydrateKnowledge({ handles: [HANDLE] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
      expect(result.details?.method).toBe("readKnowledgeHydrationSpan");
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers NOT_AUTHORIZED from admission with zero port calls", async () => {
    const calls: HydrationHandle[] = [];
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: service(stubPort(() => "alpha", calls), () =>
        spokeReject(SpokeRejectCode.NOT_AUTHORIZED, "denied"),
      ),
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [HANDLE] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.NOT_AUTHORIZED);
      expect(calls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("passes a provider refusal through unchanged and stops the walk", async () => {
    const calls: HydrationHandle[] = [];
    const second: HydrationHandle = { ...HANDLE, section_id: "body", label: "Body" };
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: service(
        stubPort(() => "alpha", calls, () =>
          spokeReject(SpokeRejectCode.NOT_FOUND, "gone", {
            reason: "provider-gone",
            entry_id: "entry-a",
          }),
        ),
      ),
    });
    try {
      const result = await client.hydrateKnowledge({
        handles: [HANDLE, second],
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.NOT_FOUND);
      expect(result.message).toBe("gone");
      expect(result.details).toEqual({
        reason: "provider-gone",
        entry_id: "entry-a",
      });
      expect(calls).toEqual([HANDLE]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("forwards an undeclared top-level member to the responder closed-shape gate", async () => {
    const calls: HydrationHandle[] = [];
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: service(stubPort(() => "alpha", calls)),
    });
    try {
      const request: KnowledgeHydrateRequest = { handles: [HANDLE] };
      (request as unknown as Record<string, unknown>).extra = true;
      const result = await client.hydrateKnowledge(request);
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(calls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("maps any admission refusal to NOT_AUTHORIZED with zero provider calls", async () => {
    const calls: HydrationHandle[] = [];
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: service(stubPort(() => "alpha", calls), () =>
        spokeReject(SpokeRejectCode.CAPABILITY_PORT_MISSING, "no admission face", {
          method: "admit",
        }),
      ),
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [HANDLE] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.NOT_AUTHORIZED);
      // The admission callback's own details never reach the wire.
      expect(result.details).toBeUndefined();
      expect(calls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("serves a same-length digest verification fault as INVALID_PACKET_INPUT", async () => {
    const calls: HydrationHandle[] = [];
    const digested: HydrationHandle = {
      ...HANDLE,
      digest: {
        algorithm: "sha256",
        value: createHash("sha256")
          .update(Buffer.from("alpha", "utf8"))
          .digest("hex"),
      },
    };
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: service(stubPort(() => "bravo", calls)),
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [digested] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toEqual({
        entry_id: "entry-a",
        section_id: "intro",
        field: "digest",
        capability: VIEW,
      });
      expect(calls).toEqual([digested]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers a throwing hydration service with INTERNAL_ERROR, never OUTCOME_UNCERTAIN", async () => {
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: {
        invoke: async () => {
          throw new Error("hydration provider exploded");
        },
      },
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [HANDLE] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.code).not.toBe(SpokeRejectCode.OUTCOME_UNCERTAIN);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("answers a serve-budget expiry with INTERNAL_ERROR kind timeout and no retry_class", async () => {
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      responderTimeoutMs: 10,
      hydration: {
        invoke: () =>
          new Promise<SpokeResult<unknown>>(() => {
            // Never settles: only the serve budget can answer.
          }),
      },
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [HANDLE] });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details).toEqual({ kind: "timeout" });
    } finally {
      client.close();
      responder.close();
    }
  }, 15000);

  it("signs a closed {handle, text} span for an enriched provider result", async () => {
    const manifest = hydrationManifest("raw-hydration-responder", [VIEW]);
    const enrichedPort: KnowledgeHydrationPort = {
      readKnowledgeHydrationSpan: async (_principal, _scope, handle) =>
        spokeOk({
          handle,
          text: "alpha",
          provider_note: "local-only-metadata",
        } as unknown as KnowledgeHydrateSpan),
    };
    const { responder, clientEnd, seedClient, pubkeyResponder, peerIdResponder } =
      await startRawResponder({
        manifest,
        hydration: new HydrationPortService(enrichedPort, () =>
          spokeOk({ principal: PRINCIPAL, scope: ADMITTED_SCOPE }),
        ),
      });
    try {
      const { session_id: sessionId } = await rawHandshake(clientEnd, {
        seed: seedClient,
        manifest,
        pubkeyResponder,
        peerIdResponder,
      });
      await clientEnd.send(
        encodeEnvelope(
          await signInvokeRequest(seedClient, {
            session_id: sessionId,
            sequence: 0,
            request_id: "raw-hydrate-enriched-span",
            op: KNOWLEDGE_OP_HYDRATE,
            payload: { handles: [HANDLE] },
          }),
        ),
      );
      const response = decodeEnvelope(await clientEnd.recv()) as {
        payload: { spans: Record<string, unknown>[] };
      };
      expect(response.payload.spans).toEqual([
        { handle: HANDLE, text: "alpha" },
      ]);
    } finally {
      responder.close();
    }
  }, 15000);

  it("serves a pinned span whose handle pins the legal 2^53 endpoint", async () => {
    const endpoint: HydrationHandle = { ...HANDLE, revision: 2 ** 53 };
    const calls: HydrationHandle[] = [];
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: service(stubPort(() => "alpha", calls)),
    });
    try {
      const result = await client.hydrateKnowledge({ handles: [endpoint] });
      expect(result.ok).toBe(true);
      if (!result.ok) return;
      expect(result.value.spans.map((span) => span.handle)).toEqual([endpoint]);
      expect(calls).toEqual([endpoint]);
    } finally {
      client.close();
      responder.close();
    }
  });

  it("refuses a revision above 2^53 at envelope auth with zero port calls", async () => {
    const calls: HydrationHandle[] = [];
    const { responder, client } = await dialHydration({
      capabilities: [VIEW],
      hydration: service(stubPort(() => "alpha", calls)),
    });
    try {
      const result = await client.hydrateKnowledge({
        handles: [{ ...HANDLE, revision: 2 ** 53 + 2 }],
      });
      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.code).toBe(SpokeRejectCode.INTERNAL_ERROR);
      expect(result.details?.kind).toBe("transport");
      expect(calls).toEqual([]);
    } finally {
      client.close();
      responder.close();
    }
  });
});
