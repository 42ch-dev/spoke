# ADR: Capability-gated knowledge view levels and pinned span hydration

Status: proposed — layer, handle, bare get/list and fail-closed revision contracts are frozen; M4 view delivery and M5 hydration implementation are pending
Date: 2026-12-02

## Problem

A peer that reads knowledge can obtain only a whole KnowledgeEntry: `body` is closed to summary, tags, attributes and computable maps, and an `AssembleEntry` is a slim `{entry_id, entry_type, canonical_name, snippet?}` that says nothing about *how much* of the entry it represents (`.agents/specs/protocol/spoke-data-model.md` lines 552–579, 808–817). A caller browsing a corpus wants a card; a caller deciding what to read wants an outline; only a caller that has chosen wants the text. Today every caller pays for and receives the same shape, or each product invents a view under `extensions.<product>`.

Mindcore's public gap record at commit `6adc565a` defines a set-valued view-level model (`l0`/`l1`/`l2`), pinned handles and a named `VIEW_LAYER_UNSUPPORTED` refusal, carried in extension maps and product tools (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). It is a useful precedent for layer semantics and for the rule that a layer is never silently replaced. It is a product mechanism with its own defaults, and its kernel and cache terms are not requirements here.

## Proposal

**Capability.** A new optional flag `spoke-knowledge-view`, declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership like `spoke-history`. A request that requires it without negotiation takes the existing `capability_missing` dispatch branch with no handler side effects. Baseline conformance is unchanged. The capability name is part of this decision.

**Layer set.** A view request carries an explicit, non-empty *set* of layers; a single layer is a one-element set. Layers are unique and input order has no semantic effect. The response fulfils the requested layers together with their prerequisites: L1 includes L0, so `layers: ["l1"]` is accepted and normalised to canonical `layers: ["l0", "l1"]`; `["l0", "l1"]` in either input order has the same result. Every item is labelled with the canonical layers it carries.

| Layer | Payload responsibility | Contains | Never contains |
|---|---|---|---|
| **L0 card** | Identity and a one-line description for browsing | `entry_id`, `entry_type`, `canonical_name`, `revision`, `summary` when present | Attribute maps, section bodies, source metadata |
| **L1 outline** | Navigation: what the entry contains and how to fetch it | Everything in L0, plus one hydration handle per section/child with its label and byte size | Section text, descendant bodies |
| **L2 span** | The text a handle names, at the version the handle pinned | Text, section id, `revision`, optional byte range and digest | Other sections, metadata the caller did not request |

**Where the request member lives.** The M4 view surface adds `knowledge_view?: { layers: KnowledgeViewLayer[] }` to the knowledge get/list request carriers and to `AssembleRequest`. It is not placed on the shared `Scope`, because `Scope` is also consumed by `check`, and a view set has no meaning for a checker. Baseline `getKnowledgeEntry` / `listKnowledgeEntries` methods keep their existing `KnowledgeEntry` / `KnowledgeEntry[]` return types; M4 adds explicit view methods rather than changing those return types to unions. M3 freezes this contract but does not add `knowledge_view`, view projection or handle production, and does not implement hydration. M4 owns the view request, L0/L1 projection, provider section sourcing and handle production; M5 owns `knowledge.hydrate` L2 delivery and pinned reads.

**Wire shape.** A capability-gated `KnowledgeViewEntry` replaces the full `KnowledgeEntry` as the bare payload on view responses:

```ts
type KnowledgeViewLayer = "l0" | "l1" | "l2";

interface KnowledgeViewRequest {
  layers: KnowledgeViewLayer[]; // non-empty, unique; input order is not semantic
}

interface HydrationHandle {
  entry_id: string;
  revision: number;             // exact integer in [0, 2^53]
  section_id: string;           // non-empty; opaque within (entry_id, revision)
  label: string;                // required, non-empty navigation text
  byte_size: number;            // exact UTF-8 byte length, >= 0
  byte_range?: { start: number; end: number }; // optional half-open UTF-8 [start, end)
  digest?: { algorithm: "sha256"; value: string }; // 64 lowercase hex over section bytes
}

interface KnowledgeViewEntry {                 // L0
  entry_id: string;
  entry_type: string;
  canonical_name: string;
  revision: number;             // required exact integer in [0, 2^53]
  summary?: string;
  layers: ("l0" | "l1")[];     // canonical ["l0"] or ["l0", "l1"]
  outline?: HydrationHandle[]; // present iff "l1" ∈ layers; [] when the entry has no sections
}
```

