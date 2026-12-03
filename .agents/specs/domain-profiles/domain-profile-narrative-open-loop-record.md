# Domain Profile — Narrative OpenLoop record

Status: normative. The closed `OpenLoop` and `DyadicOpenLoop` wire shapes, the Dyadic/Shared Pack version 2 contract, pure record validation, diagnostics, shared vectors and no-Pack preservation for Narrative open loops.

## Scope

This profile defines the closed `OpenLoop` and `DyadicOpenLoop` wire shapes, the Dyadic/Shared Pack version 2 contract, stored-version dispatch, pure record validation, diagnostics, shared vectors and no-Pack preservation.

Out of scope: recall, ranking, automatic closure, product inference or payload semantics, manifest discovery, router composition and Participant open loops. The transition helper contract is in [`domain-profile-narrative-open-loop-transitions.md`](domain-profile-narrative-open-loop-transitions.md).

## Wire shape

`OpenLoop` is a closed object. It preserves the SlotItem envelope:

- `item_key`: non-empty opaque string.
- `provenance?`: complete `CognitionReference[]` plus optional `AcquisitionPath`.
- `origin?`: non-empty open authoring-source string.
- `extensions?`: the existing `ExtensionMap` shape.
- `supersedes_item_key?`, `valid_from?`, `valid_until?`: the lineage and validity members.

At least one of `provenance` or `origin` is required. `OpenLoop` adds:

| Member | Shape | Rule |
|---|---|---|
| `status` | `open` \| `resolved` \| `cancelled` \| `invalidated` | required |
| `scope_kind` | `{ ns, id }` | required; copied from Memory `Subject.kind`; `ns` matches `^[a-z][a-z0-9_-]*$`, `id` is non-empty |
| `statement` | string | required; no additional non-empty constraint |
| `resolution?` | `CognitionReference` or `{ text: string }` | permitted only on `resolved`; provenance loops use a reference, origin-only loops use inline text; inline text has no added non-empty constraint |
| `closed_at?` | `Timestamp` | present on every terminal status, absent on `open` |

`DyadicOpenLoop` is a second closed object with the same members plus required `counterparty_entry_id`: non-empty and different from the holder. `counterparty_entry_id` is not a member of Shared `OpenLoop`.

`loop_id` is not a member of either shape. A renewed commitment is a new item whose optional `supersedes_item_key` follows the cognition lineage rules.

## Product acceptance

- A consumer can distinguish exactly `open`, `resolved`, `cancelled` and `invalidated`; `closed_at` is absent on `open` and present on every terminal record.
- `scope_kind` and `statement` are required, while `resolution` is optional on `resolved` and forbidden on every other status.
- A provenance loop resolves only through a reference in its provenance namespace set; an origin-only loop resolves only through inline text.
- `loop_id` and unknown closed-envelope members are rejected, and a host without the owning Pack preserves the loop verbatim.
- Validation stays pure and deterministic: it performs no reference resolution, recall, ranking, automatic closure or product inference.
- Evidence is limited to scoped local schema, generated-surface, validator and shared-vector checks; no live provider, installed artifact, real browser, device or deployed environment is required.

## Schema and generated contract

- `schemas/data/narrative-slot-item.schema.json` defines `OpenLoopStatus`, `OpenLoopScopeKind`, `OpenLoopResolution` and `OpenLoop`; the schema count stays 133.
- `OpenLoopStatus` is the four-value enum. `OpenLoopScopeKind` is a closed `{ ns, id }` object copied from Memory `Subject.kind`; a parity test pins the shape without refactoring Memory.
- `OpenLoopResolution` uses `anyOf` between `$ref: cognition.schema.json#/definitions/CognitionReference` and a closed `{ text: string }` object with `required: ["text"]`. The canonical TypeScript shape is `CognitionReference | { text: string }`; Rust emits an untagged `OpenLoopResolution` enum. Any synthesized inline auxiliary name is codegen output, not contract.
- `OpenLoop` is closed and requires `item_key`, `status`, `scope_kind` and `statement`. The SlotItem envelope properties are copied explicitly; a closed draft-07 object is never composed with `allOf`. `closed_at` and `resolution` stay optional at schema level and are constrained by the validator.
- `schemas/data/narrative-dyadic-pack.schema.json` defines `DyadicOpenLoop`, copying `OpenLoop` plus required `counterparty_entry_id`, mirroring `DyadicSlotItem`.
- Each open-loop slot has exactly four `anyOf` branches: text, legacy item, v2 item, and one array whose `items` is `anyOf(legacy item, v2 item)`. Dyadic uses `#/definitions/DyadicSlotItem` and `#/definitions/DyadicOpenLoop`; Shared uses the slot-item schema root and `#/definitions/OpenLoop`. The canonical TypeScript slot shape is `string | Legacy | V2 | (Legacy | V2)[]`; Rust emits an untagged slot enum whose array variant contains the mixed item union. Legacy and v2 objects remain representable without separate homogeneous array types.
- `PARTICIPANT_PACK_VERSION` is 1. `DYADIC_PACK_VERSION` and `SHARED_PACK_VERSION` are 2.
- Generated TypeScript and Rust are produced through codegen. `CONTRACT_DEFINITION_EXPORTS` is exactly:
  - slot-item: `SlotItemProvenance`, `OpenLoopStatus`, `OpenLoopScopeKind`, `OpenLoopResolution`, `OpenLoop`;
  - Dyadic: `DyadicSlotItem`, `DyadicOpenLoop`;
  - Shared: no OpenLoop canonical export.
  Each canonical name is exported from one schema only; an inlined Pack copy is never re-exported.
