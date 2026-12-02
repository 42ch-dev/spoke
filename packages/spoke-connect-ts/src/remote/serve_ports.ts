import canonicalize from "canonicalize";

import type {
  KnowledgeAdoptRequest,
  Principal,
  RevisionSnapshot,
  Scope,
} from "@42ch/spoke-schemas";
import {
  decodeHistoryCursor,
  HISTORY_LIST_DEFAULT_LIMIT,
  HISTORY_LIST_MAX_LIMIT,
  jcsSha256Hex,
  SpokeRejectCode,
  spokeOk,
  spokeReject,
  type AdoptionPort,
  type HistoryCursorBinding,
  type HistoryPort,
  type SpokeReject,
  type SpokeResult,
} from "@42ch/spoke-operations";

import {
  isJsonObject,
  validateAdoptRejectReceipt,
  validateDeclaredScope,
} from "./responder.js";
import {
  isRevisionInteger,
  isValidExtensionMap,
  isValidKnowledgeEntryDeep,
  isValidRevisionSnapshot,
  isWellFormedAdoptionAnchor,
} from "./payload.js";

/**
 * Admission context: maps the authenticated connect peer to the memory-model
 * `Principal` and the `Scope` the provider admits. Both come from the host's
 * admission context, never from the payload (MEM-R003; spoke-history
 * contract §Authorization). The responder calls it inside the local
 * serve-wait budget: a host resolver MUST settle within that budget on its
 * own. `scopeId` is the scope selector the request declares (`undefined` when
 * it names none); it is advisory, never an authorization grant, and a
 * one-argument callback stays assignable (Rust parity:
 * `ScopedHistoryAdmission`).
 */
export type HistoryAdmission = (
  peerId: string,
  scopeId?: string,
) => SpokeResult<{ principal: Principal; scope: Scope }>;

export const HISTORY_OP_GET = "history.revisions.get";
export const HISTORY_OP_PRUNE = "history.revisions.prune";
export const HISTORY_OP_LIST = "history.revisions.list";
export const HISTORY_OP_DIFF = "history.revisions.diff";

/**
 * One decoded `history.*` dispatch: the validated arguments produced by
 * `decodeHistoryCall` at the service boundary — a malformed payload answers
 * `INVALID_INPUT` before admission, dedup, and any port call (Rust parity:
 * `decode_history_call`). The prune op keeps its `idempotency_key`: it is a
 * connect-layer dedup concern and never reaches the port (spoke-history
 * contract).
 */
export type HistoryCall =
  | {
      readonly kind: "get";
      readonly scope: Scope | undefined;
      readonly entityKind: string;
      readonly entityId: string;
      readonly revision: number;
    }
  | {
      readonly kind: "prune";
      readonly scope: Scope | undefined;
      readonly entityKind: string;
      readonly entityId: string;
      readonly keep: number;
      readonly idempotencyKey: string;
    }
  | {
      readonly kind: "list";
      readonly scope: Scope | undefined;
      readonly entityKind: string;
      readonly entityId: string;
      readonly limit: number;
      readonly cursor: string | undefined;
    }
  | {
      readonly kind: "diff";
      readonly scope: Scope | undefined;
      readonly entityKind: string;
      readonly entityId: string;
      readonly fromRevision: number;
      readonly toRevision: number;
    };

function historyInputReject(op: string, detail: string): SpokeReject {
  return spokeReject(
    SpokeRejectCode.INVALID_INPUT,
    `invalid ${op} payload: ${detail}`,
    { op },
  );
}

/**
 * Decode the request's optional `scope` member as the shared `Scope`:
 * absent is `undefined` (the admission supplies the effective scope), a
 * present malformed member is `INVALID_INPUT` (`validateDeclaredScope` —
 * the same structural decode the knowledge ops apply to a declared Scope).
 */
function decodeHistoryScope(
  op: string,
  payload: Record<string, unknown>,
): SpokeResult<Scope | undefined> {
  if (!("scope" in payload) || payload.scope === undefined) {
    return spokeOk<Scope | undefined>(undefined);
  }
  const scope = payload.scope;
  if (!isJsonObject(scope)) {
    return historyInputReject(op, "scope must be an object");
  }
  const scopeError = validateDeclaredScope(scope);
  if (scopeError !== null) {
    return historyInputReject(op, scopeError);
  }
  return spokeOk(scope as unknown as Scope);
}

const HISTORY_GET_WIRE_KEYS = new Set([
  "entity_kind",
  "entity_id",
  "revision",
  "scope",
  "extensions",
]);
const HISTORY_PRUNE_WIRE_KEYS = new Set([
  "entity_kind",
  "entity_id",
  "keep",
  "idempotency_key",
  "scope",
  "extensions",
]);
const HISTORY_LIST_WIRE_KEYS = new Set([
  "entity_kind",
  "entity_id",
  "limit",
  "cursor",
  "scope",
  "extensions",
]);
const HISTORY_DIFF_WIRE_KEYS = new Set([
  "entity_kind",
  "entity_id",
  "from_revision",
  "to_revision",
  "scope",
  "extensions",
]);

/**
 * Decode and validate one `history.*` op payload against the closed
 * request schema — undeclared top-level members, empty selectors,
 * out-of-range integers and malformed keys answer `INVALID_INPUT` at the
 * receiving boundary, before admission, dedup, and any port call
 * (Rust parity: the generated `HistoryRevisions*Request` decoders).
 */
