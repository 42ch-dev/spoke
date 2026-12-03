//! Narrative Pack identity helpers — pure validators over wire values.

mod manifest_packs;
mod open_loop;
mod packs;
mod slot_item;
mod validate;

pub use manifest_packs::narrative_packs_from_manifest;

pub use open_loop::{
    is_open_loop_status_transition, transition_open_loop_status, validate_open_loop,
    validate_open_loop_items, OpenLoopRecord,
};
pub use packs::{
    DYADIC_PACK_VERSION, DYADIC_RESERVED_METADATA, NARRATIVE_PACK_IDS, NARRATIVE_PACK_INVENTORY,
    PARTICIPANT_PACK_VERSION, PARTICIPANT_RESERVED_METADATA, SHARED_PACK_VERSION,
    SHARED_RESERVED_METADATA,
};
pub use slot_item::{
    validate_slot_item, validate_slot_items, KnownMentalSlots, KnownSlotInventory, NarrativeModule,
    NarrativePackId, SlotItemScope,
};
pub use validate::{
    narrative_pack_requirement, validate_narrative_module, NarrativeContainerPartition,
    NarrativeDeclaredPacks, NarrativeModulePartition, NarrativePackRequirement,
    NarrativeValidationContext,
};
