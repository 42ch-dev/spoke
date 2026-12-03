import { describe, expect, it } from "vitest";

import type {
  ConnectInvokeRequest,
  ConnectInvokeResponse,
  ConnectSession,
} from "@42ch/spoke-schemas";

import canonicalize from "canonicalize";

import { getPublicKeyEd25519 } from "../../src/crypto.js";
import { derivePeerIdFromEd25519Pubkey } from "../../src/identity.js";
import {
  ALGORITHM_INVOKE_REQUEST_JCS_V1,
  ALGORITHM_INVOKE_RESPONSE_JCS_V1,
  ALGORITHM_SESSION_JCS_V1,
  EnvelopeAuthError,
  authenticateInvokeRequest,
  authenticateInvokeResponse,
  authenticateSession,
  verifyInvokeRequestAuth,
  verifyInvokeResponseAuth,
  verifySessionAuth,
} from "../../src/core/envelope-auth.js";
import type {
  EnvelopeAuthErrorKind,
  InvokeRequestSignInput,
  InvokeResponseSignInput,
  SessionSignInput,
} from "../../src/core/envelope-auth.js";

const EMITTER_SEED = new Uint8Array(32).fill(7);
const EMITTER_PUBKEY = getPublicKeyEd25519(EMITTER_SEED);
const OTHER_SEED = new Uint8Array(32).fill(8);
const OTHER_PUBKEY = getPublicKeyEd25519(OTHER_SEED);
const INITIATOR_SEED = new Uint8Array(32).fill(9);
const RESPONDER_SEED = new Uint8Array(32).fill(10);

const INITIATOR_PEER_ID = peerOf(INITIATOR_SEED);
const RESPONDER_PEER_ID = peerOf(RESPONDER_SEED);
const SESSION_ID = "session-0001";

function peerOf(seed: Uint8Array): string {
  return derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seed));
}

function opaqueAuth(auth: unknown): ConnectInvokeRequest["auth"] {
  return auth as ConnectInvokeRequest["auth"];
}

async function rejectsWithKind(
  promise: Promise<unknown>,
  kind: EnvelopeAuthErrorKind,
): Promise<void> {
  await expect(promise).rejects.toMatchObject({ kind });
}

function nonCanonicalSignature(encoded: string): string {
  const last = encoded[encoded.length - 1];
  const sibling =
    ({ A: "B", Q: "R", g: "h", w: "x" } as Record<string, string>)[last] ?? "A";
  return encoded.slice(0, -1) + sibling;
}

function sessionInput(): SessionSignInput {
  return {
    session_id: SESSION_ID,
    initiator_peer_id: INITIATOR_PEER_ID,
    responder_peer_id: RESPONDER_PEER_ID,
    opened_at: "2026-08-05T00:00:00Z",
    negotiated_capabilities: ["spoke-connect"],
    initial_sequence: 0,
  };
}

function requestInput(extra: Partial<InvokeRequestSignInput> = {}): InvokeRequestSignInput {
  return {
    session_id: SESSION_ID,
    sequence: 0,
    request_id: "req-0001",
    op: "upsert",
    payload: { collection: "notes", id: "n1", value: { title: "hello" } },
    ...extra,
  };
}

function responseSuccessInput(): InvokeResponseSignInput {
  return {
    session_id: SESSION_ID,
    sequence: 0,
    request_id: "req-0001",
    payload: { ok: true, result: { id: "n1" } },
  };
}

function responseErrorInput(): InvokeResponseSignInput {
  return {
    session_id: SESSION_ID,
    sequence: 0,
    request_id: "req-0001",
    error: { code: "op_unsupported", message: "unknown op", extensions: {} },
  };
}

describe("algorithm ids (locked, contract §2)", () => {
  it("exposes the three locked algorithm ids verbatim", () => {
    expect(ALGORITHM_SESSION_JCS_V1).toBe("spoke-connect-session-jcs-v1");
    expect(ALGORITHM_INVOKE_REQUEST_JCS_V1).toBe("spoke-connect-invoke-request-jcs-v1");
    expect(ALGORITHM_INVOKE_RESPONSE_JCS_V1).toBe("spoke-connect-invoke-response-jcs-v1");
  });
});

