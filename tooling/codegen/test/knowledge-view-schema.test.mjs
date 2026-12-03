// Schema boundary pins for the capability-gated knowledge view surface
// (spoke-knowledge-view).
//
// `KnowledgeViewRequest` is a non-empty, unique layer set; `KnowledgeViewEntry`
// is the canonical L0/L1 response shape; `HydrationHandle` pins a section at a
// revision; and `AssembleRequest.knowledge_view` / `AssembleEntry`
// `summary|layers|outline` carry the same meanings on assemble. These cases
// validate real instances against the hand-authored schemas, so a schema
// regression fails before codegen.

import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import Ajv from "ajv";

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const SCHEMAS_ROOT = join(REPO_ROOT, "schemas");
const VIEW_ID = "https://spoke42.invalid/schemas/data/knowledge-view.schema.json";
const REQUEST_ID = "https://spoke42.invalid/schemas/ops/assemble-request.schema.json";
const PACKET_ID = "https://spoke42.invalid/schemas/data/assemble-packet.schema.json";
const REVISION_MAX = 9_007_199_254_740_992;
const DIGEST = "a".repeat(64);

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

const validateRequestView = ajv.compile({ $ref: VIEW_ID });
const validateEntry = ajv.compile({ $ref: `${VIEW_ID}#/definitions/KnowledgeViewEntry` });
const validateHandle = ajv.compile({ $ref: `${VIEW_ID}#/definitions/HydrationHandle` });
const validateAssembleRequest = ajv.getSchema(REQUEST_ID);
const validatePacket = ajv.getSchema(PACKET_ID);
assert.ok(validateAssembleRequest, "assemble request schema compiles");
assert.ok(validatePacket, "assemble packet schema compiles");

function viewRequest(layers) {
  return { layers };
}

function entry(overrides = {}) {
  return {
    entry_id: "ke_mira",
    entry_type: "character",
    canonical_name: "Mira",
    revision: 3,
    layers: ["l0"],
    ...overrides,
  };
}

function handle(overrides = {}) {
  return {
    entry_id: "ke_mira",
    revision: 3,
    section_id: "sec_backstory",
    label: "Backstory",
    byte_size: 12,
    ...overrides,
  };
}

function assertRefused(validate, value, label) {
  assert.equal(validate(value), false, `${label} must be refused`);
}

test("valid layer sets include singleton, prerequisites and L2 requests", () => {
  for (const layers of [
    ["l0"],
    ["l1"],
    ["l2"],
    ["l0", "l1"],
    ["l1", "l0"],
    ["l0", "l2"],
    ["l0", "l1", "l2"],
  ]) {
    assert.ok(validateRequestView(viewRequest(layers)), JSON.stringify(validateRequestView.errors));
  }
});

test("empty, duplicate, unknown and non-array layer sets are refused", () => {
  for (const [label, value] of [
    ["empty set", viewRequest([])],
    ["duplicate layer", viewRequest(["l0", "l0"])],
    ["duplicate after order", viewRequest(["l1", "l0", "l1"])],
    ["unknown layer", viewRequest(["l3"])],
    ["uppercase layer", viewRequest(["L0"])],
    ["string layers", { layers: "l0" }],
    ["missing layers", {}],
    ["null layers", { layers: null }],
    ["extra request member", { layers: ["l0"], view: "full" }],
  ]) {
    assertRefused(validateRequestView, value, label);
  }
});

test("L0 and L1 entries accept the canonical response shapes", () => {
  assert.ok(validateEntry(entry()), JSON.stringify(validateEntry.errors));
  assert.ok(
    validateEntry(entry({ layers: ["l0", "l1"], outline: [handle()] })),
    JSON.stringify(validateEntry.errors),
  );
  assert.ok(
    validateEntry(entry({ layers: ["l0", "l1"], outline: [], summary: "A cartographer." })),
    "section-less outline [] is valid",
  );
  assert.ok(
    validateEntry(entry({ revision: 0, summary: "" })),
    "revision 0 is a real revision and an empty summary is a present string",
  );
});

test("entry layers are the canonical L0/L1 set and revision is present", () => {
  for (const [label, value] of [
    ["missing revision", entry({ revision: undefined })],
    ["null revision", entry({ revision: null })],
    ["negative revision", entry({ revision: -1 })],
    ["fractional revision", entry({ revision: 1.5 })],
    ["string revision", entry({ revision: "3" })],
    ["revision above the ceiling", entry({ revision: REVISION_MAX + 2 })],
    ["empty layers", entry({ layers: [] })],
    ["duplicate layers", entry({ layers: ["l0", "l0"] })],
    ["L1 alone", entry({ layers: ["l1"] })],
    ["reversed canonical order", entry({ layers: ["l1", "l0"], outline: [] })],
    ["L2 in a response", entry({ layers: ["l0", "l2"] })],
    ["L1 without outline", entry({ layers: ["l0", "l1"] })],
    ["L0 with outline", entry({ layers: ["l0"], outline: [] })],
    ["missing canonical_name", entry({ canonical_name: "" })],
    ["extra entry member", entry({ full_body: "text" })],
  ]) {
    assertRefused(validateEntry, value, label);
  }
});

