# ADR: Narrative mental state as three independently adoptable authority-domain Packs

Status: proposed — Pack boundaries, slot inventory, stored versioning and manifest discovery are settled in direction; no Pack schema, handbook table or manifest member exists yet
Date: 2026-12-02

## Problem

The structured narrative mental state described by the research baseline is a seven-family, forty-slot taxonomy with text slots and structured slots side by side (`https://arxiv.org/abs/2611.16223v3`). SPOKE today has one open nine-field `modules.mental` vocabulary on a single holder (`.agents/specs/domain-profiles/domain-profile-mental-state.md`), which covers a participant's own facets and nothing for what two participants share or what a group holds.

The tempting response is one forty-slot object: a `narrative_mental_state` schema that every narrative host adopts whole. That fails on three counts. It mixes authority domains — a participant's profile, a pair's state and a group's state have different holders, and the family rule is that current authority is the holder's entry (`2026-11-07-spoke-cognition-family.md` § Authority and ownership). It makes adoption all-or-nothing for hosts that need only a participant profile. And freezing forty slots into one closed schema is exactly what the `modules` decision deferred: "freezing a specific inner field table into schema is a separate, later decision when consumers need a closed dialect" (`2026-07-30-extension-modules-placement.md`).

The taxonomy is also only partially supported as evidence. The paper does not isolate a relation primitive, and it reports no cost compression for the proposal. Public Mindcore at commit `6adc565a` (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md) defines no psychometric profile, velocity tier or layered kernel record; those terms are not requirements and this record does not import them.

## Proposal

**Three Packs, three authority domains, three carriers, 25 + 10 + 5 slots.**

| Pack | Slots | Carrier | Holder | Owns |
|---|---|---|---|---|
| Participant | 25 | `modules.mental` (existing nine fields) | User, avatar or role entry — each a separate holder | The holder's own facets |
| Dyadic | 10 | `modules.relational` (new, `2026-12-02-relational-state-carrier.md`) | One participant of the pair | State between this holder and one named counterpart |
| Shared | 5 | `modules.shared` (new) | Group or world entry | State the group or world holds together |

Each Pack owns only its authority domain. No Pack writes another Pack's carrier, and no second authority appears beside the holder modules: `MindState` remains derivative and `modules.cognition.records` remains the Belief authority.

**Profile container.** A Pack's slots live inside a *profile container*: an object whose keys are slot names.

| Pack | Where the container sits | One container per |
|---|---|---|
| Participant | The value of one of the nine `modules.mental` fields | Field — a holder may have up to nine Participant containers |
| Dyadic | The `modules.relational` value itself | Holder entry |
| Shared | The `modules.shared` value itself | Holder entry |

A container is *recognized* when it is an object containing at least one known slot key for its carrier and field group, plus the required `pack_version` (below). An object with no known slot key is a **legacy object**: it stays valid, carries no item metadata and is never treated as a Pack container. This is what keeps every existing `modules.mental` value valid.

**Participant Pack: the 25 taxonomy slots over the nine existing fields.** Each of the nine fields is a *slot group*; the Pack defines which taxonomy slots a structured value in that group MAY carry. All 25 are known optional Participant slots: any holder may carry any subset, and the `user.*` (12), `avatar.*` (3) and `role.*` (10) prefixes are taxonomy vocabulary, not a closed subject-plane and not an authorization rule. Nothing is inferred about a holder from which prefixes it carries.

| Field (slot group) | Known slots |
|---|---|
| `identity` | `user.self.view`, `avatar.identity`, `role.identity` |
| `beliefs` | `user.reality.context`, `user.psychology.pattern`, `user.history.significant` (derivative only; Belief authority stays in `modules.cognition.records`) |
| `attention` | `user.preference.experience_focus`, `role.life_pattern` |
| `goals` | `user.goal`, `avatar.goal`, `role.goal` |
| `intentions` | `user.preference.interaction`, `user.support.pattern`, `role.expression_style`, `role.affection_style` |
| `emotions` | `user.preference.tension`, `role.inner_landscape` |
| `dispositions` | `user.preference.life`, `user.preference.story`, `user.preference.relationship`, `role.competence` |
| `norms` | `role.values_principles` |
| `constraints` | `avatar.capability`, `role.background`, `role.social_network` |

**Dyadic Pack: the 10 taxonomy slots** in the `modules.relational` container: `relationship.position`, `relationship.stage`, `relationship.state`, `relationship.framework`, `relationship.turning_point`, `relationship.milestone`, `relationship.significant_contribution`, `relationship.gift`, `relationship.emotional_residue`, `relationship.open_loop`. Every structured item names its counterpart through the `counterparty_entry_id` member that `2026-12-02-relational-state-carrier.md` defines once.

