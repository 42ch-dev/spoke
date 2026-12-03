# Domain Profile — Narrative Pack Reference Bundle

> **Status:** Domain Profile
> **Document class:** Handbook — Narrative Pack carriers, schemas, slot inventory and versioning
> **Capabilities:** `narrative-modules`
> **Wire SSOT:** `schemas/data/narrative-*-pack.schema.json`

## Scope

The three independently adoptable Narrative Pack schemas — Participant, Dyadic and Shared — their carriers, holders, reserved metadata, known slot inventory, independent versioning, generated types and lossless exchange paths, and the Reference Bundle that composes the three at pinned versions.

Out of scope: product payload vocabularies inside a slot item's `extensions` bag; OpenLoop lifecycle semantics; trust, affinity or standing estimands; host manifest discovery of Packs and multi-peer router composition (the validation context receives the host's declared Packs from its caller); the item envelope itself, which is [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md); container and lineage validation rules, which are [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md).

## Current state

### Purpose

Provide three independently adoptable, holder-owned Pack schemas for participant, dyadic and shared narrative state without creating a monolithic forty-slot object or a core-owned content vocabulary for its slots.

### Carriers and authority

| Pack | Carrier | Holder | Slots | Authority domain |
|---|---|---|---|---|
| Participant | `modules.mental` | User, avatar or role entry | 25 | Holder's own facets |
| Dyadic | `modules.relational` | One participant of the pair | 10 | This holder's state toward one named counterpart |
| Shared | `modules.shared` | Group or world entry | 5 | State held by the group or world |

Each participant owns its half of a dyad. The protocol never merges, averages or requires agreement. Collective state lives on the group or world holder. `Relation` remains the graph edge, and Belief authority remains in `modules.cognition.records`.

Every structured Dyadic item requires `counterparty_entry_id`: non-empty and different from the holder entry id. The Dyadic Pack cites that carrier rule and introduces no second counterpart member.

`item_key` uniqueness is scoped by `(holder entry, module, slot)` and is not partitioned by counterpart: items for different counterparts under one slot carry distinct keys, and several counterparties means several items.

### Profile containers

- Participant containers sit under one of the nine existing `modules.mental` fields; a holder may have up to nine.
- Dyadic and Shared containers are the module value itself.
- A container is recognized only when it is an object containing at least one known slot key for its Pack and, for Participant, for that field's slot group; a slot from another field group is an extension slot there and never recognizes a container by itself.
- An object with no known slot key is a legacy object and remains valid regardless of reserved-looking members.

### Reserved metadata and key partition

- `pack_version` is reserved container metadata and is an integer.
- Participant containers may also carry reserved open-string `psychometric_profile` and `velocity_tier`.
- Reserved keys are neither known slots nor extension slots.
- A key that is neither known nor reserved is an extension slot and round-trips verbatim.
- A host declaring the Pack requires a `pack_version` that passes the shared schema-version gate on each recognized container and rejects a missing or out-of-range one (see [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md)); a host not declaring it preserves reserved metadata without validation.

### Known slot inventory

#### Participant — 25 slots

| Field | Known slots | Protocol members beyond the envelope |
|---|---|---|
| `identity` | `user.self.view`, `avatar.identity`, `role.identity` | none |
| `beliefs` | `user.reality.context`, `user.psychology.pattern`, `user.history.significant` | none |
| `attention` | `user.preference.experience_focus`, `role.life_pattern` | none |
| `goals` | `user.goal`, `avatar.goal`, `role.goal` | none |
| `intentions` | `user.preference.interaction`, `user.support.pattern`, `role.expression_style`, `role.affection_style` | none |
| `emotions` | `user.preference.tension`, `role.inner_landscape` | none |
| `dispositions` | `user.preference.life`, `user.preference.story`, `user.preference.relationship`, `role.competence` | none |
| `norms` | `role.values_principles` | none |
| `constraints` | `avatar.capability`, `role.background`, `role.social_network` | none |

