# SPOKE Data Model

> **Status:** Normative (v0.1 baseline; Rule + TimelineEvent + open vocabulary)
> **Document class:** Detail — data layer  
> **Parent:** [`spoke-protocol.md`](spoke-protocol.md)  
> **Schema home:** `schemas/data/`, `schemas/common/`

## Scope

Durable **data** wire shapes for narrative KnowledgeEntries and their companion objects: KnowledgeEntry,
Relation, SourceAnchor, Finding, AssemblePacket, HostCapabilityManifest, Rule (L6), TimelineEvent (L5),
TimelineScale, and the optional `spoke-cognition` MindState family, plus the normative `extensions`, `modules` and
open-vocabulary contracts.

It does not cover ops request/response envelopes (see `spoke-ops.md`), lifecycle helper behavior (see
`spoke-operations.md`) or adapter field maps (adapter specs).

## Current state

### Purpose

Define durable **data** wire shapes for narrative KnowledgeEntries and related objects. This layer is transport-agnostic and runtime-agnostic.

### Core objects

#### v0.1 baseline (delivered)

Six core durable wire objects for baseline host collaboration and narrative knowledge:

| Object | Role | Schema file |
|--------|------|-------------|
| **KnowledgeEntry** | Identity + typed body + provenance envelope | `schemas/data/knowledge-entry.schema.json` |
| **Relation** | Directed link between KnowledgeEntries (or anchors) | `schemas/data/relation.schema.json` |
| **SourceAnchor** | Pointer to manuscript/source span | `schemas/data/source-anchor.schema.json` |
| **Finding** | Checker output (consistency, style, structure, …) | `schemas/data/finding.schema.json` |
| **AssemblePacket** | Context-assembly payload (structure only) | `schemas/data/assemble-packet.schema.json` |
| **HostCapabilityManifest** | Adapter self-description: roles, capabilities, owned `extensions` namespaces | `schemas/data/host-capability-manifest.schema.json` |

#### Protocol layers + Rule/TimelineEvent deepen (committed wire)

| Object | Layer | Role | Schema file |
|--------|-------|------|-------------|
| **Rule** | L6 | Declarative constraint **input** to checkers (not Finding output) | `schemas/data/rule.schema.json` |
| **TimelineEvent** | L5 | Temporal when-axis object | `schemas/data/timeline-event.schema.json` |

Product invariant: each durable object participates in the `extensions` round-trip contract (§Extensions). `HostCapabilityManifest` uses the same `ExtensionMap` for deployment metadata only — host roles and namespace ownership are core manifest fields, not KE `extensions.<ns>` bags. See [`spoke-operations.md`](spoke-operations.md) §Host collaboration. See [`spoke-protocol-layers.md`](spoke-protocol-layers.md) for capability levels and Rule vs Finding boundaries.

---

### HostCapabilityManifest (host collaboration)

First-class wire object for **in-process adapter self-description** — roles, capability flags, and exclusive `extensions` namespace ownership. Distinct from KnowledgeEntry: host metadata MUST NOT be required inside `KnowledgeEntry.extensions.<ns>`.

Schema: `schemas/data/host-capability-manifest.schema.json`.

#### Required fields

| Field | Type | Semantics |
|-------|------|-----------|
| `schema_version` | integer | Wire version; align with `common.SchemaVersion` |
| `host_id` | string | Stable host identity in a collaboration context (`minLength: 1`; opaque to protocol) |
| `roles` | string[] | Open strings; `minItems: 1`; `uniqueItems: true` — core vocabulary in §Host roles |
| `capabilities` | string[] | Open strings; `minItems: 1`; `uniqueItems: true` — capability flags in §Host capabilities |
| `namespaces` | string[] | Namespace keys this host owns; `minItems: 1`; `uniqueItems: true`; each item matches `^[a-z][a-z0-9_-]*$` |
| `extensions` | object | `ExtensionMap` — deployment/product metadata only (§Manifest extensions) |

#### Optional protocol fields

| Field | Type | Semantics |
|-------|------|-----------|
| `authority` | object | Closed scope pointer for data-store OCC — see §Authority |
| `tools` | ToolDescriptor[] | Optional self-describing tool ABIs — see §Tools |
| `module_packs` | object | Optional Narrative Pack version declaration — see §Module packs |

#### Host roles (open vocabulary)

`roles` is an open `string[]` (no JSON Schema `enum`). Core collaboration vocabulary:

| Role | Purpose | Typical ports / ops |
|------|---------|---------------------|
| `data-store` | Single OCC authority per `entry_id`; settled state via `putKnowledgeEntry` | `KnowledgeEntryPort`; `orchestrateUpsert`, `orchestratePromote` |
| `input-source` | Ingest or propose entries/intent | Product-defined ingest surface; standalone `ExtractionPort` + `orchestrateExtract` when `ke-extraction` declared |
| `checker` | Emit `Finding[]`; no settled `body.state` write-back | `RuleQueryPort`, `FindingPort`; `orchestrateCheck` |
| `assembler` | Closed-loop context aggregation | `KnowledgeQueryPort`, `ScopeQueryPort`; `orchestrateAssemble` |
| `computable-engine` | Optional L2 session/compute | `ComputablePort` when `l2-computable` declared |

Only **data-store** commits settled KnowledgeEntry state. Checker, assembler, and computable-engine emit intent or derived artifacts — write-back flows through the data-store authority.

`assembler` is closed-loop core vocabulary (not an optional role label). `computable-engine` is optional and pairs with the `l2-computable` capability flag. `input-source` stays core vocabulary and its ingest surface needs no extra port; the `ExtractionPort` family is optional and activates only under the `ke-extraction` flag, never as a baseline requirement.

#### Host capabilities (open vocabulary)

`capabilities` reuses existing capability flag strings from [`spoke-protocol-layers.md`](spoke-protocol-layers.md):

| Flag | Normative pairing |
|------|-------------------|
| `spoke-baseline` | MUST appear when manifest describes a baseline-compliant adapter; authorizes only baseline ops and never satisfies `spoke-knowledge` |
| `spoke-knowledge` | MUST appear explicitly in `negotiated_capabilities` for the three connect knowledge port ops served through standalone `ScopedKnowledgePort` plus per-peer admission; does not satisfy `spoke-baseline`. A baseline host serving those ops also declares `spoke-knowledge` and attaches the scoped face |
| `l2-computable` | MUST appear when `computable-engine` ∈ `roles` |
| `l5-fork` | SHOULD appear when fork-aware timeline query is advertised |
| `ke-ownership` | MUST appear when the host exchanges `KnowledgeEntry.owner` / `disclosure` or honors `Scope.viewpoint` semantics — see §Ownership governance (`ke-ownership` optional) |
| `ke-extraction` | MUST appear when the host declares the optional `extract` operation: pairs the unchanged `input-source` role with the standalone `ExtractionPort` + `orchestrateExtract` family (not part of `BaselinePorts` / `FullPorts`). Candidates stay provisional; settled writes remain with `data-store`. Design contract: [`2026-09-17-ke-extraction.md`](../../adr/implemented/feature/2026-09-17-ke-extraction.md) |
| `spoke-cognition` | MUST appear when the host serves closed cognition records, selection/projection or Memory cognition semantics on its advertised surface; exact served-surface conformance is in [`spoke-cognition-consumer-contract.md`](../cognition/spoke-cognition-consumer-contract.md) |
| `spoke-history` | Optional declaration for a host serving revision snapshots and the history operation contract. Exact negotiated membership gates `history.revisions.get` and `history.revisions.prune`; neither `spoke-baseline` nor `spoke-knowledge` implies or replaces it |
| `spoke-assemble-exclusion` | Optional declaration for a host serving capability-gated exact `(entry_id, revision)` exclusion on `assemble`. A valid non-empty `exclude_injected` requires exact negotiated membership and is refused with `capability_missing` otherwise; absent or empty lists stay baseline. When negotiated, every returned `AssembleEntry` carries `revision` |
| `spoke-knowledge-view` | Optional declaration for a host serving knowledge view levels, provider-pinned section handles and pinned L2 hydration (normative contract: [`spoke-knowledge-view.md`](spoke-knowledge-view.md)). Gates `knowledge_view` on the two knowledge get/list carriers and `assemble`, and the whole `knowledge.hydrate` operation; a host that negotiated it emits `revision` exactly once on every returned `AssembleEntry` |
| `spoke-knowledge-adoption` | Optional declaration for a host serving `knowledge.adopt` and the `AdoptionAnchor` contract. Declaring it requires also declaring `spoke-knowledge`; both exact strings are mandatory for adoption negotiation and dispatch |
| `spoke-judgment` | Optional conformance-only declaration for a host validating or producing the `Judgment` envelope and conforming to its pure-validation and canonical-comparison contract. It has no Connect dispatch row or operation of its own |

#### Authority (optional)

When `authority` is present, it is a **closed** object (`additionalProperties: false`) — not a free-form opaque bag:

| Field | Required when `authority` present | Semantics |
|-------|-----------------------------------|-----------|
| `scope_key` | yes | Opaque collaboration scope for OCC / active-uniqueness (aligns with operations `scope_key` folklore in `assertUniqueActiveKnowledgeEntry`) |

`authority` is **not** schema-required when `data-store` ∈ `roles`. When absent, integrators treat this manifest's `host_id` as the implicit write authority for its collaboration scope. No CRDT or vector-clock fields on the wire.

#### Tools (optional)

`tools[]` declares optional self-describing tool ABIs via `ToolDescriptor` (`schemas/data/tool-descriptor.schema.json`). Each descriptor's `capability_id` and `op` are the **same string** `tools.<ns>.<tool_id>` (pattern `^tools\.[a-z][a-z0-9_-]*\.[a-z0-9][a-z0-9_-]*$` enforced by the schema; `op === capability_id` is a spec-level MUST — draft-07 cannot express cross-field equality, so validation helpers enforce it). The namespace `ns` MUST match `^[a-z][a-z0-9_-]*$` (the same pattern as `namespaces[]`) and MUST be a member of this manifest's `namespaces[]` — namespace ownership is the ownership check; the descriptor has **no separate `namespace` field** (derived from `capability_id`, one source of truth). `tool_id` matches `^[a-z0-9][a-z0-9_-]*$` — an open-ended vocabulary, not enumerated.

Cross-field consistency (spec-level MUSTs, enforced by validation helpers; the schema stays structural):

- Every `tools[].capability_id` MUST also appear in the same manifest's `capabilities[]`.
- Every `tools[].capability_id` MUST be unique within `tools[]` (helper-owned rule — the schema does not use `uniqueItems`, which cannot catch two different descriptors sharing a `capability_id`).

