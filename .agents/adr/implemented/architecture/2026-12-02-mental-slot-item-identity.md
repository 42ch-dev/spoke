# ADR: Stable `item_key` identity for structured mental slot items

Status: implemented — the closed envelope, identity scope and provenance-or-origin rule are the standing contract for structured slot items
Date: 2026-12-02
Scope: structured slot items on `modules.mental`, `modules.relational` and `modules.shared`, and `item_key` addressing on `MindDelta`

## Problem

`modules.mental` is an open nine-field vocabulary whose values are scalars, arrays or objects. That openness is what let the dialect ship, and it leaves structured items without identity: a goal, a norm or a constraint written as an object has no stable name, so two hosts cannot refer to "the same item" across writes, a `MindDelta` cannot say which item changed when an array is reordered, and a Pack cannot reference an item in another Pack.

Index-based addressing already exists and already shows the limit: `MindDelta.path` is an RFC 6901 JSON Pointer rooted at `/modules/mental/<field>`, so a delta means "position 2 of `goals` changed". Insert one goal and every later pointer names a different item.

The structured mental state described by the research baseline is built from items, with text slots and structured slots side by side (`https://arxiv.org/abs/2611.16223v3`). Text slots need no identity beyond their field. Structured slots do, and the identity must live on the holder's module, because `MindState` is derivative and never authority (`2026-11-07-spoke-cognition-family.md` § Authority and ownership).

## Decision

Identity is stated about the level that carries meaning. Pack profiles put a *profile container* around several slots (`2026-12-02-narrative-mental-state-packs.md`), so identity belongs to the slot item, never to the container or to an array of items:

| Value | What it is | Carries item metadata? |
|---|---|---|
| Profile container | An object with at least one known slot key for its carrier/field group, plus reserved metadata that only a declaring host validates | No. It is not a slot item and needs no `item_key`, `provenance` or `origin` |
| Text slot value | A string under a known slot key | No |
| Structured slot value | An object under a known slot key | Yes. It is a slot item and satisfies the rules below |
| Array under a known slot key | An array of slot items for that slot | Yes, per element; an empty array is valid |
| Legacy value | A scalar, string, array or object under no known slot key — outside a recognized profile container, or at an extension key inside one | No; preserved verbatim |

A structured slot item is an object value under a known slot key inside a `modules.mental`, `modules.relational` or `modules.shared` profile container, or an element of an array under such a key. The envelope is closed and carries:

```ts
interface SlotItem {
  item_key: string;                 // non-empty, stable, assigned once, never reused in its scope
  provenance?: { references: CognitionReference[]; acquisition?: AcquisitionPath };
  origin?: string;                  // open authoring-source label, e.g. "author", "system"
  extensions?: ExtensionMap;        // product payload, namespace -> opaque object
  counterparty_entry_id?: string;   // relational scope only
  supersedes_item_key?: string;     // lineage
  valid_from?: Timestamp;
  valid_until?: Timestamp;
}
```

Slot content is never a direct item member and there is no generic `value` wrapper: a product's slot vocabulary lives inside its own namespaced `extensions` bag, which the validator checks for shape only. A new shared typed member on a slot, or a referenced extension contract, is a Pack version bump.

**Uniqueness scope.** `item_key` is unique within `(holder entry, module namespace, slot)`. It is not unique across slots, holders or packs, and it is never compared across entries. A full item reference is `(holder entry_id, pack, slot, item_key)`. Two elements of one slot array share a slot, so they carry distinct `item_key` values; an item stored as a single object and an item stored in an array of one share the same scope.

**Provenance-or-origin rule.** Every structured slot item carries at least one of `provenance` or `origin`, and the pure validator rejects an item with neither.

- `provenance` is for items derived from something identifiable: the references name where the item came from, using the complete `(kind, namespace, id)` identity of `CognitionReference`. `acquisition` reuses the existing open `AcquisitionPath` label and is not proof of an actual Perception record.
- `origin` is for items with no derivable source — an author's invention, a system default. It is an open string, not an enum, and grants no privilege.
- An item may carry both. A product that later acquires provenance for an authored item adds `provenance` and keeps `origin`.

Which member is present decides how the item may be *resolved*: an item with `provenance` resolves to a `CognitionReference` drawn from its own `provenance.references`; an item with only `origin` resolves by an inline resolution value, never by a fabricated reference. The open-loop decision (`.agents/adr/implemented/architecture/2026-12-02-open-loop-lifecycle.md`) applies this rule to open-loop resolution.