`user.*`, `avatar.*` and `role.*` are taxonomy vocabulary, not a closed subject-plane or authorization rule. Slot names are all the Pack freezes about a slot's content; what an item means is a product `extensions` payload.

#### Dyadic — 10 slots

| Slot | Protocol members beyond the envelope |
|---|---|
| `relationship.position` | `counterparty_entry_id` |
| `relationship.stage` | `counterparty_entry_id` |
| `relationship.state` | `counterparty_entry_id` |
| `relationship.framework` | `counterparty_entry_id` |
| `relationship.turning_point` | `counterparty_entry_id` |
| `relationship.milestone` | `counterparty_entry_id` |
| `relationship.significant_contribution` | `counterparty_entry_id` |
| `relationship.gift` | `counterparty_entry_id` |
| `relationship.emotional_residue` | `counterparty_entry_id` |
| `relationship.open_loop` | `counterparty_entry_id`; OpenLoop lifecycle members (`status`, `scope_kind`, `statement`, optional `resolution`, `closed_at`) when the item is a `DyadicOpenLoop` |

#### Shared — 5 slots

| Slot | Protocol members beyond the envelope |
|---|---|
| `memory.emotional_event` | none |
| `collective.relationship` | none |
| `storyworld.state` | none |
| `storyworld.history` | none |
| `storyworld.open_loop` | OpenLoop lifecycle members (`status`, `scope_kind`, `statement`, optional `resolution`, `closed_at`) when the item is an `OpenLoop` |

The Reference Bundle is documentation naming all three schemas at pinned versions and listing the same 40 slots. It is not a wire schema.

`relationship.open_loop` and `storyworld.open_loop` accept an envelope slot item or an OpenLoop record; the Dyadic record is a `DyadicOpenLoop` and requires `counterparty_entry_id`. The v2 contract carries the OpenLoop lifecycle members, scope and provenance-consistent resolution; transition helpers are an operations-layer concern and do not change this wire contract.

### Versioning and cross-Pack references

Each Pack versions independently. Additive optional slots are non-breaking within a version; a semantic change to a known slot bumps that Pack's version. A cross-Pack item reference is explicit data and never causes adoption or resolution.

The protocol/extension boundary is fixed: a Pack container has an open key space, so a new functional slot that core does not know round-trips as an extension slot without a core change. A slot item has a closed envelope; product payload vocabularies live in the item's optional namespaced `extensions` bag. A shared typed member or a referenced extension contract on a known slot is the only way content semantics enter the wire, and it is a Pack version bump.

### Schema contract

| Schema | `$id` | Root generated types |
|---|---|---|
| `schemas/data/narrative-slot-item.schema.json` | `https://spoke42.invalid/schemas/data/narrative-slot-item.schema.json` | `SlotItem`, `SlotItemProvenance`, `OpenLoop`, `OpenLoopStatus`, `OpenLoopScopeKind`, `OpenLoopResolution` |
| `schemas/data/narrative-participant-pack.schema.json` | `https://spoke42.invalid/schemas/data/narrative-participant-pack.schema.json` | `NarrativeParticipantPack` |
| `schemas/data/narrative-dyadic-pack.schema.json` | `https://spoke42.invalid/schemas/data/narrative-dyadic-pack.schema.json` | `NarrativeDyadicPack`, `DyadicSlotItem`, `DyadicOpenLoop` |
| `schemas/data/narrative-shared-pack.schema.json` | `https://spoke42.invalid/schemas/data/narrative-shared-pack.schema.json` | `NarrativeSharedPack` |

`MindDelta.item_key` is an optional string with `minLength: 1` on `schemas/common/common.schema.json`; `path` and `additionalProperties: false` are unchanged. Generated output follows the existing codegen mapping: `packages/spoke-schemas/src/generated/data/narrative-<kebab-name>.ts` and `crates/spoke-schemas/src/generated/data/narrative_<snake_name>.rs`. The names in the schema table above are contract; auxiliary names the generators synthesize while following `$ref`s are codegen output.

Shapes:

- `SlotItem` is a closed object: `required: ["item_key"]`, `additionalProperties: false`, and no other member admitted. Its typed members are `item_key` (string, `minLength: 1`), `provenance` (`SlotItemProvenance`), `origin` (string, `minLength: 1`), `extensions` (the existing `ExtensionMap` from `common.schema.json`), `supersedes_item_key` (string, `minLength: 1`) and `valid_from` / `valid_until` (`Timestamp`). `SlotItemProvenance` is a closed `{ references, acquisition? }` whose `references` is an array of `CognitionReference` with `minItems: 1` and whose `acquisition` is `AcquisitionPath`, both referenced from `cognition.schema.json`. The object is closed because slot content is a product `extensions` payload, never a direct member; the generated types are typed views of the envelope, and every preserve path keeps operating on raw JSON.
- `DyadicSlotItem` is a `definitions` member of the Dyadic schema: a second closed object, never `allOf`. `required: ["item_key", "counterparty_entry_id"]`, `additionalProperties: false`, and `properties` equal to `SlotItem.properties` plus `counterparty_entry_id` (string, `minLength: 1`). `provenance` references `SlotItemProvenance`, `extensions` references `ExtensionMap` and the timestamps reference `Timestamp`, exactly as `SlotItem` does; the scalar strings `item_key`, `origin` and `supersedes_item_key` repeat the same `{ "type": "string", "minLength": 1 }` inline. An `allOf` composition is not used: draft-07 `additionalProperties: false` is not widened by a sibling `allOf` branch, so it would reject every Dyadic item.
- `OpenLoop` is a closed object: `required: ["item_key", "status", "scope_kind", "statement"]`, `additionalProperties: false`; it preserves the `SlotItem` members and adds `status` (`OpenLoopStatus`), `scope_kind` (`OpenLoopScopeKind`), `statement` (string, no added non-empty constraint), optional `resolution` (`OpenLoopResolution`) and `closed_at` (`Timestamp`). `open` omits `closed_at`; each terminal status carries it. It is never an `allOf`.
- `DyadicOpenLoop` is a closed object: `OpenLoop`'s members plus required `counterparty_entry_id` (string, `minLength: 1`), `additionalProperties: false`, never an `allOf`.
- Envelope single source: the schema-parity test reads both schemas and asserts `DyadicSlotItem.properties` keys = `SlotItem.properties` keys ∪ {`counterparty_entry_id`}, each shared member's subschema is deep-equal after parsing, and `DyadicSlotItem.required` minus `SlotItem.required` = [`counterparty_entry_id`].
- Reserved metadata shapes, enforced only by a host that declares the Pack: `pack_version` is an integer in `[1, 2^53-1]`; Participant `psychometric_profile` and `velocity_tier` are strings with `minLength: 1`.
- The Participant schema lists all 25 slots flat in `properties`. Which field may carry which slot is carried by the runtime inventory below, the single source for that mapping; the schema-parity test pins each schema's slot keys (its `properties` minus reserved metadata) to the inventory's slot set.
- Each Pack schema is an object with `additionalProperties: {}` whose `properties` are its reserved metadata and its known slots. A Pack root never uses `true`: the two are equivalent for validation, but the Rust generator keeps unknown keys only under the empty schema and drops them under `true`. A known slot's value is `anyOf` a text string, a slot item, an open-loop record on an open-loop slot, or an array of those. Participant and non-open-loop Shared slots reference `SlotItem` directly; Dyadic slots reference `DyadicSlotItem`; `storyworld.open_loop` references `SlotItem` or `OpenLoop`; `relationship.open_loop` references `DyadicSlotItem` or `DyadicOpenLoop`.

### Generated types and lossless paths

A Pack container has two exchange paths with different guarantees:

- Typed path — the generated Pack roots. `NarrativeParticipantPack`, `NarrativeDyadicPack` and `NarrativeSharedPack` type the reserved metadata and the known slots and keep every other key in a catch-all. A decode → encode round-trip keeps every key and value, extension slots included, and keeps a present `extensions: {}` distinct from an absent bag. It does not promise member order or byte identity: the Rust catch-all is a `serde_json::Map` without `preserve_order`. The catch-all's field name and type spelling are codegen output.
- Value-identical path — the raw `ModuleMap` through `preserveModuleMaps` / `preserve_module_maps`. This is the lossless exchange path; it never decodes a container into a generated Pack type, so it is unaffected by typed shape. It promises the parsed value: every source key and value survives, and the target wins where both carry a key. It does not promise serialized bytes — member order is the container's — so a caller that needs the original wire bytes keeps them instead of re-serializing the output.

Two generator-owned rules carry the typed path:

- `extensions` is presence-sensitive on every `SlotItem` and `DyadicSlotItem` shape, the copies inlined into the Pack roots included: the Rust generator emits `Option` around the map, so a present `{}` survives re-encode, an absent bag stays absent and an explicit `null` stays invalid. TypeScript needs no rule — `extensions?: ExtensionMap` already separates the two.
- The names in the schema table above are published from the package and crate barrels by an explicit generator list; it never publishes every titled definition, which would leak auxiliary types. Auxiliary and externally referenced types stay unpublished.

One rule carries the value-identical path, because a plain object merge already keeps a single-item slot's source-only members while an array is replaced whole:

- It applies only at a known slot path read from the shipped inventory: `relational.<slot>`, `shared.<slot>` and `mental.<field>.<slot>` where the slot belongs to that field's group.
- There, when source and target are arrays of equal length whose corresponding elements are objects carrying the same string `item_key`, each pair merges as a single-item slot does: the target wins on the members it carries, source-only members survive, and arrays inside `extensions` are still replaced by the target.
- Every other array is replaced by the target as before: a different length or `item_key` sequence, a non-item array, an extension slot's array, a payload-internal array, and any array under a namespace or key outside the three carriers. Both helpers read the shipped inventory only to recognize those paths, so unknown namespaces keep their behavior; `mergeModuleMaps` / `merge_module_maps` share the implementation and gain the same merge there.

A consumer that decodes a container into a generated root and re-encodes it keeps extension slots; one that needs the parsed value back uses the raw path.

### Runtime inventory

TypeScript `packages/spoke-operations/src/narrative/packs.ts`, Rust `crates/spoke-operations/src/narrative/packs.rs`, all exported from the package and crate root:

- `NARRATIVE_PACK_IDS`: `participant`, `dyadic`, `shared` in that order.
- `PARTICIPANT_PACK_VERSION`: integer `1`; `DYADIC_PACK_VERSION` and `SHARED_PACK_VERSION`: integer `2` each.
- `NARRATIVE_PACK_INVENTORY`: the `KnownSlotInventory` holding exactly the 25/10/5 slots of § Known slot inventory.
- `PARTICIPANT_RESERVED_METADATA` (`pack_version`, `psychometric_profile`, `velocity_tier`), `DYADIC_RESERVED_METADATA` and `SHARED_RESERVED_METADATA` (both `pack_version` only).

Arrays are sorted in UTF-16 code-unit order.

### Reference Bundle

The forty-slot topology is a Reference Bundle: a named composition of the three Pack schemas at pinned versions — Participant 1, Dyadic 2, Shared 2 — that documents how the taxonomy's seven families map onto Pack slots. It lists exactly the 40 slot names of § Known slot inventory and no others. It is a composition, not a schema: no monolithic forty-slot object exists on the wire, and adopting the Bundle means adopting the three Packs it names at the versions it pins.

Host manifest discovery of Packs is not part of this contract. No manifest member declares Pack support, no manifest reader negotiates it, and no router composes Peers by Pack; a validation caller supplies the host's declared Pack versions as context (see [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md) § Caller-supplied validation context).

## Invariants

