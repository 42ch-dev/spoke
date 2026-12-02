# Domain Profile — Mental State

> **Status:** Domain Profile
> **Document class:** Handbook — mental-state vocabulary and product-checker outputs
> **Parent:** [`spoke-protocol.md`](../protocol/spoke-protocol.md)
> **Capabilities:** `spoke-cognition` + `narrative-modules`
> **Bag placement authority:** [`spoke-extension-modules.md`](../extensions/spoke-extension-modules.md)
> **Wire SSOT:** `schemas/`

## Scope

Narrative hosts exchange what an actor or group believes, attends to, wants, intends, feels, is disposed toward, regards as normatively binding and is constrained by, without sharing an inference engine. This page covers that open nine-field `modules.mental` vocabulary, the holder-owned `modules.relational` and `modules.shared` carriers, the closed standard Belief / WorldFact / Perception placement, `TimelineEvent.modules.observation`, the `MindState` / `MindDelta` presentation layer, the structured slot-item envelope and Pack-container validation, and the product-checker Finding output patterns. Belief revision, theory-of-mind inference, observation rendering, branch evaluation, transition simulation and product payload semantics stay product-local and are out of scope.

## Current state

### Purpose

Narrative hosts exchange what an actor or group believes, attends to, wants, intends, feels, is disposed toward, regards as normatively binding and is constrained by without sharing an inference engine. Standard cognition is attributable data; belief revision, theory-of-mind inference, observation rendering, branch evaluation and transition simulation remain product-local.

The normative family and data contracts are [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md) and [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md). This profile retains the open mental-field vocabulary and product-checker patterns.

### Placement

| Concern | Home | Role |
|---|---|---|
| Standard Belief, epistemic assessment and actual Perception | Holder KnowledgeEntry `modules.cognition.records` | Closed, attributable current records with mandatory `q` |
| Narrated-world facts | Designated world-state KnowledgeEntry `modules.cognition.world_facts` | Separate order-0 WorldFact records without `q` |
| Other mental facets | Holder KnowledgeEntry `modules.mental` | Open nine-field vocabulary |
| Dyadic state | Holder KnowledgeEntry `modules.relational` | One holder's half of a pair; 10-slot Dyadic Pack with `counterparty_entry_id` |
| Collective state | Group or world KnowledgeEntry `modules.shared` | State held together; 5-slot Shared Pack |
| Could-perceive metadata | `TimelineEvent.modules.observation` | Observer/access metadata, not actual-capture proof |
| Temporal presentation | Standalone `MindState` | Derivative snapshot, projection and deltas; never authority |
| Product-private state | `extensions.<product>` | Product-owned data outside the shared dialect |

Shared functional dialects use `modules.*`; product-private data uses `extensions.*`. Unknown module/extension namespaces round-trip under the existing bag contract. `modules.mental.beliefs` may hold only a derivative summary, count or references; standard Belief authority is `modules.cognition.records`.

### `modules.mental` — nine open fields

All nine fields are optional. Individual and group holders reuse the same shapes; scalar `body.attributes[]` mirrors and nested module values remain valid under their existing owners.

| Field | Value shape | Semantics |
|---|---|---|
| `identity` | object or scalar | Self-concept, occupation or role-class; distinct from wire `entry_id` |
| `beliefs` | array, count, summary or reference list | Derivative presentation of standard Belief; never current authority |
| `attention` | scalar or object | Current focus of perception or thought; linked to, not replaced by, Perception |
| `goals` | scalar or object array | Desired ends; no epistemic or `q` coercion |
| `intentions` | scalar or object array | Planned action, distinct from goals and Belief |
| `emotions` | scalar, array or object | Affective state |
| `dispositions` | scalar, array or object | Preferences and traits |
| `norms` | string/object array | Rules the holder regards as binding; no authorization effect |
| `constraints` | string/object array | Obligations and prohibitions; no governance side effect |

### `modules.relational` and `modules.shared`

| Carrier | Holder | Slots | Authority |
|---|---|---|---|
| `modules.relational` | One participant of a pair | 10 (`relationship.position`, `relationship.stage`, `relationship.state`, `relationship.framework`, `relationship.turning_point`, `relationship.milestone`, `relationship.significant_contribution`, `relationship.gift`, `relationship.emotional_residue`, `relationship.open_loop`) | This holder's state toward one named counterpart |
| `modules.shared` | Group or world entry | 5 (`memory.emotional_event`, `collective.relationship`, `storyworld.state`, `storyworld.history`, `storyworld.open_loop`) | State held by the group or world |

Each participant owns its own dyadic half; the protocol never merges, averages or requires agreement. Collective state lives on the group or world holder, `Relation` remains the graph edge, and Belief authority remains in `modules.cognition.records`. Every structured Dyadic item carries `counterparty_entry_id`, non-empty and different from the holder entry id. Slot topology, reserved metadata and versioning: [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md).

### SlotItem and Pack containers

