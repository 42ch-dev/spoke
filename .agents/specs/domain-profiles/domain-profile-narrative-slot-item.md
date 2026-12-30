# Domain Profile — Narrative Slot Item

> **Status:** Domain Profile
> **Document class:** Handbook — structured slot-item identity, envelope and `MindDelta` item addressing
> **Capabilities:** `narrative-modules`
> **Wire SSOT:** `schemas/data/narrative-slot-item.schema.json`

## Scope

Structured items under known narrative slot keys on `modules.mental`, `modules.relational` and `modules.shared`: the closed item envelope, identity scope, the provenance-or-origin rule, extension-slot and legacy preservation, and `item_key` addressing on `MindDelta`.

Out of scope: container recognition, key partitioning, Pack version selection and module-level lineage checks (see [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md)); product payload semantics inside `extensions`; OpenLoop transitions; any member below the item envelope.

## Current state

### Value levels

| Value | Item metadata |
|---|---|
| Profile container | None; the container groups slots |
| Text value under a known slot | None |
| Structured object under a known slot | Required |
| Array under a known slot | Required per element; an empty array is valid |
| Legacy value under no known slot key | None; preserved verbatim |
| Extension slot inside a recognized container | None; preserved verbatim |

### Envelope

A structured slot item is a closed protocol envelope. Its members are:

- `item_key`: non-empty opaque string, assigned once and never reused in its scope.
- `provenance?`: a complete `CognitionReference[]` plus an optional `AcquisitionPath`.
- `origin?`: a non-empty open authoring-source string.
- `extensions?`: the product payload bag, using the existing `ExtensionMap` shape — a product-owned namespace matching `^[a-z][a-z0-9_-]*$` mapped to an opaque JSON object.
- `counterparty_entry_id?`: a non-empty string, inside the envelope only when the scope's module is `relational`; required there (see [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md) § Carriers and authority).
- `supersedes_item_key?`, `valid_from?`, `valid_until?`: the lineage and validity members (see [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md) § Lineage and interval rules).

At least one of `provenance` or `origin` is required.

The envelope is closed: no other member is admitted. Slot content is never a direct item member and there is no generic `value` wrapper; a product's slot vocabulary lives inside its own `extensions` namespace, which core neither inspects nor interprets. A future shared member on a slot is a Pack version bump (see [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md) § Versioning and cross-Pack references).

### Identity scope

`item_key` is unique within `(holder entry_id, module namespace, slot)`. The same key may appear in another slot, module or holder. A full cross-Pack item reference is `(holder entry_id, pack, slot, item_key)` and remains non-adoptive data.

### `MindDelta`

`path` keeps its existing RFC 6901 grammar and roots; no root is added for `modules.relational` or `modules.shared`, so `item_key`-addressed deltas apply to `modules.mental` only. A delta addressing a structured item may carry `item_key`; a key-aware reader locates by key and ignores the index.

A delta is an insert when `next` is present and `previous` is absent, and a remove when `previous` is present and `next` is absent. Presence includes an explicit JSON `null`. It addresses a structured item when `path` ends in a known slot key whose item value is an object, or in an array index under a known slot key. Only such insert/remove deltas must carry `item_key`; a text-value delta, a delta whose `path` ends in a legacy or unknown key, and a delta carrying both `previous` and `next` need none. The validator checks the delta's shape against the caller-supplied known-slot inventory only: it does not resolve the index, compare it with `item_key`, or read module state. Legacy index-only deltas remain valid.

| `path` ends in | Value present in the delta | Addresses | `item_key` |
|---|---|---|---|
| a known slot of that field's group | an object | one structured item | required on insert/remove |
| an array index directly under a known slot of that field's group | anything | one array element | required on insert/remove |
| a known slot of that field's group | anything but an object | text, the whole slot or a non-item value | optional |
| any other key, including a known slot of another field group | anything | a legacy value | optional |
| anything below a slot item, such as `/goals/user.goal/2/item_key` or `/goals/user.goal/2/extensions/toy/goal/statement` | anything | an envelope member or a product payload member | optional |

