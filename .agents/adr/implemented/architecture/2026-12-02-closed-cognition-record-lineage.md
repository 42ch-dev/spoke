# ADR: Supersession lineage and validity intervals on closed cognition records

Status: implemented — closed cognition records carry optional lineage and validity members, validated per carrier and never interpreted by the protocol
Date: 2026-12-02

## Problem

A holder's `KnowledgeEntry` accumulates several assessments of the same target: every completed record keeps its own attribution, and the family deliberately keeps disagreements as separate records (`.agents/adr/implemented/architecture/2026-11-07-spoke-cognition-family.md` § Authority and ownership). Without a lineage member the wire cannot say that one record was written *in place of* another. `record_id` is unique within a carrier and `effective_at` orders records inside one context, but nothing distinguishes "a second opinion retained beside the first" from "the first is withdrawn because the second replaces it".

Products that need a current view then encode a private lineage field under `extensions.<product>`, which no other host can read, or fall back on newest-`effective_at`-wins, which the standing decision forbids: the protocol supplies no latest-wins, averaging, consensus or source-privilege algorithm. Situation-bound assessments have the same gap: a record whose meaning holds only inside a bounded situation has no way to say so, so products put validity in prose or private extensions.

An `epistemic_status` label such as `current`, `stale` or `superseded` would store a conclusion instead of a fact. Whether a record is current follows from lineage, validity and an injected policy, and a stored label would compete with the attribution every completed record already carries — `source`, `basis`, `calibration` and the mandatory `q` (`.agents/specs/cognition/spoke-cognition-data-contract.md` §2 and §3).

## Decision

Closed cognition records gain three optional members:

| Member | Meaning |
|---|---|
| `supersedes_record_id?: string` | Non-empty `record_id` of the record this record replaces, in the same carrier |
| `valid_from?: Timestamp` | Start of the situation interval in which the record applies |
| `valid_until?: Timestamp` | End of that interval |

The carrier element type is `LineageCognitionRecord`: the three closed variants — Belief, epistemic assessment and Perception — with those members. It is the element type of `modules.cognition.records` and of a projection item's `assessments`. The root `CognitionRecord` union stays the element type of `Memory.Content.cognition` and of retained records, so lineage never widens the Memory or transfer carriers. `supersedes_item_key`, `supersedes_fact_id`, a `supersedes` list and an `epistemic_status` label do not exist, and `WorldFactRecord` refuses all three members.

`valid_from` and `valid_until` are independently optional: a record may declare one bound, both, or neither. They narrow *when inside the existing `assessment_context`* a record applies. They add no second context axis, they do not replace `effective_at`, and the protocol never evaluates whether an interval is in force at a moment — that is product-owned like current-view selection. A superseded record is never removed from an authorized source set: it still matches every filter it matched before, and neither selection nor projection traverses a chain. A `recorded_at` projection over explicitly supplied historical records may carry the members; a projection derived from Memory content cannot, because that carrier refuses them.

This record covers closed cognition records only. Pack slot items and narrated world facts define no lineage here; each would be its own decision with its own identity member.

## Validation

Record-level validation checks the members' shape: `supersedes_record_id` is one non-empty string and never a list, each supplied bound satisfies the strict timestamp grammar, and — only when both bounds are supplied — `valid_from <= valid_until` (equal bounds accept, an inverted interval rejects). Relations need the whole carrier, so only the module validator traverses a chain, and only to reject a cycle: `validateCognitionModule` / `validate_cognition_module` decides module shape and record placement first, then reports the first lineage failure in supplied `records` order:

| Reason | Rejection condition |
|---|---|
| `lineage_member` | `supersedes_record_id` is not one non-empty string, or a supplied bound fails the strict timestamp grammar |
| `lineage_interval_order` | `valid_from > valid_until` when both bounds are supplied |
| `lineage_predecessor_missing` | `supersedes_record_id` names no record of the same carrier under the same `holder`; a predecessor on another holder entry is reported here |
| `lineage_target_mismatch` | The predecessor differs in `target.carrier`, `target.kind`, `target.target_id`, `assessment_context.context_id` or `assessment_context.fork_id` |
| `lineage_cycle` | Following `supersedes_record_id` from a record reaches itself or a record already on the path |

`details.field` is `records[<index>].<member>`. A malformed lineage member or an inverted interval is reported as a lineage diagnosis rather than a plain shape failure; a carrier that fails non-lineage shape reports no relation at all. `record_id` is carrier-local, so lineage is validated inside one carrier and never across entries. TypeScript's `validateCognitionModule` returns a boolean and `cognitionModuleProblem(value)` returns the first `{reason, field}` or `undefined`; Rust's `validate_cognition_module` rejects with the same `{reason, field}` in `details`.

The Memory placement refuses all three members: a recorded capture is immutable, and a reassessment appends a separately attributed record rather than replacing it (`.agents/specs/cognition/spoke-cognition-data-contract.md` §6.1). Record-level validation of a standalone record checks shape only; only the module validator can decide a relation.

