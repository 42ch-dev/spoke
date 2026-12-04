// Schema boundary pins for knowledge.hydrate (spoke-knowledge-view).
//
// The handle set is bounded at 1..1000 and validated whole before any port
// call; examples must keep byte_size equal to the UTF-8 text length so the
// published example is a valid pinned span.

import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import Ajv from "ajv";

import { hoistTitledDefinitions } from "../src/run.mjs";

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const SCHEMAS_ROOT = join(REPO_ROOT, "schemas");
const VIEW_ID = "https://spoke42.invalid/schemas/data/knowledge-view.schema.json";
const REQUEST_ID = "https://spoke42.invalid/schemas/ops/knowledge-hydrate-request.schema.json";
const RESPONSE_ID = "https://spoke42.invalid/schemas/ops/knowledge-hydrate-response.schema.json";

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
const validateResponse = ajv.getSchema(RESPONSE_ID);
const viewSchema = ajv.getSchema(VIEW_ID);
assert.ok(validateRequest, "request schema compiles");
assert.ok(validateResponse, "response schema compiles");
assert.ok(viewSchema, "view schema compiles");

function handle(index) {
  return {
    entry_id: `ke_${index}`,
    revision: 3,
    section_id: `sec_${index}`,
    label: `Section ${index}`,
    byte_size: 0,
  };
}

function request(count) {
  return { handles: Array.from({ length: count }, (_, index) => handle(index)) };
}

function assertRefusedAtHandles(count) {
  assert.equal(validateRequest(request(count)), false, `${count} handles must be refused`);
  const paths = validateRequest.errors.map((error) => error.instancePath);
  assert.ok(paths.includes("/handles"), `${count}-handle errors must name /handles: ${JSON.stringify(validateRequest.errors)}`);
}

test("accepts the 1..1000 handle bounds", () => {
  assert.equal(validateRequest(request(1)), true, "1 handle validates");
  assert.equal(validateRequest(request(1000)), true, "1000 handles validate");
});

test("refuses empty and over-limit sets at /handles", () => {
  assertRefusedAtHandles(0);
  assertRefusedAtHandles(1001);
});

test("published examples are valid and keep the pinned byte size", () => {
  const requestExample = validateRequest.schema.examples[0];
  const responseExample = validateResponse.schema.examples[0];
  assert.equal(validateRequest(requestExample), true, "request example validates");
  assert.equal(validateResponse(responseExample), true, "response example validates");

  const pinned = requestExample.handles[0];
  assert.deepEqual(responseExample.spans[0].handle, pinned, "span echoes the requested handle");

  for (const span of responseExample.spans) {
    assert.equal(
      Buffer.byteLength(span.text, "utf8"),
      span.handle.byte_size,
      `example text ${JSON.stringify(span.text)} must match byte_size`,
    );
  }
});

test("hoist keeps the saved HydrationHandle definition intact", () => {
  const savedDefinition = {
    title: "HydrationHandle",
    type: "object",
    required: ["entry_id", "revision", "section_id", "label", "byte_size"],
    properties: {
      entry_id: { type: "string" },
      revision: { type: "integer" },
      section_id: { type: "string" },
      label: { type: "string" },
      byte_size: { type: "integer" },
    },
  };
  const snapshot = structuredClone(savedDefinition);
  const bundle = {
    $schema: "http://json-schema.org/draft-07/schema#",
    $id: REQUEST_ID,
    title: "KnowledgeHydrateRequest",
    type: "object",
    properties: {
      handles: {
        type: "array",
        items: { $ref: "#/definitions/HydrationHandle" },
      },
      repeated: structuredClone(savedDefinition),
    },
    definitions: { HydrationHandle: savedDefinition },
  };

  hoistTitledDefinitions(bundle, ["HydrationHandle"]);

  assert.deepEqual(bundle.definitions.HydrationHandle, snapshot, "saved definition keeps its fields");
  assert.equal(bundle.definitions.HydrationHandle.$ref, undefined, "saved definition is not a self-ref");
  assert.equal(bundle.properties.repeated.$ref, "#/definitions/HydrationHandle", "inline use site is rewired");
});

test("hoist keeps a definition it inserts before visiting the definitions map", () => {
  const inline = {
    title: "HydrationHandle",
    type: "object",
    required: ["entry_id", "revision", "section_id", "label", "byte_size"],
    properties: {
      entry_id: { type: "string" },
      revision: { type: "integer" },
      section_id: { type: "string" },
      label: { type: "string" },
      byte_size: { type: "integer" },
    },
  };
  // `definitions` is inserted after `properties`, so the clone lands in the map
  // before the walk reaches it.
  const bundle = {
    $schema: "http://json-schema.org/draft-07/schema#",
    $id: REQUEST_ID,
    title: "KnowledgeHydrateRequest",
    type: "object",
    properties: {
      handles: { type: "array", items: structuredClone(inline) },
    },
    definitions: { Unrelated: { type: "string" } },
  };

  hoistTitledDefinitions(bundle, ["HydrationHandle"]);

  assert.deepEqual(bundle.definitions.HydrationHandle, inline, "inserted definition keeps its fields");
  assert.equal(bundle.definitions.HydrationHandle.$ref, undefined, "inserted definition is not a self-ref");
  assert.equal(bundle.properties.handles.items.$ref, "#/definitions/HydrationHandle", "inline use site is rewired");
});
