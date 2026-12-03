# Knowledge ops contract vectors

`assemble-exclusion-vectors.json` is the shared, provider-neutral corpus for
candidate revisions, section handles, knowledge views, exact injected-entry
exclusion, ordering, capability composition, capability refusal, and
peer-admitted assemble scope. TypeScript and Rust consumers use the same vector
IDs and expected outcomes.

The file is contract data rather than a runtime request or response schema.
`subjects` and `section_catalogs` seed a consumer; `expected` names the
observable result. `outline_from_catalog` and `handles_from_catalog` are
fixture references, not wire members. `cognition_projection` is opaque fixture
JSON compared for equality; this corpus does not define a new cognition shape.
`expected.paths` separates Connect responder provider calls from Rust raw-node
handler calls. `authorization_observations` records authorization and
disclosure for every in-scope candidate before exclusion, independently of
surviving entries. Composition `entry_members` includes the baseline `snippet`.

## Decision sources

| Vector group | Frozen decision | Sources |
| --- | --- | --- |
| `candidate-revision` | Q1 | Compass D9/D14; assemble-exclusion ADR § Decision and § Verified behavior; knowledge-view ADR § Wire shape; `I-000211` (1); `I-000212` |
| `exclusion-pairs` | Q1/Q4 | Compass D9/D10; assemble-exclusion ADR § Decision and § Verified behavior; `I-000211` (1)/(4); `I-000212` |
| `exclusion-scope` | Q4 | Compass D10; assemble-exclusion ADR § Decision and § Verified behavior; `I-000211` (4); `I-000212` |
| `view-shape` | Q3 | Compass D12; knowledge-view ADR § Wire shape, § Section-less entries, and § Two refusals, two envelopes; `I-000211` (3) |
| `section-handles` | Q2 | Compass D11; knowledge-view ADR § Wire shape, § Handle identity, and § Section-less entries; `I-000211` (2) |
| `ordering` | Q1/Q4 | Compass D9/D10/D14; assemble-exclusion ADR § Decision; `I-000211` (1)/(4); `I-000212` |
| `capability-composition` | Q1/Q3 | Compass D9/D12/D14; the assemble-exclusion and knowledge-view composition tables; `I-000211` (1)/(3); `I-000212` |
| `connect-capability-gate` | Q4 | Compass D10/D13; assemble-exclusion ADR § Decision and § Verified behavior; `I-000211` (4); `I-000212` |
| `connect-scope-admission` | Q4 | Compass D10/D13; assemble-exclusion ADR § Decision and § Verified behavior; `I-000211` (4); `I-000212` |

## Determinism rules

- Vector IDs are stable and unique; expected outcomes contain no timestamps,
  generated identifiers, provider names, or environment-dependent values.
- Candidate order is significant for `max_entries`; exclusion preserves the
  surviving order.
- `byte_size` is measured in UTF-8 bytes, `byte_range` is half-open, and
  `digest` is SHA-256 over the exact section bytes.
- L1 includes L0: singleton `["l1"]` is accepted and normalized to
  `["l0", "l1"]`; view `layers` are canonical `["l0"]` or `["l0", "l1"]`
  regardless of request order, and `outline` is present exactly when L1 is requested.
- Connect vectors use valid scoped requests. `expected.paths` records provider
  calls for the responder path and raw-handler calls for the Rust raw-node
  path; a capability refusal records zero calls on both paths.
- Shape validation of the full raw request precedes every payload-dependent
  conjunct on both Connect paths; ownership runs before cognition, cognition
  before exclusion, and all of them run before admission or handler activity. A
  malformed pair or field is `INVALID_INPUT` with zero provider and raw-handler
  calls even when an exclusion or cognition capability is absent
  (`connect.exclusion.invalid-input-cognition`); a shape-valid cognition
  selection without `spoke-cognition` is `capability_missing` with zero calls
  (`connect.cognition.capability-missing`). Shape-first is an `assemble` rule;
  other ops keep their own serving order.
- `details.capability` is `spoke-assemble-exclusion` whenever exclusion is
  active, otherwise `spoke-knowledge-view` when view is active. The attribution
  is fixed so both language stacks sign the same detail.
- `max_entries` stays an advisory wire hint. `ordering.max-entries-*` bind the
  reference builder/responder truncation guarantee, not arbitrary host
  behavior, because v0.1 conformance does not prescribe assembly.
