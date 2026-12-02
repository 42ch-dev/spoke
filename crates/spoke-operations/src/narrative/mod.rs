//! Narrative Pack identity helpers — pure validators over wire values.

mod slot_item;

pub use slot_item::{
    validate_slot_item, validate_slot_items, KnownMentalSlots, KnownSlotInventory, NarrativeModule,
    NarrativePackId, SlotItemScope,
};
