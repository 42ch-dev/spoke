# ADR: Versioned Pack discovery in the host capability manifest

Status: proposed — Pack ids and integer versions must be advertised and negotiated between hosts; no manifest member, reader or router implements them
Date: 2026-12-02
Scope: host manifest Pack declaration and multi-peer router composition for the three Narrative Packs

## Problem

The three Narrative Pack schemas select a container schema by its stored `pack_version`, and validation refuses a version the host does not serve. Today the set of served versions is supplied by the validation caller and never appears on the wire: a host can interpret Participant 1 and Dyadic 1, but another host cannot discover that, and a multi-peer router cannot compose Peers by the dialects they serve.

`narrative-modules` says only that a host accepts the `modules` bag. It is a broad capability gate, not a statement of which Pack dialects or versions live inside it, so it cannot answer the question a sender has before writing a container. Per-Pack capability flags would say a Pack is supported but carry no version, and a version is what a reader selects a schema by.

The alternative of leaving discovery out of band worked while one host validated its own data. It fails as soon as two hosts exchange containers: the sender cannot know which stored versions the receiver reads, the receiver cannot state which ones it refuses rather than silently preserves, and router composition by dialect has no input.

## Proposal

`HostCapabilityManifest` gains an optional member:

```json
"module_packs": { "participant": [1], "dyadic": [1], "shared": [1] }
```

- Keys are Pack ids; values are **integer** arrays naming the Pack versions the host serves. Each entry is an integer exactly equal to a stored `pack_version` value: no string form, no conversion and no prefix match is performed when comparing a manifest version with a container's `pack_version`.
- `narrative-modules` remains the broad capability gate for the bag; `module_packs` says which Pack dialects and versions inside it the host interprets, and the `unsupported_pack_version` refusal applies only to a Pack the host lists there.
- A Pack the member does not list, and a manifest without the member, promise nothing: a recognized container of that Pack is preserved verbatim and refused on no version ground, which is the existing opted-out behavior.
- The existing rule "manifest `extensions` MUST NOT duplicate `roles`, `capabilities`, or `namespaces`" (`.agents/specs/protocol/spoke-data-model.md` § HostCapabilityManifest (host collaboration)) is extended to cover `module_packs`, so Pack support is stated in one place.
- The validation context's `declared_packs` is built from this member by the host adapter: a Pack absent from `module_packs` maps to an empty version array, and when the manifest member itself is absent all three Packs map to empty arrays. The resulting context always contains all three keys, so the validator's explicit opt-out (an empty array for a Pack) stays reachable without treating a missing context key as one. Validation itself reads no manifest.
- Multi-peer router composition reads the member when it composes Peers by the Pack dialects they serve.

## Alternatives considered

- **Per-Pack capability flags (`narrative-participant`, `narrative-dyadic`, `narrative-shared`).** Rejected. They advertise Pack adoption twice, once as a flag and once as a versioned member, and a flag cannot say which stored version the host reads.
- **String versions such as `"1"` or `"v1"` in the manifest.** Rejected. Stored `pack_version` is an integer; a second representation would need a conversion rule and would invite `"1"` ≠ `"01"` disagreements. Integers on both sides compare by equality.
- **Make `module_packs` required on every manifest.** Rejected. A host that interprets no Pack would have to declare an empty map, and every existing manifest would become invalid for a member that promises nothing.
- **Infer served versions from the containers a host has already accepted.** Rejected. Observation is not declaration: a host that received version 2 data once has not stated that it reads version 2, and a sender cannot rely on it.
- **Keep negotiation permanently out of band.** Rejected. Two hosts exchanging containers need a wire statement, and router composition by dialect has no other input; out-of-band agreement also cannot be validated or replayed.
- **Put Pack declarations under `extensions.<product>`.** Rejected. A shared functional name cannot own namespace exclusivity, and it would create a second discovery channel beside the manifest that every router would have to know.
- **Declare versions only on the container and let the reader guess.** Rejected. A stored version says what a writer meant, not what a reader serves; guessing nearby versions is the silent fallback the Pack decision refuses.

## Acceptance criteria

- A manifest without `module_packs` validates unchanged; a manifest with it validates only when every value is an array of integers.
- A manifest with a non-integer version value is rejected, and a manifest whose `extensions` repeats its Pack ids or versions is rejected by the extended no-duplication rule.
- Integer equality is exact: `1` matches a stored `1`, while `"1"` and any prefix spelling do not.
- A declared Pack version list drives `unsupported_pack_version` for a recognized container at a version it omits; a Pack absent from the member, or a member absent from the manifest, preserves the container verbatim and refuses nothing on version grounds.
- No new capability flag is introduced; `narrative-modules` remains the only bag gate.
- Multi-peer router composition reads `module_packs` and composes Peers by the Pack dialects and versions they serve, with no provider-specific field.

## Risks

- Advertised support is a claim, not proof: a host can list a version its validator does not implement, and the member cannot check that. The cost is borne by the sender that trusts it, and a conformance check remains a product or test duty.
- The version list must be maintained across releases; a stale list either refuses readable data or advertises a version the host no longer reads.
- A partially declared host (for example, Participant declared and Dyadic not) silently preserves Dyadic containers, so a sender can mistake preservation for support. The declaration is the only signal, and the bag's round-trip guarantee keeps the alternative safe.
- Older peers ignore the member and negotiate out of band, so a mixed-version exchange can still disagree until both sides implement it.
- Extending the manifest no-duplication rule touches an existing validated surface; a manifest that legitimately repeated a Pack id in `extensions` before this member existed becomes invalid.
