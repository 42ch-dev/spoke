# SPOKE Operations

> **Status:** Normative (v0.1 baseline)
> **Document class:** Detail — ops **wire** layer (column 2)  
> **Parent:** [`spoke-protocol.md`](spoke-protocol.md)  
> **Schema home:** `schemas/ops/`, `schemas/common/`  
> **Lifecycle behavior:** [`spoke-operations.md`](spoke-operations.md) (column 3 — pure helpers, adapter ports, injection orchestration)

## Scope

Transport-agnostic **request/response** wire shapes for the five baseline KnowledgeEntry operations (upsert,
extract→promote, relate, check, assemble), the optional `l2-computable`, `ke-extraction` and `spoke-memory`
families, the shared `Scope` selector, and the single `error-envelope` failure dialect.

It does not define data objects themselves (see `spoke-data-model.md`), lifecycle helper or port behavior (see
`spoke-operations.md`), or any HTTP/gRPC/MCP transport binding.

## Current state

### Purpose

Define transport-agnostic **request/response** wire shapes for core KnowledgeEntry operations. Ops schemas are separate families from data envelopes in `schemas/data/`.

**Integrator framing:**

| Principle | Meaning |
|-----------|---------|
| **Check ≠ Assemble** | `check` runs checkers and returns `Finding[]`; `assemble` returns `AssemblePacket` only. No merged op, no ranking fields in assemble wire. |
| **Scope neutrality** | Shared `Scope` def in `common.schema.json`; required `scope_id` (opaque protocol-neutral string). World/Book/product scope ids go in op `extensions`, optional `Scope.extensions`, or adapters. Scope match helpers live in [`spoke-operations.md`](spoke-operations.md) §Scope match. |
| **One failure dialect** | All ops responses use `oneOf` success branch **or** `{ "error": ErrorEnvelope }` — same attachment as v0.1 `assemble-response` (R3 closed). **Exception:** `knowledge.hydrate` has no `oneOf` branch; its success schema is the bare closed `{spans}` object, and refusals, provider rejects and verification faults travel through the shared `ErrorEnvelope` / `SpokeResult` reject outside that schema. |

**Transport note:** SPOKE ops are **not** HTTP routes, gRPC services, or MCP tools. They are JSON payloads products may carry over any transport (in-process function args, message queue, future REST mapping). Binding to HTTP paths, status codes, or auth headers is explicitly out of scope.

---

### Core operations (v0.1)

Five baseline ops, ten schema files under `schemas/ops/` (request + response each). Optional capability families add seventy-four more schema files — `project` / `compute` under `l2-computable` (four), `extract` under `ke-extraction` (two), and the 34-op `spoke-memory` family (68) — see §Optional ops (`l2-computable`), §Optional op (`ke-extraction`), and §Optional family (`spoke-memory`). Eighty-four op schema files in total.

| Operation | Intent | Request schema | Response schema |
|-----------|--------|----------------|-----------------|
| **upsert** | Create or update KnowledgeEntry(s) by stable id | `upsert-request.schema.json` | `upsert-response.schema.json` |
| **extract→promote** | Promote extracted candidate → durable KnowledgeEntry | `promote-request.schema.json` | `promote-response.schema.json` |
| **relate** | Create or update Relation | `relate-request.schema.json` | `relate-response.schema.json` |
| **check** | Run checker(s); return Finding(s) | `check-request.schema.json` | `check-response.schema.json` |
| **assemble** | Return `AssemblePacket` shape | `assemble-request.schema.json` | `assemble-response.schema.json` |

File basename `promote-*` is the schema id for **extract→promote** (shorter than `extract-promote-*`). The optional referenced-content `extract-*` family is a different surface — see §Optional op (`ke-extraction`).

#### Research canvas coverage (operations)

Normative mirror of the Spoke Protocol Research canvas `OP_ROWS`. All five baseline ops below are **canvas-covered** — integrators need not infer missing wire from the canvas. The canvas `extract` row spans two protocol surfaces: baseline **admission** (`promote-*`) and the optional referenced-content op (`extract-*`, `ke-extraction`); `promote-*` alone is not full extraction coverage.

| Canvas op | Decision | Integrator note |
|-----------|----------|-----------------|
| `upsert` | **Covered** | Baseline wire + ops |
| `extract` → `promote` | **Covered** (admission) / **Optional** (`ke-extraction`) | `promote-*` covers candidate admission only; the referenced-content request/result half is the optional `extract-*` family — see §Optional op (`ke-extraction`) |
| `relate` | **Covered** | Baseline wire + ops |
| `check` | **Covered** | Baseline wire + ops |
| `assemble` | **Covered** | Baseline wire + ops |
| `project` / `compute`* | **Optional** (`l2-computable`) | Init/projection and apply/settle I/O — see §Optional ops (`l2-computable`) |

---

### Request/response families

#### Shared rules

