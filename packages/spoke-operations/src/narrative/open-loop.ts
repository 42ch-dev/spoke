import type {
  DyadicOpenLoop,
  OpenLoop,
  OpenLoopStatus,
  Timestamp,
} from "@42ch/spoke-schemas";

import {
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type SpokeResult,
} from "../result.js";
import { isStrictTimestamp } from "../timestamp.js";
import {
  NAMESPACE_RE,
  checkCognitionReference,
  checkSlotItemEnvelope,
  checkSlotItemInterval,
  firstUnknownKey,
  isPlainObject,
  joinMember,
  rejectItem,
  renderMember,
  type ItemProblem,
  type SlotItemCheck,
  type SlotItemScope,
} from "./slot-item.js";

/** OpenLoop-only members admitted by the shared envelope seam. */
const OPEN_LOOP_MEMBERS = [
  "status",
  "scope_kind",
  "statement",
  "resolution",
  "closed_at",
] as const;

const OPEN_LOOP_STATUSES: Record<OpenLoopStatus, true> = {
  open: true,
  resolved: true,
  cancelled: true,
  invalidated: true,
};

const SCOPE_KIND_KEYS: Record<string, true> = { ns: true, id: true };

const INLINE_RESOLUTION_KEYS: Record<string, true> = { text: true };

/**
 * Closed `{ ns, id }` scope: `ns` in extension-namespace form and a non-empty
 * opaque `id`. Returns the failing member path, if any.
 */
function checkScopeKind(value: unknown): string | undefined {
  if (!isPlainObject(value)) {
    return "scope_kind";
  }
  const unknown = firstUnknownKey(value, SCOPE_KIND_KEYS);
  if (unknown !== undefined) {
    return joinMember("scope_kind", renderMember(unknown));
  }
  if (typeof value.ns !== "string" || !NAMESPACE_RE.test(value.ns)) {
    return "scope_kind.ns";
  }
  if (typeof value.id !== "string" || value.id.length === 0) {
    return "scope_kind.id";
  }
  return undefined;
}

/**
 * Namespace set carried by an already-validated provenance value. Type guards
 * keep the read checked; the envelope seam has already refused malformed
 * provenance before this helper runs.
 */
function provenanceNamespaces(value: unknown): Set<string> {
  const namespaces = new Set<string>();
  if (!isPlainObject(value) || !Array.isArray(value.references)) {
    return namespaces;
  }
  for (const reference of value.references) {
    if (isPlainObject(reference) && typeof reference.namespace === "string") {
      namespaces.add(reference.namespace);
    }
  }
  return namespaces;
}

/**
 * Resolution availability and variant: forbidden outside `resolved`, optional
 * on `resolved`. Provenance loops use a reference whose namespace belongs to
 * the provenance reference set; origin-only loops use closed inline text.
 */
function checkResolution(
  value: Record<string, unknown>,
  status: OpenLoopStatus,
): ItemProblem | undefined {
  const resolution = value.resolution;
  if (resolution === undefined) {
    return undefined;
  }
  if (status !== "resolved") {
    return { reason: "invalid_slot_item", field: "resolution" };
  }
  const provenance = value.provenance;
  if (provenance !== undefined) {
    const problem = checkCognitionReference(resolution);
    if (problem !== undefined) {
      return {
        reason: "invalid_slot_item",
        field: joinMember("resolution", problem),
      };
    }
    if (!isPlainObject(resolution) || typeof resolution.namespace !== "string") {
      return { reason: "invalid_slot_item", field: "resolution" };
    }
    if (!provenanceNamespaces(provenance).has(resolution.namespace)) {
      return { reason: "invalid_slot_item", field: "resolution.namespace" };
    }
    return undefined;
  }
  if (!isPlainObject(resolution)) {
    return { reason: "invalid_slot_item", field: "resolution" };
  }
  const unknown = firstUnknownKey(resolution, INLINE_RESOLUTION_KEYS);
  if (unknown !== undefined) {
    return {
      reason: "invalid_slot_item",
      field: joinMember("resolution", renderMember(unknown)),
    };
  }
  if (typeof resolution.text !== "string") {
    return { reason: "invalid_slot_item", field: "resolution.text" };
  }
  return undefined;
}

/**
 * OpenLoop rules after the shared envelope: `status`, `scope_kind`,
 * `statement`, `closed_at` consistency, resolution, then the M1 interval.
 */
function checkOpenLoop(value: unknown, scope: SlotItemScope): SlotItemCheck {
  const envelope = checkSlotItemEnvelope(value, scope, OPEN_LOOP_MEMBERS);
  if (!envelope.ok) {
    return envelope;
  }
  const item = value as Record<string, unknown>;

  const status = item.status;
  if (
    typeof status !== "string" ||
    OPEN_LOOP_STATUSES[status as OpenLoopStatus] !== true
  ) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "status" },
    };
  }

  const scopeProblem = checkScopeKind(item.scope_kind);
  if (scopeProblem !== undefined) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: scopeProblem },
    };
  }

  if (typeof item.statement !== "string") {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "statement" },
    };
  }

  if (
    status === "open"
      ? item.closed_at !== undefined
      : typeof item.closed_at !== "string" ||
        !isStrictTimestamp(item.closed_at)
  ) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "closed_at" },
    };
  }

  const resolutionProblem = checkResolution(item, status as OpenLoopStatus);
  if (resolutionProblem !== undefined) {
    return { ok: false, problem: resolutionProblem };
  }

  const interval = checkSlotItemInterval(item);
  if (interval !== undefined) {
    return { ok: false, problem: interval };
  }

  return envelope;
}