**Shared Pack: the 5 taxonomy slots** in the `modules.shared` container: `memory.emotional_event`, `collective.relationship`, `storyworld.state`, `storyworld.history`, `storyworld.open_loop`.

The Reference Bundle is these 40 slot names at pinned Pack versions. Slot names are fixed by the taxonomy and are not renamed by this record; which field group each Participant slot sits in is this record's mapping and changes only by Pack version bump. Trust, affinity and standing scores are not slots: they are product estimands (`2026-12-02-relational-state-carrier.md`).

**Container, slot value, item.** The container itself is not a slot item and carries no `item_key`, `provenance` or `origin`. Under a known slot key the value is either a text string or a structured slot item under `2026-12-02-mental-slot-item-identity.md` (`item_key`, provenance-or-origin). Unknown keys inside a recognized container are extension slots: they round-trip verbatim under the existing `ModuleMap` preserve rule and are not validated as known slot items.

**Holders without a `subject_plane` enum.** User, avatar and role are separate holder entries; the holder's kind is expressed by `CognitionReference.kind`, the open `Subject.kind` of `.agents/specs/memory/spoke-memory.md` §6.3, and `entry_type`. The slot prefixes do not stand in for any of these.

**Stored Pack version.** Every recognized container carries required `pack_version: integer` — on each Participant per-field container, and on the module-level Dyadic and Shared containers.

- A container with known slot keys but no `pack_version` is invalid.
- A container whose `pack_version` names a Pack version the host serves is read with that version's schema.
- A container whose `pack_version` the host does not serve refuses with `invalid_input`, `details.reason = "unsupported_pack_version"`, `details.pack` (the Pack id) and `details.version` (the integer). The host never guesses a nearby version, never falls back to another version's schema and never treats the container as a legacy object.
- A legacy object (no known slot key) is valid regardless of any other member it carries.

**Independent versioning.** Each Pack carries its own version. Additive optional slot definitions are non-breaking within a version; a semantic change to a known slot — changing what it means, its item shape or its holder — bumps the Pack version. Packs version independently; Participant may reach version 2 while Dyadic stays at 1. A slot moving between Packs is a version bump on both.

**Reference Bundle.** The forty-slot topology is a *Reference Bundle*: a named composition of the three Pack schemas at pinned versions (25 + 10 + 5) that documents how the taxonomy's seven families map onto Pack slots. It is a composition, not a schema; no monolithic forty-slot object exists on the wire, and adopting the Bundle means adopting the three Packs it names at the versions it pins.

**Manifest discovery.** `HostCapabilityManifest` gains an optional member:

```json
"module_packs": { "participant": ["1"], "dyadic": ["1"], "shared": ["1"] }
```

Keys are Pack ids, values are the Pack versions the host serves; the values are exactly the `pack_version`s the host will read. `narrative-modules` remains the broad capability gate for the bag; `module_packs` says which Pack dialects and versions inside it the host interprets. A host without `module_packs` still round-trips the carriers and refuses no container on version grounds, because it interprets none. The existing rule "manifest `extensions` MUST NOT duplicate `roles`, `capabilities`, or `namespaces`" (`spoke-data-model.md` lines 132–139) does not name `module_packs`; this record proposes extending that rule to cover it so Pack support is stated in one place.

**Cross-Pack references are explicit and non-adoptive.** A slot item may name an item in another Pack by `(holder entry_id, pack, slot, item_key)`. A reference is data: it does not make the referencing host adopt the referenced Pack, is not resolved by the protocol, and round-trips unchanged on a host that does not serve the referenced Pack.

**Profile metadata is Pack metadata.** `psychometric_profile` and `velocity_tier` are optional open-string metadata on a Participant profile, with product-assigned vocabulary. They are not core enums, not protocol damping semantics, and not imported from Mindcore.

## Alternatives considered

