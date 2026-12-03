# SPOKE Protocol Layers (L0–L8)

> **Status:** Normative — layer model + capability levels  
> **Document class:** Normative — layer model + capability levels  
> **Parent:** [`spoke-protocol.md`](spoke-protocol.md)  
> **Research source:** Spoke Protocol Research canvas (nine layers)

## Scope

The nine conceptual layers of the SPOKE wire dialect (L0–L8), how products declare baseline versus optional
capability levels, the Domain Profile rules that keep the core ontology open, and the layer ↔ artifact map from
layer to schema, op family and library helper.

It does not duplicate field-level JSON Schema tables (see `spoke-data-model.md`), op payloads (see `spoke-ops.md`)
or helper behavior (see `spoke-operations.md`).

## Current state

### Purpose

Define the **nine conceptual layers** of the SPOKE wire dialect and how products **claim compliance** at a **declared capability level**.

This document is the integrator-facing map from research vocabulary to wire artifacts. It does **not** duplicate field-level JSON Schema tables — those live in [`spoke-data-model.md`](spoke-data-model.md), [`spoke-ops.md`](spoke-ops.md), and `schemas/`.

### User value

| Without this spec | With this spec |
|-------------------|----------------|
| “Nine layers” is canvas-only | Integrators declare **baseline** vs **optional** capabilities |
| Layer ↔ file mapping is tribal knowledge | Each layer points to schema / op / library helper |
| Domain Profile sounds like a fork | Profile is an **ontology adapter** — core stays open vocabulary |

### Layers

Read top-down: identity → ontology → body → provenance → graph → time → constraints → findings → context packet.

| Layer | Concept | Baseline (`spoke-baseline`) | Optional capability | Primary wire artifacts |
|-------|---------|------------------------------|---------------------|------------------------|
| **L0 Envelope** | Identity + `schema_version` | Required on all durable objects | — | All `schemas/data/*`; `schema_version` in `common.schema.json` |
| **L1 Ontology** | `entry_type` + Domain Profile | Open `entry_type` string + published core vocabulary | Profile-specific type tables (adapter/docs) | `knowledge-entry.schema.json`; `CONCEPTS.md`; future adapter specs |
| **L2 Body** | summary / tags / trait `attributes` | Closed `body` with optional `summary`, `tags`, `attributes[]` (`BodyAttribute`) | Optional `body.state` + `body.computable` (`l2-computable`); `project` / `compute` ops | `knowledge-entry.schema.json` `body`; `common/…#/definitions/BodyAttribute`; optional `project-*` / `compute-*` ops |
| **L3 Provenance** | SourceAnchor | Refs over full manuscript | Optional `extract` op (`ke-extraction`) — referenced content in, provisional candidates out | `source-anchor.schema.json`; optional on KnowledgeEntry; optional `extract-*` ops |
| **L4 Graph** | Relation | Typed directed edges | Structural OCC via `revision` (parity with KnowledgeEntry); see data-model §Persisted-entity OCC parity | `relation.schema.json`; `relate` op |
| **L5 Temporal** | Timeline dimension + TimelineEvent + optional Fork | **`TimelineEvent` wire object** (when-axis) + **Timeline projection tiers** (`brief` / `narrative` / `moment`) as structured Timeline vocabulary | **Fork** (`l5-fork`); **cognition and derivative MindState** (`spoke-cognition`); optional `computable_logs` on Moment-scale events (`l2-computable`) | `timeline-event.schema.json`; `cognition.schema.json`; optional `mind-state.schema.json`; `common/…#/definitions/TimelineScale`, `ForkId`, `ComputableLogEntry`, `MentalFieldMap`, `MindDelta`; tier + Fork vocabulary in this spec + data-model |
| **L6 Constraint** | Rule / Prohibition | **`Rule` wire object** | Prohibition variants as open vocabulary | `rule.schema.json`; `check` op |
| **L7 Finding** | Checker output lifecycle | `Finding` + status vocabulary | Richer product overlays in `extensions` | `finding.schema.json`; `check` op; `spoke-operations` transitions |
| **L8 Context** | AssemblePacket | Shared packet shape | Trim/rank policy — product-local; capability-gated exact injected-entry exclusion and `AssembleEntry.revision` (`spoke-assemble-exclusion` / `spoke-knowledge-view`) | `assemble-packet.schema.json`; `assemble` op (wire-only) |