`input` / `output` are opaque JSON Schema draft-07 subschema objects carried as opaque JSON on the wire (their internals are not code-generated); an empty object `{}` is valid and declares no constraint. `idempotent` is advisory metadata only — the protocol defines no idempotency-key machinery. `tools` is optional: manifests without it remain valid, and no existing manifest field changes semantics.

#### Namespace exclusivity

Within one **collaboration context**, each namespace string in `namespaces[]` MUST appear on **at most one** manifest (`host_id`). Integrators enforce exclusivity when assembling peer lists and routing `KnowledgeEntry.extensions.<ns>` ownership product-side.

#### Manifest extensions vs KnowledgeEntry extensions

| Surface | Role |
|---------|------|
| `HostCapabilityManifest.extensions` | Required `ExtensionMap`; deployment/product metadata only |
| `KnowledgeEntry.extensions.<ns>` | Product bags only — not the host-role channel |

Manifest `extensions` MUST NOT duplicate `roles`, `capabilities`, `namespaces` or `module_packs` (the `module_packs` predicate is in §Module packs).

#### Module packs (optional)

`module_packs` is an optional closed object. The schema and generated TypeScript/Rust types accept an omitted member or an object whose keys are the three Pack ids; a present `null` and unknown Pack keys are refused.

`module_packs` declares which Narrative Pack dialects and versions inside the `modules` bag (§Narrative Pack dialects) the host interprets. `narrative-modules` stays the broad bag gate.

- Only the three Pack ids `participant`, `dyadic` and `shared` are allowed as keys; the schema refuses any other key. Each key is optional, so a partial member such as `{ "participant": [1] }` is valid; only `declared_packs` must contain all three keys. Each value is an **integer** array naming the stored `pack_version` values the host serves. An empty array is that host's explicit opt-out for the Pack.
- Integer equality is exact: a manifest version matches a stored `pack_version` only when both are the same integer. No string form, no conversion and no prefix match.
- Integer domain: each value is an exact integer in the closed interval `[0, 2^53-1]` (§Shared wire scalars) — `[0, 2]` is a well-formed advertisement, and negatives, non-integers and larger values are refused by the schema. The shared schema-version gate `[1, 2^53-1]` applies to a stored `pack_version` and to a derived requirement pair, never to the advertised arrays. Composition collects every listed integer, so an out-of-gate advertisement can never match a requirement but stays in the discovery union; composition is specified in D18 of [`spoke-remote-adapter.md`](../adapters/spoke-remote-adapter.md).
- Only an omitted Pack key, an explicit empty array, or an absent member opts a Pack out: a recognized container of that Pack is preserved verbatim and refused on no version ground. A Pack declared with a non-empty served-version list is not opted out: a recognized container of that Pack whose stored `pack_version` passes the schema-version gate but is not listed is refused with `unsupported_pack_version`. A stored `pack_version` outside the gate never raises `unsupported_pack_version`; it follows the Pack-validation profile ([`domain-profile-narrative-pack-validation.md`](../domain-profiles/domain-profile-narrative-pack-validation.md) § Validation order): `invalid_pack_version` on a declaring host, verbatim preservation on an opted-out host.
- The validation context's `declared_packs` is built from this member by the host adapter: an absent Pack, and an absent member, map to an empty version array, so the context always carries all three keys. Pure validation reads no manifest.
- Manifest `extensions` MUST NOT restate `module_packs`. A value at `extensions.<ns>.<key>` restates it when it is a non-empty JSON object whose every key is one of the three Pack ids and whose every value is an array of integers; one such value rejects the manifest whether or not `module_packs` is present. An empty object, an object with any non-Pack key, a Pack-keyed value that is not an integer array, an array, a scalar and a value nested deeper than `extensions.<ns>.<key>` are accepted. The schema stays structural; the rule is enforced by a focused pure helper (`narrativePacksFromManifest` / `narrative_packs_from_manifest`) that runs this check before mapping `declared_packs` and rejects with `INVALID_INPUT`, `details.reason = "duplicate_module_packs"`, `details.field = "extensions"`, and `details.namespace` / `details.key` naming the first restatement. That restatement is selected deterministically: extension namespaces are ordered by UTF-8 byte order — the project's string ordering, the same one as the `peer_id` tie-break — and the first namespace holding a restatement in that order wins; its direct member keys are then ordered by UTF-8 byte order too, and the first restating key is reported. JSON input order and a language's default string sort are never used. The host adapter MUST obtain `declared_packs` through this helper and MUST propagate its reject.

Multi-peer composition of the member and per-peer request routing are specified in D18 of [`spoke-remote-adapter.md`](../adapters/spoke-remote-adapter.md).

#### Illustrative instance

```json
{
  "schema_version": 1,
  "host_id": "host_toy_primary",
  "roles": ["data-store", "checker", "assembler", "input-source"],
  "capabilities": ["spoke-baseline"],
  "namespaces": ["toy"],
  "authority": { "scope_key": "collab_toy_world" },
  "extensions": {
    "toy_world": { "display_name": "Toy World primary host" }
  }
}
```

---

### Rule (L6)

Declarative constraint **input** to `check` — never checker output.

#### Required fields

| Field | Type | Semantics |
|-------|------|-----------|
| `schema_version` | integer | Wire version; align with `common.SchemaVersion` |
| `rule_id` | string | Stable id (opaque to protocol) |
| `canonical_name` | string | Human-stable name (min length 1) |
| `kind` | string | Open string; core vocabulary: `rule`, `prohibition`, `style` (documented, not `enum`) |
| `extensions` | object | Namespace map (§Extensions) |

#### Optional protocol fields

| Field | Type | Semantics |
|-------|------|-----------|
| `statement` | string | Declarative constraint text (human- or machine-readable; products choose grammar) |
| `description` | string | Longer explanation for integrators / authors |
| `target_entry_types` | string[] | Optional ontology filter — open strings matching KnowledgeEntry `entry_type` vocabulary |
| `severity_hint` | string | Optional checker hint (`info`, `warning`, `error` — open string) |
| `source_anchor` | `SourceAnchor` | Provenance pointer when rule is anchored to manuscript |
| `status` | string | Open string; core: `draft`, `active`, `deprecated` |
| `created_at` | string (RFC 3339) | Creation timestamp |
| `updated_at` | string (RFC 3339) | Last mutation timestamp |

#### Illustrative instance

```json
{
  "schema_version": 1,
  "rule_id": "rule_01HXYZ",
  "canonical_name": "No resurrection without foreshadowing",
  "kind": "rule",
  "statement": "Character death reversals require a prior foreshadowing KnowledgeEntry.",
  "target_entry_types": ["character", "event"],
  "severity_hint": "error",
  "status": "active",
  "extensions": {}
}
```

#### Open vocabulary (`kind`, `status`)

| Field | JSON type | Core vocabulary (documented, not `enum`) |
|-------|-----------|------------------------------------------|
| `kind` | open string | `rule`, `prohibition`, `style` |
| `status` | open string | `draft`, `active`, `deprecated` |
| `severity_hint` | open string | `info`, `warning`, `error` |

Products MAY emit values outside the core lists; adapters MUST round-trip unknown values verbatim.

---

### TimelineEvent (L5)

First-class **when-axis** object. Distinct from KnowledgeEntry `entry_type: "event"` (ontology label on a KnowledgeEntry body).

#### Required fields

| Field | Type | Semantics |
|-------|------|-----------|
| `schema_version` | integer | Wire version |
| `timeline_event_id` | string | Stable id (opaque to protocol) |
| `canonical_name` | string | Human-stable label (min length 1) |
| `extensions` | object | Namespace map (§Extensions) |

#### Optional protocol fields

| Field | Type | Semantics |
|-------|------|-----------|
| `timeline_scale` | `TimelineScale` | L5 projection tier — see §TimelineScale |
| `occurred_at` | string | When the event happened — RFC 3339 **or** opaque fuzzy label (e.g. `"Third Age"`) |
| `description` | string | Longer narrative summary |
| `participant_entry_ids` | string[] | Related KnowledgeEntry ids (characters, locations, …) |
| `source_anchor` | `SourceAnchor` | Manuscript / scene anchor |
| `sort_key` | string | Opaque ordering hint within a timeline (products define grammar) |
| `computable_logs` | `ComputableLogEntry[]` | Optional Moment-scale presentation of computable field changes (`l2-computable` only) — see §Computable logs |
| `fork_id` | `ForkId` | Optional world-history branch identity (`l5-fork`) — see §Fork fields |
| `parent_fork_id` | `ForkId` | Optional parent/base branch reference when product records fork lineage on the event |
| `created_at` | string (RFC 3339) | Creation timestamp |
| `updated_at` | string (RFC 3339) | Last mutation timestamp |
| `modules` | `ModuleMap` | Optional cross-product functional-dialect bag; capability-flagged (`narrative-modules`; `spoke-cognition` supplies observation semantics) — carries `modules.observation` (who could perceive the event); see §Modules |

**Fork (`l5-fork`, explicitly optional):** baseline `TimelineEvent` MUST NOT require branch metadata. Fork is **world-history branch identity** on the when-axis — optional protocol fields `fork_id` and `parent_fork_id` on `TimelineEvent` (shared type `ForkId` in `common.schema.json`). `spoke-baseline` excludes required Fork.

| Rule | Requirement |
|------|-------------|
| **Optional capability** | Products omit Fork fields unless they declare `l5-fork` |
| **Wire fields** | `fork_id` — branch this event belongs to; `parent_fork_id` — optional lineage to parent/base branch |
| **Shared type** | `ForkId` — `schemas/common/common.schema.json#/definitions/ForkId` (opaque string, `minLength: 1`) |
| **Tier ≠ Fork** | `timeline_scale` is projection tier — not branch identity |
| **Fork ≠ Profile** | Domain Profile adapts ontology vocabulary — must not fork core schemas |
| **Fork ≠ Session / Finding** | Independent from `l2-computable` Session lifecycle and L7 checker output |
| **Engines** | Branch create, merge, rebase, and world-history stores are product-owned |
| **Extensions folklore** | `extensions.<namespace>` fork hints are adapter convention — not the normative Fork interchange |
| **Lineage prose** | When `parent_fork_id` is present, `fork_id` SHOULD also be present; `parent_fork_id` MUST NOT equal `fork_id` |

#### Fork fields (`l5-fork` optional)

Shared JSON Schema fragment: `common.schema.json#/definitions/ForkId`.

| Field | Type | Semantics |
|-------|------|-----------|
| `fork_id` | `ForkId` | Opaque branch identity for the world-history branch this event belongs to |
| `parent_fork_id` | `ForkId` | Optional parent/base branch when the product records fork lineage on the event |