Under `spoke-knowledge-view`, a knowledge get request carrying `knowledge_view` returns one bare `KnowledgeViewEntry`; a list request returns a bare `KnowledgeViewEntry[]`. There is no wrapper or response discriminator because the caller knows which shape it requested. `summary` copies `KnowledgeEntry.body.summary` verbatim when that member is present and a string; it is not trimmed, coerced or replaced by the assemble `snippet`. `AssembleRequest.knowledge_view` is honoured on `assemble` by optional members on each `AssembleEntry` — `revision?`, `summary?`, `layers?`, `outline?` — with the same meanings as above; an assemble delivers L0 and L1 only. A packet is byte-identical to today's only when neither `spoke-knowledge-view` nor `spoke-assemble-exclusion` is negotiated and no view is requested. L2 is never returned by a list, get or assemble; it is returned only by hydration.

**Candidate revision requirement.** `KnowledgeEntry.revision` remains optional in the data model for baseline compatibility. Every authorized candidate adapted to a capability-gated knowledge-view response must carry a concrete revision. An absent revision rejects the whole operation with no successful entry/list and no partial result; the host never synthesizes revision `0`, treats absence as a wildcard, silently omits the candidate or returns an unversioned entry.

| Boundary | Required absent-revision result |
|---|---|
| Local builder/orchestrator | `SpokeResult` reject `INVALID_PACKET_INPUT`; `details = {entry_id, field: "revision", capability}` |
| Connect responder | Signed `ErrorEnvelope` with `code: "INVALID_PACKET_INPUT"` and the same details; no success payload or partial entry/list |
| RemoteAdapter client receiving a conforming host reject | Maps back to `INVALID_PACKET_INPUT` |
| RemoteAdapter client receiving a malformed capability-gated success missing `revision` | `INTERNAL_ERROR` with `details.kind = "transport"` |
| Neither capability negotiated | Baseline `AssembleEntry` behavior; an absent revision is allowed and no revision member is emitted. Baseline knowledge get/list keep the full `KnowledgeEntry` / `KnowledgeEntry[]` shape and preserve any existing optional `revision` unchanged. |

The absent-revision `details.capability` is `spoke-assemble-exclusion` whenever exclusion is active, otherwise `spoke-knowledge-view` when view is active; with neither capability active baseline behavior applies and no absent-revision reject exists. The attribution is fixed for cross-language parity (vectors `revision.absent.exclusion`, `revision.absent.view`, `revision.absent.both`).

**Composition with assemble exclusion.** `2026-12-02-assemble-injected-entry-exclusion.md` adds `revision` to `AssembleEntry` under `spoke-assemble-exclusion`. The two capabilities compose by one rule per member:

| `AssembleEntry` member | Present when |
|---|---|
| `revision` | Either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated |
| `summary`, `layers`, `outline` | Only when the request carries `knowledge_view` and `spoke-knowledge-view` is negotiated; M4 surface, not added by M3 |

M3 implements only the `revision` row. It recognizes `spoke-knowledge-view` when deriving assemble capabilities so a host that negotiated the view flag still emits `revision` exactly once; it does not yet accept `knowledge_view` or emit view fields. The existing `snippet` member remains governed by baseline behavior and is independent of both capabilities. A host serving both capabilities sets `revision` once and adds the view fields only for a view request; a host serving only exclusion sets `revision` alone. One packet from a host serving both is therefore conformant under both records.

**Ordering with exclusion.** View selection does not alter assemble ordering. Shape validation and the pre-handler capability gate — cognition, then exclusion — run first; authorization/disclosure/scope filtering and cognition projection run next, with the Connect responder narrowing the declared scope to the authenticated peer's admitted scope before any port read; exact `(entry_id, revision)` exclusion applies only to packet `entries`; `max_entries` truncates the survivors. Excluded entries do not consume the packet budget, and cognition is identical with and without exclusion. `max_entries` truncation is the reference builder/responder guarantee; the wire member stays advisory under v0.1 conformance and the ordering vectors bind that reference boundary only.

