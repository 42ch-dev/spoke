# ADR: Explicit supersession lineage and validity intervals on holder-authority records

Status: proposed — lineage fields and their validation rules are designed but no schema, validator or helper implements them yet
Date: 2026-12-02

## Problem

A holder's `KnowledgeEntry` accumulates several assessments of the same target: every completed record keeps its own attribution, and the family deliberately keeps disagreements as separate records (`.agents/adr/implemented/architecture/2026-11-07-spoke-cognition-family.md` § Authority and ownership). What the wire cannot say today is that one record was written *in place of* another. `record_id` is unique within a carrier and `effective_at` orders records inside one context (`.agents/specs/cognition/spoke-cognition-data-contract.md` lines 62, 153), but nothing distinguishes "a second opinion retained beside the first" from "the first is withdrawn because the second replaces it".

Two behaviours follow from that absence, and both are wrong. Products that need a current view either re-implement a private lineage field under `extensions.<product>`, which no other host can read, or fall back on newest-`effective_at`-wins, which the standing decision forbids: "the protocol supplies no latest-wins, averaging, consensus or source-privilege algorithm" (same ADR, § Identity, contexts and absence). The same gap applies to situation-bound assessments: a record whose meaning holds only inside a bounded situation has no way to say so, so products encode validity in prose or in private extensions.

Adding an `epistemic_status` label such as `current`, `stale` or `superseded` would be the obvious patch and is the wrong shape: whether a record is current is a conclusion drawn from lineage, validity and an injected policy, not a stored fact, and a stored label would conflict with the attribution `source`, `basis`, `calibration` and mandatory `q` already carried by every completed record (data contract lines 92–105, 178–189).

## Proposal

Add optional lineage and validity members to two kinds of holder-authority record:

| Record kind | Lineage member | Validity members |
|---|---|---|
| Closed cognition records in `modules.cognition.records` (Belief, epistemic, Perception) | `supersedes_record_id?: string` | `valid_from?`, `valid_until?` |
| Structured Pack slot items on `modules.mental`, `modules.relational`, `modules.shared` (`2026-12-02-mental-slot-item-identity.md`, `2026-12-02-narrative-mental-state-packs.md`) | `supersedes_item_key?: string` | `valid_from?`, `valid_until?` |

`supersedes_record_id` names the `record_id` this record replaces; `supersedes_item_key` names the `item_key` of the item this item replaces. The two members are never mixed: a closed record has no `item_key` and a slot item has no `record_id`. `valid_from` and `valid_until` are the situation interval inside which the record applies, using the same RFC 3339 grammar as `effective_at`.

**WorldFact is out of scope for this version.** `WorldFactRecord` is identified by `fact_id`, carries no `q` and lives on the designated world-state entry (data contract lines 239–257). It is not a closed assessment record and not a slot item, so neither member applies to it. World facts have no lineage in this record; a separate `supersedes_fact_id` is a different decision for a different record if narrated facts ever need it.

Recorded-at-time `Memory.Content.cognition` never carries these members: its assessments are immutable captures and a reassessment appends a separately attributed record (data contract §6.1).

Situational scope reuses `assessment_context.context_id` and `assessment_context.fork_id` (data contract lines 46–49). The interval narrows *when inside that context* a record applies; it does not name a second context.

Validation is pure and offline, in the existing validator family, and rejects a record when any rule fails:

| Rule | Rejection condition |
|---|---|
| Same holder | The predecessor is not in the same carrier of the same holder entry (`record_id` and `item_key` are carrier-local and are never compared across carriers) |
| Same target | For closed records, target identity `(carrier, kind, target_id, assessment_context.context_id, assessment_context.fork_id)` differs (data contract line 62); for slot items, the predecessor is not in the same `(entry, module, slot)` |
| Same context (closed records only) | On a closed cognition record, `assessment_context` differs. Slot items have no `assessment_context`; their lineage is scoped by `(entry, module, slot)` in the rows above and requires no context field. |
| Acyclic | Following the lineage member from the new record reaches the new record or a record already on the path |
| Single predecessor | A record's lineage member is absent or is one non-empty id; the member is one id, never a list |
| Interval | `valid_from > valid_until`, or either bound fails the existing timestamp grammar |
| Member match | A closed record carries `supersedes_item_key`, or a slot item carries `supersedes_record_id` |

