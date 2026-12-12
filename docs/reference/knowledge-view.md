---
title: Knowledge view reference
---

# Knowledge view reference (`spoke-knowledge-view`)

`spoke-knowledge-view` is the optional capability for progressive knowledge retrieval: an L0 browsing card, an L1 outline of provider-defined sections, and L2 pinned section text delivered by `knowledge.hydrate`. The family owns the wire shapes, the gate order and the delivery rules; providers own section discovery, identifiers, labels, text, encoding, byte ranges, digests and outline order.

The baseline get/list responses stay `KnowledgeEntry` / `KnowledgeEntry[]`, and no section catalog is added to `KnowledgeEntry.body`.

## Capability

| Aspect | Contract |
|--------|----------|
| Capability string | `spoke-knowledge-view` — an optional member of `HostCapabilityManifest.capabilities` |
| Negotiation | Exact membership in `negotiated_capabilities`; both peers must advertise it |
| Row capabilities | `spoke-knowledge` for `port.knowledge.get` and `port.scope.list_knowledge_entries`; `spoke-baseline` for `assemble` |
| Baseline effect | None. A host that never declares the flag is exactly as conformant as before, and `spoke-baseline` authorizes no view request |
| Composition | With `spoke-assemble-exclusion`: when either flag is negotiated, every returned `AssembleEntry` carries `revision` exactly once |
| Connect surface | View members on the three reads plus the whole-operation `knowledge.hydrate` |

A request carrying `knowledge_view` requires the negotiated flag in addition to the operation's row capability. Without it the responder answers `capability_missing` before admission or any provider call, with no handler side effect.

## Layers

| Layer | Payload | Contains | Never contains |
|-------|---------|----------|----------------|
| **L0 card** | Identity and a one-line description for browsing | `entry_id`, `entry_type`, `canonical_name`, `revision`, `summary` when present | Attribute maps, section bodies, source metadata |
| **L1 outline** | Navigation: what the entry contains and how to fetch it | Everything in L0, plus one hydration handle per section with its label and byte size | Section text, descendant bodies |
| **L2 span** | The text a handle names, at the revision the handle pinned | Text, section id, `revision`, optional byte range and digest | Other sections, unrequested metadata |

L2 is served only by `knowledge.hydrate`. The three view-bearing reads accept `l2` as a schema-valid layer but refuse it as receiver-unsupported.

## Request carrier

`knowledge_view?: { layers: KnowledgeViewLayer[] }` rides on the `port.knowledge.get` request payload, the `port.scope.list_knowledge_entries` request payload and `AssembleRequest`. It is deliberately not a member of the shared `Scope`.

| Field | Type | Contract |
|-------|------|----------|
| `layers` | `("l0" \| "l1" \| "l2")[]` | Non-empty and unique; input order carries no meaning |

L1 includes L0, so `layers: ["l1"]` is normalised to `["l0", "l1"]`. The only normalisation is adding L0 when L1 is requested; no requested layer is dropped or substituted.

## `KnowledgeViewEntry`

`port.knowledge.get` returns one bare `KnowledgeViewEntry`; `port.scope.list_knowledge_entries` returns a bare `KnowledgeViewEntry[]`. The request already identifies the shape, so there is no wrapper or discriminator.

| Field | Type | Contract |
|-------|------|----------|
| `entry_id`, `entry_type`, `canonical_name` | string | Identity card |
| `revision` | exact integer in `[0, 2^53]` | Pinned concrete revision; `0` is a real revision |
| `summary` | string, optional | Copies `KnowledgeEntry.body.summary` verbatim when present; never trimmed, coerced or replaced by the assemble `snippet` |
| `layers` | `("l0" \| "l1")[]` | Canonical `["l0"]` or `["l0", "l1"]` |
| `outline` | `HydrationHandle[]` | Present iff `l1` is in `layers`; `[]` when the entry has no sections |

A view never carries `body`, `status`, attribute maps, section text or descendant bodies. A request names only the selected node and never implicitly traverses children.

## `HydrationHandle`

| Field | Type | Contract |
|-------|------|----------|
| `entry_id` | string | Entry the handle pins |
| `revision` | exact integer in `[0, 2^53]` | Revision the handle pins |
| `section_id` | non-empty string | Opaque within one `(entry_id, revision)`; not globally unique, no meaning across revisions |
| `label` | non-empty string | Required navigation text, so an L1 outline is usable without a further read |
| `byte_size` | exact integer ≥ 0 | Exact UTF-8 byte length of the pinned section text; zero is valid |
| `byte_range` | `{ start, end }`, optional | Half-open UTF-8 range with `0 <= start <= end` and `end - start === byte_size`, relative to the provider-defined canonical representation for that revision |
| `digest` | `{ algorithm: "sha256", value }`, optional | 64 lowercase hex characters over the exact UTF-8 section bytes; independent of `byte_range` and authenticates no provider |

