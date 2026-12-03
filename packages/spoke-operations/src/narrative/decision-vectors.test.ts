import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

const FIXTURE_PATH = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../../../fixtures/narrative/module-packs-decision-vectors.json",
);

const PACK_IDS = ["participant", "dyadic", "shared"] as const;
type PackId = (typeof PACK_IDS)[number];

/**
 * The frozen required-branch set (`.agents/specs/adapters/spoke-remote-adapter.md`
 * D18 § Shared vector contract). A branch key may not be silently dropped or
 * renamed: the coverage test fails when any key stops being covered.
 */
const REQUIRED_BRANCHES = {
  composition: [
    "zero-peers",
    "single-peer",
    "identical-sets",
    "overlapping-sets",
    "disjoint-sets",
    "peer-omits-member",
    "partial-pack",
    "empty-array-opt-out",
    "unsorted-arrays",
  ],
  routing: [
    "no-requirement",
    "unrecognized-container",
    "non-schema-version-pack-version",
    "exact-version-match",
    "version-mismatch-excluded",
    "pack-omitted-excluded",
    "peer-omits-member-excluded",
    "empty-array-excluded",
    "multi-container-requirement",
    "terminal-no-capable-peer",
    "hard-filter-precedence",
    "role-preference-preserved",
    "tie-break-preserved",
  ],
  older_peer: [
    "closed-schema-rejects-member",
    "typescript-baseline-accepts-member",
    "older-sender-preserved",
  ],
  adapter: ["absent-member", "absent-pack", "empty-array", "exact-integers"],
  no_duplication: [
    "clean",
    "restatement-rejected",
    "module-packs-key-rejected",
    "non-pack-shape-accepted",
    "mixed-shape-accepted",
    "empty-object-accepted",
    "without-member-rejected",
  ],
  hello: ["no-member", "with-member"],
} as const;

type Family = keyof typeof REQUIRED_BRANCHES;

const FAMILIES = Object.keys(REQUIRED_BRANCHES) as Family[];

const MANIFEST_MEMBERS = [
  "schema_version",
  "host_id",
  "roles",
  "capabilities",
  "namespaces",
  "extensions",
] as const;

const OLDER_PEER_OUTCOMES = [
  "closed_schema_without_member",
  "typescript_baseline",
  "declared_packs",
] as const;

type Vector = {
  id: string;
  family: Family;
  covers: readonly string[];
  expect: Record<string, unknown>;
} & Record<string, unknown>;

const envelope = JSON.parse(readFileSync(FIXTURE_PATH, "utf8")) as Record<
  string,
  unknown
>;
const vectors = (Array.isArray(envelope.vectors) ? envelope.vectors : []) as Vector[];

