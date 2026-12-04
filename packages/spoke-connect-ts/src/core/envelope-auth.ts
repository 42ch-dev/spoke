// see docs/reference/connect.md §Envelope authentication

import type {
  ConnectInvokeRequest,
  ConnectInvokeResponse,
  ConnectSession,
} from "@42ch/spoke-schemas";

import canonicalize from "canonicalize";

import {
  base64UrlDecode,
  base64UrlEncode,
  signEd25519,
  verifyEd25519,
} from "../crypto.js";
import { CoreError } from "./error.js";

/** Algorithm id: `ConnectSession` snapshot (`spoke-connect-session-jcs-v1`). */
export const ALGORITHM_SESSION_JCS_V1 = "spoke-connect-session-jcs-v1";
/** Algorithm id: `ConnectInvokeRequest` (`spoke-connect-invoke-request-jcs-v1`). */
export const ALGORITHM_INVOKE_REQUEST_JCS_V1 = "spoke-connect-invoke-request-jcs-v1";
/** Algorithm id: `ConnectInvokeResponse` (`spoke-connect-invoke-response-jcs-v1`). */
export const ALGORITHM_INVOKE_RESPONSE_JCS_V1 = "spoke-connect-invoke-response-jcs-v1";

/** Stable machine kind of an envelope-auth rejection (contract §8). */
export type EnvelopeAuthErrorKind =
  | "envelope_auth_missing"
  | "envelope_auth_invalid"
  | "envelope_auth_session_unbound";

/**
 * Envelope-authentication rejection (fail-closed verify path).
 *
 * `code` mirrors the wire `ErrorEnvelope.code` (`auth_failed`, contract §8);
 * the stable machine discriminator is `kind` (also surfaced as
 * `details.kind`). The wire mapping (`INTERNAL_ERROR` reject +
 * `ErrorEnvelope.code: "auth_failed"`) is owned by the adapter.
 */
export class EnvelopeAuthError extends Error {
  readonly code = "auth_failed" as const;
  readonly kind: EnvelopeAuthErrorKind;
  readonly details: { kind: EnvelopeAuthErrorKind };

  constructor(kind: EnvelopeAuthErrorKind, message?: string) {
    super(message ?? `envelope authentication failed (${kind})`);
    this.name = "EnvelopeAuthError";
    this.kind = kind;
    this.details = { kind };
  }
}

/** Wire `extensions` bag shape (structurally identical to the schema `ExtensionMap`). */
export type EnvelopeExtensions = ConnectSession["extensions"];

/** Input to `authenticateSession`: the session snapshot fields covered by the signature. */
export type SessionSignInput = Omit<ConnectSession, "signature" | "extensions">;

/** Input to `authenticateInvokeRequest`: the request fields covered by the signature (`auth` optional). */
export type InvokeRequestSignInput = Omit<ConnectInvokeRequest, "signature" | "extensions">;

/**
 * Input to `authenticateInvokeResponse`: exactly one of the two response branches.
 * The success branch is selected by the presence of `payload`, which is any-JSON
 * (`OpaqueJson`) on the wire and therefore cannot discriminate as an object.
 */
export type InvokeResponseSignInput =
  | Omit<Extract<ConnectInvokeResponse, { payload: unknown }>, "signature" | "extensions">
  | Omit<Extract<ConnectInvokeResponse, { error: object }>, "signature" | "extensions">;

const SESSION_WIRE_KEYS: readonly string[] = [
  "session_id",
  "initiator_peer_id",
  "responder_peer_id",
  "opened_at",
  "negotiated_capabilities",
  "initial_sequence",
  "signature",
  "extensions",
];

const SESSION_SIGNED_KEYS: readonly string[] = [
  "session_id",
  "initiator_peer_id",
  "responder_peer_id",
  "opened_at",
  "negotiated_capabilities",
  "initial_sequence",
];

const INVOKE_REQUEST_WIRE_KEYS: readonly string[] = [
  "session_id",
  "sequence",
  "request_id",
  "op",
  "payload",
  "auth",
  "signature",
  "extensions",
];

const INVOKE_REQUEST_SIGNED_KEYS: readonly string[] = [
  "session_id",
  "sequence",
  "request_id",
  "op",
  "payload",
];

