# ADR: Capability-gated knowledge view levels and pinned section handles

Status: implemented — `spoke-knowledge-view` carries L0 cards and L1 outlines on the knowledge reads and `assemble`, with provider-pinned section handles; pinned byte hydration remains proposed in `2026-12-02-knowledge-view-hydration.md`
Date: 2026-12-02

## Problem

A peer that reads knowledge can obtain only a whole KnowledgeEntry: `body` is closed to summary, tags, attributes and computable maps, and an `AssembleEntry` is a slim `{entry_id, entry_type, canonical_name, snippet?}` that says nothing about *how much* of the entry it represents (`.agents/specs/protocol/spoke-data-model.md` §AssemblePacket). A caller browsing a corpus wants a card; a caller deciding what to read wants an outline; only a caller that has chosen wants the text. Without a protocol-defined answer every caller pays for and receives the same shape, or each product invents a view under `extensions.<product>`.

Mindcore's public gap record at commit `6adc565a` defines a set-valued view-level model (`l0`/`l1`/`l2`), pinned handles and a named `VIEW_LAYER_UNSUPPORTED` refusal, carried in extension maps and product tools (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). That record is the precedent for the layer semantics and for the rule that a layer is never silently replaced. Its kernel and cache terms are product mechanisms, not requirements here.

## Decision

**Capability.** An optional flag `spoke-knowledge-view`, declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership like `spoke-history`. A request that carries a view without negotiation takes the `capability_missing` dispatch branch with no handler side effects. Baseline conformance is unchanged.

**Layer set.** A view request carries an explicit, non-empty set of layers; a single layer is a one-element set. Layers are unique and input order has no semantic effect. The response fulfils the requested layers together with their prerequisites: L1 includes L0, so `layers: ["l1"]` is accepted and normalised to canonical `layers: ["l0", "l1"]`. Every entry is labelled with the canonical layers it carries.

| Layer | Payload responsibility | Contains | Never contains |
|---|---|---|---|
| **L0 card** | Identity and a one-line description for browsing | `entry_id`, `entry_type`, `canonical_name`, `revision`, `summary` when present | Attribute maps, section bodies, source metadata |
| **L1 outline** | Navigation: what the entry contains and how to fetch it | Everything in L0, plus one hydration handle per section with its label and byte size | Section text, descendant bodies |
| **L2 span** | The text a handle names, at the version the handle pinned | Text, section id, `revision`, optional byte range and digest | Other sections, metadata the caller did not request |

L2 is served only by the proposed `knowledge.hydrate` operation; the shipped view-bearing operations refuse it rather than degrade to a full entry.

**Request placement.** `knowledge_view?: { layers: KnowledgeViewLayer[] }` is a request member of the `port.knowledge.get` and `port.scope.list_knowledge_entries` payloads and of `AssembleRequest`. It is not placed on the shared `Scope`, because `Scope` is also consumed by `check`, and a view set has no meaning for a checker. Baseline `getKnowledgeEntry` / `listKnowledgeEntries` keep their `KnowledgeEntry` / `KnowledgeEntry[]` return types; the view surface is served by explicit view methods rather than by changing those types to unions.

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

A get view request returns one bare `KnowledgeViewEntry`; a list request returns a bare `KnowledgeViewEntry[]`. There is no wrapper or response discriminator because the request identifies the shape. `summary` copies `KnowledgeEntry.body.summary` verbatim when that member is present and a string; it is not trimmed, coerced or replaced by the assemble `snippet`. `AssembleRequest.knowledge_view` is honoured on `assemble` by optional members on each `AssembleEntry` — `revision?`, `summary?`, `layers?`, `outline?` — with the same meanings; an assemble delivers L0 and L1 only.

**Candidate revision requirement.** `KnowledgeEntry.revision` remains optional in the data model for baseline compatibility. Every authorized candidate adapted to a view response must carry a concrete revision. An absent revision rejects the whole operation with no successful entry/list and no partial result; the host never synthesizes revision `0`, treats absence as a wildcard, silently omits the candidate or returns an unversioned entry.

| Boundary | Required absent-revision result |
|---|---|
| Local builder/orchestrator | `SpokeResult` reject `INVALID_PACKET_INPUT`; `details = {entry_id, field: "revision", capability}` |
| Connect responder | Signed `ErrorEnvelope` with `code: "INVALID_PACKET_INPUT"` and the same details; no success payload or partial entry/list |
| RemoteAdapter client receiving a conforming host reject | Maps back to `INVALID_PACKET_INPUT` |
| RemoteAdapter client receiving a malformed capability-gated success missing `revision` | `INTERNAL_ERROR` with `details.kind = "transport"` |
| No view requested and neither composing capability negotiated | Baseline behavior; an absent revision is allowed and no revision member is emitted. Baseline get/list keep the full `KnowledgeEntry` / `KnowledgeEntry[]` shape and preserve any existing optional `revision` unchanged. |

