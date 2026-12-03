import {
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type SpokeReject,
  type SpokeResult,
} from "../result.js";
import { isStrictTimestamp } from "../timestamp.js";

/**
 * Narrative Pack identity. The shipped ids, versions and inventory live in
 * `./packs.js`.
 */
export type NarrativePackId = "participant" | "dyadic" | "shared";

/** Narrative module namespace a slot item lives under. */
export type NarrativeModule = "mental" | "relational" | "shared";

/**
 * Caller-supplied known slots: one sorted slot-name array per mental field,
 * plus sorted dyadic and shared arrays.
 */
export interface KnownSlotInventory {
  readonly mental: {
    readonly identity: readonly string[];
    readonly beliefs: readonly string[];
    readonly attention: readonly string[];
    readonly goals: readonly string[];
    readonly intentions: readonly string[];
    readonly emotions: readonly string[];
    readonly dispositions: readonly string[];
    readonly norms: readonly string[];
    readonly constraints: readonly string[];
  };
  readonly dyadic: readonly string[];
  readonly shared: readonly string[];
}

/** Identity scope of one validated slot: holder, module namespace and slot. */
export interface SlotItemScope {
  holder_entry_id: string;
  module: NarrativeModule;
  slot: string;
}

/** @internal Shared namespace grammar for extensions, references and OpenLoop scope. */
export const NAMESPACE_RE = /^[a-z][a-z0-9_-]*$/;
const MEMBER_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;

const SLOT_ITEM_KEYS: Record<string, true> = {
  item_key: true,
  provenance: true,
  origin: true,
  extensions: true,
  supersedes_item_key: true,
  valid_from: true,
  valid_until: true,
};

/** The relational envelope adds the carrier counterpart member. */
const RELATIONAL_SLOT_ITEM_KEYS: Record<string, true> = {
  ...SLOT_ITEM_KEYS,
  counterparty_entry_id: true,
};

const PROVENANCE_KEYS: Record<string, true> = {
  references: true,
  acquisition: true,
};

const REFERENCE_KEYS: Record<string, true> = {
  kind: true,
  id: true,
  namespace: true,
};

const REFERENCE_KINDS: Record<string, true> = {
  knowledge_entry: true,
  timeline_event: true,
  memory_record: true,
  memory_subject: true,
  principal: true,
  world: true,
  external: true,
};

const ACQUISITION_PATHS: Record<string, true> = {
  Narration: true,
  Perception: true,
  Memory: true,
  Testimony: true,
  Inference: true,
  Imagination: true,
  Unknown: true,
};

/** @internal `null` marks a problem at the current member, a string at its child. */
export type Problem = string | null;

/** @internal M1 slot-item refusal before it is wrapped in a `SpokeReject`. */
export type ItemProblem = {
  reason:
    | "missing_item_key"
    | "missing_provenance_or_origin"
    | "invalid_slot_item"
    | "invalid_validity_interval";
  field?: string;
};

/** @internal Result of the shared envelope checks. */
export type SlotItemCheck =
  | { ok: true; itemKey: string }
  | { ok: false; problem: ItemProblem };

/** @internal */
export function isPlainObject(
  value: unknown,
): value is Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return false;
  }
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

/** @internal */
export function renderMember(name: string): string {
  return MEMBER_NAME_RE.test(name) ? name : `[${JSON.stringify(name)}]`;
}

/** @internal */
export function joinMember(
  prefix: string,
  problem: Problem | undefined,
): string {
  if (problem === undefined || problem === null) {
    return prefix;
  }
  if (prefix === "") {
    return problem;
  }
  return problem.startsWith("[")
    ? `${prefix}${problem}`
    : `${prefix}.${problem}`;
}

/** @internal */
export function firstUnknownKey(
  value: Record<string, unknown>,
  keys: Record<string, true>,
): string | undefined {
  return Object.keys(value)
    .sort()
    .find((key) => keys[key] !== true);
}

function checkExtensions(value: unknown): string | undefined {
  if (!isPlainObject(value)) {
    return "extensions";
  }
  for (const namespace of Object.keys(value).sort()) {
    if (!NAMESPACE_RE.test(namespace) || !isPlainObject(value[namespace])) {
      return joinMember("extensions", renderMember(namespace));
    }
  }
  return undefined;
}