Both fields are optional on `TimelineEvent`. Omitting both remains valid. `Scope` MAY refine by `fork_id` only — see [`spoke-ops.md`](spoke-ops.md) §Scope.

#### Illustrative instance (baseline — no Fork)

```json
{
  "schema_version": 1,
  "timeline_event_id": "evt_01HXYZ",
  "canonical_name": "Treaty of Ashford",
  "timeline_scale": "narrative",
  "occurred_at": "1421-06-03T00:00:00Z",
  "participant_entry_ids": ["kb_mira", "kb_ashford"],
  "extensions": {
    "my_product": { "world_id": "wld_abc" }
  }
}
```

Product world/book ids belong in `extensions.<namespace>` — not protocol siblings on `TimelineEvent`.

#### Illustrative instance (`l5-fork` optional)

```json
{
  "schema_version": 1,
  "timeline_event_id": "evt_fork_01HXYZ",
  "canonical_name": "Treaty of Ashford (what-if branch)",
  "timeline_scale": "narrative",
  "occurred_at": "1421-06-03T00:00:00Z",
  "fork_id": "fork_what_if_b",
  "parent_fork_id": "fork_mainline_a",
  "participant_entry_ids": ["kb_mira", "kb_ashford"],
  "extensions": {
    "my_product": { "world_id": "wld_abc" }
  }
}
```

`fork_id` and `parent_fork_id` are optional; omit both for baseline TimelineEvents. `Scope.fork_id` filters by `fork_id` only — see [`spoke-ops.md`](spoke-ops.md) §Scope.

#### Computable logs (`l2-computable` optional)

When a product records dynamic computable field history on the Moment axis, it MAY attach **`computable_logs`** to a `TimelineEvent` with `timeline_scale: "moment"`.

| Rule | Requirement |
|------|-------------|
| **Not Finding** | Log entries MUST NOT reuse Finding fields (`finding_id`, `severity`, `title`, `suggested_fix`, …) |
| **Not Session wire** | Logs are presentation only — Session lifecycle stays op-correlated via `session_id`, not a durable Session object |
| **Engines** | SPOKE does not define how `previous` / `next` values are computed |

**`ComputableLogEntry`** (`common.schema.json#/definitions/ComputableLogEntry`):

| Field | Required | Type |
|-------|----------|------|
| `logged_at` | yes | RFC 3339 timestamp |
| `entry_id` | yes | KnowledgeEntry id whose computable fields changed |
| `changes` | yes | `ComputableLogChange[]` |
| `session_id` | no | Opaque Session correlation (matches op `session_id`) |
| `message` | no | Human-readable presentation note |

**`ComputableLogChange`** (`common.schema.json#/definitions/ComputableLogChange`):

| Field | Required | Type |
|-------|----------|------|
| `path` | yes | Dot-path or JSON Pointer to changed field within `body.computable` |
| `previous` | no | `#/definitions/OpaqueJson` — any JSON value (scalar, array, object, or null) |
| `next` | no | `#/definitions/OpaqueJson` — any JSON value (scalar, array, object, or null) |

**`OpaqueJson`** (`common.schema.json#/definitions/OpaqueJson`): empty schema `{}` (draft-07 accepts any instance). Used by `ComputableLogChange.previous` / `.next`.

Generated TypeScript and Rust types MUST reflect the same opacity (not object-only maps). TypeScript: `OpaqueJson` / `unknown`. Rust: `serde_json::Value`.

---

#### Dual-concern example (ontology `"event"` vs TimelineEvent)

The same story beat may appear as **both** wire shapes — products choose mapping; protocol keeps names distinct:

| Wire artifact | Example |
|---------------|---------|
| KnowledgeEntry (`entry_type: "event"`) | KB fact node “Treaty of Ashford” with structured `body` |
| TimelineEvent | When-axis placement with `timeline_scale: "narrative"` and `timeline_event_id` |

Toy-world dual-concern fixture pair: `kb_tw_harbor_dawn_event` + `evt_tw_harbor_dawn` — see [`fixtures/toy-world/`](../../../fixtures/toy-world/). Beat-assisted outlining (moment-scale atoms, `precedes` order, `structural_role`) — [`domain-profile-narrative-structure.md`](../domain-profiles/domain-profile-narrative-structure.md).

---

### TimelineScale (L5 vocabulary)

Shared JSON Schema fragment: `common.schema.json#/definitions/TimelineScale`.

| Property | Value |
|----------|-------|
| JSON type | `string` (open — no `enum` in schema) |
| Core vocabulary | `brief`, `narrative`, `moment` (lowercase) |
| Wire field name | **`timeline_scale`** (not `tier`, `projection`, or product UI strings) |
| Appears on | `TimelineEvent.timeline_scale` (optional); `Scope.timeline_scale` refinement (optional) |

| Value | Semantics on the when-axis |
|-------|----------------------------|
| `brief` | Coarse world shape / era / age-at-a-glance |
| `narrative` | Human-paced ordered events (days–years) |
| `moment` | Scene / beat / sub-scene precision |

Products MAY emit values outside the core trio; adapters MUST round-trip unknown values. Tier names standardize **Timeline dimension semantics** — not any product’s canvas surface requirements.

---

### MindState (L5, optional `spoke-cognition`)

Standalone **temporal derivative** on the L5 when-axis, not a property of `TimelineEvent`. It presents a snapshot, a selected cognition projection and field-level change records; it is never current authority, a revision log or a replay engine.

Schema: `schemas/data/mind-state.schema.json`. Family contracts: [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md), [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md). Vocabulary: [`domain-profile-mental-state.md`](../domain-profiles/domain-profile-mental-state.md).

#### Required fields

| Field | Type | Semantics |
|-------|------|-----------|
| `schema_version` | integer | Wire version; align with `common.SchemaVersion` |
| `mind_state_id` | string | Stable id (opaque to protocol) |
| `holder_entry_id` | string | Holder KnowledgeEntry whose cognition/mental modules this record derives from |
| `extensions` | object | Namespace map (§Extensions) |

#### Optional protocol fields

| Field | Type | Semantics |
|-------|------|-----------|
| `canonical_name` | string | Human-stable label (min length 1) |
| `occurred_at` | string (RFC 3339) | When-axis placement of this derivative record |
| `sort_key` | string | Opaque ordering hint within a product timeline |
| `snapshot` | `MentalFieldMap` | Derivative snapshot over the nine open mental fields |
| `cognition` | `CognitionProjection` | Derivative selected standard-cognition projection; every item retains its source assessment context |
| `deltas` | `MindDelta[]` | Derivative change records since the prior mental state |
| `source_anchor` | `SourceAnchor` | Manuscript / scene anchor |
| `created_at` | string (RFC 3339) | Creation timestamp |
| `updated_at` | string (RFC 3339) | Last mutation timestamp |

#### Shared definitions (`MentalFieldMap`, `MindDelta`)

Both definitions live in `common.schema.json` (`#/definitions/MentalFieldMap`, `#/definitions/MindDelta`).

| Definition | Semantics |
|------------|-----------|
| `MentalFieldMap` | Open map over the nine optional mental-field names |
| `MindDelta` | `{ path, previous?, next? }`; `path` is an RFC 6901 JSON Pointer rooted at `/modules/mental/<field>`, `/modules/cognition/records` or `/modules/cognition/world_facts` |

#### Dual-concern (MindState vs authority vs when-axis)

| Wire artifact | Concern |
|---------------|---------|
| KnowledgeEntry (`entry_type: "character"`, profile `mind`, …) | Ontology label; carries no cognition attribution or temporal structure |
| Holder `modules.cognition.records` | Current authority for standard Belief, epistemic assessment and actual Perception |
| World-state `modules.cognition.world_facts` | Separate order-0 narrated WorldFact records without `q` |
| Holder `modules.mental` | Open nine-field authority for non-standard mental facets |
| `MindState` | L5 derivative snapshot / selected projection / deltas |
| `TimelineEvent` | L5 event; could-perceive observation metadata is distinct from actual Perception |

#### Illustrative instance

```json
{
  "schema_version": 1,
  "mind_state_id": "ms_01HXYZ",
  "holder_entry_id": "kb_mira",
  "canonical_name": "Mira — relieved after the Treaty of Ashford",
  "occurred_at": "1421-06-03T12:00:00Z",
  "snapshot": {
    "emotions": [{ "emotion": "relief", "intensity": 0.7 }],
    "goals": [{ "goal": "secure the harbor charter", "status": "active" }]
  },
  "deltas": [
    {
      "path": "/modules/mental/emotions",
      "previous": [{ "emotion": "anxious", "intensity": 0.8 }],
      "next": [{ "emotion": "relief", "intensity": 0.7 }]
    }
  ],
  "source_anchor": {
    "schema_version": 1,
    "source_id": "manuscript:book-1:ch-3",
    "span": { "start": 120, "end": 480 },
    "extensions": {}
  },
  "extensions": {}
}
```

Authoritative current values remain in the holder KnowledgeEntry cognition and mental modules, never in this record.

---

### Rule vs Finding (boundary)

`Rule` and `Finding` are **never interchangeable**. Collapsing them breaks `check` I/O semantics.

| Concern | Rule (L6) | Finding (L7) |
|---------|-----------|--------------|
| **Role** | Declarative checker **input** | Checker **output** |
| **Wire schema** | `schemas/data/rule.schema.json` | `schemas/data/finding.schema.json` |
| **Stable id** | `rule_id` | `finding_id` |
| **`check` direction** | Request: `rule_refs[]` and/or embedded `rules[]` | Response: `findings[]` |
| **Severity** | Optional `severity_hint` (checker hint) | Required `severity` |
| **Status vocabulary** | `draft`, `active`, `deprecated` (open string) | `open`, `resolved`, `dismissed` (open string) |
| **Constraint text** | Optional `statement` / `description` | Required `title` + `description` |
| **Remediation** | Not on Rule wire | Optional `suggested_fix`, `text_position` |
| **MUST NOT** | Appear in `findings[]` | Appear in `check` request as rules |

| Related concern | Product rule |
|-----------------|--------------|
| Adapter mapping | Product ontology labels map in **future adapter specs** / Showcases — not blockers for wire shapes |
| KnowledgeEntry `entry_type: "rule"` | Valid open ontology label on a KnowledgeEntry — distinct from L6 `Rule` wire object |
| Fork | Optional L5 capability — not required with `TimelineEvent` |

---

### Shared wire scalars (normative)

`schemas/common/common.schema.json` owns two scalar definitions shared by every wire family: `SchemaVersion` and `Timestamp`. Each is one closed accept-set. The schema validator, the generated types and the runtime validators of both stacks (`spoke-schemas` / `spoke-operations` in TypeScript and Rust) MUST give the same verdict for every value: what one accepts, none refuses, and the other way round. Revision integers are not a common-schema definition: their bounds are carried by the schema of the member that bears them or, for a member with no JSON Schema, by its port contract (§Revision integers).

