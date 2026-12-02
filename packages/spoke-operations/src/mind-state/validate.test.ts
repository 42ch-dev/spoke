import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import type { MindState } from "@42ch/spoke-schemas";
import { describe, expect, it } from "vitest";

import { NARRATIVE_PACK_INVENTORY } from "../narrative/packs.js";
import type { KnownSlotInventory } from "../narrative/slot-item.js";
import { validateMindState } from "./validate.js";

const timestampParityCases = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/timestamp-parity-cases.json",
    ),
    "utf8",
  ),
) as { accept: string[]; reject: string[] };

const mentalFieldCases = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/mental-field-cases.json",
    ),
    "utf8",
  ),
) as { accept: string[]; reject: string[] };

const narrativeVectors = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/narrative/slot-item-vectors.json",
    ),
    "utf8",
  ),
) as {
  vectors: {
    id: string;
    kind: string;
    inventory?: "empty" | KnownSlotInventory;
    delta?: unknown;
    expect: { accept: boolean };
  }[];
};

const deltaVectors = narrativeVectors.vectors.filter(
  (vector) => vector.kind === "delta",
);

const EMPTY_INVENTORY: KnownSlotInventory = {
  mental: {
    identity: [],
    beliefs: [],
    attention: [],
    goals: [],
    intentions: [],
    emotions: [],
    dispositions: [],
    norms: [],
    constraints: [],
  },
  dyadic: [],
  shared: [],
};

function vectorInventory(
  vector: (typeof deltaVectors)[number],
): KnownSlotInventory | undefined {
  if (vector.inventory === "empty") {
    return EMPTY_INVENTORY;
  }
  return vector.inventory;
}

const validState: MindState = {
  schema_version: 1,
  mind_state_id: "mind_tw_bo_pre_transfer",
  holder_entry_id: "kb_tw_bo",
  canonical_name: "Bo before the hidden transfer",
  occurred_at: "2026-07-23T09:00:00Z",
  sort_key: "fb-001",
  snapshot: {
    beliefs: { ref: "kb_tw_bo", count: 2 },
    attention: { target: "kb_tw_room", modality: "visual" },
    emotions: [{ emotion: "calm", intensity: 0.4 }],
  },
  deltas: [],
  created_at: "2026-07-23T09:00:00Z",
  updated_at: "2026-07-23T09:00:00Z",
  extensions: {
    toy: {
      story: "false-belief-box-basket",
      phase: "pre-transfer",
    },
  },
};

describe("validateMindState", () => {
  it("accepts a valid MindState record", () => {
    expect(validateMindState(validState)).toBe(true);
  });

  it("enforces the SchemaVersion ceiling", () => {
    expect(validateMindState({ ...validState, schema_version: 2 ** 53 - 1 })).toBe(
      true,
    );
    expect(validateMindState({ ...validState, schema_version: 2 ** 53 })).toBe(
      false,
    );
  });

  it("accepts a minimal required-only record", () => {
    expect(
      validateMindState({
        schema_version: 1,
        mind_state_id: "mind_tw_min",
        holder_entry_id: "kb_tw_bo",
        extensions: {},
      }),
    ).toBe(true);
  });

  it("rejects missing holder_entry_id", () => {
    const { holder_entry_id: _removed, ...rest } = validState;

    expect(validateMindState(rest)).toBe(false);
  });

  it("rejects missing mind_state_id", () => {
    const { mind_state_id: _removed, ...rest } = validState;

    expect(validateMindState(rest)).toBe(false);
  });

  it("rejects empty holder_entry_id", () => {
    expect(validateMindState({ ...validState, holder_entry_id: "  " })).toBe(
      false,
    );
  });

  it("rejects extra properties (closed envelope)", () => {
    expect(validateMindState({ ...validState, mind_engine: {} })).toBe(false);
    expect(validateMindState({ ...validState, constructor: {} })).toBe(false);
  });

  it("rejects a MindDelta without path", () => {
    expect(
      validateMindState({
        ...validState,
        deltas: [{ previous: 1, next: 2 }],
      }),
    ).toBe(false);
  });

  it("accepts a MindDelta with path only", () => {
    expect(
      validateMindState({
        ...validState,
        deltas: [{ path: "/modules/mental/beliefs" }],
      }),
    ).toBe(true);
  });

  it("rejects a non-array deltas value", () => {
    expect(
      validateMindState({ ...validState, deltas: { path: "/modules/mental/beliefs" } }),
    ).toBe(false);
  });

  it("rejects a non-object snapshot", () => {
    expect(validateMindState({ ...validState, snapshot: [] })).toBe(false);
  });

  it("rejects a non-object extensions value", () => {
    expect(validateMindState({ ...validState, extensions: [] })).toBe(false);
  });

  it("rejects an invalid occurred_at", () => {
    expect(
      validateMindState({ ...validState, occurred_at: "not-a-timestamp" }),
    ).toBe(false);
  });

  it("accepts every timestamp in the shared TS/Rust parity fixture", () => {
    for (const timestamp of timestampParityCases.accept) {
      expect(
        validateMindState({ ...validState, occurred_at: timestamp }),
        `expected ${JSON.stringify(timestamp)} to be accepted`,
      ).toBe(true);
    }
  });

  it("rejects every timestamp in the shared TS/Rust parity fixture", () => {
    for (const timestamp of timestampParityCases.reject) {
      expect(
        validateMindState({ ...validState, occurred_at: timestamp }),
        `expected ${JSON.stringify(timestamp)} to be rejected`,
      ).toBe(false);
    }
  });

  it("accepts every mental-field path in the shared fixture", () => {
    for (const path of mentalFieldCases.accept) {
      expect(
        validateMindState({ ...validState, deltas: [{ path }] }),
        `expected ${JSON.stringify(path)} to be accepted`,
      ).toBe(true);
    }
  });

  it("rejects every non-vocabulary mental-field path in the shared fixture", () => {
    for (const path of mentalFieldCases.reject) {
      expect(
        validateMindState({ ...validState, deltas: [{ path }] }),
        `expected ${JSON.stringify(path)} to be rejected`,
      ).toBe(false);
    }
  });

  it("rejects a non-integer schema_version", () => {
    expect(validateMindState({ ...validState, schema_version: 0 })).toBe(false);
  });

  it("rejects null and non-object state", () => {
    expect(validateMindState(null)).toBe(false);
    expect(validateMindState([])).toBe(false);
    expect(validateMindState("mind")).toBe(false);
  });
});