export function decodeHistoryCall(
  op: string,
  payload: unknown,
): SpokeResult<HistoryCall> {
  if (!isJsonObject(payload)) {
    return historyInputReject(op, "payload must be an object");
  }
  const allowedKeys =
    op === HISTORY_OP_GET
      ? HISTORY_GET_WIRE_KEYS
      : op === HISTORY_OP_PRUNE
        ? HISTORY_PRUNE_WIRE_KEYS
        : op === HISTORY_OP_LIST
          ? HISTORY_LIST_WIRE_KEYS
          : op === HISTORY_OP_DIFF
            ? HISTORY_DIFF_WIRE_KEYS
            : undefined;
  if (allowedKeys === undefined) {
    return spokeReject(
      SpokeRejectCode.CAPABILITY_PORT_MISSING,
      `unimplemented history op ${op}`,
    );
  }
  for (const key of Object.keys(payload)) {
    if (!allowedKeys.has(key)) {
      return historyInputReject(op, `unknown property \`${key}\``);
    }
  }
  if (
    typeof payload.entity_kind !== "string" ||
    payload.entity_kind.length === 0 ||
    typeof payload.entity_id !== "string" ||
    payload.entity_id.length === 0
  ) {
    return historyInputReject(
      op,
      "entity_kind and entity_id must be non-empty strings",
    );
  }
  if (
    "extensions" in payload &&
    payload.extensions !== undefined &&
    !isValidExtensionMap(payload.extensions)
  ) {
    return historyInputReject(
      op,
      "extensions must be an ExtensionMap object when present",
    );
  }
  const scopeResult = decodeHistoryScope(op, payload);
  if (!scopeResult.ok) {
    return scopeResult;
  }
  const { entity_kind: entityKind, entity_id: entityId } = payload;
  const scope = scopeResult.value;
  switch (op) {
    case HISTORY_OP_GET: {
      if (!isRevisionInteger(payload.revision)) {
        return historyInputReject(
          op,
          "revision must be a non-negative integer within [0, 2^53]",
        );
      }
      return spokeOk({
        kind: "get",
        scope,
        entityKind,
        entityId,
        revision: payload.revision,
      });
    }
    case HISTORY_OP_PRUNE: {
      if (!isRevisionInteger(payload.keep)) {
        return historyInputReject(
          op,
          "keep must be a non-negative integer within [0, 2^53]",
        );
      }
      const key = payload.idempotency_key;
      if (
        typeof key !== "string" ||
        [...key].length === 0 ||
        [...key].length > 128
      ) {
        return historyInputReject(
          op,
          "idempotency_key is required and must be a 1–128 character string",
        );
      }
      return spokeOk({
        kind: "prune",
        scope,
        entityKind,
        entityId,
        keep: payload.keep,
        idempotencyKey: key,
      });
    }
    case HISTORY_OP_LIST: {
      let limit = HISTORY_LIST_DEFAULT_LIMIT;
      if (payload.limit !== undefined) {
        if (
          !isRevisionInteger(payload.limit) ||
          payload.limit < 1 ||
          payload.limit > HISTORY_LIST_MAX_LIMIT
        ) {
          return historyInputReject(
            op,
            `limit must be an integer within [1, ${HISTORY_LIST_MAX_LIMIT}]`,
          );
        }
        limit = payload.limit;
      }
      let cursor: string | undefined;
      if (payload.cursor !== undefined) {
        if (typeof payload.cursor !== "string" || payload.cursor.length === 0) {
          return historyInputReject(op, "cursor must be a non-empty string");
        }
        cursor = payload.cursor;
      }
      return spokeOk({
        kind: "list",
        scope,
        entityKind,
        entityId,
        limit,
        cursor,
      });
    }
    case HISTORY_OP_DIFF: {
      if (
        !isRevisionInteger(payload.from_revision) ||
        !isRevisionInteger(payload.to_revision)
      ) {
        return historyInputReject(
          op,
          "from_revision and to_revision must be non-negative integers within [0, 2^53]",
        );
      }
      if (payload.from_revision > payload.to_revision) {
        return historyInputReject(
          op,
          "from_revision must not exceed to_revision",
        );
      }
      return spokeOk({
        kind: "diff",
        scope,
        entityKind,
        entityId,
        fromRevision: payload.from_revision,
        toRevision: payload.to_revision,
      });
    }
    default:
      return spokeReject(
        SpokeRejectCode.CAPABILITY_PORT_MISSING,
        `unimplemented history op ${op}`,
      );
  }
}
/**
 * Remote-only history service seam (spoke-history contract §Connect
 * operations): the serving face the responder calls for the two
 * `history.*` ops. One callable serves both ops — `payload` is the op's
 * request object and the returned value is its response object — so the
 * service owns admission, effective-scope resolution and prune dedup
 * behind one boundary, mirroring [`RemoteMemoryService`]. Attach a
 * provider `HistoryPort` via `HistoryPortService`.
 */
export interface RemoteHistoryService {
  invoke(
    peerId: string,
    op: string,
    payload: unknown,
  ): Promise<SpokeResult<unknown>>;
}

/**
 * The adoption exact-integer rule (spoke-knowledge-adoption contract,
 * canonical numeric spelling): every number member validates by its
 * parsed VALUE — an integral value is admissible exactly when its
 * magnitude is within the inclusive exact-integer bound `2^53`
 * (`9007199254740993` parses to exactly `2^53` and is the same wire
 * number JavaScript admits) or beyond the u64 range (the `≥ 2^64`
 * hinge where Rust `serde_jcs` also prints an f64). Deliberately
 * separate from the history digest predicate in Rust's
 * `payload_integers_jcs_exact`, whose stricter `2^53 − 1` ceiling
 * refuses an unrepresentable integer literal (Rust parity:
 * `adopt_payload_integers_exact`; qc1 F-013 / qc3 F-006).
 */
const ADOPT_EXACT_INTEGER_BOUND = 9_007_199_254_740_992; // 2^53, inclusive
const U64_RANGE_BOUND = 18_446_744_073_709_551_616; // 2^64

function withinExactIntegerBound(value: number, bound: number): boolean {
  if (!Number.isInteger(value)) {
    return true;
  }
  const magnitude = Math.abs(value);
  return magnitude <= bound || magnitude >= U64_RANGE_BOUND;
}