**`SchemaVersion`.** `common.SchemaVersion` is an integer in the closed interval `[1, 2^53-1]`: at least `1` and at most `9007199254740991`. `9007199254740992` (`2^53`) and every larger value, `0`, negatives and non-integers are refused. Every member named `schema_version` has this type.

**`Timestamp`.** `common.Timestamp` is the RFC 3339 `date-time` production (RFC 3339 §5.6) with its offset present, and nothing else. The admitted grammar, in that ABNF:

| Production | Admitted |
|------------|----------|
| `date-time` | `full-date "T" full-time`; the `T` may be lower-case `t` |
| `full-date` | four ASCII digits (`0000`–`9999`), `-`, `01`–`12`, `-`, a two-digit day that exists in that month (`01`–`31`) |
| `partial-time` | `time-hour ":" time-minute ":" time-second [time-secfrac]` with `time-hour` `00`–`23`, `time-minute` `00`–`59`, `time-second` `00`–`60` |
| `time-secfrac` | `.` followed by one or more ASCII digits, of any length |
| `time-offset` | `Z` (or lower-case `z`) or `time-numoffset`: `+` or `-`, offset hours `00`–`23`, `:`, offset minutes `00`–`59` |

`time-second` `60` is the leap-second spelling; it is accepted on any date, without a leap-second table. `-00:00` is admitted. A value is admitted only when the whole string matches, so surrounding whitespace, a space in place of `T`, an offset-less (naive) spelling, a `UTC` suffix, an un-padded hour, minute or second, an offset without its minutes or colon, an offset beyond `±23:59`, and non-ASCII digits or signs are all refused.

| Admitted | Refused |
|----------|---------|
| `2026-11-23T10:00:00Z` | `2026-11-23 10:00:00Z` (space in place of `T`) |
| `2026-11-23T10:00:00+08:00` | `2026-11-23T10:00:00 UTC` (`UTC` suffix) |
| `2026-11-23t10:00:00.123z` | `2026-11-23T10:00:00` (no offset) |
| `2026-07-23T09:00:60Z` (leap second) | `2026-02-30T09:00:00Z` (no such day) |
| `2026-11-23T09:00:00-00:00` | `2026-11-23T10:00:5Z` (un-padded second) |
| `2026-11-23T09:00:00+23:59` | `2026-11-23T10:00:00+24:00` (offset out of range) |

Every member typed `Timestamp` — the `created_at` / `updated_at` envelopes, `ComputableLogEntry.logged_at`, `ConnectSession.opened_at`, `Judgment.created_at` and every other `$ref` to this definition under `schemas/` — is validated against this grammar at the wire boundary and by the runtime validators; a validator MUST NOT accept a spelling the grammar refuses. `+08:00` and `Z` are both valid spellings and a receiver MUST accept each.

`StoredTimestamp` — the type of `created_at` / `updated_at` on a replayed `RevisionSnapshot` ([`spoke-history.md`](spoke-history.md) §`RevisionSnapshot`) — admits exactly the same grammar and replays the stored spelling byte-for-byte: a valid `+08:00` or fractional-second spelling comes back as written, never re-spelled as `Z`.

**Revision integers.** Every revision-typed wire integer is an exact integer in the closed interval `[0, 2^53]`: at least `0` and at most `9007199254740992`. `9007199254740993` (`2^53 + 1`) and every larger value, negatives and non-integers are refused. The family has six members:

| Member | Where it rides |
|--------|----------------|
| `revision` | The optimistic-concurrency revision of `KnowledgeEntry` and `Relation`, the `RevisionSnapshot` of `history.revisions.get`, and the `history.revisions.get` request; the injected revision on capability-gated `AssembleEntry` and `exclude_injected[].revision`; and the pinned revision on `HydrationHandle` / `KnowledgeViewEntry` |
| `deleted`, `floor_revision` | `HistoryPruneResult` of `history.revisions.prune` |
| `keep` | `HistoryRevisionsPruneRequest` |
| `expected_base_revision` | The compare-and-swap fence of a conditional `knowledge.put` / `relation.put` |
| `source_revision` | The `knowledge.adopt` request and `AdoptionAnchor` |

Other members named `revision` — the per-object optimistic-concurrency counters of the `spoke-memory` objects, `Judgment.evidence[].revision` and `Judgment.target.revision` (`schemas/data/judgment.schema.json`) — sit inside the same interval. The two `Judgment` members are narrowed to the closed interval `[1, 2^53-1]`: `Judgment.evidence[].revision` is required, `Judgment.target.revision` is optional and carries that interval whenever it is present. A member's own schema may narrow the interval (for example `minimum: 1`); it can never widen it. A nullable member (`floor_revision`, `expected_base_revision`) carries the interval whenever it is present.

The inclusive `[0, 2^53]` bound is asserted on the parsed integer value. A host whose JSON parser cannot preserve integers above `2^53` (IEEE-754) therefore refuses the first representable value above `2^53`, and exact refusal of an unrepresentable wire literal is a parser-level property, not a validator-level one. The published wire bound remains `2^53`.

---

### Shared envelope pattern

Every durable data object schema MUST:

1. Declare `"$schema": "http://json-schema.org/draft-07/schema#"` and a stable `$id` under `https://spoke42.invalid/schemas/...`.
2. Include top-level `schema_version` (typed `common.SchemaVersion` — §Shared wire scalars) in `required`.
3. Set `additionalProperties: false` on the protocol object.
4. Include `extensions` (see §Extensions) in `required` — use `{}` when empty.
5. Reference shared defs from `schemas/common/common.schema.json` via `$ref` (identifiers, timestamps, extension map).

---

### KnowledgeEntry envelope

#### Required fields

| Field | Type | Semantics |
|-------|------|-----------|
| `schema_version` | integer | Wire version; align with `common.SchemaVersion` |
| `entry_id` | string | Stable id (opaque to protocol; products choose prefix/format) |
| `entry_type` | string | Open string; core vocabulary in §Open vocabulary |
| `canonical_name` | string | Human-stable name (min length 1) |
| `status` | string | Open string; core vocabulary in §Open vocabulary |
| `body` | object | Closed L2 payload (`additionalProperties: false`); see §Body rules |
| `extensions` | object | Namespace map (§Extensions) |

#### Optional protocol fields

| Field | Type | Semantics |
|-------|------|-----------|
| `revision` | integer ≥ 0 | OCC / optimistic concurrency |
| `source_anchor` | `SourceAnchor` | Provenance pointer (`$ref` to data schema) |
| `created_at` | string (RFC 3339) | Creation timestamp |
| `updated_at` | string (RFC 3339) | Last mutation timestamp |
| `modules` | `ModuleMap` | Optional cross-product functional-dialect bag; capability-flagged (`narrative-modules`); see §Modules |
| `owner` | string (`minLength: 1`) | Opaque holder KnowledgeEntry `entry_id` (`ke-ownership` optional); absent = unspecified ownership — see §Ownership governance (`ke-ownership` optional) |
| `disclosure` | string (`minLength: 1`) | Open governance disclosure vocabulary (`ke-ownership` optional); core value `owner-private` — see §Ownership governance (`ke-ownership` optional) |

#### Body rules

`body` is a **closed** JSON object: `additionalProperties: false`. Only the keys below are valid on the wire. Product-specific or lossy-round-trip fields belong in `extensions.<namespace>` — not as extra `body` keys.

| Key | Required on `body` | Type | Semantics |
|-----|-------------------|------|-----------|
| `summary` | no | string | Short human blurb; `assemble` MAY emit `snippet` from trimmed non-empty `summary` (see [`spoke-operations.md`](spoke-operations.md)) |
| `tags` | no | string[] | Free-form labels |
| `attributes` | no | `BodyAttribute[]` | Trait list; duplicate `trait_type` allowed |
| `state` | no | `ComputableFieldMap` | Static durable computable state (`l2-computable` optional) |
| `computable` | no | `ComputableFieldMap` | Dynamic Session-scoped projection (`l2-computable` optional) |

Empty `body: {}` is valid for `spoke-baseline` — no L2 key is required.

#### BodyAttribute

Shared JSON Schema fragment: `common.schema.json#/definitions/BodyAttribute`. ERC721-style trait item for `body.attributes[]`.

| Field | Required | Type | Semantics |
|-------|----------|------|-----------|
| `trait_type` | yes | string (`minLength: 1`) | Trait name / metadata key |
| `value` | yes | string \| number \| boolean | Scalar trait value only — no nested object or array |
| `display_type` | no | string | Optional presentation hint (e.g. `"number"`, `"date"`) |
| `max_value` | no | number | Optional numeric ceiling hint |

| Rule | Requirement |
|------|-------------|
| Item shape | `additionalProperties: false` on each trait object |
| Array level | Duplicate `trait_type` **allowed** — multi-valued metadata uses multiple items |
| Nested values | Not in `value`; use multiple traits or `extensions.<namespace>` |

```json
{
  "trait_type": "affiliation",
  "value": "Guild",
  "display_type": "string"
}
```

#### Computable body (`l2-computable` optional)

Products declaring **`l2-computable`** MAY use two documented optional keys under `body`. Both share **`ComputableFieldMap`** (`common.schema.json#/definitions/ComputableFieldMap`): an open JSON object (`additionalProperties: true`) for product domain values. Protocol does **not** require WASM bytecode or executable artifacts in required fields.

| Key | Role | Lifecycle |
|-----|------|-----------|
| **`state`** | Static durable computable state | Authoritative on disk pre-Session and after settle |
| **`computable`** | Dynamic Session-scoped projection | Absent or inert pre-Session; mutates mid-Session only; merged into `state` at settle |

**Session lifecycle (normative):**

| Phase | `body.state` | `body.computable` |
|-------|--------------|-------------------|
| Pre-Session | Present (when capability used) | Absent or inert |
| Session start | Unchanged | Initialized from `state` (typically via `project` op) |
| Mid-Session | MUST NOT be silently rewritten | Only subtree that mutates |
| Session end | Receives merged values from `computable` | Cleared or inert after settle (typically via `compute` op with `settle: true`) |

**Session** is a lifecycle concept — not `entry_type`, not a durable KnowledgeEntry, not a top-level wire object. Correlation uses op-level `session_id` (see [`spoke-ops.md`](spoke-ops.md) §Optional ops).

**Dual-concern:** Moment `computable_logs` on TimelineEvent are presentation for field history — distinct from L7 **Finding** checker output.

---