const INVOKE_RESPONSE_SUCCESS_WIRE_KEYS: readonly string[] = [
  "session_id",
  "sequence",
  "request_id",
  "payload",
  "signature",
  "extensions",
];

const INVOKE_RESPONSE_ERROR_WIRE_KEYS: readonly string[] = [
  "session_id",
  "sequence",
  "request_id",
  "error",
  "signature",
  "extensions",
];

const INVOKE_RESPONSE_SIGNED_KEYS: readonly string[] = [
  "session_id",
  "sequence",
  "request_id",
];

function sessionSignedObject(session: SessionSignInput): Record<string, unknown> {
  return {
    session_id: session.session_id,
    initiator_peer_id: session.initiator_peer_id,
    responder_peer_id: session.responder_peer_id,
    opened_at: session.opened_at,
    negotiated_capabilities: session.negotiated_capabilities,
    initial_sequence: session.initial_sequence,
  };
}

function invokeRequestSignedObject(
  request: InvokeRequestSignInput,
): Record<string, unknown> {
  const signedObject: Record<string, unknown> = {
    session_id: request.session_id,
    sequence: request.sequence,
    request_id: request.request_id,
    op: request.op,
    payload: request.payload,
  };
  if (request.auth !== undefined) {
    signedObject.auth = request.auth;
  }
  return signedObject;
}

function assertWireKeys(
  wire: Record<string, unknown>,
  allowed: readonly string[],
  required: readonly string[],
): void {
  for (const key of Object.keys(wire)) {
    if (!allowed.includes(key)) {
      throw new EnvelopeAuthError(
        "envelope_auth_invalid",
        `unknown key ${key} in signed envelope (field-set drift)`,
      );
    }
  }
  for (const key of required) {
    if (wire[key] === undefined) {
      throw new EnvelopeAuthError(
        "envelope_auth_invalid",
        `missing signed field ${key}`,
      );
    }
  }
}

type RevisionPath = readonly string[];

const EXACT_INTEGER_BOUND = 2 ** 53;

const NO_REVISION_PATHS: readonly RevisionPath[] = [];

const REQUEST_REVISION_PATHS: Readonly<Record<string, readonly RevisionPath[]>> = {
  assemble: [["payload", "exclude_injected", "revision"]],
  "history.revisions.get": [["payload", "revision"]],
  "history.revisions.diff": [
    ["payload", "from_revision"],
    ["payload", "to_revision"],
  ],
  "history.revisions.list": [],
  "history.revisions.prune": [["payload", "keep"]],
  "knowledge.adopt": [["payload", "source_revision"]],
  "knowledge.hydrate": [
    ["payload", "handles", "revision"],
    ["payload", "handles", "byte_size"],
    ["payload", "handles", "byte_range", "start"],
    ["payload", "handles", "byte_range", "end"],
  ],
  "memory.candidates.dismiss": [["payload", "expected_revision"]],
  "memory.candidates.review": [["payload", "expected_revision"]],
  "memory.grants.revoke": [["payload", "expected_revision"]],
  "memory.imports.stage": [
    ["payload", "chunk", "candidates", "revision"],
    ["payload", "chunk", "grants", "revision"],
    ["payload", "chunk", "profiles", "revision"],
    ["payload", "chunk", "records", "import_ref", "source_revision"],
    ["payload", "chunk", "records", "revision"],
    ["payload", "chunk", "reflections", "revision"],
    ["payload", "chunk", "subjects", "revision"],
  ],
  "memory.profile.update": [["payload", "expected_revision"]],
  "memory.records.delete": [["payload", "expected_revision"]],
  "memory.records.promote": [["payload", "expected_revision"]],
  "memory.records.update": [["payload", "expected_revision"]],
  "memory.spaces.freeze": [["payload", "expected_revision"]],
  "memory.spaces.unfreeze": [["payload", "expected_revision"]],
  "memory.subjects.fence": [["payload", "expected_revision"]],
  "port.knowledge.put": [
    ["payload", "entry", "revision"],
    ["payload", "entry", "adoption_anchor", "source_revision"],
    ["payload", "expected_base_revision"],
  ],
  "port.relation.put": [
    ["payload", "relation", "revision"],
    ["payload", "expected_base_revision"],
  ],
  promote: [
    ["payload", "candidate", "revision"],
    ["payload", "candidate", "adoption_anchor", "source_revision"],
  ],
  relate: [["payload", "relation", "revision"]],
  upsert: [
    ["payload", "knowledge_entries", "revision"],
    ["payload", "knowledge_entries", "adoption_anchor", "source_revision"],
  ],
};

