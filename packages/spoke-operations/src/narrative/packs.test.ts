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

type OpenLoopFixture = {
  slot: string;
  definition_schema: string;
  definition_path: [string, string];
};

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
      open_loop: OpenLoopFixture;
    };
    shared: {
      schema: string;
      version: number;
      reserved_metadata: string[];
      slots: string[];
      slot_count: number;
      open_loop: OpenLoopFixture;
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

/** The wire alternatives every known slot must offer, in order. An open-loop
 * slot adds its v2 record and one mixed legacy/v2 array branch. */
function expectedSlotEnvelopes(
  envelopeRef: string,
  openLoopRef?: string,
): JsonObject[] {
  if (openLoopRef === undefined) {
    return [
      { type: "string" },
      { $ref: envelopeRef },
      { type: "array", items: { $ref: envelopeRef } },
    ];
  }
  return [
    { type: "string" },
    { $ref: envelopeRef },
    { $ref: openLoopRef },
    {
      type: "array",
      items: { anyOf: [{ $ref: envelopeRef }, { $ref: openLoopRef }] },
    },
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

  it("freezes the exported pack ids and reserved-metadata arrays", () => {
    const exported = [
      NARRATIVE_PACK_IDS,
      PARTICIPANT_RESERVED_METADATA,
      DYADIC_RESERVED_METADATA,
      SHARED_RESERVED_METADATA,
    ];
    for (const values of exported) {
      expect(Object.isFrozen(values)).toBe(true);
      expect(() => (values as unknown as string[]).push("mutated")).toThrow(
        TypeError,
      );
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

function openLoopRef(
  slotItemRef: string,
  openLoop: OpenLoopFixture,
): string {
  const path = openLoop.definition_path.join("/");
  return openLoop.definition_schema === fixture.envelope.slot_item_schema
    ? `${slotItemRef}#/${path}`
    : `#/${path}`;
}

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
    openLoop?: { slot: string; ref: string },
  ): void {
    const properties = packSchema.properties as Record<string, JsonObject>;
    for (const slot of slots) {
      const expected = expectedSlotEnvelopes(
        envelopeRef,
        slot === openLoop?.slot ? openLoop.ref : undefined,
      );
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

  it("points every Dyadic slot at DyadicSlotItem, open_loop at DyadicOpenLoop", () => {
    expectEnvelopes(
      schema(fixture.packs.dyadic.schema),
      fixture.packs.dyadic.slots,
      dyadicRef,
      {
        slot: fixture.packs.dyadic.open_loop.slot,
        ref: openLoopRef(slotItemRef, fixture.packs.dyadic.open_loop),
      },
    );
  });

  it("points every Shared slot at SlotItem, open_loop at OpenLoop", () => {
    expectEnvelopes(
      schema(fixture.packs.shared.schema),
      fixture.packs.shared.slots,
      slotItemRef,
      {
        slot: fixture.packs.shared.open_loop.slot,
        ref: openLoopRef(slotItemRef, fixture.packs.shared.open_loop),
      },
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

describe("OpenLoop / DyadicOpenLoop schema parity", () => {
  const slotItem = readJson(
    fixture.schema_dir,
    fixture.envelope.slot_item_schema,
  ) as JsonObject;
  const dyadic = schema(fixture.packs.dyadic.schema) as JsonObject;
  const slotItemDefinitions = slotItem.definitions as Record<string, JsonObject>;
  const dyadicDefinitions = dyadic.definitions as Record<string, JsonObject>;

  const openLoop = slotItemDefinitions.OpenLoop;
  const dyadicOpenLoop = dyadicDefinitions.DyadicOpenLoop;
  const slotItemProperties = slotItem.properties as Record<string, JsonObject>;
  const openLoopProperties = openLoop.properties as Record<string, JsonObject>;
  const dyadicOpenLoopProperties = dyadicOpenLoop.properties as Record<
    string,
    JsonObject
  >;
  const extra = fixture.envelope.extra_member;
  const lifecycleMembers = [
    "status",
    "scope_kind",
    "statement",
    "resolution",
    "closed_at",
  ];

  it("copies the SlotItem envelope and adds the five lifecycle members", () => {
    expect([...Object.keys(openLoopProperties)].sort()).toEqual(
      [...Object.keys(slotItemProperties), ...lifecycleMembers].sort(),
    );
    for (const [member, subschema] of Object.entries(slotItemProperties)) {
      expect(openLoopProperties[member], member).toEqual(subschema);
    }
  });

  it("keeps OpenLoop closed and required members exact", () => {
    expect(openLoop.additionalProperties).toBe(false);
    expect(openLoop.allOf).toBeUndefined();
    expect([...(openLoop.required as string[])].sort()).toEqual([
      "item_key",
      "scope_kind",
      "statement",
      "status",
    ]);
  });

  it("copies OpenLoop and adds the Dyadic-only counterparty member", () => {
    expect([...Object.keys(dyadicOpenLoopProperties)].sort()).toEqual(
      [...Object.keys(openLoopProperties), extra].sort(),
    );
    for (const [member, subschema] of Object.entries(openLoopProperties)) {
      expect(dyadicOpenLoopProperties[member], member).toEqual(subschema);
    }
    expect(openLoopProperties[extra]).toBeUndefined();
    expect(dyadicOpenLoopProperties[extra]).toEqual(
      (dyadicDefinitions.DyadicSlotItem.properties as JsonObject)[extra],
    );
  });

  it("requires counterparty_entry_id only on DyadicOpenLoop", () => {
    expect([...(dyadicOpenLoop.required as string[])].sort()).toEqual(
      ["item_key", extra, "scope_kind", "statement", "status"].sort(),
    );
    expect(dyadicOpenLoop.additionalProperties).toBe(false);
    expect(dyadicOpenLoop.allOf).toBeUndefined();
  });

  it("copies the Memory Subject.kind shape into OpenLoopScopeKind", () => {
    const subject = readJson(
      fixture.schema_dir,
      "subject.schema.json",
    ) as JsonObject;
    const subjectKind = subject.properties.kind as JsonObject;
    const scopeKind = slotItemDefinitions.OpenLoopScopeKind;
    const scopeKindProperties = scopeKind.properties as Record<string, JsonObject>;

    expect(scopeKind.type).toBe(subjectKind.type);
    expect(scopeKind.additionalProperties).toBe(subjectKind.additionalProperties);
    expect([...(scopeKind.required as string[])].sort()).toEqual(
      [...(subjectKind.required as string[])].sort(),
    );
    expect(Object.keys(scopeKindProperties).sort()).toEqual(
      Object.keys(subjectKind.properties as JsonObject).sort(),
    );
    expect(scopeKindProperties.ns).toEqual(
      (subjectKind.properties as Record<string, JsonObject>).ns,
    );
    expect(scopeKindProperties.id).toEqual(
      (subjectKind.properties as Record<string, JsonObject>).id,
    );
  });

  it("pins the resolution union to CognitionReference or inline text", () => {
    const resolution = slotItemDefinitions.OpenLoopResolution as JsonObject;
    const [reference, inline] = resolution.anyOf as JsonObject[];
    const cognitionRef = (slotItem.$id as string).replace(
      /narrative-slot-item\.schema\.json$/,
      "cognition.schema.json",
    );
    expect(reference).toEqual({
      $ref: `${cognitionRef}#/definitions/CognitionReference`,
    });
    expect(inline.type).toBe("object");
    expect(inline.additionalProperties).toBe(false);
    expect([...(inline.required as string[])].sort()).toEqual(["text"]);
    const inlineProperties = inline.properties as Record<string, JsonObject>;
    expect(Object.keys(inlineProperties)).toEqual(["text"]);
    expect(inlineProperties.text.type).toBe("string");
    expect(openLoopProperties.resolution).toEqual({
      $ref: `${slotItem.$id as string}#/definitions/OpenLoopResolution`,
    });
  });
});
