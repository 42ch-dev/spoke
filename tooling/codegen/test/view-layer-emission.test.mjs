// Transformation coverage for the strict view response layers
// (spoke-knowledge-view).
//
// The hand-authored knowledge-view / assemble-packet schemas keep the canonical
// `layers` tuple and the outline presence conditionals for AJV and receiver
// validation. typify 0.10.1 cannot emit those constructs, so the codegen input
// copy is narrowed to the structural closed l0/l1 array. These pins cover the
// transformation and its isolation; carrier behavior is proven by the typed and
// wire tests, not by generated source spelling.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { normalizeViewLayerEmission } from "../src/run.mjs";

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "../../..");

function readSchema(relPath) {
  return JSON.parse(readFileSync(join(REPO_ROOT, "schemas", relPath), "utf8"));
}

function viewEntry(schema, definition) {
  return schema.definitions[definition];
}

test("strict view schemas keep canonical layers and presence conditionals", () => {
  for (const [relPath, definition] of [
    ["data/knowledge-view.schema.json", "KnowledgeViewEntry"],
    ["data/assemble-packet.schema.json", "AssembleEntry"],
  ]) {
    const entry = viewEntry(readSchema(relPath), definition);
    assert.ok(Array.isArray(entry.properties.layers.items), `${definition} keeps tuple items`);
    assert.equal(entry.properties.layers.items[0].const, "l0");
    assert.equal(entry.properties.layers.items[1].const, "l1");
    assert.ok(Array.isArray(entry.allOf), `${definition} keeps presence conditionals`);
    assert.ok(entry.allOf.every((branch) => branch.if && branch.then));
  }
});

test("the typify input copy narrows only the entry layers shape", () => {
  for (const [relPath, definition] of [
    ["data/knowledge-view.schema.json", "KnowledgeViewEntry"],
    ["data/assemble-packet.schema.json", "AssembleEntry"],
  ]) {
    const schema = readSchema(relPath);
    const normalized = normalizeViewLayerEmission(schema);
    assert.equal(normalized, 1);
    const entry = viewEntry(schema, definition);
    assert.deepEqual(entry.properties.layers.items, { type: "string", enum: ["l0", "l1"] });
    assert.equal(entry.properties.layers.minItems, 1);
    assert.equal(entry.properties.layers.uniqueItems, true);
    assert.equal("allOf" in entry, false, "conditionals are not emitted to typify");
    assert.ok(entry.properties.outline, "sibling members survive normalization");
    assert.ok(entry.properties.summary || relPath.includes("assemble-packet"));
  }
});

test("non-view schemas are untouched by the view layer normalization", () => {
  const schema = readSchema("data/knowledge-entry.schema.json");
  const before = JSON.stringify(schema);
  assert.equal(normalizeViewLayerEmission(schema), 0);
  assert.equal(JSON.stringify(schema), before);
});
