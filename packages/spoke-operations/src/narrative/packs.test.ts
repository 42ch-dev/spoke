import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import {
  DYADIC_PACK_VERSION,
  DYADIC_RESERVED_METADATA,
  NARRATIVE_PACK_IDS,
  NARRATIVE_PACK_INVENTORY,
  PARTICIPANT_PACK_VERSION,
  PARTICIPANT_RESERVED_METADATA,
  SHARED_PACK_VERSION,
  SHARED_RESERVED_METADATA,
} from "./packs.js";

type JsonObject = Record<string, unknown>;

type InventoryFixture = {
  schema_dir: string;
  packs: {
    participant: {
      schema: string;
      version: number;
      reserved_metadata: string[];
      mental_slots: Record<string, string[]>;
      slot_count: number;
    };
    dyadic: {
      schema: string;
      version: number;
      reserved_metadata: string[];
      slots: string[];
      slot_count: number;
      item_definition: [string, string];
    };
    shared: {
      schema: string;
      version: number;
      reserved_metadata: string[];
      slots: string[];
      slot_count: number;
    };
  };
  envelope: { slot_item_schema: string; extra_member: string };
};

const REPO_ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "../../../..");

function readJson(...segments: string[]): JsonObject {
  return JSON.parse(
    readFileSync(join(REPO_ROOT, ...segments), "utf8"),
  ) as JsonObject;
}

const fixture = readJson(
  "fixtures/narrative/pack-inventory-cases.json",
) as unknown as InventoryFixture;

function schema(fixtureSchema: string): JsonObject {
  return readJson(fixture.schema_dir, fixtureSchema);
}

function schemaSlotKeys(
  packSchema: JsonObject,
  reserved: readonly string[],
): string[] {
  const properties = packSchema.properties as Record<string, unknown>;
  const reservedSet = new Set(reserved);
  return Object.keys(properties)
    .filter((key) => !reservedSet.has(key))
    .sort();
}

function inventorySlots(): string[] {
  return [
    ...Object.values(NARRATIVE_PACK_INVENTORY.mental).flat(),
    ...NARRATIVE_PACK_INVENTORY.dyadic,
    ...NARRATIVE_PACK_INVENTORY.shared,
  ].sort();
}

/** The wire alternatives every known slot must offer, in order. */
function expectedSlotEnvelopes(envelopeRef: string): JsonObject[] {
  return [
    { type: "string" },
    { $ref: envelopeRef },
    { type: "array", items: { $ref: envelopeRef } },
  ];
}

describe("narrative pack constants", () => {
  it("matches the frozen ids and versions", () => {
    expect(NARRATIVE_PACK_IDS).toEqual(["participant", "dyadic", "shared"]);
    expect(PARTICIPANT_PACK_VERSION).toBe(fixture.packs.participant.version);
    expect(DYADIC_PACK_VERSION).toBe(fixture.packs.dyadic.version);
    expect(SHARED_PACK_VERSION).toBe(fixture.packs.shared.version);
  });

  it("exposes the reserved metadata sets", () => {
    expect(PARTICIPANT_RESERVED_METADATA).toEqual(
      fixture.packs.participant.reserved_metadata,
    );
    expect(DYADIC_RESERVED_METADATA).toEqual(
      fixture.packs.dyadic.reserved_metadata,
    );
    expect(SHARED_RESERVED_METADATA).toEqual(
      fixture.packs.shared.reserved_metadata,
    );
  });

  it("holds exactly the 25/10/5 known slots", () => {
    const participant = Object.values(NARRATIVE_PACK_INVENTORY.mental).flat();
    expect(participant).toHaveLength(25);
    expect(NARRATIVE_PACK_INVENTORY.dyadic).toHaveLength(10);
    expect(NARRATIVE_PACK_INVENTORY.shared).toHaveLength(5);
    expect(NARRATIVE_PACK_INVENTORY.mental).toEqual(
      fixture.packs.participant.mental_slots,
    );
    expect(NARRATIVE_PACK_INVENTORY.dyadic).toEqual(fixture.packs.dyadic.slots);
    expect(NARRATIVE_PACK_INVENTORY.shared).toEqual(fixture.packs.shared.slots);
  });

  it("sorts every inventory array in UTF-16 code-unit order", () => {
    const arrays = [
      ...Object.values(NARRATIVE_PACK_INVENTORY.mental),
      NARRATIVE_PACK_INVENTORY.dyadic,
      NARRATIVE_PACK_INVENTORY.shared,
      PARTICIPANT_RESERVED_METADATA,
      DYADIC_RESERVED_METADATA,
      SHARED_RESERVED_METADATA,
    ];
    for (const values of arrays) {
      expect(values).toEqual([...values].sort());
    }
  });

  it("freezes the root, mental object and every slot array", () => {
    expect(Object.isFrozen(NARRATIVE_PACK_INVENTORY)).toBe(true);
    expect(Object.isFrozen(NARRATIVE_PACK_INVENTORY.mental)).toBe(true);
    for (const slots of Object.values(NARRATIVE_PACK_INVENTORY.mental)) {
      expect(Object.isFrozen(slots)).toBe(true);
    }
    expect(Object.isFrozen(NARRATIVE_PACK_INVENTORY.dyadic)).toBe(true);
    expect(Object.isFrozen(NARRATIVE_PACK_INVENTORY.shared)).toBe(true);
  });
});