**M3 Connect path.** M3 adds a responder assemble arm and `RemoteAdapter.assemble(request)` in TypeScript and Rust. `assemble` keeps its static `spoke-baseline` requirement; the responder and the Rust raw node shape-validate the request first, then run the `spoke-cognition` conjunct and refuse a shape-valid non-empty `exclude_injected` without negotiated `spoke-assemble-exclusion` as `capability_missing`, both before admission, orchestration or raw-node handler side effects (a malformed pair is `INVALID_INPUT` with zero calls). The responder additionally binds the request to the authenticated peer's admitted knowledge scope before any port read: an out-of-admission declared scope answers `NOT_AUTHORIZED` with zero reads. An absent or empty list adds no payload-dependent requirement and preserves baseline dispatch. When `spoke-assemble-exclusion` is negotiated, revision composition still applies to every returned `AssembleEntry` even for an absent or empty list. The responder reuses the existing baseline serve face, and the Rust raw node applies the same payload-dependent gate. These M3 surfaces carry exclusion and revision composition only; the view request and fields above remain M4 surfaces.

**Section catalog boundary.** Sections are provider-defined catalog data carried by a protocol-defined handle. The protocol does not add a `sections` member to `KnowledgeEntry.body`, infer sections from `body` or `source_anchor`, or prescribe a provider's document parser. Providers own section discovery, identifiers, labels, text, encoding and deterministic outline order.

**Section-less entries.** An entry that has no sections and is requested at L1 returns `outline: []`. The request is served, not refused: an empty outline is a fact about the entry, and missing optional data is not an unsupported feature.

**Handle identity.** A handle is `{ entry_id, revision, section_id, label, byte_size, byte_range?, digest? }`. It is *pinned*: hydration returns the bytes of that `revision` or not found; it never answers with a newer revision and never reports "stale". A handle is data, not a credential — anyone may construct one, and it grants nothing.

- `section_id` is non-empty, opaque and stable only within one `(entry_id, revision)`. It is not globally unique, and the same spelling in another revision names no implicit relationship.
- `label` is required non-empty text so an L1 outline carries its own navigation text without a further read. The protocol constrains presence and non-emptiness, not provider wording.
- `byte_size` is the exact number of bytes in the pinned section text encoded as UTF-8. Zero is valid.
- When `byte_range` is present, `0 <= start <= end`, both endpoints are exact integers in `[0, 2^53]`, and `end - start === byte_size`. The range is relative to the provider-defined canonical UTF-8 entry representation for that `(entry_id, revision)`, not to the whole source and not to `SourceAnchor.span`; all ranged handles for one revision use the same representation. When absent, the handle still pins `(entry_id, revision, section_id)` and `byte_size` but makes no offset claim.
- `digest`, when present, is `{algorithm: "sha256", value: <64 lowercase hex>}` over the exact UTF-8 section bytes. It follows the algorithm-tagged shape of `2026-12-02-source-anchor-content-addressing.md`, is independent of `byte_range`, grants no access and does not authenticate the provider.
- Outline order is provider-defined and deterministic for a revision.

**Hydration.** One new read-only operation, `knowledge.hydrate`, is the M5 delivery surface for this contract. It takes `{ handles: HydrationHandle[] }` and returns `{ spans: [{ handle, text }] }` or a generic absence for any handle it cannot serve. It is gated on `spoke-knowledge-view`.

**Authorization before hydration.** Every handle is authorized at hydration time against the entry's *current* disclosure and the caller's admitted scope, before any byte is read. A handle to an entry the caller may not read now is not found, even if the caller could read it when the handle was issued. View selection and hydration never widen scope.

**No implicit traversal.** A request that names an entry or container returns that node's requested layers only. Children and sections are listed in an L1 outline; obtaining their content requires a separate hydration request with their handles.

**Two refusals, two envelopes.**

| Request | Outcome |
|---|---|
| A `layers` string outside `l0` / `l1` / `l2`, an empty set, or a duplicate layer | Ordinary schema decoding failure: `INVALID_INPUT`. It is a malformed request, not an unsupported feature, and carries no `details.reason`. |
| `l2` in a list, get or assemble request | Schema-valid but receiver-unsupported: `invalid_input`, `details.reason = "unsupported_view_layer"`, `details.layer = "l2"`. L2 exists only through `knowledge.hydrate`. |