const RESPONSE_REVISION_PATHS: Readonly<Record<string, readonly RevisionPath[]>> = {
  assemble: [
    ["payload", "packet", "entries", "revision"],
    // A negotiated knowledge view injects one outline handle per section;
    // its revision and byte-accounting members share the exact-integer
    // `[0, 2^53]` domain.
    ["payload", "packet", "entries", "outline", "revision"],
    ["payload", "packet", "entries", "outline", "byte_size"],
    ["payload", "packet", "entries", "outline", "byte_range", "start"],
    ["payload", "packet", "entries", "outline", "byte_range", "end"],
  ],
  extract: [
    ["payload", "candidates", "adoption_anchor", "source_revision"],
    ["payload", "candidates", "revision"],
  ],
  "history.revisions.get": [
    ["payload", "snapshot", "revision"],
    ["payload", "snapshot", "snapshot", "adoption_anchor", "source_revision"],
    ["payload", "snapshot", "snapshot", "revision"],
  ],
  "history.revisions.list": [
    ["payload", "revisions", "revision"],
    ["payload", "floor_revision"],
  ],
  "history.revisions.diff": [
    ["payload", "from_revision"],
    ["payload", "to_revision"],
  ],
  "history.revisions.prune": [["payload", "deleted"], ["payload", "floor_revision"]],
  "knowledge.adopt": [
    ["payload", "entry", "adoption_anchor", "source_revision"],
    ["payload", "entry", "revision"],
  ],
  "knowledge.hydrate": [
    ["payload", "spans", "handle", "revision"],
    ["payload", "spans", "handle", "byte_size"],
    ["payload", "spans", "handle", "byte_range", "start"],
    ["payload", "spans", "handle", "byte_range", "end"],
  ],
  "memory.candidates.get": [["payload", "candidate", "revision"]],
  "memory.candidates.list": [["payload", "candidates", "revision"]],
  "memory.exports.get": [
    ["payload", "chunk", "candidates", "revision"],
    ["payload", "chunk", "grants", "revision"],
    ["payload", "chunk", "profiles", "revision"],
    ["payload", "chunk", "records", "import_ref", "source_revision"],
    ["payload", "chunk", "records", "revision"],
    ["payload", "chunk", "reflections", "revision"],
    ["payload", "chunk", "subjects", "revision"],
  ],
  "memory.grants.grant": [["payload", "result", "revision"]],
  "memory.grants.list": [["payload", "grants", "revision"]],
  "memory.grants.revoke": [["payload", "result", "revision"]],
  "memory.profile.get": [["payload", "profiles", "revision"]],
  "memory.profile.update": [["payload", "result", "revision"]],
  "memory.recall": [
    ["payload", "records", "import_ref", "source_revision"],
    ["payload", "records", "revision"],
  ],
  "memory.receipts.get": [["payload", "receipt", "result", "revision"]],
  "memory.records.create": [["payload", "result", "revision"]],
  "memory.records.get": [
    ["payload", "record", "import_ref", "source_revision"],
    ["payload", "record", "revision"],
  ],
  "memory.records.list": [
    ["payload", "records", "import_ref", "source_revision"],
    ["payload", "records", "revision"],
  ],
  "memory.records.promote": [["payload", "result", "revision"]],
  "memory.records.update": [["payload", "result", "revision"]],
  "memory.reflections.list": [["payload", "reflections", "revision"]],
  "memory.spaces.create": [["payload", "result", "revision"]],
  "memory.spaces.freeze": [["payload", "result", "revision"]],
  "memory.spaces.list": [["payload", "spaces", "revision"]],
  "memory.spaces.unfreeze": [["payload", "result", "revision"]],
  "memory.subjects.ensure": [["payload", "result", "revision"]],
  "memory.subjects.fence": [["payload", "result", "revision"]],
  "memory.subjects.get": [["payload", "subject", "revision"]],
  "port.knowledge.get": [
    ["payload", "adoption_anchor", "source_revision"],
    ["payload", "revision"],
    ["payload", "outline", "revision"],
    ["payload", "outline", "byte_size"],
    ["payload", "outline", "byte_range", "start"],
    ["payload", "outline", "byte_range", "end"],
  ],
  "port.knowledge.put": [
    ["payload", "adoption_anchor", "source_revision"],
    ["payload", "revision"],
  ],
  "port.relation.get": [["payload", "revision"]],
  "port.relation.put": [["payload", "revision"]],
  "port.scope.list_knowledge_entries": [
    ["payload", "adoption_anchor", "source_revision"],
    ["payload", "revision"],
    ["payload", "outline", "revision"],
    ["payload", "outline", "byte_size"],
    ["payload", "outline", "byte_range", "start"],
    ["payload", "outline", "byte_range", "end"],
  ],
  promote: [
    ["payload", "knowledge_entry", "adoption_anchor", "source_revision"],
    ["payload", "knowledge_entry", "revision"],
  ],
  relate: [["payload", "relation", "revision"]],
  upsert: [
    ["payload", "knowledge_entries", "adoption_anchor", "source_revision"],
    ["payload", "knowledge_entries", "revision"],
  ],
};

