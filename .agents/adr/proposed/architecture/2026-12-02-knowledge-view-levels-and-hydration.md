# ADR: Capability-gated knowledge view levels and pinned span hydration

Status: proposed — layer sets, layer payloads and handle hydration are designed; no view member, hydration operation or capability flag exists yet
Date: 2026-12-02

## Problem

A peer that reads knowledge can obtain only a whole KnowledgeEntry: `body` is closed to summary, tags, attributes and computable maps, and an `AssembleEntry` is already slim but says nothing about *how much* of the entry it represents (`.agents/specs/protocol/spoke-data-model.md` lines 552–579, 808–817). A caller browsing a corpus wants a card; a caller deciding what to read wants an outline; only a caller that has chosen wants the text. Today every caller pays for and receives the same shape, or each product invents a view under `extensions.<product>`.

Mindcore's public gap record at commit `6adc565a` defines a set-valued view-level model (`l0`/`l1`/`l2`), pinned handles and a named `VIEW_LAYER_UNSUPPORTED` refusal, carried in extension maps and product tools (`2026-11-27-spoke-knowledge-protocol-gaps.md` in that repository). It is a useful precedent for layer semantics and for the rule that a layer is never silently replaced. It is a product mechanism with its own defaults, and its kernel and cache terms are not requirements here.

## Proposal

**Capability.** A new optional flag `spoke-knowledge-view`, declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership like `spoke-history`. A host that serves any view selection or hydration declares it; a request that requires it without negotiation takes the existing `capability_missing` dispatch branch with no handler side effects.

**Layer set.** A view request carries an explicit, non-empty *set* of layers; a single layer is a one-element set. The response returns exactly the requested layers and labels every item with its layer.

| Layer | Payload responsibility | Contains | Never contains |
|---|---|---|---|
| **L0 card** | Identity and a one-line description for browsing | `entry_id`, `entry_type`, `canonical_name`, `revision`, `summary` when present | Attribute maps, section bodies, source metadata |
| **L1 outline** | Navigation: what the entry contains and how to fetch it | Everything in L0, plus one hydration handle per section/child with its label and byte size | Section text, descendant bodies |
| **L2 span** | The text a handle names, at the version the handle pinned | Text bytes, section id, `revision`, byte range, and a span digest when the source carries one | Other sections, metadata the caller did not request |

**Handle identity.** A handle is `{ entry_id, revision, section_id, byte_range?, digest? }`. It is *pinned*: hydration returns the bytes of that `revision` or not found; it never answers with a newer revision and never reports "stale". A handle is data, not a credential — anyone may construct one, and it grants nothing. A `digest` present in a handle follows the algorithm-tagged shape of `2026-12-02-source-anchor-content-addressing.md` so a hydrated span can be verified.

**Authorization before hydration.** Every handle is authorized at hydration time against the entry's *current* disclosure and the caller's admitted scope, before any byte is read. A handle to an entry the caller may not read now is not found, even if the caller could read it when the handle was issued. View selection and hydration never widen scope.

**No implicit traversal.** A request that names an entry or container returns that node's requested layers only. Children and sections are listed in an L1 outline; obtaining their content requires a separate hydration request with their handles.

**Unsupported layers refuse by name.** A layer the host does not serve for the requested node — L2 on a container, a layer outside `l0`/`l1`/`l2`, an L1 outline on an entry that has no sections — refuses the whole request through the existing envelope: `invalid_input`, `details.reason = "unsupported_view_layer"`, `details.layer` naming the refused layer. No layer is silently dropped, substituted or widened, and there is no flat full-entry fallback.

**Receivers.** View selection rides `Scope.knowledge_view?: { layers: ("l0" | "l1" | "l2")[] }` on the knowledge list/get reads and on `assemble`; L1 handles ride the returned entries; hydration is one new read-only operation, `knowledge.hydrate`, taking `handles[]` and returning spans. All are gated on `spoke-knowledge-view`.

**Product-local, untouched.** `snapshot_state`, `dirty_overlay`, `base_snapshot_ref`, KV-cache state, token budgeting and packet caching are host-internal. None crosses the wire; a host may implement a layer over any of them.

## Alternatives considered

- **A single `view_level` scalar instead of a set.** Rejected. A caller wanting cards *and* outlines would need two round trips; a set is one request and a scalar is a one-element set.
- **Reuse `max_entries` as a depth hint.** Rejected. It is a non-binding entry-count hint (`spoke-ops.md` line 153); overloading it with layer meaning would change its reading for every existing caller.
- **Unpinned handles that resolve to the current revision.** Rejected. An outline and its hydration could then disagree after a write, and the caller would have no way to detect it. Pinning makes "that version's bytes or not found" the only outcomes.
- **Authorize at outline time and trust the handle afterwards.** Rejected. Disclosure can change between outline and hydration; a handle would become a bearer token the protocol never issued.
- **Implicit recursion so one L1 request returns a subtree.** Rejected. It hides the cost of a read, makes layer meaning depend on node shape, and defeats the bounded card/outline purpose.
- **Silent flat fallback for an unsupported layer.** Rejected. A full entry where a card was asked for is an unbounded response the caller cannot distinguish from a large card.
- **Keep views in `extensions.<product>` and product tools.** Rejected for the standard: a peer would need product-specific knowledge to ask for a card, and extension payloads are not shape-checked.
- **No capability flag; add the members to baseline.** Rejected. Hydration and pinned reads are a served surface with conformance duties; an undeclared member would let a host appear to serve it while ignoring it.

## Acceptance criteria

- A list requesting `["l0"]` returns cards only; `["l0", "l1"]` returns cards and outlines with one handle per listed section; `knowledge.hydrate` with those handles returns spans whose bytes hash to the handle `digest` when one is present; every returned item names its layer.
- A write between an outline and its hydration leaves the hydrated bytes at the pinned `revision`; a handle whose `revision` is pruned below the history floor answers not found, never a newer revision.
- A request for `l2` on a container, or for an unlisted layer string, refuses with `details.reason = "unsupported_view_layer"` and `details.layer`; the response carries no entry and no fallback body.
- A handle whose entry has become non-disclosable to the caller answers with the generic absence contract and reads no bytes; a handle to an entry outside the admitted scope answers the same.
- A request naming a container returns only that node's requested layers and no descendant bodies.
- A host without `spoke-knowledge-view` refuses a request carrying `Scope.knowledge_view` or `knowledge.hydrate` with `capability_missing` before the handler runs; the same host's responses to requests without the member are byte-identical to today's.
- No schema member named `snapshot_state`, `dirty_overlay`, `base_snapshot_ref` or any cache or token-budget field exists on a view request, response or packet.

## Risks

- Pinned handles and retention interact: a handle outlives the revision it names once that revision is pruned. The caller gets not found and must re-open the outline; providers that promise long-lived handles must retain accordingly.
- Re-authorizing every handle costs a disclosure check per span. A bulk hydration amortizes it per entry, not per span; providers must not cache a grant across requests.
- `Scope.knowledge_view` on `assemble` changes what an `AssembleEntry` represents while leaving its fields; a consumer that assumed an assemble entry is a full summary must read the layer label. This is the one place this record touches the packet, and `2026-12-02-assemble-injected-entry-exclusion.md` deliberately leaves that shape unchanged.
- The flag name and the `knowledge.hydrate` operation are proposals; a future record may rename them when implemented, and this record's layer semantics, not its names, are the decision.
