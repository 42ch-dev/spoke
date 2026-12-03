# ADR: Versioned Pack discovery in the host capability manifest

Status: proposed — the member, the router composition, the per-peer routing and the older-peer reject are decided; no manifest member, reader or router implements them yet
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

**Member shape and exactness.**

- Only the three Narrative Pack ids `participant`, `dyadic` and `shared` are allowed as keys; the schema refuses any other key. Each key is optional, so a partial member such as `{ "participant": [1] }` is valid. Values are arrays of exact integers in `[0, 2^53-1]` naming the Pack versions the host serves; negatives, non-integers and larger values are refused by the schema. An empty array is that host's explicit opt-out for the Pack.
- Each entry is an integer exactly equal to a stored `pack_version` value: no string form, no conversion and no prefix match is performed when comparing a manifest version with a container's `pack_version`.
- `narrative-modules` remains the broad capability gate for the bag; `module_packs` says which Pack dialects and versions inside it the host interprets, and the `unsupported_pack_version` refusal applies only to a Pack the host lists there.
- Only an omitted Pack key, an explicit empty array, or a manifest without the member opts a Pack out: a recognized container of that Pack is preserved verbatim and refused on no version ground, which is the existing opted-out behavior. A Pack declared with a non-empty served-version list is not opted out: a recognized container of that Pack whose stored `pack_version` passes the schema-version gate but is not listed is refused with `unsupported_pack_version`. A stored `pack_version` outside the gate never raises `unsupported_pack_version`: it follows the Pack-validation profile, `invalid_pack_version` on a declaring host or verbatim preservation on an opted-out host.
- The validation context's `declared_packs` is built from this member by the host adapter: a Pack absent from `module_packs` maps to an empty version array, and when the manifest member itself is absent all three Packs map to empty arrays. The resulting context always contains all three keys, so the validator's explicit opt-out (an empty array for a Pack) stays reachable without treating a missing context key as one. Validation itself reads no manifest.

**One declaration channel.**

- The existing rule "manifest `extensions` MUST NOT duplicate `roles`, `capabilities`, or `namespaces`" (`.agents/specs/protocol/spoke-data-model.md` § HostCapabilityManifest (host collaboration)) is extended to cover `module_packs`, so Pack support is stated in one place.
- The restatement test is shape-based: an `extensions.<ns>.<key>` value restates `module_packs` when it is a non-empty JSON object whose every key is one of the three Pack ids and whose every value is an array of integers. One such value rejects the manifest whether or not it carries `module_packs`. An empty object, an object with any non-Pack key, a non-integer-array Pack value, an array, a scalar and deeper nesting are accepted.
- Enforcement is a focused pure helper, `narrativePacksFromManifest` / `narrative_packs_from_manifest`, not the schema and not the spec alone. It runs the duplication check first — rejecting with `INVALID_INPUT`, `details.reason = "duplicate_module_packs"`, `details.field = "extensions"` and `details.namespace` / `details.key` naming the first restatement in sorted namespace, then sorted member-key order, both by UTF-8 byte order (the ordering the `peer_id` tie-break uses; the comparator is stated in `.agents/specs/protocol/spoke-data-model.md` § Module packs) — and only then maps `declared_packs`, copying the three arrays exactly.

**Composed-peer semantics: union.**

The composed `module_packs` of a multi-peer router is a per-Pack, per-integer-version **union** over the connected peers' cached authenticated manifests, deduplicated and sorted ascending. A Pack with no version is omitted and the member is omitted when no Pack survives; a peer without the member contributes nothing and suppresses nothing. The composed view is a discovery summary with the same standing as the `capabilities`, `roles` and `namespaces` unions: an entry states that at least one connected peer lists it, and the view is never a routing input.

**Per-peer request routing: one terminal exact-version filter.**

A `port.knowledge.put` request derives its `(Pack, version)` requirement from the recognized Narrative Pack containers it carries: each one whose stored `pack_version` passes the schema-version gate contributes a pair; a recognized container with a stored version outside the gate (for example `pack_version: 0`) contributes nothing.