- **One monolithic forty-slot `narrative_mental_state` schema.** Rejected. It merges three authority domains under one object, forces whole-set adoption, and closes an inner table that the placement decision kept open until consumers prove stability.
- **Participant Pack as just the nine existing fields.** Rejected. Nine unstructured fields cannot carry the twenty-five participant slots the taxonomy separates, so hosts would stuff several slots into one free-form value and no other host could address one of them.
- **Participant Pack as new keys beside the nine fields.** Rejected. `MentalFieldMap` is itself an open map, so a sibling key would validate; the reasons to keep profile slots inside the existing fields are that the settled nine-field vocabulary is what hosts and the mental-state handbook already share, and `MindDelta.path` is rooted at `/modules/mental/<field>` — a slot outside any field would have no permitted pointer root.
- **Make the whole field value a slot item.** Rejected. The field value is the container for several slots; giving it an `item_key` and provenance would pretend a group of twenty-five-or-fewer facts is one fact, and legacy objects would suddenly need item metadata to stay valid.
- **Infer Pack version from the manifest alone.** Rejected. A manifest says what a host serves, not what a writer meant; without a stored version a reader could apply version 2 semantics to version 1 data silently.
- **Treat a container at an unserved version as a legacy object.** Rejected. It would silently skip validating known slots the host does recognise, which is the silent-fallback the family refuses everywhere else.
- **Put dyadic and shared state under `extensions.<product>`.** Rejected by the placement authority: a shared functional name cannot own namespace exclusivity and reads as a product id (`2026-07-30-extension-modules-placement.md`).
- **One Pack version shared by all three.** Rejected. A semantic change to one Pack would force every host to re-negotiate all three; independent versions let a host adopt Participant 2 with Dyadic 1.
- **Advertise Pack support as new capability flags (`narrative-participant`, …).** Rejected. `narrative-modules` already gates the bag; per-Pack flags would advertise Pack adoption twice and drift from the versioned `module_packs` member, which also carries the version a flag cannot.
- **A closed `subject_plane` enum (`user`, `avatar`, `role`, …).** Rejected. The holder kind is already expressible by open existing vocabulary; a closed enum would make every new holder kind a protocol revision.
- **Unknown slots reject or are dropped.** Rejected. The bag's round-trip guarantee is what allows independent evolution; dropping an unknown slot silently loses another host's data.
- **Treat Mindcore's profile, velocity and kernel terms as protocol requirements.** Rejected. They are absent from public Mindcore at `6adc565a` and unverified; presenting them as requirements would import another product's private model.

## Acceptance criteria

- `module_packs` is an optional manifest member; a manifest without it validates unchanged, and a manifest whose `extensions` repeats its Pack ids or versions is rejected by the extended no-duplication rule.
- The Participant, Dyadic and Shared Pack schemas define exactly the 25, 10 and 5 taxonomy slots named above and no others; the Reference Bundle names all three at pinned versions and lists the same 40 slot names. Every one of the 25 Participant slots is a known slot on every holder: a holder carrying `user.*`, `avatar.*` and `role.*` slots together validates with none of them treated as extension slots.
- A legacy `modules.mental.identity` object with no known slot key, with or without other members, validates unchanged and is not asked for `item_key`, `provenance`, `origin` or `pack_version`; the same holds for a legacy `modules.relational` or `modules.shared` object.
- A container with at least one known slot key and a `pack_version` the host serves validates; the same container without `pack_version` is rejected; the same container with a `pack_version` the host does not serve is refused with `invalid_input`, `details.reason = "unsupported_pack_version"`, and `details.pack` / `details.version` naming the Pack and integer, and no slot is validated or interpreted.
- A recognized container itself carries no `item_key`; a structured value under a known slot key without `item_key` or without `provenance`/`origin` is rejected; a string value under the same key is accepted.
- An unknown key inside a recognized container survives a TypeScript and Rust preserve round-trip byte-identically and is not validated as a slot item.
- Adding an optional slot definition to a Pack schema keeps version 1 documents valid; a changed item shape on a known slot is refused at the old version and accepted only at the bumped version.
- A cross-Pack reference on a host that does not declare the referenced Pack round-trips unchanged and produces no error.
- No schema, type or object named `narrative_mental_state` exists; no `subject_plane`, `psychometric_profile` enum or `velocity_tier` enum exists in core; `narrative-modules` remains the only bag flag.
- The placement authority, data-model dialect table and mental-state handbook list `modules.relational` and `modules.shared` with their holders and the slot groups.

## Risks

- Known-slot semantics live in Pack schemas rather than in core, so two hosts on the same Pack version can still disagree on an extension slot; convergence is a handbook duty, as it already is for `modules.*`.
- Recognition is by known slot key, so a writer that uses only extension slots produces a legacy object that no Pack validator inspects. That is the price of keeping legacy values valid; a writer that wants Pack validation includes at least one known slot and a `pack_version`.
- `pack_version` is per container, so a Participant holder can carry different versions on different fields. A reader validates each container on its own; a product that wants one version per holder enforces that in its write policy.
- A Participant slot mapped to the wrong field group would be a Pack version bump to correct; the slot names themselves do not change.
- `psychometric_profile` and `velocity_tier` with product-assigned vocabulary are not comparable across products; a product that compares them must own that comparison.
- The paper does not isolate the relation primitive, so the Dyadic and Shared Packs are justified by authority domain, not by a measured effect.