#### Hard boundaries (product)

| Pair | Rule |
|------|------|
| **Rule vs Finding** | `Rule` = declarative **input** to checkers; `Finding` = checker **output**. Never interchange types. |
| **Check vs Assemble** | `check` returns `Finding[]`; `assemble` returns `AssemblePacket` only. No merged op. |
| **TimelineEvent vs KnowledgeEntry `entry_type: event`** | `TimelineEvent` is a first-class temporal object (L5). KnowledgeEntry `entry_type` may still use `"event"` as an ontology label — different concerns. |
| **Timeline tiers vs product canvas** | `brief` / `narrative` / `moment` are **protocol Timeline-dimension labels** (semantic zoom of the same when-axis). They are **not** a requirement to ship any product’s Timeline UI surfaces. |
| **Scope** | Ops selectors use shared `Scope` with required **`scope_id`** (protocol-neutral opaque string). World/Book/product ids belong in op **`extensions`** or adapters — not `Scope` required fields. |

### L5 — Timeline projection tiers (normative vocabulary)

Product Timeline UIs often expose three semantic-zoom layers (Brief / Narrative / Moment). **Protocol layers lock:** those three names are **standardizable** on the wire as lowercase **`brief` / `narrative` / `moment`** — structured expression of the **Timeline dimension**, not product-local forever.

| Tier | Role on the when-axis | Typical carrier (informative — architect locks wire) |
|------|----------------------|------------------------------------------------------|
| **`brief`** | Coarse shape / era / age-at-a-glance | Often era-scale markers (e.g. KnowledgeEntry `entry_type` vocabulary such as `era`) |
| **`narrative`** | Ordered story events on the Timeline | First-class `TimelineEvent` objects and/or event-shaped KnowledgeEntries |
| **`moment`** | Fine grain (scene / beat / beat-local) | Optional `computable_logs` on TimelineEvent under `l2-computable` |

**Wire field:** optional `timeline_scale` on `TimelineEvent` and as an optional `Scope` refinement filter — values `brief` | `narrative` | `moment` (open string; core vocabulary documented, not `enum`). Shared def: `common.schema.json#/definitions/TimelineScale`. `check-request` and `assemble-request` `$ref` shared `Scope`.

**Rules:**

1. Tier names on the wire (when present) MUST use the open vocabulary **`brief` | `narrative` | `moment`** (lowercase) — not product UI strings.
2. A product MAY implement a subset of tiers and still claim baseline if it ships **`TimelineEvent`** for the when-axis; declaring which tiers it exposes is part of capability / profile docs.
3. Tier ≠ Fork. Optional `l5-fork` uses `fork_id` / `parent_fork_id` on `TimelineEvent` — not `timeline_scale`.
4. Tier ≠ AssemblePacket. **L8 context assembly** consumes temporal scope; it does not redefine Timeline tiers (including the `moment` tier).
5. Product Timeline Brief / Narrative / Moment **carriers** stay adapter/UI concerns. SPOKE wire vocabulary for those tiers is **`brief` / `narrative` / `moment`** via optional `timeline_scale` on `TimelineEvent` and Scope.

#### Cognition vs when-axis (normative)

`MindState` and `TimelineEvent` are **both L5 temporal objects, but different concerns**. A `TimelineEvent` records *what happened* on the when-axis — an event with participants, scale, and optional could-perceive observation metadata. A `MindState` is a strictly derivative snapshot, cognition projection and delta record. The two never merge: `MindState` is a standalone wire object, **not** a property of `TimelineEvent`, and `TimelineEvent` is not a mental-state record. Current standard cognition settles on the holder KnowledgeEntry `modules.cognition`; narrated facts use its `world_facts`; the open nine-field `modules.mental` map holds the eight non-belief facets plus the derivative `beliefs` member. Actual Perception is distinct from event access. MindState never becomes a second authority, and belief revision and inference stay product-owned. Naming, placement and ownership: [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md); vocabulary: [`domain-profile-mental-state.md`](../domain-profiles/domain-profile-mental-state.md).

