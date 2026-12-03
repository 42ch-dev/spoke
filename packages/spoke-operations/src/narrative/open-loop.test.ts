import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type { SpokeResult } from "../result.js";
import { validateOpenLoop, validateOpenLoopItems } from "./open-loop.js";
import type { SlotItemScope } from "./slot-item.js";

type RejectExpect = {
  reason: string;
  field: string | null;
  item_key?: string;
};

type OpenLoopVector = {
  id: string;
  kind: "item" | "items";
  scope: SlotItemScope;
  input: unknown;
  expect: { accept: true } | { reject: RejectExpect };
};

const fixture = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/narrative/open-loop-vectors.json",
    ),
    "utf8",
  ),
) as { vectors: OpenLoopVector[] };

function run(vector: OpenLoopVector): SpokeResult<void> {
  return vector.kind === "items"
    ? validateOpenLoopItems(vector.input, vector.scope)
    : validateOpenLoop(vector.input, vector.scope);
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

describe("validateOpenLoop / validateOpenLoopItems", () => {
  it("accepts every accepted vector", () => {
    for (const vector of fixture.vectors) {
      if (!("accept" in vector.expect)) {
        continue;
      }
      expect(run(vector), vector.id).toEqual({ ok: true });
    }
  });

  it("rejects every rejected vector with the frozen diagnostics", () => {
    for (const vector of fixture.vectors) {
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

  // JSON vectors cannot carry class instances, so the plain-record boundary
  // for the root and for `scope_kind` is asserted here.
  it("rejects non-plain objects", () => {
    const scope: SlotItemScope = {
      holder_entry_id: "kb_grp",
      module: "shared",
      slot: "storyworld.open_loop",
    };

    const dateRoot = validateOpenLoop(new Date(0), scope);
    expect(dateRoot.ok).toBe(false);
    if (!dateRoot.ok) {
      expect(dateRoot.details?.reason).toBe("invalid_slot_item");
      expect(dateRoot.details?.field).toBeUndefined();
    }

    const dateScope = validateOpenLoop(
      {
        item_key: "loop_date",
        origin: "o",
        status: "open",
        scope_kind: new Date(0),
        statement: "s",
      },
      scope,
    );
    expect(dateScope.ok).toBe(false);
    if (!dateScope.ok) {
      expect(dateScope.details?.reason).toBe("invalid_slot_item");
      expect(dateScope.details?.field).toBe("scope_kind");
    }
  });
});