- Assemble scope vectors describe the authenticated peer's admitted scope: a
  declared scope outside admission is `NOT_AUTHORIZED` before any port read.
  A matching selector still narrows: the effective scope passed to the baseline
  port is the admitted authority intersected with the request, so a wider
  request entry set yields only admitted entries
  (`connect.scope.matching-selector-narrowing`). The Rust raw node's configured
  handler owns admission, so those vectors bind the composed responder path only.
- `composition.both-view-request` names its requested L0/L1 layer set, so
  `outline` presence is derivable from the request rather than from the
  expected output.
- Authorization observations cover every in-scope candidate before exclusion,
  so an unauthorized in-scope target remains observable even when its exact
  pair would otherwise remove it.

## Parity harnesses

Both stacks execute the corpus against their landed implementations and
assert the frozen `expected` outcomes, so TypeScript and Rust sign the same
canonical result per vector id:

- `packages/spoke-operations/src/assemble/assemble-exclusion-vectors.test.ts`
  and `crates/spoke-operations/src/adapter/orchestrate.rs`
  (`assemble_exclusion_vectors` test module) run the 24 `assemble`-surface
  vectors through `orchestrateAssemble` / `orchestrate_assemble`.
- `packages/spoke-connect-ts/tests/remote/responder.test.ts` and
  `crates/spoke-connect/tests/remote_loopback.rs` run the 11 Connect-surface
  vectors through the responder; the `remote-adapter` vector runs through
  each stack's `RemoteAdapter`.
- `crates/spoke-connect/src/node.rs`
  (`assemble_exclusion_connect_vectors_match_the_raw_node_gate`) runs the 7
  `connect`-surface vectors through the Rust raw-node gate and asserts the
  `rust.raw-node` call counts.

The 17 M4 knowledge-view vectors (`knowledge.get` / `knowledge.list`, plus
`view.l2.assemble` and `composition.both-view-request`) execute in the same two
operations harness files through `validateKnowledgeViewRequest` /
`projectKnowledgeViewEntry` and `buildAssemblePacket` (TS), and
`validate_knowledge_view_request` / `project_knowledge_view_entry` plus
`build_assemble_packet` (Rust). The validator below owns the required-ID and
structure checks for the whole corpus; each harness only guards its own
executable surface — the operations harnesses assert the
executable/view/Connect partition, and the Connect harnesses assert their
per-surface vector counts — so a surface reassignment fails loudly without
duplicating the validator's missing-ID check.

## Scoped validation

Run from the repository root:

```bash
node --input-type=module <<'NODE'
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const fixture = JSON.parse(
  readFileSync('fixtures/knowledge-ops/assemble-exclusion-vectors.json', 'utf8'),
);
assert.equal(fixture.fixture, 'assemble-exclusion');
assert.equal(fixture.version, 1);
assert.ok(Array.isArray(fixture.vectors));

const ids = fixture.vectors.map((vector) => vector.id);
assert.equal(new Set(ids).size, ids.length);
const groups = [...new Set(fixture.vectors.map((vector) => vector.group))].sort();
assert.deepEqual(Object.keys(fixture.groups).sort(), groups);

const byId = new Map(fixture.vectors.map((vector) => [vector.id, vector]));
const requiredIds = [
  'revision.present.exclusion',
  'revision.present.view',
  'revision.absent.exclusion',
  'revision.absent.view',
  'revision.absent.both',
  'revision.absent.baseline',
  'revision.absent.connect',
  'revision.malformed-success.client',
  'revision.zero.exact',
  'exclusion.exact',
  'exclusion.stale-lower',
  'exclusion.stale-higher',
  'exclusion.duplicate',
  'exclusion.mixed-revisions',
  'exclusion.mixed-stale',
  'exclusion.unauthorized-noop',
  'exclusion.nonexistent-noop',
  'exclusion.out-of-scope-noop',
  'view.get.l0',
  'view.get.l1',
  'view.get.singleton-l1',
  'view.list.l1',
  'view.sectionless.l1',
  'view.l2.get',
  'view.l2.list',
  'view.l2.assemble',
  'view.invalid.empty',
  'view.invalid.duplicate',
  'view.invalid.unknown',
  'sections.utf8.consistency',
  'sections.utf8.zero-length',
  'sections.rangeless',
  'ordering.authorization-before-exclusion',
  'ordering.cognition-baseline',
  'ordering.cognition-with-exclusion',
  'ordering.max-entries-baseline',
  'ordering.max-entries-after-exclusion',
  'ordering.absent-revision-before-truncation',
  'composition.neither',
  'composition.exclusion-only',
  'composition.view-only',
  'composition.both',
  'composition.both-view-request',
  'connect.exclusion.capability-missing',
  'connect.exclusion.invalid-input',
  'connect.exclusion.invalid-input-cognition',
  'connect.exclusion.absent-baseline',
  'connect.exclusion.empty-baseline',
  'connect.exclusion.capability-present',
  'connect.cognition.capability-missing',
  'connect.scope.out-of-admission-baseline',
  'connect.scope.out-of-admission-exclusion',
  'connect.scope.matching-selector-narrowing',
];
for (const id of requiredIds) assert.ok(byId.has(id), `missing vector: ${id}`);

for (const vector of fixture.vectors) {
  assert.match(vector.id, /^[a-z0-9]+(?:[.-][a-z0-9]+)+$/);
  assert.ok(fixture.groups[vector.group]);
  assert.equal(typeof vector.expected.success, 'boolean');
  if (vector.expected.success) assert.equal(vector.expected.error, undefined);
  else assert.ok(vector.expected.error?.code);

  for (const subjectId of vector.input.candidate_ids ?? []) {
    assert.ok(fixture.subjects[subjectId], `${vector.id}: unknown subject ${subjectId}`);
  }
  for (const pair of vector.input.exclude_injected ?? []) {
    assert.ok(pair.entry_id.length > 0);
    assert.ok(Number.isInteger(pair.revision));
    assert.ok(pair.revision >= 0 && pair.revision <= 2 ** 53);
  }
  for (const entry of vector.expected.entries ?? []) {
    const subject = fixture.subjects[entry.entry_id];
    if (subject && Object.hasOwn(entry, 'revision')) {
      assert.equal(entry.revision, subject.revision, vector.id);
    }
  }
}

assert.deepEqual(byId.get('revision.absent.exclusion').expected.error, {
  code: 'INVALID_PACKET_INPUT',
  details: {
    entry_id: 'entry-missing-revision',
    field: 'revision',
    capability: 'spoke-assemble-exclusion',
  },
});
assert.deepEqual(byId.get('revision.absent.both').expected.error, {
  code: 'INVALID_PACKET_INPUT',
  details: {
    entry_id: 'entry-missing-revision',
    field: 'revision',
    capability: 'spoke-assemble-exclusion',
  },
});
assert.deepEqual(byId.get('revision.absent.baseline').expected.entries, [
  { entry_id: 'entry-missing-revision' },
]);
assert.deepEqual(byId.get('revision.zero.exact').expected.entries, []);
assert.deepEqual(byId.get('exclusion.duplicate').expected.entries, []);
assert.deepEqual(byId.get('exclusion.stale-lower').expected.entries, [
  { entry_id: 'entry-b', revision: 5 },
]);
assert.deepEqual(byId.get('exclusion.unauthorized-noop').expected.disclosed_entry_ids, ['entry-a']);
assert.deepEqual(byId.get('exclusion.nonexistent-noop').expected.disclosed_entry_ids, ['entry-a']);
assert.deepEqual(byId.get('exclusion.out-of-scope-noop').expected.disclosed_entry_ids, ['entry-a']);
const authorizationObservations = [
  { entry_id: 'entry-a', authorized: true, disclosed: true },
  { entry_id: 'entry-private', authorized: false, disclosed: false },
];
for (const id of ['exclusion.unauthorized-noop', 'ordering.authorization-before-exclusion']) {
  assert.deepEqual(byId.get(id).input.scope_entry_ids, ['entry-a', 'entry-private'], id);
  assert.deepEqual(byId.get(id).expected.authorization_observations, authorizationObservations, id);
}

assert.deepEqual(byId.get('view.get.l0').expected.response.layers, ['l0']);
assert.equal(byId.get('view.get.l0').expected.outline_present, false);
assert.deepEqual(byId.get('view.get.l1').expected.response.layers, ['l0', 'l1']);
assert.equal(byId.get('view.get.l1').expected.outline_present, true);
assert.deepEqual(byId.get('view.get.singleton-l1').input.request.layers, ['l1']);
assert.equal(byId.get('view.get.singleton-l1').expected.bare_response, true);
assert.deepEqual(byId.get('view.get.singleton-l1').expected.response.layers, ['l0', 'l1']);
assert.equal(byId.get('view.get.singleton-l1').expected.outline_present, true);
assert.deepEqual(byId.get('view.sectionless.l1').expected.response.outline, []);
assert.deepEqual(byId.get('view.list.l1').expected.response[0].layers, ['l0', 'l1']);
for (const id of ['view.l2.get', 'view.l2.list', 'view.l2.assemble']) {
  assert.deepEqual(byId.get(id).expected.error, {
    code: 'invalid_input',
    details: { reason: 'unsupported_view_layer', layer: 'l2' },
  });
}
for (const id of ['view.invalid.empty', 'view.invalid.duplicate', 'view.invalid.unknown']) {
  assert.deepEqual(byId.get(id).expected.error, { code: 'INVALID_INPUT' });
}

const catalogs = new Map(fixture.section_catalogs.map((catalog) => [catalog.id, catalog]));
for (const catalog of catalogs.values()) {
  const canonical = Buffer.from(catalog.canonical_utf8, 'utf8');
  for (const section of catalog.sections) {
    const bytes = Buffer.from(section.text, 'utf8');
    assert.equal(section.byte_size, bytes.length, `${catalog.id}/${section.section_id}`);
    assert.ok(section.section_id.length > 0);
    assert.ok(section.label.length > 0);
    if (section.byte_range) {
      const { start, end } = section.byte_range;
      assert.ok(Number.isInteger(start) && Number.isInteger(end));
      assert.ok(start >= 0 && start <= end && end <= canonical.length);
      assert.equal(end - start, section.byte_size);
      assert.deepEqual(canonical.subarray(start, end), bytes);
    }
    if (section.digest) {
      assert.deepEqual(section.digest, {
        algorithm: 'sha256',
        value: createHash('sha256').update(bytes).digest('hex'),
      });
    }
  }
}
assert.equal(byId.get('sections.utf8.consistency').expected.handle_count, catalogs.get('utf8-r4').sections.length);
assert.equal(byId.get('sections.utf8.consistency').expected.canonical_utf8_byte_length, Buffer.byteLength(catalogs.get('utf8-r4').canonical_utf8, 'utf8'));
assert.deepEqual(byId.get('sections.utf8.zero-length').expected.byte_range, { start: 8, end: 8 });
assert.equal(byId.get('sections.rangeless').expected.byte_range_present, false);

assert.deepEqual(
  byId.get('ordering.cognition-baseline').expected.cognition_projection,
  byId.get('ordering.cognition-with-exclusion').expected.cognition_projection,
);
assert.deepEqual(
  byId.get('ordering.max-entries-baseline').expected.entries.map((entry) => entry.entry_id),
  ['entry-a', 'entry-b'],
);
assert.deepEqual(
  byId.get('ordering.max-entries-after-exclusion').expected.entries.map((entry) => entry.entry_id),
  ['entry-b', 'entry-c'],
);
assert.equal(byId.get('ordering.absent-revision-before-truncation').expected.success, false);

for (const [id, count] of [
  ['composition.neither', 0],
  ['composition.exclusion-only', 1],
  ['composition.view-only', 1],
  ['composition.both', 1],
  ['composition.both-view-request', 1],
]) {
  assert.equal(byId.get(id).expected.revision_count, count, id);
  assert.equal(byId.get(id).expected.snippet, 'Alpha summary', id);
  assert.ok(byId.get(id).expected.entry_members.includes('snippet'), id);
}
assert.equal(byId.get('composition.both-view-request').expected.view_fields_present, true);
assert.deepEqual(byId.get('composition.both-view-request').input.view_layers, ['l0', 'l1']);
assert.deepEqual(byId.get('composition.both-view-request').expected.layers, ['l0', 'l1']);

const connectIds = [
  'connect.exclusion.capability-missing',
  'connect.exclusion.absent-baseline',
  'connect.exclusion.empty-baseline',
  'connect.exclusion.capability-present',
];
for (const id of connectIds) {
  const vector = byId.get(id);
  assert.equal(vector.surface, 'connect', id);
  assert.deepEqual(vector.input.request.scope, {
    scope_id: 'fixture-scope',
    entry_ids: ['entry-a'],
  }, id);
  assert.deepEqual(Object.keys(vector.expected.paths).sort(), ['connect.responder', 'rust.raw-node'], id);
}
const gate = byId.get('connect.exclusion.capability-missing').expected;
assert.deepEqual(gate.error, { code: 'capability_missing' });
assert.deepEqual(gate.paths['connect.responder'], { provider_calls: 0, raw_handler_calls: 0 });
assert.deepEqual(gate.paths['rust.raw-node'], { provider_calls: 0, raw_handler_calls: 0 });
const invalidExclusion = byId.get('connect.exclusion.invalid-input').expected;
assert.deepEqual(invalidExclusion.error, { code: 'INVALID_INPUT' });
assert.equal(invalidExclusion.partial_result, false);
for (const path of ['connect.responder', 'rust.raw-node']) {
  assert.deepEqual(invalidExclusion.paths[path], { provider_calls: 0, raw_handler_calls: 0 }, path);
}
for (const id of ['connect.scope.out-of-admission-baseline', 'connect.scope.out-of-admission-exclusion']) {
  const vector = byId.get(id);
  assert.equal(vector.group, 'connect-scope-admission', id);
  assert.equal(vector.input.admission_scope.scope_id, 'fixture-scope', id);
  assert.notEqual(vector.input.request.scope.scope_id, vector.input.admission_scope.scope_id, id);
  assert.deepEqual(vector.expected.error, { code: 'NOT_AUTHORIZED' }, id);
  assert.deepEqual(vector.expected.paths, {
    'connect.responder': { provider_calls: 0, raw_handler_calls: 0 },
  }, id);
}
const mixedFault = byId.get('connect.exclusion.invalid-input-cognition');
assert.equal(mixedFault.input.request.scope.cognition.view, 'recorded_at');
assert.deepEqual(mixedFault.expected.error, { code: 'INVALID_INPUT' });
assert.equal(mixedFault.expected.partial_result, false);
for (const path of ['connect.responder', 'rust.raw-node']) {
  assert.deepEqual(mixedFault.expected.paths[path], { provider_calls: 0, raw_handler_calls: 0 }, path);
}
const cognitionGate = byId.get('connect.cognition.capability-missing');
assert.equal(cognitionGate.input.request.scope.cognition.view, 'recorded_at');
assert.deepEqual(cognitionGate.expected.error, { code: 'capability_missing' });
assert.equal(cognitionGate.expected.partial_result, false);
for (const path of ['connect.responder', 'rust.raw-node']) {
  assert.deepEqual(cognitionGate.expected.paths[path], { provider_calls: 0, raw_handler_calls: 0 }, path);
}
const narrowing = byId.get('connect.scope.matching-selector-narrowing');
assert.equal(narrowing.input.admission_scope.scope_id, narrowing.input.request.scope.scope_id);
assert.deepEqual(narrowing.input.request.scope.entry_ids, ['entry-a', 'entry-b']);
assert.deepEqual(narrowing.expected.served_scope, { scope_id: 'fixture-scope', entry_ids: ['entry-a'] });
assert.deepEqual(narrowing.expected.entries, [{ entry_id: 'entry-a' }]);
assert.deepEqual(narrowing.expected.paths, {
  'connect.responder': { provider_calls: 1, raw_handler_calls: 0 },
});
for (const id of ['connect.exclusion.absent-baseline', 'connect.exclusion.empty-baseline', 'connect.exclusion.capability-present']) {
  assert.deepEqual(byId.get(id).expected.paths['connect.responder'], { provider_calls: 1, raw_handler_calls: 0 }, id);
  assert.deepEqual(byId.get(id).expected.paths['rust.raw-node'], { provider_calls: 0, raw_handler_calls: 1 }, id);
}

console.log(`OK: ${fixture.vectors.length} vectors across ${groups.length} groups; UTF-8 handles and scoped expectations verified`);
NODE
```

Expected output:

```text
OK: 53 vectors across 9 groups; UTF-8 handles and scoped expectations verified
```
