import type { KnownSlotInventory, NarrativePackId } from "./slot-item.js";

/**
 * Pack ids in frozen order (`.agents/specs/domain-profiles/narrative-pack-reference-bundle.md` § Runtime inventory).
 */
export const NARRATIVE_PACK_IDS: readonly NarrativePackId[] = Object.freeze([
  "participant",
  "dyadic",
  "shared",
]);

/** Independently versioned Pack wire versions. */
export const PARTICIPANT_PACK_VERSION = 1;
export const DYADIC_PACK_VERSION = 2;
export const SHARED_PACK_VERSION = 2;

/** Reserved container metadata keys, sorted in UTF-16 code-unit order. */
export const PARTICIPANT_RESERVED_METADATA: readonly string[] = Object.freeze([
  "pack_version",
  "psychometric_profile",
  "velocity_tier",
]);

export const DYADIC_RESERVED_METADATA: readonly string[] = Object.freeze([
  "pack_version",
]);

export const SHARED_RESERVED_METADATA: readonly string[] = Object.freeze([
  "pack_version",
]);

/**
 * Freezes the inventory at every level. `readonly` only constrains the
 * TypeScript view; a JavaScript consumer could otherwise rewrite the shipped
 * default and change later omitted-inventory validation.
 */
function freezeInventory(inventory: KnownSlotInventory): KnownSlotInventory {
  for (const slots of Object.values(inventory.mental)) {
    Object.freeze(slots);
  }
  Object.freeze(inventory.mental);
  Object.freeze(inventory.dyadic);
  Object.freeze(inventory.shared);
  return Object.freeze(inventory);
}

/**
 * Shipped known-slot inventory: 25 Participant slots across the nine mental
 * fields plus 10 Dyadic and 5 Shared slots. Arrays are sorted in UTF-16
 * code-unit order (`.agents/specs/domain-profiles/narrative-pack-reference-bundle.md` § Runtime inventory).
 */
export const NARRATIVE_PACK_INVENTORY: KnownSlotInventory = freezeInventory({
  mental: {
    identity: ["avatar.identity", "role.identity", "user.self.view"],
    beliefs: [
      "user.history.significant",
      "user.psychology.pattern",
      "user.reality.context",
    ],
    attention: ["role.life_pattern", "user.preference.experience_focus"],
    goals: ["avatar.goal", "role.goal", "user.goal"],
    intentions: [
      "role.affection_style",
      "role.expression_style",
      "user.preference.interaction",
      "user.support.pattern",
    ],
    emotions: ["role.inner_landscape", "user.preference.tension"],
    dispositions: [
      "role.competence",
      "user.preference.life",
      "user.preference.relationship",
      "user.preference.story",
    ],
    norms: ["role.values_principles"],
    constraints: ["avatar.capability", "role.background", "role.social_network"],
  },
  dyadic: [
    "relationship.emotional_residue",
    "relationship.framework",
    "relationship.gift",
    "relationship.milestone",
    "relationship.open_loop",
    "relationship.position",
    "relationship.significant_contribution",
    "relationship.stage",
    "relationship.state",
    "relationship.turning_point",
  ],
  shared: [
    "collective.relationship",
    "memory.emotional_event",
    "storyworld.history",
    "storyworld.open_loop",
    "storyworld.state",
  ],
});