const TIMESTAMP_PARTS_RE =
  /^(\d{4})-(\d{2})-(\d{2})[Tt](\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(?:[Zz]|([+-])(\d{2}):(\d{2}))$/;

/**
 * Gregorian day count for an RFC 3339 calendar date (Howard Hinnant's
 * `days_from_civil`), so interval comparison uses integer arithmetic instead
 * of a platform date-time value.
 */
function daysFromCivil(year: number, month: number, day: number): number {
  const y = year - (month <= 2 ? 1 : 0);
  const era = Math.floor(y / 400);
  const yearOfEra = y - era * 400;
  const dayOfYear =
    Math.floor((153 * (month + (month > 2 ? -3 : 9)) + 2) / 5) + day - 1;
  const dayOfEra =
    yearOfEra * 365 +
    Math.floor(yearOfEra / 4) -
    Math.floor(yearOfEra / 100) +
    dayOfYear;
  return era * 146097 + dayOfEra - 719468;
}

function timestampSeconds(match: RegExpExecArray): number {
  const offset =
    match[8] === undefined
      ? 0
      : (match[8] === "-" ? -1 : 1) *
        (Number(match[9]) * 3600 + Number(match[10]) * 60);
  return (
    daysFromCivil(Number(match[1]), Number(match[2]), Number(match[3])) * 86400 +
    Number(match[4]) * 3600 +
    Number(match[5]) * 60 +
    Math.min(Number(match[6]), 59) -
    offset
  );
}

/**
 * Orders two strict RFC 3339 timestamps by the shared rule: whole seconds by
 * integer arithmetic (a leap second counts as second 59), then the leap-second
 * flag, then fractional digits as zero-padded decimal strings. The flag keeps
 * `23:59:60.5` after `23:59:59.999…` and before the next minute. Callers pass
 * values that already cleared `isStrictTimestamp`.
 */
function compareTimestamps(left: string, right: string): number {
  const a = TIMESTAMP_PARTS_RE.exec(left)!;
  const b = TIMESTAMP_PARTS_RE.exec(right)!;
  const secondsA = timestampSeconds(a);
  const secondsB = timestampSeconds(b);
  if (secondsA !== secondsB) {
    return secondsA < secondsB ? -1 : 1;
  }
  const leapA = a[6] === "60";
  const leapB = b[6] === "60";
  if (leapA !== leapB) {
    return leapA ? 1 : -1;
  }
  const fractionA = a[7] ?? "";
  const fractionB = b[7] ?? "";
  const width = Math.max(fractionA.length, fractionB.length);
  const paddedA = fractionA.padEnd(width, "0");
  const paddedB = fractionB.padEnd(width, "0");
  return paddedA === paddedB ? 0 : paddedA < paddedB ? -1 : 1;
}

/** @internal */
export function checkCognitionReference(
  value: unknown,
): Problem | undefined {
  if (!isPlainObject(value)) {
    return null;
  }
  const unknown = firstUnknownKey(value, REFERENCE_KEYS);
  if (unknown !== undefined) {
    return renderMember(unknown);
  }
  if (typeof value.kind !== "string" || REFERENCE_KINDS[value.kind] !== true) {
    return "kind";
  }
  if (typeof value.id !== "string" || value.id.length === 0) {
    return "id";
  }
  if (
    typeof value.namespace !== "string" ||
    !NAMESPACE_RE.test(value.namespace)
  ) {
    return "namespace";
  }
  return undefined;
}

function checkProvenance(value: unknown): string | undefined {
  if (!isPlainObject(value)) {
    return "provenance";
  }
  const unknown = firstUnknownKey(value, PROVENANCE_KEYS);
  if (unknown !== undefined) {
    return joinMember("provenance", renderMember(unknown));
  }
  const references = value.references;
  if (!Array.isArray(references) || references.length === 0) {
    return "provenance.references";
  }
  for (let index = 0; index < references.length; index += 1) {
    const problem = checkCognitionReference(references[index]);
    if (problem !== undefined) {
      return joinMember(`provenance.references[${index}]`, problem);
    }
  }
  if (
    value.acquisition !== undefined &&
    (typeof value.acquisition !== "string" ||
      ACQUISITION_PATHS[value.acquisition] !== true)
  ) {
    return "provenance.acquisition";
  }
  return undefined;
}

function itemKeys(
  scope: SlotItemScope,
  additionalKnownKeys: readonly string[],
): Record<string, true> {
  const base =
    scope.module === "relational" ? RELATIONAL_SLOT_ITEM_KEYS : SLOT_ITEM_KEYS;
  if (additionalKnownKeys.length === 0) {
    return base;
  }
  const keys = { ...base };
  for (const key of additionalKnownKeys) {
    keys[key] = true;
  }
  return keys;
}

/**
 * @internal Shared M1 envelope checks, without the validity interval.
 *
 * Frozen rule order (compass D31): object, item_key, known-member shapes in
 * member-name UTF-16 order, first unknown direct member in UTF-16 order,
 * provenance-or-origin, then the relational counterparty rule. Additional
 * known names are admitted to the unknown-member check but their shapes are
 * not inspected.
 */
export function checkSlotItemEnvelope(
  value: unknown,
  scope: SlotItemScope,
  additionalKnownKeys: readonly string[] = [],
): SlotItemCheck {
  if (!isPlainObject(value)) {
    return { ok: false, problem: { reason: "invalid_slot_item" } };
  }
  if (!("item_key" in value)) {
    return {
      ok: false,
      problem: { reason: "missing_item_key", field: "item_key" },
    };
  }
  if (typeof value.item_key !== "string" || value.item_key.length === 0) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "item_key" },
    };
  }
  if (value.extensions !== undefined) {
    const problem = checkExtensions(value.extensions);
    if (problem !== undefined) {
      return {
        ok: false,
        problem: { reason: "invalid_slot_item", field: problem },
      };
    }
  }
  if (
    value.origin !== undefined &&
    (typeof value.origin !== "string" || value.origin.length === 0)
  ) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "origin" },
    };
  }
  if (value.provenance !== undefined) {
    const problem = checkProvenance(value.provenance);
    if (problem !== undefined) {
      return {
        ok: false,
        problem: { reason: "invalid_slot_item", field: problem },
      };
    }
  }
  if (
    value.supersedes_item_key !== undefined &&
    (typeof value.supersedes_item_key !== "string" ||
      value.supersedes_item_key.length === 0)
  ) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "supersedes_item_key" },
    };
  }
  if (
    value.valid_from !== undefined &&
    (typeof value.valid_from !== "string" ||
      !isStrictTimestamp(value.valid_from))
  ) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "valid_from" },
    };
  }
  if (
    value.valid_until !== undefined &&
    (typeof value.valid_until !== "string" ||
      !isStrictTimestamp(value.valid_until))
  ) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: "valid_until" },
    };
  }
  const unknown = firstUnknownKey(value, itemKeys(scope, additionalKnownKeys));
  if (unknown !== undefined) {
    return {
      ok: false,
      problem: { reason: "invalid_slot_item", field: renderMember(unknown) },
    };
  }
  if (value.provenance === undefined && value.origin === undefined) {
    return { ok: false, problem: { reason: "missing_provenance_or_origin" } };
  }
  if (scope.module === "relational") {
    const counterparty = value.counterparty_entry_id;
    if (
      typeof counterparty !== "string" ||
      counterparty.length === 0 ||
      counterparty === scope.holder_entry_id
    ) {
      return {
        ok: false,
        problem: {
          reason: "invalid_slot_item",
          field: "counterparty_entry_id",
        },
      };
    }
  }
  return { ok: true, itemKey: value.item_key };
}

