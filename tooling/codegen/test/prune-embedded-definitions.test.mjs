// Regression test: a definition inlined from a subpath ref may itself reference
// another definition in the same embedded map. The prune must keep that target
// reachable instead of deleting it and leaving a dangling $ref.
import { test } from "node:test";
import assert from "node:assert/strict";
import { pruneEmbeddedDocumentDefinitions } from "../src/run.mjs";

test("prune retains definitions referenced by an inlined subpath target", () => {
  const prefix = "#/properties/embedded/definitions";
  const bundle = {
    properties: {
      embedded: {
        properties: {
          copy: { $ref: `${prefix}/Holder/properties/nested` },
        },
        definitions: {
          Holder: {
            properties: {
              nested: { $ref: `${prefix}/Deep/properties/leaf` },
            },
          },
          Deep: {
            properties: {
              leaf: { $ref: `${prefix}/Leaf` },
            },
          },
          Leaf: { type: "string" },
          Unused: { type: "integer" },
        },
      },
    },
  };

  pruneEmbeddedDocumentDefinitions(bundle);

  const embedded = bundle.properties.embedded;
  assert.deepEqual(embedded.properties.copy, {
    $ref: `${prefix}/Deep/properties/leaf`,
  });
  assert.deepEqual(embedded.definitions.Deep.properties.leaf, {
    $ref: `${prefix}/Leaf`,
  });
  assert.deepEqual(embedded.definitions.Leaf, { type: "string" });
  assert.equal(embedded.definitions.Holder, undefined);
  assert.equal(embedded.definitions.Unused, undefined);
});
