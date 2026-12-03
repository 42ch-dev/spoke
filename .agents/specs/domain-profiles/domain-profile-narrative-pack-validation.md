# Domain Profile — Narrative Pack Validation

> **Status:** Domain Profile
> **Document class:** Handbook — pure validation of Narrative Pack containers and slot-item lineage
> **Capabilities:** `narrative-modules`
> **Wire SSOT:** `schemas/data/narrative-*-pack.schema.json`

## Scope

Pure, offline validation of Narrative Pack containers and of slot-item lineage and validity: the caller-supplied context, container recognition, stored-version selection, key partitioning, slot dispatch, lineage and interval rules, diagnostics, shared vectors, and TypeScript/Rust parity.

Validation covers the protocol — identity, provenance-or-origin, carrier rules, lineage/validity and the item `extensions` bag shape — and never the content of a product payload.

Out of scope: product current-view selection or validity evaluation policies; closed cognition-record lineage (`supersedes_record_id` and temporal cutoff); WorldFact and Memory cognition lineage; manifest discovery, router composition or negotiation; validation or interpretation of payload content inside `extensions`; a core-owned vocabulary for slot content.

## Current state

### Caller-supplied validation context

The validator receives:

- `holder_entry_id`: the holder whose module is validated.
- `module`: the module namespace being validated.
- `declared_packs`: all three Pack ids required, each mapped to the integer versions the host serves; an empty array is the explicit opt-out for that Pack. The context is complete before module validation runs: a missing key is refused at the boundary as `invalid_declared_packs` (§ Diagnostics), and omission is not an opt-out.
- The module value, including sibling items required for lineage checks.

The context contains no manifest object, peer list, router, storage handle or I/O capability.

### Host adapter duty (decided, not yet implemented)

The helper this section names does not exist yet.

`declared_packs` is built by the **host adapter**, never by the pure validator. The host adapter MUST obtain it from its own `HostCapabilityManifest` through `narrativePacksFromManifest(manifest)` (TypeScript, `packages/spoke-operations/src/narrative/manifest-packs.ts`, returning `SpokeResult<NarrativeValidationContext["declared_packs"]>`) or `narrative_packs_from_manifest(&manifest)` (Rust, `crates/spoke-operations/src/narrative/manifest_packs.rs`, returning `SpokeResult<NarrativeDeclaredPacks>`), both exported from the package / crate barrel, and MUST propagate the helper's reject: a manifest whose `extensions` restate `module_packs` rejects with `INVALID_INPUT`, `details.reason = "duplicate_module_packs"`, `details.field = "extensions"` and the first restatement's `details.namespace` / `details.key`. The helper checks the restatement first and maps only a manifest that passes: `participant`, `dyadic` and `shared` receive the member's arrays copied exactly — integers, order and duplicates preserved — and an absent Pack, or an absent member, maps to `[]`, so the context always carries all three keys. The restatement predicate is in [`spoke-data-model.md`](../protocol/spoke-data-model.md) §Module packs (optional).

`validateNarrativeModule` / `validate_narrative_module` keep receiving only the context: they read no manifest and are unchanged.

### Types

| TypeScript | Rust | Shape |
|---|---|---|
| `NarrativeValidationContext` | `NarrativeValidationContext` | `holder_entry_id`, `module`, `declared_packs` |
| `NarrativeContainerPartition` | `NarrativeContainerPartition` | `container`, `recognized`, optional `pack_version`, `known_slots`, `reserved_metadata`, `extension_slots` |
| `NarrativeModulePartition` | `NarrativeModulePartition` | `module`, `pack`, `containers` |
| `narrativePacksFromManifest` | `narrative_packs_from_manifest` | Host adapter helper (decided, not yet implemented): `HostCapabilityManifest` → `declared_packs`, or the restatement reject (§Host adapter duty) |

### API and argument order

| TypeScript | Rust |
|---|---|
| `validateNarrativeModule(value: unknown, context: NarrativeValidationContext): SpokeResult<NarrativeModulePartition>` | `validate_narrative_module(value: &Value, context: &NarrativeValidationContext) -> SpokeResult<NarrativeModulePartition>` |

