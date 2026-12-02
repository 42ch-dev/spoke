import {
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type SpokeReject,
  type SpokeResult,
} from "../result.js";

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

const NAMESPACE_RE = /^[a-z][a-z0-9_-]*$/;
const MEMBER_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;

const SLOT_ITEM_KEYS: Record<string, true> = {
  item_key: true,
  provenance: true,
  origin: true,
  extensions: true,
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

type Problem = string | null;

type ItemProblem = {
  reason:
    | "missing_item_key"
    | "missing_provenance_or_origin"
    | "invalid_slot_item";
  field?: string;
};

type SlotItemCheck =
  | { ok: true; itemKey: string }
  | { ok: false; problem: ItemProblem };

function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return false;
  }
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

function renderMember(name: string): string {
  return MEMBER_NAME_RE.test(name) ? name : `[${JSON.stringify(name)}]`;
}

function joinMember(prefix: string, problem: Problem | undefined): string {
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

function firstUnknownKey(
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

function checkReference(value: unknown): Problem | undefined {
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
    const problem = checkReference(references[index]);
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

/**
 * Frozen rule order (compass D31): object, item_key, known-member shapes in
 * member-name UTF-16 order, first unknown direct member in UTF-16 order,
 * provenance-or-origin, then the relational counterparty rule.
 */
function checkSlotItem(
  value: unknown,
  scope: SlotItemScope,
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
  const unknown = firstUnknownKey(
    value,
    scope.module === "relational" ? RELATIONAL_SLOT_ITEM_KEYS : SLOT_ITEM_KEYS,
  );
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

function rejectItem(problem: ItemProblem, prefix: string): SpokeReject {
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
  const check = checkSlotItem(value, scope);
  return check.ok ? spokeOk() : rejectItem(check.problem, "");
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
    const check = checkSlotItem(value[index], scope);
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
