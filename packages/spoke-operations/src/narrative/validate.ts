import {
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type SpokeReject,
  type SpokeResult,
} from "../result.js";
import { isSchemaVersion } from "../wire-scalars.js";
import {
  DYADIC_RESERVED_METADATA,
  NARRATIVE_PACK_INVENTORY,
  PARTICIPANT_RESERVED_METADATA,
  SHARED_RESERVED_METADATA,
} from "./packs.js";
import {
  validateOpenLoop,
  validateOpenLoopItems,
} from "./open-loop.js";
import {
  validateSlotItem,
  validateSlotItems,
  type NarrativeModule,
  type NarrativePackId,
  type SlotItemScope,
} from "./slot-item.js";

/**
 * Caller-supplied validation context: the holder, the module namespace and the
 * integer Pack versions the host serves. An empty array means the host does not
 * declare that Pack.
 */
export interface NarrativeValidationContext {
  readonly holder_entry_id: string;
  readonly module: NarrativeModule;
  readonly declared_packs: Record<NarrativePackId, readonly number[]>;
}

/** Reported key partition of one Pack container. */
export interface NarrativeContainerPartition {
  container: string;
  recognized: boolean;
  pack_version?: number;
  known_slots: string[];
  reserved_metadata: string[];
  extension_slots: string[];
}

/** Reported partition of one module value. */
export interface NarrativeModulePartition {
  module: NarrativeModule;
  pack: NarrativePackId;
  containers: NarrativeContainerPartition[];
}

// `as const` keeps each value's literal type so indexing with a narrowed
// module key yields `dyadic | shared` (the known-slot inventory of those
// Packs) rather than the full `NarrativePackId` union.
const MODULE_PACKS = {
  mental: "participant",
  relational: "dyadic",
  shared: "shared",
} as const satisfies Record<NarrativeModule, NarrativePackId>;

const RESERVED_METADATA: Record<NarrativePackId, readonly string[]> = {
  participant: PARTICIPANT_RESERVED_METADATA,
  dyadic: DYADIC_RESERVED_METADATA,
  shared: SHARED_RESERVED_METADATA,
};

/** Settled nine mental-field order (`specs/pack-validation.md` § Result). */
const MENTAL_FIELDS = [
  "identity",
  "beliefs",
  "attention",
  "goals",
  "intentions",
  "emotions",
  "dispositions",
  "norms",
  "constraints",
] as const;

/** Participant reserved open-string metadata members beyond `pack_version`. */
const PARTICIPANT_RESERVED_STRINGS = [
  "psychometric_profile",
  "velocity_tier",
] as const;

/** Context Pack keys in contract order (`specs/pack-validation.md`). */
const DECLARED_PACK_KEYS = ["participant", "dyadic", "shared"] as const;

const MEMBER_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;

/**
 * Served version 2 and later validate the two owning open-loop slots with the
 * OpenLoop record rules; version 1 and every other slot keep M1 behavior.
 */
function usesOpenLoopValidator(
  module: NarrativeModule,
  slot: string,
  version: number,
): boolean {
  return (
    version >= 2 &&
    ((module === "relational" && slot === "relationship.open_loop") ||
      (module === "shared" && slot === "storyworld.open_loop"))
  );
}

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

function joinPath(prefix: string, member: string): string {
  if (prefix === "") {
    return member;
  }
  return member.startsWith("[") ? `${prefix}${member}` : `${prefix}.${member}`;
}

type ContainerEntry = {
  container: string;
  value: Record<string, unknown>;
  known: readonly string[];
};

type LineageItem = {
  item: Record<string, unknown>;
  path: string;
};

/**
 * Validates one narrative module value against the caller's declared Packs.
 *
 * Partitions each container's keys, selects the stored Pack version on a
 * declaring host and validates structured slot items plus their same-slot
 * lineage. Legacy and opted-out containers are preserved without version,
 * reserved-metadata or slot validation. No manifest, router, storage or
 * current-view selection is involved.
 */
