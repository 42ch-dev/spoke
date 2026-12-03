import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type { SpokeResult } from "../result.js";
import {
  validateSlotItem,
  validateSlotItems,
  type SlotItemScope,
} from "./slot-item.js";

type RejectExpect = {
  reason: string;
  field: string | null;
  item_key?: string;
};

type SlotItemVector = {
  id: string;
  kind: "item" | "items";
  scope: SlotItemScope;
  input: unknown;
  expect: { accept: true } | { reject: RejectExpect };
};

type DeltaVector = {
  id: string;
  kind: "delta";
  use_inventory: boolean;
  delta: unknown;
  expect: { accept: boolean };
};

const fixture = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/narrative/slot-item-vectors.json",
    ),
    "utf8",
  ),
) as { vectors: (SlotItemVector | DeltaVector)[] };

const itemVectors = fixture.vectors.filter(
  (vector): vector is SlotItemVector => vector.kind !== "delta",
);

function run(vector: SlotItemVector): SpokeResult<void> {
  return vector.kind === "items"
    ? validateSlotItems(vector.input, vector.scope)
    : validateSlotItem(vector.input, vector.scope);
}

// The Rust harness compares the complete details map, so an uncontracted key
// must fail here too; `field` is dropped only when the fixture omits it.
function expectedDetails(expected: RejectExpect): Record<string, unknown> {
  const details: Record<string, unknown> = { reason: expected.reason };
  if (expected.field !== null) {
    details.field = expected.field;
  }
  if (expected.item_key !== undefined) {
    details.item_key = expected.item_key;
  }
  return details;
}

describe("validateSlotItem / validateSlotItems", () => {
  it("accepts every accepted vector", () => {
    for (const vector of itemVectors) {
      if (!("accept" in vector.expect)) {
        continue;
      }
      expect(run(vector), vector.id).toEqual({ ok: true });
    }
  });

  it("rejects every rejected vector with the frozen diagnostics", () => {
    for (const vector of itemVectors) {
      if (!("reject" in vector.expect)) {
        continue;
      }
      const expected = vector.expect.reject;
      const result = run(vector);

      expect(result.ok, vector.id).toBe(false);
      if (result.ok) {
        continue;
      }
      expect(result.code, vector.id).toBe("INVALID_INPUT");
      expect(result.details, vector.id).toStrictEqual(
        expectedDetails(expected),
      );
    }
  });

  // Public validateSlotItem must stay blind to OpenLoop-only members: they are
  // unknown names, never admitted by the seam's empty additional-key list.
  it("keeps OpenLoop-only members unknown to the public validator", () => {
    const scope: SlotItemScope = {
      holder_entry_id: "kb_tw_bo",
      module: "mental",
      slot: "user.goal",
    };
    const base = { item_key: "loop_1", origin: "o" };

    const singleMembers: Array<[string, unknown]> = [
      ["status", "open"],
      ["scope_kind", { ns: "memory", id: "subject_1" }],
      ["statement", "s"],
      ["resolution", { text: "x" }],
      ["closed_at", "2026-03-01T00:00:00Z"],
      ["loop_id", "loop_1"],
    ];
    for (const [member, value] of singleMembers) {
      const result = validateSlotItem({ ...base, [member]: value }, scope);
      expect(result.ok, member).toBe(false);
      if (!result.ok) {
        expect(result.details, member).toStrictEqual({
          reason: "invalid_slot_item",
          field: member,
        });
      }
    }

    const fullOpenLoop = {
      ...base,
      status: "resolved",
      scope_kind: { ns: "memory", id: "subject_1" },
      statement: "s",
      resolution: { text: "x" },
      closed_at: "2026-03-01T00:00:00Z",
    };
    const fullResult = validateSlotItem(fullOpenLoop, scope);
    expect(fullResult.ok).toBe(false);
    if (!fullResult.ok) {
      expect(fullResult.details).toStrictEqual({
        reason: "invalid_slot_item",
        field: "closed_at",
      });
    }
  });

  // JSON vectors cannot carry class instances, so the plain-record boundary
  // for a root value and an extension namespace value is asserted here.
  it("rejects non-plain objects", () => {
    const scope: SlotItemScope = {
      holder_entry_id: "kb_tw_bo",
      module: "mental",
      slot: "user.goal",
    };

    const dateRoot = validateSlotItem(new Date(0), scope);
    expect(dateRoot.ok).toBe(false);
    if (!dateRoot.ok) {
      expect(dateRoot.details?.reason).toBe("invalid_slot_item");
      expect(dateRoot.details?.field).toBeUndefined();
    }

    const dateNamespace = validateSlotItem(
      { item_key: "goal_date", origin: "o", extensions: { toy: new Date(0) } },
      scope,
    );
    expect(dateNamespace.ok).toBe(false);
    if (!dateNamespace.ok) {
      expect(dateNamespace.details?.reason).toBe("invalid_slot_item");
      expect(dateNamespace.details?.field).toBe("extensions.toy");
    }
  });
});
