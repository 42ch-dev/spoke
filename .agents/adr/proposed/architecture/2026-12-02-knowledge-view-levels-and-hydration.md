# ADR: Capability-gated knowledge view levels and pinned span hydration

Status: proposed — layer sets, layer payloads, the wire shape and handle hydration are designed; no view member, hydration operation or capability flag exists yet
Date: 2026-12-02

## Problem

A peer that reads knowledge can obtain only a whole KnowledgeEntry: `body` is closed to summary, tags, attributes and computable maps, and an `AssembleEntry` is a slim `{entry_id, entry_type, canonical_name, snippet?}` that says nothing about *how much* of the entry it represents (`.agents/specs/protocol/spoke-data-model.md` lines 552–579, 808–817). A caller browsing a corpus wants a card; a caller deciding what to read wants an outline; only a caller that has chosen wants the text. Today every caller pays for and receives the same shape, or each product invents a view under `extensions.<product>`.

Mindcore's public gap record at commit `6adc565a` defines a set-valued view-level model (`l0`/`l1`/`l2`), pinned handles and a named `VIEW_LAYER_UNSUPPORTED` refusal, carried in extension maps and product tools (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). It is a useful precedent for layer semantics and for the rule that a layer is never silently replaced. It is a product mechanism with its own defaults, and its kernel and cache terms are not requirements here.

## Proposal

**Capability.** A new optional flag `spoke-knowledge-view`, declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership like `spoke-history`. A request that requires it without negotiation takes the existing `capability_missing` dispatch branch with no handler side effects. Baseline conformance is unchanged.

**Layer set.** A view request carries an explicit, non-empty *set* of layers; a single layer is a one-element set. The response returns exactly the requested layers and labels every item with the layers it carries.

| Layer | Payload responsibility | Contains | Never contains |
|---|---|---|---|
| **L0 card** | Identity and a one-line description for browsing | `entry_id`, `entry_type`, `canonical_name`, `revision`, `summary` when present | Attribute maps, section bodies, source metadata |
| **L1 outline** | Navigation: what the entry contains and how to fetch it | Everything in L0, plus one hydration handle per section/child with its label and byte size | Section text, descendant bodies |
| **L2 span** | The text a handle names, at the version the handle pinned | Text, section id, `revision`, byte range, span digest when the source carries one | Other sections, metadata the caller did not request |

**Where the request member lives.** `knowledge_view?: { layers: ("l0" | "l1" | "l2")[] }` is added to the `spoke-knowledge` list and get request carriers and to `AssembleRequest`. It is not placed on the shared `Scope`, because `Scope` is also consumed by `check`, and a view set has no meaning for a checker.

**Wire shape.** A capability-gated entry union replaces the bare entry on view responses:

```ts
interface HydrationHandle { entry_id: string; revision: integer; section_id: string; label: string;
                            byte_size: integer;
                            byte_range?: { start: number; end: number };
                            digest?: { algorithm: "sha256"; value: string } }

interface KnowledgeViewEntry {                 // L0
  entry_id: string; entry_type: string; canonical_name: string; revision: integer; summary?: string;
  layers: ("l0" | "l1")[];                     // layers this item fulfils
  outline?: HydrationHandle[];                 // present iff "l1" ∈ layers; [] when the entry has no sections
}
```

`label` is required on every handle so an L1 outline carries its own navigation text without a further read.

Knowledge list/get responses under the flag return `KnowledgeViewEntry[]` instead of full KnowledgeEntries. `AssembleRequest.knowledge_view` is honoured on `assemble` by optional members on each `AssembleEntry` — `revision?`, `summary?`, `layers?`, `outline?` — present only under the flag and with the same meanings as above; an assemble delivers L0 and L1 only. A packet is byte-identical to today's only when neither `spoke-knowledge-view` nor `spoke-assemble-exclusion` is negotiated and no view is requested. L2 is never returned by a list, get or assemble; it is returned only by hydration.

**Composition with assemble exclusion.** `2026-12-02-assemble-injected-entry-exclusion.md` adds `revision` to `AssembleEntry` under `spoke-assemble-exclusion`. The two capabilities compose by one rule per member:

| `AssembleEntry` member | Present when |
|---|---|
| `revision` | Either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated |
| `summary`, `layers`, `outline` | Only when the request carries `knowledge_view` and `spoke-knowledge-view` is negotiated |

A host serving both capabilities sets `revision` once and adds the view fields only for a view request; a host serving only exclusion sets `revision` alone. One packet from a host serving both is therefore conformant under both records.

**Section-less entries.** An entry that has no sections and is requested at L1 returns `outline: []`. The request is served, not refused: an empty outline is a fact about the entry, and missing optional data is not an unsupported feature.