The absent-revision `details.capability` is `spoke-assemble-exclusion` whenever exclusion is active, otherwise `spoke-knowledge-view`; with neither capability active baseline behavior applies and no absent-revision reject exists. The attribution is fixed for cross-language parity (vectors `revision.absent.exclusion`, `revision.absent.view`, `revision.absent.both`).

**Section catalog boundary.** Sections are provider-defined catalog data carried by a protocol-defined handle. The protocol does not add a `sections` member to `KnowledgeEntry.body`, infer sections from `body` or `source_anchor`, or prescribe a provider's document parser. Providers own section discovery, identifiers, labels, text, encoding, byte ranges, digests and deterministic outline order, served through `KnowledgeViewPort.getKnowledgeViewSectionCatalog` / `get_knowledge_view_section_catalog` keyed by one `(entry_id, revision)`. A catalog that does not match the pinned entry revision, or whose section data is malformed, fails the operation with `INVALID_PACKET_INPUT`; a duplicate `section_id` inside one revision is rejected.

**Section-less entries.** An entry that has no sections and is requested at L1 returns `outline: []`. The request is served, not refused: an empty outline is a fact about the entry, and missing optional data is not an unsupported feature.

**Handle identity.** A handle is *pinned*: it names the bytes of one revision or nothing. `section_id` is non-empty, opaque and stable only within one `(entry_id, revision)`; `label` is required non-empty navigation text; `byte_size` is the exact UTF-8 byte length of the section and may be zero. A present `byte_range` is half-open, satisfies `0 <= start <= end` and `end - start === byte_size`, and is relative to the provider's canonical UTF-8 representation for that revision, never to `SourceAnchor.span`. A present `digest` is algorithm-tagged SHA-256 over the exact UTF-8 section bytes, independent of `byte_range`, and is verified against the bytes the projector computes. A handle is data, not a credential: anyone may construct one and it grants nothing.

**Refusal precedence.** Shape is decided before capability, and capability before the named L2 refusal:

| Request | Outcome |
|---|---|
| A `layers` string outside `l0` / `l1` / `l2`, an empty set, or a duplicate layer | Ordinary schema decoding failure: `INVALID_INPUT`, no `details.reason`, no partial result |
| A present `knowledge_view` that is not an object, or an unknown member inside it | `INVALID_INPUT` at the raw shape gate |
| A shape-valid view request without negotiated `spoke-knowledge-view` | `capability_missing` before admission or any provider call |
| `l2` in a get, list or assemble layer set | Schema-valid but receiver-unsupported: `invalid_input`, `details.reason = "unsupported_view_layer"`, `details.layer = "l2"`; no entry, span or fallback body |

No requested layer is silently dropped or substituted, and there is no flat full-entry fallback.

**Where the section catalogs are read.** Projection is provider work, so a catalog is read only where the answer needs one. An L0-only request reads no catalog on any operation. A get/list L1 request reads the catalog for the selected entry revision after admission and the authorized read. An `assemble` L1 request validates every authorized candidate's revision, applies exact `(entry_id, revision)` exclusion and `max_entries` truncation, and reads catalogs only for the survivors — an excluded or truncated entry never needs one and cannot fail the request through one. L1 with no `KnowledgeViewPort` answers `CAPABILITY_PORT_MISSING` with `details.method = "getKnowledgeViewSectionCatalog"`.

**Composition with assemble exclusion.** `2026-12-02-assemble-injected-entry-exclusion.md` adds `revision` to `AssembleEntry` under `spoke-assemble-exclusion`. The two capabilities compose by one rule per member:

| `AssembleEntry` member | Present when |
|---|---|
| `revision` | Either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated; set once |
| `summary`, `layers`, `outline` | Only when the request carries `knowledge_view` and `spoke-knowledge-view` is negotiated |

The `snippet` member remains governed by baseline behavior and is independent of both capabilities. A host serving both capabilities sets `revision` once and adds the view fields only for a view request; a host serving only exclusion sets `revision` alone. One packet from a host serving both is therefore conformant under both records.

**Ordering.** View selection does not alter assemble ordering. Shape validation and the pre-handler capability gate — ownership, cognition, then exclusion, then view — run first; authorization/disclosure/scope filtering and cognition projection run next, with the Connect responder narrowing the declared scope to the authenticated peer's admitted scope before any port read; revision validation covers the full authorized candidate set; exact `(entry_id, revision)` exclusion applies only to packet `entries`; `max_entries` truncates the survivors. Excluded entries do not consume the packet budget, and cognition is identical with and without exclusion. `max_entries` truncation is the reference builder/responder guarantee; the wire member stays advisory under v0.1 conformance and the ordering vectors bind that reference boundary.

**Connect and RemoteAdapter.** A view request is refused `capability_missing` before admission or any provider call, and `l2` is refused `invalid_input` with the named reason after shape validity. `RemoteAdapter` serves `getKnowledgeEntryView(entryId, knowledgeView, scope?)` / `get_knowledge_entry_view` over `port.knowledge.get` and `listKnowledgeEntriesView(scope, knowledgeView)` / `list_knowledge_entries_view` over `port.scope.list_knowledge_entries`, decoding a bare `KnowledgeViewEntry` / `KnowledgeViewEntry[]`. A client binds a success to the request: an entry-id mismatch, a non-canonical layer list, an `outline` present without L1 or absent with L1, or a malformed handle is `INTERNAL_ERROR` with `details.kind = "transport"`, never a success.