const ADOPTION_CONFLICT_CODE = "REVISION_CONFLICT";
const ADOPTION_TRANSPORT_CONFLICT_PATH: RevisionPath = [
  "error",
  "details",
  "adopted_revision",
];
const ADOPTION_SERVED_CONFLICT_PATH: RevisionPath = [
  "payload",
  "error",
  "details",
  "adopted_revision",
];
const HISTORY_TRUNCATED_CODE = "HISTORY_TRUNCATED";
const HISTORY_TRUNCATED_ERROR_PATH: RevisionPath = [
  "error",
  "details",
  "floor_revision",
];
const HISTORY_TRUNCATED_SERVED_PATH: RevisionPath = [
  "payload",
  "error",
  "details",
  "floor_revision",
];
const HISTORY_REVISION_READ_OPS: Readonly<Record<string, true>> = {
  "history.revisions.get": true,
  "history.revisions.list": true,
  "history.revisions.diff": true,
};

function codeOf(value: unknown): unknown {
  return typeof value === "object" && value !== null
    ? (value as Record<string, unknown>).code
    : undefined;
}

function adoptionConflictPaths(
  signedObject: Record<string, unknown>,
  op: string | undefined,
): readonly RevisionPath[] {
  if (op !== "knowledge.adopt") {
    return NO_REVISION_PATHS;
  }
  const paths: RevisionPath[] = [];
  if (codeOf(signedObject.error) === ADOPTION_CONFLICT_CODE) {
    paths.push(ADOPTION_TRANSPORT_CONFLICT_PATH);
  }
  const payload = signedObject.payload;
  if (
    typeof payload === "object" &&
    payload !== null &&
    codeOf((payload as Record<string, unknown>).error) === ADOPTION_CONFLICT_CODE
  ) {
    paths.push(ADOPTION_SERVED_CONFLICT_PATH);
  }
  return paths;
}

/**
 * `HISTORY_TRUNCATED` carries the retained floor in `details.floor_revision`
 * — a revision-typed number, so the endpoint `2^53` is legal there while it
 * stays out of the generic number domain. Only the three history reads may
 * own that refusal; any other op or code keeps the generic bound.
 */
function historyTruncationPaths(
  signedObject: Record<string, unknown>,
  op: string | undefined,
): readonly RevisionPath[] {
  if (op === undefined || HISTORY_REVISION_READ_OPS[op] !== true) {
    return NO_REVISION_PATHS;
  }
  const paths: RevisionPath[] = [];
  if (codeOf(signedObject.error) === HISTORY_TRUNCATED_CODE) {
    paths.push(HISTORY_TRUNCATED_ERROR_PATH);
  }
  const payload = signedObject.payload;
  if (
    typeof payload === "object" &&
    payload !== null &&
    codeOf((payload as Record<string, unknown>).error) === HISTORY_TRUNCATED_CODE
  ) {
    paths.push(HISTORY_TRUNCATED_SERVED_PATH);
  }
  return paths;
}

