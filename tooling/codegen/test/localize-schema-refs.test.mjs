// Regression test for self-reference localization (DEBT-01): a schema's absolute
// $ref back to itself must stay intra-document, so json-schema-to-typescript
// resolves the named definition instead of emitting a dead `<Name>1` twin.
import { test } from "node:test";
import assert from "node:assert/strict";
import { localizeSchemaRefs } from "../src/run.mjs";

const SELF = "narrative/fixture.schema.json";
const BASE = "https://spoke42.invalid/schemas/";

test("absolute self-refs become intra-document; other refs keep a file part", () => {
  const doc = {
    properties: {
      self: { $ref: `${BASE}${SELF}#/definitions/Inner` },
      other: { $ref: `${BASE}narrative/other.schema.json#/definitions/Shared` },
      bare: { $ref: `${BASE}${SELF}` },
    },
    definitions: { Inner: { type: "string" } },
  };

  localizeSchemaRefs(doc, SELF);

  assert.equal(doc.properties.self.$ref, "#/definitions/Inner");
  assert.equal(doc.properties.bare.$ref, "#");
  assert.equal(doc.properties.other.$ref, "./other.schema.json#/definitions/Shared");
});

test("annotated self-refs at a usage site fold annotations onto an allOf branch", () => {
  const doc = {
    properties: {
      inner: { $ref: `${BASE}${SELF}#/definitions/Inner`, description: "usage note" },
    },
    definitions: {
      Inner: { type: "string" },
      // Definitions keep their own name; no allOf rewrite is needed there.
      Outer: {
        properties: {
          inner: { $ref: `${BASE}${SELF}#/definitions/Inner`, description: "nested note" },
        },
      },
    },
  };

  localizeSchemaRefs(doc, SELF);

  assert.deepEqual(doc.properties.inner, {
    allOf: [{ $ref: "#/definitions/Inner" }],
    description: "usage note",
  });
  assert.deepEqual(doc.definitions.Outer.properties.inner, {
    $ref: "#/definitions/Inner",
    description: "nested note",
  });
});