/**
 * `source_revision` is the sole revision-typed member of the adoption
 * request, so only the TOP-LEVEL member takes the inclusive `2^53`
 * endpoint. Every other integral member — product-owned `extensions`
 * included — keeps the `2^53 - 1` ceiling: Rust hashes the request with
 * `serde_jcs`, whose integer ceiling stops one below `2^53`, and only
 * re-spells the top-level `source_revision` (qc2 Important 2). Non-integral
 * and beyond-`2^64` values keep the pre-existing parsed-value behavior.
 */
function adoptPayloadIntegersExact(value: unknown, depth = 0): boolean {
  if (typeof value === "number") {
    return withinExactIntegerBound(value, ADOPT_EXACT_INTEGER_BOUND - 1);
  }
  if (Array.isArray(value)) {
    return value.every((item) => adoptPayloadIntegersExact(item, depth + 1));
  }
  if (isJsonObject(value)) {
    return Object.entries(value).every(([key, member]) =>
      depth === 0 && key === "source_revision" && typeof member === "number"
        ? withinExactIntegerBound(member, ADOPT_EXACT_INTEGER_BOUND)
        : adoptPayloadIntegersExact(member, depth + 1),
    );
  }
  return true;
}
/**
 * The prune dedup store (spoke-history contract §9.1), keyed
 * `(op, effective_scope, requester_principal_id, idempotency_key)` —
 * the RFC 8785 canonical JSON serialization of that four-member tuple
 * is the store key itself, so member boundaries stay structural and a
 * `|` inside a member can never collide two distinct retry identities —
 * and recording `{payload_digest, outcome}`. Host-injectable for durable
 * persistence — entries MUST outlive a Connect session and the
 * principal-bound namespace MUST stay stable across reconnects, which an
 * in-memory default cannot promise; `HistoryDedupStore` implementations
 * are responsible for that durability.
 *
 * `settle` additionally owns keyed single-flight (spoke-knowledge-
 * adoption contract §Repeat and idempotency): one store object shared
 * by multiple service instances still yields at most one provider
 * invocation per dedup key, through atomic probe-and-record or keyed
 * single-flight at this interface. Calls with unrelated keys proceed
 * concurrently and stay independent of an unrelated in-flight call.
 * Cross-process atomicity is a store-implementation obligation.
 *
 * `settle` is OPTIONAL (contract §Injected dedup stores): a lookup/
 * record-only store keeps compiling and inherits the serving layer's
 * process-wide keyed single-flight claim — the default claim is keyed
 * on the four-member retry identity and held in process memory
 * (`settleDedupKey`, Rust parity: `HistoryDedupStore::claim_key`'s
 * default). Implement it only for a stronger store-level exclusion
 * (e.g. cross-process atomic claim); the default is per-process.
 */
export interface HistoryDedupStore {
  /**
   * Resolve one dedup key: `unseen` executes, `evicted` answers
   * `RECEIPT_EXPIRED` (a recorded outcome the store discarded must NEVER
   * silently re-execute), and `found` compares digests.
   */
  lookup(key: string): Promise<
    | { status: "unseen" }
    | { status: "evicted" }
    | { status: "found"; payloadDigest: string; outcome: unknown }
  >;
  /** Persist the digest and settled outcome for one executed key. */
  record(key: string, payloadDigest: string, outcome: unknown): Promise<void>;
  /**
   * Run `execute` with exclusive ownership of `key`: concurrent `settle`
   * calls for the SAME key never overlap (the second waits for the first
   * to record), while unrelated keys proceed independently. The
   * exclusion holds across every user of THIS store object — that is
   * what makes a shared store never double-invoke.
   */
  settle?<T>(key: string, execute: () => Promise<T>): Promise<T>;
}

/**
 * The serving layer's process-wide keyed single-flight fallback
 * (spoke-knowledge-adoption contract §Injected dedup stores): one
 * in-flight execution chain per dedup key, shared by every service that
 * consults this helper, so a lookup/record-only injected store still
 * gets same-key exclusion across service instances. A store that
 * implements `settle` overrides this default. Rust parity: the default
 * `HistoryDedupStore::claim_key`.
 */
const SHARED_DEDUP_IN_FLIGHT = new Map<string, Promise<unknown>>();

async function sharedKeyedSettle<T>(
  key: string,
  execute: () => Promise<T>,
): Promise<T> {
  const prior = SHARED_DEDUP_IN_FLIGHT.get(key);
  const current = (prior ?? Promise.resolve()).then(() => execute());
  const tail = current.then(
    () => undefined,
    () => undefined,
  );
  SHARED_DEDUP_IN_FLIGHT.set(key, tail);
  void tail.then(() => {
    // Only clear the entry when no later claim chained onto it.
    if (SHARED_DEDUP_IN_FLIGHT.get(key) === tail) {
      SHARED_DEDUP_IN_FLIGHT.delete(key);
    }
  });
  return current;
}

/**
 * Run `execute` under same-key exclusion: the store's own `settle`
 * override when it implements one, else the shared keyed single-flight
 * fallback. This is the only call the serving faces use for the
 * lookup → invoke → record critical section.
 */
function settleDedupKey<T>(
  store: HistoryDedupStore,
  key: string,
  execute: () => Promise<T>,
): Promise<T> {
  return store.settle !== undefined
    ? store.settle(key, execute)
    : sharedKeyedSettle(key, execute);
}

/**
 * Bounded in-memory dedup store — the default when the host injects
 * nothing (spoke-history contract §9.1: "the default in-memory store is
 * bounded by an eviction policy the host MAY configure").
 *
 * Eviction keeps a tombstone so a replayed evicted key answers
 * `RECEIPT_EXPIRED` instead of re-executing. Tombstones are NOT subject
 * to capacity eviction (spoke-history contract §9.1): they are retained
 * for the lifetime of the store, so a replayed evicted key answers
 * `RECEIPT_EXPIRED` forever — never `unseen`.
 *
 * shortcut: tombstones grow unboundedly with distinct evicted keys;
 * upgrade: a durable host store owns bounded retention.
 */
export class InMemoryHistoryDedupStore implements HistoryDedupStore {
  readonly #maxEntries: number;
  readonly #records = new Map<
    string,
    { payloadDigest: string; outcome: unknown }
  >();
  readonly #tombstones = new Map<string, true>();
  readonly #inFlight = new Map<string, Promise<unknown>>();