Lineage is a reference, not a mutation. Writing a successor never edits the superseded record, its attribution, its `q` or its status. A record may be superseded by more than one successor: two assessors may each replace the same record and disagree, and both lineages stay valid because disagreement is data. Nothing walks the chain implicitly: no filter excludes superseded records, no projection prefers successors, and no "latest" is computed by the protocol. Current-view selection remains the injected product policy named by `selection_policy` (data contract §5.3); a policy may read lineage and validity, and a policy that ignores them is conformant. Evaluating whether a validity interval is in force at a given moment is likewise product-owned; the protocol stores the bounds and checks their shape only.

Supersession never removes a record from an authorized source set: a superseded record still matches every filter it matched before.

## Alternatives considered

- **An `epistemic_status` enum on each record (`current`, `superseded`, `expired`, …).** Rejected. It stores a conclusion instead of a fact, so every new assessment would have to rewrite other records, which breaks "projection never rewrites authority" and the immutable attribution of the family. It also duplicates what `source`, `basis`, `calibration` and `q` already state about how a record was obtained and how firmly.
- **Auto-supersede on write: the data-store marks the previous record for the same target.** Rejected. It imposes latest-wins by side effect, hides disagreement, needs a write path into records the writer did not submit, and gives the store an inference duty the family keeps product-local.
- **One generic `supersedes` member for every record kind, including `world_facts`.** Rejected. The three kinds use three identities (`record_id`, `item_key`, `fact_id`); one member name would need a second discriminator to say which it names, and world facts are a different object with no assessment structure. Two explicit members and no world-fact lineage is the smaller, unambiguous shape.
- **A separate lineage object or a `supersedes[]` edge list on the entry.** Rejected. It moves part of a record's meaning outside the record, so transfer, replay and validation would need a second object to reconstruct meaning, and `Relation` is the graph edge for KnowledgeEntries, not for records inside one entry (`.agents/specs/protocol/spoke-data-model.md` § Relation).
- **Lineage across entries or across contexts.** Rejected. `record_id` is carrier-local (data contract line 163) and the protocol defines no cross-context total order (line 35); a cross-carrier link could not be validated offline and would invent the ordering the family refuses to define.
- **A `validity_context_id` sibling of `assessment_context`.** Rejected. It would create a second context axis that target identity does not include, so two records for one target would differ by something no selection key can address. Reusing `assessment_context` keeps one axis.
- **No protocol change; each product keeps a private lineage field.** Rejected. Lineage is cross-product functional data, so the placement authority sends it to a shared dialect rather than to `extensions.<product>` (`2026-07-30-extension-modules-placement.md`), and a private field cannot be validated, replayed or read by another host.

## Acceptance criteria

- Schema and generated types in both languages carry `supersedes_record_id` and the validity members on closed cognition records, `supersedes_item_key` and the validity members on Pack slot items, and neither on `WorldFactRecord` or `Memory.Content.cognition`; absent members leave every existing record byte-identical.
- A pure validator accepts a two-record lineage and a two-item lineage, and rejects each of: a missing predecessor, a predecessor on another holder entry, a closed-record predecessor with another target identity, a closed-record predecessor in another `assessment_context`, a slot-item predecessor in another `(entry, module, slot)`, a two-node cycle, a self-reference, `valid_from > valid_until`, and a member on the wrong record kind; each rejection is deterministic and performs no I/O, and slot-item validation never reads an `assessment_context`.
- Writing a successor leaves the superseded record's stored bytes, attribution and `q` unchanged in a `history.revisions.get` snapshot of the earlier revision.
- Two records that each supersede the same predecessor are both valid and both remain in a filtered authorized source set.
- A `CognitionSelection` with a policy that ignores lineage returns the same projection as before the members existed, and `selection.input_record_ids` still lists the superseded record.
- No schema member named `supersedes_fact_id`, `supersedes` or `epistemic_status` exists, and no helper, port or operation resolves, walks or ranks a lineage chain or evaluates a validity interval.

## Risks

- Lineage is only as honest as the writer: a product can record a replacement that is really a second opinion. The cost is borne by the product's write policy; the protocol prefers an explicit, checkable claim over an inferred one.
- Validation now needs the sibling records of a carrier, so a record validated alone cannot have its lineage checked. Record-level validation checks shape only; module-level validation checks the chain, and consumers must call the module validator for lineage to be enforced.
- Cross-Pack lineage (a Participant item superseded by a Dyadic item) is refused by the same-holder rule. A future record may relax this if a concrete cross-holder replacement need appears; none is known.
- Leaving WorldFact without lineage means a narrated fact that replaces another stays as two facts until a separate record defines fact lineage. The cost is borne by products that revise world facts, which keep private lineage in the meantime.