- Per-slot envelope tests expect the open-loop four-branch union rather than one envelope for every slot; `fixtures/narrative/pack-inventory-cases.json` carries Dyadic/Shared version 2 plus per-slot expectations.
- Schema-parity tests pin the copied SlotItem envelope, the Dyadic-only counterpart member, the copied Subject.kind shape and the resolution union. Type/wire tests pin root exports, legacy/v2 objects and mixed arrays.

Generated files are not hand-edited.

## Validation contract

| TypeScript | Rust |
|---|---|
| `validateOpenLoop(value: unknown, scope: SlotItemScope): SpokeResult<void>` | `validate_open_loop(value: &Value, scope: &SlotItemScope) -> SpokeResult<()>` |
| `validateOpenLoopItems(value: unknown, scope: SlotItemScope): SpokeResult<void>` | `validate_open_loop_items(value: &Value, scope: &SlotItemScope) -> SpokeResult<()>` |

The value comes first and the scope second, matching `validateSlotItem`. `validateOpenLoopItems` validates an array under one open-loop slot, accepts an empty array and rejects duplicate `item_key` values with the `duplicate_item_key` reason.

`validateNarrativeModule` / `validate_narrative_module` dispatches `relationship.open_loop` and `storyworld.open_loop` to the OpenLoop validators when the stored Pack version is 2 or later. Version 1 keeps `validateSlotItem` / `validate_slot_item`. All other slots and Pack versions keep the earlier behavior.

### Internal envelope seam

`checkSlotItemEnvelope(value, scope, additionalKnownKeys)` / `check_slot_item_envelope(value, scope, additional_keys)` is internal to the operations package/crate and is not a root export. It performs the object, `item_key`, known-base-member shape, unknown-member, provenance-or-origin and relational-counterparty checks. Additional names are admitted for the unknown-member check but their shapes are not inspected.

Public `validateSlotItem` / `validate_slot_item` call the seam with no additional names and then apply the unchanged interval rule. `validateOpenLoop` / `validate_open_loop` pass exactly `status`, `scope_kind`, `statement`, `resolution` and `closed_at`, apply the OpenLoop rules below, and then apply the same interval rule. Public SlotItem behavior is unchanged, and the interval failure follows OpenLoop-specific failures.

### Validation order

1. Run the base-envelope checks in their established order, admitting the five OpenLoop member names for the unknown-member check but deferring their shape checks.
2. Refuse the first member outside the closed OpenLoop envelope in UTF-16 order; this includes `loop_id` and, for Shared, `counterparty_entry_id`.
3. Enforce provenance-or-origin and the Dyadic counterparty rule exactly as the SlotItem contract does.
4. Validate OpenLoop members in this order: `status` (required four-value string), `scope_kind` (closed `{ ns, id }`, namespace grammar, non-empty id), `statement` (required string), then `closed_at` consistency (`open` has none; every terminal status has a strict Timestamp).
5. Enforce resolution rules:
   - `resolution` is absent on `open`, `cancelled` and `invalidated`.
   - A resolved loop may omit `resolution`.
   - When `provenance` is present, a present `resolution` must be a `CognitionReference`; its namespace must belong to the set of namespaces carried by `provenance.references`. Multiple provenance namespaces are valid.
   - When `provenance` is absent, a present `resolution` must be `{ text: string }`.
6. Apply the interval rule.

Validation is pure: no reference resolution, storage access, manifest read, recall, ranking or I/O.

## Diagnostics

Every refusal is `INVALID_INPUT` with `details.reason`, optional `details.field` and the existing member-path grammar.

| `details.reason` | Raised for |
|---|---|
| `missing_item_key` | missing base identity |
| `invalid_slot_item` | malformed base or OpenLoop member, malformed `extensions`, malformed `scope_kind`, missing/invalid `statement`, invalid `status`, `closed_at` inconsistency, resolution shape/status/provenance mismatch, or unknown direct member |
| `missing_provenance_or_origin` | neither provenance nor origin |
| `duplicate_item_key` | duplicate key in an open-loop array |
| `invalid_validity_interval` | inverted validity interval |

