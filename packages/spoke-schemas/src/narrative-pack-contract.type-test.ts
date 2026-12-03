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

void _provenance;
void _resolvedByReference;
void dyadicV2;
void dyadicMixed;
void sharedV2;
void sharedMixed;