The value comes first and the context second, like `validateUpsertKnowledgeEntry(candidate, context)`. The value is the `modules.mental` object for Participant and the `modules.relational` or `modules.shared` value for the other two.

### Result

- Participant: one container entry per object-valued mental field, in the settled nine-field order; a field with any other value yields no entry. Dyadic and Shared: one entry with `container: ""` when the module value is an object, none otherwise. A module value that is not an object is accepted with no containers.
- `recognized: false` means no key of the container is a known slot for that container's scope (Participant: the field's own group). `pack_version` is absent and the three key arrays are empty.
- `recognized: true` reports `known_slots`, `reserved_metadata` and `extension_slots`, which partition the container's keys, whether or not the host declares the Pack. `pack_version` is present only when the Pack is declared and the stored value is an integer of at least 1.
- Every reported array is sorted in UTF-16 code-unit order.

### Recognition and version behavior

1. Partition keys into known slots, reserved metadata and extension slots; for Participant, only a slot of the container's own field group is a known slot.
2. If a container has no known slot key, treat it as legacy and preserve it.
3. If the host does not declare the Pack, preserve the recognized container without validating `pack_version` or reserved metadata.
4. If the host declares the Pack and the recognized container lacks a `pack_version` that passes the shared schema-version gate, refuse with `invalid_input`, `reason=invalid_pack_version`; validate no slot.
5. If the host declares the Pack and the stored integer version is served, validate with that version's schema.
6. If the host declares the Pack but not the stored version, refuse with `invalid_input`, `details.reason="unsupported_pack_version"`, `details.pack` and `details.version`; validate no slot.

### Validation order

The context boundary runs first: all three `declared_packs` keys must be present, and a missing one is refused as `invalid_declared_packs` before any container is visited. Containers are then visited in result order; the first failure is returned and nothing after it is validated.

1. A container with no known slot key is legacy: record it and stop.
2. A container whose Pack the host does not declare: record its partitions and stop. No version, reserved metadata or slot is validated.
3. `pack_version` passes the shared schema-version gate — a safe integer in `[1, 2^53-1]` — else `invalid_pack_version`.
4. That version is in `declared_packs[pack]`, else `unsupported_pack_version` with `pack` and `version`. No slot is validated.
5. Participant `psychometric_profile` and `velocity_tier`, when present, are strings of length at least 1, else `invalid_reserved_metadata`.
6. Each known slot in key order: a string is text; an object is validated by `validateSlotItem`; an array by `validateSlotItems`; any other value is `invalid_slot_item` at the slot. An item rejection keeps its `reason` and reports the item's `field` under the container path. The item rules are those of [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md) § Item validators: a direct member outside the envelope (for the scope's module) is refused, and `extensions` is checked for bag shape only; payload content is neither inspected nor used in any decision.
7. Lineage over each slot's items, per § Lineage and interval rules.

### Lineage and interval rules

Structured slot items may carry:

- `supersedes_item_key?: string`
- `valid_from?: Timestamp`
- `valid_until?: Timestamp`

Rules:

- The predecessor is in the same `(holder entry, module, slot)`.
- Lineage is acyclic and rejects self-reference.
- The member is absent or one non-empty id, never a list.
- `valid_from <= valid_until`; both use the existing RFC 3339 grammar and the comparison rule below.
- Slot items never carry `supersedes_record_id`.
- A successor never mutates the predecessor or changes attribution, `q` or stored bytes.
- Multiple successors of one predecessor remain valid.
- No helper walks, ranks, filters or selects a current view, and no helper evaluates whether an interval is currently in force.

Record-level validation checks shape; module-level validation checks sibling lineage. Slot-item validation never reads `assessment_context`. Evaluation details:

- A slot's items are its single object or every element of its array; a text slot has none.
- `supersedes_item_key` must equal the `item_key` of another item of that slot: a key absent from the slot, or the item's own key, is `invalid_lineage` with `details.item_key` set to the referenced key. A key from another holder, module or slot is simply absent, so the same rule covers it.
- A cycle is found by following `supersedes_item_key` from each item in item order; a walk that returns to an item on its own path is `invalid_lineage`, reported at the item where that walk started. Several successors of one predecessor are valid.
- `valid_from` and `valid_until` must each pass the strict RFC 3339 grammar, else `invalid_slot_item` at that member. `valid_from` must not be later than `valid_until`, else `invalid_validity_interval` at `valid_until`. Both languages compare by the same integer arithmetic on the parsed fields, never through a platform date-time type: seconds are `days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60 + second - offset_seconds` with `second` allowed to be 60, then the fractional digits are compared as decimal strings padded with zeros to equal length. `Z`, `z` and `+00:00` are equal, `.5` equals `.500`, and `23:59:60` sorts after `23:59:59`.

### Diagnostics

Every refusal is `INVALID_INPUT` (`SpokeRejectCode.INVALID_INPUT`, `SpokeRejectCode::InvalidInput`) with `details.reason`, an optional `details.field` and the reason-specific keys below. `message` is human text and is not compared across languages. `details.field` uses the member-path grammar the cognition validators already share: a member matching `^[A-Za-z_][A-Za-z0-9_]*$` is joined by `.`, array indices render as `[i]`, and every other member as `["name"]`; a root failure omits it. Slot names contain a dot, so they always render bracketed; a namespace with `-` does too.

| `details.reason` | `details.field` | Other details | Raised by |
|---|---|---|---|
| `invalid_declared_packs` | `declared_packs.<pack>` for the first missing key in `participant`, `dyadic`, `shared` order | — | context boundary before `validateNarrativeModule` |
| `missing_item_key` | item path, `item_key` | — | `validateSlotItem` |
| `missing_provenance_or_origin` | omitted | — | `validateSlotItem` |
| `invalid_slot_item` | failing member, the first unknown direct member in UTF-16 order, the offending `extensions` namespace, or omitted for a root failure | — | item and module validators |
| `duplicate_item_key` | later element | `item_key` | `validateSlotItems` |
| `invalid_pack_version` | container path, `pack_version` | `pack` | `validateNarrativeModule` |
| `unsupported_pack_version` | container path, `pack_version` | `pack`, `version` | `validateNarrativeModule` |
| `invalid_reserved_metadata` | container path, member | `pack` | `validateNarrativeModule` |
| `invalid_lineage` | item path, `supersedes_item_key` | `item_key` | `validateNarrativeModule` |
| `invalid_validity_interval` | item path, `valid_until` | — | `validateSlotItem` |

The container path is the field name for Participant and empty for Dyadic and Shared: `goals["user.goal"][1].item_key`, `goals.pack_version`, `["relationship.gift"][0].counterparty_entry_id`, `pack_version`.

### Shared vectors

`fixtures/narrative/pack-validation-vectors.json` is `{ "vectors": [...] }`. Each vector carries `id`, `holder_entry_id`, `module`, `declared_packs`, `input` and `expect`; every vector's `declared_packs` is complete, with all three Pack keys, and `expect` is `{ "accept": { "containers": [...] } }` with the full expected partition, or `{ "reject": { "reason", "field", ... } }` with `field` `null` when omitted. `fixtures/narrative/slot-item-vectors.json` uses the same envelope with `scope` in place of the validation context.

### TypeScript/Rust parity rules

These rules bind every narrative validator.

1. Each shared JSON vector file drives both suites: `slot-item-vectors.json`, `pack-inventory-cases.json`, `round-trip-cases.json` and `pack-validation-vectors.json`.
2. Both languages reach the same accept or reject decision for every vector.
3. For every rejection both produce the same `code`, `details.reason`, `details.field` and reason-specific keys.
4. For every module-validator acceptance both produce the same partition arrays in the same order.
5. Arrays are ordered by UTF-16 code unit; Rust sorts by the key's `encode_utf16()` sequence.
6. Strings are compared exactly, and non-empty means length at least 1 without trimming.
7. An integer follows the existing `schema_version` gate in both languages — a safe integer in `[1, 2^53-1]` — so an integral float spelling such as `1.0` is accepted in both, as JavaScript has one number type.
8. Timestamps are ordered by the arithmetic in § Lineage and interval rules.
9. `validateMindState` returns a boolean and `validate_mind_state` a `SpokeResult`; they are compared at decision level only, and Rust details follow the existing `mind_state` precedent.
10. Value-identical round-trip stays with the existing preserve helpers; the narrative vectors re-assert it for relational and shared containers.