## Conformance

- `schemas/data/cognition.schema.json` defines `BeliefRecordWithLineage`, `EpistemicAssessmentWithLineage`, `PerceptionRecordWithLineage` and `LineageCognitionRecord`; generated TypeScript and Rust declarations come from that SSOT and are never hand-edited. Absent members leave every existing record byte-identical.
- The module validator accepts a two-record lineage, a lineage with equal interval bounds, and two records that supersede one predecessor. It rejects a missing predecessor, a predecessor on another holder entry, a target-id, target-kind, context-id or fork-id mismatch, a self-reference, a two-node cycle, an inverted interval, a malformed bound, a list-valued or empty predecessor id, a `supersedes_item_key` member, a WorldFact carrying lineage, and a Memory content entry carrying lineage. Each rejection is deterministic, performs no I/O, and reports the first failure in supplied `records` order.
- Recording a successor has no implicit side effect on any existing record: no rewrite, exclusion or ranking follows from the reference, and a history snapshot returns the stored entity as stored. Preserving a predecessor's data when a writer submits an explicit entry update is the writer's obligation.
- Two successors of the same predecessor are both valid and both remain in a selected authorized source set; a current-view policy that ignores lineage returns the same projection as before the members existed and still lists the superseded record in `selection.input_record_ids`.
- Only module validation traverses a lineage chain, and only to reject a cycle; no helper, port or operation resolves, ranks or excludes a superseded record or evaluates a validity interval.

## Alternatives considered

- **An `epistemic_status` enum on each record (`current`, `superseded`, `expired`, …).** Rejected. It stores a conclusion instead of a fact, so every new assessment would have to rewrite other records, which breaks projection-never-rewrites-authority and the immutable attribution of the family. It also duplicates what `source`, `basis`, `calibration` and `q` already state about how a record was obtained and how firmly.
- **Auto-supersede on write: the data store marks the previous record for the same target.** Rejected. It imposes latest-wins by side effect, hides disagreement, needs a write path into records the writer did not submit, and gives the store an inference duty the family keeps product-local.
- **One generic `supersedes` member for every record kind, including world facts.** Rejected. The kinds use different identities (`record_id` versus `fact_id`); one member name would need a discriminator to say which it names, and world facts are a different object with no assessment structure.
- **A separate lineage object or a `supersedes[]` edge list on the entry.** Rejected. It moves part of a record's meaning outside the record, so transfer, replay and validation would need a second object to reconstruct meaning, and `Relation` is the KnowledgeEntry graph edge, not an edge between records inside one entry.
- **Lineage across entries or across contexts.** Rejected. `record_id` is carrier-local and the protocol defines no cross-context total order; a cross-carrier link could not be validated offline and would invent the ordering the family refuses to define.
- **A `validity_context_id` sibling of `assessment_context`.** Rejected. It would create a second context axis that target identity does not include, so two records for one target would differ by something no selection key can address. Reusing `assessment_context` keeps one axis.
- **No protocol change; each product keeps a private lineage field.** Rejected. Lineage is cross-product functional data, so the placement authority sends it to a shared dialect rather than to `extensions.<product>` (`2026-07-30-extension-modules-placement.md`), and a private field cannot be validated, replayed or read by another host.
- **Reuse the slot-item member (`supersedes_item_key`) on records.** Rejected. A closed record has no `item_key`; one member name would force a discriminator and blur two identities that differ in scope and target rules.

## Consequences

- A replacement is now an explicit, checkable claim on the successor record. The protocol validates that the claim is well formed and internally consistent; it never decides that a replacement is warranted.
- Lineage is only as honest as the writer: a product can record a replacement that is really a second opinion. The cost is borne by the product's write policy, which the protocol prefers over an inferred relationship.
- Validation now needs a carrier's sibling records, so a record validated alone cannot have its lineage checked. Record-level validation accepts the members and their shape; consumers must call the module validator for the relation to be enforced.
- Reading lineage is optional. A policy that ignores it remains conformant, so two hosts can still answer "what does the holder currently hold" differently until each adopts a policy that reads lineage and validity.
- Cross-Pack lineage (a Participant item superseded by a Dyadic item) is impossible by the same-holder and same-carrier rules. Relaxing that would require a new decision and a new identity rule, and no concrete cross-holder replacement need is known.
- Lineage across contexts is refused by the same-context rule, so a record whose replacement belongs to another branch or fork stays as two records. A future decision may relax this if a concrete cross-context need appears; none is known.
- Leaving WorldFact without lineage means a narrated fact that replaces another stays as two facts until a separate record defines fact lineage. Products that revise world facts keep private lineage in the meantime.
- Normative pages: `.agents/specs/cognition/spoke-cognition-data-contract.md` §3.4 for the members and the validation reasons, and the consumer contract for the served-surface obligation that lineage is preserved and never interpreted.