### Capability levels

Products MUST declare which level they implement when claiming SPOKE compliance.

#### Baseline (`spoke-baseline`)

Required for “SPOKE baseline” claims:

| Includes | Excludes |
|----------|----------|
| L0–L4 via KnowledgeEntry (closed L2 body: optional `summary`, `tags`, `attributes`), Relation, SourceAnchor | Required Fork |
| L5 `TimelineEvent` wire object | Required WASM / computable body state |
| L6 `Rule` wire object | Adapter packages |
| L7 Finding + core status vocabulary | Shared runtime / daemon |
| L8 AssemblePacket wire shape | Ranking/retrieval in assemble protocol fields |
| Five ops wire families + `error-envelope` on failures | Transport bindings (HTTP/MCP) — cross-process interaction envelopes are opt-in via `spoke-connect`, not baseline |
| `HostCapabilityManifest` wire + baseline `HostManifestPort` | Network discovery / cross-process manifest transport — `spoke-connect` peering envelopes are opt-in, not baseline |

**Host collaboration (baseline):** each `spoke-baseline` adapter exposes `HostCapabilityManifest` via `HostManifestPort` (`getHostCapabilityManifest`, `listPeerHostCapabilityManifests`). Manifest carries `host_id`, `roles`, `capabilities`, and exclusive `namespaces[]` ownership — not KnowledgeEntry `extensions.<ns>`. Field tables: [`spoke-data-model.md`](spoke-data-model.md) §HostCapabilityManifest; port contract: [`spoke-operations.md`](spoke-operations.md) §Host collaboration.

#### Optional flags (declare explicitly)

