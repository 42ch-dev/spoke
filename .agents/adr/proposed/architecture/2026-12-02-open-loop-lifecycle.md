# ADR: OpenLoop as a portable record with a pure one-way status transition helper

Status: proposed — the record shape, scope kind and transition helper are designed; no module slot, validator or `spoke-operations` helper implements them
Date: 2026-12-02

## Problem

An open loop is a narrative commitment that is not yet discharged: a question a participant still owes an answer to, a promise not yet kept, a threat not yet carried out. Narrative products track these today as private notes, and the research baseline treats them as first-class mental items whose recall is *conditional* — an open loop is recalled while it is open and stops being recalled once it is resolved (arxiv `2611.16223v3`, open-loop family). The paper's reported `RR +27.66` comes from a bundled ablation that includes this behaviour; it is motivation for making the lifecycle expressible, not an isolated measurement of the open-loop primitive.

On the wire the lifecycle cannot be expressed at all. The nine `modules.mental` fields have no status (`.agents/specs/domain-profiles/domain-profile-mental-state.md` lines 39–49), `KnowledgeEntry.status` is the status of the whole entry, and `Finding.status` is a checker-output lifecycle whose transition table serves a different object (`.agents/specs/protocol/spoke-operations.md` § Finding lifecycle). Products therefore encode "resolved" in free text, and no other host can tell an open commitment from a closed one.

## Proposal

**Record.** An `OpenLoop` is a structured slot item (`2026-12-02-mental-slot-item-identity.md`) held on the holder's module — the Participant Pack's open-loop slot on `modules.mental`, a Dyadic Pack slot on `modules.relational` where the loop binds two participants (`2026-12-02-relational-state-carrier.md`), or a Shared Pack slot where a group holds it (`2026-12-02-narrative-mental-state-packs.md`). It adds to the slot-item members:

```ts
interface OpenLoop extends SlotItem {
  loop_id: string;           // == item_key; the stable identity of the loop
  status: "open" | "resolved" | "dismissed";
  scope_kind?: SubjectKind;  // { ns, id } — the same open namespaced shape as Memory Subject.kind
  statement: string;         // the commitment, in text
  resolution?: CognitionReference | { text: string };
  resolved_at?: Timestamp;
}
```

Authority is the holder's module. A `MindState` may present a loop and its status but never changes it.

**One-way status.** The transition table is total and admits no return:

| From | To |
|---|---|
| `open` | `resolved`, `dismissed` |
| `resolved` | — |
| `dismissed` | — |

A closed loop is never reopened; a renewed commitment is a new `OpenLoop` whose `supersedes` lineage, if any, follows `2026-12-02-cognition-supersession-and-scope.md`. The helper is pure and follows the Finding-lifecycle pattern already in `spoke-operations` (`isValidFindingStatusTransition` / `transitionFindingStatus`, `spoke-operations.md` lines 157–162): `isOpenLoopStatusTransition(from, to)` and `transitionOpenLoopStatus(loop, to, at)` return a new record with `status` and `resolved_at` set and never mutate the input. The protocol supplies no detector that decides a loop is resolved; closing is a product or author decision expressed through the helper.

**Scope is an open namespaced kind.** `scope_kind` reuses the `{ ns, id }` shape of Memory `Subject.kind` (`.agents/specs/memory/spoke-memory.md` §6.3), not a closed enum. The three Packs name conventional values (`participant.<id>`, `dyadic.<id>`, `shared.<id>`) as Pack vocabulary; a product may add its own namespace. No `subject_plane` enum is introduced.

**Recall priority is product policy.** Whether, when and with what weight a loop enters an assembled context is a product decision. The protocol carries status so that a product *can* make recall conditional; it defines no recall rule, ranking or threshold, and `assemble` keeps its wire-only boundary (`spoke-ops.md` § assemble wire-only).

**Resolution reference follows provenance.** `resolution` is consistent with the item's provenance-or-origin rule: a loop with `provenance` resolves to a `CognitionReference` drawn from records that share the provenance namespace; a loop with only `origin` resolves to inline text. A validator rejects a resolution reference on an origin-only loop and a text resolution on a provenance loop.

## Alternatives considered

- **Reuse `Finding` and its status transitions.** Rejected. A Finding is L7 checker output with `finding_id`, `severity` and a `suggested_fix`; it is not a KnowledgeEntry body and never becomes one (`spoke-data-model.md` lines 776–792). An open loop is a holder's commitment, not a checker's observation, and `Finding` has no `dismissed → resolved` distinction that a loop needs.
- **Model open loops as `Relation` edges.** Rejected for the same reason as dyadic state: an edge has no status lifecycle and no attribution.
- **Allow reopen (`resolved → open`).** Rejected. Reopening erases the history of a discharge and makes recall conditional on a mutable flag; a new loop keeps both facts. The cost is a slightly longer record list, borne by the product.
- **A closed `scope_kind` enum (`participant`, `dyadic`, `shared`).** Rejected. It would close the same axis the plan rejects as `subject_plane`; the namespaced `{ ns, id }` shape is already open vocabulary and lets products add kinds without a schema change.
- **Encode status in the statement text or a product extension.** Rejected. Status is cross-product functional data; the placement authority sends it to `modules.*`, and text cannot be validated or made recall-conditional by another host.
- **A protocol recall rule ("open loops are always injected").** Rejected. It would put ranking into the assemble wire, which `spoke-ops.md` forbids in required protocol fields, and the paper does not isolate the effect.

## Acceptance criteria

- A pure validator accepts an `OpenLoop` in each status and rejects: a status outside the three values, a `scope_kind` whose `ns` fails `^[a-z][a-z0-9_-]*$`, a `resolved`/`dismissed` loop without `resolved_at`, an `open` loop with `resolved_at`, and each provenance/resolution mismatch.
- `isOpenLoopStatusTransition` returns `true` for exactly the two `open → …` edges and `false` for the other seven pairs; `transitionOpenLoopStatus` returns the input unchanged in memory, sets `status` and `resolved_at` on the result, and returns an error for a refused edge.
- A host without the owning Pack round-trips the loop verbatim through the module preserve helpers.
- No `check` response, `Finding.kind`, `Relation.relation_type` or assemble ranking field is introduced for loops, and no helper decides that a loop is resolved.

## Risks

- Status is only as current as the last write; a discharged loop that nobody closed is still recalled as open. The product owns closing, and the protocol deliberately supplies no inference to do it.
- Three Packs can each carry loops, so one narrative commitment may exist as several records on several holders. The scope kind tells a reader which; the protocol does not deduplicate across holders.
- The research baseline does not isolate the open-loop effect, so a product that makes recall conditional should measure it rather than assume the bundled result transfers.