No requested layer is silently dropped or substituted, and there is no flat full-entry fallback. The only normalization is adding the required L0 layer when L1 is requested.

**Product-local, untouched.** `snapshot_state`, `dirty_overlay`, `base_snapshot_ref`, KV-cache state, token budgeting and packet caching are host-internal. None crosses the wire; a host may implement a layer over any of them.

## Alternatives considered

- **Put `knowledge_view` on the shared `Scope`.** Rejected. `Scope` is consumed by both `check` and `assemble` (`spoke-ops.md` § Scope); a view set there would either leak knowledge-view semantics into the checker contract or be a member one consumer must ignore.
- **Deliver views by reusing `AssembleEntry` unchanged.** Rejected. It has no `revision`, `summary` or handle member, so an L0 card or L1 outline could not be expressed, and a consumer could not tell a card from a trimmed entry.
- **Return full KnowledgeEntries and let the caller trim.** Rejected. It reads the whole entry to return a card and makes the layer label a lie.
- **A single `view_level` scalar instead of a set.** Rejected. A caller wanting cards *and* outlines would need two round trips; a set is one request and a scalar is a one-element set.
- **Refuse L1 for a section-less entry as unsupported.** Rejected. "This entry has no sections" is an answer; refusing it would make a caller treat an ordinary leaf as a failed view and would contradict the family rule that missing optional data is not an unsupported feature.
- **Use `unsupported_view_layer` for unknown layer strings too.** Rejected. An unknown string is a schema violation and belongs to ordinary decoding; reserving the named refusal for a known layer the receiver cannot serve keeps the two causes distinguishable.
- **Reuse `max_entries` as a depth hint.** Rejected. It is a non-binding entry-count hint (`spoke-ops.md` § Per-operation contract, `assemble`); overloading it with layer meaning would change its reading for every existing caller.
- **Unpinned handles that resolve to the current revision.** Rejected. An outline and its hydration could then disagree after a write, and the caller would have no way to detect it. Pinning makes "that version's bytes or not found" the only outcomes.
- **Authorize at outline time and trust the handle afterwards.** Rejected. Disclosure can change between outline and hydration; a handle would become a bearer token the protocol never issued.
- **Implicit recursion so one L1 request returns a subtree.** Rejected. It hides the cost of a read, makes layer meaning depend on node shape, and defeats the bounded card/outline purpose.
- **Silent flat fallback for an unsupported layer.** Rejected. A full entry where a card was asked for is an unbounded response the caller cannot distinguish from a large card.
- **Keep views in `extensions.<product>` and product tools.** Rejected for the standard: a peer would need product-specific knowledge to ask for a card, and extension payloads are not shape-checked.
- **No capability flag; add the members to baseline.** Rejected. Hydration and pinned reads are a served surface with conformance duties; an undeclared member would let a host appear to serve it while ignoring it.
- **Synthesize revision `0`, treat absence as a wildcard or silently omit an unversioned view candidate.** Rejected. A capability-gated view must describe a concrete provider revision; absence fails the whole operation with `INVALID_PACKET_INPUT`, while baseline full-entry responses remain compatible.
- **Wrap knowledge get/list view responses in a result object or discriminator.** Rejected. The existing get/list payload convention is bare, and the request already identifies the requested shape.
- **Change baseline knowledge methods to return `KnowledgeEntry | KnowledgeViewEntry` unions.** Rejected. Views are transport projections; M4 adds explicit view methods so existing full-entry consumers keep their contracts.
- **Accept duplicate layers and deduplicate them.** Rejected. The request is a set, so a duplicate is malformed input and fails validation rather than being silently normalized.

## Acceptance criteria