describe("ConnectSession envelope auth (spoke-connect-session-jcs-v1)", () => {
  it("signs a session snapshot to an 86-char signature and verifies (happy path)", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    expect(session.signature).toMatch(/^[A-Za-z0-9_-]{86}$/);
    expect(session.extensions).toEqual({});
    await verifySessionAuth(
      EMITTER_PUBKEY,
      session,
      INITIATOR_PEER_ID,
      RESPONDER_PEER_ID,
    );
  });

  it("rejects a tampered signed field (envelope_auth_invalid)", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    const tampered = {
      ...session,
      opened_at: "2026-08-06T00:00:00Z",
    };
    await rejectsWithKind(
      verifySessionAuth(EMITTER_PUBKEY, tampered, INITIATOR_PEER_ID, RESPONDER_PEER_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a session missing its signature (envelope_auth_missing)", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    const { signature: _signature, ...missing } = session as unknown as Record<string, unknown>;
    await rejectsWithKind(
      verifySessionAuth(
        EMITTER_PUBKEY,
        missing as unknown as ConnectSession,
        INITIATOR_PEER_ID,
        RESPONDER_PEER_ID,
      ),
      "envelope_auth_missing",
    );
  });

  it("rejects a non-canonical signature encoding (envelope_auth_invalid)", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    const nonCanonical = { ...session, signature: nonCanonicalSignature(session.signature) };
    await rejectsWithKind(
      verifySessionAuth(EMITTER_PUBKEY, nonCanonical, INITIATOR_PEER_ID, RESPONDER_PEER_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a signature verified with the wrong public key (envelope_auth_invalid)", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    await rejectsWithKind(
      verifySessionAuth(OTHER_PUBKEY, session, INITIATOR_PEER_ID, RESPONDER_PEER_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects peer ids that do not match the authenticated hellos (envelope_auth_session_unbound)", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    await rejectsWithKind(
      verifySessionAuth(EMITTER_PUBKEY, session, peerOf(OTHER_SEED), RESPONDER_PEER_ID),
      "envelope_auth_session_unbound",
    );
  });

  it("rejects an unknown wire key (field-set drift, envelope_auth_invalid)", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    const drifted = { ...session, rogue: "field" } as unknown as ConnectSession;
    await rejectsWithKind(
      verifySessionAuth(EMITTER_PUBKEY, drifted, INITIATOR_PEER_ID, RESPONDER_PEER_ID),
      "envelope_auth_invalid",
    );
  });

  it("carries the locked machine shape: code auth_failed + details.kind", async () => {
    const session = await authenticateSession(EMITTER_SEED, sessionInput());
    const err = await verifySessionAuth(
      OTHER_PUBKEY,
      session,
      INITIATOR_PEER_ID,
      RESPONDER_PEER_ID,
    ).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(EnvelopeAuthError);
    expect((err as EnvelopeAuthError).code).toBe("auth_failed");
    expect((err as EnvelopeAuthError).kind).toBe("envelope_auth_invalid");
    expect((err as EnvelopeAuthError).details).toEqual({
      kind: "envelope_auth_invalid",
    });
  });
});