```json
{
  "schema_version": 1,
  "entry_id": "kb_01HXYZ",
  "entry_type": "character",
  "canonical_name": "Mira Vale",
  "status": "confirmed",
  "body": {
    "summary": "Protagonist; reluctant cartographer.",
    "tags": ["pov"],
    "attributes": [
      { "trait_type": "role", "value": "protagonist" }
    ]
  },
  "source_anchor": {
    "schema_version": 1,
    "source_id": "manuscript:book-1:ch-3",
    "span": { "start": 120, "end": 480 },
    "extensions": {}
  },
  "revision": 2,
  "created_at": "2026-07-23T08:00:00Z",
  "updated_at": "2026-07-23T09:15:00Z",
  "extensions": {
    "my_product": { "world_id": "wld_abc" }
  }
}
```

#### Illustrative instance (`l2-computable` — mid-Session)

```json
{
  "schema_version": 1,
  "entry_id": "kb_sim_01",
  "entry_type": "item",
  "canonical_name": "Harbor simulation",
  "status": "confirmed",
  "body": {
    "summary": "Tide and cargo model for Ashford harbor.",
    "state": { "tide_level": 2.1, "cargo_tons": 40 },
    "computable": { "tide_level": 2.4, "cargo_tons": 38 }
  },
  "extensions": {}
}
```

Pre-Session and post-settle: omit `computable` or leave inert; `state` holds durable values.

#### Ownership governance (`ke-ownership` optional)

Two optional envelope fields carry **governance** — who holds an entry and how it may be disclosed. Both are wire-optional properties of the existing closed KE object (`additionalProperties: false`) — not a new ownership object or `modules` namespace — and the capability adds no schema file, port, or required field. JSON Schema remains the executable wire SSOT for the requirements below; normative decision, rejected alternatives, and helper behavior: [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md) §§1–2.

| Field | Type | Semantics |
|-------|------|-----------|
| `owner` | string (`minLength: 1`) | Opaque `entry_id` of the holder KnowledgeEntry in the product's collaboration context |
| `disclosure` | string (`minLength: 1`, open) | Governance disclosure vocabulary; the sole core value is `owner-private` |

| Rule | Requirement |
|------|-------------|
| **Absent `owner`** | **Unspecified ownership** — **not** a `world` owner, public truth, or world consensus. The protocol reserves no subject-type enum and no `world` token; a world, actor, or group is an ordinary holder KE |
| **Absent `disclosure`** | Shared **within the already selected KB context** — not public access outside that context and not a claim about epistemic truth |
| **`owner-private`** | Requires a non-empty `owner`; the core predicate fails closed on a malformed private entry |
| **Unknown disclosure values** | Open, round-trippable vocabulary: adapters MUST preserve unknown strings verbatim, and core helpers MUST NOT reinterpret an unknown value as shared. Additional audience semantics belong to a Domain Profile — the disclosure vocabulary MUST NOT be closed with a JSON Schema `enum` |
| **Holder reference** | Reference resolution is product-owned; the wire need not embed the holder or prove that it appears in the same payload |

Core visibility truth table — pure, no I/O, exact string comparison (identifiers are not normalized):

| Disclosure | Owner / viewpoint | Core visibility result |
|------------|-------------------|------------------------|
| Absent | Any, including unspecified | Include within the caller's pre-scoped KB |
| `owner-private` | Both present and exactly equal | Include |
| `owner-private` | Missing owner, missing viewpoint, or unequal | Exclude |
| Unknown non-empty value | Any | Exclude |

**`Scope.viewpoint`** is the reader context supplying the comparison target: a non-empty holder-KE `entry_id` defined once in `common.schema.json#/definitions/Scope`. `check` and `assemble` consume it through their existing `$ref`; neither gains a request-only sibling selector, and `scope_id` stays opaque — it is neither parsed for viewpoint nor overloaded with an owner convention. Missing `viewpoint` names no subject and grants no private visibility. A viewpoint is a reader context, not merely an owner-equality filter and **not** an authorization credential: it may consume shared entries held by other holders alongside its own private entries. Existing `entry_ids` / `entry_types` / `source_id` refinements compose by **AND** with the disclosure predicate. Full `Scope` field table: [`spoke-ops.md`](spoke-ops.md) §Scope.

| Concern | Authority |
|---------|-----------|
| Entry governance (`owner` / `disclosure`) | That KnowledgeEntry |
| Holder identity | Existing holder KnowledgeEntry referenced by `entry_id` — no subject registry or ownership Entity |
| Standard cognition stance and labels | Holder `modules.cognition` — narrative content, **not** a grant of governance access |
| Temporal mental changes | `MindState`, strictly derivative — not an ownership registry |
| Storage write authority / OCC | Existing data-store revision contracts — unrelated to the entry's narrative owner |
| Authentication, authorization, view composition, audience evaluation | Product runtime / Domain Profile |

**Single authority per fact.** Governance MUST NOT be mirrored into cognition records or labels, `extensions`, a separate subject object, or a temporal record: a belief label may be mistaken or stale and cannot override an entry's disclosure. `TimelineEvent` scope matching is unchanged — a KE governance field creates no event-visibility model.

A host that exchanges these fields or honors viewpoint semantics declares `ke-ownership` (§Host capabilities); a non-declaring host MUST NOT accept a request requiring the capability and silently return an unfiltered success or strip governance before forwarding it. Capability selection/rejection stays at the product boundary, and this capability adds no connect dispatch rule. Pure helpers consume supplied data without fetching manifests, taking a capability boolean, or performing holder lookup, inference, audience expansion, ranking, or I/O — calling the ownership-aware surface is the caller's opt-in, and fields absent on baseline data retain baseline behavior. Check, assemble, and fork variants consume the same shared scope filtering and MUST observe the same visibility result.

---

### Relation

Directed edge between two KnowledgeEntries (or KnowledgeEntry ↔ SourceAnchor when products need anchor linkage).

| Field | Required | Type |
|-------|----------|------|
| `schema_version` | yes | integer |
| `relation_id` | yes | string |
| `relation_type` | yes | string (open; core list in §Open vocabulary) |
| `from_id` | yes | string |
| `to_id` | yes | string |
| `extensions` | yes | object |

Optional: `label`, `metadata` (object, open), `revision` (integer ≥ 0, optimistic concurrency), `created_at`, `updated_at`.

#### Persisted-entity OCC parity (normative guardrail)

Any SPOKE entity that (a) has a dedicated write `*Port` family and (b) is the subject of a create-or-update orchestrated op MUST carry structural `revision` (integer ≥ 0) and MUST be persisted through `put*(entity, expectedBaseRevision)` where `expectedBaseRevision` is `null`/`None` on create and the stored revision on update. This rule applies to:

| Entity | OCC port | Orchestrated op | Status |
|--------|----------|-----------------|--------|
| `KnowledgeEntry` | `KnowledgeEntryPort` (`getKnowledgeEntry` + `putKnowledgeEntry(entry, expectedBaseRevision)`) | `orchestrateUpsert`, `orchestratePromote` | **OCC parity delivered** |
| `Relation` | `RelationPort` (`getRelation` + `putRelation(relation, expectedBaseRevision)`) | `orchestrateRelate` | **OCC parity delivered** |

**Exemptions — entities that do NOT carry structural OCC or an `expectedBaseRevision` write signature:**

| Entity | Reason (architecture) |
|--------|-----------------------|
| `Finding` | Bulk checker output via `putFindings`; products replace sets atomically, not RMW a single finding id through relate-style per-id OCC (`putFindings` is a batch operation, not a create-or-update on one id) |
| `Rule` | Read/query port (`RuleQueryPort`) only; no create-or-update persistence op on the baseline write surface |
| `HostCapabilityManifest` | Read port (`HostManifestPort`) only; persistence lifecycle stays product-side |
| `TimelineEvent` | Product-owned world history; protocol owns wire shape only, not write-port OCC or a baseline persistence port |
| `MindState` | Product-owned temporal derivative history; protocol owns wire shape only (`spoke-cognition`), not write-port OCC or a baseline persistence port |
| `SourceAnchor` | Embedded inside `KnowledgeEntry`, not independently persisted |
| `AssemblePacket` | Ephemeral op output; never persisted |

**OCC codes:** `STORED_REVISION_STALE` / `REVISION_CONFLICT` are reused across all persisted-entity update paths (upsert, promote, relate). No parallel per-entity OCC code families.

---

### SourceAnchor

Pointer to a source artifact span (manuscript, scene, external URI).

| Field | Required | Type |
|-------|----------|------|
| `schema_version` | yes | integer |
| `source_id` | yes | string (opaque locator; products define grammar) |
| `extensions` | yes | object |

Optional: `span` (`{ "start": number, "end": number }`), `label`, `mime_type`, `span_digest`, `source_snapshot`.

`span_digest` is a closed object with required `algorithm` and `value`. `algorithm` is the string `"sha256"`; `value` is exactly 64 lowercase hexadecimal characters. The digest covers the raw bytes of the resolved span when `span` is present, or the whole source when it is absent.

`source_snapshot` is a closed object with required `revision` and optional `system`. `revision` is a non-empty immutable identifier such as a commit hash, content id, or published version. `system` is a non-empty open string naming the versioning system when known.

The two members are independent: either may appear without the other. Validators check their shape; source fetching, immutability verification, and drift detection remain product responsibilities. A checker that detects drift emits a `Finding` and leaves the stored anchor unchanged.

---

### Finding

Checker output — **not** a KnowledgeEntry body.

| Field | Required | Type |
|-------|----------|------|
| `schema_version` | yes | integer |
| `finding_id` | yes | string |
| `severity` | yes | string (open; core: `info`, `warning`, `error`) |
| `status` | yes | string (open; core: `open`, `resolved`, `dismissed`) |
| `title` | yes | string |
| `description` | yes | string |
| `extensions` | yes | object |

Optional: `kind`, `target_entry_id`, `source_anchor`, `suggested_fix`, `text_position` (object), `created_at`, `updated_at`.

