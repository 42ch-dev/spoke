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

`hydration-decision-vectors.json` is the provider-neutral corpus for
`knowledge.hydrate`. Its vectors are frozen here and guarded for structure
only; the landed services execute the same ids later.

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
| `hydrate-shape` | D10 | Compass D10; hydration ADR § Proposal (First-refusal order and dispatch); iteration contract § Handle-set shape |
| `hydrate-capability` | D4/D14 | Compass D4/D14; hydration ADR § Proposal (First-refusal order and dispatch); iteration contract § Port contract and § Refusals and absence |
| `hydrate-authorization` | Hydration ADR | Hydration ADR § Proposal (Authorization at hydration, Provider boundary); iteration contract § Port contract and § Service behavior |
| `hydrate-pinned` | Hydration ADR | Hydration ADR § Proposal (Pinned revision semantics, Generic absence); iteration contract § Refusals and absence |
| `hydrate-fault` | Hydration ADR | Hydration ADR § Proposal (Pinned revision semantics, Whole-request fault rule); iteration contract § Service behavior |
| `hydrate-traversal` | D11 | Compass D11; hydration ADR § Proposal (No implicit traversal, Generic absence); iteration contract § Wire absence carrier |
| `hydrate-connect` | D7/D8/D13/D14 | Compass D7/D8/D13/D14; hydration ADR § Proposal (First-refusal order, Client verification); iteration contract § Connect contract |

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

### Hydration corpus rules

- Single corpus (Compass D12): `hydration-decision-vectors.json` is the only
  `knowledge.hydrate` fixture. No second hydration fixture or duplicate id is
  created, and every harness reads it by vector id.
- `input.request.handles` carries literal `HydrationHandle` values. `subjects`,
  `disclosable_entry_ids` and `section_catalogs` describe the stub provider
  state; `pruned_revisions` and `not_retained_revisions` are stub facts, not a
  retention policy.
- An `expected.spans` entry is a `<catalog id>/<section id>` fixture
  reference, not a wire member. It expands to the catalog `text` under the
  handle exactly as requested: the span echoes the request handle member for
  member, including an omitted `byte_range` or `digest`. The catalog handle is
  never substituted for the requested one.
- Generic absence is the omission of the span: an absent handle yields
  `expected.success = true` with no span. A fault or refusal is
  `expected.success = false` with the exact `error.code` and `error.details`.
  A shape violation carries `details.field` naming `handles` or
  `handles[i].<member>` and never `details.reason`.
- `expected.provider_calls.read` counts port calls and `byte_reads` counts
  handles whose bytes the provider read. A library walk stops at the first
  fault, so a refusal never carries spans and its `read` is bounded by the
  handle count; exact counts are asserted only where the inputs fix them.
  `byte_reads` counts spans the provider returned, including one that then
  fails verification. Client vectors make no port call and record zeros.
- Fixture input defaults:
  - `capabilities`: the session's negotiated capabilities; `[]` is unnegotiated.
  - `op`: defaults to `knowledge.hydrate`.
  - `port`: `"present"` (default) or `"absent"`; `service_face: "absent"` marks
    a Connect host without the hydration service face.
  - `scope_entry_ids`: omitted means every disclosable entry is in scope.
  - `disclosable_entry_ids`: a per-vector value replaces the corpus default.
  - `provider_spans`: the stub provider's answer for the library walk. The
    stub stands in for `readKnowledgeHydrationSpan`: it receives the whole
    requested `HydrationHandle` and answers under that exact handle, never a
    reconstructed one. When omitted, the stub answers every requested handle
    that names a catalog section with the catalog text under the exact request
    handle and answers any other handle with the absence carrier. When the
    array of `{ref, text?, handle?}` entries is supplied it is the complete
    override set: a listed entry returns its `text` (catalog text where not
    overridden) under its explicit `handle`, or under the exact matching
    request handle when no handle is given, and every unlisted reference is the
    absence carrier. A catalog handle is never substituted for the requested
    one.
  - Authorization is a precondition in both cases: a handle must be in scope
    and disclosable, whether the stub answer comes from the default or from a
    supplied override. An override never grants authority.
  - `provider_reject`: a single `{ref, error}` object naming the handle whose
    call rejects; earlier handles take the `provider_spans` default.
  - `client: true` marks a client vector whose `transport_spans` is the
    fake-transport success payload the client validates. Each entry is a
    `{ref, handle?, text?}`: with no `handle` override a reference that matches
    a requested handle materializes that exact request handle, an unmatched
    reference takes the catalog handle, and `text` defaults to the catalog text.
    Explicit overrides exist for fault injection.