A handle is data, not a credential: anyone may construct one and it grants nothing. Hydration re-authorizes every handle against the entry's current disclosure and the caller's admitted scope before any byte is read. Duplicate `section_id` values inside one catalog are rejected, and malformed provider catalog data fails the whole operation with `INVALID_PACKET_INPUT` and `details.field` naming the offending member (`section_id`, `label`, `text`, `byte_range`, `digest`, `sections`). The host never emits a partial outline or silently drops a section.

## Section catalog and provider port

A provider exposes its catalog through one method keyed by exactly one pinned revision. The projector validates that the returned catalog names the requested entry and revision and that `sections` is an array; a catalog for another entry or revision fails closed.

| Stack | Port |
|-------|------|
| TypeScript | `KnowledgeViewPort.getKnowledgeViewSectionCatalog(entryId, revision): Promise<SpokeResult<KnowledgeViewSectionCatalog>>`; injection seam `KnowledgeViewPorts.asKnowledgeView()` |
| Rust | `KnowledgeViewPort::get_knowledge_view_section_catalog(&self, entry_id: &str, revision: u64) -> SpokeResult<KnowledgeViewSectionCatalog>`; injection seam `KnowledgeViewPorts::as_knowledge_view` |

`KnowledgeViewSectionCatalog` is `{ entry_id, revision, sections }`. Each section carries `section_id`, `label`, `text`, and optional `byte_range` / `digest`; the projector composes each handle from the catalog's `(entry_id, revision)`, those section fields, and `byte_size` as the UTF-8 length of `text`. Outline order is provider-defined and deterministic for a revision.

Catalogs are read only where needed:

- Get/list: an L0-only request performs no catalog read. A bare get L1 request reads the selected entry revision's catalog once; a list L1 request reads one catalog per listed entry revision, each after admission and the authorized read.
- `assemble`: L0-only performs no catalog read. For L1 the host validates every authorized candidate's revision, applies exclusion and `max_entries`, and then reads catalogs only for the surviving entries.
- L1 without an available `KnowledgeViewPort` refuses `CAPABILITY_PORT_MISSING` with `details.method = "getKnowledgeViewSectionCatalog"` rather than serving a catalog-less outline.

## Candidate revision requirement

`KnowledgeEntry.revision` stays optional for baseline compatibility, but every authorized candidate adapted to a view response must carry a concrete revision: an exact integer in `[0, 2^53]`. An absent or malformed revision rejects the whole operation with `INVALID_PACKET_INPUT` and `details = { entry_id, field: "revision", capability }`; no entry, list or partial result is returned and absence is never a wildcard.

`details.capability` is `spoke-assemble-exclusion` whenever exclusion is active, otherwise `spoke-knowledge-view`. On `assemble` the full authorized candidate set is checked before exclusion, truncation or any catalog read, so a provider error cannot mask the missing-revision refusal.

## Refusals and precedence

View handling is first-refusal-wins over one ordered chain: layer-set shape, capability membership, L2 support, authorization/admission, provider reads.

| Condition | Outcome |
|-----------|---------|
| `layers` outside `l0` / `l1` / `l2`, an empty set, or a duplicate layer | `INVALID_INPUT`, no `details.reason`, no partial result. Runs before every capability verdict and port read |
| A present `knowledge_view` that is not an object, or carries a member outside `layers` | `INVALID_INPUT` at the raw shape gate; an absent member declares no view requirement |
| A shape-valid view request without the negotiated flag | `capability_missing` before admission or any provider call |
| `l2` in a get/list/assemble layer set with the flag negotiated | `invalid_input` with `details = { reason: "unsupported_view_layer", layer: "l2" }`; no entry, span or fallback body |

On `assemble` the view conjunct runs after request shape, the conditional `ke-ownership` conjunct, the `spoke-cognition` conjunct and the `spoke-assemble-exclusion` conjunct, and before admission or any provider call. On the two knowledge reads it runs after the raw payload/ownership denials and the cognition gate.

## Pinned hydration (`knowledge.hydrate`)

`knowledge.hydrate` is the only operation that returns L2. It is a read-only, capability-gated operation with no idempotency key, one static dispatch row (`spoke-knowledge-view`), and no scope member: the authenticated peer's admitted principal and scope authorize every handle.

### Request and response

