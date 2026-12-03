// Schema boundary pins for capability-gated assemble exclusion.
//
// `AssembleRequest.exclude_injected` is a closed array of exact
// `(entry_id, revision)` pairs, and `AssembleEntry.revision` is an optional
// exact integer (never null). These cases validate real instances against the
// hand-authored schemas, so a schema regression fails before codegen.

import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import Ajv from "ajv";

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const SCHEMAS_ROOT = join(REPO_ROOT, "schemas");
const REQUEST_ID = "https://spoke42.invalid/schemas/ops/assemble-request.schema.json";
const PACKET_ID = "https://spoke42.invalid/schemas/data/assemble-packet.schema.json";
const REVISION_MAX = 9_007_199_254_740_992;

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
const ajv = new AjvClass({ allErrors: true, strict: false, validateFormats: false });
for (const file of collectSchemas(SCHEMAS_ROOT)) {
  ajv.addSchema(JSON.parse(readFileSync(file, "utf8")));
}
const validateRequest = ajv.getSchema(REQUEST_ID);
const validatePacket = ajv.getSchema(PACKET_ID);
assert.ok(validateRequest, "assemble request schema compiles");
assert.ok(validatePacket, "assemble packet schema compiles");

function requestWith(pairs) {
  return { scope: { scope_id: "scope_local" }, exclude_injected: pairs };
}

function packetWith(entry) {
  return {
    schema_version: 1,
    packet_id: "pkt_1",
    entries: [entry],
    extensions: {},
  };
}

function entryWithoutRevision() {
  return { entry_id: "ke_mira", entry_type: "character", canonical_name: "Mira" };
}

test("valid exact pairs, duplicates and repeated entry ids are accepted", () => {
  for (const pairs of [
    [{ entry_id: "ke_a", revision: 0 }],
    [{ entry_id: "ke_a", revision: REVISION_MAX }],
    [
      { entry_id: "ke_dup", revision: 1 },
      { entry_id: "ke_dup", revision: 1 },
      { entry_id: "ke_dup", revision: 2 },
    ],
    [],
  ]) {
    assert.ok(validateRequest(requestWith(pairs)), JSON.stringify(validateRequest.errors));
  }
});

test("absent and empty exclusion lists are valid", () => {
  assert.ok(validateRequest({ scope: { scope_id: "scope_local" } }));
  assert.ok(validateRequest(requestWith([])));
});

test("invalid pair shapes are refused", () => {
  for (const [label, pairs] of [
    ["empty entry_id", [{ entry_id: "", revision: 1 }]],
    ["missing entry_id", [{ revision: 1 }]],
    ["missing revision", [{ entry_id: "ke_a" }]],
    ["extra pair member", [{ entry_id: "ke_a", revision: 1, x: 1 }]],
    ["negative revision", [{ entry_id: "ke_a", revision: -1 }]],
    ["fractional revision", [{ entry_id: "ke_a", revision: 1.5 }]],
    ["revision above the ceiling", [{ entry_id: "ke_a", revision: REVISION_MAX + 2 }]],
    ["string revision", [{ entry_id: "ke_a", revision: "2" }]],
    ["null revision", [{ entry_id: "ke_a", revision: null }]],
    ["null list", null],
    ["string list", "ke_a"],
  ]) {
    assert.equal(validateRequest(requestWith(pairs)), false, `${label} must be refused`);
  }
});

test("packet entry revision is optional and never null", () => {
  assert.ok(validatePacket(packetWith(entryWithoutRevision())));
  for (const revision of [0, REVISION_MAX]) {
    assert.ok(validatePacket(packetWith({ ...entryWithoutRevision(), revision })));
  }
  for (const [label, revision] of [
    ["null", null],
    ["negative", -1],
    ["fractional", 1.5],
    ["above the ceiling", REVISION_MAX + 2],
    ["string", "2"],
  ]) {
    assert.equal(
      validatePacket(packetWith({ ...entryWithoutRevision(), revision })),
      false,
      `${label} revision must be refused`,
    );
  }
  assert.equal(
    validatePacket(packetWith({ ...entryWithoutRevision(), revision: 1, x: 1 })),
    false,
    "extra entry member must be refused",
  );
});