| Flag | Layer | Meaning |
|------|-------|---------|
| `l2-computable` | L2 + L5 + ops | Optional `body.state` / `body.computable` on KnowledgeEntry; optional `computable_logs` on TimelineEvent; optional `project` / `compute` op families — Session lifecycle is normative prose + op I/O, not a durable Session wire object |
| `l5-fork` | L5 | Optional world-history branch metadata on `TimelineEvent` via `fork_id` and `parent_fork_id` (`ForkId` in `common.schema.json`); optional `Scope.fork_id` filter — not `spoke-baseline` |
| `spoke-cognition` | KnowledgeEntry + L5 Temporal + Scope/Assemble + Memory | Optional closed Belief, epistemic and actual-Perception records with mandatory `q`; separate narrated WorldFact; full namespace identity; derivative MindState; could-perceive Observation; conditional KnowledgeEntry, selection/projection and served Memory semantics. Current authority is holder `modules.cognition`; other mental facets remain open in `modules.mental`; engines stay product-owned. See [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md), [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md) and [`spoke-cognition-consumer-contract.md`](../cognition/spoke-cognition-consumer-contract.md). Not `spoke-baseline` |
| `narrative-modules` | KnowledgeEntry + AssemblePacket (L8) + TimelineEvent | Optional `modules` (`ModuleMap`) on KnowledgeEntry + AssemblePacket + TimelineEvent carrying cross-product functional dialects (`activation` on KE; `placement` / `activation_trace` on AssemblePacket; `cognition` and open `mental` on KE; `observation` on TimelineEvent). The closed cognition and observation semantics additionally require `spoke-cognition`. Adapters round-trip unknown module namespaces verbatim; pure ops `mergeModuleMaps` / `preserveModuleMaps` round-trip only — no engine. Knowledge Pack catalog metadata is product-envelope (not a module key). Not `spoke-baseline` |
| `ke-extraction` | L3 source references + L1/L2 candidates + ops | Optional `extract` op family (`schemas/ops/extract-request.schema.json` / `extract-response.schema.json`) with a standalone `ExtractionPort` and an injected **asynchronous** extractor callback: referenced content in, provisional `KnowledgeEntry` candidates out. Uses the existing `input-source` host role — no new role, no `extraction.*` registry, no sixth baseline op; `promote` stays baseline. Carrier-anchored `ke-<concern>` naming (same discipline as `ke-ownership`, claimed independently of it). See [`2026-09-17-ke-extraction.md`](../../adr/implemented/feature/2026-09-17-ke-extraction.md). Not `spoke-baseline` |
| `spoke-assemble-exclusion` | L8 Context + ops | Optional capability-gated exact `(entry_id, revision)` exclusion on `assemble`: `AssembleRequest.exclude_injected` is honoured only under exact negotiated membership, and `AssembleEntry.revision` is emitted exactly once when either this flag or `spoke-knowledge-view` is negotiated. A valid non-empty list without the flag refuses `capability_missing` before handler side effects; absent or empty lists stay baseline. Not `spoke-baseline` |
| `spoke-knowledge-view` | L8 Context + knowledge read surfaces + ops | Optional knowledge view levels: L0 cards and L1 outlines on the knowledge reads and `assemble`, provider-defined pinned section handles, and capability-gated `AssembleEntry` view members. Pinned byte hydration (`knowledge.hydrate`, L2) is proposed and not served; its contract: [`spoke-knowledge-view.md`](../protocol/spoke-knowledge-view.md). Not `spoke-baseline` |
| `spoke-knowledge` | Connect knowledge port ops | Remote `port.knowledge.get`, `port.knowledge.put`, and `port.scope.list_knowledge_entries` serving through a standalone `ScopedKnowledgePort` plus per-peer scope admission. This flag is required explicitly in `negotiated_capabilities`; `spoke-baseline` authorizes only baseline ops and never satisfies it |
| `spoke-connect` | Interaction (cross-process) | Optional connect envelope family (`schemas/connect/`): signed hello (manifest exchange), session, invoke request/response, auth challenge/response; per-session ordering, `noise-peerid` auth, explicit-peering discovery — see [`spoke-connect.md`](../connect/spoke-connect.md). Hosts SHOULD list `spoke-connect` in `HostCapabilityManifest.capabilities`. Not `spoke-baseline` |
| `ke-ownership` | KnowledgeEntry envelope + shared `Scope` (consumed by L7 check / L8 assemble) | Optional `KnowledgeEntry.owner` / `KnowledgeEntry.disclosure` governance fields plus the shared `Scope.viewpoint` reader selector: `owner` is a holder-KE `entry_id`, absent `owner` means unspecified ownership (never a fabricated world consensus), absent `disclosure` means shared within the already selected KB context, and `owner-private` admits an entry only when `owner` exactly equals `viewpoint` (core predicate fails closed on a malformed private entry; unknown values stay open vocabulary and are not reinterpreted as shared). Consumed through the existing scope predicate by check / assemble and the fork variants — no new port, schema file, or required field. See [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md) + [`spoke-data-model.md`](spoke-data-model.md) §Ownership governance (`ke-ownership` optional). Not `spoke-baseline` |

Baseline compliance MUST NOT require any of these flags.

#### Memory family (optional `spoke-memory`)

| Flag | Layer coverage | Meaning |
|------|----------------|---------|
| `spoke-memory` | Cross-layer family: L1/L2 records, L3 provenance, review decisions, L8-aligned read selection | Optional per-subject memory family: thirteen data models (`memory-space`, `subject`, `principal`, `memory-grant`, `retained-record`, `memory-candidate`, `profile-document`, `reflection`, `memory-receipt`, `read-selection`, `provenance-filter`, `memory-export-bundle`, `memory-export-chunk`) and the 26 core `memory.*` ops, with a standalone `MemoryPort` / `MemoryPorts` probe and the `spoke-memory` crate as pure reference engine. Adds no field to any baseline object, no baseline port family, and no core op. Normative contract: [`spoke-memory.md`](../memory/spoke-memory.md); capability decision: [`2026-10-29-spoke-memory-family.md`](../../adr/implemented/feature/2026-10-29-spoke-memory-family.md) |
| `spoke-memory-reflection` | Memory family sub-flag | Optional 3 reflection ops — `memory.reflections.state` / `.list` / `.generate`; requires `spoke-memory` |
| `spoke-memory-transfer` | Memory family sub-flag | Optional 5 transfer ops — `memory.exports.create` / `.get`, `memory.imports.stage` / `.activate` / `.discard`; requires `spoke-memory` |

