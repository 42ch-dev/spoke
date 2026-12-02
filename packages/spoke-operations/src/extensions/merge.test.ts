import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import type { ModuleMap } from "@42ch/spoke-schemas";
import { describe, expect, it } from "vitest";

import {
  mergeExtensionMaps,
  preserveExtensionMaps,
  mergeModuleMaps,
  preserveModuleMaps,
} from "./merge.js";

describe("mergeExtensionMaps", () => {
  it("preserves unknown namespaces from both inputs", () => {
    const base = {
      nexus: { world_id: "w1" },
      creader: { book_id: "b1" },
    };
    const overlay = {
      nexus: { editor: "v2" },
    };

    const result = mergeExtensionMaps(base, overlay);

    expect(result.nexus).toEqual({ world_id: "w1", editor: "v2" });
    expect(result.creader).toEqual({ book_id: "b1" });
  });

  it("lets overlay win on scalar conflicts", () => {
    const base = { nexus: { mode: "draft", keep: true } };
    const overlay = { nexus: { mode: "published" } };

    const result = mergeExtensionMaps(base, overlay);

    expect(result.nexus).toEqual({ mode: "published", keep: true });
  });

  it("keeps empty namespace objects", () => {
    const base = { nexus: {} };
    const overlay = { creader: { flag: true } };

    const result = mergeExtensionMaps(base, overlay);

    expect(result.nexus).toEqual({});
    expect(result.creader).toEqual({ flag: true });
  });

  it("does not mutate inputs", () => {
    const base = { nexus: { a: 1 } };
    const overlay = { nexus: { b: 2 } };
    const baseCopy = structuredClone(base);
    const overlayCopy = structuredClone(overlay);

    mergeExtensionMaps(base, overlay);

    expect(base).toEqual(baseCopy);
    expect(overlay).toEqual(overlayCopy);
  });

  it("does not alias nested objects from inputs", () => {
    const base = { nexus: { nested: { count: 1 } } };
    const overlay = { nexus: { tags: ["draft"] } };

    const result = mergeExtensionMaps(base, overlay);

    result.nexus.nested.count = 99;
    (result.nexus.tags as string[]).push("published");

    expect(base.nexus.nested.count).toBe(1);
    expect(base.nexus).not.toHaveProperty("tags");
    expect(overlay.nexus.tags).toEqual(["draft"]);
  });
});

describe("preserveExtensionMaps", () => {
  it("retains unknown keys from source while target wins known keys", () => {
    const source = {
      nexus: { legacy: "keep", mode: "old" },
      creader: { only_source: true },
    };
    const target = {
      nexus: { mode: "new" },
    };

    const result = preserveExtensionMaps(source, target);

    expect(result.nexus).toEqual({ legacy: "keep", mode: "new" });
    expect(result.creader).toEqual({ only_source: true });
  });

  it("does not delete sibling namespaces when overlaying one namespace", () => {
    const source = {
      nexus: { a: 1 },
      creader: { b: 2 },
    };
    const target = {
      nexus: { c: 3 },
    };

    const result = preserveExtensionMaps(source, target);

    expect(result.nexus).toEqual({ a: 1, c: 3 });
    expect(result.creader).toEqual({ b: 2 });
  });

  it("does not alias nested objects from inputs", () => {
    const source = { nexus: { meta: { legacy: true } } };
    const target = { nexus: { meta: { mode: "new" } } };

    const result = preserveExtensionMaps(source, target);

    result.nexus.meta.legacy = false;
    result.nexus.meta.mode = "edited";

    expect(source.nexus.meta).toEqual({ legacy: true });
    expect(target.nexus.meta).toEqual({ mode: "new" });
  });
});

describe("mergeModuleMaps", () => {
  it("deep-merges object-valued namespaces (activation shape)", () => {
    const base = { activation: { state: "idle", fuel: 10 } };
    const overlay = { activation: { state: "active" } };

    const result = mergeModuleMaps(base, overlay);

    expect(result.activation).toEqual({ state: "active", fuel: 10 });
  });

  it("replaces array-valued namespaces instead of element-merging (placement shape)", () => {
    const base = {
      placement: [{ entry_id: "a", position_hint: 0 }],
    };
    const overlay = {
      placement: [{ entry_id: "b", position_hint: 1 }],
    };

    const result = mergeModuleMaps(base, overlay);

    expect(result.placement).toEqual([{ entry_id: "b", position_hint: 1 }]);
  });

  it("preserves unknown namespaces from both inputs (object and array)", () => {
    const base = {
      activation: { state: "idle" },
      custom_obj: { k: 1 },
    };
    const overlay = {
      placement: [{ p: 1 }],
      custom_arr: [9],
    };

    const result = mergeModuleMaps(base, overlay);

    expect(result.activation).toEqual({ state: "idle" });
    expect(result.custom_obj).toEqual({ k: 1 });
    expect(result.placement).toEqual([{ p: 1 }]);
    expect(result.custom_arr).toEqual([9]);
  });

  it("treats empty maps and empty namespaces as valid", () => {
    expect(mergeModuleMaps({}, {})).toEqual({});

    const result = mergeModuleMaps(
      { activation: {} },
      { placement: [] },
    );

    expect(result.activation).toEqual({});
    expect(result.placement).toEqual([]);
  });

  it("does not alias arrays cloned from inputs", () => {
    const base = { placement: [{ entry_id: "a" }] };
    const overlay = { activation: { state: "x" } };

    const result = mergeModuleMaps(base, overlay);

    (result.placement as unknown[]).push({ entry_id: "z" });

    expect(base.placement).toEqual([{ entry_id: "a" }]);
  });
});