A delta carrying both `previous` and `next`, or neither, never requires `item_key`, and neither does a path under `/modules/cognition`. Pointer tokens are RFC 6901-decoded (`~1` → `/`, `~0` → `~`) before known-slot lookup; the index is never resolved or compared with `item_key`. The shared vectors pin direct text values as optional, array-index values as required regardless of value shape, and both-present-null updates as optional. A delta vector omits `inventory` to use the shipped default, sets it to `"empty"` for an explicit opt-out, or carries a full inventory object for caller-supplied slot sets such as escaped names; an omitted inventory resolves to the shipped Participant inventory, so the rule holds with no caller action.

Rust rejections keep the existing `mind_state` details: `MissingRequiredField` with `details.field = "deltas"` and `details.index` for a missing `item_key`, and `InvalidInput` with the same details for a present but invalid one. TypeScript returns `false`, so the two languages are compared at decision level only.

### Item validators

Validation is pure: no reference resolution, storage access or I/O.

| TypeScript | Rust | Shape |
|---|---|---|
| `NarrativePackId` | `NarrativePackId` | `participant`, `dyadic` or `shared` |
| `NarrativeModule` | `NarrativeModule` | `mental`, `relational` or `shared` |
| `KnownSlotInventory` | `KnownSlotInventory` | one sorted slot-name array per mental field, plus sorted `dyadic` and `shared` arrays |
| `SlotItemScope` | `SlotItemScope` | `holder_entry_id`, `module`, `slot` |

A key is a known slot only when its exact name is in the array for its scope: the field's own array for Participant, the module array for Dyadic and Shared. Arrays are sorted in UTF-16 code-unit order.

| TypeScript | Rust |
|---|---|
| `validateSlotItem(value: unknown, scope: SlotItemScope): SpokeResult<void>` | `validate_slot_item(value: &Value, scope: &SlotItemScope) -> SpokeResult<()>` |
| `validateSlotItems(value: unknown, scope: SlotItemScope): SpokeResult<void>` | `validate_slot_items(value: &Value, scope: &SlotItemScope) -> SpokeResult<()>` |

The value comes first and the scope second. `validateSlotItems` validates an array under one known slot: every element is a slot item, an empty array is valid, and two elements with the same `item_key` are rejected with `duplicate_item_key` at the later element and `details.item_key`. Uniqueness across holders, modules or slots needs no check because the scope already differs.

`validateSlotItem` applies these rules in order and returns the first failure. The envelope for a call is `item_key`, `provenance`, `origin`, `extensions` and the lineage members, plus `counterparty_entry_id` when `scope.module` is `relational`.

1. The value is a plain object, else `invalid_slot_item` with no `field`.
2. `item_key` is present (`missing_item_key` at `item_key`) and is a string of length at least 1 (`invalid_slot_item` at `item_key`). Keys are opaque: no trimming and no grammar.
3. Each present known member is checked for shape, in member-name UTF-16 order:
   - `extensions` is a bag: an object (`invalid_slot_item` at `extensions`), whose namespace keys all match `^[a-z][a-z0-9_-]*$` and whose namespace values are all objects (both `invalid_slot_item` at the first offending namespace, `extensions.toy` or `extensions["toy-1"]`). An empty bag is valid. Nothing below a namespace is read.
   - `origin` is a string of length at least 1.
   - `provenance` has exactly `references` and optionally `acquisition`; `references` holds at least one complete `CognitionReference` (closed `kind`, `id`, `namespace`; `kind` in the seven-value vocabulary; non-empty `id`; `namespace` matching `^[a-z][a-z0-9_-]*$`), and `acquisition`, when present, is one of the seven `AcquisitionPath` values. These are the rules the cognition validators already implement.
   - The lineage members follow the validation profile (§ Lineage and interval rules).
4. A member outside the envelope is refused: `invalid_slot_item` at the first such member in UTF-16 order. Payload placed as a direct member is this failure.
5. At least one of `provenance` or `origin` is present (`missing_provenance_or_origin`, no `field`).
6. When `scope.module` is `relational`, `counterparty_entry_id` is present, a string of length at least 1 and different from `scope.holder_entry_id` (`invalid_slot_item` at `counterparty_entry_id`). In another module it is not an envelope member and rule 4 refuses it.
7. The interval rule of the validation profile applies.