function vectorsOf(family: Family): Vector[] {
  return vectors.filter((vector) => vector.family === family);
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isPackId(value: unknown): value is PackId {
  return (
    typeof value === "string" && (PACK_IDS as readonly string[]).includes(value)
  );
}

/** The shared schema-version gate, unchanged from validation (D18 step 4). */
const MAX_SCHEMA_VERSION = 2 ** 53 - 1;

/** The stored/requirement gate: schema versions start at 1. */
function isSchemaVersion(value: unknown): value is number {
  return (
    Number.isInteger(value) &&
    (value as number) >= 1 &&
    (value as number) <= MAX_SCHEMA_VERSION
  );
}

/** An advertisement is an exact integer in the closed `[0, MAX]` domain. */
function isAdvertisedInteger(value: unknown): value is number {
  return (
    Number.isInteger(value) &&
    (value as number) >= 0 &&
    (value as number) <= MAX_SCHEMA_VERSION
  );
}

function isAdvertisedIntegerArray(value: unknown): value is number[] {
  return Array.isArray(value) && value.every(isAdvertisedInteger);
}

/** The hello golden SSOT key for each frozen hello branch. */
const HELLO_GOLDEN_BRANCHES: Readonly<Record<string, string>> = {
  manifest: "no-member",
  with_module_packs: "with-member",
};

/** An object whose only keys are Pack ids, each mapped to an integer array. */
function isPackMap(value: unknown): value is Record<string, number[]> {
  return (
    isPlainObject(value) &&
    Object.entries(value).every(
      ([key, versions]) => isPackId(key) && isAdvertisedIntegerArray(versions),
    )
  );
}

/**
 * The frozen Pack order with each present Pack's versions sorted ascending, so
 * semantically equal composed members compare equal regardless of key order.
 */
function canonicalComposed(value: unknown): unknown {
  if (!isPackMap(value)) {
    return value;
  }
  return PACK_IDS.map((pack) => [
    pack,
    pack in value ? [...value[pack]].sort((a, b) => a - b) : null,
  ]);
}

/** The adapter/validator context shape: all three Pack keys, always present. */
function isDeclaredPacks(value: unknown): boolean {
  if (!isPlainObject(value)) {
    return false;
  }
  return (
    Object.keys(value).length === PACK_IDS.length &&
    PACK_IDS.every((id) => id in value && isAdvertisedIntegerArray(value[id]))
  );
}

function rejectionProblems(vector: Vector): string[] {
  const reject = vector.expect.reject;
  if (!isPlainObject(reject)) {
    return [`${vector.id}: expect.reject`];
  }
  const problems: string[] = [];
  for (const member of ["code", "wire_code", "kind", "op", "message"]) {
    const value = reject[member];
    if (typeof value !== "string" || value.length === 0) {
      problems.push(`${vector.id}: expect.reject.${member}`);
    }
  }
  if (reject.code !== "CAPABILITY_PORT_MISSING") {
    problems.push(`${vector.id}: expect.reject.code`);
  }
  if (reject.wire_code !== "no_capable_peer" || reject.kind !== "no_capable_peer") {
    problems.push(`${vector.id}: expect.reject must be no_capable_peer`);
  }
  if (reject.op !== vector.op) {
    problems.push(`${vector.id}: expect.reject.op`);
  }
  return problems;
}

/** The requirement is a deduplicated `[pack, version]` list in frozen order. */
function requirementProblems(vector: Vector): string[] {
  const requirement = vector.expect.requirement;
  if (!Array.isArray(requirement)) {
    return [`${vector.id}: expect.requirement`];
  }
  const problems: string[] = [];
  const seen = new Set<string>();
  let lastPack = -1;
  let lastVersion = -Infinity;
  for (const [index, pair] of requirement.entries()) {
    if (!Array.isArray(pair) || pair.length !== 2) {
      problems.push(`${vector.id}: expect.requirement[${index}]`);
      continue;
    }
    const [pack, version] = pair;
    if (!isPackId(pack) || !isSchemaVersion(version)) {
      problems.push(`${vector.id}: expect.requirement[${index}]`);
      continue;
    }
    const key = `${pack}@${version}`;
    if (seen.has(key)) {
      problems.push(`${vector.id}: duplicate requirement pair ${key}`);
    }
    seen.add(key);
    const packIndex = PACK_IDS.indexOf(pack);
    if (
      packIndex < lastPack ||
      (packIndex === lastPack && version <= lastVersion)
    ) {
      problems.push(`${vector.id}: requirement order at ${key}`);
    }
    lastPack = packIndex;
    lastVersion = version;
  }
  return problems;
}

describe("module-packs decision vectors", () => {
  it("declares the frozen version-1 envelope", () => {
    expect(Object.keys(envelope).sort()).toEqual(["vectors", "version"]);
    expect(envelope.version).toBe(1);
    expect(Array.isArray(envelope.vectors)).toBe(true);
    expect(vectors.length).toBeGreaterThan(0);
  });

  it("gives every vector a unique non-empty id", () => {
    const ids = vectors.map((vector) => vector.id);
    expect(ids.filter((id) => typeof id !== "string" || id.length === 0)).toEqual(
      [],
    );
    expect(new Set(ids).size).toBe(ids.length);
  });

  it("lists non-empty covers drawn from the vector's own family", () => {
    const problems: string[] = [];
    for (const vector of vectors) {
      const family = FAMILIES.find((candidate) => candidate === vector.family);
      if (family === undefined) {
        problems.push(`${vector.id}: unknown family ${String(vector.family)}`);
        continue;
      }
      if (!Array.isArray(vector.covers) || vector.covers.length === 0) {
        problems.push(`${vector.id}: covers`);
        continue;
      }
      for (const key of vector.covers) {
        if (!(REQUIRED_BRANCHES[family] as readonly string[]).includes(key)) {
          problems.push(`${vector.id}: ${key} is not a ${family} branch key`);
        }
      }
    }
    expect(problems).toEqual([]);
  });

  it("covers every required branch of every family", () => {
    const covered = new Set(vectors.flatMap((vector) => vector.covers));
    const missing = FAMILIES.flatMap((family) =>
      (REQUIRED_BRANCHES[family] as readonly string[])
        .filter((key) => !covered.has(key))
        .map((key) => `${family}:${key}`),
    );
    expect(missing).toEqual([]);
  });

  it("shapes composition vectors as peer sets and a normalized composed member", () => {
    const family = vectorsOf("composition");
    expect(family.length).toBeGreaterThan(0);
    const problems: string[] = [];
    for (const vector of family) {
      if (!Array.isArray(vector.peers)) {
        problems.push(`${vector.id}: peers`);
        continue;
      }
      vector.peers.forEach((peer: unknown, index: number) => {
        if (!isPlainObject(peer) || typeof peer.peer_id !== "string") {
          problems.push(`${vector.id}: peers[${index}].peer_id`);
          return;
        }
        if ("module_packs" in peer && !isPackMap(peer.module_packs)) {
          problems.push(`${vector.id}: peers[${index}].module_packs`);
        }
      });
      const composed = vector.expect.module_packs;
      if (composed === null) {
        continue;
      }
      if (!isPackMap(composed)) {
        problems.push(`${vector.id}: expect.module_packs`);
        continue;
      }
      // `null` is the only omitted representation; {} would claim a member
      // with no surviving Pack (D18 step 3).
      if (Object.keys(composed).length === 0) {
        problems.push(`${vector.id}: empty composed member must be null`);
        continue;
      }
      for (const [pack, versions] of Object.entries(composed)) {
        if (versions.length === 0) {
          problems.push(`${vector.id}: composed ${pack} must not be empty`);
        }
        if (versions.some((value, index) => index > 0 && versions[index - 1] >= value)) {
          problems.push(
            `${vector.id}: composed ${pack} is not deduplicated and sorted ascending`,
          );
        }
      }
    }
    // The union is independent of peer order: vectors carrying the same peer
    // set in another order must publish the same composed member.
    const byPeerSet = new Map<string, Vector[]>();
    for (const vector of family) {
      if (!Array.isArray(vector.peers)) {
        continue;
      }
      const peerSet = vector.peers
        .map(
          (peer: unknown) =>
            `${String((peer as Record<string, unknown>).peer_id)}:${JSON.stringify(
              (peer as Record<string, unknown>).module_packs ?? null,
            )}`,
        )
        .sort()
        .join("|");
      byPeerSet.set(peerSet, [...(byPeerSet.get(peerSet) ?? []), vector]);
    }
    for (const group of byPeerSet.values()) {
      if (group.length < 2) {
        continue;
      }
      const [first, ...rest] = group;
      for (const vector of rest) {
        if (
          JSON.stringify(canonicalComposed(vector.expect.module_packs)) !==
          JSON.stringify(canonicalComposed(first.expect.module_packs))
        ) {
          problems.push(
            `${vector.id}: peer-order permutation of ${first.id} disagrees`,
          );
        }
      }
    }
    expect(problems).toEqual([]);
  });

  it("shapes routing vectors as full-manifest candidates with one outcome", () => {
    const family = vectorsOf("routing");
    expect(family.length).toBeGreaterThan(0);
    const problems: string[] = [];
    for (const vector of family) {
      if (typeof vector.op !== "string" || vector.op.length === 0) {
        problems.push(`${vector.id}: op`);
      }
      if (!isPlainObject(vector.payload)) {
        problems.push(`${vector.id}: payload`);
      }
      if (!Array.isArray(vector.candidates) || vector.candidates.length === 0) {
        problems.push(`${vector.id}: candidates`);
        continue;
      }
      vector.candidates.forEach((candidate: unknown, index: number) => {
        if (!isPlainObject(candidate) || typeof candidate.peer_id !== "string") {
          problems.push(`${vector.id}: candidates[${index}].peer_id`);
          return;
        }
        if (!isPlainObject(candidate.manifest)) {
          problems.push(`${vector.id}: candidates[${index}].manifest`);
          return;
        }
        for (const member of MANIFEST_MEMBERS) {
          if (!(member in candidate.manifest)) {
            problems.push(
              `${vector.id}: candidates[${index}].manifest.${member}`,
            );
          }
        }
        // An advertisement is any exact integer in [0, MAX_SCHEMA_VERSION];
        // the [1, MAX_SCHEMA_VERSION] gate applies only to requirement pairs.
        if (
          "module_packs" in candidate.manifest &&
          !isPackMap(candidate.manifest.module_packs)
        ) {
          problems.push(
            `${vector.id}: candidates[${index}].manifest.module_packs`,
          );
        }
      });
      problems.push(...requirementProblems(vector));
      const hasSelect = "select" in vector.expect;
      const hasReject = "reject" in vector.expect;
      if (hasSelect === hasReject) {
        problems.push(`${vector.id}: expect needs exactly one of select/reject`);
        continue;
      }
      if (hasSelect) {
        if (typeof vector.expect.select !== "string") {
          problems.push(`${vector.id}: expect.select`);
        }
        continue;
      }
      problems.push(...rejectionProblems(vector));
    }
    expect(problems).toEqual([]);
  });

  it("shapes older_peer vectors as one closed-schema outcome", () => {
    const family = vectorsOf("older_peer");
    expect(family.length).toBeGreaterThan(0);
    const problems: string[] = [];
    for (const vector of family) {
      if (!isPlainObject(vector.manifest)) {
        problems.push(`${vector.id}: manifest`);
      }
      const outcomes = OLDER_PEER_OUTCOMES.filter(
        (key) => key in vector.expect,
      );
      if (outcomes.length !== 1) {
        problems.push(`${vector.id}: expect needs exactly one outcome`);
        continue;
      }
      const [outcome] = outcomes;
      const value = vector.expect[outcome];
      if (outcome === "declared_packs") {
        if (!isDeclaredPacks(value)) {
          problems.push(`${vector.id}: expect.declared_packs`);
        }
        continue;
      }
      const pinned =
        outcome === "closed_schema_without_member"
          ? "reject"
          : "accepts-and-caches";
      if (value !== pinned) {
        problems.push(`${vector.id}: expect.${outcome}`);
      }
    }
    expect(problems).toEqual([]);
  });

  it("shapes adapter vectors as an optional member mapped to three Pack arrays", () => {
    const family = vectorsOf("adapter");
    expect(family.length).toBeGreaterThan(0);
    const problems: string[] = [];
    for (const vector of family) {
      if ("module_packs" in vector && !isPackMap(vector.module_packs)) {
        problems.push(`${vector.id}: module_packs`);
      }
      if (!isDeclaredPacks(vector.expect.declared_packs)) {
        problems.push(`${vector.id}: expect.declared_packs`);
      }
    }
    expect(problems).toEqual([]);
  });

  it("shapes no_duplication vectors as extensions outcome pairs", () => {
    const family = vectorsOf("no_duplication");
    expect(family.length).toBeGreaterThan(0);
    const problems: string[] = [];
    for (const vector of family) {
      if (!isPlainObject(vector.extensions)) {
        problems.push(`${vector.id}: extensions`);
      }
      if ("module_packs" in vector && !isPackMap(vector.module_packs)) {
        problems.push(`${vector.id}: module_packs`);
      }
      if (vector.expect.ok === true) {
        if ("reject" in vector.expect) {
          problems.push(`${vector.id}: expect carries ok and reject`);
        }
        continue;
      }
      const reject = vector.expect.reject;
      if (!isPlainObject(reject)) {
        problems.push(`${vector.id}: expect.ok or expect.reject`);
        continue;
      }
      if (reject.reason !== "duplicate_module_packs") {
        problems.push(`${vector.id}: expect.reject.reason`);
      }
      if (reject.field !== "extensions") {
        problems.push(`${vector.id}: expect.reject.field`);
      }
      for (const member of ["namespace", "key"]) {
        const value = reject[member];
        if (typeof value !== "string" || value.length === 0) {
          problems.push(`${vector.id}: expect.reject.${member}`);
        }
      }
    }
    expect(problems).toEqual([]);
  });

  it("shapes hello vectors as golden keys and pins no bytes here", () => {
    const family = vectorsOf("hello");
    expect(family.length).toBeGreaterThan(0);
    const problems: string[] = [];
    for (const vector of family) {
      const branch = HELLO_GOLDEN_BRANCHES[String(vector.golden)];
      if (typeof vector.golden !== "string" || branch === undefined) {
        problems.push(`${vector.id}: golden ${String(vector.golden)}`);
      } else if (vector.covers.length !== 1 || vector.covers[0] !== branch) {
        problems.push(`${vector.id}: golden ${vector.golden} must cover ${branch}`);
      }
      if (!isPlainObject(vector.expect)) {
        problems.push(`${vector.id}: expect must be an object`);
        continue;
      }
      if (Object.keys(vector.expect).length !== 0) {
        problems.push(`${vector.id}: expect duplicates the golden SSOT`);
      }
    }
    expect(problems).toEqual([]);
  });
});
