import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type {
  NarrativeContainerPartition,
  NarrativeValidationContext,
} from "./validate.js";
import {
  narrativePackRequirement,
  validateNarrativeModule,
} from "./validate.js";
import type { NarrativeModule, NarrativePackId } from "./slot-item.js";

type RejectExpect = {
  reason: string;
  field: string | null;
  pack?: NarrativePackId;
  version?: number;
  item_key?: string;
};

type Vector = {
  id: string;
  holder_entry_id: string;
  module: NarrativeModule;
  declared_packs: Record<NarrativePackId, number[]>;
  input: unknown;
  expect:
    | { accept: { containers: NarrativeContainerPartition[] } }
    | { reject: RejectExpect };
};

const MODULE_PACKS: Record<NarrativeModule, NarrativePackId> = {
  mental: "participant",
  relational: "dyadic",
  shared: "shared",
};

const fixture = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/narrative/pack-validation-vectors.json",
    ),
    "utf8",
  ),
) as { vectors: Vector[] };

function contextOf(vector: Vector): NarrativeValidationContext {
  return {
    holder_entry_id: vector.holder_entry_id,
    module: vector.module,
    declared_packs: vector.declared_packs,
  };
}

// The Rust harness compares the complete details map, so an uncontracted key
// must fail here too; `field` is dropped only when the fixture omits it.
function expectedDetails(expected: RejectExpect): Record<string, unknown> {
  const details: Record<string, unknown> = { reason: expected.reason };
  if (expected.field !== null) {
    details.field = expected.field;
  }
  for (const key of ["pack", "version", "item_key"] as const) {
    const value = expected[key];
    if (value !== undefined) {
      details[key] = value;
    }
  }
  return details;
}

describe("validateNarrativeModule", () => {
  it("accepts every accepted vector with its full partition", () => {
    for (const vector of fixture.vectors) {
      if (!("accept" in vector.expect)) {
        continue;
      }
      const result = validateNarrativeModule(vector.input, contextOf(vector));

      expect(result.ok, vector.id).toBe(true);
      if (!result.ok) {
        continue;
      }
      expect(result.value.module, vector.id).toBe(vector.module);
      expect(result.value.pack, vector.id).toBe(MODULE_PACKS[vector.module]);
      expect(result.value.containers, vector.id).toEqual(
        vector.expect.accept.containers,
      );
    }
  });

  it("rejects every rejected vector with the frozen diagnostics", () => {
    for (const vector of fixture.vectors) {
      if (!("reject" in vector.expect)) {
        continue;
      }
      const expected = vector.expect.reject;
      const result = validateNarrativeModule(vector.input, contextOf(vector));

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

  it("treats payload-only differences as the same accept", () => {
    const pair = fixture.vectors.filter(
      (vector) =>
        vector.id === "participant-payload-foreign-reference-a" ||
        vector.id === "participant-payload-foreign-reference-b",
    );
    expect(pair).toHaveLength(2);
    const [first, second] = pair.map((vector) =>
      validateNarrativeModule(vector.input, contextOf(vector)),
    );
    expect(first.ok && second.ok).toBe(true);
    if (first.ok && second.ok) {
      expect(second.value).toEqual(first.value);
    }
  });

  it("rejects a context missing a declared Pack key before opting out", () => {
    const contextWithout = (
      ...missing: NarrativePackId[]
    ): NarrativeValidationContext => {
      const declared: Partial<Record<NarrativePackId, readonly number[]>> = {
        participant: [],
        dyadic: [],
        shared: [],
      };
      for (const id of missing) {
        delete declared[id];
      }
      return {
        holder_entry_id: "kb_tw_bo",
        module: "relational",
        declared_packs: declared,
      } as unknown as NarrativeValidationContext;
    };

    const firstMissing = validateNarrativeModule(
      {},
      contextWithout("participant", "shared"),
    );
    expect(firstMissing.ok).toBe(false);
    if (!firstMissing.ok) {
      expect(firstMissing.code).toBe("INVALID_INPUT");
      expect(firstMissing.details).toStrictEqual({
        reason: "invalid_declared_packs",
        field: "declared_packs.participant",
      });
    }

    const lastMissing = validateNarrativeModule({}, contextWithout("shared"));
    expect(lastMissing.ok).toBe(false);
    if (!lastMissing.ok) {
      expect(lastMissing.code).toBe("INVALID_INPUT");
      expect(lastMissing.details).toStrictEqual({
        reason: "invalid_declared_packs",
        field: "declared_packs.shared",
      });
    }

    // A complete context with empty arrays stays an explicit opt-out.
    expect(validateNarrativeModule({}, contextWithout()).ok).toBe(true);
  });
});

const MODULE_PACK_VECTORS = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/narrative/module-packs-decision-vectors.json",
    ),
    "utf8",
  ),
) as {
  vectors: Array<{
    id: string;
    family: string;
    payload?: { entry?: unknown };
    expect: { requirement?: unknown };
  }>;
};

describe("narrativePackRequirement", () => {
  it("derives every routing vector's requirement from its entry", () => {
    const routing = MODULE_PACK_VECTORS.vectors.filter(
      (vector) => vector.family === "routing",
    );
    expect(routing.length).toBeGreaterThan(0);

    for (const vector of routing) {
      expect(vector.expect.requirement, vector.id).toBeDefined();
      expect(
        narrativePackRequirement(vector.payload?.entry),
        vector.id,
      ).toEqual(vector.expect.requirement);
    }
  });
});