**Handle identity.** A handle is `{ entry_id, revision, section_id, label, byte_size, byte_range?, digest? }`. It is *pinned*: hydration returns the bytes of that `revision` or not found; it never answers with a newer revision and never reports "stale". A handle is data, not a credential — anyone may construct one, and it grants nothing. A `digest` follows the algorithm-tagged shape of `2026-12-02-source-anchor-content-addressing.md` so a hydrated span can be verified.

**Hydration.** One new read-only operation, `knowledge.hydrate`, takes `{ handles: HydrationHandle[] }` and returns `{ spans: [{ handle, text }] }` or a generic absence for any handle it cannot serve. It is gated on `spoke-knowledge-view`.

**Authorization before hydration.** Every handle is authorized at hydration time against the entry's *current* disclosure and the caller's admitted scope, before any byte is read. A handle to an entry the caller may not read now is not found, even if the caller could read it when the handle was issued. View selection and hydration never widen scope.

**No implicit traversal.** A request that names an entry or container returns that node's requested layers only. Children and sections are listed in an L1 outline; obtaining their content requires a separate hydration request with their handles.

**Two refusals, two envelopes.**

| Request | Outcome |
|---|---|
| A `layers` string outside `l0` / `l1` / `l2`, or an empty set | Ordinary schema decoding failure: `INVALID_INPUT`. It is a malformed request, not an unsupported feature. |
| `l2` in a list, get or assemble request | Schema-valid but receiver-unsupported: `invalid_input`, `details.reason = "unsupported_view_layer"`, `details.layer = "l2"`. L2 exists only through `knowledge.hydrate`. |

No layer is silently dropped, substituted or widened, and there is no flat full-entry fallback.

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

## Acceptance criteria

- A list requesting `layers: ["l0"]` returns `KnowledgeViewEntry` items with `layers: ["l0"]` and no `outline`; `["l0", "l1"]` returns items with `layers: ["l0", "l1"]` and one handle per listed section, every handle carrying a non-empty `label`; no response item carries section text.
- A section-less entry requested at `["l0", "l1"]` returns `layers: ["l0", "l1"]` and `outline: []`, and the request succeeds.
- `knowledge.hydrate` with those handles returns spans whose bytes hash to the handle `digest` when one is present; a write between outline and hydration leaves the hydrated bytes at the pinned `revision`; a handle whose `revision` is pruned below the history floor answers with the generic absence, never a newer revision.
- A request with a `layers` string outside the three values, or an empty `layers`, fails schema decoding with `INVALID_INPUT` and carries no `details.reason`.
- A request with `l2` in a list, get or assemble is schema-valid and refuses with `details.reason = "unsupported_view_layer"` and `details.layer = "l2"`; the response carries no entry and no fallback body.
- A handle whose entry has become non-disclosable to the caller answers with the generic absence and reads no bytes; a handle to an entry outside the admitted scope answers the same.
- A request naming a container returns only that node's requested layers and no descendant bodies.
- An `AssembleRequest` with `knowledge_view: { layers: ["l0", "l1"] }` returns `AssembleEntry` items carrying `revision`, `layers` and `outline`; the same request without `knowledge_view` on a host with neither `spoke-knowledge-view` nor `spoke-assemble-exclusion` negotiated returns `AssembleEntry` items with none of those members, byte-identical to today's packet. On a host with only `spoke-assemble-exclusion` negotiated, the same non-view request returns items carrying `revision` and no view field.
- A host without `spoke-knowledge-view` refuses a request carrying `knowledge_view` or `knowledge.hydrate` with `capability_missing` before the handler runs; no schema under `check` references a view member.
- No schema member named `snapshot_state`, `dirty_overlay`, `base_snapshot_ref` or any cache or token-budget field exists on a view request, response or packet.

## Risks

- Pinned handles and retention interact: a handle outlives the revision it names once that revision is pruned. The caller gets not found and must re-open the outline; providers that promise long-lived handles must retain accordingly.
- Re-authorizing every handle costs a disclosure check per span. A bulk hydration amortizes it per entry, not per span; providers must not cache a grant across requests.
- The optional `AssembleEntry` members extend the packet when either capability is negotiated, so a consumer must tolerate a capability-gated `revision` on entries when it did not request a view or when only one of the two capabilities is negotiated; a consumer that negotiated neither capability receives an unchanged packet and needs no tolerance. `2026-12-02-assemble-injected-entry-exclusion.md` adds `revision` to the same entry under its own capability; the composition table above fixes which members appear together, and a host serving both produces one conformant result.
- The flag name, the `knowledge.hydrate` operation and the `KnowledgeViewEntry` name are proposals; a future record may rename them when implemented, and this record's layer semantics, not its names, are the decision.
