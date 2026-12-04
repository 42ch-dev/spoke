// Schema boundary pins for the optional `module_packs` manifest member.
//
// `HostCapabilityManifest.module_packs` advertises the stored Narrative Pack
// versions a host interprets: only the three Pack ids are allowed as keys,
// every key is optional, and every value is an exact integer array in
// [0, 2^53-1]. These cases validate real instances against the hand-authored
// schema, so a schema regression fails before codegen.

import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import Ajv from "ajv";

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const SCHEMAS_ROOT = join(REPO_ROOT, "schemas");
const MANIFEST_ID =
  "https://spoke42.invalid/schemas/data/host-capability-manifest.schema.json";
const VERSION_MAX = 9_007_199_254_740_991;

function collectSchemas(dir) {
  return readdirSync(dir).flatMap((entry) => {
    const fullPath = join(dir, entry);
    if (statSync(fullPath).isDirectory()) {
      return collectSchemas(fullPath);
    }
    return entry.endsWith(".schema.json") ? [fullPath] : [];
  });
}

const AjvClass = Ajv.default ?? Ajv;
const schemaDocuments = collectSchemas(SCHEMAS_ROOT).map((file) =>
  JSON.parse(readFileSync(file, "utf8")),
);
const ajv = new AjvClass({
  allErrors: true,
  strict: false,
  validateFormats: false,
});
for (const schema of schemaDocuments) {
  ajv.addSchema(schema);
}
const validateManifest = ajv.getSchema(MANIFEST_ID);
assert.ok(validateManifest, "manifest schema compiles");

// The closed-schema branch an older peer enforces: the same schema as shipped
// before the member existed.
const closedAjv = new AjvClass({
  allErrors: true,
  strict: false,
  validateFormats: false,
});
for (const schema of schemaDocuments) {
  if (schema.$id !== MANIFEST_ID) {
    closedAjv.addSchema(schema);
  }
}
const legacySchema = structuredClone(
  schemaDocuments.find((schema) => schema.$id === MANIFEST_ID),
);
delete legacySchema.properties.module_packs;
const validateLegacyManifest = closedAjv.compile(legacySchema);

function manifest(extra = {}) {
  return {
    schema_version: 1,
    host_id: "host_tw_alpha",
    roles: ["data-store"],
    capabilities: ["spoke-connect"],
    namespaces: ["toy_world"],
    extensions: {},
    ...extra,
  };
}

function assertValid(validate, instance, label) {
  assert.equal(validate(instance), true, `${label}: ${JSON.stringify(validate.errors)}`);
}

function assertInvalid(validate, instance, label) {
  assert.equal(validate(instance), false, `${label} must be refused`);
}

test("an absent module_packs member is valid and unchanged", () => {
  assertValid(validateManifest, manifest(), "absent member");
});

test("the three Pack ids accept exact integer arrays in [0, 2^53-1]", () => {
  for (const [label, packs] of [
    ["participant", { participant: [1] }],
    ["dyadic", { dyadic: [2] }],
    ["shared", { shared: [2] }],
    ["empty arrays opt out", { participant: [], dyadic: [], shared: [] }],
    ["zero is advertised", { participant: [0, 2], dyadic: [0] }],
    [
      "duplicates and unsorted order preserved",
      { participant: [2, 2, 1], dyadic: [21, 3, 3], shared: [] },
    ],
    [
      "all three Pack ids together",
      { participant: [1], dyadic: [2], shared: [2] },
    ],
    ["the upper bound", { shared: [VERSION_MAX] }],
  ]) {
    assertValid(validateManifest, manifest({ module_packs: packs }), label);
  }
});

test("non-integer values are refused", () => {
  for (const [label, packs] of [
    ["fraction", { participant: [1.5] }],
    ["string", { participant: ["1"] }],
    ["null", { dyadic: [null] }],
    ["boolean", { shared: [true] }],
    ["mixed array", { participant: [1, "2"] }],
    ["scalar value", { participant: 1 }],
  ]) {
    assertInvalid(validateManifest, manifest({ module_packs: packs }), label);
  }
});

test("negative and above-maximum versions are refused", () => {
  for (const [label, packs] of [
    ["negative", { participant: [-1] }],
    ["negative in dyadic", { dyadic: [-2] }],
    ["above maximum", { shared: [9007199254740992] }],
    ["one above maximum", { participant: [VERSION_MAX + 1] }],
  ]) {
    assertInvalid(validateManifest, manifest({ module_packs: packs }), label);
  }
});

test("only the three Pack ids are allowed as keys", () => {
  for (const key of ["Participant", "participant ", "traits", ""]) {
    assertInvalid(
      validateManifest,
      manifest({ module_packs: { [key]: [1] } }),
      `unknown key ${JSON.stringify(key)}`,
    );
  }
});

test("module_packs is a closed object and the manifest stays closed", () => {
  assertInvalid(
    validateManifest,
    manifest({ module_packs: { participant: [1], extra: [2] } }),
    "extra module_packs key",
  );
  assertInvalid(
    validateManifest,
    manifest({ module_packs: [1] }),
    "non-object module_packs",
  );
  assertInvalid(
    validateManifest,
    manifest({ unexpected: true }),
    "unknown top-level member",
  );
});

test("a manifest carrying module_packs is refused by the closed schema without it", () => {
  assertValid(validateLegacyManifest, manifest(), "legacy baseline");
  assertInvalid(
    validateLegacyManifest,
    manifest({
      module_packs: { participant: [1], dyadic: [2], shared: [2] },
    }),
    "older-peer closed schema",
  );
});