- Every op defines paired **request** and **response** schemas.
- Ops MUST `$ref` data-layer types (`KnowledgeEntry`, `Relation`, `Finding`, `AssemblePacket`, `TimelineEvent`, `Rule`) — no duplicated inline copies of those objects.
- Ops MAY include an optional top-level `extensions` object (same `ExtensionMap` as data layer) for transport metadata products choose to standardize later.
- Nested data objects (`KnowledgeEntry`, `AssemblePacket`, …) MAY carry optional capability-flagged `modules` (`ModuleMap`) per [`spoke-extension-modules.md`](../extensions/spoke-extension-modules.md) and [`spoke-protocol-layers.md`](spoke-protocol-layers.md) (`narrative-modules`).
- Ops MUST NOT embed product-specific payloads as protocol siblings on nested data objects; use `extensions` on those objects.
- **Error path:** every `*-response.schema.json` uses `oneOf` — **success variant** (op-specific payload) **or** **failure variant** (`error` → `$ref` `error-envelope.schema.json`). Success responses MUST NOT include `error`. Failure responses MUST NOT include success payload fields (`findings`, `packet`, `knowledge_entries`, …). Optional top-level `extensions` allowed on both branches.

#### Scope (shared — `check` + `assemble`)

Definition: `schemas/common/common.schema.json#/definitions/Scope`. Both `check-request` and `assemble-request` require top-level `scope` referencing this def. `TimelineScale` and `ForkId` are defined alongside `Scope` in `common.schema.json`. Optional `Scope.viewpoint` is the `ke-ownership` reader-context selector on this shared def — absent names no subject and grants no private visibility; normative decision: [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md).

| Field | Required | Type | Semantics |
|-------|----------|------|-----------|
| `scope_id` | **yes** | string | Protocol-neutral opaque selector. Products map World/Book/chapter/manuscript ids via adapters, op `extensions`, or optional `Scope.extensions` — **not** as required `Scope` siblings. |
| `entry_ids` | no | string[] | Narrow scope to explicit KnowledgeEntries |
| `entry_types` | no | string[] | Filter by open `entry_type` vocabulary |
| `timeline_event_ids` | no | string[] | Narrow to explicit L5 `TimelineEvent` ids |
| `source_id` | no | string | Provenance / manuscript locator scope |
| `timeline_scale` | no | `TimelineScale` | L5 tier filter (`brief` / `narrative` / `moment`) |
| `fork_id` | no | `ForkId` | L5 branch filter — strict equality on `TimelineEvent.fork_id` (`l5-fork`); events without `fork_id` do not match |
| `viewpoint` | no | string | Reader context (`ke-ownership`), not an authorization credential: non-empty holder KnowledgeEntry `entry_id`. The core disclosure predicate admits an `owner-private` KnowledgeEntry only when `viewpoint` exactly equals its `owner`; absent `viewpoint` names no subject and grants no private visibility, and an entry without `disclosure` stays visible regardless of viewpoint. Comparison is exact (no normalization, no holder lookup); `TimelineEvent` matching ignores it. Normative decision: [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md); behavior table: [`spoke-data-model.md`](spoke-data-model.md) §Ownership governance (`ke-ownership` optional). |
| `cognition` | no | `CognitionSelection` | Closed current or recorded-at-time cognition selector (`spoke-cognition`). Predicates AND on one record using full reference/target/context identity; current selection names an injected product policy. Authorization precedes selection and projection. Exact grammar: [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md) §5. |
| `extensions` | no | `ExtensionMap` | Product-scoped scope/query metadata (e.g. product filters such as branch/search limits). Protocol matchers ignore it; adapters round-trip unknown namespaces verbatim. Product data lives under `extensions.<product>`; functional dialects belong in `modules.*` on KnowledgeEntry / AssemblePacket — see [`spoke-extension-modules.md`](../extensions/spoke-extension-modules.md). Optional on `Scope` (unlike required `extensions` on durable data objects such as `KnowledgeEntry`). |

**Mapping rule:** when a product needs `world_id`, `book_id`, or similar, it MUST use one of:

1. `request.extensions.<namespace>.world_id` (or equivalent),  
2. `scope.extensions.<namespace>.world_id` (or equivalent), or  
3. Adapter-side resolution from `scope_id` to product stores.

Core ops schemas MUST NOT add `world_id`, `book_id`, `manuscript_id`, or product-prefixed ids as required `Scope` fields.

#### Per-operation contract (field-level intent)

##### upsert

| Direction | Core payload |
|-----------|--------------|
| Request | `knowledge_entries: KnowledgeEntry[]` (1..n); optional `idempotency_key: string` (opaque; no server semantics in v0.1) |
| Response (success) | `knowledge_entries: KnowledgeEntry[]` (persisted view); optional `rejected: { entry_id, code, message }[]` |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

##### extract→promote (`promote-*`)

