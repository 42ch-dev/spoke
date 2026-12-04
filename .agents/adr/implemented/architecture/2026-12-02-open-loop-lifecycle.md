# ADR: OpenLoop as a portable record with a pure one-way status transition helper

Status: implemented — OpenLoop records and one-way transition helpers are normative in the domain profiles; the record, validation and helper contracts are delivered.
Date: 2026-12-02

## Problem

An open loop is a narrative commitment that is not yet discharged: a question a participant still owes an answer to, a promise not yet kept, a threat not yet carried out. Narrative products track these today as private notes, and the research baseline treats them as first-class mental items whose recall is *conditional* — an open loop is recalled while it is open and stops being recalled once it closes (`https://arxiv.org/abs/2611.16223v3`, open-loop family). The paper's reported `RR +27.66` comes from a bundled ablation that includes this behaviour; it is motivation for making the lifecycle expressible, not an isolated measurement of the open-loop primitive.

On the wire the lifecycle cannot be expressed at all. The nine `modules.mental` fields have no status (`.agents/specs/domain-profiles/domain-profile-mental-state.md` lines 39–49), `KnowledgeEntry.status` is the status of the whole entry, and `Finding.status` is a checker-output lifecycle whose transition table serves a different object (`.agents/specs/protocol/spoke-operations.md` § Finding lifecycle). Products therefore encode "resolved" in free text, and no other host can tell an open commitment from a closed one.

## Decision

**Record.** An `OpenLoop` is a structured slot item (`2026-12-02-mental-slot-item-identity.md`) held on the holder's module in the taxonomy's two open-loop slots (`2026-12-02-narrative-mental-state-packs.md`): `relationship.open_loop` on `modules.relational`, where the loop binds this holder and one counterpart (`2026-12-02-relational-state-carrier.md`), and `storyworld.open_loop` on `modules.shared`, where a group or world holds it. The Participant Pack has no open-loop slot; a participant's own unanswered question is a Dyadic or Shared loop whose `scope_kind` names it. It adds to the slot-item members:

```ts
interface OpenLoop extends SlotItem {
  status: "open" | "resolved" | "cancelled" | "invalidated";
  scope_kind: SubjectKind;   // required; { ns, id } — the same open namespaced shape as Memory Subject.kind
  statement: string;         // the commitment, in text
  resolution?: CognitionReference | { text: string };
  closed_at?: Timestamp;
}
```

**One-way status.** Four statuses, three terminal. The transition table is total and admits no return:

| From | To |
|---|---|
| `open` | `resolved`, `cancelled`, `invalidated` |
| `resolved` | — |
| `cancelled` | — |
| `invalidated` | — |

`resolved` means the commitment was discharged. `cancelled` means the holder withdrew it. `invalidated` means the commitment no longer applies because its scope, counterpart or world changed. A closed loop is never reopened; a renewed commitment is a new `OpenLoop` whose `supersedes_item_key`, if any, follows `2026-12-02-cognition-supersession-and-scope.md`.

**Terminal timestamp.** `closed_at` is present on every terminal record and absent on `open`, whatever the terminal status. There is no status-specific timestamp.

**Helper.** Pure, in `spoke-operations`, following the Finding-lifecycle pattern (`isValidFindingStatusTransition` / `transitionFindingStatus`, `spoke-operations.md` § Finding lifecycle): `isOpenLoopStatusTransition(from, to)` and `transitionOpenLoopStatus(loop, to, closedAt)` return a new record with `status` and `closed_at` set and never mutate the input. The protocol supplies no detector that decides a loop is closed; closing is a product or author decision expressed through the helper.

**Scope is a required, open namespaced kind.** `scope_kind` is part of the record contract, not optional metadata: a loop always says what it binds. It reuses the `{ ns, id }` shape of Memory `Subject.kind` (`.agents/specs/memory/spoke-memory.md` §6.3), not a closed enum. The three Packs name conventional values (`participant.<id>`, `dyadic.<id>`, `shared.<id>`) as Pack vocabulary; a product may add its own namespace. No `subject_plane` enum is introduced.