When the requirement is non-empty, selection adds one hard filter: a peer is eligible only when its cached authenticated manifest lists, under `module_packs`, every pair by exact integer equality. The filter is terminal: when no candidate survives, the router returns the existing terminal `no_capable_peer` reject and never retries another peer. A peer whose manifest lacks the member is undeclaring: never eligible for a requirement-bearing request and unaffected for every other one. When the requirement is empty, selection is the baseline router's and the selected peer's validator owns the refusal (`invalid_pack_version`) or opted-out preservation. Read operations are not constrained, because returning a stored container is not interpreting it. The requirement derivation, filter order and reject payload are owned by `.agents/specs/adapters/spoke-remote-adapter.md`.

**Older peers: reject, fail-closed.**

The manifest schema is closed. A receiver that validates the hello against it rejects a manifest carrying a member it does not know; the handshake fails and no session is established. No ignore rule and no compatibility shim is introduced for this member, matching the mixed-version policy of `protocol_version`. The sender never trims its manifest, so declaring `module_packs` is a host configuration decision with a stated cost (see § Risks).

## Alternatives considered

**Member shape.**

- **Per-Pack capability flags (`narrative-participant`, `narrative-dyadic`, `narrative-shared`).** Rejected. They advertise Pack adoption twice, once as a flag and once as a versioned member, and a flag cannot say which stored version the host reads.
- **String versions such as `"1"` or `"v1"` in the manifest.** Rejected. Stored `pack_version` is an integer; a second representation would need a conversion rule and would invite `"1"` ≠ `"01"` disagreements. Integers on both sides compare by equality.
- **Make `module_packs` required on every manifest.** Rejected. A host that interprets no Pack would have to declare an empty map, and every existing manifest would become invalid for a member that promises nothing.
- **Infer served versions from the containers a host has already accepted.** Rejected. Observation is not declaration: a host that received version 2 data once has not stated that it reads version 2, and a sender cannot rely on it.
- **Keep negotiation permanently out of band.** Rejected. Two hosts exchanging containers need a wire statement, and router composition by dialect has no other input; out-of-band agreement also cannot be validated or replayed.
- **Put Pack declarations under `extensions.<product>`.** Rejected. A shared functional name cannot own namespace exclusivity, and it would create a second discovery channel beside the manifest that every router would have to know.
- **Declare versions only on the container and let the reader guess.** Rejected. A stored version says what a writer meant, not what a reader serves; guessing nearby versions is the silent fallback the Pack decision refuses.
- **Unbounded integers.** Rejected. A stored `pack_version` is gated `[1, 2^53-1]`, so a negative or larger advertisement can never match a requirement; moreover the validator context types are unfit for it: Rust `u64` cannot represent a negative advertisement, while TypeScript `number` can represent `-1` but cannot guarantee exactness across an unbounded integer domain.

**No-duplication enforcement.**

- **Schema-only.** Rejected. Draft-07 would need nested `not` over `propertyNames`, codegen behavior for that shape is unverified, and the existing no-duplication rule deliberately stays out of the schema.
- **Spec-only.** Rejected. The acceptance criterion promises rejection, and a MUST without an executable check is not testable.
- **Key-name match only (`extensions.<ns>.module_packs`).** Rejected; it misses a restatement under any other member name.
- **Any-depth recursion.** Rejected; it interprets opaque product JSON without bound.
- **Value equality with the manifest's own member.** Rejected; it would let a restatement pass whenever the manifest omits the member, which is the second-channel case the rule exists for.

**Composed-peer semantics.**

- **Intersection per Pack and version.** Rejected. One undeclaring peer — an older peer or an opted-out peer — would empty every Pack in the view, and it would add a second aggregation rule inside one synthesized manifest. Intersection would be right only if the composed view were a promise that any selected peer serves; routing makes that promise per request instead.

**Per-peer request routing.**