| Direction | Core payload |
|-----------|--------------|
| Request | `candidate: KnowledgeEntry` (typically `status: provisional`); optional `target_entry_id` for merge |
| Response (success) | `knowledge_entry: KnowledgeEntry` (promoted); optional `superseded_id` when merging |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

Pure promote gates and revision bump before persist: [`spoke-operations.md` §Promote acceptance](spoke-operations.md#3-promote-acceptance--promote).

##### relate

| Direction | Core payload |
|-----------|--------------|
| Request | `relation: Relation` |
| Response (success) | `relation: Relation` |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

##### check

| Direction | Core payload |
|-----------|--------------|
| Request | `scope: Scope` (required); optional `rule_refs: string[]`; optional `rules: Rule[]` (full `$ref` to `rule.schema.json`); optional `checker_kinds: string[]`; optional `extensions` |
| Response (success) | `findings: Finding[]`; optional `extensions` |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

**Rule input pattern:** support **both** `rule_refs` and embedded `rules[]`.

| Mechanism | When to use |
|-----------|-------------|
| `rule_refs` | Receiver already stores Rules by id; ids are opaque strings or URIs |
| `rules[]` | Portable interchange — full declarative `Rule` objects inline |
| Both present | For each `rule_id`, embedded object in `rules[]` **wins** over the matching ref; refs without a matching embed are resolved by the receiver |

No separate “slim embed” type — `Rule` schema is intentionally lean (no checker runtime fields). Do not embed `Finding` shapes in `check` requests. See [`spoke-data-model.md` §Rule vs Finding](spoke-data-model.md#rule-vs-finding-boundary).

**Product rule:** `check` MUST NOT return `AssemblePacket`. Checker execution engines remain product-local; the wire carries inputs/outputs only.

##### assemble

| Direction | Core payload |
|-----------|--------------|
| Request | `scope: Scope` (required); optional `max_entries: integer` in `[1, 2^53-1]` (advisory wire hint for interoperability; the reference builder and responder truncate survivors — see §Capability-gated exclusion and revision composition); optional `exclude_injected: Array<{ entry_id: string; revision: integer }>` under `spoke-assemble-exclusion` (see §Capability-gated exclusion and revision composition); optional `extensions` |
| Response (success) | `packet: AssemblePacket`; every `AssembleEntry` carries `revision: integer` exactly once when `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated (see §Capability-gated exclusion and revision composition) |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

**Product rule:** `assemble` MUST NOT return `Finding[]` or imply ranking/retrieval in required protocol fields.

---

### Optional ops (`l2-computable`)

Two optional op families for Session-scoped computable I/O. **Not** baseline — Creader-class integrators MAY omit entirely.

| Operation | Intent | Request schema | Response schema |
|-----------|--------|----------------|-----------------|
| **`project`** | Init / projection — materialize `body.computable` from `body.state` | `project-request.schema.json` | `project-response.schema.json` |
| **`compute`** | Apply / settle I/O — carry computable updates; merge to `state` when `settle: true` | `compute-request.schema.json` | `compute-response.schema.json` |

**Capability:** single flag **`l2-computable`** covers body fields, `computable_logs`, and both ops.

**Session correlation:** top-level **`session_id`** (required on requests; optional echo on responses). Products own Session stores — SPOKE does not define a durable Session wire object.

#### `project` — init / projection

| Direction | Core payload |
|-----------|--------------|
| Request | `session_id: string` (required); `entry_id: string` (required); `state: ComputableFieldMap` (required — static source); optional `extensions` |
| Response (success) | `session_id`, `entry_id`, `computable: ComputableFieldMap` (materialized dynamic view); optional `extensions` |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

#### `compute` — apply / settle I/O

| Direction | Core payload |
|-----------|--------------|
| Request | `session_id`, `entry_id` (required); `computable: ComputableFieldMap` (required); optional `settle: boolean` (default false); optional `extensions` |
| Response (success) | `session_id`, `entry_id`, `computable` (required); when request `settle: true`, also `state: ComputableFieldMap` (merged static); optional `extensions` |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

**Product rules:**

1. Products run all transition engines — SPOKE shapes envelopes only.
2. Mid-Session: mutate `body.computable` only; do not silently rewrite `body.state`.
3. Session end: `compute` with `settle: true` returns merged `state`; product persists to KnowledgeEntry.
4. Moment field history MAY be recorded on `TimelineEvent.computable_logs` — presentation only, not Finding-shaped.

`ComputableFieldMap`: `common.schema.json#/definitions/ComputableFieldMap`. Field-level body semantics: [`spoke-data-model.md` §Computable body](spoke-data-model.md#computable-body-l2-computable-optional).

---

### Optional op (`ke-extraction`)

One optional op family for referenced-content extraction. **Not** baseline — Creader-class integrators MAY omit entirely. Capability flag **`ke-extraction`** uses the existing `input-source` host role: no new role, no `extraction.*` sub-capability registry, and no sixth baseline op. Normative decision: [`2026-09-17-ke-extraction.md`](../../adr/implemented/feature/2026-09-17-ke-extraction.md).

| Operation | Intent | Request schema | Response schema |
|-----------|--------|----------------|-----------------|
| **`extract`** | Propose provisional `KnowledgeEntry` candidates from referenced source material | `extract-request.schema.json` | `extract-response.schema.json` |

#### `extract` — referenced content in, provisional candidates out

| Direction | Core payload |
|-----------|--------------|
| Request | `run_id: string` (required, non-empty opaque correlation identity, echoed verbatim on success); `sources: SourceAnchor[]` (required, non-empty — full `$ref` to the data schema, so each anchor keeps `schema_version` / `source_id` / `extensions` plus optional `span` / `label` / `mime_type`); optional `entry_types: string[]` (advisory open vocabulary, not a post-filter); optional `extensions` |
| Response (success) | `candidates: KnowledgeEntry[]` (provisional candidates; an empty array is a valid zero-result run); `run: ExtractionRunMetadata` — a local definition in `extract-response.schema.json`, not a third schema file and not a durable run record: required `run_id` (exact request echo; batch id and correlation id are one field), optional non-empty open `method`, optional opaque `coverage_hint` (`$ref` `OpaqueJson`); optional `extensions` |
| Response (failure) | `error: ErrorEnvelope`; optional `extensions` |

**Product rules:**

1. **Reference-only input.** Extraction range is the source list plus each anchor's optional span; an absent span means the referenced artifact as a whole. There is no inline-text field even for small fragments, no competing range object, no required span, and no `Scope` standing in for a KE collection.
2. **Source loading is host-local.** The injected port reads the referenced material inside the host; the wire carries references only, so no document parser or source registry enters the library.
3. **One correlation identity.** `run.run_id` echoes the request `run_id` exactly. There is no second batch id and no run lookup, resume, or idempotency contract.
4. **Advisory metadata only.** Omission and JSON null of `coverage_hint` both mean no hint; every other JSON value (scalar, array, or object) is retained verbatim. Core never compares, scores, or reconciles it, and no core operation may require it.
5. **Failed runs stay failed.** The error branch carries no partial candidate list and no second run record.
6. **Provisional status is an operations invariant**, not schema-enforced: the library rejects a whole candidate set containing a `merged` / `deleted` (`CANDIDATE_TERMINAL_STATUS`) or otherwise non-`provisional` (`CANDIDATE_NOT_PROVISIONAL`) entry without rewriting statuses or returning partial success. See [`spoke-operations.md`](spoke-operations.md) §Extraction orchestration injectee.

---

### Optional family (`spoke-memory`)

Thirty-four ops across three capability flags for per-subject memory. **Not** baseline — a product that does not implement the family keeps memory product-local and MUST NOT emulate it through baseline objects. Normative contract — op table with per-op grant capability, field lists, errors, and lifecycle: [`spoke-memory.md`](../memory/spoke-memory.md). Capability decision: [`2026-10-29-spoke-memory-family.md`](../../adr/implemented/feature/2026-10-29-spoke-memory-family.md).

| Capability | Ops | Family |
|------------|-----|--------|
| `spoke-memory` | `memory.describe`, `memory.spaces.create`, `memory.spaces.list`, `memory.spaces.freeze`, `memory.spaces.unfreeze`, `memory.subjects.ensure`, `memory.subjects.get`, `memory.subjects.fence`, `memory.grants.list`, `memory.grants.grant`, `memory.grants.revoke`, `memory.capture`, `memory.candidates.list`, `memory.candidates.get`, `memory.candidates.dismiss`, `memory.candidates.review`, `memory.records.create`, `memory.records.get`, `memory.records.update`, `memory.records.delete`, `memory.records.list`, `memory.records.promote`, `memory.recall`, `memory.profile.get`, `memory.profile.update`, `memory.receipts.get` | Core (26 ops) |
| `spoke-memory-reflection` | `memory.reflections.state`, `memory.reflections.list`, `memory.reflections.generate` | Optional; requires `spoke-memory` |
| `spoke-memory-transfer` | `memory.exports.create`, `memory.exports.get`, `memory.imports.stage`, `memory.imports.activate`, `memory.imports.discard` | Optional; requires `spoke-memory` |

**Schema naming.** Op names are dotted; schema basenames replace dots with dashes: `memory.records.promote` → `memory-records-promote-request.schema.json` / `memory-records-promote-response.schema.json`.

**Shared rules (this family only).**

1. Every op has a paired request and response schema; requests are closed objects with optional top-level `extensions`.
2. Read ops return their payload; every mutating op returns a `MemoryReceipt` (`committed` / `pending` / `failed`) whose `result` is a content-free summary. Only `memory.reflections.generate`, `memory.exports.create`, the final `memory.imports.stage` chunk, and `memory.imports.activate` may return `pending`.
3. The failure branch is `{ "error": MemoryErrorEnvelope }` — the shared envelope shape with `details.retry_class` required (`retryable` / `terminal` / `uncertain`).
4. Every mutating op except `memory.subjects.ensure` requires `idempotency_key`; conditional writes require `expected_revision` and fail `REVISION_CONFLICT` on mismatch.
5. `MemoryPort` / `MemoryPorts` (both language packages) is the standalone in-process boundary; capability gating, serving seam (`RemoteMemoryService`), and client mapping live in Connect — see [`spoke-memory.md`](../memory/spoke-memory.md) §13.

### `assemble` wire-only boundary (normative)

v0.1 standardizes **only** the `AssemblePacket` shape exchanged when a product performs context assembly. The protocol does **not** specify how packets are produced.

#### In scope (MUST be in schemas)

- `assemble-request.schema.json` — selector hints (`scope`, optional limits)
- `assemble-response.schema.json` — `{ "packet": AssemblePacket }` success shape
- `assemble-packet.schema.json` (data layer) — `entries[]` slim shape or explicit `$ref` to full KnowledgeEntry

#### Out of scope (MUST NOT appear in v0.1 protocol schemas)

| Excluded concern | Where it lives |
|------------------|----------------|
| Ranking / scoring algorithms | Product-local |
| Vector retrieval, embedding search | Product-local |
| Token budgeting / trimming | Product-local |
| LLM prompt assembly | Product-local |
| Caching, staleness, refresh policy | Product-local |
| Daemon routes or CLI subcommands | Adapter / product repos |

#### Hard rules

1. **`assemble` response MUST NOT** require fields that imply compute products must implement (e.g. mandatory `rank_scores`, `embedding_model`, `retrieval_trace`).
2. **Products MAY** place compute metadata under `AssemblePacket.extensions.<namespace>` — adapters MUST preserve unknown keys.
3. **`AssemblePacket` MAY** carry optional `modules` (`ModuleMap`) — capability-flagged (`narrative-modules`); packet-level functional dialects (`placement`, `activation_trace`, …) live here; inner shapes handbook-defined ([`assemble-module-recipes.md`](../domain-profiles/assemble-module-recipes.md); bag authority [`spoke-extension-modules.md`](../extensions/spoke-extension-modules.md)). Absent and empty `modules` are valid.
4. **Conformance in v0.1** means a product can emit or consume a valid `AssemblePacket` on the wire, not that it runs assembly the same way as another product.
5. **Optional cognition projection:** when `Scope.cognition` is present under `spoke-cognition`, `AssemblePacket.cognition` carries the attribution-preserving projection computed from authorized entries before `max_entries` truncation. Per-item `assessment_context` and current-policy trace are preserved; no protocol selection algorithm is implied. See [`spoke-cognition-consumer-contract.md`](../cognition/spoke-cognition-consumer-contract.md).
6. **No `assemble` "engine" schema** — there is no `AssembleComputeRequest` or pipeline config in v0.1.

#### Capability-gated exclusion and revision composition (normative)

`spoke-assemble-exclusion` is an optional capability flag declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership. It does not raise baseline conformance. It gates one request member and one response member:

- Request `exclude_injected?: Array<{ entry_id: string; revision: integer }>` states facts the caller owns — *I hold entry X at revision N*. It names no cache, snapshot, KV prefix, token count or host state; those stay product-local.
- Response `AssembleEntry.revision?: integer` is emitted exactly once per entry when `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated, and is absent otherwise. The value is the revision observed on the `KnowledgeEntry` read for this assemble; the protocol promises no snapshot lock.

**Pair matching.** Each `(entry_id, revision)` pair is evaluated independently against the revision the assembler would inject. An entry is excluded only when its `entry_id` appears in a pair **and** that pair's `revision` equals the candidate revision. A stale pair at any other revision is a no-op and does not affect another pair. Repeated pairs, repeated `entry_id` values at equal or different revisions, and duplicate identical pairs are ordinary input. A pair naming an unauthorized, nonexistent or out-of-scope entry produces no entry and no error and never widens visibility.

**Shape validation.** `entry_id` is non-empty; `revision` is an exact integer in `[0, 2^53]` ([`spoke-data-model.md`](spoke-data-model.md) §Shared wire scalars). A negative, non-integer or out-of-range revision is `INVALID_INPUT`; repeated `entry_id` values are not rejected. Shape validation of the full raw `AssembleRequest` runs after envelope/static/token checks and precedes both payload-dependent capability verdicts on every serving path — the `spoke-cognition` conjunct first, then the `spoke-assemble-exclusion` conjunct — and every admission or handler decision. A shape-valid cognition selection without negotiated `spoke-cognition` answers `capability_missing` with zero provider and raw-handler calls (vector `connect.cognition.capability-missing`). The Connect responder and the Rust raw node both validate the request shape first, so malformed non-empty input is `INVALID_INPUT` with zero provider and zero raw-handler calls, never `capability_missing` or `op_unsupported`; a malformed pair together with an unnegotiated cognition requirement is `INVALID_INPUT` (vector `connect.exclusion.invalid-input-cognition`).

**Absent candidate revision.** `KnowledgeEntry.revision` remains optional for baseline compatibility. Every authorized candidate adapted to a capability-gated assemble or knowledge-view response must carry a concrete revision; validation covers the full authorized candidate set before exclusion and `max_entries`. An absent revision fails the whole operation with no successful packet and no partial result — revision `0` is never synthesized, absence is never a wildcard, and the candidate is never silently omitted or returned unversioned. This requirement applies only to the slim capability-gated `AssembleEntry` and to view responses. A no-view knowledge get/list — regardless of whether `spoke-knowledge-view` is negotiated — keeps the full `KnowledgeEntry` / `KnowledgeEntry[]` shape and preserves any existing optional `revision` unchanged.

| Boundary | Required absent-revision result |
|---|---|
| Local builder/orchestrator | `SpokeResult` reject `INVALID_PACKET_INPUT`; `details = {entry_id, field: "revision", capability}` |
| Connect responder | Signed `ErrorEnvelope` `code: "INVALID_PACKET_INPUT"` with the same details; no success payload or partial packet |
| RemoteAdapter client receiving a conforming host reject | `INVALID_PACKET_INPUT` |
| RemoteAdapter client receiving a malformed capability-gated success missing `revision` | `INTERNAL_ERROR` with `details.kind = "transport"` |
| Neither capability negotiated | Baseline behavior: an absent revision is allowed and no `revision` member is emitted |

`details.capability` is `spoke-assemble-exclusion` whenever exclusion is active, otherwise `spoke-knowledge-view` when view is active; with neither capability active baseline behavior applies and no absent-revision reject exists. This attribution is fixed so TypeScript and Rust sign the same detail. Vectors: `revision.absent.exclusion`, `revision.absent.view`, `revision.absent.both`.

**Ordering.** (1) Validate the request shape (including a declared `knowledge_view` layer set), then enforce the pre-handler capability gate — the `spoke-cognition` conjunct, then `spoke-assemble-exclusion`, then `spoke-knowledge-view` (and its L2 refusal) for a declared view. (2) Authorize/disclose and scope candidates, validate revisions across the full authorized candidate set, and compute the cognition projection from that set. On the Connect responder path the serving host narrows the declared `Scope` to the authenticated peer's admitted scope before any port read, refusing an out-of-admission scope with `NOT_AUTHORIZED` ([`spoke-connect.md`](../connect/spoke-connect.md) §Op dispatch gate). (3) Apply exact-pair exclusion only to the packet's `entries`. (4) Truncate the surviving entries to `max_entries`. (5) For a requested L1, read provider section catalogs only for the surviving entries and project their outlines. Excluded entries do not consume the packet budget. Exclusion never changes authorization, disclosure, scope or the cognition projection.

**`max_entries` conformance scope.** `max_entries` stays an advisory wire hint: v0.1 conformance means a product can emit or consume a valid `AssemblePacket`, not that it truncates. The reference builder and the Connect responder guarantee steps (3)–(4) above, and the shared `ordering.max-entries-*` vectors bind that reference boundary only. When the reference boundary applies, exclusion precedes truncation.

**Dispatch rule.** A shape-valid request whose `exclude_injected` is present and non-empty requires negotiated `spoke-assemble-exclusion`. Without it, Connect refuses with `capability_missing` before invoking the provider or raw-node handler and without side effects. An absent or empty list adds no payload-dependent dispatch requirement and preserves baseline dispatch. `assemble` keeps its static `spoke-baseline` requirement. When `spoke-assemble-exclusion` is negotiated, revision composition still applies to every returned `AssembleEntry` even for an absent or empty list.

**Composition.** `revision` appears when either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated. The view members `summary`, `layers` and `outline` belong to the view surface ([`spoke-knowledge-view.md`](spoke-knowledge-view.md)); they are emitted only when the request carries `knowledge_view` under the negotiated capability. `snippet` stays baseline-owned. `AssemblePacket` gains no exclusion echo or count.

**Knowledge view request and response.** `knowledge_view?: { layers: KnowledgeViewLayer[] }` is a request member of the knowledge get/list carriers and of `AssembleRequest`. It is deliberately **not** on the shared `Scope`, because `check` also consumes `Scope` and a view set has no meaning for a checker. When an `assemble` request carries `knowledge_view`, it requires `spoke-knowledge-view` in addition to the static `spoke-baseline`; without it the responder answers `capability_missing` before the handler runs. When the view is requested and the capability is negotiated, every returned `AssembleEntry` additionally carries the L0/L1 view fields — `summary?`, `layers?`, `outline?` — with the meanings in §Knowledge views. `snippet` remains governed by baseline behavior and is never replaced by `summary`. L2 is not served by `assemble` or the knowledge reads: a schema-valid `l2` request is refused `invalid_input` with `details.reason = "unsupported_view_layer"`, and pinned byte delivery is the proposed `knowledge.hydrate` operation ([`spoke-knowledge-view.md`](spoke-knowledge-view.md), [`2026-12-02-knowledge-view-hydration.md`](../../adr/proposed/architecture/2026-12-02-knowledge-view-hydration.md)).

---

### Error envelope

`schemas/common/error-envelope.schema.json`:

| Field | Required | Type |
|-------|----------|------|
| `code` | yes | string (machine-readable) |
| `message` | yes | string (human-readable) |
| `details` | no | object (open) |
| `extensions` | yes | object |

#### Attachment pattern (response oneOf)

All ops response schemas MUST use the same discriminated union:

```json
{
  "oneOf": [
    { "required": ["<success-payload>"], "properties": { "...": "..." }, "additionalProperties": false },
    {
      "required": ["error"],
      "properties": {
        "error": { "$ref": "error-envelope.schema.json" },
        "extensions": { "$ref": "ExtensionMap" }
      },
      "additionalProperties": false
    }
  ]
}
```

| Op | Success branch required field(s) | Notes |
|----|----------------------------------|-------|
| `upsert` | `knowledge_entries` | `rejected[]` stays on **success** branch (partial business reject, not transport failure) |
| `promote` | `knowledge_entry` | — |
| `relate` | `relation` | — |
| `check` | `findings` | Empty array is valid success |
| `assemble` | `packet` | v0.1 reference implementation |
| `project` | `session_id`, `entry_id`, `computable` | Optional (`l2-computable`) |
| `compute` | `session_id`, `entry_id`, `computable` | Optional (`l2-computable`); `state` when request `settle: true` |
| `extract` | `candidates`, `run` | Optional (`ke-extraction`); empty `candidates` array is valid success |

**Invariant:** `error` and success payload fields MUST NOT co-exist on the same response object.

HTTP mapping (4xx/5xx) is adapter concern. **`@42ch/spoke-operations`** provides `toErrorEnvelope` / `fromErrorEnvelope` for `code` string alignment only — see [`spoke-operations.md` §Error envelope map](spoke-operations.md#11-error-envelope-map--error).

---

### Relationship to adapters and operations library

v0.1 delivers **ops wire** shapes. Cross-product lifecycle rules and the capability-sliced adapter implementation protocol — promote acceptance, Finding status transitions, extension preserve, AssemblePacket builders, [adapter ports](spoke-operations.md#adapter-interfaces-normative), and [injection orchestration](spoke-operations.md#injection-orchestration-normative) — live in [`spoke-operations.md`](spoke-operations.md). Adapters and product code call `@42ch/spoke-operations` / `spoke-operations` for those invariants.

Mapping product HTTP/API handlers to these wire payloads is an adapter concern: product adapters implement the port contracts defined in the operations library.
---

### Conformance (ops layer)

- [ ] Each **baseline** operation above has request + response schemas under `schemas/ops/`
- [x] Optional `project` / `compute` (`l2-computable`), `extract` (`ke-extraction`), and the 34-op `spoke-memory` family documented (74 optional op schema files here; `spoke-history` and `spoke-knowledge-adoption` are documented in their own specs; protocol inventory **136** — see [`spoke-protocol.md`](spoke-protocol.md) §Schema file count)
- [ ] `.agents/specs/protocol/spoke-ops.md` and `schemas/ops/` enumerate the same op set (5 baseline + 3 optional: `project`, `compute`, `extract` + the 34-op `spoke-memory` family)
- [ ] `assemble` response `$ref`s `AssemblePacket` from the data layer
- [ ] `schemas/common/error-envelope.schema.json` exists and is referenced by **all** ops response schemas except the bare `knowledge.hydrate` success schema, which carries failures through the shared error envelope outside its own `oneOf` (R3)
- [ ] `check-request` / `assemble-request` `$ref` shared `Scope` from `common.schema.json`
- [ ] `check-request` supports `rule_refs` and `rules[]`
- [ ] No transport-specific fields (HTTP method, URL path, gRPC service name) in ops schemas

### Non-goals (ops layer)

- HTTP/gRPC/MCP transport bindings
- Server or daemon implementation
- Checker execution engine
- Extraction engines and source access — the injected product [`ExtractionPort`](spoke-operations.md#extraction-orchestration-injectee) / `runExtractor` boundary
- Assemble ranking / retrieval algorithms
- Conformance fixtures or golden round-trips
- Product adapter route mapping (ports live in the operations library)

### See also

| Doc | Topic |
|-----|-------|
| [`spoke-protocol.md`](spoke-protocol.md) | Umbrella framing and v0.1 acceptance |
| [`spoke-protocol-layers.md`](spoke-protocol-layers.md) | L0–L8, capability levels, Check≠Assemble framing |
| [`spoke-data-model.md`](spoke-data-model.md) | Data types referenced by ops (`KnowledgeEntry`, `AssemblePacket`, `HostCapabilityManifest`, `Rule`, `TimelineEvent`, …) |
| [`spoke-operations.md`](spoke-operations.md) | Lifecycle helpers; [adapter interfaces](spoke-operations.md#adapter-interfaces-normative); [injection orchestration](spoke-operations.md#injection-orchestration-normative) |
| [`schemas/README.md`](../../../schemas/README.md) | Eighty-four op schema files under `schemas/ops/` (ten baseline + four `l2-computable` + two `ke-extraction` + 68 `spoke-memory`) |
| [`spoke-memory.md`](../memory/spoke-memory.md) | `spoke-memory` family — 34 ops with per-op grant, models, invariants `MEM-R001`–`MEM-R027`, errors and retry classes |
| [`2026-10-29-spoke-memory-family.md`](../../adr/implemented/feature/2026-10-29-spoke-memory-family.md) | Memory capability decision — optional family, single authority, engine/provider split |
| [`STRATEGY.md`](../../../STRATEGY.md) | Protocol-not-runtime; ops are transport-agnostic payloads |

## Invariants

- Every operation defines paired request and response schemas, and ops MUST `$ref` data-layer types (`KnowledgeEntry`, `Relation`, `Finding`, `AssemblePacket`, `TimelineEvent`, `Rule`) instead of embedding inline copies.
- All response schemas MUST use the same `oneOf` discriminated union: success payload **or** `{ "error": ErrorEnvelope }`. Success responses MUST NOT include `error`, and failure responses MUST NOT include success payload fields.
- Core ops schemas MUST NOT add `world_id`, `book_id`, `manuscript_id` or product-prefixed ids as required `Scope` fields; product scope mapping goes through op `extensions`, `Scope.extensions` or adapter-side resolution.
- `check` MUST NOT return `AssemblePacket`, and `assemble` MUST NOT return `Finding[]` or imply ranking/retrieval in required protocol fields — no merged op.
- An `assemble` response MUST NOT require fields that imply compute products must implement (for example mandatory `rank_scores`, `embedding_model`, `retrieval_trace`); product compute metadata belongs under `AssemblePacket.extensions.<namespace>`.
- `check` MUST support both `rule_refs[]` and embedded `rules[]`; for each `rule_id` an embedded object wins over the matching ref.
- Provisional status for `extract` candidates is an operations invariant, not schema-enforced: the library rejects a whole candidate set containing a terminal or non-provisional entry rather than rewriting statuses or returning partial success.
- Memory family: every mutating op except `memory.subjects.ensure` requires `idempotency_key`, conditional writes require `expected_revision`, and the failure branch is `{ "error": MemoryErrorEnvelope }` with `details.retry_class` required.

## Where it lives

| Path | Content |
|------|---------|
| `schemas/ops/upsert-*`, `promote-*`, `relate-*`, `check-*`, `assemble-*` | Five baseline request/response pairs (ten files) |
| `schemas/ops/project-*`, `compute-*` | Optional `l2-computable` family |
| `schemas/ops/extract-*` | Optional `ke-extraction` family |
| `schemas/ops/memory-*` | Optional `spoke-memory` family (68 files) |
| `schemas/common/common.schema.json` | Shared `Scope`, `TimelineScale`, `ForkId` |
| `schemas/common/error-envelope.schema.json` | Failure branch referenced by every response schema |
| `schemas/data/assemble-packet.schema.json` | `assemble` success payload |
| `schemas/README.md` | Op schema checklist |

Commands: `pnpm run verify-codegen`; `.agents/specs/protocol/spoke-ops.md` and `schemas/ops/` must enumerate the same op set.

## Change obligations

- Operation added or payload changed → update §Current state core operations, §Per-operation contract and the error-envelope success-branch table here, plus the op schema and `spoke-protocol.md` §Schema file count in the same commit.
- Optional family changed → update §Current state optional ops / optional family sections here and the capability tables in `spoke-protocol-layers.md`.
- `Scope` field added or tightened → update §Current state shared `Scope` table here, `common.schema.json`, and the data-model vocabulary boundary entry.
- Change to the `assemble` wire-only boundary or its exclusions → update §Current state `assemble` wire-only boundary here and the check/assemble boundary in `spoke-protocol-layers.md`.
- `assemble` exclusion or revision member changed → update §Per-operation contract `assemble`, §Capability-gated exclusion and revision composition here, and §AssemblePacket / §Knowledge views in `spoke-data-model.md` together.
- Error shape changed → update §Current state error envelope and attachment pattern here plus the helper mapping in `spoke-operations.md`.