describe("preserveModuleMaps narrative round-trip cases", () => {
  const fixture = JSON.parse(
    readFileSync(
      join(
        dirname(fileURLToPath(import.meta.url)),
        "../../../../fixtures/narrative/round-trip-cases.json",
      ),
      "utf8",
    ),
  ) as {
    cases: {
      id: string;
      source: ModuleMap;
      target: ModuleMap;
      expected?: ModuleMap;
    }[];
  };

  it("round-trips every case to its expected value", () => {
    for (const { id, source, target, expected } of fixture.cases) {
      const sourceSnapshot = structuredClone(source);
      const targetSnapshot = structuredClone(target);
      const expectedValue = expected ?? sourceSnapshot;

      const result = preserveModuleMaps(source, target);

      expect(JSON.stringify(result), id).toBe(
        JSON.stringify(expectedValue),
      );
      expect(JSON.stringify(source), `${id} source mutated`).toBe(
        JSON.stringify(sourceSnapshot),
      );
      expect(JSON.stringify(target), `${id} target mutated`).toBe(
        JSON.stringify(targetSnapshot),
      );
    }
  });

  it("does not alias nested output values to either input", () => {
    const source = {
      relational: {
        "relationship.position": {
          item_key: "position_alias",
          extensions: {
            toy: { list: [1], nested: { flag: true } },
          },
        },
      },
    };
    const target = {
      relational: {
        "product.only_target": { nested: { list: [2] } },
      },
    };
    const sourceSnapshot = structuredClone(source);
    const targetSnapshot = structuredClone(target);

    type AliasedPosition = {
      extensions: { toy: { list: number[]; nested: { flag: boolean } } };
    };
    type AliasedTarget = { nested: { list: number[] } };

    const result = preserveModuleMaps(source, target) as unknown as {
      relational: Record<string, unknown>;
    };
    const position = result.relational[
      "relationship.position"
    ] as AliasedPosition;
    const onlyTarget = result.relational["product.only_target"] as AliasedTarget;

    position.extensions.toy.list.push(99);
    position.extensions.toy.nested.flag = false;
    onlyTarget.nested.list.push(98);

    expect(source).toEqual(sourceSnapshot);
    expect(target).toEqual(targetSnapshot);
  });
});

describe("preserveModuleMaps", () => {
  it("retains unknown namespaces from source (object and array) while target wins known keys", () => {
    const source = {
      activation: { legacy: true, mode: "old" },
      placement: [{ entry_id: "old" }],
      custom: { only_source: 1 },
    };
    const target = {
      activation: { mode: "new" },
    };

    const result = preserveModuleMaps(source, target);

    expect(result.activation).toEqual({ legacy: true, mode: "new" });
    expect(result.placement).toEqual([{ entry_id: "old" }]);
    expect(result.custom).toEqual({ only_source: 1 });
  });

  it("does not delete sibling namespaces when overlaying one", () => {
    const source = {
      activation: { a: 1 },
      placement: [{ p: 1 }],
    };
    const target = { activation: { c: 3 } };

    const result = preserveModuleMaps(source, target);

    expect(result.activation).toEqual({ a: 1, c: 3 });
    expect(result.placement).toEqual([{ p: 1 }]);
  });

  it("lets target replace an array-valued namespace it also owns", () => {
    const source = { placement: [{ entry_id: "old" }] };
    const target = { placement: [{ entry_id: "new" }] };

    const result = preserveModuleMaps(source, target);

    expect(result.placement).toEqual([{ entry_id: "new" }]);
  });
});