export function validateNarrativeModule(
  value: unknown,
  context: NarrativeValidationContext,
): SpokeResult<NarrativeModulePartition> {
  // The frozen context requires all three Pack keys at runtime too: a missing
  // key must not fall through to the empty-array opt-out.
  const missing = DECLARED_PACK_KEYS.find(
    (id) => !Object.prototype.hasOwnProperty.call(context.declared_packs, id),
  );
  if (missing !== undefined) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "Narrative validation context rejected: invalid_declared_packs",
      { reason: "invalid_declared_packs", field: `declared_packs.${missing}` },
    );
  }

  const pack = MODULE_PACKS[context.module];
  const entries: ContainerEntry[] = [];

  if (isPlainObject(value)) {
    if (context.module === "mental") {
      for (const field of MENTAL_FIELDS) {
        const fieldValue = value[field];
        if (isPlainObject(fieldValue)) {
          entries.push({
            container: field,
            value: fieldValue,
            known: NARRATIVE_PACK_INVENTORY.mental[field],
          });
        }
      }
    } else {
      entries.push({
        container: "",
        value,
        known:
          context.module === "relational"
            ? NARRATIVE_PACK_INVENTORY.dyadic
            : NARRATIVE_PACK_INVENTORY.shared,
      });
    }
  }

  const containers: NarrativeContainerPartition[] = [];
  for (const entry of entries) {
    const result = validateContainer(entry, context, pack);
    if (!result.ok) {
      return result;
    }
    containers.push(result.value);
  }

  return spokeOk({ module: context.module, pack, containers });
}

function validateContainer(
  entry: ContainerEntry,
  context: NarrativeValidationContext,
  pack: NarrativePackId,
): SpokeResult<NarrativeContainerPartition> {
  const keys = Object.keys(entry.value).sort();
  const knownSet = new Set(entry.known);
  const reservedSet = new Set(RESERVED_METADATA[pack]);
  const knownSlots = keys.filter((key) => knownSet.has(key));

  if (knownSlots.length === 0) {
    return spokeOk({
      container: entry.container,
      recognized: false,
      known_slots: [],
      reserved_metadata: [],
      extension_slots: [],
    });
  }

  const partition: NarrativeContainerPartition = {
    container: entry.container,
    recognized: true,
    known_slots: knownSlots,
    reserved_metadata: keys.filter((key) => reservedSet.has(key)),
    extension_slots: keys.filter(
      (key) => !knownSet.has(key) && !reservedSet.has(key),
    ),
  };

  const declared = context.declared_packs[pack] ?? [];
  if (declared.length === 0) {
    return spokeOk(partition);
  }

  const containerPath = entry.container;
  const versionField = joinPath(containerPath, "pack_version");
  const storedVersion = entry.value.pack_version;
  if (!isSchemaVersion(storedVersion)) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "Pack container version rejected: invalid_pack_version",
      { reason: "invalid_pack_version", field: versionField, pack },
    );
  }
  if (!declared.includes(storedVersion)) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "Pack container version rejected: unsupported_pack_version",
      {
        reason: "unsupported_pack_version",
        field: versionField,
        pack,
        version: storedVersion,
      },
    );
  }
  partition.pack_version = storedVersion;

  if (pack === "participant") {
    for (const member of PARTICIPANT_RESERVED_STRINGS) {
      const reserved = entry.value[member];
      if (
        reserved !== undefined &&
        (typeof reserved !== "string" || reserved.length === 0)
      ) {
        return spokeReject(
          SpokeRejectCode.INVALID_INPUT,
          "Pack container metadata rejected: invalid_reserved_metadata",
          {
            reason: "invalid_reserved_metadata",
            field: joinPath(containerPath, member),
            pack,
          },
        );
      }
    }
  }

  const groups: Array<{ slot: string; items: LineageItem[] }> = [];
  for (const slot of knownSlots) {
    const slotValue = entry.value[slot];
    if (typeof slotValue === "string") {
      continue;
    }
    const slotPath = joinPath(containerPath, renderMember(slot));
    const scope: SlotItemScope = {
      holder_entry_id: context.holder_entry_id,
      module: context.module,
      slot,
    };
    const openLoop = usesOpenLoopValidator(
      context.module,
      slot,
      storedVersion,
    );
    if (Array.isArray(slotValue)) {
      const result = openLoop
        ? validateOpenLoopItems(slotValue, scope)
        : validateSlotItems(slotValue, scope);
      if (!result.ok) {
        return rejectUnderSlot(result, slotPath);
      }
      groups.push({
        slot,
        items: slotValue.map((item, index) => ({
          item: item as Record<string, unknown>,
          path: `${slotPath}[${index}]`,
        })),
      });
    } else if (isPlainObject(slotValue)) {
      const result = openLoop
        ? validateOpenLoop(slotValue, scope)
        : validateSlotItem(slotValue, scope);
      if (!result.ok) {
        return rejectUnderSlot(result, slotPath);
      }
      groups.push({ slot, items: [{ item: slotValue, path: slotPath }] });
    } else {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        "Pack container slot rejected: invalid_slot_item",
        { reason: "invalid_slot_item", field: slotPath },
      );
    }
  }

  for (const group of groups) {
    const result = validateLineage(group.items);
    if (!result.ok) {
      return result;
    }
  }

  return spokeOk(partition);
}