  constructor(options?: { maxEntries?: number }) {
    this.#maxEntries = Math.max(1, options?.maxEntries ?? 1024);
  }

  async lookup(key: string): Promise<
    | { status: "unseen" }
    | { status: "evicted" }
    | { status: "found"; payloadDigest: string; outcome: unknown }
  > {
    const record = this.#records.get(key);
    if (record !== undefined) {
      return {
        status: "found",
        payloadDigest: record.payloadDigest,
        outcome: record.outcome,
      };
    }
    return this.#tombstones.has(key)
      ? { status: "evicted" }
      : { status: "unseen" };
  }

  async record(
    key: string,
    payloadDigest: string,
    outcome: unknown,
  ): Promise<void> {
    this.#records.set(key, { payloadDigest, outcome });
    this.#tombstones.delete(key);
    while (this.#records.size > this.#maxEntries) {
      const oldest = this.#records.keys().next().value;
      if (oldest === undefined) {
        break;
      }
      this.#records.delete(oldest);
      this.#tombstones.set(oldest, true);
    }
  }
  /**
   * Keyed single-flight: `execute` runs after the previous `settle` for
   * the same key resolves; unrelated keys run independently. The chain
   * entry is removed once the execution settles so the map stays empty
   * when nothing is in flight.
   */
  async settle<T>(key: string, execute: () => Promise<T>): Promise<T> {
    const prior = this.#inFlight.get(key);
    const current = (prior ?? Promise.resolve()).then(() => execute());
    const tail = current.then(
      () => undefined,
      () => undefined,
    );
    this.#inFlight.set(key, tail);
    void tail.then(() => {
      // Only clear the entry when no later settle chained onto it.
      if (this.#inFlight.get(key) === tail) {
        this.#inFlight.delete(key);
      }
    });
    return current;
  }
}

/**
 * `RemoteHistoryService` over a provider `HistoryPort` (spoke-history
 * contract §Connect operations): admission maps the authenticated peer to
 * its `Principal` + admitted `Scope`; a present request `scope` MUST equal
 * the admission (get answers `NOT_FOUND`, prune the entity's existing
 * write-authorization denial, both without invoking the port); the
 * admitted scope is the effective scope for every port call. Prune runs
 * the §9.1 recorded-outcome dedup before the admitted call reaches the
 * port, and the service validates provider success values before emitting
 * them — a malformed provider result answers `INTERNAL_ERROR`
 * `details.kind = "transport"`, never a success.
 */
export class HistoryPortService implements RemoteHistoryService {
  readonly #port: HistoryPort;
  readonly #admission: HistoryAdmission;
  readonly #dedup: HistoryDedupStore;

  constructor(
    port: HistoryPort,
    admission: HistoryAdmission,
    options?: { dedupStore?: HistoryDedupStore },
  ) {
    this.#port = port;
    this.#admission = admission;
    this.#dedup = options?.dedupStore ?? new InMemoryHistoryDedupStore();
  }

  async invoke(
    peerId: string,
    op: string,
    payload: unknown,
  ): Promise<SpokeResult<unknown>> {
    const decoded = decodeHistoryCall(op, payload);
    if (!decoded.ok) {
      return decoded;
    }
    const call = decoded.value;
    const admitted = this.#admission(peerId, call.scope?.scope_id);
    if (!admitted.ok) {
      return admitted;
    }
    const { principal, scope: admittedScope } = admitted.value;
    if (call.scope !== undefined) {
      const scopeEqual =
        canonicalize(call.scope) === canonicalize(admittedScope);
      if (!scopeEqual) {
        return call.kind === "prune"
          ? spokeReject(
              SpokeRejectCode.NOT_AUTHORIZED,
              "history prune denied: scope outside admission",
            )
          : spokeReject(
              SpokeRejectCode.NOT_FOUND,
              "history entity not found in the admitted scope",
            );
      }
    }
    const effectiveScope = admittedScope;
    if (call.kind === "get") {
      const result = await this.#port.getHistorySnapshot(
        principal,
        effectiveScope,
        call.entityKind,
        call.entityId,
        call.revision,
      );
      if (!result.ok) {
        return result;
      }
      return validServedSnapshot(result.value, call);
    }
    if (call.kind === "list") {
      const binding: HistoryCursorBinding = {
        scope: effectiveScope,
        entityKind: call.entityKind,
        entityId: call.entityId,
        limit: call.limit,
      };
      if (call.cursor !== undefined) {
        const decoded = decodeHistoryCursor(call.cursor, binding);
        if (!decoded.ok) {
          return decoded;
        }
      }
      const result = await this.#port.listHistoryRevisions(
        principal,
        effectiveScope,
        call.entityKind,
        call.entityId,
        call.limit,
        call.cursor,
      );
      if (!result.ok) {
        return result;
      }
      if (!isValidHistoryListSuccess(result.value, binding, call.limit)) {
        return spokeReject(
          SpokeRejectCode.INTERNAL_ERROR,
          "provider returned a malformed HistoryRevisionList",
          { kind: "transport" },
        );
      }
      return spokeOk(result.value);
    }
    if (call.kind === "diff") {
      const result = await this.#port.diffHistoryRevisions(
        principal,
        effectiveScope,
        call.entityKind,
        call.entityId,
        call.fromRevision,
        call.toRevision,
      );
      if (!result.ok) {
        return result;
      }
      if (
        !isValidHistoryDiffSuccess(
          result.value,
          call.fromRevision,
          call.toRevision,
        )
      ) {
        return spokeReject(
          SpokeRejectCode.INTERNAL_ERROR,
          "provider returned a malformed HistoryRevisionDiff",
          { kind: "transport" },
        );
      }
      return spokeOk(result.value);
    }
    return this.#invokePrune(principal, effectiveScope, op, payload, call);
  }

  async #invokePrune(
    principal: Principal,
    effectiveScope: Scope,
    op: string,
    payload: unknown,
    call: Extract<HistoryCall, { kind: "prune" }>,
  ): Promise<SpokeResult<unknown>> {
    const digestResult = jcsSha256Hex(payload);
    if (!digestResult.ok) {
      return digestResult;
    }
    const dedupKey = canonicalize([
      op,
      effectiveScope,
      principal.principal_id,
      call.idempotencyKey,
    ]);
    if (dedupKey === undefined) {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        `invalid ${op} dedup tuple: not JSON-canonicalizable`,
      );
    }
    return settleDedupKey(this.#dedup, dedupKey, () =>
      this.#dedupPrune(
        principal,
        effectiveScope,
        call,
        dedupKey,
        digestResult.value,
      ),
    );
  }

  async #dedupPrune(
    principal: Principal,
    effectiveScope: Scope,
    call: Extract<HistoryCall, { kind: "prune" }>,
    dedupKey: string,
    payloadDigest: string,
  ): Promise<SpokeResult<unknown>> {
    const existing = await this.#dedup.lookup(dedupKey);
    if (existing.status === "evicted") {
      return spokeReject(
        SpokeRejectCode.RECEIPT_EXPIRED,
        "prune idempotency record was evicted; the recorded outcome is no longer available and the prune is not re-executed",
      );
    }
    if (existing.status === "found") {
      if (existing.payloadDigest !== payloadDigest) {
        return spokeReject(
          SpokeRejectCode.IDEMPOTENCY_CONFLICT,
          "idempotency_key replayed with a different payload digest",
        );
      }
      return JSON.parse(
        JSON.stringify(existing.outcome),
      ) as SpokeResult<unknown>;
    }
    const result = await this.#port.pruneHistory(
      principal,
      effectiveScope,
      call.entityKind,
      call.entityId,
      call.keep,
    );
    const outcome = result.ok ? validServedPruneResult(result.value) : result;
    await this.#dedup.record(
      dedupKey,
      payloadDigest,
      JSON.parse(JSON.stringify(outcome)) as SpokeResult<unknown>,
    );
    return JSON.parse(JSON.stringify(outcome)) as SpokeResult<unknown>;
  }
}