describe("narrative slot item arrays", () => {
  const source = {
    relational: {
      pack_version: 1,
      "relationship.position": [
        {
          item_key: "position_1",
          counterparty_entry_id: "kb_tw_alice",
          origin: "product:dyad",
          extensions: { toy: { opaque: { deep: [1, { item_key: "nested" }] } } },
        },
        {
          item_key: "position_2",
          counterparty_entry_id: "kb_tw_bob",
          origin: "product:dyad",
          provenance: { acquisition: "imported" },
        },
      ],
    },
    shared: {
      "storyworld.state": [
        {
          item_key: "state_1",
          origin: "product:world",
          extensions: { world: { kept: [true] } },
        },
      ],
    },
    mental: {
      goals: {
        "user.goal": [
          {
            item_key: "goal_1",
            origin: "product:toy",
            extensions: { toy: { kept: 1 } },
          },
        ],
      },
    },
  };
  const target = {
    relational: {
      pack_version: 1,
      "relationship.position": [
        {
          item_key: "position_1",
          counterparty_entry_id: "kb_tw_alice",
          origin: "product:dyad",
        },
        {
          item_key: "position_2",
          counterparty_entry_id: "kb_tw_bob",
          origin: "product:dyad",
        },
      ],
    },
    shared: {
      "storyworld.state": [{ item_key: "state_1", origin: "product:world" }],
    },
    mental: {
      goals: {
        "user.goal": [{ item_key: "goal_1", origin: "product:toy" }],
      },
    },
  };

  it("pairs known-slot item arrays and keeps source-only members", () => {
    expect(preserveModuleMaps(source, target)).toEqual(source);
    expect(mergeModuleMaps(source, target)).toEqual(source);
  });

  it("lets the target win on members it carries in a paired item", () => {
    const itemSource = {
      relational: {
        "relationship.position": [
          {
            item_key: "position_1",
            counterparty_entry_id: "kb_tw_alice",
            origin: "source",
            extensions: { toy: { kept: true } },
          },
        ],
      },
    };
    const itemTarget = {
      relational: {
        "relationship.position": [
          {
            item_key: "position_1",
            counterparty_entry_id: "kb_tw_alice",
            origin: "target",
          },
        ],
      },
    };

    expect(preserveModuleMaps(itemSource, itemTarget)).toEqual({
      relational: {
        "relationship.position": [
          {
            item_key: "position_1",
            counterparty_entry_id: "kb_tw_alice",
            origin: "target",
            extensions: { toy: { kept: true } },
          },
        ],
      },
    });
  });

  it("falls back to target replacement when pairing does not apply", () => {
    // Different length.
    expect(
      preserveModuleMaps(
        {
          relational: {
            "relationship.position": [
              {
                item_key: "position_1",
                counterparty_entry_id: "kb_tw_alice",
                origin: "source",
                extensions: { toy: { kept: true } },
              },
            ],
          },
        },
        {
          relational: {
            "relationship.position": [
              {
                item_key: "position_1",
                counterparty_entry_id: "kb_tw_alice",
                origin: "target",
              },
              {
                item_key: "position_2",
                counterparty_entry_id: "kb_tw_bob",
                origin: "target",
              },
            ],
          },
        },
      ),
    ).toEqual({
      relational: {
        "relationship.position": [
          {
            item_key: "position_1",
            counterparty_entry_id: "kb_tw_alice",
            origin: "target",
          },
          {
            item_key: "position_2",
            counterparty_entry_id: "kb_tw_bob",
            origin: "target",
          },
        ],
      },
    });

    // Different item_key sequence.
    expect(
      preserveModuleMaps(
        {
          shared: {
            "storyworld.open_loop": [
              {
                item_key: "loop_source",
                origin: "source",
                extensions: { toy: { kept: true } },
              },
            ],
          },
        },
        {
          shared: {
            "storyworld.open_loop": [
              { item_key: "loop_target", origin: "target" },
            ],
          },
        },
      ),
    ).toEqual({
      shared: {
        "storyworld.open_loop": [
          { item_key: "loop_target", origin: "target" },
        ],
      },
    });

    // Slot name from another group.
    expect(
      preserveModuleMaps(
        {
          shared: {
            "relationship.milestone": [
              {
                item_key: "milestone_1",
                counterparty_entry_id: "kb_tw_alice",
                origin: "source",
                extensions: { toy: { kept: true } },
              },
            ],
          },
        },
        {
          shared: {
            "relationship.milestone": [
              {
                item_key: "milestone_1",
                counterparty_entry_id: "kb_tw_alice",
                origin: "target",
              },
            ],
          },
        },
      ),
    ).toEqual({
      shared: {
        "relationship.milestone": [
          {
            item_key: "milestone_1",
            counterparty_entry_id: "kb_tw_alice",
            origin: "target",
          },
        ],
      },
    });

    // Item-shaped arrays inside extensions are payload, never paired.
    expect(
      preserveModuleMaps(
        {
          relational: {
            "relationship.position": {
              item_key: "position_1",
              counterparty_entry_id: "kb_tw_alice",
              origin: "product:dyad",
              extensions: {
                toy: {
                  items: [{ item_key: "inner", note: "source-only" }],
                  nested: {
                    items: [{ item_key: "deep", note: "source-only" }],
                  },
                },
              },
            },
          },
        },
        {
          relational: {
            "relationship.position": {
              item_key: "position_1",
              counterparty_entry_id: "kb_tw_alice",
              origin: "product:dyad",
              extensions: {
                toy: {
                  items: [{ item_key: "inner" }],
                  nested: { items: [{ item_key: "deep" }] },
                },
              },
            },
          },
        },
      ),
    ).toEqual({
      relational: {
        "relationship.position": {
          item_key: "position_1",
          counterparty_entry_id: "kb_tw_alice",
          origin: "product:dyad",
          extensions: {
            toy: {
              items: [{ item_key: "inner" }],
              nested: { items: [{ item_key: "deep" }] },
            },
          },
        },
      },
    });
  });
});
