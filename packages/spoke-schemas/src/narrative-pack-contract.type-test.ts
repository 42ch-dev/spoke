import type { DyadicSlotItem, SlotItemProvenance } from "./index";

// Auxiliary definitions stay unpublished: only the generator's contract list
// may add names to the package root.
// @ts-expect-error SlotItemProvenance1 is an auxiliary definition
import type { SlotItemProvenance1 } from "./index";

const _dyadic: DyadicSlotItem = {
  item_key: "item_1",
  counterparty_entry_id: "entry_bob",
};

const _provenance: SlotItemProvenance = {
  references: [{ kind: "principal", namespace: "core", id: "principal_1" }],
};

void _dyadic;
void _provenance;
