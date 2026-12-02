// see docs/reference/history.md

import canonicalize from "canonicalize";

import type { RevisionSnapshot, Scope } from "@42ch/spoke-schemas";

import { spokeOk, spokeReject, type SpokeResult } from "./result.js";
import { isRevisionInteger } from "./wire-scalars.js";

/**
 * `history.revisions.prune` success value (spoke-history contract
 * §Checkpoints, pruning, and `floor_revision`): a plain object — the schema
 * carries no named `HistoryPruneResult` type.
 *
 * `deleted` counts checkpoints deleted by this call; it excludes the live
 * row and does not count derived revisions. `floor_revision` is
 * `newest_deleted_checkpoint_revision + 1` when at least one checkpoint was
 * deleted; `null` on a no-op, including `keep` >= the available checkpoint
 * count.
 */
export interface HistoryPruneResult {
  /** Number of checkpoints deleted by this call. */
  deleted: number;
  /** Newest deleted checkpoint revision + 1, or `null` on a no-op. The current retained floor for subsequent replay. */
  floor_revision: number | null;
}

/**
 * RFC 8785 canonical JSON bytes (as a string) of `value`, or `null` when the
 * value cannot be canonicalized (mirrors `serde_jcs::to_vec` failure).
 */
function canonicalJson(value: unknown): string | undefined {
  try {
    return canonicalize(value);
  } catch {
    return undefined;
  }
}

/**
 * Whether two `RevisionSnapshot`s are byte-identical under RFC 8785
 * canonical JSON — the contract's provider-equality rule.
 *
 * Rejects with `INVALID_INPUT` when either snapshot cannot be serialized to
 * canonical bytes.
 */
export function revisionSnapshotsEqualCanonical(
  left: RevisionSnapshot,
  right: RevisionSnapshot,
): SpokeResult<boolean> {
  const leftBytes = canonicalJson(left);
  if (leftBytes === undefined) {
    return spokeReject(
      "INVALID_INPUT",
      "JCS canonicalization failed: value is not JSON-canonicalizable (RFC 8785)",
    );
  }
  const rightBytes = canonicalJson(right);
  if (rightBytes === undefined) {
    return spokeReject(
      "INVALID_INPUT",
      "JCS canonicalization failed: value is not JSON-canonicalizable (RFC 8785)",
    );
  }
  return spokeOk(leftBytes === rightBytes);
}

/** One listed revision: its number and the stored entity's `created_at`, if any. */
export interface HistoryRevisionEntry {
  revision: number;
  created_at?: string;
}

/** `history.revisions.list` success value (spoke-history ADR §Proposal). */
export interface HistoryRevisionList {
  revisions: HistoryRevisionEntry[];
  floor_revision: number;
  next_cursor?: string;
}

export type JsonPatchOp = "add" | "remove" | "replace";

/** One JSON Patch operation. `value` is present iff `op !== "remove"`. */
export interface JsonPatchOperation {
  op: JsonPatchOp;
  path: string;
  value?: unknown;
}

/** `history.revisions.diff` success value (spoke-history ADR §Proposal). */
export interface HistoryRevisionDiff {
  from_revision: number;
  to_revision: number;
  operations: JsonPatchOperation[];
}

/** `limit` used when a list request omits it. */
export const HISTORY_LIST_DEFAULT_LIMIT = 100;
/** Largest accepted list `limit`; a larger value refuses, never clamps. */
export const HISTORY_LIST_MAX_LIMIT = 1000;

/** Cursor schema version carried as the `v` member. */
export const HISTORY_CURSOR_VERSION = 1;
/** Maximum cursor length in UTF-8 bytes, `h1.` prefix included. */
export const HISTORY_CURSOR_MAX_BYTES = 4096;

const HISTORY_CURSOR_PREFIX = "h1.";
const HISTORY_CURSOR_KEYS = [
  "after",
  "entity_id",
  "entity_kind",
  "limit",
  "scope",
  "v",
] as const;

const utf8Encoder = new TextEncoder();

/** The selectors and page size a cursor is bound to. */
export interface HistoryCursorBinding {
  scope: Scope;
  entityKind: string;
  entityId: string;
  limit: number;
}

function cursorReject<T>(message: string): SpokeResult<T> {
  return spokeReject("INVALID_INPUT", message);
}

/**
 * Encode a list cursor: `h1.` plus the RFC 8785 canonical JSON of the
 * binding and the last returned revision. Refuses `INVALID_INPUT` when the
 * binding cannot be canonicalized or the result exceeds
 * {@link HISTORY_CURSOR_MAX_BYTES} UTF-8 bytes.
 */
export function encodeHistoryCursor(
  binding: HistoryCursorBinding,
  after: number,
): SpokeResult<string> {
  if (!isRevisionInteger(after) || !isRevisionInteger(binding.limit)) {
    return cursorReject("cursor position must be a revision integer");
  }
  const body = canonicalJson({
    after,
    entity_id: binding.entityId,
    entity_kind: binding.entityKind,
    limit: binding.limit,
    scope: binding.scope,
    v: HISTORY_CURSOR_VERSION,
  });
  if (body === undefined) {
    return cursorReject("cursor is not canonicalizable (RFC 8785)");
  }
  const cursor = HISTORY_CURSOR_PREFIX + body;
  if (utf8Encoder.encode(cursor).length > HISTORY_CURSOR_MAX_BYTES) {
    return cursorReject(
      `cursor exceeds ${HISTORY_CURSOR_MAX_BYTES} UTF-8 bytes`,
    );
  }
  return spokeOk(cursor);
}