**Status transitions (cross-product minimum):** enforced by `@42ch/spoke-operations` — see [`spoke-operations.md` §Finding lifecycle](spoke-operations.md#2-finding-lifecycle--finding). Wire schema keeps `status` as open string; library enforces the core transition table.

---

### AssemblePacket

**Wire-only context payload** — no compute semantics in the data schema. Normative ops boundary: [`spoke-ops.md` §`assemble` wire-only](spoke-ops.md#assemble-wire-only-boundary-normative).

| Field | Required | Type |
|-------|----------|------|
| `schema_version` | yes | integer |
| `packet_id` | yes | string |
| `entries` | yes | array of `AssembleEntry` |
| `extensions` | yes | object |
| `modules` | no | `ModuleMap` — optional cross-product functional-dialect bag; capability-flagged (`narrative-modules`); see §Modules |

#### AssembleEntry (inline definition)

| Field | Required | Type |
|-------|----------|------|
| `entry_id` | yes | string |
| `entry_type` | yes | string |
| `canonical_name` | yes | string |
| `snippet` | no | string (trimmed text for context window) |
| `revision` | no | integer `[0, 2^53]` — the injected revision; present exactly once when `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated, absent under baseline (`spoke-baseline` packet shape unchanged) |

`entries` MAY embed full `KnowledgeEntry` objects only when an op response schema explicitly `$ref`s `knowledge-entry.schema.json` instead of `AssembleEntry` — default is the slim entry shape above.

Under either composing capability, an authorized candidate without a concrete `KnowledgeEntry.revision` fails the whole operation with `INVALID_PACKET_INPUT` and no partial packet; revision `0` is never synthesized and absence is never a wildcard. This requirement is limited to the slim capability-gated `AssembleEntry`: a no-view knowledge get/list keeps the full `KnowledgeEntry` / `KnowledgeEntry[]` shape and preserves any existing optional `revision` unchanged whether or not `spoke-knowledge-view` is negotiated. When a view is requested under the negotiated capability, each entry additionally carries the L0/L1 view members `summary`, `layers` and `outline` (§Knowledge views).

**Out of scope in v0.1 data schema:** ranking scores, retrieval provenance, token budgets, model routing hints — products place those under `extensions.<namespace>` if needed.

---

### Knowledge views (`spoke-knowledge-view`)

The view surface is served by the knowledge get/list carriers, `assemble`, and the `knowledge.hydrate` L2 operation ([`spoke-knowledge-view.md`](spoke-knowledge-view.md)). A host that has not negotiated `spoke-knowledge-view` refuses a view request with `capability_missing` before the handler runs. The full contract — request carrier, layer semantics, handle validation, hydration, refusal precedence and serving order — is [`spoke-knowledge-view.md`](spoke-knowledge-view.md); this section owns the wire shapes.

`knowledge_view?: { layers: KnowledgeViewLayer[] }` is a request member of the knowledge get/list carriers and of `AssembleRequest`; it is never placed on the shared `Scope`, which `check` also consumes. A knowledge get/list **without** `knowledge_view` keeps the full `KnowledgeEntry` / `KnowledgeEntry[]` response and its existing optional `revision`, whether or not `spoke-knowledge-view` is negotiated; only a view request returns the bare view payload described here. On `assemble`, `knowledge_view` requires `spoke-knowledge-view` in addition to `spoke-baseline` and adds the L0/L1 view members to every `AssembleEntry` while `snippet` keeps its baseline behavior; L2 remains hydration-only.

A capability-gated `KnowledgeViewEntry` replaces the full `KnowledgeEntry` as the bare payload on view responses. The layer set is non-empty and unique; input order has no semantic effect. L1 includes L0, so singleton `layers: ["l1"]` is accepted and normalized to canonical `layers: ["l0", "l1"]`.

```ts
type KnowledgeViewLayer = "l0" | "l1" | "l2";

interface KnowledgeViewRequest {
  layers: KnowledgeViewLayer[]; // non-empty, unique; input order is not semantic
}

interface HydrationHandle {
  entry_id: string;
  revision: number;             // exact integer in [0, 2^53]
  section_id: string;           // non-empty; opaque within (entry_id, revision)
  label: string;                // required, non-empty navigation text
  byte_size: number;            // exact UTF-8 byte length, >= 0
  byte_range?: { start: number; end: number }; // optional half-open UTF-8 [start, end)
  digest?: { algorithm: "sha256"; value: string }; // 64 lowercase hex over section bytes
}

interface KnowledgeViewEntry {                 // L0
  entry_id: string;
  entry_type: string;
  canonical_name: string;
  revision: number;             // required exact integer in [0, 2^53]
  summary?: string;
  layers: ("l0" | "l1")[];     // canonical ["l0"] or ["l0", "l1"]
  outline?: HydrationHandle[]; // present iff "l1" ∈ layers; [] when the entry has no sections
}
```

| Layer | Payload responsibility | Contains | Never contains |
|-------|------------------------|----------|----------------|
| **L0 card** | Identity and a one-line description for browsing | `entry_id`, `entry_type`, `canonical_name`, `revision`, `summary` when present | Attribute maps, section bodies, source metadata |
| **L1 outline** | Navigation: what the entry contains and how to fetch it | Everything in L0, plus one hydration handle per section with its label and byte size | Section text, descendant bodies |
| **L2 span** | The text a handle names, at the version the handle pinned | Text, section id, `revision`, optional byte range and digest | Other sections, metadata the caller did not request |

#### Bare get/list responses

Under `spoke-knowledge-view`, a knowledge get request carrying `knowledge_view` returns one bare `KnowledgeViewEntry`; a list request returns a bare `KnowledgeViewEntry[]`. There is no wrapper or response discriminator because the request identifies the shape. L0 contains identity, revision and optional summary only; `summary` copies `body.summary` verbatim when that member is present and a string, and is never trimmed, coerced or replaced by the assemble `snippet`. L1 adds handles and never section or descendant bodies. L2 is served only by `knowledge.hydrate`; list, get and assemble never return it. A request names only the selected node and never implicitly traverses children. A section-less entry requested at L1 returns `outline: []` and succeeds.

| Request | Outcome |
|---|---|
| `layers` outside `l0` / `l1` / `l2`, an empty set, or a duplicate layer | Ordinary schema decoding failure: `INVALID_INPUT`, no `details.reason`, no partial result |
| `l2` in a list, get or assemble request | Schema-valid but receiver-unsupported: `invalid_input`, `details.reason = "unsupported_view_layer"`, `details.layer = "l2"`; no entry, span or fallback body |

#### Section handles

Sections are provider-defined catalog data carried by a protocol-defined handle. The protocol does not add a `sections` member to `KnowledgeEntry.body`, infer sections from `body` or `source_anchor`, or prescribe a provider parser; providers own discovery, identifiers, labels, text, encoding and deterministic outline order.

- `section_id` is non-empty, opaque and stable only within one `(entry_id, revision)`. It is not globally unique, and the same spelling in another revision names no implicit relationship.
- `label` is required non-empty text so an L1 outline is navigable without a further read.
- `byte_size` is the exact number of bytes in the pinned section text encoded as UTF-8. Zero is valid.
- When `byte_range` is present, `0 <= start <= end`, both endpoints are exact integers in `[0, 2^53]`, and `end - start === byte_size`. The range is relative to the provider-defined canonical UTF-8 entry representation for that `(entry_id, revision)`, not to the whole source and not to `SourceAnchor.span`; all ranged handles for one revision use the same representation. When absent, the handle still pins `(entry_id, revision, section_id)` and `byte_size` but makes no offset claim.
- `digest`, when present, is `{algorithm: "sha256", value: <64 lowercase hex>}` over the exact UTF-8 section bytes and is independent of `byte_range`.
- A handle is data, not a credential: anyone may construct one and it grants nothing. Hydration re-authorizes every handle against the entry's current disclosure and the caller's admitted scope before any byte is read; a handle to an entry the caller may not read answers a generic absence and never a newer revision.

Pinned hydration is served by `knowledge.hydrate` (`schemas/ops/knowledge-hydrate-request.schema.json` / `knowledge-hydrate-response.schema.json`), gated on `spoke-knowledge-view`:

```ts
interface KnowledgeHydrateRequest {
  handles: HydrationHandle[];     // 1..1000; unique (entry_id, revision, section_id)
}

interface KnowledgeHydrateSpan {
  handle: HydrationHandle;        // the exact requested handle, echoed member for member
  text: string;                   // pinned UTF-8 section text
}

interface KnowledgeHydrateResponse {
  spans: KnowledgeHydrateSpan[];  // servable handles only, in request order
}
```

The complete handle set is validated before capability, admission or any port call; a violation is `INVALID_INPUT` with `details.field` and no partial result. A handle the host cannot serve is omitted from `spans` — one generic absence with no marker, code or count. A returned span is verified (echoed handle, UTF-8 length equal to `byte_size`, carried SHA-256 digest); a provider reject passes through unchanged and a verification fault is `INVALID_PACKET_INPUT` with `details = {entry_id, section_id, field, capability: "spoke-knowledge-view"}`. L2 stays refused by get/list/assemble with `details.reason = "unsupported_view_layer"`; the full serving, port and client contract is [`spoke-knowledge-view.md`](spoke-knowledge-view.md) §Pinned hydration.

---

### Extensions (normative)

```json
"extensions": {
  "my_product": { },
  "other_product": { }
}
```

| Rule | Requirement |
|------|-------------|
| Namespace keys | Product-chosen ids — `^[a-z][a-z0-9_-]*$` |
| Values | Opaque JSON objects (`additionalProperties: true` per namespace value) |
| Unknown namespaces | Adapters MUST preserve on round-trip |
| Unknown keys inside a namespace | Adapters MUST preserve on round-trip |
| Merge / preserve semantics | [`spoke-operations.md`](spoke-operations.md) (`mergeExtensionMaps`, `preserveExtensionMaps`) |
| Core fields | MUST NOT use open `additionalProperties` on the protocol object as a substitute for `extensions` |
| Empty | `extensions: {}` is valid |

Shared JSON Schema fragment: `common.schema.json#/definitions/ExtensionMap`.

### Modules (normative)

```json
"modules": {
  "activation": { },
  "placement": [ ],
  "cognition": { },
  "mental": { },
  "relational": { },
  "shared": { },
  "observation": { }
}
```

| Rule | Requirement |
|------|-------------|
| Presence | Optional on KnowledgeEntry + AssemblePacket + TimelineEvent; **not** required; absent and empty valid |
| Capability | Bag opt-in via `narrative-modules`; closed cognition and observation semantics additionally require `spoke-cognition` |
| Namespace keys | Functional-dialect ids — `^[a-z][a-z0-9_-]*$` (e.g. `activation`, `pack`, `placement`, `activation_trace`, `cognition`, `mental`, `relational`, `shared`, `observation`) |
| Values | Structured JSON — object **or** array (`ModuleMap` `anyOf`); open dialect inner shapes stay handbook-defined, while `modules.cognition` is the closed cognition module |
| Unknown namespaces | Adapters MUST preserve on round-trip |
| Merge / preserve semantics | [`spoke-operations.md`](spoke-operations.md) (`mergeModuleMaps`, `preserveModuleMaps`) |
| Category | Functional dialects ∈ `modules.*`; product bags ∈ `extensions.<product>` |

Shared JSON Schema fragment: `common.schema.json#/definitions/ModuleMap`.

#### Cognition family dialects

| Dialect | Home | Capability | Role |
|---------|------|------------|------|
| `modules.cognition` | holder KnowledgeEntry (world facts on designated world-state entry) | `narrative-modules` + `spoke-cognition` | Closed standard records/world facts; holder-side current authority |
| `modules.mental` | holder KnowledgeEntry `modules` | `narrative-modules` | Open nine-field vocabulary; `beliefs` is derivative only |
| `modules.observation` | `TimelineEvent.modules` | `narrative-modules` (bag) + `spoke-cognition` | Could-perceive observers and open access metadata |

Exact record/filter/projection shapes: [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md). Ownership boundary: [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md).

#### Narrative Pack dialects

| Dialect | Home | Capability | Role |
|---------|------|------------|------|
| `modules.mental` (Participant Pack) | holder KnowledgeEntry | `narrative-modules` | 25 participant slots over the nine fields; legacy and unknown values stay valid |
| `modules.relational` (Dyadic Pack) | holder KnowledgeEntry | `narrative-modules` | One holder's half of a dyad; 10 slots; every structured item names `counterparty_entry_id` |
| `modules.shared` (Shared Pack) | group or world KnowledgeEntry | `narrative-modules` | 5 collective slots |

A container is recognized by at least one known slot key for its Pack and field group. `pack_version` is reserved container metadata, Participant containers may also carry reserved `psychometric_profile` / `velocity_tier`, and every non-reserved unknown key is an extension slot that round-trips verbatim. A host that declares a Pack reads its containers with the stored `pack_version` schema and refuses an unserved version; a host that does not preserves them without version validation.

Carriers, inventory and versioning: [`narrative-pack-reference-bundle.md`](../domain-profiles/narrative-pack-reference-bundle.md). Item envelope: [`domain-profile-narrative-slot-item.md`](../domain-profiles/domain-profile-narrative-slot-item.md). Container validation: [`domain-profile-narrative-pack-validation.md`](../domain-profiles/domain-profile-narrative-pack-validation.md).

Bag placement for product `extensions` vs cross-product `modules.*`: [`spoke-extension-modules.md`](../extensions/spoke-extension-modules.md).

---

### Open vocabulary

`entry_type`, KnowledgeEntry `status`, `relation_type`, and Finding `severity`/`status` are **open strings** in v0.1 schemas (`type: string` with no `enum`). Schemas document the core vocabulary in `description` fields; closure to `enum` waits until adapter specs prove stability.

#### Core `entry_type` vocabulary (documented, not enforced)

Cross-product narrative set used by the protocol core list. Order: baseline narrative types, authoring extras, then canvas-sync additions.

| Value | Typical use |
|-------|-------------|
| `character` | Person / agent |
| `location` | Place |
| `event` | Ontology label for plot / story-beat facts; **≠** L5 `TimelineEvent` wire object |
| `scene` | Scene unit |
| `act` | Structural act (script / screenplay) |
| `organization` | Group / faction |
| `item` | Object / artifact |
| `conflict` | Dramatic conflict unit |
| `info_point` | Foreshadowing / revelation hook |
| `era` | World-timeline era / brief marker |
| `worldbuilding` | Encyclopedia / lore entry |
| `note` | Free-form author note |
| `research` | External research note |
| `ability` | Skill / power / capability KnowledgeEntry (canvas baseline) |
| `rule` | World rule / constraint **ontology label** on a KnowledgeEntry; **≠** L6 `Rule` wire object (`rule_id`, `kind`, `statement`, `target_entry_types`) |

**Extension policy:** products MAY emit values outside this list. Adapters MUST round-trip unknown values without normalization. Profile-specific types (`dialogue`, `beat`, `mind`, `species`, `magic_system`, …) belong in **Domain Profile** / adapter specs — not in this core table or in schema `description` core lists.

#### Research canvas coverage (ontology)

Normative mirror of the Spoke Protocol Research canvas `TYPE_MAP`. Integrators cite this table — not the canvas alone — for baseline vs profile vs deferred decisions.

| Canvas `spoke` | Decision | Integrator note |
|----------------|----------|-----------------|
| `character` | **Keep** (core) | Baseline |
| `location`* | **Keep** (core) | Open string; `*` = adapter profile annotation in canvas |
| `event` | **Keep** (core) | Ontology label; ≠ `TimelineEvent` wire object |
| `scene` | **Keep** (core) | Baseline |
| `act` | **Keep** (core) | Baseline |
| `organization` | **Keep** (core) | Baseline |
| `item` | **Keep** (core) | Baseline |
| `ability` | **Add** (core) | Skill / power / capability KnowledgeEntry |
| `conflict` | **Keep** (core) | Baseline |
| `info_point` | **Keep** (core) | Foreshadowing / revelation hook |
| `era` | **Keep** (core) | Brief-scale timeline marker |
| `worldbuilding`* | **Keep** (core) | Lore / encyclopedia; `*` = profile variants |
| `rule`* | **Add** (core) | Ontology label `entry_type: "rule"`; **≠** L6 `Rule` object |
| `note`, `research` | **Keep** (core) | Authoring extras; not shown on canvas `TYPE_MAP` |
| `dialogue` | **Profile-only** | Domain Profile / adapter spec |
| `beat` | **Profile-only** | [`domain-profile-narrative-structure.md`](../domain-profiles/domain-profile-narrative-structure.md) |
| `mind` | **Profile-only** | Mental-state ontology label on a KnowledgeEntry; **≠** `MindState` L5 wire object |
| `species`, `magic_system` | **Profile-only** | Typically under worldbuilding profile |

**Dual-concern quick reference:**

| Integrator question | Answer |
|---------------------|--------|
| `entry_type: "rule"` on a KnowledgeEntry — is that the L6 `Rule` object? | **No.** KB ontology label only. L6 rules use `rule.schema.json` + `rule_id`. |
| `target_entry_types` on a `Rule` — what does it filter? | KnowledgeEntry **`entry_type`** strings (e.g. `character`, `event`), not `Rule` object kinds. |
| `entry_type: "event"` vs `TimelineEvent`? | KB fact node vs L5 when-axis object. `Scope` uses `entry_types` vs `timeline_event_ids` separately. |
| Session vs TimelineEvent vs Finding? | Session = lifecycle (`session_id` on ops); TimelineEvent = when-axis; `computable_logs` = presentation; Finding = checker output. |
| Filter TimelineEvents by branch? | Optional `Scope.fork_id` — strict equality on `TimelineEvent.fork_id` (`l5-fork`); events without `fork_id` do not match. |
| Should `dialogue` / `beat` be in the core table? | **No.** Profile-only per baseline lock. |
| `entry_type: "mind"` (or `"belief"`) vs `MindState`? | **No.** KB ontology label only. `MindState` is the derivative L5 record under `spoke-cognition` — the same separation as `event` vs `TimelineEvent`. |
| `MindState` vs `TimelineEvent`? | Both L5 temporal objects, different concerns: `MindState` = derivative presentation of holder cognition and mental state; `TimelineEvent` = what happened (when-axis). |
| Where does standard cognition authoritatively live? | Holder KnowledgeEntry `modules.cognition` (world facts on the designated world-state entry). `MindState` is derivative only — never a second authority. |
| Should `mind` be in the core table? | **No.** Profile-only per baseline lock (same as `dialogue` / `beat`). |

#### Core KnowledgeEntry `status` vocabulary (documented, not enforced)

| Value | Semantics |
|-------|-----------|
| `provisional` | Candidate / unreviewed |
| `confirmed` | Accepted canonical |
| `deprecated` | Superseded but retained |
| `merged` | Absorbed into another KnowledgeEntry |
| `deleted` | Tombstone / soft delete |

**Status transitions (cross-product minimum):** enforced by `@42ch/spoke-operations` — see [`spoke-operations.md` §KnowledgeEntry lifecycle](spoke-operations.md#6-knowledgeentry-lifecycle--knowledge-entry). Wire schema keeps `status` as open string; library enforces the core transition table. **Active** statuses for uniqueness: `provisional`, `confirmed` only.

**`deprecated` → `merged` excluded:** merge absorbs an active canonical KnowledgeEntry into a target; a deprecated row is already superseded — restore to `confirmed` (or merge from `provisional`/`confirmed`) before absorb.

#### Core `relation_type` vocabulary (starter set)

`related_to`, `parent_of`, `member_of`, `located_in`, `participates_in`, `causes`, `foreshadows`

#### Extension policy summary

| Concern | Rule |
|---------|------|
| Unknown values | Round-trip verbatim |
| Closed enums | Open vocabulary; per-product tables published in adapter specs / Showcases |
| Product-only types | `extensions.<namespace>` or open `entry_type` string |
| Documentation | Adapter specs and Showcases own per-product tables |

---

### Vocabulary boundaries (CONCEPTS alignment)

- **KnowledgeEntry** — atomic Knowledge Base entry in SPOKE wire form
- **Scope** — shared `Scope` object (`scope_id` required) for `check` / `assemble`; optional `extensions` (`ExtensionMap`) carries product-scoped query metadata (matchers ignore); World/Book ids in op `extensions`, `Scope.extensions`, or adapters — full field table in [`spoke-ops.md`](spoke-ops.md) §Scope
- **owner / disclosure / Scope.viewpoint** — optional `ke-ownership` governance carrier on the KnowledgeEntry envelope plus the shared reader selector; absence means unspecified ownership / shared within the selected KB context; core disclosure value `owner-private`; not a subject registry, belief stance, or authorization credential — see §Ownership governance (`ke-ownership` optional) and [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md)
- **TimelineScale** — L5 tier vocabulary (`brief` / `narrative` / `moment`) on `TimelineEvent` and optional `Scope` filter — see §TimelineScale
- **ForkId** — opaque branch identity (`l5-fork`) on `TimelineEvent.fork_id`, `TimelineEvent.parent_fork_id`, and optional `Scope.fork_id` — see §Fork fields
- **Domain Profile** — published ontology vocabulary per product/integration; core `entry_type` stays open string — see [`spoke-protocol-layers.md`](spoke-protocol-layers.md); narrative-structure / Beat mapping — [`domain-profile-narrative-structure.md`](../domain-profiles/domain-profile-narrative-structure.md); lore-activation (`modules.activation`) — [`domain-profile-lore-activation.md`](../domain-profiles/domain-profile-lore-activation.md); mental-state (`modules.cognition` / `modules.mental` / `modules.observation`) — [`domain-profile-mental-state.md`](../domain-profiles/domain-profile-mental-state.md)
- **TimelineEvent** — L5 temporal wire object (when-axis); distinct from KnowledgeEntry `entry_type: "event"` labels
- **MindState** — L5 temporal derivative record under optional `spoke-cognition`; distinct from ontology labels (`entry_type: "character"`, profile `mind`) and from `TimelineEvent`; see §MindState
- **spoke-cognition** — optional capability family: closed attributable cognition records, WorldFact, observation semantics, selection/projection, derivative MindState and served Memory cognition; not `spoke-baseline` — see [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md)
- **MentalFieldMap / MindDelta** — shared defs (`common.schema.json#/definitions/…`) for `MindState.snapshot` / `MindState.deltas[]`; `MindDelta.path` is an RFC 6901 pointer into permitted module roots
- **modules.cognition / modules.mental / modules.observation** — cross-product functional dialects; current standard cognition and world facts on holder/world KnowledgeEntry `modules`, open nine-field mental vocabulary on holder `modules`, could-perceive metadata on `TimelineEvent.modules`
- **Session** — optional `l2-computable` lifecycle (not `entry_type`, not durable wire object); see §Computable body
- **ComputableFieldMap** — open object for `body.state` and `body.computable` under `l2-computable`
- **BodyAttribute** — scalar trait item in `body.attributes[]` (`trait_type` + `value`; optional `display_type`, `max_value`)
- **ComputableLogEntry** — Moment-scale presentation on `TimelineEvent.computable_logs` (not Finding)
- **World KB / Author Memory** — World KB stays a product-local store mapped via adapters. Author Memory is standardized as the optional `spoke-memory` capability family: thirteen models in `schemas/data/` (reusing `SourceAnchor` and the common primitives) and 34 `memory.*` ops, documented in [`spoke-memory.md`](../memory/spoke-memory.md) rather than duplicated here. A product that does not implement the family keeps memory product-local and MUST NOT emulate memory semantics through KnowledgeEntry, `modules.*`, `Scope.viewpoint`, or `port.*` ops (`MEM-R019`); memory grants are self-contained and never consult `ke-ownership` (`MEM-R020`)
- **Finding** — checker output, not a KnowledgeEntry body
- **HostCapabilityManifest** — in-process adapter self-description (`host_id`, `roles`, `capabilities`, `namespaces`); distinct from KnowledgeEntry
- **Host role** — open string in `HostCapabilityManifest.roles[]`; core vocabulary: `data-store`, `input-source`, `checker`, `assembler`, `computable-engine`
- **Namespace attribution** — integrator maps manifest `namespaces[]` → owning `host_id` for `extensions.<ns>` folklore; exclusivity per collaboration context

---

### Conformance (data layer)

- [x] Each **committed** baseline and optional-capability wire object in this doc (KnowledgeEntry through TimelineEvent) has a draft-07 schema under `schemas/data/` (or `schemas/common/` for shared defs)
- [x] Umbrella + this doc list the same object set; `Rule` and `TimelineEvent` schemas committed
- [x] `HostCapabilityManifest` schema committed at `schemas/data/host-capability-manifest.schema.json` with field rules in §HostCapabilityManifest
- [x] `entry_type` / `status` fields are `type: string` without `enum`; core vocabulary appears in `description`

### Non-goals (data layer)

- Product object mapping implementations (adapter iteration)
- Closed enums for all entry types
- Required Fork / world-history fields in baseline compliance
- Required WASM or computable KnowledgeEntry bodies (optional `l2-computable` capability only)
- Golden product DTO round-trips (protocol `fixtures/toy-world/` delivered fixtures conformance slice — see [`fixtures/toy-world/README.md`](../../../fixtures/toy-world/README.md); product DTO maps remain adapter work)

### See also

| Doc | Topic |
|-----|-------|
| [`spoke-protocol.md`](spoke-protocol.md) | Umbrella framing, extensions, codegen layout |
| [`spoke-protocol-layers.md`](spoke-protocol-layers.md) | L0–L8 map, capability levels, Rule vs Finding |
| [`spoke-extension-modules.md`](../extensions/spoke-extension-modules.md) | Core / modules / extensions naming triad |
| [`domain-profile-narrative-structure.md`](../domain-profiles/domain-profile-narrative-structure.md) | Narrative-structure Domain Profile — Beat mapping |
| [`domain-profile-lore-activation.md`](../domain-profiles/domain-profile-lore-activation.md) | Lore-activation Domain Profile — `modules.activation` |
| [`domain-profile-mental-state.md`](../domain-profiles/domain-profile-mental-state.md) | Mental-state Domain Profile — `modules.cognition` / `modules.mental` / `modules.observation` + derivative MindState |
| [`domain-profile-narrative-slot-item.md`](../domain-profiles/domain-profile-narrative-slot-item.md) | Slot-item identity, closed envelope and `MindDelta.item_key` |
| [`narrative-pack-reference-bundle.md`](../domain-profiles/narrative-pack-reference-bundle.md) | Narrative Pack carriers, 25/10/5 inventory, schema contract and versioning |
| [`domain-profile-narrative-pack-validation.md`](../domain-profiles/domain-profile-narrative-pack-validation.md) | Pack-container recognition, version selection, partition and lineage validation |
| [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md) | Cognition family authority, ownership and derivative boundary |
| [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md) | `ke-ownership` flag; `owner` / `disclosure` placement, `Scope.viewpoint` semantics, core visibility boundary; rejected alternatives |
| [`spoke-ops.md`](spoke-ops.md) | Ops that consume these data shapes (`check`, `assemble`, …) |
| [`spoke-operations.md`](spoke-operations.md) | Lifecycle helpers (extensions, Finding status, promote, AssemblePacket builders) |
| [`schemas/README.md`](../../../schemas/README.md) | Schema file checklist |
| [`CONCEPTS.md`](../../../CONCEPTS.md) | Vocabulary boundaries (KnowledgeEntry vs product stores) |

## Invariants

- Every durable data object schema MUST declare draft-07 `$schema` and a stable `$id` under `https://spoke42.invalid/schemas/...`, include top-level `schema_version` (typed `common.SchemaVersion`) in `required`, set `additionalProperties: false`, require `extensions` (use `{}` when empty), and `$ref` the shared defs in `common.schema.json`.
- `Rule` and `Finding` are never interchangeable: a Rule MUST NOT appear in `findings[]`, and a Finding MUST NOT appear in a `check` request as rules.
- Baseline `TimelineEvent` MUST NOT require branch metadata (`spoke-baseline` excludes required Fork); when `parent_fork_id` is present `fork_id` SHOULD also be present, and `parent_fork_id` MUST NOT equal `fork_id`.
- Computable log entries MUST NOT reuse Finding fields (`finding_id`, `severity`, `title`, `suggested_fix`, …); generated TypeScript and Rust types MUST reflect opaque JSON (`unknown` / `OpaqueJson`, `serde_json::Value`) rather than object-only maps.
- Adapters MUST preserve unknown `extensions` namespaces and unknown keys inside a namespace on round-trip, and MUST preserve unknown `modules` namespaces on round-trip; empty `extensions` / `modules` bags are valid and MUST NOT be dropped. Core fields MUST NOT use open `additionalProperties` as a substitute for `extensions`.
- Cross-field tool consistency is a spec-level MUST enforced by validation helpers: every `tools[].capability_id` also appears in the same manifest's `capabilities[]`, is unique within `tools[]`, and equals that descriptor's `op`.
- Within one collaboration context, each namespace string in `namespaces[]` MUST appear on at most one `host_id`; manifest `extensions` MUST NOT duplicate `roles`, `capabilities`, `namespaces` or `module_packs`.
- `entry_type`, KnowledgeEntry `status`, `relation_type`, and Finding `severity` / `status` stay `type: string` with no `enum`; the core vocabulary is documented in `description` fields only.
- `SchemaVersion`, `Timestamp` and the revision integers MUST stay inside the intervals and grammar of §Shared wire scalars, and the schema validator, the generated types and the runtime validators of both stacks MUST give the same verdict for every value.

## Where it lives

| Path | Content |
|------|---------|
| `schemas/data/knowledge-entry.schema.json` | KnowledgeEntry envelope, closed `body`, optional `body.state` / `body.computable` |
| `schemas/data/relation.schema.json` | Relation graph object |
| `schemas/data/source-anchor.schema.json` | SourceAnchor provenance pointer |
| `schemas/data/finding.schema.json` | Finding checker output |
| `schemas/data/assemble-packet.schema.json` | AssemblePacket context payload |
| `schemas/data/host-capability-manifest.schema.json` | HostCapabilityManifest self-description |
| `schemas/data/rule.schema.json`, `schemas/data/timeline-event.schema.json` | L6 Rule, L5 TimelineEvent |
| `schemas/data/tool-descriptor.schema.json` | ToolDescriptor ABIs |
| `schemas/data/cognition.schema.json`, `schemas/data/mind-state.schema.json` | Optional `spoke-cognition` records and derivative MindState |
| `schemas/data/narrative-slot-item.schema.json` | Closed slot-item envelope and `SlotItemProvenance` |
| `schemas/data/narrative-participant-pack.schema.json`, `schemas/data/narrative-dyadic-pack.schema.json`, `schemas/data/narrative-shared-pack.schema.json` | Narrative Pack containers for the 25/10/5 slot inventories |
| `schemas/common/common.schema.json` | `SchemaVersion`, `Timestamp`, `ExtensionMap`, `ModuleMap`, `OpaqueJson`, `BodyAttribute`, `ComputableFieldMap`, `ComputableLogEntry`, `TimelineScale`, `ForkId`, `MentalFieldMap`, `MindDelta` |
| `CONCEPTS.md` | Vocabulary boundaries (KnowledgeEntry vs product stores) |

Commands: `pnpm run verify-codegen`; conformance fixtures live at `fixtures/toy-world/`.

## Change obligations

- Field added, renamed or tightened on a data object → update that object's field table in §Current state, its schema under `schemas/data/`, the conformance fixtures, and the regenerated packages in the same commit.
- New durable data object → update §Current state core objects here, the umbrella schema inventory in `spoke-protocol.md`, and `schemas/README.md`.
- Change to `extensions` or `modules` round-trip semantics → update §Current state extensions / modules sections and the matching helper contract in `spoke-operations.md`.
- Change to open vocabulary or a new closed cognition dialect → update §Current state open vocabulary and §Vocabulary boundaries here plus the cognition contract pages.
- Change to an OCC-bearing persisted entity → update §Current state Relation / Persisted-entity OCC parity here and the port contract in `spoke-operations.md`.
- Change to a shared wire scalar (`SchemaVersion`, `Timestamp`, a revision integer) → update §Shared wire scalars here, the matching definition in `schemas/common/common.schema.json` (or the member's own schema), §Revision integers in [`spoke-connect.md`](../connect/spoke-connect.md), and the regenerated packages in the same commit.