describe("ConnectInvokeRequest envelope auth (spoke-connect-invoke-request-jcs-v1)", () => {
  it("signs a request WITH auth and verifies (auth bound when present)", async () => {
    const auth = { method: "capability-token", sig: "opaque" };
    const request = await authenticateInvokeRequest(
      EMITTER_SEED,
      requestInput({ auth }),
    );
    expect(request.auth).toEqual(auth);
    expect(request.signature).toMatch(/^[A-Za-z0-9_-]{86}$/);
    await verifyInvokeRequestAuth(EMITTER_PUBKEY, request, SESSION_ID);
  });

  it("signs a request WITHOUT auth and verifies (auth absent in the signed object)", async () => {
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput());
    expect("auth" in request).toBe(false);
    await verifyInvokeRequestAuth(EMITTER_PUBKEY, request, SESSION_ID);
  });

  it("signs a request with scalar auth and verifies (OpaqueJson bound verbatim)", async () => {
    const auth = opaqueAuth("opaque-token");
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput({ auth }));
    expect(request.auth).toBe(auth);
    await verifyInvokeRequestAuth(EMITTER_PUBKEY, request, SESSION_ID);
  });

  it("signs a request with null auth and verifies (OpaqueJson bound verbatim)", async () => {
    const request = await authenticateInvokeRequest(
      EMITTER_SEED,
      requestInput({ auth: opaqueAuth(null) }),
    );
    expect(request.auth).toBeNull();
    await verifyInvokeRequestAuth(EMITTER_PUBKEY, request, SESSION_ID);
  });

  it("signs a request with array auth and verifies (OpaqueJson bound verbatim)", async () => {
    const auth = opaqueAuth(["capability-token", { sig: "opaque" }]);
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput({ auth }));
    expect(request.auth).toEqual(auth);
    await verifyInvokeRequestAuth(EMITTER_PUBKEY, request, SESSION_ID);
  });

  it("rejects a tampered scalar auth (envelope_auth_invalid)", async () => {
    const request = await authenticateInvokeRequest(
      EMITTER_SEED,
      requestInput({ auth: opaqueAuth("opaque-token") }),
    );
    const tampered = { ...request, auth: opaqueAuth("forged-token") };
    await rejectsWithKind(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, tampered, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a tampered payload (envelope_auth_invalid)", async () => {
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput());
    const tampered = {
      ...request,
      payload: { collection: "notes", id: "n1", value: { title: "tampered" } },
    };
    await rejectsWithKind(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, tampered, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a tampered auth field (auth is trust-affecting and bound)", async () => {
    const request = await authenticateInvokeRequest(
      EMITTER_SEED,
      requestInput({ auth: { method: "capability-token", sig: "opaque" } }),
    );
    const tampered = { ...request, auth: { method: "capability-token", sig: "forged" } };
    await rejectsWithKind(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, tampered, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a request whose auth was stripped after signing (envelope_auth_invalid)", async () => {
    const request = await authenticateInvokeRequest(
      EMITTER_SEED,
      requestInput({ auth: { method: "capability-token", sig: "opaque" } }),
    );
    const stripped = { ...request } as Partial<ConnectInvokeRequest>;
    delete stripped.auth;
    await rejectsWithKind(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, stripped as ConnectInvokeRequest, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a request with auth added after signing (envelope_auth_invalid)", async () => {
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput());
    const forged = { ...request, auth: { method: "capability-token", sig: "opaque" } };
    await rejectsWithKind(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, forged, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a request missing its signature (envelope_auth_missing)", async () => {
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput());
    const { signature: _signature, ...missing } = request as unknown as Record<string, unknown>;
    await rejectsWithKind(
      verifyInvokeRequestAuth(
        EMITTER_PUBKEY,
        missing as unknown as ConnectInvokeRequest,
        SESSION_ID,
      ),
      "envelope_auth_missing",
    );
  });

  it("rejects a session_id not bound to the session (envelope_auth_session_unbound)", async () => {
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput());
    await rejectsWithKind(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, request, "session-other"),
      "envelope_auth_session_unbound",
    );
  });

  it("rejects an unknown wire key (field-set drift, envelope_auth_invalid)", async () => {
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput());
    const drifted = { ...request, rogue: "field" } as unknown as ConnectInvokeRequest;
    await rejectsWithKind(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, drifted, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a non-32-byte verify public key with CoreError crypto (local misuse, not a wire kind)", async () => {
    const request = await authenticateInvokeRequest(EMITTER_SEED, requestInput());
    const shortKey = new Uint8Array(16).fill(7);
    await expect(
      verifyInvokeRequestAuth(shortKey, request, SESSION_ID),
    ).rejects.toMatchObject({ name: "CoreError", code: "crypto" });
  });
});