/**
 * Owner decision D17: a complete stored-entity diff from `2^53 - 1` to
 * `2^53` emits a `/revision` update whose value is the endpoint itself. The
 * signed walk admits that number only at those operation values, never at
 * another path or endpoint. The target and the operations array must come
 * from the same shape: a bare success keeps both under `payload`, the
 * reverse-invoke success wrapper at `payload.result`. The path is matched by
 * occurrence, so an operation object shared into an unrelated position keeps
 * the generic bound there.
 */
function historyDiffEndpointPath(
  signedObject: Record<string, unknown>,
  op: string | undefined,
): RevisionPath | undefined {
  if (op !== "history.revisions.diff") {
    return undefined;
  }
  const payload = signedObject.payload;
  if (typeof payload !== "object" || payload === null) {
    return undefined;
  }
  const bare = payload as Record<string, unknown>;
  const served = bare.result;
  if (bare.to_revision === EXACT_INTEGER_BOUND) {
    return ["payload", "operations"];
  }
  if (
    typeof served === "object" &&
    served !== null &&
    (served as Record<string, unknown>).to_revision === EXACT_INTEGER_BOUND
  ) {
    return ["payload", "result", "operations"];
  }
  return undefined;
}

function revisionPaths(
  signedObject: Record<string, unknown>,
  op?: string,
): readonly RevisionPath[] {
  const signedOp = signedObject.op;
  if (typeof signedOp === "string") {
    return Object.hasOwn(REQUEST_REVISION_PATHS, signedOp)
      ? REQUEST_REVISION_PATHS[signedOp]
      : NO_REVISION_PATHS;
  }
  if ("payload" in signedObject || "error" in signedObject) {
    const payload = signedObject.payload;
    const errorVariant =
      "error" in signedObject ||
      (typeof payload === "object" &&
        payload !== null &&
        "error" in (payload as Record<string, unknown>));
    const paths = errorVariant
      ? NO_REVISION_PATHS
      : op !== undefined && Object.hasOwn(RESPONSE_REVISION_PATHS, op)
        ? RESPONSE_REVISION_PATHS[op]
        : NO_REVISION_PATHS;
    const served: readonly RevisionPath[] = paths.map((path) => [
      "payload",
      "result",
      ...path.slice(1),
    ]);
    const exceptions = [
      ...adoptionConflictPaths(signedObject, op),
      ...historyTruncationPaths(signedObject, op),
    ];
    return [...paths, ...served, ...exceptions];
  }
  return [];
}

type RevisionWork =
  | {
      readonly kind: "visit";
      readonly value: unknown;
      readonly paths: readonly RevisionPath[];
      readonly depth: number;
      readonly revision: boolean;
      /** Members left on the diff endpoint operations path. */
      readonly endpointPath?: RevisionPath;
      /** This object is one element of that path's operations array. */
      readonly endpointCandidate?: boolean;
    }
  | { readonly kind: "leave"; readonly value: object };

