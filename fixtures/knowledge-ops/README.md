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

- Single corpus: `hydration-decision-vectors.json` is the only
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

## Parity harnesses

Both stacks execute the corpus against their landed implementations and
assert the frozen `expected` outcomes, so TypeScript and Rust sign the same
canonical result per vector id:

- `packages/spoke-operations/src/assemble/assemble-exclusion-vectors.test.ts`
  and `crates/spoke-operations/src/adapter/orchestrate.rs`
  (`assemble_exclusion_vectors` test module) run the 24 executable
  `assemble`-surface vectors — the 26 rows tagged `assemble` minus the two
  knowledge-view rows (`view.l2.assemble`, `composition.both-view-request`)
  that the view suite below owns — through `orchestrateAssemble` /
  `orchestrate_assemble`.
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
`build_assemble_packet` (Rust). Each harness only guards its own
executable surface — the operations harnesses assert the
executable/view/Connect partition, and the Connect harnesses assert their
per-surface vector counts — so a surface reassignment fails loudly.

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