- **Collect every `pack_version` without recognition.** Rejected. The validator preserves an unrecognized container on no version ground, so an unrecognized version must not constrain selection either.
- **Retry the next eligible peer after a runtime version refusal.** Rejected. It contradicts the frozen no-alternate-retry policy and masks a false manifest: the authenticated manifest already established eligibility, so a runtime `unsupported_pack_version` after selection means the manifest is stale or false.
- **Constrain read operations.** Rejected. Returning a stored container is not interpreting it.

**Older-peer behavior.**

- **Ignore the unknown member under an explicit compatibility rule.** Rejected. An ignoring receiver drops the member from its cached manifest, maps the sender to the all-empty `declared_packs` and treats a declaring peer as undeclaring — the silent disagreement this ADR refuses. A rejected handshake tells the declaring sender immediately. Changing codegen to tolerate unknown members would contradict the closed schema, would not reach already-shipped Rust peers, and would buy exactly that silent disagreement.

## Acceptance criteria

- A manifest without `module_packs` passes structural schema validation unchanged and stays byte-identical through hello signing and canonicalization; the absent member does not exempt the manifest from the no-duplication helper. A manifest with it passes structural schema validation only when every key is one of the three Pack ids — each key is optional — and every value is an array of exact integers in `[0, 2^53-1]`.
- Integer equality is exact: `1` matches a stored `1`, while `"1"` and any prefix spelling do not.
- A Pack declared with a non-empty served-version list drives `unsupported_pack_version` for a recognized container whose stored `pack_version` passes the schema-version gate but is not listed; a stored `pack_version` outside the gate never raises it and follows `invalid_pack_version`, or opted-out preservation. An omitted Pack key, an explicit empty array, or a member absent from the manifest opts the Pack out, preserving the container verbatim and refusing nothing on version grounds.
- A manifest whose `extensions.<ns>.<key>` value has Pack-declaration shape is rejected with `INVALID_INPUT` and `reason = "duplicate_module_packs"`, whether or not it carries `module_packs`; non-declaration shapes are accepted.
- The host adapter obtains `declared_packs` only through the helper and propagates its reject; pure validation stays manifest-free.
- Composed `module_packs` is the per-Pack, per-integer-version union of the connected peers, with no provider-specific field.
- A `port.knowledge.put` request with a non-empty derived requirement — recognized Pack containers whose stored `pack_version` passes the schema-version gate — selects only peers whose cached manifest lists every requested `(Pack, version)` by exact integer equality; when none does, the router rejects terminally with the existing `no_capable_peer` reject and does not retry. A recognized container with a stored `pack_version` outside the gate contributes no pair, and a request whose requirement is empty selects exactly as the baseline router.
- A hello whose manifest carries `module_packs` fails the handshake against the closed manifest schema without the member; a manifest without the member remains byte-identical through hello signing and canonicalization.
- No new capability flag is introduced; `narrative-modules` remains the only bag gate.

## Risks

- Advertised support is a claim, not proof: a host can list a version its validator does not implement, and the member cannot check that. The cost is borne by the sender that trusts it, and a conformance check remains a product or test duty.
- The version list must be maintained across releases; a stale list either refuses readable data or advertises a version the host no longer reads.
- A partially declared host (for example, Participant declared and Dyadic not) silently preserves Dyadic containers, so a sender can mistake preservation for support. The declaration is the only signal, and the bag's round-trip guarantee keeps the alternative safe.
- **Older peers (fail-closed).** The reject of a hello carrying `module_packs` is enforced by the Rust decoder (`#[serde(deny_unknown_fields)]` on the generated `ConnectHello` manifest) and by schema validation only. The baseline TypeScript hello path performs no schema validation: it accepts the signed hello and caches the manifest with the member present, where the baseline router never reads it. This asymmetry predates the member and applies to every optional manifest member; it is disclosed, not fixed. The cost is concrete: a host that declares `module_packs` cannot establish a session with a baseline Rust peer, and must leave the member off until its peers are upgraded.
- A composed union entry is backed by at least one connected peer but not by every peer; a consumer that needs a per-peer promise reads the per-peer manifests rather than the composed view.
- Extending the manifest no-duplication rule touches an existing validated surface; a manifest that legitimately carried a Pack-declaration-shaped value in `extensions` before this member existed becomes invalid.