A rejection is `INVALID_INPUT` with `details.reason` and `details.field` in the grammar of [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md) § Diagnostics. The path is relative to the item (`item_key`, `provenance.references[1].id`, `extensions.toy`, `extensions["a-b"]`, `["toy.goal"]`) or to the array (`[1].item_key`); a root failure omits it. A member name is rendered as an identifier only when it matches `^[A-Za-z_][A-Za-z0-9_]*$`; a namespace such as `toy-1` therefore renders bracketed.

`validateMindState` keeps its boolean type guard; `validate_mind_state(value)` validates against the shipped default inventory, and `validate_mind_state_with_inventory(value, known_slots: Option<&KnownSlotInventory>)` takes an optional inventory.

### Authority and preservation

Items are authority on the holder module. `MindState` and `MindDelta` remain derivative and never mint or mutate item identity. Unknown module namespaces, legacy objects, extension-slot objects and unkeyed arrays round-trip value-identically in TypeScript and Rust.

## Invariants

- A structured slot item is a closed envelope: `item_key` plus optional `provenance`, `origin`, `extensions`, lineage members, and `counterparty_entry_id` only under a `relational` scope.
- At least one of `provenance` or `origin` is present on every structured item.
- `item_key` is non-empty and unique within `(holder entry_id, module, slot)`; equal keys in different slots, modules or holders are all valid.
- `extensions` is checked for bag shape only; payload content never changes a validation decision, and payload members named like envelope members are ordinary payload.
- `counterparty_entry_id` is required, non-empty and different from the holder under a `relational` scope; it is refused as a member outside the envelope in any other module.
- A text value, an empty array, a legacy object and an unkeyed array under no known slot carry no item metadata and round-trip value-identically.
- `MindDelta.path` roots do not include `modules.relational` or `modules.shared`; only an insert or remove delta addressing a structured `modules.mental` item must carry `item_key`.
- Item validation performs no reference resolution, storage access or I/O.

## Where it lives

| Surface | Path |
|---|---|
| Slot item schema | `schemas/data/narrative-slot-item.schema.json` (`SlotItem`, `SlotItemProvenance`) |
| `MindDelta.item_key` | `schemas/common/common.schema.json` |
| Generated slot-item types | `packages/spoke-schemas/src/generated/data/narrative-slot-item.ts`, `crates/spoke-schemas/src/generated/data/narrative_slot_item.rs` |
| Item validators | `packages/spoke-operations/src/narrative/slot-item.ts`, `crates/spoke-operations/src/narrative/slot_item.rs` |
| Shared vectors | `fixtures/narrative/slot-item-vectors.json`, `fixtures/narrative/round-trip-cases.json` |
| Pack carriers, schemas, inventory and versioning | [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md) |
| Container, lineage and interval validation | [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md) |
| Mental-state vocabulary and `MindDelta` roots | [`domain-profile-mental-state.md`](domain-profile-mental-state.md) |
| Data wire models | [`.agents/specs/protocol/spoke-data-model.md`](../protocol/spoke-data-model.md) |

## Change obligations

- Adding, renaming or removing an envelope member on any Pack → bump that Pack's version, update both schemas, their generated types and the shared vectors, [`narrative-pack-reference-bundle.md`](narrative-pack-reference-bundle.md) and this page in the same change.
- Changing the `item_key` uniqueness scope or the full item reference tuple → update this page, the Pack bundle and the data model in the same change.
- Changing a delta addressing rule → update this page, `schemas/common/common.schema.json` and the delta vectors; a new pointer root also updates [`.agents/specs/protocol/spoke-data-model.md`](../protocol/spoke-data-model.md) and [`domain-profile-mental-state.md`](domain-profile-mental-state.md).
- Changing a `details.reason` or the member-path rendering → update this page and the validation profile in the same change; the rendering grammar is shared with the cognition validators.
- Changing a validator signature or argument order → update this page and the validation profile, and regenerate the generated type surfaces it names.