/**
 * Validates one OpenLoop record on an owning Pack's open-loop slot: the M1
 * envelope plus the required lifecycle members and resolution rules. Pure
 * wire-shape validation only; product payload stays in `extensions`.
 */
export function validateOpenLoop(
  value: unknown,
  scope: SlotItemScope,
): SpokeResult<void> {
  const check = checkOpenLoop(value, scope);
  return check.ok ? spokeOk() : rejectItem(check.problem, "");
}

/**
 * Validates every element of one open-loop slot array: an empty array is
 * valid and a repeated `item_key` inside the array is refused at the later
 * element.
 */
export function validateOpenLoopItems(
  value: unknown,
  scope: SlotItemScope,
): SpokeResult<void> {
  if (!Array.isArray(value)) {
    return rejectItem({ reason: "invalid_slot_item" }, "");
  }
  const seen = new Set<string>();
  for (let index = 0; index < value.length; index += 1) {
    const check = checkOpenLoop(value[index], scope);
    if (!check.ok) {
      return rejectItem(check.problem, `[${index}]`);
    }
    const itemKey = check.itemKey;
    if (seen.has(itemKey)) {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        "slot item rejected: duplicate_item_key",
        {
          reason: "duplicate_item_key",
          field: `[${index}]`,
          item_key: itemKey,
        },
      );
    }
    seen.add(itemKey);
  }
  return spokeOk();
}

const ALLOWED_OPEN_LOOP_TRANSITIONS: Record<
  OpenLoopStatus,
  readonly OpenLoopStatus[]
> = {
  open: ["resolved", "cancelled", "invalidated"],
  resolved: [],
  cancelled: [],
  invalidated: [],
};

function isOpenLoopStatusValue(status: unknown): status is OpenLoopStatus {
  // The typeof guard keeps the keyed lookup non-coercing: runtime values
  // like ["open"] must not pass as the key "open".
  return (
    typeof status === "string" &&
    OPEN_LOOP_STATUSES[status as OpenLoopStatus] === true
  );
}

/**
 * Returns whether an OpenLoop status transition is allowed by the one-way
 * lifecycle table; false for any string outside the four statuses.
 */
export function isOpenLoopStatusTransition(from: string, to: string): boolean {
  if (!isOpenLoopStatusValue(from) || !isOpenLoopStatusValue(to)) {
    return false;
  }
  return ALLOWED_OPEN_LOOP_TRANSITIONS[from].includes(to);
}

/**
 * Result record of a successful transition: the concrete variant with
 * `status` and `closed_at` overwritten, so a narrowed input status does not
 * leak into the result type.
 */
export type TransitionedOpenLoop<T extends OpenLoop | DyadicOpenLoop> =
  T extends unknown
    ? Omit<T, "status" | "closed_at"> & {
        status: OpenLoopStatus;
        closed_at: Timestamp;
      }
    : never;

/**
 * Applies an OpenLoop status transition to either record variant, returning
 * a new record with only `status` and `closed_at` changed. The input is
 * never mutated and a valid `closedAt` is copied verbatim; a malformed one
 * is refused so the helper cannot emit an invalid record. The helper does
 * not decide that a loop should close.
 */
export function transitionOpenLoopStatus<T extends OpenLoop | DyadicOpenLoop>(
  loop: T,
  to: string,
  closedAt: Timestamp,
): SpokeResult<TransitionedOpenLoop<T>> {
  if (!isOpenLoopStatusValue(to)) {
    // Stable message plus the raw value in details: interpolating a
    // malformed runtime target (e.g. { toString: 0 }) would throw.
    return spokeReject(SpokeRejectCode.INVALID_STATUS, "Invalid open loop status", {
      status: to,
    });
  }
  if (!isOpenLoopStatusValue(loop.status)) {
    // Stable message plus the raw value in details: interpolating a
    // malformed runtime status (e.g. { toString: 0 }) would throw.
    return spokeReject(
      SpokeRejectCode.INVALID_STATUS,
      "Invalid current open loop status",
      { status: loop.status },
    );
  }
  if (!isOpenLoopStatusTransition(loop.status, to)) {
    return spokeReject(
      SpokeRejectCode.INVALID_STATUS_TRANSITION,
      `Disallowed open loop status transition: ${loop.status} -> ${to}`,
      { from: loop.status, to },
    );
  }
  if (!isStrictTimestamp(closedAt)) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "Invalid open loop closed_at timestamp",
      { field: "closed_at" },
    );
  }
  // The spread keeps every other member of the concrete variant; only the
  // two overwritten keys change, which the cast records for the generic T.
  return spokeOk({
    ...loop,
    status: to,
    closed_at: closedAt,
  } as TransitionedOpenLoop<T>);
}
