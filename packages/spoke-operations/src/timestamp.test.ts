import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type { StrictInstant } from "./timestamp.js";
import { compareStrictInstants, parseStrictInstant } from "./timestamp.js";

const timestampParityCases = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../fixtures/timestamp-parity-cases.json",
    ),
    "utf8",
  ),
) as {
  accept: string[];
  reject: string[];
  ordered: (string | string[])[];
};

function instantOf(value: string): StrictInstant {
  const instant = parseStrictInstant(value);
  if (instant === undefined) {
    throw new Error(`expected ${value} to parse`);
  }
  return instant;
}

describe("parseStrictInstant", () => {
  it("accepts every shared accept spelling", () => {
    for (const value of timestampParityCases.accept) {
      expect(parseStrictInstant(value), value).toBeDefined();
    }
  });

  it("refuses every shared reject spelling", () => {
    for (const value of timestampParityCases.reject) {
      expect(parseStrictInstant(value), value).toBeUndefined();
    }
  });
});

describe("compareStrictInstants", () => {
  it("orders shared groups strictly ascending with equal members", () => {
    let previous: StrictInstant | undefined;
    for (const group of timestampParityCases.ordered) {
      const members = typeof group === "string" ? [group] : group;
      const first = instantOf(members[0]);
      for (const member of members) {
        expect(compareStrictInstants(first, instantOf(member)), member).toBe(0);
      }
      if (previous !== undefined) {
        expect(compareStrictInstants(previous, first), members[0]).toBe(-1);
        expect(compareStrictInstants(first, previous), members[0]).toBe(1);
      }
      previous = first;
    }
  });
});
