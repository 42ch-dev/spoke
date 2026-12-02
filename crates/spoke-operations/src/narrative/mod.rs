//! Narrative Pack identity helpers — pure validators over wire values.

mod packs;
mod slot_item;
mod validate;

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
    validate_narrative_module, NarrativeContainerPartition, NarrativeDeclaredPacks,
    NarrativeModulePartition, NarrativeValidationContext,
};