**Recall priority is product policy.** Whether, when and with what weight a loop enters an assembled context is a product decision. The protocol carries status so that a product *can* make recall conditional; it defines no recall rule, ranking or threshold, and `assemble` keeps its wire-only boundary (`spoke-ops.md` § `assemble` wire-only boundary).

**Resolution reference follows provenance.** `resolution` is consistent with the item's provenance-or-origin rule: a loop with `provenance` resolves to a `CognitionReference` drawn from records that share the provenance namespace; a loop with only `origin` resolves to inline text. A validator rejects a resolution reference on an origin-only loop and a text resolution on a provenance loop. `resolution` is permitted only on `resolved` loops; `open`, `cancelled` and `invalidated` loops carry none.

## Alternatives considered

- **Reuse `Finding` and its status transitions.** Rejected. A Finding is L7 checker output with `finding_id`, `severity` and a `suggested_fix`; it is not a KnowledgeEntry body and never becomes one (`spoke-data-model.md` lines 776–792). An open loop is a holder's commitment, not a checker's observation, and `Finding`'s `open → resolved | dismissed` table has no way to say "withdrawn" apart from "no longer applies".
- **Three statuses with `dismissed` as the single non-resolved terminal.** Rejected. Withdrawing a promise and having it voided by a change in the world lead to different narrative follow-ups, and a product that conditions recall on them needs to tell them apart; `cancelled` and `invalidated` keep that fact without free text.
- **A separate `loop_id` beside `item_key`.** Rejected. Two ids for one object invite divergence and a second uniqueness scope; the slot item already carries a stable identity.
- **Status-specific timestamps (`resolved_at`, `cancelled_at`, …).** Rejected. Three names for one meaning complicate the validator and the helper for no gain; `closed_at` with `status` says the same thing.
- **Model open loops as `Relation` edges.** Rejected for the same reason as dyadic state: an edge has no status lifecycle and no attribution.
- **Allow reopen.** Rejected. Reopening erases the history of a discharge and makes recall conditional on a mutable flag; a new loop keeps both facts. The cost is a slightly longer record list, borne by the product.
- **A closed `scope_kind` enum (`participant`, `dyadic`, `shared`).** Rejected. It would close the same axis the plan rejects as `subject_plane`; the namespaced `{ ns, id }` shape is already open vocabulary and lets products add kinds without a schema change.
- **A protocol recall rule ("open loops are always injected").** Rejected. It would put ranking into the assemble wire, which `spoke-ops.md` forbids in required protocol fields, and the paper does not isolate the effect.

## Consequences

As delivered, the validator, helpers and wire hold these invariants:

- A pure validator accepts an `OpenLoop` in each of the four statuses and rejects: a missing `scope_kind`, a status outside the four values, a `scope_kind` whose `ns` fails `^[a-z][a-z0-9_-]*$`, a terminal loop without `closed_at`, an `open` loop with `closed_at`, a `resolution` on an `open`, `cancelled` or `invalidated` loop, a record carrying any member named `loop_id`, and each provenance/resolution mismatch.
- `isOpenLoopStatusTransition` returns `true` for exactly the three `open → …` edges and `false` for the other thirteen ordered pairs; `transitionOpenLoopStatus` leaves the input unchanged in memory, sets `status` and `closed_at` on the result, and returns an error for each refused edge, including every terminal → terminal and terminal → `open` pair.
- A host without the owning Pack round-trips the loop verbatim through the module preserve helpers.
- No `check` response, `Finding.kind`, `Relation.relation_type` or assemble ranking field is introduced for loops, and no helper decides that a loop is closed.


Costs and how they are borne:

- Status is only as current as the last write; a discharged loop that nobody closed is still recalled as open. The product owns closing, and the protocol deliberately supplies no inference to do it.
- Two Packs can each carry loops, so one narrative commitment may exist as several records on several holders. The scope kind tells a reader which; the protocol does not deduplicate across holders.
- Four statuses cost one more vocabulary value than a reader may need; a product that does not distinguish `cancelled` from `invalidated` reads both as "closed".
- The research baseline does not isolate the open-loop effect, so a product that makes recall conditional should measure it rather than assume the bundled result transfers.
