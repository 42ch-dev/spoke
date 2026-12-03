import type {
  DyadicOpenLoop,
  DyadicSlotItem,
  NarrativeDyadicPack,
  NarrativeSharedPack,
  OpenLoop,
  OpenLoopResolution,
  OpenLoopScopeKind,
  OpenLoopStatus,
  SlotItem,
  SlotItemProvenance,
} from "./index";

// Auxiliary definitions stay unpublished: only the generator's contract list
// may add names to the package root.
// @ts-expect-error CognitionReference1 is an auxiliary definition
import type { CognitionReference1 } from "./index";

// The Dyadic Pack publishes DyadicOpenLoop, not a second canonical OpenLoop.
// @ts-expect-error OpenLoop is not a Dyadic Pack export
import type { OpenLoop as DyadicPackOpenLoop } from "./generated/data/narrative-dyadic-pack";

const status: OpenLoopStatus = "open";
const scopeKind: OpenLoopScopeKind = { ns: "game", id: "quest" };

const legacyItem: SlotItem = { item_key: "legacy_1" };
const openLoop: OpenLoop = {
  item_key: "loop_1",
  status,
  scope_kind: scopeKind,
  statement: "Will the bridge hold?",
};
const referenceResolution: OpenLoopResolution = {
  kind: "principal",
  namespace: "core",
  id: "principal_1",
};
const textResolution: OpenLoopResolution = { text: "The bridge held." };

const dyadicLegacy: DyadicSlotItem = {
  item_key: "legacy_1",
  counterparty_entry_id: "entry_bob",
};
const dyadicOpenLoop: DyadicOpenLoop = {
  item_key: "loop_1",
  counterparty_entry_id: "entry_bob",
  status: "resolved",
  scope_kind: scopeKind,
  statement: "Will the bridge hold?",
  resolution: textResolution,
  closed_at: "2026-12-03T00:00:00Z",
};

const dyadicV2: NarrativeDyadicPack = {
  pack_version: 2,
  "relationship.open_loop": dyadicOpenLoop,
};
const dyadicMixed: NarrativeDyadicPack = {
  pack_version: 2,
  "relationship.open_loop": [dyadicLegacy, dyadicOpenLoop],
};

const sharedV2: NarrativeSharedPack = {
  pack_version: 2,
  "storyworld.open_loop": openLoop,
};
const sharedMixed: NarrativeSharedPack = {
  pack_version: 2,
  "storyworld.open_loop": [legacyItem, openLoop],
};

const _provenance: SlotItemProvenance = {
  references: [{ kind: "principal", namespace: "core", id: "principal_1" }],
};
const _resolvedByReference: OpenLoopResolution = referenceResolution;

// Consumer-side narrowing: these fail to compile if the generated slot or its
// mixed array loses the v2 branch, because the v2 shapes are otherwise
// structurally assignable to the legacy shapes.
type SharedOpenLoopSlot = NonNullable<NarrativeSharedPack["storyworld.open_loop"]>;
type DyadicOpenLoopSlot = NonNullable<NarrativeDyadicPack["relationship.open_loop"]>;
type SharedV2Branch = Extract<SharedOpenLoopSlot, { status: OpenLoopStatus }>;
type DyadicV2Branch = Extract<DyadicOpenLoopSlot, { status: OpenLoopStatus }>;
type SharedArrayItem = Extract<SharedOpenLoopSlot, readonly unknown[]>[number];
type DyadicArrayItem = Extract<DyadicOpenLoopSlot, readonly unknown[]>[number];
type SharedArrayV2Element = Extract<SharedArrayItem, { status: OpenLoopStatus }>;
type DyadicArrayV2Element = Extract<DyadicArrayItem, { status: OpenLoopStatus }>;

const _sharedV2Narrowed: SharedV2Branch = openLoop;
const _dyadicV2Narrowed: DyadicV2Branch = dyadicOpenLoop;
const _sharedArrayV2: SharedArrayItem = openLoop;
const _dyadicArrayV2: DyadicArrayItem = dyadicOpenLoop;
const _sharedArrayV2Narrowed: SharedArrayV2Element = openLoop;
const _dyadicArrayV2Narrowed: DyadicArrayV2Element = dyadicOpenLoop;
const _sharedArrayLegacy: SharedArrayItem = legacyItem;
const _dyadicArrayLegacy: DyadicArrayItem = dyadicLegacy;
const _sharedLegacyBranch: SharedOpenLoopSlot = legacyItem;
const _dyadicLegacyBranch: DyadicOpenLoopSlot = dyadicLegacy;

void _provenance;
void _resolvedByReference;
void _sharedV2Narrowed;
void _dyadicV2Narrowed;
void _sharedArrayV2;
void _dyadicArrayV2;
void _sharedArrayV2Narrowed;
void _dyadicArrayV2Narrowed;
void _sharedArrayLegacy;
void _dyadicArrayLegacy;
void _sharedLegacyBranch;
void _dyadicLegacyBranch;
void dyadicV2;
void dyadicMixed;
void sharedV2;
void sharedMixed;