describe("pack schema / inventory parity", () => {
  it("pins the Participant schema to the 25 inventory slots", () => {
    const expected = Object.values(fixture.packs.participant.mental_slots)
      .flat()
      .sort();
    const actual = schemaSlotKeys(
      schema(fixture.packs.participant.schema),
      fixture.packs.participant.reserved_metadata,
    );

    expect(actual).toHaveLength(fixture.packs.participant.slot_count);
    expect(actual).toEqual(expected);
  });

  it("pins the Dyadic schema to the 10 inventory slots", () => {
    const actual = schemaSlotKeys(
      schema(fixture.packs.dyadic.schema),
      fixture.packs.dyadic.reserved_metadata,
    );

    expect(actual).toHaveLength(fixture.packs.dyadic.slot_count);
    expect(actual).toEqual(fixture.packs.dyadic.slots);
  });

  it("pins the Shared schema to the 5 inventory slots", () => {
    const actual = schemaSlotKeys(
      schema(fixture.packs.shared.schema),
      fixture.packs.shared.reserved_metadata,
    );

    expect(actual).toHaveLength(fixture.packs.shared.slot_count);
    expect(actual).toEqual(fixture.packs.shared.slots);
  });

  it("keeps the whole inventory free of duplicates", () => {
    const slots = inventorySlots();
    expect(new Set(slots).size).toBe(slots.length);
  });
});

describe("pack slot envelope refs", () => {
  const slotItem = readJson(
    fixture.schema_dir,
    fixture.envelope.slot_item_schema,
  );
  const slotItemRef = slotItem.$id as string;
  const dyadicRef = `#/${fixture.packs.dyadic.item_definition.join("/")}`;

  function expectEnvelopes(
    packSchema: JsonObject,
    slots: readonly string[],
    envelopeRef: string,
  ): void {
    const properties = packSchema.properties as Record<string, JsonObject>;
    const expected = expectedSlotEnvelopes(envelopeRef);
    for (const slot of slots) {
      expect(properties[slot]?.anyOf, slot).toEqual(expected);
    }
  }

  it("points every Participant slot at the absolute SlotItem envelope", () => {
    expectEnvelopes(
      schema(fixture.packs.participant.schema),
      Object.values(fixture.packs.participant.mental_slots).flat(),
      slotItemRef,
    );
  });

  it("points every Dyadic slot at DyadicSlotItem", () => {
    expectEnvelopes(
      schema(fixture.packs.dyadic.schema),
      fixture.packs.dyadic.slots,
      dyadicRef,
    );
  });

  it("points every Shared slot at the absolute SlotItem envelope", () => {
    expectEnvelopes(
      schema(fixture.packs.shared.schema),
      fixture.packs.shared.slots,
      slotItemRef,
    );
  });
});

describe("DyadicSlotItem / SlotItem envelope parity", () => {
  const slotItem = readJson(
    fixture.schema_dir,
    fixture.envelope.slot_item_schema,
  ) as JsonObject;
  const dyadic = schema(fixture.packs.dyadic.schema) as JsonObject;
  const [definitionSection, definitionName] = fixture.packs.dyadic.item_definition;
  const dyadicItem = (
    (dyadic[definitionSection] as Record<string, JsonObject>)[definitionName]
  ) as JsonObject;

  const slotItemProperties = slotItem.properties as Record<string, unknown>;
  const dyadicItemProperties = dyadicItem.properties as Record<string, unknown>;
  const extra = fixture.envelope.extra_member;

  it("has exactly SlotItem's members plus counterparty_entry_id", () => {
    expect(Object.keys(dyadicItemProperties).sort()).toEqual(
      [...Object.keys(slotItemProperties), extra].sort(),
    );
  });

  it("deep-equals every member shape", () => {
    for (const [member, subschema] of Object.entries(slotItemProperties)) {
      expect(dyadicItemProperties[member], member).toEqual(subschema);
    }
  });

  it("requires exactly counterparty_entry_id beyond SlotItem", () => {
    const slotItemRequired = new Set(slotItem.required as string[]);
    const extraRequired = (dyadicItem.required as string[]).filter(
      (member) => !slotItemRequired.has(member),
    );

    expect(extraRequired).toEqual([extra]);
    expect(dyadicItem.required).toEqual([
      ...(slotItem.required as string[]),
      extra,
    ]);
  });

  it("keeps both envelopes closed", () => {
    expect(slotItem.additionalProperties).toBe(false);
    expect(dyadicItem.additionalProperties).toBe(false);
  });

  it("requires a non-empty counterparty_entry_id string", () => {
    const extraSchema = dyadicItemProperties[extra] as JsonObject;

    expect(extraSchema.type).toBe("string");
    expect(extraSchema.minLength).toBe(1);
  });
});