- Exactly three Packs exist, with 25, 10 and 5 known slots and no monolithic `narrative_mental_state` object anywhere on the wire.
- A structured Dyadic item carries `counterparty_entry_id`, non-empty and different from the holder; a `mental` or `shared` item carrying it is refused as a member outside the envelope.
- `item_key` values under one Dyadic slot remain distinct across counterparts; duplicate keys for two counterparts are rejected.
- A recognized container's reserved metadata is reported separately from known and extension slots; a legacy object with no known slot key is valid regardless of reserved-looking members.
- A Participant container is recognized by a known slot of its own field group; the same slot name under another field group is an extension slot and recognizes no container.
- Every known slot's item contract is exactly the protocol-member column of § Known slot inventory: the closed envelope or the slot's open-loop record, no `value` wrapper; `counterparty_entry_id` only on Dyadic slots. The two open-loop slots add the OpenLoop lifecycle members at v2; every other slot remains envelope-only.
- An `OpenLoop` record carries one of four statuses; `open` omits `closed_at`, each terminal status carries it, and `resolution` is either an inline text or a `CognitionReference`.
- `DyadicSlotItem` and `SlotItem` agree member by member on every shared member, and `DyadicSlotItem` requires exactly `counterparty_entry_id` beyond `SlotItem`.
- Unknown keys inside a recognized container round-trip value-identically; a Pack container decoded into its generated Rust root keeps every extension slot on re-encode, nested values included.
- A present `extensions: {}` on a slot item survives typed decode → encode as a present empty bag in Rust; an absent bag stays absent.
- A known slot's item array whose `item_key` sequence is unchanged keeps each item's source-only members through the preserve helpers; an array with a different length or sequence, and every other array, is still replaced by the target.
- Cross-Pack references round-trip without causing adoption.
- `Relation`, `relate`, Belief authority and the nine mental field names are unchanged; `narrative-modules` remains the only bag flag.

## Where it lives

| Surface | Path |
|---|---|
| Pack and slot-item schemas | `schemas/data/narrative-slot-item.schema.json`, `schemas/data/narrative-participant-pack.schema.json`, `schemas/data/narrative-dyadic-pack.schema.json`, `schemas/data/narrative-shared-pack.schema.json` |
| Schema index and count | `schemas/README.md` |
| Generated types | `packages/spoke-schemas/src/generated/data/narrative-*.ts`, `crates/spoke-schemas/src/generated/data/narrative_*.rs` |
| Runtime inventory and reserved metadata | `packages/spoke-operations/src/narrative/packs.ts`, `crates/spoke-operations/src/narrative/packs.rs` |
| Item envelope and validators | [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md) |
| Container, lineage and interval validation | [`domain-profile-narrative-pack-validation.md`](domain-profile-narrative-pack-validation.md) |
| Preservation helpers and module placement | [`.agents/specs/extensions/spoke-extension-modules.md`](../extensions/spoke-extension-modules.md) |
| Wire model and `modules.*` dialect table | [`.agents/specs/protocol/spoke-data-model.md`](../protocol/spoke-data-model.md) |
| Mental-state vocabulary | [`domain-profile-mental-state.md`](domain-profile-mental-state.md) |
| Shared vectors | `fixtures/narrative/slot-item-vectors.json`, `fixtures/narrative/pack-inventory-cases.json`, `fixtures/narrative/round-trip-cases.json` |

## Change obligations

- Adding an optional known slot → no version bump; update the schema, the runtime inventory and reserved-metadata constants in both languages, the schema-parity test, § Known slot inventory and the Reference Bundle in the same change.
- Renaming, removing or re-mapping a known slot, or changing its semantics or item shape → bump that Pack's version and update the same surfaces in the same change.
- Adding a Pack → add its schema, generated types, inventory entry, reserved-metadata constant and slot table here, and a row in the carrier/authority table.
- Changing an item-envelope member or adding a shared typed member to a known slot → bump the affected Pack's version and update [`domain-profile-narrative-slot-item.md`](domain-profile-narrative-slot-item.md) and both schema shapes in the same change.
- Changing the merge or typed round-trip guarantee → update § Generated types and lossless paths, the round-trip vectors and the preservation-helper contract in `spoke-extension-modules.md` in the same change.
- Adding host manifest Pack discovery or router composition → this page, the validation profile's context contract and the data-model manifest rules change together; until then no manifest member declares Pack support.
