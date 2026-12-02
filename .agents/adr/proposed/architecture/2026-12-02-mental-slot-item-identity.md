# ADR: Stable `item_key` identity for structured mental slot items

Status: proposed — item identity, its uniqueness scope and the provenance-or-origin rule are designed; no schema, validator or delta helper implements them
Date: 2026-12-02

## Problem

`modules.mental` is an open nine-field vocabulary whose values are scalars, arrays or objects (`.agents/specs/domain-profiles/domain-profile-mental-state.md` lines 39–49). That openness is what let the dialect ship, and it leaves structured items without identity: a goal, a norm or a constraint written as an object has no stable name, so two hosts cannot refer to "the same item" across writes, a `MindDelta` cannot say which item changed when an array is reordered, and a Pack cannot reference an item in another Pack.

Index-based addressing already exists and already shows the limit: `MindDelta.path` is an RFC 6901 JSON Pointer rooted at `/modules/mental/<field>` (data contract lines 282–288), so a delta means "position 2 of `goals` changed". Insert one goal and every later pointer names a different item.

The structured mental state described by the research baseline is built from items, with text slots and structured slots side by side (`https://arxiv.org/abs/2611.16223v3`). Text slots need no identity beyond their field. Structured slots do, and the identity must live on the holder's module, because `MindState` is derivative and never authority (`2026-11-07-spoke-cognition-family.md` § Authority and ownership).

## Proposal

**Three levels, one rule per level.** Pack profiles put a *profile container* around several slots (`2026-12-02-narrative-mental-state-packs.md`), so identity has to be said about the right level:

| Level | What it is | Carries item metadata? |
|---|---|---|
| Profile container | An object with at least one known slot key for its carrier/field group (plus its `pack_version`) | No. It is not a slot item and needs no `item_key`, `provenance` or `origin` |
| Slot value | The value under a known slot key | A text slot value is a string and needs nothing. A structured slot value **is** a slot item and must satisfy the rules below |
| Legacy object | An object with no known slot key | No. It stays valid as it is today |

A **structured slot item** is therefore an object value under a known slot key inside a `modules.mental`, `modules.relational` or `modules.shared` profile container. Every structured slot item carries:

```ts
interface SlotItem {
  item_key: string;    // non-empty, stable, assigned once, never reused in its scope
  // ... slot-specific value members
  provenance?: { references: CognitionReference[]; acquisition?: AcquisitionPath };
  origin?: string;     // open authoring-source label, e.g. "author", "system"
}
```

Scalar, string, array and unkeyed legacy object values stay valid exactly as today. Nothing forces an author-authored note or a pre-Pack object to acquire an `item_key`.

**Uniqueness scope.** `item_key` is unique within `(holder entry, module namespace, slot)`. It is not unique across slots, holders or packs, and it is never compared across entries. A full item reference is therefore `(holder entry_id, pack, slot, item_key)`.

**Provenance-or-origin rule.** Every structured slot item carries at least one of `provenance` or `origin`, and the pure validator rejects an item with neither.

- `provenance` is for items derived from something identifiable: the references name where the item came from, using the complete `(kind, namespace, id)` identity of `CognitionReference` (data contract lines 39–44). `acquisition` reuses the existing open `AcquisitionPath` label and is not proof of an actual Perception record.
- `origin` is for items with no derivable source — an author's invention, a system default. It is an open string, not an enum, and grants no privilege.
- An item may carry both. A product that later acquires provenance for an authored item adds `provenance` and keeps `origin`.

Which member is present decides how the item may be *resolved*: an item with `provenance` resolves to a `CognitionReference` drawn from its own `provenance.references`; an item with only `origin` resolves by an inline resolution value, never by a fabricated reference. `2026-12-02-open-loop-lifecycle.md` applies this rule to open-loop resolution.

**Unknown keys are not items.** A key inside a recognized container that is not a known slot is an extension slot. It round-trips verbatim, and the validator neither demands item metadata of it nor interprets an object there as a slot item.