function assertRevisionDomain(
  root: unknown,
  rootPaths: readonly RevisionPath[],
  endpointPath: RevisionPath | undefined = undefined,
): void {
  // Iterative so a deeply nested history patch value in a signed payload
  // never exhausts the call stack; arrays stay transparent to depth.
  // Active-ancestor tracking refuses cycles while acyclic shared references
  // stay legal (a subtree is released when its "leave" work is reached).
  const stack: RevisionWork[] = [
    {
      kind: "visit",
      value: root,
      paths: rootPaths,
      depth: 0,
      revision: false,
      endpointPath,
    },
  ];
  const ancestors = new Set<object>();
  while (stack.length > 0) {
    const work = stack.pop()!;
    if (work.kind === "leave") {
      ancestors.delete(work.value);
      continue;
    }
    const { value, paths, depth, revision } = work;
    if (typeof value === "number") {
      if (
        value >= EXACT_INTEGER_BOUND
          ? value < 2 ** 64
          : value <= -EXACT_INTEGER_BOUND && value >= -(2 ** 63)
      ) {
        if (!revision || Math.abs(value) !== EXACT_INTEGER_BOUND) {
          throw new EnvelopeAuthError(
            "envelope_auth_invalid",
            `integer ${String(value)} is outside the revision member domain of the signed object`,
          );
        }
      }
      continue;
    }
    if (typeof value !== "object" || value === null) {
      continue;
    }
    if (ancestors.has(value)) {
      throw new EnvelopeAuthError(
        "envelope_auth_invalid",
        "signed object contains a cyclic reference and is not JSON-serializable",
      );
    }
    ancestors.add(value);
    stack.push({ kind: "leave", value });
    if (Array.isArray(value)) {
      // An empty remaining path marks the owning operations array: only
      // elements reached through it are endpoint candidates.
      const endpointCandidate = work.endpointPath?.length === 0;
      for (const element of value) {
        stack.push({
          kind: "visit",
          value: element,
          paths,
          depth,
          revision: false,
          endpointCandidate,
        });
      }
      continue;
    }
    const members = value as Record<string, unknown>;
    const endpointOperation =
      work.endpointCandidate === true &&
      (members.op === "add" || members.op === "replace") &&
      members.path === "/revision" &&
      members.value === EXACT_INTEGER_BOUND;
    for (const [key, member] of Object.entries(members)) {
      if (endpointOperation && key === "value") {
        stack.push({
          kind: "visit",
          value: member,
          paths: NO_REVISION_PATHS,
          depth: depth + 1,
          revision: true,
        });
        continue;
      }
      const nextEndpointPath =
        work.endpointPath !== undefined && work.endpointPath[0] === key
          ? work.endpointPath.slice(1)
          : undefined;
      const continuations: RevisionPath[] = [];
      let terminal = false;
      for (const path of paths) {
        if (path[depth] !== key) {
          continue;
        }
        if (path.length === depth + 1) {
          terminal = true;
        } else {
          continuations.push(path);
        }
      }
      if (terminal) {
        stack.push({
          kind: "visit",
          value: member,
          paths: NO_REVISION_PATHS,
          depth: depth + 1,
          revision: true,
          endpointPath: nextEndpointPath,
        });
      } else if (continuations.length === 0) {
        stack.push({
          kind: "visit",
          value: member,
          paths: NO_REVISION_PATHS,
          depth: 0,
          revision: false,
          endpointPath: nextEndpointPath,
        });
      } else {
        stack.push({
          kind: "visit",
          value: member,
          paths: continuations,
          depth: depth + 1,
          revision: false,
          endpointPath: nextEndpointPath,
        });
      }
    }
  }
}

function jcsBytes(
  signedObject: Record<string, unknown>,
  op?: string,
): Uint8Array {
  assertRevisionDomain(
    signedObject,
    revisionPaths(signedObject, op),
    historyDiffEndpointPath(signedObject, op),
  );
  const jcs = canonicalize(signedObject);
  if (jcs === undefined) {
    throw new EnvelopeAuthError(
      "envelope_auth_invalid",
      "signed object is not JSON-serializable",
    );
  }
  return new TextEncoder().encode(jcs);
}

async function signEnvelope(
  secret: Uint8Array,
  signedObject: Record<string, unknown>,
  op?: string,
): Promise<string> {
  if (secret.length !== 32) {
    throw new CoreError("crypto", "secret must be 32 bytes");
  }
  const bytes = jcsBytes(signedObject, op);
  return base64UrlEncode(await signEd25519(secret, bytes));
}

function requireSignature(signatureField: unknown): Uint8Array {
  if (typeof signatureField !== "string" || signatureField === "") {
    throw new EnvelopeAuthError(
      "envelope_auth_missing",
      "envelope is missing a signature",
    );
  }
  let signature: Uint8Array;
  try {
    signature = base64UrlDecode(signatureField);
  } catch {
    throw new EnvelopeAuthError(
      "envelope_auth_invalid",
      "signature is not valid base64url",
    );
  }
  if (base64UrlEncode(signature) !== signatureField) {
    throw new EnvelopeAuthError(
      "envelope_auth_invalid",
      "signature is not canonical base64url (no padding)",
    );
  }
  if (signature.length !== 64) {
    throw new EnvelopeAuthError(
      "envelope_auth_invalid",
      "signature is not 64 bytes (86-char base64url expected)",
    );
  }
  return signature;
}

