import type { MindState } from "@42ch/spoke-schemas";

import { validateCognitionProjection } from "../cognition/validate.js";
import { NARRATIVE_PACK_INVENTORY } from "../narrative/packs.js";
import type { KnownSlotInventory } from "../narrative/slot-item.js";
import { isValidSourceAnchor } from "../source-anchor/validate.js";
import { isStrictTimestamp } from "../timestamp.js";

const MIND_STATE_KEYS: Record<string, true> = {
  schema_version: true,
  mind_state_id: true,
  holder_entry_id: true,
  canonical_name: true,
  occurred_at: true,
  sort_key: true,
  snapshot: true,
  deltas: true,
  source_anchor: true,
  cognition: true,
  created_at: true,
  updated_at: true,
  extensions: true,
};

const MENTAL_FIELDS: Record<string, true> = {
  identity: true,
  beliefs: true,
  attention: true,
  goals: true,
  intentions: true,
  emotions: true,
  dispositions: true,
  norms: true,
  constraints: true,
};

function isValidMindDeltaPath(value: unknown): boolean {
  if (typeof value !== "string" || value.length === 0) {
    return false;
  }
  const segments = value.split("/");
  if (segments[0] !== "" || /~(?![01])/.test(value)) {
    return false;
  }
  const [, root, section, ...rest] = segments;
  if (root !== "modules") {
    return false;
  }
  if (section === "mental") {
    return rest.length > 0 && MENTAL_FIELDS[rest[0]] === true;
  }
  return (
    section === "cognition" &&
    rest.length > 1 &&
    (rest.length > 2 || rest[1].length > 0) &&
    (rest[0] === "records" || rest[0] === "world_facts")
  );
}

const ARRAY_INDEX_RE = /^(0|[1-9][0-9]*)$/;

function isKnownSlot(
  knownSlots: KnownSlotInventory,
  field: string,
  slot: string,
): boolean {
  const slots =
    knownSlots.mental[field as keyof KnownSlotInventory["mental"]];
  return Array.isArray(slots) && slots.includes(slot);
}

/**
 * A delta addresses a structured item when its path ends in a known slot key
 * with an object item value, or in an array index directly under a known slot
 * key. Only insert/remove deltas on such paths require `item_key`.
 */
function requiresItemKey(
  delta: Record<string, unknown>,
  knownSlots: KnownSlotInventory,
): boolean {
  const isInsert = delta.next !== undefined && delta.previous === undefined;
  const isRemove = delta.previous !== undefined && delta.next === undefined;
  if (!isInsert && !isRemove) {
    return false;
  }
  const segments = (delta.path as string).split("/");
  if (segments[2] !== "mental") {
    return false;
  }
  const rest = segments.slice(4);
  if (rest.length === 0) {
    return false;
  }
  // RFC 6901 reference token: `~1` → `/` then `~0` → `~`, in that order, so
  // `user~1goal` and `user~0goal` look up `user/goal` and `user~goal`.
  const slot = rest[0].replace(/~1/g, "/").replace(/~0/g, "~");
  if (!isKnownSlot(knownSlots, segments[3], slot)) {
    return false;
  }
  if (rest.length === 2) {
    return ARRAY_INDEX_RE.test(rest[1]);
  }
  return (
    rest.length === 1 && isPlainObject(isInsert ? delta.next : delta.previous)
  );
}

function isValidMindDelta(
  delta: unknown,
  knownSlots: KnownSlotInventory | undefined,
): boolean {
  if (!isPlainObject(delta)) {
    return false;
  }
  if (!isValidMindDeltaPath(delta.path)) {
    return false;
  }
  if (
    delta.item_key !== undefined &&
    (typeof delta.item_key !== "string" || delta.item_key.length === 0)
  ) {
    return false;
  }
  if (knownSlots === undefined) {
    return true;
  }
  return delta.item_key !== undefined || !requiresItemKey(delta, knownSlots);
}

function isNonEmptyTrimmedString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Wire-shape gate for MindState (optional capability spoke-cognition).
 *
 * Checks required fields (`schema_version`, `mind_state_id`,
 * `holder_entry_id`, `extensions`), the closed envelope (no unknown
 * properties), `snapshot` / `deltas` types when present, RFC 6901 delta
 * paths rooted at `/modules/mental/<field>` or
 * `/modules/cognition/{records,world_facts}`, and the D17 `item_key` rule for
 * insert/remove deltas on structured items against `knownSlots`, defaulting to
 * the shipped Participant inventory. Pure wire-shape validation only — mental
 * transition and ToM inference stay product-owned.
 */
export function validateMindState(
  state: unknown,
  knownSlots: KnownSlotInventory = NARRATIVE_PACK_INVENTORY,
): state is MindState {
  if (!isPlainObject(state)) {
    return false;
  }

  for (const key of Object.keys(state)) {
    if (MIND_STATE_KEYS[key] !== true) {
      return false;
    }
  }

  if (
    typeof state.schema_version !== "number" ||
    !Number.isSafeInteger(state.schema_version) ||
    state.schema_version < 1
  ) {
    return false;
  }
  if (!isNonEmptyTrimmedString(state.mind_state_id)) {
    return false;
  }
  if (!isNonEmptyTrimmedString(state.holder_entry_id)) {
    return false;
  }
  if (!isPlainObject(state.extensions)) {
    return false;
  }

  if (
    state.canonical_name !== undefined &&
    !isNonEmptyTrimmedString(state.canonical_name)
  ) {
    return false;
  }
  if (state.sort_key !== undefined && typeof state.sort_key !== "string") {
    return false;
  }
  for (const field of ["occurred_at", "created_at", "updated_at"] as const) {
    const value = state[field];
    if (value !== undefined) {
      if (typeof value !== "string" || !isStrictTimestamp(value)) {
        return false;
      }
    }
  }
  if (state.snapshot !== undefined && !isPlainObject(state.snapshot)) {
    return false;
  }
  if (
    state.source_anchor !== undefined &&
    !isValidSourceAnchor(state.source_anchor)
  ) {
    return false;
  }
  if (state.deltas !== undefined) {
    if (
      !Array.isArray(state.deltas) ||
      !state.deltas.every((delta) => isValidMindDelta(delta, knownSlots))
    ) {
      return false;
    }
  }
  if (
    state.cognition !== undefined &&
    !validateCognitionProjection(state.cognition)
  ) {
    return false;
  }

  return true;
}
