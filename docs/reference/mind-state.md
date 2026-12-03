---
title: MindState
---

# MindState

First-class temporal mental-state record (L5, optional `spoke-cognition`) — a standalone wire object on the when-axis that records how a holder's mental state changes over time. Required: `schema_version`, `mind_state_id`, `holder_entry_id`, `extensions`.

## When to use

Use `MindState` when the temporal course of a mental state is itself the interchange fact: false-belief structures, dramatic-irony structures, or any "who knows, believes, perceives, wants, or feels what at time t" record. `MindState` is strictly **derivative** — the holder KnowledgeEntry's `modules.cognition` (standard cognition records) and `modules.mental` (the nine-field mental vocabulary: `identity`, `beliefs`, `attention`, `goals`, `intentions`, `emotions`, `dispositions`, `norms`, `constraints`) carry the authoritative values, and this record presents them over time. `modules.mental.beliefs` holds derivative summary, count or reference data.

## Minimal example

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
  "extensions": {}
}
```

## Field table

| Field | Type | Notes |
|-------|------|-------|
| `schema_version` | SchemaVersion | Required |
| `mind_state_id` | string ≥ 1 char | Stable id, opaque to the protocol |
| `holder_entry_id` | string ≥ 1 char | The mental actor's KnowledgeEntry `entry_id`; the derivative source |
| `canonical_name` | string ≥ 1 char, optional | Human-stable label |
| `occurred_at` | Timestamp, optional | When the mental state held |
| `sort_key` | string, optional | Opaque ordering hint within a mental-state timeline |
| `snapshot` | MentalFieldMap, optional | Derivative full-field snapshot of the holder's mental state at this point |
| `deltas` | MindDelta[], optional | Derivative field-level change records since the prior mental state |
| `cognition` | CognitionProjection, optional | Derivative projection of the selected holder-side cognition authority, with all retained matching assessments and the current-view trace |
| `source_anchor` | SourceAnchor, optional | Manuscript or scene anchor |
| `created_at` / `updated_at` | Timestamp, optional | |
| `extensions` | ExtensionMap | Required |

Every `MindDelta.path` is an RFC 6901 JSON Pointer rooted at `/modules/mental/<field>` (any of the nine fields), `/modules/cognition/records/...` or `/modules/cognition/world_facts/...`. Deltas are presentation only.

## Relational and shared carriers

`modules.relational` on a holder entry carries that holder's half of a dyad toward one named counterpart (`counterparty_entry_id`, non-empty and different from the holder). The other participant keeps its own half, and the protocol never merges, averages or requires agreement. `modules.shared` on a group or world entry carries state the group or world holds together: the Dyadic Pack defines 10 slots over the first carrier and the Shared Pack 5 over the second. Both are `narrative-modules` dialects; a host that declares no Pack preserves them verbatim. The holder entry remains the authority and `MindState` stays derivative. Slot topology: [Reference Bundle](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/narrative-pack-reference-bundle.md).

## Slot items and Pack validation

A structured value under a known Pack slot is a closed slot item with `item_key` (opaque, unique within holder/module/slot) and at least one of `provenance` or `origin`, plus a namespaced `extensions` payload bag, `counterparty_entry_id` required on Dyadic items and forbidden on every other item, and optional `supersedes_item_key` / `valid_from` / `valid_until`. A Pack container is recognized by at least one known slot key for its Pack and, for a Participant container, of that field's slot group; `pack_version` is reserved metadata, and a Participant container may also carry reserved `psychometric_profile` / `velocity_tier`. A declaring host validates the stored version and reports known / reserved / extension partitions; lineage stays scoped to `(holder entry, module, slot)` and no current view is selected. Raw `ModuleMap` merge is value-identical, a known slot's item array merges item by item when the `item_key` sequence matches, and a present `extensions: {}` stays distinct from an absent bag in generated types. Validation contract: [Pack validation profile](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-narrative-pack-validation.md).

## Open loops

The current Pack baseline is Participant version 1, Dyadic version 2 and Shared version 2. From Pack version 2, the Dyadic Pack slot `relationship.open_loop` and the Shared Pack slot `storyworld.open_loop` accept a closed lifecycle record: `DyadicOpenLoop` on the dyadic slot (OpenLoop's members plus the required `counterparty_entry_id`) and `OpenLoop` on the shared slot. Every record carries `status` (`open`, or terminal `resolved` / `cancelled` / `invalidated`), a required namespaced `scope_kind` (`{ ns, id }` open-vocabulary kind copied from Memory `Subject.kind`, never authorization input) and a `statement`; `closed_at` is present on every terminal status and absent on `open`, and `resolution` is allowed only on `resolved` — a `CognitionReference` consistent with the record's provenance, or inline text for an origin-only loop.

The lifecycle is one-way: exactly `open → resolved`, `open → cancelled` and `open → invalidated` are valid. A closed loop never reopens, terminal-to-terminal transitions are refused, and a renewed commitment is a new item — not a transition — that may link to its predecessor via `supersedes_item_key` when applicable. The boolean predicates `isOpenLoopStatusTransition` (TypeScript) and `is_open_loop_status_transition` (Rust) are total over the status strings: they return `true` for exactly the three allowed edges and `false` for an unknown status or any other pair. The pure, non-mutating transition helpers `transitionOpenLoopStatus` (TypeScript) and `transition_open_loop_status` (Rust, over the public `OpenLoopRecord` trait) take string status inputs and return a result: an unknown string refuses `INVALID_STATUS` (`{ status }`), every refused edge refuses `INVALID_STATUS_TRANSITION` (`{ from, to }`), and an allowed edge yields a new record that changes only `status` and `closed_at` while preserving the concrete variant. Rust `OpenLoopRecord::set_closed` returns `SpokeResult<()>` and refuses a caller-constructed `Timestamp` outside the four-digit UTC year with `INVALID_INPUT` (`{ field: "closed_at", reason: "out_of_range" }`); TypeScript copies the supplied `closedAt` string verbatim. Neither helper decides that a loop should close, sets `resolution`, or performs recall, ranking or automatic closure.

## Capability: `spoke-cognition`

`spoke-cognition` is one optional capability flag, with no subflags. On this surface a host implements the `MindState` temporal record, `modules.cognition` on the holder KnowledgeEntry, `modules.observation` on `TimelineEvent.modules`, and `Scope.cognition` selection with attribution-preserving projection. A host that also serves Memory implements recorded-at-time `Content.cognition` validation and the `cognition_filter` reads. Advertisement covers only the surfaces a host actually serves, and the manifest string alone is not conformance evidence; negotiation reuses the signed-hello intersection, and an unsupported requirement rejects the whole request with `details.reason: "unsupported_cognition_requirement"`. Mental-state engines (belief revision, ToM inference, observation rendering) are product-owned. See [Protocol reference — Cognition negotiation and rejection](/reference/protocol#cognition-negotiation-and-rejection).

## Derivative cognition projection

`MindState.cognition` carries a `CognitionProjection` of the selected holder-side records. A `current` projection carries, per assessed item, the identified selection policy and the traced input/selected record ids; a `recorded_at` projection carries the historical records without a current selection. Every item keeps its own `assessment_context`, all retained matching assessments remain in `assessments`, and disagreements are preserved rather than averaged. An `assessed` item appears only for records the filter matched. A `no_record` item is not a matching record: it appears only when the filter exactly addresses holder, complete target identity, `assessment_context.context_id` and an explicit fork predicate, and the authorized source holds no record for that compound key in the selection's `view` before optional predicates — an omitted fork is a wildcard, and an ordinary empty result is `items: []` ([data model §Selection and projection](/reference/data-model#selection-and-projection)). Event `modules.observation` says who could perceive; a `PerceptionRecord` says what a holder actually captured.

## Field tables and handbook

Field-level detail lives on the reference and spec surfaces:

- [Data model reference — Cognition](/reference/data-model#cognition-spoke-cognition) — record shapes, `q` and optional metrics, filter grammar and projection rules.
- [Data-model field tables — §MindState](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/protocol/spoke-data-model.md) — required / optional fields and shared `MentalFieldMap` / `MindDelta` definitions.
- [Mental-state Domain Profile](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-mental-state.md) — `modules.mental` nine-field vocabulary, `modules.observation`, MindState record sketch.
- [Narrative slot-item profile](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-narrative-slot-item.md) — closed item envelope, `item_key` scope, provenance-or-origin and `MindDelta.item_key`.
- [Narrative Pack Reference Bundle](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/narrative-pack-reference-bundle.md) — carriers, 25/10/5 slot inventory, schema contract and versioning.
- [Narrative Pack validation profile](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/domain-profiles/domain-profile-narrative-pack-validation.md) — recognition, version selection, partitions, lineage and diagnostics.
- [OpenLoop wire definitions](https://github.com/42ch-dev/spoke/blob/main/schemas/data/narrative-slot-item.schema.json) — `OpenLoop`, `OpenLoopStatus`, `OpenLoopScopeKind`, `OpenLoopResolution`; owning slots in the [Dyadic](https://github.com/42ch-dev/spoke/blob/main/schemas/data/narrative-dyadic-pack.schema.json) and [Shared](https://github.com/42ch-dev/spoke/blob/main/schemas/data/narrative-shared-pack.schema.json) Pack schemas.
- OpenLoop transition helpers — [`open-loop.ts`](https://github.com/42ch-dev/spoke/blob/main/packages/spoke-operations/src/narrative/open-loop.ts) (TypeScript) and [`open_loop.rs`](https://github.com/42ch-dev/spoke/blob/main/crates/spoke-operations/src/narrative/open_loop.rs) (Rust `OpenLoopRecord`).
- [MindState schema](https://github.com/42ch-dev/spoke/blob/main/schemas/data/mind-state.schema.json) — the committed wire schema.

## Related

- [Data model reference](/reference/data-model) — the durable objects, including TimelineEvent (when-axis), CognitionRecord and the MindState / ontology-label distinction.
- [Protocol reference](/reference/protocol) — capability flags, negotiation and rejection.
- [Concepts](/explanation/concepts) — layers and dual-concern pairs.