/**
 * Keeps an item rejection's reason and reason-specific details, reporting its
 * item-relative field under the container path.
 */
function rejectUnderSlot(reject: SpokeReject, slotPath: string): SpokeReject {
  const details = reject.details ?? {};
  const itemField = details.field;
  const field =
    typeof itemField === "string" ? joinPath(slotPath, itemField) : slotPath;
  return spokeReject(
    reject.code,
    reject.message,
    { ...details, field },
  );
}

/**
 * Same-slot lineage: every `supersedes_item_key` names another item of the
 * slot, no item supersedes itself, and no walk returns to an item on its own
 * path. Multiple successors stay valid and nothing selects a current view.
 */
function validateLineage(items: LineageItem[]): SpokeResult<void> {
  const byKey = new Map<string, LineageItem>();
  for (const entry of items) {
    byKey.set(entry.item.item_key as string, entry);
  }

  for (const entry of items) {
    const walked = new Set<LineageItem>();
    let current = entry;
    while (true) {
      if (walked.has(current)) {
        return rejectLineage(entry.path, entry.item.item_key as string);
      }
      walked.add(current);
      const reference = current.item.supersedes_item_key;
      if (reference === undefined) {
        break;
      }
      const predecessor = byKey.get(reference as string);
      if (predecessor === undefined || predecessor === current) {
        return rejectLineage(current.path, reference as string);
      }
      current = predecessor;
    }
  }
  return spokeOk();
}

function rejectLineage(itemPath: string, itemKey: string): SpokeReject {
  return spokeReject(
    SpokeRejectCode.INVALID_INPUT,
    "Pack container lineage rejected: invalid_lineage",
    {
      reason: "invalid_lineage",
      field: joinPath(itemPath, "supersedes_item_key"),
      item_key: itemKey,
    },
  );
}

/** Ordered `[pack, version]` pairs a KnowledgeEntry's containers require. */
export type NarrativePackRequirement = readonly (readonly [
  pack: NarrativePackId,
  version: number,
])[];

/**
 * Derives the requirement a selection payload's `entry` imposes: one
 * `[pack, version]` pair per recognized container whose stored `pack_version`
 * passes the schema-version gate, deduplicated in frozen Pack order with
 * versions ascending. Total: a non-object `entry` or one carrying no
 * recognized container yields an empty requirement.
 */
export function narrativePackRequirement(
  entry: unknown,
): NarrativePackRequirement {
  const modules = isPlainObject(entry) ? entry.modules : undefined;
  if (!isPlainObject(modules)) {
    return [];
  }

  const collected: Record<NarrativePackId, Set<number>> = {
    participant: new Set(),
    dyadic: new Set(),
    shared: new Set(),
  };
  const contribute = (
    container: Record<string, unknown>,
    known: readonly string[],
    pack: NarrativePackId,
  ): void => {
    const version = container.pack_version;
    if (
      Object.keys(container).some((key) => known.includes(key)) &&
      isSchemaVersion(version)
    ) {
      collected[pack].add(version);
    }
  };

  const mental = modules.mental;
  if (isPlainObject(mental)) {
    for (const field of MENTAL_FIELDS) {
      const container = mental[field];
      if (isPlainObject(container)) {
        contribute(container, NARRATIVE_PACK_INVENTORY.mental[field], "participant");
      }
    }
  }
  for (const module of ["relational", "shared"] as const) {
    const container = modules[module];
    if (isPlainObject(container)) {
      const pack = MODULE_PACKS[module];
      contribute(container, NARRATIVE_PACK_INVENTORY[pack], pack);
    }
  }

  const requirement: Array<readonly [NarrativePackId, number]> = [];
  for (const pack of DECLARED_PACK_KEYS) {
    for (const version of [...collected[pack]].sort((a, b) => a - b)) {
      requirement.push([pack, version]);
    }
  }
  return requirement;
}