/**
 * @internal M1 validity interval rule, applied after the envelope and any
 * type-specific member checks.
 */
export function checkSlotItemInterval(
  value: Record<string, unknown>,
): ItemProblem | undefined {
  if (
    typeof value.valid_from === "string" &&
    typeof value.valid_until === "string" &&
    compareTimestamps(value.valid_from, value.valid_until) > 0
  ) {
    return { reason: "invalid_validity_interval", field: "valid_until" };
  }
  return undefined;
}

/** @internal */
export function rejectItem(problem: ItemProblem, prefix: string): SpokeReject {
  const field =
    problem.field === undefined
      ? prefix === ""
        ? undefined
        : prefix
      : joinMember(prefix, problem.field);
  const details: Record<string, unknown> = { reason: problem.reason };
  if (field !== undefined) {
    details.field = field;
  }
  return spokeReject(
    SpokeRejectCode.INVALID_INPUT,
    `slot item rejected: ${problem.reason}`,
    details,
  );
}

/**
 * Validates one structured slot item: closed envelope, non-empty `item_key`,
 * provenance-or-origin, the product `extensions` bag shape and, for a
 * `relational` scope, the required non-self `counterparty_entry_id`. Payload
 * content is never read. Pure wire-shape validation only.
 */
export function validateSlotItem(
  value: unknown,
  scope: SlotItemScope,
): SpokeResult<void> {
  const check = checkSlotItemEnvelope(value, scope);
  if (!check.ok) {
    return rejectItem(check.problem, "");
  }
  const interval = checkSlotItemInterval(value as Record<string, unknown>);
  return interval === undefined ? spokeOk() : rejectItem(interval, "");
}

/**
 * Validates every element of one slot array: an empty array is valid and a
 * repeated `item_key` inside the array is refused at the later element.
 */
export function validateSlotItems(
  value: unknown,
  scope: SlotItemScope,
): SpokeResult<void> {
  if (!Array.isArray(value)) {
    return rejectItem({ reason: "invalid_slot_item" }, "");
  }
  const seen = new Set<string>();
  for (let index = 0; index < value.length; index += 1) {
    const check = checkSlotItemEnvelope(value[index], scope);
    if (!check.ok) {
      return rejectItem(check.problem, `[${index}]`);
    }
    const interval = checkSlotItemInterval(
      value[index] as Record<string, unknown>,
    );
    if (interval !== undefined) {
      return rejectItem(interval, `[${index}]`);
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