- Under `spoke-knowledge-view`, get with `layers: ["l0"]` returns one bare `KnowledgeViewEntry` with `layers: ["l0"]`, no `outline` and no section text. Because L1 includes L0, get with singleton `layers: ["l1"]` is accepted and returns canonical `layers: ["l0", "l1"]` with an outline; get or list with `["l0", "l1"]` in any input order returns the same canonical bare entry/entries shape. No wrapper or response discriminator is added, and `summary` preserves `body.summary` verbatim. Vectors: `revision.present.view`, `view.get.l0`, `view.get.l1`, `view.get.singleton-l1`, `view.list.l1`.
- A section-less entry requested at `["l0", "l1"]` returns `layers: ["l0", "l1"]` and `outline: []`, and the request succeeds. Vectors: `view.sectionless.l1`, `view.list.l1`.
- A `layers` string outside the three values, an empty `layers`, or a duplicate layer fails schema decoding with `INVALID_INPUT`, carries no `details.reason`, and returns no partial result. Vectors: `view.invalid.empty`, `view.invalid.duplicate`, `view.invalid.unknown`.
- A request with `l2` in a list, get or assemble is schema-valid and refuses with `details.reason = "unsupported_view_layer"` and `details.layer = "l2"`; the response carries no entry, span or fallback body. Vectors: `view.l2.get`, `view.l2.list`, `view.l2.assemble`.
- A capability-gated authorized view candidate without `KnowledgeEntry.revision` rejects the whole operation with `INVALID_PACKET_INPUT` and `details = {entry_id, field: "revision", capability}`; `capability` is `spoke-assemble-exclusion` whenever exclusion is active, otherwise `spoke-knowledge-view`. No entry/list or partial result is returned. Baseline knowledge get/list keep the full `KnowledgeEntry` / `KnowledgeEntry[]` shape and preserve any existing optional `revision` unchanged. Vectors: `revision.absent.view`, `revision.absent.both`, `revision.absent.baseline`.
- Every handle carries a non-empty revision-scoped opaque `section_id`, required non-empty `label`, exact UTF-8 `byte_size`, optional half-open `byte_range` consistent with `byte_size`, and optional SHA-256 `digest` over the exact section bytes. Zero-length ranges are valid; a rangeless handle makes no offset claim; all ranged handles for one revision share the provider's canonical UTF-8 representation. Vectors: `sections.utf8.consistency`, `sections.utf8.zero-length`, `sections.rangeless`.
- `knowledge.hydrate` returns spans whose bytes hash to the handle `digest` when one is present; a write between outline and hydration leaves the hydrated bytes at the pinned `revision`; a handle whose `revision` is pruned below the history floor answers with the generic absence, never a newer revision.
- A handle whose entry has become non-disclosable to the caller answers with the generic absence and reads no bytes; a handle to an entry outside the admitted scope answers the same. Possession of a handle grants no authority.
- A request naming a container returns only that node's requested layers and no descendant bodies.
- Every returned `AssembleEntry` carries `revision` exactly once when either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated. M3 emits no `knowledge_view`, `summary`, `layers` or `outline`; the M4 composition row adds view fields only for a requested view under `spoke-knowledge-view`, while `snippet` remains baseline-owned. With neither capability, the packet is byte-identical to today's shape. `composition.both-view-request` names its requested `layers: ["l0", "l1"]`, so `outline` presence is derivable from the request rather than the expected output. Vectors: `composition.neither`, `composition.exclusion-only`, `composition.view-only`, `composition.both`, `composition.both-view-request`.
- M4 owns the view request, L0/L1 projection, provider section sourcing and handle production; M5 owns `knowledge.hydrate` L2 delivery and pinned reads. M3 implements neither and only recognizes the flag for `AssembleEntry.revision` composition.
- When exclusion is composed with a view, authorization/disclosure/scope filtering and cognition projection precede exact-pair exclusion, and `max_entries` truncates only the survivors. Excluded entries do not consume the packet budget, and cognition is unchanged. `max_entries` truncation is the reference builder/responder guarantee; the wire member stays advisory under v0.1 conformance. Vectors: `ordering.authorization-before-exclusion`, `ordering.cognition-baseline`, `ordering.cognition-with-exclusion`, `ordering.max-entries-baseline`, `ordering.max-entries-after-exclusion`.
- M3 exposes a responder assemble arm and `RemoteAdapter.assemble(request)` in TypeScript and Rust and keeps the static `spoke-baseline` requirement. Shape validation precedes every payload-dependent conjunct on both paths, ownership before cognition before exclusion: a malformed non-empty pair is `INVALID_INPUT` with zero provider and raw-handler calls, while a shape-valid non-empty exclusion request is refused `capability_missing` before provider or raw-node handler side effects when `spoke-assemble-exclusion` is not negotiated. The responder binds the request to the authenticated peer's admitted knowledge scope before any port read; an out-of-admission declared scope answers `NOT_AUTHORIZED` with zero reads. An absent or empty list adds no payload-dependent requirement and preserves baseline dispatch; when exclusion is negotiated, revision composition still applies to every returned `AssembleEntry`. Vectors: `connect.exclusion.capability-missing`, `connect.exclusion.invalid-input`, `connect.exclusion.absent-baseline`, `connect.exclusion.empty-baseline`, `connect.exclusion.capability-present`, `connect.scope.out-of-admission-baseline`, `connect.scope.out-of-admission-exclusion`, `revision.present.exclusion`.
- A host without `spoke-knowledge-view` refuses a request requiring the M4 view surface with `capability_missing` before the handler runs; no schema under `check` references a view member. `knowledge.hydrate` is not a registered operation today — as an unregistered name under the reserved `knowledge.*` prefix it is refused `op_unsupported` by core dispatch — so its M5 gate takes effect only once that op is registered.
- No section catalog is added to `KnowledgeEntry.body`, and no schema member named `snapshot_state`, `dirty_overlay`, `base_snapshot_ref` or any cache or token-budget field exists on a view request, response or packet.