describe("ConnectInvokeResponse envelope auth (spoke-connect-invoke-response-jcs-v1)", () => {
  it("signs and verifies the SUCCESS branch (payload signed object)", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseSuccessInput());
    expect("payload" in response).toBe(true);
    expect("error" in response).toBe(false);
    expect(response.signature).toMatch(/^[A-Za-z0-9_-]{86}$/);
    await verifyInvokeResponseAuth(EMITTER_PUBKEY, response, SESSION_ID);
  });

  it("signs and verifies the ERROR branch (error signed object)", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseErrorInput());
    expect("error" in response).toBe(true);
    expect("payload" in response).toBe(false);
    expect(response.signature).toMatch(/^[A-Za-z0-9_-]{86}$/);
    await verifyInvokeResponseAuth(EMITTER_PUBKEY, response, SESSION_ID);
  });

  it("rejects a tampered success payload (envelope_auth_invalid)", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseSuccessInput());
    const tampered = { ...response, payload: { ok: false, result: { id: "n2" } } };
    await rejectsWithKind(
      verifyInvokeResponseAuth(EMITTER_PUBKEY, tampered, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a tampered error envelope (envelope_auth_invalid)", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseErrorInput());
    const tampered = {
      ...response,
      error: { code: "internal_error", message: "forged", extensions: {} },
    };
    await rejectsWithKind(
      verifyInvokeResponseAuth(EMITTER_PUBKEY, tampered, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a response carrying BOTH branches (branches are never merged)", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseSuccessInput());
    const both = {
      ...response,
      error: { code: "op_unsupported", message: "x", extensions: {} },
    } as unknown as ConnectInvokeResponse;
    await rejectsWithKind(
      verifyInvokeResponseAuth(EMITTER_PUBKEY, both, SESSION_ID),
      "envelope_auth_invalid",
    );
  });

  it("rejects a response carrying NEITHER branch", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseSuccessInput());
    const { payload: _payload, ...neither } = response as unknown as Record<string, unknown>;
    await rejectsWithKind(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        neither as unknown as ConnectInvokeResponse,
        SESSION_ID,
      ),
      "envelope_auth_invalid",
    );
  });

  it("rejects a response missing its signature (envelope_auth_missing)", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseSuccessInput());
    const { signature: _signature, ...missing } = response as unknown as Record<string, unknown>;
    await rejectsWithKind(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        missing as unknown as ConnectInvokeResponse,
        SESSION_ID,
      ),
      "envelope_auth_missing",
    );
  });

  it("rejects a response whose session_id is not bound (envelope_auth_session_unbound)", async () => {
    const response = await authenticateInvokeResponse(EMITTER_SEED, responseErrorInput());
    await rejectsWithKind(
      verifyInvokeResponseAuth(EMITTER_PUBKEY, response, "session-other"),
      "envelope_auth_session_unbound",
    );
  });
});

