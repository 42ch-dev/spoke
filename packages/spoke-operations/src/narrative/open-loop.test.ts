import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type {
  DyadicOpenLoop,
  OpenLoop,
  OpenLoopStatus,
} from "@42ch/spoke-schemas";

import { SpokeRejectCode, type SpokeResult } from "../result.js";
import {
  isOpenLoopStatusTransition,
  transitionOpenLoopStatus,
  validateOpenLoop,
  validateOpenLoopItems,
  type TransitionedOpenLoop,
} from "./open-loop.js";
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

type TransitionMatrixRow = {
  from: string;
  to: string;
  predicate: boolean;
  result?: { status: string; closed_at: string };
};

type InvalidStatusRow = {
  from: string;
  to: string;
  predicate: false;
  code: string;
  details: { status: string };
};

const transitionFixture = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/narrative/open-loop-transition-vectors.json",
    ),
    "utf8",
  ),
) as {
  statuses: string[];
  matrix: TransitionMatrixRow[];
  invalid_status: InvalidStatusRow[];
};

const openLoopRecord: OpenLoop = {
  item_key: "loop_open",
  origin: "product:world",
  extensions: { "product.world": { note: "kept" } },
  supersedes_item_key: "loop_prev",
  valid_from: "2026-01-01T00:00:00Z",
  valid_until: "2027-01-01T00:00:00Z",
  status: "open",
  scope_kind: { ns: "memory", id: "subject_1" },
  statement: "Will the bridge hold?",
};

const dyadicOpenLoopRecord: DyadicOpenLoop = {
  item_key: "loop_dyadic",
  counterparty_entry_id: "entry_bob",
  origin: "product:relationship",
  valid_from: "2026-02-01T00:00:00Z",
  status: "open",
  scope_kind: { ns: "relationship", id: "pair_1" },
  statement: "Will they reconcile?",
};

function withStatus<T extends OpenLoop | DyadicOpenLoop>(
  record: T,
  status: string,
): T {
  return { ...record, status: status as T["status"] };
}

describe("isOpenLoopStatusTransition", () => {
  it("covers all 16 ordered status pairs exactly once with three allowed", () => {
    const { statuses, matrix } = transitionFixture;
    expect(statuses).toHaveLength(4);
    expect(matrix).toHaveLength(16);
    const pairs = new Set(matrix.map((row) => `${row.from}->${row.to}`));
    expect(pairs.size).toBe(16);
    for (const from of statuses) {
      for (const to of statuses) {
        expect(pairs.has(`${from}->${to}`)).toBe(true);
      }
    }
    expect(matrix.filter((row) => row.predicate)).toHaveLength(3);
  });

  it("matches the predicate result of every matrix row", () => {
    for (const row of transitionFixture.matrix) {
      expect(
        isOpenLoopStatusTransition(row.from, row.to),
        `${row.from}->${row.to}`,
      ).toBe(row.predicate);
    }
  });

  it("returns false for invalid status strings", () => {
    for (const row of transitionFixture.invalid_status) {
      expect(
        isOpenLoopStatusTransition(row.from, row.to),
        `${row.from}->${row.to}`,
      ).toBe(false);
    }
  });
});