OpenLoop record validation adds no new reason; `details.field` identifies the failing member.

## Shared vectors and parity

- `fixtures/narrative/open-loop-vectors.json` carries `id`, `scope`, `input` and `expect`.
- `fixtures/narrative/pack-validation-vectors.json` covers version 1 legacy containers, version 2 v2 containers, served version 3 v2 containers, version mismatches, unsupported versions and no-Pack preservation on both owning slots.
- `fixtures/narrative/pack-inventory-cases.json` carries Dyadic/Shared version 2 and the open-loop four-branch envelope expectation.
- `fixtures/narrative/round-trip-cases.json` covers OpenLoop and DyadicOpenLoop preservation.
- Focused SlotItem regression vectors prove public `validateSlotItem` still refuses OpenLoop-only members and keeps its established first-failure order.
- Both languages agree on accept/reject, code, reason, field and reason-specific details for every vector.
- Arrays and member traversal use UTF-16 code-unit order.
- A host without the owning Pack preserves the container verbatim and validates no OpenLoop member.

## Invariants

- OpenLoop and DyadicOpenLoop are closed envelopes; product payload stays in `extensions`.
- `status` has exactly four values and `closed_at` is present exactly on terminal records.
- `scope_kind` is required open vocabulary, not a closed subject-plane enum.
- Resolution is optional on resolved loops and forbidden on every other status.
- Provenance controls resolution when present; origin-only loops use inline text.
- Version 1 open-loop items remain readable; version 2 requires the OpenLoop shape.
- Participant has no open-loop slot and remains Pack version 1.
- No recall, ranking, automatic closure, product inference, `loop_id`, status-specific timestamp or new capability flag exists.

## Where it lives

| Surface | Path |
|---|---|
| OpenLoop schema definitions | `schemas/data/narrative-slot-item.schema.json` |
| Dyadic/Shared Pack schemas | `schemas/data/narrative-dyadic-pack.schema.json`, `schemas/data/narrative-shared-pack.schema.json` |
| Generated types | `packages/spoke-schemas/src/generated/data/narrative-slot-item.ts`, `crates/spoke-schemas/src/generated/data/narrative_slot_item.rs`, generated Dyadic/Shared Pack files |
| Runtime inventory/version constants | `packages/spoke-operations/src/narrative/packs.ts`, `crates/spoke-operations/src/narrative/packs.rs` |
| OpenLoop validators | `packages/spoke-operations/src/narrative/open-loop.ts`, `crates/spoke-operations/src/narrative/open_loop.rs` |
| Internal envelope/interval seam | `packages/spoke-operations/src/narrative/slot-item.ts`, `crates/spoke-operations/src/narrative/slot_item.rs` |
| Module dispatch | `packages/spoke-operations/src/narrative/validate.ts`, `crates/spoke-operations/src/narrative/validate.rs` |
| Schema/contract tests | `packages/spoke-operations/src/narrative/packs.test.ts`, `crates/spoke-operations/src/narrative/packs.rs`, `packages/spoke-schemas/src/narrative-pack-contract.type-test.ts`, `crates/spoke-schemas/tests/narrative_pack_wire.rs` |
| Validator tests | `packages/spoke-operations/src/narrative/open-loop.test.ts`, `packages/spoke-operations/src/narrative/slot-item.test.ts`, `packages/spoke-operations/src/narrative/validate.test.ts`, Rust `narrative::open_loop`, `narrative::slot_item` and `narrative::validate` tests |
| Shared vectors | `fixtures/narrative/open-loop-vectors.json`, `fixtures/narrative/pack-validation-vectors.json`, `fixtures/narrative/pack-inventory-cases.json`, `fixtures/narrative/round-trip-cases.json` |

## Change obligations

- Adding or renaming an OpenLoop member changes both closed schemas, generated types, validators, vectors and this contract together.
- Changing Pack versions or stored-version dispatch updates the runtime constants, schema-parity tests, pack-validation vectors and this contract together.
- Changing resolution semantics updates the validator, vectors and this contract together.
- Changing the internal envelope seam updates both `slot-item` implementations, public SlotItem regression vectors, OpenLoop vectors and this contract together; the seam never becomes a package/crate-root export.
- Changing a diagnostic reason or field updates both language suites and this contract together.

## References

- [Narrative Pack Reference Bundle](narrative-pack-reference-bundle.md)
- [Narrative Slot Item](domain-profile-narrative-slot-item.md)
- [Narrative Pack Validation](domain-profile-narrative-pack-validation.md)
- [ADR: OpenLoop as a portable record with a pure one-way status transition helper](../../adr/implemented/architecture/2026-12-02-open-loop-lifecycle.md)