- `hydrate.connect.op-unsupported-preregistration` is `structure_only`: it
  records the pre-registration decision and has no executable form.
- Harness ownership: Plan 1 owns the structure validator below and adds no
  execution harness. Plan 2 runs `hydrate-shape`, `hydrate-authorization`,
  `hydrate-pinned`, `hydrate-fault`, `hydrate-traversal` and
  `hydrate.capability.port-missing` through `hydrateKnowledge` /
  `hydrate_knowledge` (the port-missing vector with an absent in-process
  probe), `hydrate.capability.missing` and the dispatch half of
  `hydrate-connect` through both Connect responders, and
  `hydrate.connect.client.*` through each stack's `RemoteAdapter`.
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

The 17 knowledge-view vectors (`knowledge.get` / `knowledge.list`, plus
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

The 31 `knowledge.hydrate` vectors are covered in
`packages/spoke-connect-ts/tests/remote/knowledge-hydration-vectors.test.ts`
and `crates/spoke-connect/tests/knowledge_hydration_vectors.rs`, which load
`hydration-decision-vectors.json` and assert the same frozen outcome per id:
30 execute on their owning surface and one is structure-only.
Per-surface ownership:

- 21 library ids (`hydrate-shape`, `hydrate-authorization`, `hydrate-pinned`,
  `hydrate-fault`, `hydrate-traversal`, and
  `hydrate.capability.port-missing`) run through `hydrateKnowledge` /
  `hydrate_knowledge` over the fake-port adapter.
- 4 ids run through both Connect responders: the negotiated-refusal gate
  (`hydrate.capability.missing`, which the library never observes), the
  absent service face (`hydrate.connect.service-missing`), the shape-first
  gate (`hydrate.connect.shape-before-gate`), and
  `hydrate.connect.unknown-reserved-name` — sent as a signed invoke for
  `knowledge.archive` over an authenticated raw loopback session, observing
  the responder's wire `op_unsupported` and zero provider calls.
- 5 client ids (`hydrate.connect.client.*`) run through each `RemoteAdapter`
  against a fake-transport success payload.
- 1 structure-only id, `hydrate.connect.op-unsupported-preregistration`: the
  operation is registered and no longer reserved, so its pre-registration
  `op_unsupported` state has no executable form.

```bash
pnpm -F @42ch/spoke-connect exec vitest run tests/remote/knowledge-hydration-vectors.test.ts
cargo +nightly test -p spoke-connect --features remote-adapter --test knowledge_hydration_vectors
```

The Rust target gates its Connect half behind the non-default
`remote-adapter` feature; without `--features remote-adapter` only the library
ids compile and run.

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

### Hydration decision vectors

```bash
node --input-type=module <<'NODE'
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const fixture = JSON.parse(
  readFileSync('fixtures/knowledge-ops/hydration-decision-vectors.json', 'utf8'),
);
assert.equal(fixture.fixture, 'hydration-decision');
assert.equal(fixture.version, 1);
assert.ok(Array.isArray(fixture.vectors));

const byId = new Map(fixture.vectors.map((vector) => [vector.id, vector]));
assert.equal(byId.size, fixture.vectors.length);
const requiredIds = {
  'hydrate-shape': [
    'hydrate.shape.empty',
    'hydrate.shape.malformed-handle',
    'hydrate.shape.duplicate-handle',
    'hydrate.shape.range-inconsistent',
  ],
  'hydrate-capability': ['hydrate.capability.missing', 'hydrate.capability.port-missing'],
  'hydrate-authorization': [
    'hydrate.auth.out-of-scope',
    'hydrate.auth.disclosure-changed',
    'hydrate.auth.one-call-per-handle',
  ],
  'hydrate-pinned': [
    'hydrate.pinned.exact',
    'hydrate.pinned.write-between',
    'hydrate.pinned.pruned',
    'hydrate.pinned.not-retained',
    'hydrate.pinned.unknown-section',
    'hydrate.pinned.unknown-entry',
  ],
  'hydrate-fault': [
    'hydrate.fault.digest-mismatch',
    'hydrate.fault.digest-match',
    'hydrate.fault.size-mismatch',
    'hydrate.fault.provider-reject',
    'hydrate.fault.handle-echo',
  ],
  'hydrate-traversal': ['hydrate.traversal.single-section', 'hydrate.mixed.servable-unservable'],
  'hydrate-connect': [
    'hydrate.connect.op-unsupported-preregistration',
    'hydrate.connect.unknown-reserved-name',
    'hydrate.connect.service-missing',
    'hydrate.connect.shape-before-gate',
    'hydrate.connect.client.unnegotiated-success',
    'hydrate.connect.client.unknown-handle',
    'hydrate.connect.client.order',
    'hydrate.connect.client.digest-match',
    'hydrate.connect.client.digest-mismatch',
  ],
};
assert.deepEqual(Object.keys(fixture.groups).sort(), Object.keys(requiredIds).sort());
for (const [group, ids] of Object.entries(requiredIds)) {
  assert.deepEqual(
    fixture.vectors.filter((vector) => vector.group === group).map((vector) => vector.id).sort(),
    [...ids].sort(),
    group,
  );
}

// Catalog sections are UTF-8 consistent, half-open and correctly digested.
const sections = new Map();
const refByHandleKey = new Map();
for (const catalog of fixture.section_catalogs) {
  const canonical = Buffer.from(catalog.canonical_utf8, 'utf8');
  for (const section of catalog.sections) {
    const ref = `${catalog.id}/${section.section_id}`;
    const bytes = Buffer.from(section.text, 'utf8');
    sections.set(ref, { catalog, section });
    refByHandleKey.set(`${catalog.entry_id}:${catalog.revision}:${section.section_id}`, ref);
    assert.equal(section.byte_size, bytes.length, ref);
    assert.ok(section.section_id.length > 0 && section.label.length > 0, ref);
    if (section.byte_range) {
      const { start, end } = section.byte_range;
      assert.ok(start >= 0 && start <= end && end <= canonical.length, ref);
      assert.equal(end - start, section.byte_size, ref);
      assert.deepEqual(canonical.subarray(start, end), bytes, ref);
    }
    if (section.digest) {
      assert.deepEqual(section.digest, {
        algorithm: 'sha256',
        value: createHash('sha256').update(bytes).digest('hex'),
      }, ref);
    }
  }
}
const handleKey = (handle) => `${handle.entry_id}:${handle.revision}:${handle.section_id}`;
function handleOf(ref) {
  const { catalog, section } = sections.get(ref);
  const handle = {
    entry_id: catalog.entry_id,
    revision: catalog.revision,
    section_id: section.section_id,
    label: section.label,
    byte_size: section.byte_size,
  };
  if (section.byte_range) handle.byte_range = section.byte_range;
  if (section.digest) handle.digest = section.digest;
  return handle;
}

const libraryGroups = ['hydrate-authorization', 'hydrate-pinned', 'hydrate-fault', 'hydrate-traversal'];
const noCall = { read: 0, byte_reads: 0 };
for (const vector of fixture.vectors) {
  const { id, input, expected } = vector;
  assert.match(id, /^[a-z0-9]+(?:[.-][a-z0-9]+)+$/);
  assert.equal(typeof expected.success, 'boolean', id);
  assert.ok(Array.isArray(expected.spans), id);
  const { read, byte_reads: byteReads } = expected.provider_calls;
  assert.ok(Number.isInteger(read) && read >= 0, id);
  assert.ok(Number.isInteger(byteReads) && byteReads >= 0 && byteReads <= read, id);
  if (expected.success) assert.equal(expected.error, undefined, id);
  else assert.ok(expected.error?.code, id);

  if (vector.structure_only) {
    assert.equal(id, 'hydrate.connect.op-unsupported-preregistration');
    assert.deepEqual(expected.error, { code: 'op_unsupported' });
    assert.deepEqual(expected.provider_calls, noCall);
    continue;
  }

  const handles = input.request.handles;
  assert.ok(Array.isArray(handles), id);
  assert.ok(read <= handles.length, id);
  for (const entryId of [...(input.scope_entry_ids ?? []), ...(input.disclosable_entry_ids ?? [])]) {
    assert.ok(fixture.subjects[entryId], `${id}: unknown subject ${entryId}`);
  }
  // Outside the shape group a handle naming a catalog section agrees with it on every carried member.
  if (vector.group !== 'hydrate-shape') {
    for (const handle of handles) {
      const ref = refByHandleKey.get(handleKey(handle));
      if (!ref) continue;
      const catalogHandle = handleOf(ref);
      for (const member of ['label', 'byte_size', 'byte_range', 'digest']) {
        if (Object.hasOwn(handle, member)) {
          assert.deepEqual(handle[member], catalogHandle[member], `${id}: ${ref}.${member}`);
        }
      }
    }
  }
  for (const ref of expected.spans) {
    assert.ok(sections.has(ref), `${id}: unknown span ${ref}`);
    const { catalog, section } = sections.get(ref);
    const key = `${catalog.entry_id}:${catalog.revision}:${section.section_id}`;
    assert.ok(handles.some((handle) => handleKey(handle) === key), `${id}: unrequested span ${ref}`);
  }

  if (libraryGroups.includes(vector.group)) {
    const reject = input.provider_reject;
    assert.ok(!(reject && input.provider_spans), id);
    const rejectIndex = reject
      ? handles.findIndex((handle) => refByHandleKey.get(handleKey(handle)) === reject.ref)
      : -1;
    assert.ok(reject ? rejectIndex !== -1 : true, id);
    // A reject stops the walk at its handle; without one a success walks every handle,
    // and a verification fault may stop the walk at any handle.
    if (reject) {
      assert.equal(read, rejectIndex + 1, id);
      assert.deepEqual(expected.error, reject.error, id);
    } else if (expected.success) {
      assert.equal(read, handles.length, id);
    } else {
      assert.ok(read <= handles.length, id);
      assert.deepEqual(expected.spans, [], id);
    }
    // byte_reads follows the stub model: a walked handle reads bytes exactly when it is
    // in scope, disclosable and served by the stub; a rejecting handle reads none.
    const disclosable = input.disclosable_entry_ids ?? fixture.disclosable_entry_ids;
    const scoped = input.scope_entry_ids ?? disclosable;
    const served = new Set(
      (input.provider_spans ?? handles)
        .map((entry) => entry.ref ?? refByHandleKey.get(handleKey(entry)))
        .filter(Boolean),
    );
    const walked = reject ? handles.slice(0, rejectIndex) : handles.slice(0, read);
    assert.equal(
      byteReads,
      walked.filter(
        (handle) =>
          scoped.includes(handle.entry_id) &&
          disclosable.includes(handle.entry_id) &&
          served.has(refByHandleKey.get(handleKey(handle))),
      ).length,
      id,
    );
  }

  if (input.client) {
    assert.deepEqual(expected.provider_calls, noCall, id);
    if (expected.success) {
      assert.deepEqual(input.transport_spans.map((span) => span.ref), expected.spans, id);
    }
  }
}

// Fixed expectations from the iteration contract.
const empty = {
  success: false,
  error: { code: 'INVALID_INPUT', details: { field: 'handles' } },
  spans: [],
  provider_calls: noCall,
};
assert.deepEqual(byId.get('hydrate.shape.empty').expected, empty);
assert.deepEqual(byId.get('hydrate.connect.shape-before-gate').expected, empty);
assert.deepEqual(byId.get('hydrate.connect.shape-before-gate').input.capabilities, []);
assert.deepEqual(byId.get('hydrate.shape.malformed-handle').expected.error, {
  code: 'INVALID_INPUT',
  details: { field: 'handles[0].label' },
});
assert.deepEqual(byId.get('hydrate.shape.duplicate-handle').expected.error, {
  code: 'INVALID_INPUT',
  details: { field: 'handles' },
});
assert.deepEqual(byId.get('hydrate.shape.range-inconsistent').expected.error, {
  code: 'INVALID_INPUT',
  details: { field: 'handles[0].byte_range' },
});
for (const id of ['hydrate.shape.duplicate-handle', 'hydrate.shape.range-inconsistent']) {
  assert.equal(Object.hasOwn(byId.get(id).expected.error.details, 'reason'), false, id);
  assert.deepEqual(byId.get(id).expected.provider_calls, noCall, id);
}
assert.deepEqual(byId.get('hydrate.capability.missing').expected.error, { code: 'capability_missing' });
assert.deepEqual(byId.get('hydrate.capability.missing').expected.provider_calls, noCall);
const portMissing = {
  code: 'CAPABILITY_PORT_MISSING',
  details: { method: 'readKnowledgeHydrationSpan' },
};
for (const id of ['hydrate.capability.port-missing', 'hydrate.connect.service-missing']) {
  assert.deepEqual(byId.get(id).expected.error, portMissing, id);
  assert.deepEqual(byId.get(id).expected.provider_calls, noCall, id);
}
assert.deepEqual(byId.get('hydrate.connect.unknown-reserved-name').expected.error, { code: 'op_unsupported' });

for (const id of ['hydrate.auth.out-of-scope', 'hydrate.auth.disclosure-changed']) {
  const { input, expected } = byId.get(id);
  assert.equal(input.request.handles.length, 2, id);
  assert.equal(expected.success, true, id);
  assert.deepEqual(expected.provider_calls, { read: 2, byte_reads: 1 }, id);
}
assert.deepEqual(byId.get('hydrate.auth.out-of-scope').input.scope_entry_ids, ['entry-a']);
assert.deepEqual(byId.get('hydrate.auth.disclosure-changed').input.disclosable_entry_ids, ['entry-b']);
const oneCall = byId.get('hydrate.auth.one-call-per-handle');
assert.equal(new Set(oneCall.input.request.handles.map((handle) => handle.entry_id)).size, 1);
assert.equal(oneCall.input.request.handles.length, 3);
assert.deepEqual(oneCall.expected.provider_calls, { read: 3, byte_reads: 3 });

const absent = { success: true, spans: [], provider_calls: { read: 1, byte_reads: 0 } };
for (const id of ['hydrate.pinned.pruned', 'hydrate.pinned.not-retained', 'hydrate.pinned.unknown-section', 'hydrate.pinned.unknown-entry']) {
  assert.deepEqual(byId.get(id).expected, absent, id);
}
const subjectA = fixture.subjects['entry-a'];
assert.ok(subjectA.pruned_revisions.includes(byId.get('hydrate.pinned.pruned').input.request.handles[0].revision));
assert.ok(subjectA.not_retained_revisions.includes(byId.get('hydrate.pinned.not-retained').input.request.handles[0].revision));
const writeBetween = byId.get('hydrate.pinned.write-between');
assert.ok(writeBetween.input.request.handles[0].revision < fixture.subjects['entry-b'].revision);
assert.deepEqual(writeBetween.expected.spans, ['entry-b-r5/summary']);

for (const [id, field, sectionId, providerSpans] of [
  ['hydrate.fault.digest-mismatch', 'digest', 'intro', 2],
  ['hydrate.fault.size-mismatch', 'byte_size', 'body', 1],
  ['hydrate.fault.handle-echo', 'handle', 'intro', 1],
]) {
  const { input, expected } = byId.get(id);
  assert.equal(input.provider_spans.length, providerSpans, id);
  assert.deepEqual(expected.error, {
    code: 'INVALID_PACKET_INPUT',
    details: {
      entry_id: 'entry-a',
      section_id: sectionId,
      field,
      capability: 'spoke-knowledge-view',
    },
  }, id);
  assert.deepEqual(expected.provider_calls, { read: 1, byte_reads: 1 }, id);
}
// A verification fault stops the walk: digest-mismatch requests a later
// servable handle yet records exactly one call.
const stalled = byId.get('hydrate.fault.digest-mismatch');
assert.equal(stalled.input.request.handles.length, 2);
assert.deepEqual(
  stalled.input.provider_spans.map((span) => span.ref),
  ['entry-a-r4/intro', 'entry-b-r5/summary'],
);
assert.deepEqual(byId.get('hydrate.fault.digest-match').expected.spans, ['entry-a-r4/intro']);
assert.deepEqual(byId.get('hydrate.traversal.single-section').expected.spans, ['entry-a-r4/details']);
const mixed = byId.get('hydrate.mixed.servable-unservable');
assert.equal(mixed.input.request.handles.length, 4);
assert.deepEqual(mixed.expected.provider_calls, { read: 4, byte_reads: 2 });

const transport = { code: 'INTERNAL_ERROR', details: { kind: 'transport' } };
for (const id of [
  'hydrate.connect.client.unnegotiated-success',
  'hydrate.connect.client.unknown-handle',
  'hydrate.connect.client.order',
  'hydrate.connect.client.digest-mismatch',
]) {
  assert.deepEqual(byId.get(id).expected.error, transport, id);
}
assert.deepEqual(byId.get('hydrate.connect.client.unnegotiated-success').input.capabilities, []);
const unknownHandle = byId.get('hydrate.connect.client.unknown-handle').input;
assert.deepEqual(unknownHandle.request.handles.map(handleKey), ['entry-a:4:intro']);
assert.deepEqual(unknownHandle.transport_spans, [{ ref: 'entry-a-r4/body' }]);
// Two individually valid spans in reversed order are refused by the subsequence rule.
const reversed = byId.get('hydrate.connect.client.order');
const orderHandles = reversed.input.request.handles;
assert.deepEqual(
  orderHandles.map((handle) => refByHandleKey.get(handleKey(handle))),
  ['entry-a-r4/body', 'entry-a-r4/details'],
);
// Each returned span carries text of its declared size; only order is at fault.
const orderSpans = reversed.input.transport_spans.map((span) => {
  const handle = span.handle ?? orderHandles.find((candidate) => refByHandleKey.get(handleKey(candidate)) === span.ref);
  assert.ok(handle, `client.order: unmatched transport span ${span.ref}`);
  return { handle, text: span.text ?? sections.get(span.ref).section.text };
});
for (const span of orderSpans) {
  assert.equal(Buffer.byteLength(span.text, 'utf8'), span.handle.byte_size, 'client.order');
}
assert.deepEqual(
  orderSpans.map((span) => refByHandleKey.get(handleKey(span.handle))),
  ['entry-a-r4/details', 'entry-a-r4/body'],
);
assert.deepEqual(reversed.expected, {
  success: false,
  error: transport,
  spans: [],
  provider_calls: noCall,
});
// provider-reject: the first handle's text has its declared length before the
// second call rejects.
const rejectVector = byId.get('hydrate.fault.provider-reject');
const rejectHandles = rejectVector.input.request.handles;
const firstRef = refByHandleKey.get(handleKey(rejectHandles[0]));
assert.equal(Buffer.byteLength(sections.get(firstRef).section.text, 'utf8'), rejectHandles[0].byte_size, 'provider-reject: size');
assert.equal(rejectVector.input.provider_reject.ref, refByHandleKey.get(handleKey(rejectHandles[1])));
assert.deepEqual(rejectVector.expected, {
  success: false,
  error: rejectVector.input.provider_reject.error,
  spans: [],
  provider_calls: { read: 2, byte_reads: 1 },
});
assert.equal(byId.get('hydrate.connect.client.digest-match').expected.success, true);
const mismatch = byId.get('hydrate.connect.client.digest-mismatch').input;
const [tampered] = mismatch.transport_spans;
// The fake-transport payload is shape-valid; only the digest check refuses it.
assert.equal(Buffer.byteLength(tampered.text, 'utf8'), mismatch.request.handles[0].byte_size);
assert.notEqual(
  createHash('sha256').update(tampered.text, 'utf8').digest('hex'),
  mismatch.request.handles[0].digest.value,
);

console.log(`OK: ${fixture.vectors.length} vectors across ${Object.keys(requiredIds).length} groups; hydration shape, call bounds and client expectations verified`);
NODE
```

Expected output:

```text
OK: 31 vectors across 7 groups; hydration shape, call bounds and client expectations verified
```