## Risks

- Pinned handles and retention interact: a handle outlives the revision it names once that revision is pruned. The caller gets not found and must re-open the outline; providers that promise long-lived handles must retain accordingly.
- Re-authorizing every handle costs a disclosure check per span. A bulk hydration amortizes it per entry, not per span; providers must not cache a grant across requests.
- Provider-defined section catalogs must keep identifiers, labels, byte ranges, digests and outline order deterministic for a revision. A provider that changes those facts under the same `(entry_id, revision)` would make an outline and its hydration disagree.
- The optional `AssembleEntry` members extend the packet when either capability is negotiated, so a consumer must tolerate a capability-gated `revision` on entries when it did not request a view or when only one of the two capabilities is negotiated; a consumer that negotiated neither capability receives an unchanged packet and needs no tolerance. `2026-12-02-assemble-injected-entry-exclusion.md` adds `revision` to the same entry under its own capability; the composition table above fixes which members appear together, and a host serving both produces one conformant result.
- M3 recognizes `spoke-knowledge-view` only for revision composition. The view request, projection and hydration remain future delivery surfaces, so an M3 host must not advertise view fields merely because it negotiated the flag.

## Contract basis

The shared provider-neutral corpus is `fixtures/knowledge-ops/assemble-exclusion-vectors.json`.

| Contract | Frozen decision | Shared vectors |
|---|---|---|
| Candidate revision requirement and fail-closed mapping | Q1; D9/D14 | `revision.present.view`, `revision.absent.view`, `revision.absent.baseline`, `revision.absent.connect`, `revision.malformed-success.client` |
| Section and handle semantics | Q2; D11 | `sections.utf8.consistency`, `sections.utf8.zero-length`, `sections.rangeless` |
| Bare get/list view shape and layer boundaries | Q3; D12 | `view.get.l0`, `view.get.l1`, `view.get.singleton-l1`, `view.list.l1`, `view.sectionless.l1`, `view.l2.get`, `view.l2.list`, `view.l2.assemble`, `view.invalid.empty`, `view.invalid.duplicate`, `view.invalid.unknown` |
| Capability composition | Q1/Q3; D9/D12/D14 | `composition.neither`, `composition.exclusion-only`, `composition.view-only`, `composition.both`, `composition.both-view-request` |
| Ordering with exclusion | Q4; D10 | `ordering.authorization-before-exclusion`, `ordering.cognition-baseline`, `ordering.cognition-with-exclusion`, `ordering.max-entries-baseline`, `ordering.max-entries-after-exclusion` |
| M3 Connect path and pre-handler gate | Q4; D13 | `revision.present.exclusion`, `revision.absent.connect`, `revision.malformed-success.client`, `connect.exclusion.capability-missing`, `connect.exclusion.absent-baseline`, `connect.exclusion.empty-baseline`, `connect.exclusion.capability-present` |