## Invariants

- Validation is pure and offline: no reference resolution, storage access, manifest read or I/O.
- Decided, not yet implemented (§Host adapter duty): the host adapter, never the pure validator, builds `declared_packs`; it MUST obtain it through `narrativePacksFromManifest` / `narrative_packs_from_manifest` and MUST propagate that helper's `duplicate_module_packs` reject. `validateNarrativeModule` / `validate_narrative_module` receive the context only.
- A container with no known slot key is reported as `recognized: false` and preserved; partitions are reported for a recognized container whether or not the host declares its Pack.
- On a declaring host, a recognized container whose `pack_version` fails the shared schema-version gate (`[1, 2^53-1]`) is refused as `invalid_pack_version`, distinct from `unsupported_pack_version`; the same container is preserved verbatim on an opted-out host.
- All three Pack keys are present in a valid `declared_packs` context; an empty array is the explicit opt-out for that Pack, and omission is a malformed context rather than an opt-out. A Pack with an empty array is preserved without version, reserved-metadata or slot validation.
- A recognized container's known, reserved and extension keys are partitioned deterministically, and every reported array is sorted in UTF-16 code-unit order.
- A Participant container is recognized only by a known slot of its own field group; a slot from another group is an extension slot.
- Lineage is scoped to `(holder entry, module, slot)` and is acyclic with a single predecessor; self-reference and a missing predecessor are rejected, several successors of one predecessor remain valid.
- `valid_from` and `valid_until` compare by field arithmetic on parsed RFC 3339 fields, never through a platform date-time type; interval evaluation is product-owned.
- Slot-item validation never reads `assessment_context`, and no helper walks, ranks or filters lineage or selects a current view.
- A superseded item remains in every authorized source set it matched, and a projection whose policy ignores lineage returns the same result as before the members existed.
- No `supersedes_fact_id`, generic `supersedes`, `epistemic_status`, lineage walker or current-view algorithm exists.
- Every refusal carries a frozen `details.reason` and `details.field`, and both languages agree on decision, code, reason, field and partition order.

## Where it lives

| Surface | Path |
|---|---|
| Module validator | `packages/spoke-operations/src/narrative/validate.ts`, `crates/spoke-operations/src/narrative/validate.rs` |
| Manifest → `declared_packs` helper (decided, not yet implemented) | `packages/spoke-operations/src/narrative/manifest-packs.ts`, `crates/spoke-operations/src/narrative/manifest_packs.rs` |
| Item validators it dispatches to | `packages/spoke-operations/src/narrative/slot-item.ts`, `crates/spoke-operations/src/narrative/slot_item.rs` |
| Shared vectors | `fixtures/narrative/pack-validation-vectors.json`, `fixtures/narrative/slot-item-vectors.json`, `fixtures/narrative/pack-inventory-cases.json`, `fixtures/narrative/round-trip-cases.json` |
| Pack carriers, schemas and inventory | [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md) |
| Item envelope and delta addressing | [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md) |
| Cognition diagnostics and timestamp grammar | [`.agents/specs/cognition/spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md) |
| Mental-state vocabulary | [`domain-profile-mental-state.md`](domain-profile-mental-state.md) |

## Change obligations

- Adding or renaming a `details.reason`, a reason-specific detail or the member-path rendering → update § Diagnostics, the shared vectors and [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md) in the same change.
- Changing recognition, version selection or partition reporting → update § Recognition and version behavior, § Validation order, the vectors and [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md) in the same change.
- Changing a lineage or interval rule → update § Lineage and interval rules, the vectors and both schema shapes in the same change.
- Adding a validator, a result type or an argument-order convention → update § Types and § API and argument order and the package and crate barrels in the same change.
- Extending validation to closed cognition records or WorldFacts → a separate decision changes the context, the diagnostics and this page together; no closed-record lineage rule is part of this contract.