/**
 * Decode a list cursor, refusing `INVALID_INPUT` unless it is the exact
 * canonical encoding of this binding and a revision position.
 */
export function decodeHistoryCursor(
  cursor: string,
  binding: HistoryCursorBinding,
): SpokeResult<number> {
  if (!cursor.startsWith(HISTORY_CURSOR_PREFIX)) {
    return cursorReject("cursor prefix is not h1.");
  }
  if (utf8Encoder.encode(cursor).length > HISTORY_CURSOR_MAX_BYTES) {
    return cursorReject(
      `cursor exceeds ${HISTORY_CURSOR_MAX_BYTES} UTF-8 bytes`,
    );
  }
  const body = cursor.slice(HISTORY_CURSOR_PREFIX.length);
  let parsed: unknown;
  try {
    parsed = JSON.parse(body);
  } catch {
    return cursorReject("cursor body is not JSON");
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return cursorReject("cursor body is not an object");
  }
  const record = parsed as Record<string, unknown>;
  const keys = Object.keys(record);
  if (
    keys.length !== HISTORY_CURSOR_KEYS.length ||
    HISTORY_CURSOR_KEYS.some((key) => !keys.includes(key))
  ) {
    return cursorReject("cursor carries an unexpected member");
  }
  if (canonicalJson(parsed) !== body) {
    return cursorReject("cursor body is not canonical (RFC 8785)");
  }
  if (record.v !== HISTORY_CURSOR_VERSION) {
    return cursorReject("cursor version is not 1");
  }
  if (
    !isRevisionInteger(record.after) ||
    !isRevisionInteger(record.limit)
  ) {
    return cursorReject("cursor position must be a revision integer");
  }
  if (
    record.entity_kind !== binding.entityKind ||
    record.entity_id !== binding.entityId ||
    record.limit !== binding.limit
  ) {
    return cursorReject("cursor is bound to another selector or limit");
  }
  const scope = canonicalJson(record.scope);
  const boundScope = canonicalJson(binding.scope);
  if (scope === undefined || scope !== boundScope) {
    return cursorReject("cursor is bound to another scope");
  }
  return spokeOk(record.after);
}

function escapeJsonPointer(token: string): string {
  return token.replace(/~/g, "~0").replace(/\//g, "~1");
}

function diffAt(
  path: string,
  from: unknown,
  to: unknown,
  operations: JsonPatchOperation[],
): void {
  const fromType = from === null ? "null" : Array.isArray(from) ? "array" : typeof from;
  const toType = to === null ? "null" : Array.isArray(to) ? "array" : typeof to;
  if (fromType !== toType) {
    operations.push({ op: "replace", path, value: to });
    return;
  }
  if (fromType === "object") {
    const left = from as Record<string, unknown>;
    const right = to as Record<string, unknown>;
    // RFC 8785 sorts keys by UTF-16 code units; the default sort already does.
    const keys = [...new Set([...Object.keys(left), ...Object.keys(right)])].sort();
    for (const key of keys) {
      const child = `${path}/${escapeJsonPointer(key)}`;
      if (!Object.hasOwn(right, key)) {
        operations.push({ op: "remove", path: child });
      } else if (!Object.hasOwn(left, key)) {
        operations.push({ op: "add", path: child, value: right[key] });
      } else {
        diffAt(child, left[key], right[key], operations);
      }
    }
    return;
  }
  if (fromType === "array") {
    const left = from as unknown[];
    const right = to as unknown[];
    const common = Math.min(left.length, right.length);
    for (let index = 0; index < common; index += 1) {
      diffAt(`${path}/${index}`, left[index], right[index], operations);
    }
    // Descending removals then ascending additions keep every index valid.
    for (let index = left.length - 1; index >= right.length; index -= 1) {
      operations.push({ op: "remove", path: `${path}/${index}` });
    }
    for (let index = left.length; index < right.length; index += 1) {
      operations.push({ op: "add", path: `${path}/${index}`, value: right[index] });
    }
    return;
  }
  const fromBytes = canonicalJson(from);
  if (fromBytes === undefined || fromBytes !== canonicalJson(to)) {
    operations.push({ op: "replace", path, value: to });
  }
}

/**
 * Total, deterministic JSON Patch generator over two decoded JSON values
 * (spoke-history ADR §Diff). Emits only `add`, `remove` and `replace`, with
 * absolute RFC 6901 paths; scalars compare by canonical bytes and object
 * keys visit in RFC 8785 UTF-16 order.
 */
export function diffJsonValues(from: unknown, to: unknown): JsonPatchOperation[] {
  const operations: JsonPatchOperation[] = [];
  diffAt("", from, to, operations);
  return operations;
}