async function verifyCanonicalSignature(
  publicKey: Uint8Array,
  signedObject: Record<string, unknown>,
  signature: Uint8Array,
  op?: string,
): Promise<void> {
  if (publicKey.length !== 32) {
    throw new CoreError("crypto", "public key must be 32 bytes");
  }
  const bytes = jcsBytes(signedObject, op);
  if (!(await verifyEd25519(publicKey, bytes, signature))) {
    throw new EnvelopeAuthError(
      "envelope_auth_invalid",
      "signature does not verify",
    );
  }
}

/**
 * Sign a `ConnectSession` snapshot with a raw 32-byte Ed25519 secret key,
 * producing the full wire envelope (`spoke-connect-session-jcs-v1`). The
 * signed object covers exactly `{session_id, initiator_peer_id,
 * responder_peer_id, opened_at, negotiated_capabilities, initial_sequence}`.
 */
export async function authenticateSession(
  secret: Uint8Array,
  session: SessionSignInput,
  extensions: EnvelopeExtensions = {},
): Promise<ConnectSession> {
  const signature = await signEnvelope(secret, sessionSignedObject(session));
  return {
    ...session,
    signature,
    extensions,
  };
}

/**
 * Verify a received `ConnectSession` against a raw Ed25519 public key (the
 * emitter's hello key). Fail-closed per contract §7; on success additionally
 * asserts the snapshot's `initiator_peer_id` / `responder_peer_id` match the
 * authenticated hellos of the current session (step 6 — mismatch is
 * `envelope_auth_session_unbound`, after the signature has verified).
 */
export async function verifySessionAuth(
  publicKey: Uint8Array,
  session: ConnectSession,
  expectedInitiatorPeerId: string,
  expectedResponderPeerId: string,
): Promise<void> {
  const wire = session as unknown as Record<string, unknown>;
  const signature = requireSignature(wire.signature);
  assertWireKeys(wire, SESSION_WIRE_KEYS, SESSION_SIGNED_KEYS);
  await verifyCanonicalSignature(publicKey, sessionSignedObject(session), signature);
  if (
    session.initiator_peer_id !== expectedInitiatorPeerId ||
    session.responder_peer_id !== expectedResponderPeerId
  ) {
    throw new EnvelopeAuthError(
      "envelope_auth_session_unbound",
      `session peer ids (${session.initiator_peer_id}, ${session.responder_peer_id}) do not match the authenticated hellos (${expectedInitiatorPeerId}, ${expectedResponderPeerId})`,
    );
  }
}

/**
 * Sign a `ConnectInvokeRequest` with a raw 32-byte Ed25519 secret key,
 * producing the full wire envelope (`spoke-connect-invoke-request-jcs-v1`).
 * The signed object covers `{session_id, sequence, request_id, op, payload}`
 * plus `auth` **only when present** on the input (conditional inclusion —
 * `auth` is trust-affecting and MUST be bound).
 */
export async function authenticateInvokeRequest(
  secret: Uint8Array,
  request: InvokeRequestSignInput,
  extensions: EnvelopeExtensions = {},
): Promise<ConnectInvokeRequest> {
  const signature = await signEnvelope(secret, invokeRequestSignedObject(request));
  return {
    ...request,
    signature,
    extensions,
  };
}

/**
 * Verify a received `ConnectInvokeRequest` against a raw Ed25519 public key
 * (the session peer's hello key). Fail-closed per contract §7; on success
 * additionally asserts the envelope's `session_id` equals the session bound
 * at establish (step 6 — `envelope_auth_session_unbound` on mismatch; the
 * adapter resolves the peer key from the bound session, so the signer-is-
 * session-peer check is the key itself).
 */
