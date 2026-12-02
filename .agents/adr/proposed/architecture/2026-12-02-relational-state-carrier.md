# ADR: Dyadic state is a holder-owned `modules.relational` dialect

Status: proposed — the carrier, its authority domain and its placement are settled in direction; no schema row, handbook table or preserve rule lists it yet
Date: 2026-12-02

## Problem

Narrative hosts need to say what two participants are to each other inside a story: a debt between two characters, an unfinished argument, who holds the upper hand in a scene. Today that state has three wrong homes and no right one.

- `Relation` is a directed edge between two KnowledgeEntries with an open `relation_type` and open `metadata` (`.agents/specs/protocol/spoke-data-model.md` lines 722–735). It is a graph object with its own OCC and its own `relate` op; putting the evolving state of a dyad on the edge would make every change to "how things stand between them" a graph rewrite, would give the edge a temporal and attribution structure it does not have, and would force products to diff edges to recover history.
- `modules.mental` is holder-scoped: the nine open fields describe one holder (`.agents/specs/domain-profiles/domain-profile-mental-state.md` § `modules.mental`). Dyadic state is about a pair, and storing "what A thinks of B" there makes B's side invisible and symmetrical facts unexpressible.
- `extensions.<product>` is private by construction: a shared functional name cannot own namespace exclusivity (`.agents/adr/implemented/architecture/2026-07-30-extension-modules-placement.md`), so two hosts cannot converge on one layout for the same dyad.

The placement authority already names the rule that decides this: "a cross-product functional dialect uses `modules.*`" (`.agents/specs/extensions/spoke-extension-modules.md` lines 74–80). What is missing is the dialect.

## Proposal

Add a holder-owned functional dialect `modules.relational` on `KnowledgeEntry`, under the existing `narrative-modules` bag flag, with no new capability flag.

**Authority domain.** `modules.relational` on entry `A` holds dyadic state in which `A` is one of the two participants, written from `A`'s side: what `A` owes or is owed, how `A` regards the pair, what is open between them. Each item names its counterpart by the counterpart's holder `entry_id`. Each participant holds its own half; the two halves are separate authority and the protocol never merges, averages or requires them to agree. A fact the pair holds in common and neither participant owns alone is not dyadic state; it is collective state (below).

**Collective state stays on a group holder.** State that belongs to a group, a scene or the world — group mood, a shared secret, a world condition — lives on the group's or world's own KnowledgeEntry, because a holder may be an individual or a group (`2026-11-07-spoke-cognition-family.md` § Authority and ownership) and the entry already has `entry_type` as its open ontology label. A separate group-state object would need its own identity, revisions, authorization and history surface to express what a holder entry already carries. This record creates no such object; a future record may justify one only with a requirement that a group holder cannot meet.

**What stays where it is.**

| Concern | Home | Unchanged because |
|---|---|---|
| Graph edges between entries | `Relation` | An edge is a typed link with OCC; it is not state and has no attribution |
| Trust, affinity, standing scores | Product estimands | A score is a model output; carrying it as protocol data would imply a shared estimator the family refuses to supply (`2026-11-07-spoke-cognition-family.md` § Semantic decisions: "task success, extraction confidence and product predictions are separate product estimands") |
| Attributable beliefs about the counterpart | `modules.cognition.records` | A belief is a completed assessment with mandatory `q`; `modules.relational` items reference beliefs by `CognitionReference`, never restate them |
| Group/world state | Group or world holder entry | See above |

**Inner shape.** Items follow the slot-item identity rules of `2026-12-02-mental-slot-item-identity.md` (`item_key`, provenance-or-origin) and may carry the lineage and validity members of `2026-12-02-cognition-supersession-and-scope.md`. Known slots over this carrier are defined by the Dyadic Pack, which builds on this record; this record fixes the carrier and its authority domain only.

**Round-trip.** `modules.relational` is an open dialect like `modules.mental`: adapters that skip `mergeModuleMaps` / `preserveModuleMaps` lose it, and a host without the Dyadic Pack preserves it verbatim without interpreting it.

## Alternatives considered

- **Carry dyadic state on `Relation.metadata`.** Rejected. It conflates a graph edge with attributed, revisable state; gives one object two lifetimes; makes symmetric facts impossible because an edge has a direction; and bypasses the holder-side authority rule that current state lives on the holder's entry.
- **Store the dyad on each participant's `modules.mental`.** Rejected. It works for "A's feeling toward B" but not for obligations, balances or shared history, and it hides the counterpart behind a free-form value instead of a reference.
- **A standalone `Dyad` wire object with its own port and op.** Rejected at this time. It would add a persistence family, OCC surface, history receiver and authorization model to express what two holder-owned module values express, and no requirement shows a pair that is not anchored in its participants. It is the option to revisit if collective state outgrows the group holder.
- **Put trust and affinity on the wire as protocol numbers.** Rejected. They are product estimands; a protocol field would invite cross-product comparison of incomparable estimators and contradict the family's rule that no cross-estimand arithmetic is inferred (data contract line 138).
- **`extensions.<product>`.** Rejected by the placement authority: a shared functional name under `extensions` is a category error.
- **A new capability flag such as `narrative-relational`.** Rejected. Which Packs a host interprets is discoverable through the manifest member the Pack record defines; a second flag would advertise the same fact twice and drift.

## Acceptance criteria
- `modules.relational` appears in the placement role table and quick reference of `spoke-extension-modules.md`, in the dialect table of `spoke-data-model.md` § Modules, and in the mental-state handbook; its capability is `narrative-modules` only.
- A KnowledgeEntry carrying `modules.relational` round-trips through the TypeScript and Rust preserve helpers byte-identically on a host that declares no Dyadic Pack.
- An item whose counterpart reference names the holder's own `entry_id` is rejected by the pure validator.
- No schema, port or operation named `dyad`, `Dyad` or a trust, affinity or standing field is introduced; `Relation` schema and `relate` op are unchanged.

## Risks

- Two halves of one dyad can disagree and the protocol will not reconcile them. This is the same trade the family makes for beliefs; the cost is borne by the reading product.
- Naming the counterpart by bare `entry_id` rather than a namespaced reference is deliberate because both halves are KnowledgeEntries in one scope, but a product that stores participants across scopes must qualify the reference itself.
- Collective state on a group holder inherits the holder's disclosure rules, so a shared secret is as visible as the group entry. Products that need finer disclosure keep that item in `extensions.<product>` until a requirement justifies more.
- A counterpart entry that is deleted or merged leaves a dangling reference. The protocol does not resolve it; a product checker may report it as a `Finding`, and the holder's half is retained as authority until the holder rewrites it.
