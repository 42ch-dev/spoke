# ADR: Narrative mental state as three independently adoptable authority-domain Packs

Status: proposed — Pack boundaries, versioning and manifest discovery are settled in direction; no Pack schema, handbook table or manifest member exists yet
Date: 2026-12-02

## Problem

The structured narrative mental state described by the research baseline is a seven-family, forty-slot taxonomy with text slots and structured slots side by side (arxiv `2611.16223v3`). SPOKE today has one open nine-field `modules.mental` vocabulary on a single holder (`.agents/specs/domain-profiles/domain-profile-mental-state.md`), which covers a participant's own facets and nothing for what two participants share or what a group holds.

The tempting response is one forty-slot object: a `narrative_mental_state` schema that every narrative host adopts whole. That fails on three counts. It mixes authority domains — a participant's profile, a pair's state and a group's state have different holders, and the family rule is that current authority is the holder's entry (`2026-11-07-spoke-cognition-family.md` § Authority and ownership). It makes adoption all-or-nothing for hosts that need only a participant profile. And freezing forty slots into one closed schema is exactly what the `modules` decision deferred: "freezing a specific inner field table into schema is a separate, later decision when consumers need a closed dialect" (`2026-07-30-extension-modules-placement.md`).

The taxonomy is also only partially supported as evidence. The paper does not isolate a relation primitive, and it reports no cost compression for the proposal. Public Mindcore at commit `6adc565a` (`.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md` in that repository) defines no psychometric profile, velocity tier or layered kernel record; those terms are not requirements and this record does not import them.

## Proposal

**Three Packs, three authority domains, three carriers.**

| Pack | Carrier | Holder | Owns |
|---|---|---|---|
| Participant | `modules.mental` (existing nine fields) | User, avatar or role entry — each a separate holder | The holder's own facets: identity, beliefs summary, attention, goals, intentions, emotions, dispositions, norms, constraints |
| Dyadic | `modules.relational` (new, `2026-12-02-relational-state-carrier.md`) | One participant of the pair | State between this holder and one named counterpart |
| Shared | `modules.shared` (new) | Group or world entry | State the group or world holds together |

Each Pack owns only its authority domain. No Pack writes another Pack's carrier, and no second authority appears beside the holder modules: `MindState` remains derivative and `modules.cognition.records` remains the Belief authority.

**Participant is a profile over the existing carrier.** Participant slots are the nine existing field names. A field value is either the legacy scalar/array/object form or, when structured, slot items under `2026-12-02-mental-slot-item-identity.md`. User, avatar and role are separate holder entries; no `subject_plane` enum is introduced. The holder's kind is expressed by `CognitionReference.kind`, the open `Subject.kind` of `.agents/specs/memory/spoke-memory.md` §6.3, and `entry_type`.

**Known and unknown slots.** Each Pack schema defines the semantics of its known slot keys: name, whether the slot is text or structured, and the structured item shape. Any other key in the carrier is an extension slot: it round-trips verbatim under the existing `ModuleMap` preserve rule and is never validated, stripped or interpreted. A host that meets an unknown slot answers as if it were opaque data.

**Independent versioning.** Each Pack carries its own version. Additive optional slot definitions are non-breaking within a version; a semantic change to a known slot — changing what it means, its item shape or its holder — bumps the Pack version. Packs version independently; Participant may reach version 2 while Dyadic stays at 1.

**Reference Bundle.** The forty-slot topology is a *Reference Bundle*: a named composition of the three Packs that documents how the taxonomy's families map onto Pack slots. It is a composition, not a schema; no monolithic forty-slot object exists on the wire, and adopting the Bundle means adopting the three Packs it names.

**Manifest discovery.** `HostCapabilityManifest` gains an optional member:

```json
"module_packs": { "participant": ["1"], "dyadic": ["1"], "shared": ["1"] }
```

Keys are Pack ids, values are the Pack versions the host serves. `narrative-modules` remains the broad capability gate for the bag; `module_packs` says which Pack dialects inside it the host interprets. A host without `module_packs` still round-trips the carriers. Manifest `extensions` must not duplicate this member.

**Cross-Pack references are explicit and non-adoptive.** A slot item may name an item in another Pack by `(holder entry_id, pack, slot, item_key)`. A reference is data: it does not make the referencing host adopt the referenced Pack, is not resolved by the protocol, and round-trips unchanged on a host that does not serve the referenced Pack.

**Profile metadata is Pack metadata.** `psychometric_profile` and `velocity_tier` are optional open-string metadata on a Participant profile, with product-assigned vocabulary. They are not core enums, not protocol damping semantics, and not imported from Mindcore.

## Alternatives considered

- **One monolithic forty-slot `narrative_mental_state` schema.** Rejected. It merges three authority domains under one object, forces whole-set adoption, and closes an inner table that the placement decision kept open until consumers prove stability.
- **Put dyadic and shared state under `extensions.<product>`.** Rejected by the placement authority: a shared functional name cannot own namespace exclusivity and reads as a product id (`2026-07-30-extension-modules-placement.md`).
- **One Pack version shared by all three.** Rejected. A semantic change to one Pack would force every host to re-negotiate all three; independent versions let a host adopt Participant 2 with Dyadic 1.
- **Advertise Pack support as new capability flags (`narrative-participant`, …).** Rejected. `narrative-modules` already gates the bag; per-Pack flags would advertise Pack adoption twice and drift from the versioned `module_packs` member, which also carries the version a flag cannot.
- **A closed `subject_plane` enum (`user`, `avatar`, `role`, …).** Rejected. The holder kind is already expressible by open existing vocabulary; a closed enum would make every new holder kind a protocol revision.
- **Unknown slots reject or are dropped.** Rejected. The bag's round-trip guarantee is what allows independent evolution; dropping an unknown slot silently loses another host's data.
- **Treat Mindcore's profile, velocity and kernel terms as protocol requirements.** Rejected. They are absent from public Mindcore at `6adc565a` and unverified; presenting them as requirements would import another product's private model.

## Acceptance criteria

- `module_packs` is an optional manifest member; a manifest without it validates unchanged, and a manifest whose `extensions` repeats the same keys is rejected by the existing no-duplication rule.
- A Participant, Dyadic and Shared carrier each validate against their own Pack schema at version 1; an unknown slot key in any carrier survives a TypeScript and Rust preserve round-trip byte-identically.
- Adding an optional slot definition to a Pack schema keeps version 1 documents valid; a changed item shape on a known slot is refused at the old version and accepted only at the bumped version.
- A cross-Pack reference on a host that does not declare the referenced Pack round-trips unchanged and produces no error.
- No schema, type or object named `narrative_mental_state` exists; no `subject_plane`, `psychometric_profile` enum or `velocity_tier` enum exists in core; `narrative-modules` remains the only bag flag.
- The placement authority, data-model dialect table and mental-state handbook list `modules.relational` and `modules.shared` with their holders.

## Risks

- Known-slot semantics live in Pack schemas rather than in core, so two hosts on the same Pack version can still disagree on an extension slot; convergence is a handbook duty, as it already is for `modules.*`.
- The Reference Bundle's forty slots are a documentation composition; a host that claims Bundle conformance must be checked against all three Pack versions it names, and a Bundle that pins mismatched versions needs its own identity.
- `psychometric_profile` and `velocity_tier` with product-assigned vocabulary are not comparable across products; a product that compares them must own that comparison.
- The paper does not isolate the relation primitive, so the Dyadic and Shared Packs are justified by authority domain, not by a measured effect.