export async function verifyInvokeRequestAuth(
  publicKey: Uint8Array,
  request: ConnectInvokeRequest,
  expectedSessionId: string,
): Promise<void> {
  const wire = request as unknown as Record<string, unknown>;
  const signature = requireSignature(wire.signature);
  assertWireKeys(wire, INVOKE_REQUEST_WIRE_KEYS, INVOKE_REQUEST_SIGNED_KEYS);
  await verifyCanonicalSignature(publicKey, invokeRequestSignedObject(request), signature);
  if (request.session_id !== expectedSessionId) {
    throw new EnvelopeAuthError(
      "envelope_auth_session_unbound",
      `session_id ${request.session_id} is not bound to session ${expectedSessionId}`,
    );
  }
}

/**
 * Sign a `ConnectInvokeResponse` with a raw 32-byte Ed25519 secret key,
 * producing the full wire envelope (`spoke-connect-invoke-response-jcs-v1`).
 * The signed object mirrors the wire branch exactly — `{session_id,
 * sequence, request_id, payload}` for the success branch, `{session_id,
 * sequence, request_id, error}` for the error branch. The branches are never
 * merged. `op` is the request op the response answers: the signed object
 * carries no `op`, so it selects that op's response revision paths (the
 * adoption refusal vocabulary).
 */
export async function authenticateInvokeResponse(
  secret: Uint8Array,
  response: InvokeResponseSignInput,
  extensions: EnvelopeExtensions = {},
  op?: string,
): Promise<ConnectInvokeResponse> {
  if ("payload" in response) {
    const signature = await signEnvelope(
      secret,
      {
        session_id: response.session_id,
        sequence: response.sequence,
        request_id: response.request_id,
        payload: response.payload,
      },
      op,
    );
    return {
      session_id: response.session_id,
      sequence: response.sequence,
      request_id: response.request_id,
      payload: response.payload,
      signature,
      extensions,
    };
  }
  const signature = await signEnvelope(
    secret,
    {
      session_id: response.session_id,
      sequence: response.sequence,
      request_id: response.request_id,
      error: response.error,
    },
    op,
  );
  return {
    session_id: response.session_id,
    sequence: response.sequence,
    request_id: response.request_id,
    error: response.error,
    signature,
    extensions,
  };
}

/**
 * Verify a received `ConnectInvokeResponse` against a raw Ed25519 public key
 * (the session peer's hello key). Fail-closed per contract §7: the response
 * must carry exactly one of `payload` / `error` (never both — the signed
 * object mirrors the wire branch, never a merged object), the signed object
 * must have exact keys for that branch, and on success the envelope's
 * `session_id` must equal the bound session (step 6). `op` is the request op
 * the response answers, which selects that op's response revision paths — a
 * response envelope carries no `op` of its own.
 */
export async function verifyInvokeResponseAuth(
  publicKey: Uint8Array,
  response: ConnectInvokeResponse,
  expectedSessionId: string,
  op?: string,
): Promise<void> {
  const wire = response as unknown as Record<string, unknown>;
  const signature = requireSignature(wire.signature);

  const hasPayload = "payload" in wire;
  const hasError = "error" in wire;
  if (hasPayload === hasError) {
    throw new EnvelopeAuthError(
      "envelope_auth_invalid",
      "invoke response must carry exactly one of payload or error",
    );
  }

  let signedObject: Record<string, unknown>;
  if (hasPayload) {
    assertWireKeys(wire, INVOKE_RESPONSE_SUCCESS_WIRE_KEYS, [
      ...INVOKE_RESPONSE_SIGNED_KEYS,
      "payload",
    ]);
    signedObject = {
      session_id: wire.session_id,
      sequence: wire.sequence,
      request_id: wire.request_id,
      payload: wire.payload,
    };
  } else {
    assertWireKeys(wire, INVOKE_RESPONSE_ERROR_WIRE_KEYS, [
      ...INVOKE_RESPONSE_SIGNED_KEYS,
      "error",
    ]);
    signedObject = {
      session_id: wire.session_id,
      sequence: wire.sequence,
      request_id: wire.request_id,
      error: wire.error,
    };
  }

  await verifyCanonicalSignature(publicKey, signedObject, signature, op);

  if (wire.session_id !== expectedSessionId) {
    throw new EnvelopeAuthError(
      "envelope_auth_session_unbound",
      `session_id ${wire.session_id} is not bound to session ${expectedSessionId}`,
    );
  }
}