describe("validateMindState narrative item_key rule", () => {
  it("defaults to the shipped inventory when none is supplied", () => {
    const delta = {
      path: "/modules/mental/goals/user.goal",
      next: { item_key: "goal_1", origin: "o" },
    };

    expect(validateMindState({ ...validState, deltas: [delta] })).toBe(false);
    expect(
      validateMindState({ ...validState, deltas: [{ ...delta, item_key: "goal_1" }] }),
    ).toBe(true);
    expect(
      validateMindState({ ...validState, deltas: [delta] }, EMPTY_INVENTORY),
    ).toBe(true);
  });

  it("cannot be mutated through the exported inventory", () => {
    type MutableInventory = {
      mental: Record<string, string[]>;
      dyadic: string[];
      shared: string[];
    };
    const leaked = NARRATIVE_PACK_INVENTORY as unknown as MutableInventory;

    expect(() => {
      leaked.mental.goals = [];
    }).toThrow(TypeError);
    expect(() => {
      leaked.mental.goals.push("user.extra");
    }).toThrow(TypeError);
    expect(() => {
      leaked.dyadic.push("relationship.extra");
    }).toThrow(TypeError);

    const delta = {
      path: "/modules/mental/goals/user.goal",
      next: { item_key: "goal_1", origin: "o" },
    };
    expect(validateMindState({ ...validState, deltas: [delta] })).toBe(false);
  });

  it("ignores a colliding mental.records entry for a cognition path", () => {
    const inventory = {
      ...EMPTY_INVENTORY,
      mental: { ...EMPTY_INVENTORY.mental, records: ["rec_1"] },
    } as unknown as KnownSlotInventory;
    const delta = {
      path: "/modules/cognition/records/rec_1",
      next: { record_id: "rec_1" },
    };

    expect(
      validateMindState({ ...validState, deltas: [delta] }, inventory),
    ).toBe(true);
  });

  it("accepts every accepted delta in the shared narrative vectors", () => {
    for (const vector of deltaVectors) {
      if (!vector.expect.accept) {
        continue;
      }
      expect(
        validateMindState(
          { ...validState, deltas: [vector.delta] },
          vectorInventory(vector),
        ),
        vector.id,
      ).toBe(true);
    }
  });

  it("rejects every rejected delta in the shared narrative vectors", () => {
    for (const vector of deltaVectors) {
      if (vector.expect.accept) {
        continue;
      }
      expect(
        validateMindState(
          { ...validState, deltas: [vector.delta] },
          vectorInventory(vector),
        ),
        vector.id,
      ).toBe(false);
    }
  });
});
