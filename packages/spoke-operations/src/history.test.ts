import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import canonicalize from "canonicalize";
import { describe, expect, it } from "vitest";

import type { RevisionSnapshot, Scope } from "@42ch/spoke-schemas";

import {
  HISTORY_CURSOR_MAX_BYTES,
  decodeHistoryCursor,
  diffJsonValues,
  encodeHistoryCursor,
  revisionSnapshotsEqualCanonical,
  type HistoryCursorBinding,
} from "./history.js";

function snapshot(): RevisionSnapshot {
  return {
    schema_version: 1,
    entity_kind: "knowledge_entry",
    entity_id: "ke_mira_harbor",
    revision: 3,
    snapshot: {
      schema_version: 1,
      entry_id: "ke_mira_harbor",
      entry_type: "character",
      canonical_name: "Mira",
      status: "confirmed",
      body: {},
      extensions: {},
    } as RevisionSnapshot["snapshot"],
    extensions: {},
  };
}

describe("revisionSnapshotsEqualCanonical", () => {
  it("identical snapshots compare equal", () => {
    const result = revisionSnapshotsEqualCanonical(snapshot(), snapshot());
    expect(result).toEqual({ ok: true, value: true });
  });

  it("different revisions compare unequal", () => {
    const other = snapshot();
    other.revision = 4;
    const result = revisionSnapshotsEqualCanonical(snapshot(), other);
    expect(result).toEqual({ ok: true, value: false });
  });

  it("member order does not change the canonical bytes", () => {
    // The same document written with members in a different order has the
    // same RFC 8785 bytes — this is the property the helper exists to assert.
    const reordered = JSON.parse(
      JSON.stringify({
        extensions: {},
        snapshot: {
          extensions: {},
          body: {},
          status: "confirmed",
          canonical_name: "Mira",
          entry_type: "character",
          entry_id: "ke_mira_harbor",
          schema_version: 1,
        },
        revision: 3,
        entity_id: "ke_mira_harbor",
        entity_kind: "knowledge_entry",
        schema_version: 1,
      }),
    ) as RevisionSnapshot;
    const result = revisionSnapshotsEqualCanonical(snapshot(), reordered);
    expect(result).toEqual({ ok: true, value: true });
  });
});

describe("revision snapshot wire presence", () => {
  it("explicitly present-and-empty members change canonical bytes", () => {
    const empty: RevisionSnapshot = snapshot();
    empty.snapshot = {
      ...(empty.snapshot as object),
      body: { tags: [], state: {}, attributes: [] },
      modules: {},
    } as RevisionSnapshot["snapshot"];
    expect(revisionSnapshotsEqualCanonical(snapshot(), empty)).toEqual({
      ok: true,
      value: false,
    });

    const absentThenPresent = snapshot();
    absentThenPresent.snapshot = {
      ...(absentThenPresent.snapshot as object),
      modules: {},
    } as RevisionSnapshot["snapshot"];
    expect(
      revisionSnapshotsEqualCanonical(empty, absentThenPresent),
    ).toEqual({ ok: true, value: false });

    const alsoEmpty = snapshot();
    alsoEmpty.snapshot = JSON.parse(JSON.stringify(empty.snapshot));
    expect(revisionSnapshotsEqualCanonical(empty, alsoEmpty)).toEqual({
      ok: true,
      value: true,
    });
  });
});

const fixtureDir = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../../fixtures/history-conformance",
);

interface CursorBindingFixture {
  scope: Scope;
  entity_kind: string;
  entity_id: string;
  limit: number;
}

interface CursorVector {
  id: string;
  what: string;
  binding: CursorBindingFixture;
  after: number;
  encode?: "accept" | "reject";
  cursor: string;
  replay_binding?: CursorBindingFixture;
  decode: "accept" | "reject";
}

function cursorBinding(fixture: CursorBindingFixture): HistoryCursorBinding {
  return {
    scope: fixture.scope,
    entityKind: fixture.entity_kind,
    entityId: fixture.entity_id,
    limit: fixture.limit,
  };
}

const cursorVectors = (
  JSON.parse(
    readFileSync(join(fixtureDir, "revision-list.json"), "utf8"),
  ) as { vectors: CursorVector[] }
).vectors;

describe("history cursor fixtures", () => {
  for (const vector of cursorVectors) {
    it(vector.id, () => {
      const binding = cursorBinding(vector.binding);
      if (vector.encode === "accept") {
        expect(encodeHistoryCursor(binding, vector.after)).toEqual({
          ok: true,
          value: vector.cursor,
        });
      } else if (vector.encode === "reject") {
        const encoded = encodeHistoryCursor(binding, vector.after);
        expect(encoded.ok).toBe(false);
        if (!encoded.ok) expect(encoded.code).toBe("INVALID_INPUT");
      }

      const replay = cursorBinding(vector.replay_binding ?? vector.binding);
      const decoded = decodeHistoryCursor(vector.cursor, replay);
      if (vector.decode === "accept") {
        expect(decoded).toEqual({ ok: true, value: vector.after });
      } else {
        expect(decoded.ok).toBe(false);
        if (!decoded.ok) expect(decoded.code).toBe("INVALID_INPUT");
      }
    });
  }

  it("counts the byte cap over the whole cursor", () => {
    const exact = cursorVectors.find((vector) => vector.id === "byte-cap-exact");
    const over = cursorVectors.find(
      (vector) => vector.id === "byte-cap-exceeded-non-bmp",
    );
    expect(exact).toBeDefined();
    expect(over).toBeDefined();
    expect(new TextEncoder().encode(exact!.cursor).length).toBe(
      HISTORY_CURSOR_MAX_BYTES,
    );
    expect(new TextEncoder().encode(over!.cursor).length).toBe(
      HISTORY_CURSOR_MAX_BYTES + 1,
    );
  });
});

interface DiffVector {
  id: string;
  what: string;
  from: unknown;
  to: unknown;
  operations: string;
}

const diffVectors = (
  JSON.parse(
    readFileSync(join(fixtureDir, "revision-diff.json"), "utf8"),
  ) as { vectors: DiffVector[] }
).vectors;

describe("json patch generator fixtures", () => {
  for (const vector of diffVectors) {
    it(vector.id, () => {
      const operations = diffJsonValues(vector.from, vector.to);
      expect(canonicalize(operations)).toBe(vector.operations);
      for (const operation of operations) {
        expect(["add", "remove", "replace"]).toContain(operation.op);
        expect("value" in operation).toBe(operation.op !== "remove");
      }
    });
  }
});

describe("json patch generator depth", () => {
  it("diffs deeply nested equal arrays without exhausting the stack", () => {
    let from: unknown = 0;
    let to: unknown = 0;
    for (let depth = 0; depth < 20_000; depth += 1) {
      from = [from];
      to = [to];
    }
    expect(diffJsonValues(from, to)).toEqual([]);
  });
});