**Product-local.** `snapshot_state`, `dirty_overlay`, `base_snapshot_ref`, KV-cache state, token budgeting and packet caching are host-internal. None crosses the wire; a host may implement a layer over any of them. Hydration and pinned byte delivery are not part of this decision: `knowledge.hydrate` is proposed in `2026-12-02-knowledge-view-hydration.md`, and L2 remains refused by the shipped view operations until that record is implemented.

## Alternatives considered

- **Put `knowledge_view` on the shared `Scope`.** Rejected. `Scope` is consumed by both `check` and `assemble`; a view set there would either leak knowledge-view semantics into the checker contract or be a member one consumer must ignore.
- **Deliver views by reusing `AssembleEntry` unchanged.** Rejected. It has no `revision`, `summary` or handle member, so an L0 card or L1 outline could not be expressed, and a consumer could not tell a card from a trimmed entry.
- **Return full KnowledgeEntries and let the caller trim.** Rejected. It reads the whole entry to return a card and makes the layer label a lie.
- **A single `view_level` scalar instead of a set.** Rejected. A caller wanting cards *and* outlines would need two round trips; a set is one request and a scalar is a one-element set.
- **Refuse L1 for a section-less entry as unsupported.** Rejected. "This entry has no sections" is an answer; refusing it would make a caller treat an ordinary leaf as a failed view and would contradict the family rule that missing optional data is not an unsupported feature.
- **Use `unsupported_view_layer` for unknown layer strings too.** Rejected. An unknown string is a schema violation and belongs to ordinary decoding; reserving the named refusal for a known layer the receiver cannot serve keeps the two causes distinguishable.
- **Reuse `max_entries` as a depth hint.** Rejected. It is a non-binding entry-count hint (`spoke-ops.md` §Per-operation contract, `assemble`); overloading it with layer meaning would change its reading for every existing caller.
- **Unpinned handles that resolve to the current revision.** Rejected. An outline and its hydration could then disagree after a write, and the caller would have no way to detect it. Pinning makes "that version's bytes or not found" the only outcomes.
- **Authorize at outline time and trust the handle afterwards.** Rejected. Disclosure can change between outline and hydration; a handle would become a bearer token the protocol never issued.
- **Implicit recursion so one L1 request returns a subtree.** Rejected. It hides the cost of a read, makes layer meaning depend on node shape, and defeats the bounded card/outline purpose.
- **Silent flat fallback for an unsupported layer.** Rejected. A full entry where a card was asked for is an unbounded response the caller cannot distinguish from a large card.
- **Keep views in `extensions.<product>` and product tools.** Rejected for the standard: a peer would need product-specific knowledge to ask for a card, and extension payloads are not shape-checked.
- **No capability flag; add the members to baseline.** Rejected. A view read is a served surface with conformance duties; an undeclared member would let a host appear to serve it while ignoring it.
- **Synthesize revision `0`, treat absence as a wildcard or silently omit an unversioned view candidate.** Rejected. A capability-gated view must describe a concrete provider revision; absence fails the whole operation with `INVALID_PACKET_INPUT`, while baseline full-entry responses remain compatible.
- **Wrap get/list view responses in a result object or discriminator.** Rejected. The existing get/list payload convention is bare, and the request already identifies the requested shape.
- **Change baseline knowledge methods to return `KnowledgeEntry | KnowledgeViewEntry` unions.** Rejected. Views are transport projections; explicit view methods keep existing full-entry consumers on their contracts.
- **Accept duplicate layers and deduplicate them.** Rejected. The request is a set, so a duplicate is malformed input and fails validation rather than being silently normalized.

## Consequences

- Baseline knowledge reads and packets are unchanged. A caller that never negotiates `spoke-knowledge-view` sees no new member and no changed return type.
- A browsing caller pays for identity, revision and one line; a caller choosing what to read pays for labels and byte sizes; the text is requested only through pinned handles.
- `revision` is now emitted on every `AssembleEntry` whenever either composing capability is negotiated, so a consumer of one capability must tolerate a capability-gated member it did not ask for; a consumer that negotiated neither receives the unchanged packet.
- Provider-defined section catalogs must keep identifiers, labels, byte ranges, digests and outline order deterministic for a revision. A provider that changes those facts under the same `(entry_id, revision)` makes an outline and its eventual hydration disagree.
- Pinned handles outlive the revisions they name once those revisions are pruned. The caller then gets not found and must re-open the outline; a provider that promises long-lived handles must retain accordingly. This cost belongs to the proposed hydration contract, not to outline delivery.
- Under the proposed hydration contract, re-authorizing every handle costs a disclosure check per span; a bulk hydration amortizes it per entry, not per span, and providers must not cache a grant across requests.
- A host may implement L0/L1 over any internal cache or snapshot mechanism; none of that vocabulary enters a schema, so a product's reuse machinery stays replaceable.