describe("signed member domain (Rust core/jcs.rs parity)", () => {
  // Shared boundary contract: only a declared revision path may carry the
  // inclusive `2^53` endpoint into the signed identity; every other member
  // keeps the integer token Rust refuses at `serde_jcs`. The Rust lockstep
  // cases live in `crates/spoke-connect/src/core/envelope_auth.rs`
  // (`signed_object_respells_only_owning_revision_paths`).
  const ENDPOINT = 2 ** 53;

  async function refusal(request: InvokeRequestSignInput): Promise<Error> {
    try {
      await authenticateInvokeRequest(EMITTER_SEED, request);
    } catch (error) {
      expect(error).toMatchObject({ kind: "envelope_auth_invalid" });
      return error as Error;
    }
    throw new Error("expected the signed boundary to refuse the payload");
  }

  async function responseRefusal(response: InvokeResponseSignInput): Promise<Error> {
    try {
      await authenticateInvokeResponse(EMITTER_SEED, response);
    } catch (error) {
      expect(error).toMatchObject({ kind: "envelope_auth_invalid" });
      return error as Error;
    }
    throw new Error("expected the signed boundary to refuse the payload");
  }

  it("signs `relation.revision` at the endpoint and verifies the same bytes", async () => {
    const request = requestInput({
      op: "port.relation.put",
      payload: {
        relation: { relation_id: "rel_1", revision: ENDPOINT },
        expected_base_revision: null,
      },
    });
    const signed = await authenticateInvokeRequest(EMITTER_SEED, request);
    await expect(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, signed, SESSION_ID),
    ).resolves.toBeUndefined();
    const jcs = canonicalize({
      session_id: signed.session_id,
      sequence: signed.sequence,
      request_id: signed.request_id,
      op: signed.op,
      payload: signed.payload,
    });
    expect(jcs).toContain('"revision":9007199254740992');
  });

  it("signs the assemble request and response revision endpoints", async () => {
    const request = requestInput({
      op: "assemble",
      payload: {
        scope: { scope_id: "scope-1" },
        exclude_injected: [{ entry_id: "entry-a", revision: ENDPOINT }],
      },
    });
    const signedRequest = await authenticateInvokeRequest(EMITTER_SEED, request);
    await expect(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, signedRequest, SESSION_ID),
    ).resolves.toBeUndefined();

    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: {
          packet: {
            schema_version: 1,
            packet_id: "pkt-1",
            entries: [
              {
                entry_id: "entry-a",
                entry_type: "character",
                canonical_name: "A",
                revision: ENDPOINT,
              },
            ],
            extensions: {},
          },
        },
      },
      {},
      "assemble",
    );
    await expect(
      verifyInvokeResponseAuth(EMITTER_PUBKEY, response, SESSION_ID, "assemble"),
    ).resolves.toBeUndefined();

    // The same value outside its owning path stays refused.
    await expect(
      authenticateInvokeRequest(
        EMITTER_SEED,
        requestInput({
          op: "assemble",
          payload: {
            scope: { scope_id: "scope-1" },
            extensions: { revision: ENDPOINT },
          },
        }),
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("refuses an opaque `metadata.revision` and `metadata.counter` identically", async () => {
    const messages: string[] = [];
    for (const opaqueMember of ["revision", "counter"]) {
      messages.push(
        (await refusal(
          requestInput({
            op: "port.relation.put",
            payload: {
              relation: {
                relation_id: "rel_1",
                revision: 1,
                metadata: { [opaqueMember]: ENDPOINT },
              },
              expected_base_revision: null,
            },
          }),
        )).message,
      );
    }
    expect(messages[0]).toBe(messages[1]);
    expect(messages[0]).toContain("outside the revision member domain");
  });

  it("signs the adoption refusal `error.details.adopted_revision` at the endpoint", async () => {
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        error: {
          code: "REVISION_CONFLICT",
          message: "destination already anchors the source",
          details: { adopted_revision: ENDPOINT },
          extensions: {},
        },
      },
      {},
      "knowledge.adopt",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "knowledge.adopt",
      ),
    ).resolves.toBeUndefined();
  });

  it("signs the served adoption refusal `payload.error.details.adopted_revision` at the endpoint", async () => {
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: {
          error: {
            code: "REVISION_CONFLICT",
            message: "destination already anchors the source",
            details: { adopted_revision: ENDPOINT },
            extensions: {},
          },
          extensions: {},
        },
      },
      {},
      "knowledge.adopt",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "knowledge.adopt",
      ),
    ).resolves.toBeUndefined();
  });

  it("signs the adoption success variant's `entry.revision` at the endpoint", async () => {
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: {
          outcome: "adopted",
          entry: {
            revision: ENDPOINT,
            adoption_anchor: { source_revision: ENDPOINT },
          },
        },
      },
      {},
      "knowledge.adopt",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "knowledge.adopt",
      ),
    ).resolves.toBeUndefined();
  });

  it("signs a reverse-invoke success `payload.result` revision at the endpoint", async () => {
    const payload = {
      result: {
        revision: ENDPOINT,
        adoption_anchor: { source_revision: ENDPOINT },
      },
    };
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload,
      },
      {},
      "port.knowledge.put",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "port.knowledge.put",
      ),
    ).resolves.toBeUndefined();
    const jcs = canonicalize({
      session_id: response.session_id,
      sequence: response.sequence,
      request_id: response.request_id,
      payload,
    });
    expect(jcs).toContain('"revision":9007199254740992');
  });

  it("signs a `memory.spaces.create` receipt `result.revision` at the endpoint", async () => {
    const payload = {
      result: { space_id: "spc_0001", status: "active", created: true, revision: ENDPOINT },
    };
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload,
      },
      {},
      "memory.spaces.create",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "memory.spaces.create",
      ),
    ).resolves.toBeUndefined();
    const jcs = canonicalize({
      session_id: response.session_id,
      sequence: response.sequence,
      request_id: response.request_id,
      payload,
    });
    expect(jcs).toContain('"revision":9007199254740992');
  });

  it("signs a reverse-invoke `memory.spaces.create` receipt revision at the endpoint", async () => {
    const payload = {
      result: {
        result: {
          space_id: "spc_0001",
          status: "active",
          created: true,
          revision: ENDPOINT,
        },
      },
    };
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload,
      },
      {},
      "memory.spaces.create",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "memory.spaces.create",
      ),
    ).resolves.toBeUndefined();
    const jcs = canonicalize({
      session_id: response.session_id,
      sequence: response.sequence,
      request_id: response.request_id,
      payload,
    });
    expect(jcs).toContain('"revision":9007199254740992');
  });

  it("refuses a served adoption payload carrying both `entry` and `error` (GH-01)", async () => {
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: {
            error: {
              code: "REVISION_CONFLICT",
              message: "destination already anchors the source",
              details: { adopted_revision: ENDPOINT },
              extensions: {},
            },
            entry: { revision: ENDPOINT },
          },
        },
        {},
        "knowledge.adopt",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("refuses the adoption refusal endpoint without its owning op (D-01)", async () => {
    await expect(
      authenticateInvokeResponse(EMITTER_SEED, {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        error: {
          code: "REVISION_CONFLICT",
          message: "destination already anchors the source",
          details: { adopted_revision: ENDPOINT },
          extensions: {},
        },
      }),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("refuses the first representable integer past the endpoint on an owning path", async () => {
    await expect(
      authenticateInvokeRequest(
        EMITTER_SEED,
        requestInput({
          op: "history.revisions.prune",
          payload: { keep: ENDPOINT + 2 },
        }),
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("refuses an open `error.details` member that borrows a sibling path component (D-01)", async () => {
    const messages: string[] = [];
    for (const opaqueMember of ["revision", "counter", "adopted_revision"]) {
      messages.push(
        (await responseRefusal({
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          error: {
            code: "INVALID_INPUT",
            message: "a generic refusal",
            details: { [opaqueMember]: ENDPOINT },
            extensions: {},
          },
        })).message,
      );
    }
    expect(new Set(messages).size).toBe(1);
    expect(messages[0]).toContain("outside the revision member domain");
  });

  it("refuses a path spliced from two owning prefixes (D-01)", async () => {
    for (const payload of [
      { snapshot: { adoption_anchor: { source_revision: ENDPOINT } } },
      { error: { details: { source_revision: ENDPOINT } } },
    ]) {
      await expect(
        authenticateInvokeResponse(EMITTER_SEED, {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload,
        }),
      ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
    }
  });

  it("admits every owning revision path through its own prefix (D-01)", async () => {
    for (const [op, payload] of [
      [
        "port.knowledge.get",
        {
          revision: ENDPOINT,
          adoption_anchor: { source_revision: ENDPOINT },
        },
      ],
      [
        "history.revisions.get",
        {
          snapshot: {
            revision: ENDPOINT,
            snapshot: { adoption_anchor: { source_revision: ENDPOINT } },
          },
        },
      ],
      ["relate", { relation: { revision: ENDPOINT } }],
    ] as const) {
      const response = await authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload,
        },
        {},
        op,
      );
      await expect(
        verifyInvokeResponseAuth(EMITTER_PUBKEY, response, SESSION_ID, op),
      ).resolves.toBeUndefined();
    }
  });

  it("refuses a generic rejection's `adopted_revision` on the adoption op (F-01)", async () => {
    for (const code of ["INVALID_INPUT", "NOT_FOUND"]) {
      await expect(
        authenticateInvokeResponse(
          EMITTER_SEED,
          {
            session_id: SESSION_ID,
            sequence: 0,
            request_id: "req-0001",
            error: {
              code,
              message: "a generic refusal",
              details: { adopted_revision: ENDPOINT },
              extensions: {},
            },
          },
          {},
          "knowledge.adopt",
        ),
      ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
      await expect(
        authenticateInvokeResponse(
          EMITTER_SEED,
          {
            session_id: SESSION_ID,
            sequence: 0,
            request_id: "req-0001",
            payload: {
              error: {
                code,
                message: "a generic refusal",
                details: { adopted_revision: ENDPOINT },
                extensions: {},
              },
              extensions: {},
            },
          },
          {},
          "knowledge.adopt",
        ),
      ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
    }
  });

  it("refuses an adoption response that inherits the prune exception (F-02)", async () => {
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: { outcome: "adopted", entry: { revision: 1 }, deleted: ENDPOINT },
        },
        {},
        "knowledge.adopt",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("signs the actual prune response at the endpoint", async () => {
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: { deleted: ENDPOINT, floor_revision: ENDPOINT },
      },
      {},
      "history.revisions.prune",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "history.revisions.prune",
      ),
    ).resolves.toBeUndefined();
  });

  it("signs history list/diff responses at their frozen revision paths", async () => {
    for (const [op, payload] of [
      [
        "history.revisions.list",
        {
          revisions: [{ revision: ENDPOINT }, { revision: ENDPOINT }],
          floor_revision: ENDPOINT,
        },
      ],
      [
        "history.revisions.diff",
        {
          from_revision: ENDPOINT,
          to_revision: ENDPOINT,
          operations: [{ op: "replace", path: "/a", value: 1 }],
        },
      ],
    ] as const) {
      const response = await authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload,
        },
        {},
        op,
      );
      await expect(
        verifyInvokeResponseAuth(EMITTER_PUBKEY, response, SESSION_ID, op),
      ).resolves.toBeUndefined();
    }
  });

  it("refuses list/diff numbers past the revision domain on their frozen paths", async () => {
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: {
            revisions: [{ revision: ENDPOINT + 2 }],
            floor_revision: 1,
          },
        },
        {},
        "history.revisions.list",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
    await expect(
      authenticateInvokeRequest(
        EMITTER_SEED,
        requestInput({
          op: "history.revisions.diff",
          payload: { from_revision: ENDPOINT, to_revision: ENDPOINT + 2 },
        }),
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("signs a HISTORY_TRUNCATED floor_revision at the endpoint", async () => {
    const refusal = {
      code: "HISTORY_TRUNCATED",
      message: "revision below the retained floor",
      details: { floor_revision: ENDPOINT },
      extensions: {},
    };
    const transport = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        error: refusal,
      },
      {},
      "history.revisions.list",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        transport,
        SESSION_ID,
        "history.revisions.list",
      ),
    ).resolves.toBeUndefined();
    const served = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: { error: refusal },
      },
      {},
      "history.revisions.diff",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        served,
        SESSION_ID,
        "history.revisions.diff",
      ),
    ).resolves.toBeUndefined();
    // The endpoint floor is revision-typed only on that refusal and only for
    // a history read; other codes and ops keep the generic bound.
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          error: {
            code: "INVALID_INPUT",
            message: "bad input",
            details: { floor_revision: ENDPOINT },
            extensions: {},
          },
        },
        {},
        "history.revisions.list",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          error: refusal,
        },
        {},
        "check",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("signs a deeply nested history patch value without exhausting the walk", async () => {
    let value: unknown = 0;
    for (let level = 0; level < 20_000; level += 1) {
      value = [value];
    }
    const payload = {
      from_revision: 1,
      to_revision: 2,
      operations: [{ op: "add", path: "/deep", value }],
    };
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload,
      },
      {},
      "history.revisions.diff",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "history.revisions.diff",
      ),
    ).resolves.toBeUndefined();
  });

  it("refuses a cyclic signed payload and allows shared acyclic references", async () => {
    const cyclic: Record<string, unknown> = {
      from_revision: 1,
      to_revision: 2,
    };
    cyclic.operations = [{ op: "add", path: "/a", value: cyclic }];
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: cyclic,
        },
        {},
        "history.revisions.diff",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });

    const shared = [1, 2];
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: {
          from_revision: 1,
          to_revision: 2,
          operations: [
            { op: "add", path: "/a", value: shared },
            { op: "add", path: "/b", value: shared },
          ],
        },
      },
      {},
      "history.revisions.diff",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "history.revisions.diff",
      ),
    ).resolves.toBeUndefined();
  });

  it("signs the `/revision` endpoint update only for the endpoint target", async () => {
    const endpoint = 2 ** 53;
    const payload = {
      from_revision: endpoint - 1,
      to_revision: endpoint,
      operations: [{ op: "replace", path: "/revision", value: endpoint }],
    };
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload,
      },
      {},
      "history.revisions.diff",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "history.revisions.diff",
      ),
    ).resolves.toBeUndefined();
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: {
            ...payload,
            operations: [{ op: "replace", path: "/other", value: endpoint }],
          },
        },
        {},
        "history.revisions.diff",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("signs the wrapped `payload.result` endpoint update only for the endpoint target", async () => {
    const endpoint = 2 ** 53;
    const served = {
      from_revision: endpoint - 1,
      to_revision: endpoint,
      operations: [{ op: "replace", path: "/revision", value: endpoint }],
    };
    const response = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: { result: served },
      },
      {},
      "history.revisions.diff",
    );
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        response,
        SESSION_ID,
        "history.revisions.diff",
      ),
    ).resolves.toBeUndefined();
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: {
            result: {
              ...served,
              to_revision: 2,
            },
          },
        },
        {},
        "history.revisions.diff",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });

  it("refuses a shared operation object outside the owning endpoint path", async () => {
    const endpoint = 2 ** 53;
    const operation = { op: "replace", path: "/revision", value: endpoint };
    // The same operation object also sits outside the owning wrapped
    // `payload.result.operations` path: identity must not carry the
    // exception into the unrelated occurrence.
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: {
            result: {
              from_revision: endpoint - 1,
              to_revision: endpoint,
              operations: [operation],
            },
            shadow: { operations: [operation] },
          },
        },
        {},
        "history.revisions.diff",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });

    // The owning occurrence alone stays JSON-round-trip safe: signing and
    // verifying the serialized message agree because no identity is shared.
    const owning = await authenticateInvokeResponse(
      EMITTER_SEED,
      {
        session_id: SESSION_ID,
        sequence: 0,
        request_id: "req-0001",
        payload: {
          result: {
            from_revision: endpoint - 1,
            to_revision: endpoint,
            operations: [operation],
          },
        },
      },
      {},
      "history.revisions.diff",
    );
    const roundTripped = JSON.parse(JSON.stringify(owning)) as typeof owning;
    await expect(
      verifyInvokeResponseAuth(
        EMITTER_PUBKEY,
        roundTripped,
        SESSION_ID,
        "history.revisions.diff",
      ),
    ).resolves.toBeUndefined();
  });

  it("signs an unknown op whose name collides with `Object.prototype` (D-02)", async () => {
    const request = requestInput({
      op: "constructor",
      payload: { note: "product data" },
    });
    const signed = await authenticateInvokeRequest(EMITTER_SEED, request);
    await expect(
      verifyInvokeRequestAuth(EMITTER_PUBKEY, signed, SESSION_ID),
    ).resolves.toBeUndefined();
    await expect(
      authenticateInvokeRequest(
        EMITTER_SEED,
        requestInput({ op: "constructor", payload: { note: ENDPOINT } }),
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });
});