A structured item under a known slot is a closed protocol envelope: `item_key` (opaque, non-empty, unique within `(holder entry, module, slot)`), optional `provenance` (complete `CognitionReference[]` plus optional `AcquisitionPath`) or required alternative `origin`, a namespaced `extensions` payload bag, `counterparty_entry_id` only under `modules.relational`, and optional `supersedes_item_key` / `valid_from` / `valid_until`. At least one of `provenance` or `origin` is present; a new shared typed member is a Pack version bump. Item envelope and `MindDelta.item_key`: [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md).

A Pack container is recognized by at least one known slot key for its Pack and field group; an object with no known slot key stays a legacy value. `pack_version` is reserved metadata, Participant containers may also carry reserved `psychometric_profile` / `velocity_tier`, and other unknown keys are extension slots that round-trip verbatim. A host that declares a Pack validates a recognized container with the stored `pack_version` schema, refuses a missing or unserved version, and reports known / reserved / extension partitions; a host that declares no Pack preserves the container without version validation. Validation order, lineage, diagnostics and TypeScript/Rust parity: [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md).

### Standard Belief and WorldFact

Belief and WorldFact share seven categorical dimensions:

| Dimension | Values |
|---|---|
| `order` | `0`, `1`, `2`, `3`; higher-order Belief retains its `target.about` chain |
| `truth` | `True`, `False`, `Unknown` |
| `access` | `Private`, `Shared`, `Public`; distribution label, never authorization |
| `representation` | `Explicit`, `Implicit` |
| `content_type` | `Location`, `Contents/Physical State`, `Identity/Relation`, `Epistemic`, `Desire/Intention`, `Emotion`, `Trait/Value`, `Action/Event` |
| `source` | `Narration`, `Perception`, `Memory`, `Testimony`, `Inference`, `Imagination`, `Unknown` |
| `context` | `Deceptive`, `Temporal`, `Counterfactual`, `Neutral` |

A Belief is a completed attributed assessment with mandatory `q` for belief attribution. Optional holder credence `b` is a separate metric. `truth = "Unknown"` is not holder ignorance. `source = "Perception"` is an acquisition label, not evidence that an actual Perception record exists.

A WorldFact has `holder.kind = "world"` and `order = 0`, lives in `world_facts`, and has no `q`, assessor, basis or cognition metrics. A false-belief structure can pair a divergent actor Belief and a WorldFact for the same stable proposition without merging their authority.

### `modules.observation` and actual Perception

`ObservationModule.observers` is a required array of namespace-bearing CognitionReferences. Optional open `access` supports `position`, `line_of_sight`, `hearing_range`, `modality` and unknown extension keys. `TimelineEvent.participant_entry_ids` remains the separate participation list.

Three states are distinct:

1. Missing `modules.observation`: no observation metadata recorded.
2. `observers: []`: explicitly empty could-perceive set.
3. A Perception record: attributed actual experienced/captured content.

Could-perceive access alone never proves or disproves actual capture. Actual Perception may be partial, misleading, illusory or disbelieved; optional correspondence `f` is a distinct assessment. A product checker may conclude only that a belief was not updated by an event the holder could not perceive, not that the holder actually did not perceive it.

### MindState and MindDelta

`MindState` is a standalone L5 temporal derivative. It retains optional `canonical_name` and `occurred_at`, open `snapshot`, `deltas`, `source_anchor`, and optional `cognition` projection. Every projection item retains its source `assessment_context`; there is no projection-global effective context. Exact-key `no_record`, fork wildcard and optional-predicate behavior follow the data contract.

`MindDelta` is `{ path, previous?, next? }`. `path` is an RFC 6901 JSON Pointer rooted at `/modules/mental/<field>`, `/modules/cognition/records` or `/modules/cognition/world_facts`. The record supplies no delta application, replay, ordering or history engine.

### Product-checker Finding patterns

These are output contracts for product-local checkers, not engines supplied by `spoke-operations`.

| Finding `kind` | Inputs and product interpretation |
|---|---|
| `stale_belief_drift` | Compare current Belief and WorldFact for a stable proposition, event timeline and could-perceive access. Do not infer actual non-capture solely from access. |
| `dramatic_irony_asymmetry` | Combine WorldFact, divergent holder Belief, explicit observer sets and access-modality gaps. |
| `access_violation` | Compare Belief access/source labels, could-perceive constraints and any separately attributed actual Perception. |
| `action_content_mismatch` | Compare event physical-carrier metadata with associated Belief, intention and perceived content. |

Findings never mutate the authority records. Their `kind`, target, severity, description and optional suggested fix follow the existing Finding schema.

### Integrator checklist

1. Store current standard cognition on the holder's `modules.cognition.records`, with complete attribution and mandatory `q`.
2. Keep narrated WorldFact separate in `world_facts`, without treating it as actor cognition.
3. Preserve all nine open mental fields; keep `mental.beliefs` derivative.
4. Preserve observation missing/empty/actual-capture distinctions and unknown access keys.
5. Use MindState only for derivative temporal presentation and valid JSON Pointer paths.
6. Keep inference, revision, selection policy and Finding generation product-local.
7. Advertise `spoke-cognition` only for served surfaces that satisfy the consumer contract.
8. Preserve `modules.relational` and `modules.shared` for undeclared hosts, validate Pack containers with the caller-declared versions, and keep product payload opaque inside a slot item's `extensions` bag.