**Unknown keys are not items; reserved keys are neither.** A key inside a recognized container that is neither a known slot nor reserved container metadata is an extension slot. An extension slot round-trips verbatim, and the validator neither demands item metadata of it nor interprets an object or array there as slot items. Reserved metadata is never a slot or an extension slot and is validated only by a host that declares the Pack; an opted-out host preserves it verbatim.

**Authority.** Items are authority on the holder's module. `MindState.snapshot` and `MindDelta` remain derivative: a `MindState` may copy or reference an item by `item_key`, but a `MindState` write never changes the item and no `item_key` is minted on `MindState`.

**Coexistence with index-based pointers.** `MindDelta.path` keeps its existing grammar and roots; nothing in the pointer changes. Two additions make deltas stable without a second pointer grammar:

1. A delta whose `path` addresses a structured item may carry `item_key` beside `path`. A reader that finds `item_key` locates the item by key and ignores the index; a reader without `item_key` keeps index semantics.
2. A delta that inserts or removes a structured item must carry `item_key`, because its index is not stable across the change it describes.

Insert and remove are decided by member presence: `next` present and `previous` absent is an insert, `previous` present and `next` absent a remove, and presence includes an explicit JSON `null`. A path ending in a known slot whose value is an object, or in an array index under a known slot, requires `item_key`; a text value, a legacy or unknown key, and a delta carrying both members need none. The validator checks shape against the caller-supplied inventory only — it never resolves the index or reads module state, so legacy index-only deltas remain valid.

## Alternatives considered

- **Keep index-only addressing.** Rejected. Insertion invalidates every later pointer and two hosts cannot agree on which item a delta means; the existing root grammar was written for scalar fields and does not cover structured items.
- **Treat the whole profile container as the slot item.** Rejected. A container groups several slots; one `item_key` for all of them would make every slot change a change to "the same item", and every legacy field object would need item metadata to stay valid.
- **Treat a slot array as one item with one `item_key`.** Rejected. The elements are the things other hosts refer to; an array-level key would make "the third goal" addressable only by index, which is the problem this record solves.
- **Use `record_id` as the item identity.** Rejected. `record_id` is the identity of a closed cognition record with mandatory `q` and an estimand; reusing it would make every goal and norm look like an assessment and invite validators to demand `q`.
- **Make `item_key` a namespaced `CognitionReference`.** Rejected for identity. The holder and slot already scope the key; a namespace on every item would duplicate the holder and make hand-authored data heavier without adding discrimination. Namespaced references remain the right shape for *provenance*.
- **Require `provenance` on every item.** Rejected. Authored items have no source reference, so authors would invent placeholder references and provenance would stop meaning anything.
- **Make `origin` a closed enum (`author`, `system`, `importer`, …).** Rejected for the same reason `entry_type` stays open: products have authoring sources the protocol does not know, and closure waits for evidence of stability (`.agents/specs/protocol/spoke-data-model.md` § Open vocabulary).
- **Validate extension-slot objects or arrays as items.** Rejected. A key the host does not know has no slot schema to validate against; demanding `item_key` there would reject another host's valid extension data.
- **Mint `item_key` on `MindState`.** Rejected. `MindState` is derivative; an identity minted on a derivative could outlive or diverge from the authority it presents.
- **Admit slot-specific value members beside `item_key`.** Rejected. It would put a core-owned content vocabulary on the wire, which the Pack decision keeps product-local; payload stays in the namespaced `extensions` bag.

## Consequences

- The envelope is closed, so a validator decides identity and provenance uniformly; a new shared member or a typed slot contract is a Pack version bump rather than an additive key, which keeps the set of protocol members reviewable.
- Two writers that do not coordinate can mint the same `item_key` for different items; the duplicate is rejected at module validation, which moves the conflict to write time rather than silently aliasing items. Products own key allocation.
- `item_key` is free-form, so a product can encode meaning in it. The protocol treats it as opaque; a product that depends on key grammar cannot interoperate that grammar.
- Legacy `MindDelta` producers need no change, but consumers that ignore `item_key` keep index semantics and may misread an insert across a reorder. The cost is borne by the consumer that opts out of the member.
- Product payloads stay opaque: two hosts can disagree on what an `extensions` payload means without a protocol error, so convergence remains a handbook duty rather than a schema constraint.
- Validation is pure, so provenance is never resolved and cross-holder references are checked only where a caller supplies the sibling state; a reference to an item in another holder therefore cannot be verified by this validator alone.