```ts
interface KnowledgeHydrateRequest {
  handles: HydrationHandle[];     // 1..1000, unique (entry_id, revision, section_id)
}

interface KnowledgeHydrateSpan {
  handle: HydrationHandle;        // the exact requested handle, echoed member for member
  text: string;                   // pinned UTF-8 section text
}

interface KnowledgeHydrateResponse {
  spans: KnowledgeHydrateSpan[];  // servable handles only, in request order
}
```

The request object and every handle object are closed. Request order is the serving order; it is not sorted or normalised.

### Shape gate

The complete handle set is validated before capability, admission or any port call, and a rejected set fails the whole request with `INVALID_INPUT` and no partial result:

- `handles` is an array of 1–1000 handles; empty, oversized or non-array fails with `details.field = "handles"`.
- Unknown members are rejected: an unknown request-object member with `details.field = "handles"`, an unknown handle member with `details.field = "handles[i].<member>"`. Unknown keys are selected in UTF-16 code-unit order within the object being checked.
- `entry_id`, `section_id` and `label` are strings, and `section_id` / `label` are non-empty.
- `revision`, `byte_size`, `byte_range.start` and `byte_range.end` are exact integers in `[0, 2^53]`; `byte_size` is `>= 0`; a present `byte_range` satisfies `start <= end` and `end - start === byte_size`.
- `digest`, when present, is `{ algorithm: "sha256", value: <64 lowercase hex> }`.
- Two handles sharing `(entry_id, revision, section_id)` fail the whole request.

### Serving order

| Path | Order |
|------|-------|
| In-process | Request shape → hydration-port availability (`CAPABILITY_PORT_MISSING`, `details.method = "readKnowledgeHydrationSpan"`) → one port call per handle in request order |
| Connect | Envelope authentication (including the exact-integer guard over `revision`, `byte_size`, `byte_range.start` and `byte_range.end`) → raw request shape gate, placed **before** the dispatch gate, so a malformed, empty or oversized set answers `INVALID_INPUT` even on an unnegotiated session → dispatch gate (`capability_missing` when the flag is unnegotiated) → hydration service-face probe (`CAPABILITY_PORT_MISSING`, never `op_unsupported`) → authenticated-peer admission (`NOT_AUTHORIZED`, no `details`, zero port calls) → the same per-handle walk |

Capability membership is a dispatch precondition, not a property of the pure operation.

### Generic absence

A handle the host cannot serve — unknown entry, unknown section, pruned or not-retained revision, non-disclosable entry, out-of-scope entry — is answered by omitting its span. The response carries no marker, code or count for absent handles, so retention, disclosure and existence state cannot leak. Hydration never substitutes a newer revision, a sibling or a full entry. A mixed request succeeds with its servable spans as a subsequence of the requested handles.

### Verification and provider faults

Each returned span is verified before it is admitted, first fault winning: the echoed `handle` must equal the requested handle member for member (`details.field = "handle"`), the UTF-8 length of `text` must equal `byte_size` (`"byte_size"`), and a carried `digest` is recomputed as SHA-256 (`"digest"`). A verification fault rejects the whole request with `INVALID_PACKET_INPUT` and `details = { entry_id, section_id, field, capability: "spoke-knowledge-view" }`.

A provider reject passes through unchanged — its code and details are the request's failure — and stops the walk. Neither fault is ever a success, a generic absence or a newer revision, and later handles get no call.

### One call per handle

The library calls the provider exactly once per valid handle, in request order, with the admitted principal and scope and the whole handle; the walk stops at the first fault. The provider atomically re-authorizes that handle inside the call, then reads the pinned span or returns `undefined` / `None` without reading bytes. The library never authorizes, batches or caches on the provider's behalf, and the port carries no request id or batch context.

The Connect serve budget (`invoke_timeout_ms` / `invokeTimeoutMs`) bounds the signed response wait, not the walk: expiry answers one `INTERNAL_ERROR` with `details.kind = "timeout"`, while a walk already invoked for an N-handle request keeps issuing up to N serial provider calls whose result is discarded. Hosts size the budget for the largest handle set they serve, because `handles × provider latency` can exceed it.

### No implicit traversal

Hydration returns only the spans named by the request. It does not expand a container, list sibling sections or fetch descendants; a caller obtains another section by asking for its handle.

## Provider port

Hydration is a single-method port beside `KnowledgeViewPort`, not a member of it and never `HistoryPort`:

| Stack | Port |
|-------|------|
| TypeScript | `KnowledgeHydrationPort.readKnowledgeHydrationSpan(principal, scope, handle): Promise<SpokeResult<KnowledgeHydrateSpan \| undefined>>`; injection seam `KnowledgeHydrationPorts.asKnowledgeHydration()` |
| Rust | `KnowledgeHydrationPort::read_knowledge_hydration_span(&Principal, &Scope, &HydrationHandle) -> SpokeResult<Option<KnowledgeHydrateSpan>>`; injection seam `KnowledgeHydrationPorts::as_knowledge_hydration` |

## Connect and RemoteAdapter surface

Connect declares the requirement on the raw payload: only an object-valued `knowledge_view` on the three reads is a declared view request; an absent member declares nothing, and a present non-object is `INVALID_INPUT` at the shape gate. The signed `ErrorEnvelope` carries the same codes and details as the in-process `SpokeResult`.

`RemoteAdapter` adds two view methods next to the unchanged baseline methods:

| TypeScript | Rust | `op` | Sends | Returns |
|------------|------|------|-------|---------|
| `getKnowledgeEntryView(entryId, knowledgeView, scope = null)` | `get_knowledge_entry_view(entry_id, knowledge_view, scope)` | `port.knowledge.get` | `{ entry_id, knowledge_view }` | bare `KnowledgeViewEntry` |
| `listKnowledgeEntriesView(scope, knowledgeView)` | `list_knowledge_entries_view(scope, knowledge_view)` | `port.scope.list_knowledge_entries` | `{ scope, knowledge_view }` | bare `KnowledgeViewEntry[]` |

The get view method follows the optional-scope marker rule of the baseline scoped get; the list method always sends its required scope. A success must bind to the request it answers: an entry id mismatch, a layer list other than the requested canonical layers, `outline` present without L1 or absent with L1, a malformed handle, or a success a session did not negotiate is a transport fault (`INTERNAL_ERROR`, `details.kind = "transport"`), never a success.

Hydration is one whole-operation row, not a `port.*` method:

| TypeScript | Rust | `op` | Request `payload` | Success `payload` | Required capability |
|------------|------|------|-------------------|-------------------|---------------------|
| `hydrateKnowledge(request)` | `hydrate_knowledge(&request)` | `knowledge.hydrate` | `KnowledgeHydrateRequest` itself | `KnowledgeHydrateResponse` (`{ spans }`) | `spoke-knowledge-view` |

Both methods send the request object unwrapped and take no principal, scope or method-name argument: the session's authenticated peer is the only identity, and the host admits it. The TypeScript method snapshots the whole caller request before sending, so the sent payload and the success binding never observe later mutation.

The client binds a success to that snapshot: the session negotiated the flag; the payload is the closed `{spans}` object; the bound request carries no duplicate `(entry_id, revision, section_id)` identity; each span is a closed `{handle, text}` whose handle deep-equals one requested handle, at most once, in request order (a subsequence); each `text` UTF-8 length equals `byte_size`; and a carried `digest` is recomputed over the text bytes. Any violation is `INTERNAL_ERROR` with `details.kind = "transport"`.

### Serving faces

| Family | TypeScript | Rust | Serving rule |
|--------|------------|------|--------------|
| View projection | inline in `connectResponder` | inline in `ConnectResponder` | Rides the three reads; no separate service trait |
| Hydration | `RemoteHydrationService`, implemented by `HydrationPortService` over a provider `KnowledgeHydrationPort` | `RemoteHydrationService`, implemented by `HydrationPortService` | Foreign op answers `CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"`; the raw shape gate runs again, the authenticated peer is admitted through `HydrationAdmission` (`= HistoryAdmission`), and the call delegates to the shared `hydrateKnowledge` walk |

TypeScript names the op with the `KNOWLEDGE_OP_HYDRATE` constant; Rust matches the literal `"knowledge.hydrate"`. The service is read-only: no idempotency key, dedup or outcome-uncertainty envelope.

The native bindings (`RemoteAdapterFFI`, `MultiPeerRouterFFI`) expose no view or hydration method: view reads and hydration are available through the TypeScript client and the Rust reference, and a binding consumer reaches them through the client surface it embeds.

## Related

- [Ops wire reference](/reference/ops#knowledge-views-spoke-knowledge-view) — envelopes, layer sets and response facts.
- [Data model reference](/reference/data-model#knowledge-views-spoke-knowledge-view) — `KnowledgeViewEntry` and `HydrationHandle` fields.
- [Connect reference](/reference/connect#the-knowledge-view-gate-spoke-knowledge-view) — dispatch gate, serving order and refusal mapping.
- [Protocol reference](/reference/protocol) — capability flags and schema inventory.
- [Concepts](/explanation/concepts) — how progressive retrieval relates to assembly.
