import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type { HostCapabilityManifest } from "@42ch/spoke-schemas";

import { narrativePacksFromManifest } from "./manifest-packs.js";

type ModulePacks = NonNullable<HostCapabilityManifest["module_packs"]>;

type Vector = {
  id: string;
  family: string;
  extensions?: HostCapabilityManifest["extensions"];
  module_packs?: ModulePacks;
  expect: Record<string, unknown>;
};

const vectors = (
  JSON.parse(
    readFileSync(
      join(
        dirname(fileURLToPath(import.meta.url)),
        "../../../../fixtures/narrative/module-packs-decision-vectors.json",
      ),
      "utf8",
    ),
  ) as { vectors: Vector[] }
).vectors;

function manifestOf(vector: Vector): HostCapabilityManifest {
  return {
    schema_version: 1,
    host_id: "host_manifest_helper",
    roles: ["data-store"],
    capabilities: ["spoke-knowledge"],
    namespaces: ["acme"],
    extensions: vector.extensions ?? {},
    ...(vector.module_packs === undefined
      ? {}
      : { module_packs: vector.module_packs }),
  };
}

describe("narrativePacksFromManifest", () => {
  it("maps every adapter vector to the three declared Pack arrays", () => {
    const family = vectors.filter((vector) => vector.family === "adapter");
    expect(family.length).toBeGreaterThan(0);

    for (const vector of family) {
      const result = narrativePacksFromManifest(manifestOf(vector));

      expect(result.ok, vector.id).toBe(true);
      if (!result.ok) {
        continue;
      }
      expect(result.value, vector.id).toEqual(vector.expect.declared_packs);
    }
  });

  it("decides every no-duplication vector before mapping", () => {
    const family = vectors.filter((vector) => vector.family === "no_duplication");
    expect(family.length).toBeGreaterThan(0);

    for (const vector of family) {
      const result = narrativePacksFromManifest(manifestOf(vector));

      if (vector.expect.ok === true) {
        expect(result.ok, vector.id).toBe(true);
        continue;
      }
      expect(result.ok, vector.id).toBe(false);
      if (result.ok) {
        continue;
      }
      expect(result.code, vector.id).toBe("INVALID_INPUT");
      expect(result.details, vector.id).toStrictEqual(vector.expect.reject);
    }
  });

  it("rejects an advertisement outside the closed integer domain", () => {
    for (const invalid of [-1, 2 ** 53, 1.5]) {
      const manifest = manifestOf({
        id: "adapter-out-of-domain",
        family: "adapter",
        module_packs: { participant: [invalid] },
        expect: {},
      });

      const result = narrativePacksFromManifest(manifest);

      expect(result.ok, String(invalid)).toBe(false);
      if (result.ok) {
        continue;
      }
      expect(result.details, String(invalid)).toStrictEqual({
        reason: "invalid_module_packs",
        field: "module_packs.participant",
      });
    }
  });

  it("rejects a present non-plain-object module_packs member", () => {
    class PackBag {
      participant = [1];
    }

    for (const invalid of [
      null,
      [],
      "participant",
      new Map([["participant", [1]]]),
      new Date(0),
      new PackBag(),
    ]) {
      const manifest = {
        ...manifestOf({ id: "non-object-member", family: "adapter", expect: {} }),
        module_packs: invalid,
      } as unknown as HostCapabilityManifest;

      const result = narrativePacksFromManifest(manifest);

      expect(result.ok, String(invalid)).toBe(false);
      if (result.ok) {
        continue;
      }
      expect(result.code, String(invalid)).toBe("INVALID_INPUT");
      expect(result.details, String(invalid)).toStrictEqual({
        reason: "invalid_module_packs",
        field: "module_packs",
      });
    }
  });

  it("rejects unknown module_packs keys before mapping known Packs", () => {
    const cases = [
      { modulePacks: { Partcipant: [1] }, field: "module_packs.Partcipant" },
      {
        modulePacks: { participant: [1], Partcipant: [2] },
        field: "module_packs.Partcipant",
      },
      {
        modulePacks: { participant: [-1], Partcipant: [2] },
        field: "module_packs.Partcipant",
      },
      { modulePacks: { zebra: [1], alpha: [2] }, field: "module_packs.alpha" },
    ];

    for (const { modulePacks, field } of cases) {
      const manifest = {
        ...manifestOf({ id: "unknown-pack-key", family: "adapter", expect: {} }),
        module_packs: modulePacks,
      } as unknown as HostCapabilityManifest;

      const result = narrativePacksFromManifest(manifest);

      expect(result.ok, JSON.stringify(modulePacks)).toBe(false);
      if (result.ok) {
        continue;
      }
      expect(result.code, JSON.stringify(modulePacks)).toBe("INVALID_INPUT");
      expect(result.details, JSON.stringify(modulePacks)).toStrictEqual({
        reason: "invalid_module_packs",
        field,
      });
    }
  });

  it("rejects a negative-integer extension restatement without a top-level member", () => {
    const manifest = manifestOf({
      id: "no-duplication-extension-negative",
      family: "no_duplication",
      extensions: { acme: { packs: { participant: [-1] } } },
      expect: {},
    });

    const result = narrativePacksFromManifest(manifest);

    expect(result.ok).toBe(false);
    if (result.ok) {
      return;
    }
    expect(result.code).toBe("INVALID_INPUT");
    expect(result.details).toStrictEqual({
      reason: "duplicate_module_packs",
      field: "extensions",
      namespace: "acme",
      key: "packs",
    });
  });
});