**Authority.** Items are authority on the holder's module. `MindState.snapshot` and `MindDelta` remain derivative: a `MindState` may copy or reference an item by `item_key`, but a `MindState` write never changes the item and no `item_key` is minted on `MindState`.

**Coexistence with index-based pointers.** `MindDelta.path` keeps its current grammar and roots; nothing in the pointer changes. Two additions make deltas stable without a second pointer grammar:

1. A delta whose `path` addresses a structured item MAY carry `item_key` beside `path`. A reader that finds `item_key` locates the item by key and ignores the index; a reader without `item_key` keeps index semantics.
2. A delta that inserts or removes a structured item MUST carry `item_key`, because its index is not stable across the change it describes.

## Alternatives considered

- **Keep index-only addressing.** Rejected. Insertion invalidates every later pointer and two hosts cannot agree on which item a delta means; the existing root grammar was written for scalar fields and does not cover structured items.
- **Treat the whole profile container as the slot item.** Rejected. A container groups several slots; one `item_key` for all of them would make every slot change a change to "the same item", and every legacy field object would need item metadata to stay valid.
- **Use `record_id` as the item identity.** Rejected. `record_id` is the identity of a closed cognition record with mandatory `q` and an estimand (data contract lines 145–163); reusing it would make every goal and norm look like an assessment and invite validators to demand `q`.
- **Make `item_key` a namespaced `CognitionReference`.** Rejected for identity. The holder and slot already scope the key; a namespace on every item would duplicate the holder and make hand-authored data heavier without adding discrimination. Namespaced references remain the right shape for *provenance*.
- **Require `provenance` on every item.** Rejected. Authored items have no source reference, so authors would invent placeholder references and provenance would stop meaning anything.
- **Make `origin` a closed enum (`author`, `system`, `importer`, …).** Rejected for the same reason `entry_type` stays open: products have authoring sources the protocol does not know, and closure waits for evidence of stability (`spoke-data-model.md` § Open vocabulary).
- **Validate extension-slot objects as items.** Rejected. A key the host does not know has no slot schema to validate against; demanding `item_key` there would reject another host's valid extension data.
- **Mint `item_key` on `MindState`.** Rejected. `MindState` is derivative; an identity minted on a derivative could outlive or diverge from the authority it presents.

## Acceptance criteria

- A pure validator accepts a structured slot value with `item_key` and either member, and rejects: a missing `item_key`, an empty `item_key`, two items with one `item_key` in one `(entry, module, slot)`, an item with neither `provenance` nor `origin`, and a `provenance.references` entry that is not a complete `CognitionReference`.
- A recognized profile container with no `item_key`, `provenance` or `origin` of its own is accepted; a legacy `modules.mental.identity` object with no known slot key is accepted without item metadata; a string under a known slot key is accepted without item metadata.
- An object under an unknown key inside a recognized container is accepted without item metadata and is preserved verbatim on round-trip.
- Two items with the same `item_key` in different slots or on different holders are both valid.
- Existing `modules.mental` values without any structured slot value validate unchanged, and an unkeyed text field never fails for lacking `item_key`.
- A `MindDelta` that inserts a structured item without `item_key` is rejected by `validateMindState` / `validate_mind_state`; a delta carrying both `path` and `item_key` validates against the existing pointer roots.
- No validator resolves a provenance reference, reads storage or performs I/O.

## Risks

- Two writers that do not coordinate can mint the same `item_key` for different items; the duplicate is rejected at module validation, which moves the conflict to write time rather than silently aliasing items. Products own key allocation.
- `item_key` is free-form, so a product can encode meaning in it. The protocol treats it as opaque; a product that depends on key grammar cannot interoperate that grammar.
- Legacy `MindDelta` producers need no change, but consumers that ignore `item_key` keep index semantics and may misread an insert across a reorder. The cost is borne by the consumer that opts out of the member.