test("handles pin a revision and section with exact byte facts", () => {
  const minimal = handle();
  assert.ok(validateHandle(minimal), JSON.stringify(validateHandle.errors));
  assert.ok(
    validateHandle(
      handle({
        byte_size: 0,
        byte_range: { start: 0, end: 0 },
        digest: { algorithm: "sha256", value: DIGEST },
      }),
    ),
    "zero-length section and zero-width range are valid",
  );
  assert.ok(
    validateHandle(
      handle({ byte_size: REVISION_MAX, byte_range: { start: 0, end: REVISION_MAX } }),
    ),
    "endpoints stay in the exact-integer domain",
  );

  for (const [label, value] of [
    ["empty section_id", handle({ section_id: "" })],
    ["empty label", handle({ label: "" })],
    ["missing label", handle({ label: undefined })],
    ["missing byte_size", handle({ byte_size: undefined })],
    ["null byte_size", handle({ byte_size: null })],
    ["negative byte_size", handle({ byte_size: -1 })],
    ["fractional byte_size", handle({ byte_size: 1.5 })],
    ["string byte_size", handle({ byte_size: "12" })],
    ["negative start", handle({ byte_range: { start: -1, end: 11 } })],
    ["fractional end", handle({ byte_range: { start: 0, end: 12.5 } })],
    ["range without end", handle({ byte_range: { start: 0 } })],
    ["range with extra member", handle({ byte_range: { start: 0, end: 12, x: 1 } })],
    ["uppercase digest", handle({ digest: { algorithm: "sha256", value: "A".repeat(64) } })],
    ["short digest", handle({ digest: { algorithm: "sha256", value: "a".repeat(63) } })],
    ["unknown digest algorithm", handle({ digest: { algorithm: "sha512", value: DIGEST } })],
    ["empty digest", handle({ digest: {} })],
    ["extra handle member", handle({ mime_type: "text/plain" })],
  ]) {
    assertRefused(validateHandle, value, label);
  }
});

test("assemble request carries knowledge_view as the view layer set", () => {
  const request = (knowledgeView) => ({
    scope: { scope_id: "scope_local" },
    knowledge_view: knowledgeView,
  });
  assert.ok(validateAssembleRequest({ scope: { scope_id: "scope_local" } }));
  assert.ok(
    validateAssembleRequest(request({ layers: ["l0", "l1"] })),
    JSON.stringify(validateAssembleRequest.errors),
  );
  assert.ok(
    validateAssembleRequest(request({ layers: ["l2"] })),
    "L2 is schema-valid; the receiver refuses it",
  );
  for (const [label, knowledgeView] of [
    ["empty layers", { layers: [] }],
    ["duplicate layers", { layers: ["l1", "l1"] }],
    ["unknown layer", { layers: ["l3"] }],
    ["extra member", { layers: ["l0"], depth: 2 }],
  ]) {
    assertRefused(validateAssembleRequest, request(knowledgeView), label);
  }
});

test("assemble entries carry optional summary, layers and outline", () => {
  const packet = (assembleEntry) => ({
    schema_version: 1,
    packet_id: "pkt_1",
    entries: [assembleEntry],
    extensions: {},
  });
  const base = { entry_id: "ke_mira", entry_type: "character", canonical_name: "Mira" };

  assert.ok(validatePacket(packet(base)), JSON.stringify(validatePacket.errors));
  assert.ok(
    validatePacket(
      packet({
        ...base,
        summary: "A cartographer.",
        revision: 3,
        layers: ["l0", "l1"],
        outline: [handle()],
      }),
    ),
    JSON.stringify(validatePacket.errors),
  );
  assert.ok(
    validatePacket(packet({ ...base, revision: 3, layers: ["l0", "l1"], outline: [] })),
    "a section-less entry keeps a present empty outline",
  );

  for (const [label, assembleEntry] of [
    ["L2 in a response", { ...base, layers: ["l2"] }],
    ["empty layers", { ...base, layers: [] }],
    ["duplicate layers", { ...base, layers: ["l0", "l0"] }],
    ["L1 alone", { ...base, revision: 3, layers: ["l1"], outline: [] }],
    ["reversed canonical order", { ...base, revision: 3, layers: ["l1", "l0"], outline: [] }],
    ["view layers without revision", { ...base, layers: ["l0"] }],
    ["L1 layers without outline", { ...base, revision: 3, layers: ["l0", "l1"] }],
    ["L0 layers with outline", { ...base, revision: 3, layers: ["l0"], outline: [] }],
    ["outline without layers", { ...base, revision: 3, outline: [] }],
    ["summary without layers", { ...base, summary: "A cartographer." }],
    ["invalid handle", { ...base, revision: 3, layers: ["l0", "l1"], outline: [handle({ section_id: "" })] }],
    ["extra member", { ...base, summary: "x", body: "text" }],
  ]) {
    assertRefused(validatePacket, packet(assembleEntry), label);
  }
});