describe("transitionOpenLoopStatus", () => {
  const variants: ReadonlyArray<
    readonly [string, OpenLoop | DyadicOpenLoop]
  > = [
    ["OpenLoop", openLoopRecord],
    ["DyadicOpenLoop", dyadicOpenLoopRecord],
  ];

  it("returns INVALID_STATUS with { status } for invalid status strings", () => {
    for (const row of transitionFixture.invalid_status) {
      for (const [name, record] of variants) {
        const result = transitionOpenLoopStatus(
          withStatus(record, row.from),
          row.to,
          "2026-12-03T00:00:00Z",
        );
        expect(result.ok, `${name} ${row.from}->${row.to}`).toBe(false);
        if (result.ok) {
          continue;
        }
        expect(result.code, `${name} ${row.from}->${row.to}`).toBe(
          SpokeRejectCode.INVALID_STATUS,
        );
        expect(result.details, `${name} ${row.from}->${row.to}`).toStrictEqual(
          row.details,
        );
      }
    }
  });

  it("refuses non-string runtime statuses without coercing or throwing", () => {
    const arrayStatus = ["open"] as unknown as OpenLoop["status"];
    const arrayResult = transitionOpenLoopStatus(
      { ...openLoopRecord, status: arrayStatus },
      "resolved",
      "2026-12-03T00:00:00Z",
    );
    expect(arrayResult.ok).toBe(false);
    if (!arrayResult.ok) {
      expect(arrayResult.code).toBe(SpokeRejectCode.INVALID_STATUS);
      expect(arrayResult.details?.status).toStrictEqual(["open"]);
    }

    const objectStatus = { toString: 0 } as unknown as OpenLoop["status"];
    const objectResult = transitionOpenLoopStatus(
      { ...openLoopRecord, status: objectStatus },
      "resolved",
      "2026-12-03T00:00:00Z",
    );
    expect(objectResult.ok).toBe(false);
    if (!objectResult.ok) {
      expect(objectResult.code).toBe(SpokeRejectCode.INVALID_STATUS);
      expect(objectResult.details?.status).toStrictEqual({ toString: 0 });
    }

    expect(
      isOpenLoopStatusTransition(["open"] as unknown as string, "resolved"),
    ).toBe(false);
  });

  it("refuses a non-string runtime target without throwing", () => {
    const target = { toString: 0 } as unknown as string;
    const result = transitionOpenLoopStatus(
      openLoopRecord,
      target,
      "2026-12-03T00:00:00Z",
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_STATUS);
      expect(result.details?.status).toStrictEqual({ toString: 0 });
    }
    expect(openLoopRecord.status).toBe("open");
  });

  it("applies every allowed edge without mutating the input", () => {
    for (const row of transitionFixture.matrix) {
      if (!row.predicate) {
        continue;
      }
      expect(row.result, `${row.from}->${row.to}`).toBeDefined();
      if (row.result === undefined) {
        continue;
      }
      for (const [name, record] of variants) {
        const label = `${name} ${row.from}->${row.to}`;
        const input = withStatus(record, row.from);
        const snapshot = structuredClone(input);
        const typed: SpokeResult<TransitionedOpenLoop<typeof input>> =
          transitionOpenLoopStatus(input, row.to, row.result.closed_at);

        expect(input, label).toStrictEqual(snapshot);
        expect(typed.ok, label).toBe(true);
        if (!typed.ok) {
          continue;
        }
        const value: Record<string, unknown> = { ...typed.value };
        const before: Record<string, unknown> = { ...snapshot };
        expect(value.status, label).toBe(row.result.status);
        expect(value.closed_at, label).toBe(row.result.closed_at);
        // Every member other than status/closed_at is preserved verbatim,
        // and the variant gains no member beyond closed_at.
        for (const key of Object.keys(before)) {
          if (key === "status" || key === "closed_at") {
            continue;
          }
          expect(value[key], `${label} member ${key}`).toStrictEqual(
            before[key],
          );
        }
        expect(Object.keys(value).sort(), label).toEqual(
          [...new Set([...Object.keys(before), "closed_at"])].sort(),
        );
      }
    }
  });

  it("refuses every refused edge with INVALID_STATUS_TRANSITION { from, to }", () => {
    for (const row of transitionFixture.matrix) {
      if (row.predicate) {
        continue;
      }
      for (const [name, record] of variants) {
        const result = transitionOpenLoopStatus(
          withStatus(record, row.from),
          row.to,
          "2026-12-03T00:00:00Z",
        );
        expect(result.ok, `${name} ${row.from}->${row.to}`).toBe(false);
        if (result.ok) {
          continue;
        }
        expect(result.code, `${name} ${row.from}->${row.to}`).toBe(
          SpokeRejectCode.INVALID_STATUS_TRANSITION,
        );
        expect(result.details, `${name} ${row.from}->${row.to}`).toStrictEqual(
          { from: row.from, to: row.to },
        );
      }
    }
  });

  it("preserves the concrete DyadicOpenLoop variant", () => {
    const result: SpokeResult<DyadicOpenLoop> = transitionOpenLoopStatus(
      dyadicOpenLoopRecord,
      "resolved",
      "2026-12-03T00:00:00Z",
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.counterparty_entry_id).toBe("entry_bob");
    }
  });

  it("widens a narrowed input status in the result type", () => {
    const narrowed: OpenLoop & { status: "open" } = {
      ...openLoopRecord,
      status: "open",
    };
    const result = transitionOpenLoopStatus(
      narrowed,
      "resolved",
      "2026-12-03T00:00:00Z",
    );
    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    const status: OpenLoopStatus = result.value.status;
    expect(status).toBe("resolved");
    // @ts-expect-error the result status is OpenLoopStatus, not the narrowed "open"
    const stillOpen: "open" = result.value.status;
    expect(stillOpen).toBe("resolved");
  });

  it("copies closedAt verbatim without validating it", () => {
    const result = transitionOpenLoopStatus(
      openLoopRecord,
      "resolved",
      "not-a-timestamp",
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.closed_at).toBe("not-a-timestamp");
    }
  });
});