function validServedSnapshot(
  value: RevisionSnapshot,
  call: Extract<HistoryCall, { kind: "get" }>,
): SpokeResult<unknown> {
  if (
    !isValidRevisionSnapshot(value, {
      entity_kind: call.entityKind,
      entity_id: call.entityId,
      revision: call.revision,
    })
  ) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "provider returned a malformed or wrong-target RevisionSnapshot",
      { kind: "transport" },
    );
  }
  return spokeOk({ snapshot: value });
}

function validServedPruneResult(value: unknown): SpokeResult<unknown> {
  if (
    !isJsonObject(value) ||
    !isRevisionInteger(value.deleted) ||
    !("floor_revision" in value) ||
    (value.floor_revision !== null &&
      !isRevisionInteger(value.floor_revision))
  ) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "provider returned a malformed HistoryPruneResult",
      { kind: "transport" },
    );
  }
  return spokeOk({
    deleted: value.deleted,
    floor_revision: value.floor_revision,
  });
}

/** Largest exact integer inside a patch `value` (`2^53 - 1`). */
const DIFF_EXACT_INTEGER_BOUND = 2 ** 53 - 1;

function integersWithinExactRange(value: unknown): boolean {
  if (typeof value === "number") {
    return (
      !Number.isInteger(value) || Math.abs(value) <= DIFF_EXACT_INTEGER_BOUND
    );
  }
  if (Array.isArray(value)) {
    return value.every(integersWithinExactRange);
  }
  if (isJsonObject(value)) {
    return Object.values(value).every(integersWithinExactRange);
  }
  return true;
}

/**
 * Whether a provider's `history.revisions.list` success value is the exact
 * page the request binds: ascending revision integers at or above
 * `floor_revision`, at most `limit` entries, and a present `next_cursor`
 * that decodes against `binding` and names the last returned revision
 * (spoke-history contract §Connect operations). Absence of `next_cursor`
 * on a non-final page is a provider truthfulness obligation, not checked.
 */