describe("knowledge-view handle numeric paths (M4)", () => {
  const ENDPOINT = 2 ** 53;

  function viewEntry(): Record<string, unknown> {
    return {
      entry_id: "ke-view",
      entry_type: "note",
      canonical_name: "View",
      revision: ENDPOINT,
      layers: ["l0", "l1"],
      outline: [
        {
          entry_id: "ke-view",
          revision: ENDPOINT,
          section_id: "s1",
          label: "Intro",
          byte_size: ENDPOINT,
          byte_range: { start: 0, end: ENDPOINT },
        },
        {
          entry_id: "ke-view",
          revision: ENDPOINT,
          section_id: "s2",
          label: "Tail",
          byte_size: 0,
          // Zero-length range at the endpoint: detects a missing
          // `byte_range.start` path, which a `start: 0` range cannot.
          byte_range: { start: ENDPOINT, end: ENDPOINT },
        },
      ],
    };
  }

  it("admits the endpoint at every outline numeric member on both knowledge reads and assemble", async () => {
    const cases = [
      ["port.knowledge.get", viewEntry()],
      ["port.scope.list_knowledge_entries", [viewEntry()]],
      [
        "assemble",
        {
          packet: {
            schema_version: 1,
            packet_id: "p1",
            entries: [
              {
                entry_id: "ke-view",
                entry_type: "note",
                canonical_name: "View",
                revision: ENDPOINT,
                layers: ["l0", "l1"],
                outline: [
                  {
                    entry_id: "ke-view",
                    revision: ENDPOINT,
                    section_id: "s1",
                    label: "Intro",
                    byte_size: ENDPOINT,
                    byte_range: { start: 0, end: ENDPOINT },
                  },
                ],
              },
            ],
            extensions: {},
          },
        },
      ],
    ] as const;
    for (const [op, payload] of cases) {
      const response = await authenticateInvokeResponse(
        EMITTER_SEED,
        { session_id: SESSION_ID, sequence: 0, request_id: "req-0001", payload },
        {},
        op,
      );
      await expect(
        verifyInvokeResponseAuth(EMITTER_PUBKEY, response, SESSION_ID, op),
      ).resolves.toBeUndefined();
    }
  });

  it("refuses an outline member past the endpoint", async () => {
    for (const op of [
      "port.knowledge.get",
      "port.scope.list_knowledge_entries",
    ] as const) {
      const entry = viewEntry();
      const handle = (entry.outline as Record<string, unknown>[])[0];
      handle.byte_size = ENDPOINT + 2;
      const payload = op === "port.knowledge.get" ? entry : [entry];
      await expect(
        authenticateInvokeResponse(
          EMITTER_SEED,
          { session_id: SESSION_ID, sequence: 0, request_id: "req-0001", payload },
          {},
          op,
        ),
      ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
    }
    const entry = viewEntry();
    const handle = (entry.outline as Record<string, unknown>[])[0];
    (handle.byte_range as Record<string, unknown>).end = ENDPOINT + 2;
    await expect(
      authenticateInvokeResponse(
        EMITTER_SEED,
        {
          session_id: SESSION_ID,
          sequence: 0,
          request_id: "req-0001",
          payload: entry,
        },
        {},
        "port.knowledge.get",
      ),
    ).rejects.toMatchObject({ kind: "envelope_auth_invalid" });
  });
});
