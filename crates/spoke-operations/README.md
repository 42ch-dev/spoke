# spoke-operations

Hand-written Rust lifecycle helpers for [SPOKE](https://github.com/42ch-dev/spoke): baseline gates and validators, the knowledge-view projection and hydration decision library, the optional memory / history / adoption / extraction / cognition / narrative / tools helper families, **capability-sliced adapter port traits** (including standalone family ports), and **injection orchestration**.

Depends on [`spoke-schemas`](https://crates.io/crates/spoke-schemas) for wire types. Behavioral parity with [`@42ch/spoke-operations`](https://www.npmjs.com/package/@42ch/spoke-operations) (TypeScript).

## Install

```bash
cargo add spoke-schemas spoke-operations
# Pin both to the same lockstep SemVer (e.g. X.Y.Z)
```

```toml
[dependencies]
spoke-schemas = "X.Y.Z"
spoke-operations = "X.Y.Z"
```

## Usage — pure helpers

```rust
use spoke_operations::{
    apply_promote_acceptance, validate_promote_request, SpokeResult,
};
use spoke_operations::spoke_schemas::PromoteRequest;

let gate = validate_promote_request(&request);
if let SpokeResult::Ok(_) = gate {
    let _accepted = apply_promote_acceptance(&request);
}
```

## Usage — adapter ports and orchestration

Implement the port traits (`KnowledgeEntryPort`, `RelationPort`, `ScopeQueryPort`, `FindingPort`, `RuleQueryPort`, `HostManifestPort`, plus optional `ComputablePort` / `ForkTimelineQueryPort`) on one adapter type. Marker traits `BaselineAdapter`, `ComputableAdapter`, `ForkAdapter`, and `FullAdapter` name the same compositions as `BaselinePorts`, `ComputablePorts`, `ForkPorts`, and `FullPorts` (blanket impl for any matching port set). The optional families are **standalone** traits — `MemoryPort` / `MemoryPorts`, `HistoryPort` / `HistoryPorts`, `AdoptionPort` / `AdoptionPorts`, `ExtractionPort`, `KnowledgeViewPort` / `KnowledgeViewPorts`, `KnowledgeHydrationPort` / `KnowledgeHydrationPorts` — and are not members of `BaselinePorts` / `FullPorts`. Then call the matching orchestrator:

```rust
use spoke_operations::{
    orchestrate_check, orchestrate_upsert, BaselinePorts, CheckRunInput, SpokeResult,
};
use spoke_operations::spoke_schemas::{CheckRequest, UpsertRequest};

async fn run_baseline(ports: &impl BaselinePorts, upsert: UpsertRequest, check: CheckRequest) {
    let _ = orchestrate_upsert(ports, upsert).await;
    let _ = orchestrate_check(ports, check, |_input: CheckRunInput| SpokeResult::Ok(Vec::new())).await;
}
```

The orchestrators are `async fn`s — call them from an async context and drive the returned future with your runtime (test code may use `pollster::block_on`).

Optional capabilities use `ComputablePorts` / `ForkPorts` with `orchestrate_project` / `orchestrate_compute` and `orchestrate_fork_check` / `orchestrate_fork_assemble`.

Extraction is a standalone callback run: the library loads source material through `ExtractionPort::load_extraction_input`, then hands the request and loaded input to your extractor, and enforces the provisional-candidate boundary on the result.

```rust
use spoke_operations::{
    orchestrate_extract, ExtractRunInput, ExtractionPort, ExtractionResult, SpokeResult,
};
use spoke_operations::spoke_schemas::ExtractRequest;

async fn run_extraction(
    ports: &dyn ExtractionPort,
    request: ExtractRequest,
    run: impl FnOnce(ExtractRunInput) -> std::future::Ready<SpokeResult<ExtractionResult>>,
) -> SpokeResult<spoke_operations::spoke_schemas::ExtractResponse> {
    orchestrate_extract(ports, request, run).await
}
```

The callback is a `FnOnce(ExtractRunInput) -> Future<Output = SpokeResult<ExtractionResult>>`; the example uses a ready future and a caller-supplied extractor.

**Integrator notes**

- Adapters own **transaction boundaries** for multi-entry upsert and other multi-write sequences.
- Active-uniqueness helpers take **caller-supplied peer sets**. Orchestration supplies batch-local peers; pass a store-wide snapshot when product uniqueness must span the whole store.
- Absent optional ports at a dynamic boundary surface `SpokeRejectCode::CapabilityPortMissing` (`CAPABILITY_PORT_MISSING`). `HostManifestPort` is baseline-required — not gated behind that code.

## Helper families

Links are the normative reference pages: [Protocol](https://spoke.42ch.dev/reference/protocol), [Data model](https://spoke.42ch.dev/reference/data-model), [Ops wire](https://spoke.42ch.dev/reference/ops), [Memory](https://spoke.42ch.dev/reference/memory), [History](https://spoke.42ch.dev/reference/history), [Knowledge adoption](https://spoke.42ch.dev/reference/knowledge-adoption), [Knowledge view reference](https://spoke.42ch.dev/reference/knowledge-view), [Judgment](https://spoke.42ch.dev/reference/judgment), and [Connect](https://spoke.42ch.dev/reference/connect).

**Result and baseline lifecycle**

- `SpokeResult` / `SpokeReject` / `SpokeRejectCode` — unified reject envelope (stable code strings shared with TypeScript)
- `merge_extension_maps`, `preserve_extension_maps`, `merge_module_maps`, `preserve_module_maps`
- `is_valid_finding_status_transition`, `transition_finding_status`; `is_valid_knowledge_entry_status_transition`, `transition_knowledge_entry_status`
- `assert_revision_match`, `assert_unique_active_knowledge_entry`, `get_knowledge_entry_owner`, `knowledge_entry_visible_to_viewpoint`
- `to_error_envelope`, `from_error_envelope`, `validate_source_anchor`
- `validate_promote_request`, `apply_promote_acceptance`, `validate_promote_request_wire`
- `knowledge_entry_to_assemble_entry`, `build_assemble_packet`, `select_assemble_survivors`
- Scope matchers (`filter_knowledge_entries_by_scope`, `timeline_event_matches_scope`, `filter_timeline_events_by_scope`, `assert_supported_cognition_selection`, `cognition_records_of_authorized_entries`), upsert/relate gates, computable validators, `validate_mind_state`
- `list_body_attributes`, `filter_body_attributes_by_trait_type`, `find_body_attribute` — read/filter `body.attributes` by `trait_type`
- `filter_timeline_events_by_moment_scale`, `order_timeline_events_by_ids`, `order_timeline_events_by_precedes` — filter and order moment-scale TimelineEvents from caller-supplied sets

**Memory** ([reference](https://spoke.42ch.dev/reference/memory))

- `validate_memory_capture`, `validate_memory_candidates_list`, `validate_memory_candidates_review`, `validate_memory_recall`, `validate_memory_records_create`, `validate_memory_records_list`, `validate_memory_records_update`, `validate_memory_reflections_generate`, `validate_memory_reflections_list`, `validate_memory_reflections_state`, `validate_memory_spaces_list`, `validate_memory_subjects_fence`, `validate_memory_grants_grant`, `validate_memory_grants_list`, `validate_memory_imports_stage`
- `grant_covers`, `validate_grant_issuance`, `content_serialized_bytes`, `is_freeze_allowlisted`, `jcs_sha256_hex`, `jcs_sha256_hex_excluding`

**History** ([reference](https://spoke.42ch.dev/reference/history))

- `encode_history_cursor`, `decode_history_cursor`, `diff_json_values`, `revision_snapshots_equal_canonical`
- `HISTORY_CURSOR_MAX_BYTES`, `HISTORY_CURSOR_VERSION`, `HISTORY_LIST_DEFAULT_LIMIT`, `HISTORY_LIST_MAX_LIMIT`

**Knowledge adoption** ([reference](https://spoke.42ch.dev/reference/knowledge-adoption))

- `assert_adoption_anchor_preserved`, `resolve_retirement_chain`, `ADOPTION_LEGACY_EXTENSIONS_NAMESPACE`, `RETIREMENT_CHAIN_MAX_EDGES`

**Extraction** ([reference](https://spoke.42ch.dev/reference/ops))

- `orchestrate_extract` with `ExtractionPort`, `ExtractRunInput`, `ExtractionResult`

**Knowledge views and hydration** ([reference](https://spoke.42ch.dev/reference/knowledge-view))

- `validate_knowledge_view_request`, `validate_knowledge_view_layers`, `project_knowledge_view_entry`, `KNOWLEDGE_VIEW_CAPABILITY`
- `validate_knowledge_hydration_request`, `hydrate_knowledge`, `MAX_HYDRATION_HANDLES`

**Cognition and narrative**

- `validate_cognition_record`, `validate_cognition_content`, `validate_cognition_module`, `validate_observation_module`, `validate_cognition_filter`, `validate_cognition_selection`, `validate_cognition_projection`, `cognition_record_matches_filter`, `select_cognition_records`, `project_cognition_records`
- `validate_slot_item`, `validate_slot_items`, `validate_narrative_module`, `narrative_pack_requirement`, `narrative_packs_from_manifest`, narrative pack constants
- `validate_open_loop`, `validate_open_loop_items`, `is_open_loop_status_transition`, `transition_open_loop_status`

**Tools** ([reference](https://spoke.42ch.dev/reference/connect))

- `tool_capability_id`, `parse_tool_capability_id`, `validate_tool_descriptor`, `validate_manifest_tools`, `validate_tool_arguments`, `list_tools`, `find_tool`, `orchestrate_invoke_tool`

**Judgment** ([reference](https://spoke.42ch.dev/reference/judgment))

- `validate_judgment`, `validate_judgment_typed`, `judgments_equal_canonical`

**Adapter ports and orchestration**

- `KnowledgeEntryPort` … `HostManifestPort` … `FullAdapter`, `CheckRunInput`
- `orchestrate_upsert`, `orchestrate_promote`, `orchestrate_relate`, `orchestrate_check`, `orchestrate_assemble`, `orchestrate_assemble_with_view`, `orchestrate_project`, `orchestrate_compute`, `orchestrate_fork_check`, `orchestrate_fork_assemble`, `orchestrate_fork_assemble_with_view`, `orchestrate_extract`, `orchestrate_invoke_tool`
- Standalone family ports: `MemoryPort` / `MemoryPorts`, `HistoryPort` / `HistoryPorts`, `AdoptionPort` / `AdoptionPorts`, `ExtractionPort`, `KnowledgeViewPort` / `KnowledgeViewPorts`, `KnowledgeHydrationPort` / `KnowledgeHydrationPorts`

Reference **FullAdapter** implementation: [`fixtures/toy-world/`](https://github.com/42ch-dev/spoke/tree/main/fixtures/toy-world) (`ToyWorldAdapter` in crate `spoke-fixture-toy-world` under `rust/`).

Pure functions and port-injected orchestrators over wire types. Normative behavior: [spoke-operations.md](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/protocol/spoke-operations.md).