The family totals **34** ops: **26** core (`spoke-memory`) + **3** reflection (`spoke-memory-reflection`) + **5** transfer (`spoke-memory-transfer`). A provider that declares a memory sub-flag MUST also declare `spoke-memory`, and a provider that declares `spoke-memory` without a sub-flag rejects that sub-flag's ops with `capability_missing` before any handler runs. Memory authorization is self-contained: the family never consults `ke-ownership` / `Scope.viewpoint` disclosure semantics.

### Domain Profile

**Domain Profile** is how a product or integration publishes its ontology mapping **without** closing the core protocol.

| Principle | Detail |
|-----------|--------|
| Core stays open | `entry_type`, statuses, relation types remain open strings in schemas |
| Profile documents vocabulary | Published tables (product KB / ontology types) live in **adapter specs**, product docs, or future Showcases — not closed `enum` in core |
| Profile is not a fork | Products MUST NOT fork `knowledge-entry.schema.json` for profile-specific types; use open strings + `extensions.<namespace>` |
| Adapter role | Product adapters in consumer repositories (or reference examples in `fixtures/toy-world/`) map product DTOs ↔ SPOKE; implement operations port families; call `@42ch/spoke-operations` / `spoke-operations` for shared gates and [injection orchestration](spoke-operations.md#injection-orchestration-normative) |
| Tracked profile handbooks | Narrative-structure / Beat mapping — [`domain-profile-narrative-structure.md`](../domain-profiles/domain-profile-narrative-structure.md); lore-activation (`modules.activation`, capability-flagged) — [`domain-profile-lore-activation.md`](../domain-profiles/domain-profile-lore-activation.md); mental-state (`modules.cognition` / open `modules.mental` / `modules.observation`, capability-flagged) — [`domain-profile-mental-state.md`](../domain-profiles/domain-profile-mental-state.md) |

### Layer ↔ artifact map

| Layer | Data schema (`schemas/data/` or `common/`) | Op wire (`schemas/ops/`) | Library (`@42ch/spoke-operations`) |
|-------|--------------------------------------------|--------------------------|-------------------------------------|
| **L0 Envelope** | `common/common.schema.json` (`SchemaVersion`, `ExtensionMap`, `Timestamp`, `SourceSpan`); `schema_version` on all data objects | All ops request/response envelopes; `common/error-envelope.schema.json` | `assertRevisionMatch`; `toErrorEnvelope` / `fromErrorEnvelope`; adapter port `SpokeResult` mapping; `HostManifestPort` for collaboration metadata |
| **L1 Ontology** | `data/knowledge-entry.schema.json` (`entry_type`, `canonical_name`, `status`) | `upsert-*`, `promote-*` | `validatePromoteRequest`; `isValidKnowledgeEntryStatusTransition`, `transitionKnowledgeEntryStatus`; `assertUniqueActiveKnowledgeEntry`; `validateUpsertKnowledgeEntry` |
| **L2 Body** | `knowledge-entry.schema.json` → closed `body` (`summary`, `tags`, `attributes`, optional `state` / `computable`); `common/…#/definitions/BodyAttribute`, `ComputableFieldMap` | `project-*`, `compute-*` (optional) | `validateComputableFieldMap`; `validateProjectRequest`; `validateComputeRequest` |
| **L3 Provenance** | `data/source-anchor.schema.json`; optional on KnowledgeEntry / Finding / TimelineEvent / Rule | `promote-*`; optional `extract-*` (`ke-extraction`); `check-*` / `assemble-*` via `Scope.source_id` refinement | `knowledgeEntryPassesScopeAuthorization`, `filterKnowledgeEntriesByScope` (`source_id` refinement); `orchestrateExtract` (optional `ke-extraction`) |
| **L4 Graph** | `data/relation.schema.json` | `relate-*` | `validateRelateRequest` |
| **L5 Temporal** | `data/timeline-event.schema.json` (`fork_id`, `parent_fork_id`, `computable_logs`, observation optional); `data/cognition.schema.json`; `data/mind-state.schema.json` (optional `spoke-cognition`); `common/…#/definitions/TimelineScale`, `ForkId`, `ComputableLogEntry`, `MentalFieldMap`, `MindDelta` | `check-*`, `assemble-*` via `Scope` (`timeline_scale`, `fork_id`, `cognition` refinements); `project-*` / `compute-*` (optional) | `timelineEventMatchesScope`, `filterTimelineEventsByScope`; cognition validators/predicates/projections; `validateComputableLogEntry`; `validateMindState` |
| **L6 Constraint** | `data/rule.schema.json` | `check-*` (`rule_refs` + embedded `rules[]`) | — (no Rule evaluation helper; wire gates only) |
| **L7 Finding** | `data/finding.schema.json` | `check-*` response `findings[]` | `isValidFindingStatusTransition`, `transitionFindingStatus` |
| **Host collaboration** | `data/host-capability-manifest.schema.json` | — | `HostManifestPort` (`getHostCapabilityManifest`, `listPeerHostCapabilityManifests`) |
| **Memory family** (optional `spoke-memory`) | Thirteen models in `schemas/data/`: `memory-space`, `subject`, `principal`, `memory-grant`, `retained-record`, `memory-candidate`, `profile-document`, `reflection`, `memory-receipt`, `read-selection`, `provenance-filter`, `memory-export-bundle`, `memory-export-chunk` (reuses `SourceAnchor` from `data/`) | 68 files in `schemas/ops/` — 34 `memory-*` request/response pairs | `MemoryPort` / `MemoryPorts` (`packages/spoke-operations`, `crates/spoke-operations`); validators, grant coverage, freeze allowlist, JCS digests (`memory/*` modules); reference engine `fixtures/memory-engine/rust` (`classify`, `recall`, `reflect`, `transfer`) |
| **L8 Context** | `data/assemble-packet.schema.json` | `assemble-*` | `buildAssemblePacket`, `knowledgeEntryToAssembleEntry`; [injected orchestration](spoke-operations.md#injection-orchestration-normative) (`orchestrateAssemble` and peers) |

#### Shared cross-layer defs (`schemas/common/common.schema.json`)

| Definition | Used by | Role |
|------------|---------|------|
| `Scope` | `check-request`, `assemble-request` | Protocol-neutral selector; required `scope_id` |
| `TimelineScale` | `TimelineEvent.timeline_scale`, `Scope.timeline_scale` | L5 tier vocabulary (`brief` / `narrative` / `moment`) |
| `ForkId` | `TimelineEvent.fork_id`, `TimelineEvent.parent_fork_id`, `Scope.fork_id` | Opaque world-history branch identity (`l5-fork`) |
| `ComputableFieldMap` | `KnowledgeEntry.body.state`, `body.computable`; `project` / `compute` op payloads | Open JSON object for computable domain values (`l2-computable`) |
| `BodyAttribute` | `KnowledgeEntry.body.attributes[]` | Scalar trait item (`trait_type` + `value`; optional `display_type`, `max_value`) |
| `ComputableLogEntry` | `TimelineEvent.computable_logs[]` | Moment-scale computable change presentation (`l2-computable`) |
| `MentalFieldMap` | `MindState.snapshot` | Open map of the nine mental-field names to domain values (`spoke-cognition`) |
| `MindDelta` | `MindState.deltas[]` | Derivative `{ path, previous?, next? }`; path is an RFC 6901 pointer into mental or cognition module roots (`spoke-cognition`) |
| `ExtensionMap` | All data objects + all ops | Product namespace bag |
| `ErrorEnvelope` | `schemas/common/error-envelope.schema.json` | All ops failure branch (`error` attachment) |

Field-level tables: [`spoke-data-model.md`](spoke-data-model.md) (Rule, TimelineEvent, TimelineScale, HostCapabilityManifest, §Rule vs Finding) and [`spoke-ops.md`](spoke-ops.md) (Scope, error envelope, check `rule_refs` + `rules[]`, assemble).

### Conformance (layers spec)

- [x] Integrator can name baseline vs optional flags from this doc alone
- [x] Every baseline layer row maps to normative semantics (field tables + layer rules in this doc, data-model, ops)
- [x] Every baseline layer row maps to at least one committed schema or op family — L5/L6 data schemas plus shared `Scope`, `TimelineScale`, and error-envelope on all ops responses
- [x] Rule vs Finding and Check vs Assemble boundaries appear in this doc and cross-link data/ops specs
- [x] Domain Profile section prevents “closed enum in core” misread
- [x] Layer ↔ artifact matrix is complete (schema / op / library helper per layer); library column includes deepen helpers and [adapter orchestration](spoke-operations.md#injection-orchestration-normative) per [`spoke-operations.md`](spoke-operations.md)

### Non-goals (this spec)

- Adapter package implementations or field-map tables
- Conformance fixtures / golden toy-world — owned by `fixtures/toy-world/`
- Fork merge / rebase engines and world-history stores (protocol documents interchange fields only)
- HTTP/gRPC/MCP route tables
- Closed forever enums for ontology

### See also

| Doc | Topic |
|-----|-------|
| [`spoke-protocol.md`](spoke-protocol.md) | Umbrella — three columns (data / ops wire / operations library) |
| [`spoke-data-model.md`](spoke-data-model.md) | Data object field detail |
| [`spoke-ops.md`](spoke-ops.md) | Ops wire + Scope + error envelope |
| [`spoke-operations.md`](spoke-operations.md) | Hand-written lifecycle helpers; [adapter interfaces](spoke-operations.md#adapter-interfaces-normative); [injection orchestration](spoke-operations.md#injection-orchestration-normative) |
| [`spoke-connect.md`](../connect/spoke-connect.md) | Connect envelope family — session ordering, auth model, discovery boundary (opt-in `spoke-connect`) |
| [`spoke-memory.md`](../memory/spoke-memory.md) | `spoke-memory` family — capability flags, `MEM-R001`–`MEM-R027`, models, ops, errors, transfer |
| [`2026-10-29-spoke-memory-family.md`](../../adr/implemented/feature/2026-10-29-spoke-memory-family.md) | Memory capability decision — optional family, authority model, engine/provider split |
| [`CONCEPTS.md`](../../../CONCEPTS.md) | Scope, Domain Profile, TimelineEvent, Rule, HostCapabilityManifest vocabulary |
| [`domain-profile-narrative-structure.md`](../domain-profiles/domain-profile-narrative-structure.md) | Narrative-structure Domain Profile — Beat mapping handbook |
| [`domain-profile-lore-activation.md`](../domain-profiles/domain-profile-lore-activation.md) | Lore-activation Domain Profile — `modules.activation` (capability-flagged) |
| [`domain-profile-mental-state.md`](../domain-profiles/domain-profile-mental-state.md) | Mental-state Domain Profile — `modules.cognition` / open `modules.mental` / `modules.observation` + derivative MindState |
| [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md) | Cognition family, authority and derivative boundary |
| [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md) | `ke-ownership` flag; `owner` / `disclosure` placement, `Scope.viewpoint` semantics, core visibility boundary; rejected alternatives |

## Invariants

- Products MUST declare which level they implement when claiming SPOKE compliance; baseline compliance MUST NOT require any optional flag.
- The three knowledge ops require `spoke-knowledge` explicitly in `negotiated_capabilities`; `spoke-baseline` authorizes only baseline operations and port rows. A baseline host serving knowledge declares `spoke-knowledge` and attaches the scoped face.
- Tier names on the wire (when present) MUST use the open vocabulary `brief` | `narrative` | `moment` (lowercase) — not product UI strings. Tier ≠ Fork, and tier ≠ AssemblePacket.
- Products MUST NOT fork `knowledge-entry.schema.json` for profile-specific types; they use open strings plus `extensions.<namespace>`. Core `entry_type`, statuses and relation types stay open strings — never closed `enum`.
- `check` returns `Finding[]` and `assemble` returns `AssemblePacket` only; no merged op. `Rule` is declarative checker input and `Finding` is checker output — never interchangeable types.
- `TimelineEvent` is a first-class L5 temporal object; a KnowledgeEntry `entry_type: "event"` is a different concern, and `TimelineEvent` is never a mental-state record.
- `MindState` and `TimelineEvent` are both L5 but never merge: `MindState` is a standalone derivative wire object, not a property of `TimelineEvent`.
- Ops selectors use the shared `Scope` with a required protocol-neutral `scope_id`; world/book/product ids belong in op `extensions` or adapters, not in required `Scope` fields.
- Exact `(entry_id, revision)` exclusion is capability-gated, evaluated after authorization/disclosure/scope and cognition projection, and before `max_entries`; excluded entries do not consume the packet budget and exclusion never widens visibility.
- Every returned `AssembleEntry` carries `revision` exactly once when either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated, and the packet is byte-identical to the baseline shape when neither is negotiated. An authorized candidate without a concrete revision fails the whole operation with `INVALID_PACKET_INPUT`; revision `0` is never synthesized.
- A provider that declares a memory sub-flag MUST also declare `spoke-memory`; a provider declaring `spoke-memory` without a sub-flag rejects that sub-flag's ops with `capability_missing`. Memory authorization never consults `ke-ownership` / `Scope.viewpoint`.

## Where it lives

| Artifact | Layer role |
|----------|-----------|
| `schemas/common/common.schema.json` | `Scope`, `TimelineScale`, `ForkId`, `ComputableFieldMap`, `BodyAttribute`, `ComputableLogEntry`, `MentalFieldMap`, `MindDelta`, `ExtensionMap` |
| `schemas/common/error-envelope.schema.json` | Failure branch on all ops responses |
| `schemas/data/knowledge-entry.schema.json`, `relation.schema.json`, `source-anchor.schema.json`, `finding.schema.json`, `assemble-packet.schema.json`, `host-capability-manifest.schema.json` | L0–L8 baseline data objects |
| `schemas/data/rule.schema.json`, `timeline-event.schema.json`, `cognition.schema.json`, `mind-state.schema.json`, `tool-descriptor.schema.json` | L6 rule, L5 timeline, optional cognition family, tool ABIs |
| `schemas/ops/` | Baseline and optional op families mapped per layer |
| `packages/spoke-operations/`, `crates/spoke-operations/` | Library column of the layer ↔ artifact map |
| `CONCEPTS.md` | Shared layer vocabulary |
| Commands | `mstar lint .agents/specs --type specs` for this tree; codegen and CI gates live in `spoke-protocol.md` |

## Change obligations

- New capability flag or sub-flag → update §Current state capability levels (baseline and optional tables) here, the umbrella capability sentence in `spoke-protocol.md`, and the memory-family row when the flag is `spoke-memory*`.
- New schema, op family or library helper for a layer → update §Current state layer ↔ artifact map and §Shared cross-layer defs in this page.
- New shared definition in `common.schema.json` → update §Shared cross-layer defs in this page and the shared-def list in `spoke-data-model.md`.
- Regularising layer vocabulary (tiers, fork, cognition) → update §Current state L5 tier section here and the matching field table in `spoke-data-model.md`.
- Changing `check` / `assemble` boundaries → update §Current state hard boundaries here plus `spoke-ops.md` §assemble wire-only boundary.