export function isValidHistoryListSuccess(
  value: unknown,
  binding: HistoryCursorBinding,
  limit: number,
): boolean {
  if (!isJsonObject(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (key !== "revisions" && key !== "floor_revision" && key !== "next_cursor") {
      return false;
    }
  }
  const revisions = value.revisions;
  const floorRevision = value.floor_revision;
  if (!Array.isArray(revisions) || revisions.length > limit) {
    return false;
  }
  if (!isRevisionInteger(floorRevision)) {
    return false;
  }
  let previous = -1;
  for (const entry of revisions) {
    if (!isJsonObject(entry)) {
      return false;
    }
    for (const key of Object.keys(entry)) {
      if (key !== "revision" && key !== "created_at") {
        return false;
      }
    }
    const revision = entry.revision;
    if (
      !isRevisionInteger(revision) ||
      revision < floorRevision ||
      revision <= previous
    ) {
      return false;
    }
    if (entry.created_at !== undefined && typeof entry.created_at !== "string") {
      return false;
    }
    previous = revision;
  }
  if (value.next_cursor !== undefined) {
    if (typeof value.next_cursor !== "string" || revisions.length === 0) {
      return false;
    }
    const decoded = decodeHistoryCursor(value.next_cursor, binding);
    if (!decoded.ok || decoded.value !== previous) {
      return false;
    }
  }
  return true;
}

/**
 * Whether a provider's `history.revisions.diff` success value answers the
 * request: both endpoint revisions echo the request, operations use the
 * closed `add`/`remove`/`replace` vocabulary with string paths, `value` is
 * present iff `op !== "remove"`, and every integer inside a patch value
 * stays within the exact range (spoke-history contract §Connect
 * operations).
 */
export function isValidHistoryDiffSuccess(
  value: unknown,
  fromRevision: number,
  toRevision: number,
): boolean {
  if (!isJsonObject(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (
      key !== "from_revision" &&
      key !== "to_revision" &&
      key !== "operations"
    ) {
      return false;
    }
  }
  if (
    value.from_revision !== fromRevision ||
    value.to_revision !== toRevision ||
    !Array.isArray(value.operations)
  ) {
    return false;
  }
  for (const operation of value.operations) {
    if (!isJsonObject(operation)) {
      return false;
    }
    for (const key of Object.keys(operation)) {
      if (key !== "op" && key !== "path" && key !== "value") {
        return false;
      }
    }
    const op = operation.op;
    if (op !== "add" && op !== "remove" && op !== "replace") {
      return false;
    }
    if (typeof operation.path !== "string") {
      return false;
    }
    const hasValue = operation.value !== undefined;
    if (op === "remove" ? hasValue : !hasValue) {
      return false;
    }
    if (hasValue && !integersWithinExactRange(operation.value)) {
      return false;
    }
  }
  return true;
}

/**
 * Admission context: maps the authenticated connect peer to the
 * `Principal` and the `Scope` the provider admits for source visibility
 * and destination authorization (MEM-R003 parity; contract
 * `AdoptionPort`). Both come from the host's admission
 * context, never from the payload — the request carries scope ids, not a
 * declared `Scope`. `scopeId` is the request's declared destination scope;
 * it is advisory, never an authorization grant, and a one-argument callback
 * stays assignable (Rust parity: `ScopedAdoptionAdmission`).
 */
export type AdoptionAdmission = (
  peerId: string,
  scopeId?: string,
) => SpokeResult<{ principal: Principal; scope: Scope }>;

export const KNOWLEDGE_OP_ADOPT = "knowledge.adopt";

const ADOPTION_ADOPT_WIRE_KEYS = new Set([
  "source_scope_id",
  "source_entry_id",
  "source_revision",
  "destination_scope_id",
  "destination_entry_id",
  "idempotency_key",
  "extensions",
]);

function adoptionInputReject(op: string, detail: string): SpokeReject {
  return spokeReject(
    SpokeRejectCode.INVALID_INPUT,
    `${op} request decode failed: ${detail}`,
  );
}

/**
 * Decode and validate one `knowledge.adopt` payload against the closed
 * `KnowledgeAdoptRequest` schema — undeclared members, empty or missing
 * selectors, a negative or non-integer `source_revision`, and a missing /
 * over-length `idempotency_key` (1–128 Unicode code points, never
 * UTF-16 code units) and an explicit `null` `destination_entry_id`
 * answer `INVALID_INPUT` at the receiving boundary,
 * before admission, dedup, and any port call (Rust parity: the generated
 * `KnowledgeAdoptRequest` decoder). The returned request keeps its
 * `idempotency_key` — the port receives the complete typed request
 * (contract §Standalone `AdoptionPort`); dedup consumes it here without
 * removing it.
 */
export function decodeAdoptionCall(
  op: string,
  payload: unknown,
): SpokeResult<KnowledgeAdoptRequest> {
  if (!isJsonObject(payload)) {
    return adoptionInputReject(op, "payload must be an object");
  }
  if (op !== KNOWLEDGE_OP_ADOPT) {
    return adoptionInputReject(op, `unknown adoption op ${op}`);
  }
  for (const key of Object.keys(payload)) {
    if (!ADOPTION_ADOPT_WIRE_KEYS.has(key)) {
      return adoptionInputReject(op, `undeclared member ${key}`);
    }
  }
  const requireNonEmptyString = (key: string): string | SpokeReject => {
    const value = payload[key];
    if (typeof value !== "string" || value.length === 0) {
      return adoptionInputReject(op, `${key} must be a non-empty string`);
    }
    return value;
  };
  const sourceScopeId = requireNonEmptyString("source_scope_id");
  if (typeof sourceScopeId !== "string") return sourceScopeId;
  const sourceEntryId = requireNonEmptyString("source_entry_id");
  if (typeof sourceEntryId !== "string") return sourceEntryId;
  const destinationScopeId = requireNonEmptyString("destination_scope_id");
  if (typeof destinationScopeId !== "string") return destinationScopeId;
  const idempotencyKey = payload.idempotency_key;
  if (typeof idempotencyKey !== "string") {
    return adoptionInputReject(op, "idempotency_key must be a string");
  }
  const keyLength = [...idempotencyKey].length;
  if (keyLength < 1 || keyLength > 128) {
    return adoptionInputReject(
      op,
      "idempotency_key must be 1–128 Unicode code points",
    );
  }
  const sourceRevision = payload.source_revision;
  if (!isRevisionInteger(sourceRevision)) {
    return adoptionInputReject(
      op,
      "source_revision must be a non-negative integer within [0, 2^53]",
    );
  }
  const destinationEntryId = payload.destination_entry_id;
  if (
    destinationEntryId !== undefined &&
    (typeof destinationEntryId !== "string" || destinationEntryId.length === 0)
  ) {
    return adoptionInputReject(
      op,
      "destination_entry_id must be a non-empty string when present",
    );
  }
  if (
    payload.extensions !== undefined &&
    !isValidExtensionMap(payload.extensions)
  ) {
    return adoptionInputReject(op, "extensions must be an ExtensionMap");
  }
  return spokeOk({
    source_scope_id: sourceScopeId,
    source_entry_id: sourceEntryId,
    source_revision: sourceRevision,
    destination_scope_id: destinationScopeId,
    ...(destinationEntryId !== undefined
      ? { destination_entry_id: destinationEntryId }
      : {}),
    idempotency_key: idempotencyKey,
    ...(payload.extensions !== undefined
      ? { extensions: payload.extensions as KnowledgeAdoptRequest["extensions"] }
      : {}),
  });
}

/**
 * Remote-only adoption service seam (spoke-knowledge-adoption contract
 * §Connect operation): the serving face a responder host attaches to
 * answer `knowledge.adopt`. It owns peer admission and the connect
 * idempotency envelope — the dedup namespace and request digest never
 * reach the provider `AdoptionPort` (contract §Repeat and idempotency;
 * mirroring `RemoteHistoryService`; Rust parity:
 * `RemoteServePorts::as_adoption`).
 */
export interface RemoteAdoptionService {
  invoke(
    peerId: string,
    op: string,
    payload: unknown,
  ): Promise<SpokeResult<unknown>>;
}

/**
 * The adoption dedup store (contract §Repeat and idempotency), keyed
 * `(effective_scope, requester_principal_id, op, idempotency_key)` and
 * recording `{payload_digest, outcome}`. Host-injectable for durable
 * persistence — entries MUST outlive a Connect session and the
 * principal-bound namespace MUST stay stable across reconnects.
 * Identical shape to `HistoryDedupStore`.
 */
export type AdoptionDedupStore = HistoryDedupStore;

/**
 * `RemoteAdoptionService` over a provider `AdoptionPort`
 * (spoke-knowledge-adoption contract): admission maps the authenticated
 * peer to its `Principal` + admitted `Scope`; dedup runs the
 * recorded-outcome model before the admitted call reaches the port —
 * same key + same digest returns the recorded outcome, same key +
 * different digest refuses `IDEMPOTENCY_CONFLICT` (contract §Repeat and
 * idempotency: the MemoryPort model). The service validates provider
 * success values before emitting them: the emitted `knowledge.adopt`
 * success response is `{ outcome, entry }` per the
 * `KnowledgeAdoptResponse` success branch — a malformed provider result
 * answers `INTERNAL_ERROR` `details.kind = "transport"`, never `Ok`.
 */
export class AdoptionPortService implements RemoteAdoptionService {
  readonly #port: AdoptionPort;
  readonly #admission: AdoptionAdmission;
  readonly #dedup: HistoryDedupStore;

  constructor(
    port: AdoptionPort,
    admission: AdoptionAdmission,
    options?: { dedupStore?: HistoryDedupStore },
  ) {
    this.#port = port;
    this.#admission = admission;
    this.#dedup = options?.dedupStore ?? new InMemoryHistoryDedupStore();
  }

  async invoke(
    peerId: string,
    op: string,
    payload: unknown,
  ): Promise<SpokeResult<unknown>> {
    if (op !== KNOWLEDGE_OP_ADOPT) {
      return spokeReject(
        SpokeRejectCode.CAPABILITY_PORT_MISSING,
        `unimplemented adoption op ${op}`,
      );
    }
    if (!adoptPayloadIntegersExact(payload)) {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        `invalid ${op} payload: integer member outside the exact-integer range`,
      );
    }
    const decoded = decodeAdoptionCall(op, payload);
    if (!decoded.ok) {
      return decoded;
    }
    const request = decoded.value;
    const digestResult = jcsSha256Hex(payload);
    if (!digestResult.ok) {
      return digestResult;
    }
    const admitted = this.#admission(peerId, request.destination_scope_id);
    if (!admitted.ok) {
      return admitted;
    }
    const { principal, scope: effectiveScope } = admitted.value;
    if (request.destination_scope_id !== effectiveScope.scope_id) {
      return spokeReject(
        SpokeRejectCode.NOT_AUTHORIZED,
        "adoption destination scope is outside the admitted context",
      );
    }
    const dedupKey = canonicalize([
      op,
      effectiveScope,
      principal.principal_id,
      request.idempotency_key,
    ]);
    if (dedupKey === undefined) {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        `invalid ${op} dedup tuple: not JSON-canonicalizable`,
      );
    }
    return settleDedupKey(this.#dedup, dedupKey, () =>
      this.#dedupAdopt(
        principal,
        effectiveScope,
        request,
        dedupKey,
        digestResult.value,
      ),
    );
  }

  async #dedupAdopt(
    principal: Principal,
    effectiveScope: Scope,
    request: KnowledgeAdoptRequest,
    dedupKey: string,
    payloadDigest: string,
  ): Promise<SpokeResult<unknown>> {
    const existing = await this.#dedup.lookup(dedupKey);
    if (existing.status === "evicted") {
      return spokeReject(
        SpokeRejectCode.RECEIPT_EXPIRED,
        "adoption idempotency record was evicted; the recorded outcome is no longer available and the adoption is not re-executed",
      );
    }
    if (existing.status === "found") {
      if (existing.payloadDigest !== payloadDigest) {
        return spokeReject(
          SpokeRejectCode.IDEMPOTENCY_CONFLICT,
          "idempotency_key replayed with a different payload digest",
        );
      }
      const recorded = JSON.parse(
        JSON.stringify(existing.outcome),
      ) as SpokeResult<unknown>;
      if (
        recorded.ok &&
        isJsonObject(recorded.value) &&
        "outcome" in recorded.value
      ) {
        return spokeOk({
          ...recorded.value,
          outcome: "already_present",
        });
      }
      return recorded;
    }
    const result = await this.#port.adoptKnowledgeEntry(
      principal,
      effectiveScope,
      request,
    );

    const outcome = result.ok
      ? validServedAdoptResult(result.value, request.destination_entry_id)
      : validateAdoptRejectReceipt(
          JSON.parse(JSON.stringify(result)) as SpokeReject,
        );
    await this.#dedup.record(dedupKey, payloadDigest, outcome);
    return JSON.parse(JSON.stringify(outcome)) as SpokeResult<unknown>;
  }
}