### See also

| Doc | Topic |
|---|---|
| [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md) | Family authority and ownership |
| [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md) | Exact records, metrics, filters, projections and Memory data |
| [`spoke-cognition-consumer-contract.md`](../cognition/spoke-cognition-consumer-contract.md) | Served-surface and library conformance |
| [`spoke-extension-modules.md`](../extensions/spoke-extension-modules.md) | Core/modules/extensions placement |
| [`spoke-data-model.md`](../protocol/spoke-data-model.md) | KnowledgeEntry, TimelineEvent and MindState wire models |
| [`spoke-protocol-layers.md`](../protocol/spoke-protocol-layers.md) | Layer and optional-capability model |
| [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md) | Slot-item envelope, identity scope and `MindDelta.item_key` |
| [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md) | Relational/shared carriers, 25/10/5 inventory and versioning |
| [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md) | Container recognition, version selection, lineage and diagnostics |
| [`CONCEPTS.md`](../../../CONCEPTS.md) | Shared protocol vocabulary |

## Invariants

- A standard Belief is a completed attributed assessment with mandatory `q`; optional holder credence `b` is a separate metric.
- A WorldFact has `holder.kind = "world"`, `order = 0`, lives in `world_facts`, and carries no `q`, assessor, basis, or cognition metrics.
- `modules.mental.beliefs` may hold only a derivative summary, count, or reference list; `modules.cognition.records` is the Belief authority.
- `modules.observation.observers` is a required array; missing `modules.observation`, `observers: []`, and an actual Perception record are three distinct states, and could-perceive access never proves or disproves actual capture.
- `access` (`Private` / `Shared` / `Public`) is a distribution label, never an authorization. `source = "Perception"` is an acquisition label, not evidence that a Perception record exists.
- `MindState` is a derivative L5 snapshot, projection, and delta carrier — never authority; every projection item retains its own source `assessment_context` and there is no projection-global effective context.
- `MindDelta.path` is an RFC 6901 JSON Pointer rooted at `/modules/mental/<field>`, `/modules/cognition/records`, or `/modules/cognition/world_facts`; the record supplies no delta application, replay, ordering, or history engine.
- Findings never mutate the authority records, and unknown module / extension namespaces round-trip under the existing bag contract.
- A structured slot item is a closed envelope with `item_key` and at least one of `provenance` or `origin`; `counterparty_entry_id` is required only under `modules.relational`, and product payload never becomes a direct item member.
- A Pack container is recognized by at least one known slot key; `pack_version` and the two Participant profile labels are reserved metadata, every other unknown key is an extension slot, and an undeclared Pack is preserved verbatim.
- Lineage is scoped to `(holder entry, module, slot)` and validity bounds are shape-checked only; the protocol selects no current view and excludes no superseded item from a source set.

## Where it lives

| Surface | Path |
|---------|------|
| Wire schemas for citation surfaces | `schemas/` |
| KnowledgeEntry, TimelineEvent, MindState wire models | `.agents/specs/protocol/spoke-data-model.md` |
| Core / `modules.*` / `extensions.<product>` placement and capability flags | `.agents/specs/extensions/spoke-extension-modules.md` |
| Layer and optional-capability model | `.agents/specs/protocol/spoke-protocol-layers.md` |
| Cognition family authority and ownership | `.agents/adr/implemented/architecture/2026-11-07-spoke-cognition-family.md` |
| Exact cognition records, metrics, filters, projections | `.agents/specs/cognition/spoke-cognition-data-contract.md` |
| Served-surface and library conformance | `.agents/specs/cognition/spoke-cognition-consumer-contract.md` |
| Narrative slot-item envelope and identity | `.agents/specs/domain-profiles/domain-profile-narrative-slot-item.md` |
| Narrative Pack carriers, inventory and versioning | `.agents/specs/domain-profiles/narrative-pack-reference-bundle.md` |
| Narrative Pack container validation | `.agents/specs/domain-profiles/domain-profile-narrative-pack-validation.md` |
| Shared protocol vocabulary | `CONCEPTS.md` |

## Change obligations

- Adding or renaming a `modules.mental` field or a Belief / WorldFact categorical dimension → update the tables in §Current state plus `.agents/specs/cognition/spoke-cognition-data-contract.md` and the placement table of `.agents/specs/extensions/spoke-extension-modules.md` same PR.
- Changing the `spoke-cognition` capability's advertised surface or conformance rules → update §Current state here and `.agents/specs/cognition/spoke-cognition-consumer-contract.md` in the same PR.
- Changing a Finding `kind` or its inputs → update the product-checker table here; a closed Finding field or schema change also updates `schemas/` and `.agents/specs/protocol/spoke-data-model.md` same PR.
- Changing a `MindDelta` pointer root or projection context rule → update this page in the same PR as the data contract change.
- Changing a Narrative Pack carrier, slot inventory or item-envelope member → update this page plus the owning Narrative profile and schema in the same PR.
