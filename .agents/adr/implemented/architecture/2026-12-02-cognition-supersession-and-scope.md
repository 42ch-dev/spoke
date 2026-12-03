# ADR: Explicit supersession lineage and validity intervals on narrative slot items

Status: implemented — `supersedes_item_key`, `valid_from` and `valid_until` are the standing lineage and validity members of narrative slot items
Date: 2026-12-02
Scope: structured slot items on `modules.mental`, `modules.relational` and `modules.shared`

## Problem

A holder's narrative state accumulates competing values for the same concern: two goals for one slot, a relationship stage written twice, an item whose meaning holds only inside a bounded situation. The wire cannot say that one item was written *in place of* another. `item_key` is unique within `(entry, module, slot)` and `MindDelta` can address an item by key, but nothing distinguishes "a second opinion retained beside the first" from "the first is withdrawn because the second replaces it".

Two behaviours follow from that absence, and both are wrong. Products that need a current view either re-implement a private lineage field under `extensions.<product>`, which no other host can read, or fall back on newest-timestamp-wins, which the standing decision forbids: "the protocol supplies no latest-wins, averaging, consensus or source-privilege algorithm" (`.agents/adr/implemented/architecture/2026-11-07-spoke-cognition-family.md` § Identity, contexts and absence). The same gap applies to situation-bound items: an item whose meaning holds only inside a bounded interval has no way to say so, so products encode validity in prose or in private extensions.

Adding an `epistemic_status` label such as `current`, `stale` or `superseded` would be the obvious patch and is the wrong shape: whether an item is current is a conclusion drawn from lineage, validity and an injected policy, not a stored fact, and a stored label would conflict with the `provenance` or `origin` the item already carries and invite rewrites of items a writer did not submit.

## Decision

Structured slot items on `modules.mental`, `modules.relational` and `modules.shared` may carry optional lineage and validity members:

| Member | Meaning |
|---|---|
| `supersedes_item_key?: string` | The `item_key` of the item this item replaces |
| `valid_from?: Timestamp` | Start of the situation interval inside which the item applies |
| `valid_until?: Timestamp` | End of that interval |

`valid_from` and `valid_until` use the existing `Timestamp` grammar. Validation is pure and offline, in the existing validator family, and rejects an item when any rule fails:

| Rule | Rejection condition |
|---|---|
| Same slot | The predecessor is not in the same `(entry, module, slot)` |
| Acyclic | Following the lineage member from the new item reaches the new item or an item already on the path; a self-reference is the one-step case |
| Single predecessor | A supplied `supersedes_item_key` is not one non-empty string; omission and one valid key are accepted, and a list is rejected |
| Interval | `valid_from > valid_until`, or either bound fails the existing timestamp grammar |
| Member match | A slot item carries `supersedes_record_id` |

Slot items have no `assessment_context`; their lineage is scoped by `(entry, module, slot)` and requires no context field, and slot-item validation never reads an `assessment_context`. Item-level validation checks shape only; module-level validation checks the chain over the sibling items of a slot, so consumers call the module validator for lineage to be enforced.

Lineage is a reference, not a mutation. Writing a successor never edits the superseded item, its provenance, its origin, its `item_key` or its stored bytes. An item may be superseded by more than one successor: two writers may each replace the same item and disagree, and both lineages stay valid because disagreement is data. Nothing walks the chain implicitly: no filter excludes superseded items, no projection prefers successors, and no "latest" is computed by the protocol. Current-view selection remains the injected product policy; a policy may read lineage and validity, and a policy that ignores them is conformant. Evaluating whether a validity interval is in force at a given moment is likewise product-owned; the protocol stores the bounds and checks their shape only. Supersession never removes an item from an authorized source set: a superseded item still matches every filter it matched before.

## Alternatives considered

- **An `epistemic_status` enum on each item (`current`, `superseded`, `expired`, …).** Rejected. It stores a conclusion instead of a fact, so every new assessment would have to rewrite other items, which breaks "projection never rewrites authority" and the authority an item holds on the holder module. It also duplicates what `provenance` and `origin` already state about where the item came from.
- **Auto-supersede on write: the data-store marks the previous item for the same slot.** Rejected. It imposes latest-wins by side effect, hides disagreement, needs a write path into items the writer did not submit, and gives the store an inference duty the family keeps product-local.
- **A separate lineage object or a `supersedes[]` edge list on the entry.** Rejected. It moves part of an item's meaning outside the item, so transfer, replay and validation would need a second object to reconstruct meaning, and `Relation` is the graph edge for KnowledgeEntries, not for values inside one entry (`.agents/specs/protocol/spoke-data-model.md` § Relation).
- **Lineage across entries, modules or slots.** Rejected. `item_key` is scoped by `(entry, module, slot)` and the protocol defines no cross-context total order; a cross-carrier link could not be validated offline and would invent the ordering the family refuses to define.
- **No protocol change; each product keeps a private lineage field.** Rejected. Lineage is cross-product functional data, so the placement authority sends it to a shared dialect rather than to `extensions.<product>` (`.agents/adr/implemented/architecture/2026-07-30-extension-modules-placement.md`), and a private field cannot be validated, replayed or read by another host.

## Consequences

- Lineage is only as honest as the writer: a product can record a replacement that is really a second opinion. The cost is borne by the product's write policy; the protocol prefers an explicit, checkable claim over an inferred one.
- Validation now needs the sibling items of a slot, so an item validated alone cannot have its lineage checked. Item-level validation checks shape only; a consumer that never calls the module validator never enforces the chain.
- Cross-Pack lineage (a Participant item superseded by a Dyadic item) is refused by the same-slot rule. A future decision may relax this if a concrete cross-carrier replacement need appears; none is known.
- A superseded item keeps its stored bytes and its place in every source set, so history snapshots stay meaningful and two disagreeing replacements coexist without a merge rule.
- Because the protocol evaluates no interval and selects no current view, two products can present different current values from the same honest data. That divergence is the intended cost of keeping selection policy product-local.