/** `ErrorEnvelope` members (common/error-envelope.schema.json) — any
 * other member inside a served `error` object is malformed, matching the
 * typed Rust `deny_unknown_fields` decode. */
const ERROR_ENVELOPE_MEMBERS: Record<string, true> = {
  code: true,
  message: true,
  details: true,
  extensions: true,
};

/** Closed top-level member set of the success branch
 * (`KnowledgeAdoptResponse` `OneOf0`): `extensions` is optional; any
 * other member is malformed (Rust: the untagged `deny_unknown_fields`
 * decode refuses it — qc1 F-020/F-029). */
const SUCCESS_BRANCH_MEMBERS: Record<string, true> = {
  outcome: true,
  entry: true,
  extensions: true,
};

/** Closed top-level member set of the failure branch (`OneOf1`):
 * `{error, extensions?}` and nothing else (qc1 F-029). */
const FAILURE_BRANCH_MEMBERS: Record<string, true> = {
  error: true,
  extensions: true,
};

function validServedAdoptResult(
  value: unknown,
  destinationEntryId: string | undefined,
): SpokeResult<unknown> {
  if (!isJsonObject(value)) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "adoption provider returned a non-object response",
      { kind: "transport" },
    );
  }
  // Failure branch (`OneOf1` — contract E3): a provider error envelope
  // with an optional `extensions` member, emitted verbatim. A supplied
  // `extensions` on EITHER branch must satisfy `ExtensionMap` (namespace
  // pattern + object values) — the same rule request payloads enforce
  // (qc1 F-004 / qc3 F-021/F-023). The envelope rules below mirror the
  // typed Rust `ErrorEnvelope` decode exactly (qc1 F-019/F-020, qc2
  // QC2-19, qc3 F-024).
  if ("error" in value) {
    // Contract §`KnowledgeAdoptResponse`: `entry` OR `error` — never
    // both. Any success member alongside `error` is a malformed mixed
    // envelope.
    if ("outcome" in value || "entry" in value) {
      return spokeReject(
        SpokeRejectCode.INTERNAL_ERROR,
        "adoption provider returned a mixed error envelope",
        { kind: "transport" },
      );
    }
    // The failure branch is a closed shape `{error, extensions?}`: an
    // unknown top-level member is malformed (Rust parity — qc1
    // F-020/F-029).
    if (
      Object.keys(value).some(
        (member) => FAILURE_BRANCH_MEMBERS[member] !== true,
      )
    ) {
      return spokeReject(
        SpokeRejectCode.INTERNAL_ERROR,
        "adoption provider returned an unknown top-level member on the error branch",
        { kind: "transport" },
      );
    }
    if (
      !isJsonObject(value.error) ||
      typeof value.error.code !== "string" ||
      typeof value.error.message !== "string" ||
      !isValidExtensionMap(value.error.extensions)
    ) {
      return spokeReject(
        SpokeRejectCode.INTERNAL_ERROR,
        "adoption provider returned a malformed error envelope",
        { kind: "transport" },
      );
    }
    // Unknown members inside `error` are malformed (parity with the
    // typed `ErrorEnvelope` `deny_unknown_fields` decode).
    if (
      Object.keys(value.error).some(
        (member) => ERROR_ENVELOPE_MEMBERS[member] !== true,
      )
    ) {
      return spokeReject(
        SpokeRejectCode.INTERNAL_ERROR,
        "adoption provider returned a malformed error envelope",
        { kind: "transport" },
      );
    }
    // `details` is an optional map (contract §Refusal vocabulary). A
    // revision-typed member inside it obeys the same `[0, 2^53]` domain
    // as every other revision member — an out-of-domain value refuses
    // (qc3 F-021 residual).
    if ("details" in value.error) {
      if (!isJsonObject(value.error.details)) {
        return spokeReject(
          SpokeRejectCode.INTERNAL_ERROR,
          "adoption provider returned a malformed error envelope",
          { kind: "transport" },
        );
      }
      if (
        "adopted_revision" in value.error.details &&
        !isRevisionInteger(value.error.details.adopted_revision)
      ) {
        return spokeReject(
          SpokeRejectCode.INTERNAL_ERROR,
          "adoption provider returned an error details.adopted_revision outside [0, 2^53]",
          { kind: "transport" },
        );
      }
    }
    if ("extensions" in value && !isValidExtensionMap(value.extensions)) {
      return spokeReject(
        SpokeRejectCode.INTERNAL_ERROR,
        "adoption provider returned a malformed extensions member",
        { kind: "transport" },
      );
    }
    const emitted: Record<string, unknown> = { error: value.error };
    if ("extensions" in value) {
      emitted.extensions = value.extensions;
    }
    return spokeOk(JSON.parse(JSON.stringify(emitted)) as unknown);
  }

  // The success branch is a closed shape `{outcome, entry, extensions?}`:
  // an unknown top-level member is malformed — parity with the typed
  // Rust untagged `deny_unknown_fields` decode (qc1 F-020/F-029).
  if (
    Object.keys(value).some(
      (member) => SUCCESS_BRANCH_MEMBERS[member] !== true,
    )
  ) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "adoption provider returned an unknown top-level member on the success branch",
      { kind: "transport" },
    );
  }
  if ("extensions" in value && !isValidExtensionMap(value.extensions)) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "adoption provider returned a malformed extensions member",
      { kind: "transport" },
    );
  }
  const outcome = value.outcome;
  if (outcome !== "adopted" && outcome !== "already_present") {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "adoption provider returned an invalid outcome member",
      { kind: "transport" },
    );
  }
  if (
    !isJsonObject(value.entry) ||
    !isValidKnowledgeEntryDeep(value.entry)
  ) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "adoption provider returned an entry that is not a complete KnowledgeEntry",
      { kind: "transport" },
    );
  }
  if (!isWellFormedAdoptionAnchor(value.entry.adoption_anchor)) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "adoption provider returned a success entry without a well-formed adoption_anchor",
      { kind: "transport" },
    );
  }
  if (
    destinationEntryId !== undefined &&
    value.entry.entry_id !== destinationEntryId
  ) {
    return spokeReject(
      SpokeRejectCode.INTERNAL_ERROR,
      "adoption provider returned an entry whose entry_id does not match the requested destination_entry_id",
      { kind: "transport" },
    );
  }
  return spokeOk(
    JSON.parse(
      JSON.stringify(
        "extensions" in value
          ? { outcome, entry: value.entry, extensions: value.extensions }
          : { outcome, entry: value.entry },
      ),
    ) as { outcome: string; entry: unknown },
  );
}


