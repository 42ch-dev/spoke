# SPOKE Knowledge View

> **Status:** Normative (`spoke-knowledge-view` optional capability; L0/L1 views and `knowledge.hydrate` L2 delivery)
> **Document class:** Detail — knowledge view levels, provider section handles, pinned hydration and capability gating
> **Parent:** [`spoke-protocol.md`](spoke-protocol.md)
> **Schema home:** `schemas/data/knowledge-view.schema.json`, `schemas/ops/knowledge-hydrate-request.schema.json`, `schemas/ops/knowledge-hydrate-response.schema.json`, `schemas/ops/assemble-request.schema.json`
> **Decision:** [`2026-12-02-knowledge-view-levels.md`](../../adr/implemented/architecture/2026-12-02-knowledge-view-levels.md); hydration decision record: [`2026-12-02-knowledge-view-hydration.md`](../../adr/implemented/architecture/2026-12-02-knowledge-view-hydration.md)

## Scope

The `spoke-knowledge-view` optional capability: the L0 card and L1 outline projections served by `port.knowledge.get`, `port.scope.list_knowledge_entries` and `assemble`; the provider-defined section catalog and its pinned `HydrationHandle`s; L2 byte delivery through `knowledge.hydrate`; the capability gate, refusal vocabulary, revision requirement and capability composition with `spoke-assemble-exclusion`; and the Connect serving order plus the `RemoteAdapter` view and hydration surfaces.

Out of scope: baseline full-entry responses, which stay `KnowledgeEntry` / `KnowledgeEntry[]`; provider document parsers, section discovery, retention, encoding rules and digest caches, which stay provider-owned; and host-internal cache, snapshot and token-budget mechanisms. Connect envelopes and general dispatch rules remain owned by [`spoke-ops.md`](spoke-ops.md); the capability-level view request/response contract is this page.

## Current state

### Capability and negotiation

A host serving the view surface advertises `spoke-knowledge-view` in `HostCapabilityManifest.capabilities`. Both peers must advertise the exact string for it to enter `negotiated_capabilities`; dispatch requires exact membership in that set. The flag raises no baseline obligation: a host that never declares it is exactly as conformant as before, and `spoke-baseline` authorizes no view request.

A request that carries `knowledge_view` requires the negotiated capability in addition to the operation's static row (`spoke-knowledge` for `port.knowledge.get` and `port.scope.list_knowledge_entries`, `spoke-baseline` for `assemble`). Without it the responder answers `capability_missing` before admission or any provider call.

The capability also composes with `spoke-assemble-exclusion`: when either flag is negotiated, every returned `AssembleEntry` carries `revision` exactly once. A host serving only one of them emits `revision` and nothing from the other capability.

### Request carrier

`knowledge_view?: { layers: KnowledgeViewLayer[] }` rides on the `port.knowledge.get` request payload, the `port.scope.list_knowledge_entries` request payload and `AssembleRequest`. It is deliberately not a member of the shared `Scope`, which `check` also consumes and where a view set has no meaning.

```ts
type KnowledgeViewLayer = "l0" | "l1" | "l2";

interface KnowledgeViewRequest {
  layers: KnowledgeViewLayer[]; // non-empty, unique; input order is not semantic
}
```

A single layer is a one-element set. Layers are unique, and input order has no semantic effect. L1 includes L0, so `layers: ["l1"]` is accepted and normalised to canonical `layers: ["l0", "l1"]`; `["l0", "l1"]` in either order has the same result. The only normalisation is adding L0 when L1 is requested; no requested layer is dropped or substituted.

### Layers and payload

| Layer | Payload responsibility | Contains | Never contains |
|---|---|---|---|
| **L0 card** | Identity and a one-line description for browsing | `entry_id`, `entry_type`, `canonical_name`, `revision`, `summary` when present | Attribute maps, section bodies, source metadata |
| **L1 outline** | Navigation: what the entry contains and how to fetch it | Everything in L0, plus one hydration handle per section with its label and byte size | Section text, descendant bodies |
| **L2 span** | The text a handle names, at the version the handle pinned | Text, section id, `revision`, optional byte range and digest | Other sections, metadata the caller did not request |

L2 is served only by `knowledge.hydrate`. The three view-bearing operations accept `l2` in a schema-valid layer set but refuse it as receiver-unsupported (see §Refusals and precedence).

A view response is a bare payload, never wrapped and never discriminated:

```ts
interface KnowledgeViewEntry {
  entry_id: string;
  entry_type: string;
  canonical_name: string;
  revision: number;             // exact integer in [0, 2^53]
  summary?: string;
  layers: ("l0" | "l1")[];      // canonical ["l0"] or ["l0", "l1"]
  outline?: HydrationHandle[];  // present iff "l1" ∈ layers; [] when the entry has no sections
}
```

`port.knowledge.get` returns one bare `KnowledgeViewEntry`; `port.scope.list_knowledge_entries` returns a bare `KnowledgeViewEntry[]`. The request already identifies the shape, so no wrapper or discriminator is added.

`summary` copies `KnowledgeEntry.body.summary` verbatim when that member is present and a string; it is never trimmed, coerced or replaced by the assemble `snippet`. L1 adds handles and never section or descendant bodies. A request names only the selected node and never implicitly traverses children.

### Section catalog and pinned handles

Sections are provider-defined catalog data carried by a protocol-defined handle. The protocol does not add a `sections` member to `KnowledgeEntry.body`, infer sections from `body` or `source_anchor`, or prescribe a provider's parser. Providers own section discovery, identifiers, labels, text, encoding, byte ranges, digests and deterministic outline order.

A provider exposes its catalog through `KnowledgeViewPort.getKnowledgeViewSectionCatalog` / `get_knowledge_view_section_catalog(entry_id, revision)`, keyed by exactly one `(entry_id, revision)`. The projector validates that the returned catalog names the requested entry and revision and that its `sections` is an array; a catalog for another entry or revision fails closed.

```ts
interface HydrationHandle {
  entry_id: string;
  revision: number;             // exact integer in [0, 2^53]
  section_id: string;           // non-empty; opaque within (entry_id, revision)
  label: string;                // required, non-empty navigation text
  byte_size: number;            // exact UTF-8 byte length, >= 0
  byte_range?: { start: number; end: number }; // optional half-open UTF-8 [start, end)
  digest?: { algorithm: "sha256"; value: string }; // 64 lowercase hex over section bytes
}
```

- A handle pins `(entry_id, revision, section_id)`. It is data, not a credential: anyone may construct one and it grants nothing. Hydration re-authorizes every handle against the entry's current disclosure and the caller's admitted scope before any byte is read.
- `section_id` is non-empty, opaque and stable only within one `(entry_id, revision)`; it is not globally unique and carries no meaning across revisions. Duplicate `section_id` values inside one catalog are rejected.
- `label` is required non-empty text so an L1 outline is navigable without a further read. The protocol constrains presence and non-emptiness, not provider wording.
- `byte_size` is the exact number of bytes in the pinned section text encoded as UTF-8. Zero is valid.
- When `byte_range` is present, `0 <= start <= end`, both endpoints are exact integers in `[0, 2^53]`, and `end - start === byte_size`. The range is relative to the provider-defined canonical UTF-8 entry representation for that `(entry_id, revision)`, not to the whole source and not to `SourceAnchor.span`; all ranged handles for one revision use the same representation. When absent, the handle still pins `(entry_id, revision, section_id)` and `byte_size` but makes no offset claim.
- `digest`, when present, is `{algorithm: "sha256", value: <64 lowercase hex>}` over the exact UTF-8 section bytes. It is independent of `byte_range`, grants no access and does not authenticate the provider. The projector verifies the declared digest against the section bytes it computed; a mismatch fails the request.
- Outline order is provider-defined and deterministic for a revision.

An entry with no sections requested at L1 returns `outline: []` and the request succeeds. An empty outline is a fact about the entry, not an unsupported feature.

Malformed provider catalog data fails the whole operation with `INVALID_PACKET_INPUT` and `details.field` naming the offending member (`section_id`, `label`, `text`, `byte_range`, `digest`, `sections`); the host never emits a partial outline or silently drops a section.

### Candidate revision requirement

`KnowledgeEntry.revision` stays optional in the data model for baseline compatibility. Every authorized candidate adapted to a view response must carry a concrete revision: an exact integer in `[0, 2^53]`. An absent or malformed revision rejects the whole operation with `INVALID_PACKET_INPUT` and `details = {entry_id, field: "revision", capability}`; no entry, list or partial result is returned. Revision `0` is a real revision and is never synthesized, and absence is never a wildcard.

`details.capability` is `spoke-assemble-exclusion` whenever exclusion is active, otherwise `spoke-knowledge-view`. On the `assemble` path the full authorized candidate set is checked before any exclusion, truncation or section-catalog read, so a provider error can never mask the frozen missing-revision refusal. On the knowledge get/list path the revision is checked before any catalog read for that entry.

A knowledge get/list **without** `knowledge_view` keeps the full `KnowledgeEntry` / `KnowledgeEntry[]` response and its existing optional `revision`, whether or not the view capability is negotiated.

### Refusals and precedence

View handling is first-refusal-wins over one ordered chain: layer-set shape, capability membership, L2 support, authorization/admission, provider reads.

| Condition | Outcome |
|---|---|
| `layers` outside `l0` / `l1` / `l2`, an empty set, or a duplicate layer | Ordinary schema decoding failure: `INVALID_INPUT`, no `details.reason`, no partial result. Runs before every capability verdict and before any port read. |
| A present `knowledge_view` that is not an object, or carries a member outside `layers` | `INVALID_INPUT` at the raw shape gate. An absent member declares no view requirement. |
| A shape-valid view request without negotiated `spoke-knowledge-view` | `capability_missing` before admission or any provider call. |
| `l2` in a get/list/assemble layer set with the capability negotiated | Schema-valid but receiver-unsupported: `invalid_input`, `details.reason = "unsupported_view_layer"`, `details.layer = "l2"`. No entry, span or fallback body. |

No requested layer is silently dropped or substituted, and there is no flat full-entry fallback.

On `assemble` the view conjunct runs after request shape, the conditional `ke-ownership` conjunct, the `spoke-cognition` conjunct and the `spoke-assemble-exclusion` conjunct, and before admission or any provider call. On the two knowledge reads it runs after the raw payload/ownership denials and the cognition gate, and before admission or any port read.

### Serving and ordering

The authorization/disclosure/scope pipeline is unchanged. Candidates are filtered by the effective scope and disclosure before projection; the Connect responder narrows the declared `Scope` to the authenticated peer's admitted scope before any port read and answers `NOT_AUTHORIZED` for an out-of-admission scope.

View projection adds no ordering of its own to `assemble`. Previously frozen ordering still holds: shape validation, pre-handler capability conjuncts, authorization/disclosure/scope filtering with full-set revision validation, exact `(entry_id, revision)` exclusion on packet `entries`, then `max_entries` truncation of the survivors. Excluded entries do not consume the packet budget and cognition is identical with and without exclusion.

Section catalogs are provider work, so they are read only where needed:

- On get/list, an L0-only request performs no catalog read. A bare get L1 request reads the selected entry revision's catalog once; a list L1 request reads exactly one catalog per listed entry revision, each after admission and the authorized read.
- On `assemble`, L0-only performs no catalog read. For an L1 request the host validates every authorized candidate's revision, applies exclusion and `max_entries`, and then reads catalogs only for the surviving entries. A dropped candidate never needs a catalog and cannot fail the request through one.
- When L1 is requested and no `KnowledgeViewPort` is available, the operation refuses `CAPABILITY_PORT_MISSING` with `details.method = "getKnowledgeViewSectionCatalog"` rather than serving a catalog-less outline.

### Pinned hydration (`knowledge.hydrate`)

`knowledge.hydrate` is the only operation that returns L2. It is a read-only, capability-gated operation with no idempotency key, one static dispatch row (`spoke-knowledge-view`), and no scope member: the authenticated peer's admitted principal and scope authorize every handle.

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

The request object and every handle object are closed. Unknown members are selected in UTF-16 code-unit order within the object being checked, so the diagnostic never depends on JSON member order. An unknown request-object member is `INVALID_INPUT` with `details.field = "handles"` and no partial result; the selected key is not named at that level. An unknown handle member is `INVALID_INPUT` with `details.field = "handles[i].<member>"`, naming the smallest unknown key in that handle. Request-shape checks follow envelope authentication and its exact-integer checks, and precede the capability gate, admission and any provider work.

A malformed success is a different layer and a different code: both RemoteAdapter clients reject an unknown `{spans}` member, an unknown span member, or any other closed-shape violation as `INTERNAL_ERROR` with `details.kind = "transport"`, never protocol `INVALID_INPUT` (§Connect and RemoteAdapter surface). Request order is the serving order; it is not sorted or normalized.

**Shape gate.** The complete handle set is validated before capability, admission or any port call. A rejected set fails the whole request with `INVALID_INPUT`, `details.field` naming `handles` or `handles[i].<member>`, and no partial result:

- `handles` must be an array of 1–1000 handles; empty, oversized or non-array fails with `details.field = "handles"`.
- A handle object is closed and carries `entry_id`, `revision`, `section_id`, `label`, `byte_size`, optional `byte_range` and optional `digest`; unknown members are rejected.
- `entry_id`, `section_id` and `label` are strings, `section_id` and `label` non-empty.
- `revision`, `byte_size`, `byte_range.start` and `byte_range.end` are exact integers in `[0, 2^53]`; `byte_size` is `>= 0`, and `byte_range`, when present, satisfies `start <= end` and `end - start === byte_size`.
- `digest`, when present, is `{algorithm: "sha256", value: <64 lowercase hex>}`.
- Two handles sharing `(entry_id, revision, section_id)` fail the whole request.

**Serving order (first refusal wins).** In-process: request shape → hydration-port availability (`CAPABILITY_PORT_MISSING`, `details.method = "readKnowledgeHydrationSpan"`) → one port call per handle in request order. Capability membership is a dispatch precondition, not a property of the pure operation.

Connect: envelope authentication, including the exact-integer guard over `handles[].revision`, `.byte_size`, `.byte_range.start` and `.byte_range.end` → raw request shape gate (placed **before** the dispatch gate, so a malformed, empty or oversized set answers `INVALID_INPUT` even on an unnegotiated session) → dispatch gate (`capability_missing` when `spoke-knowledge-view` is not in `negotiated_capabilities`) → hydration service-face probe (`CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"`, never `op_unsupported`) → authenticated-peer admission (`NOT_AUTHORIZED` for a refused admission, with no `details` and zero port calls) → the same per-handle walk.

**Provider port.** Hydration is a single-method port beside `KnowledgeViewPort`, not a member of it and never `HistoryPort`:

```ts
export interface KnowledgeHydrationPort {
  readKnowledgeHydrationSpan(
    principal: Principal,
    scope: Scope,
    handle: HydrationHandle,
  ): Promise<SpokeResult<KnowledgeHydrateSpan | undefined>>;
}

export interface KnowledgeHydrationPorts {
  asKnowledgeHydration?: () => KnowledgeHydrationPort | undefined;
}
```

Rust mirrors it as `KnowledgeHydrationPort::read_knowledge_hydration_span(&Principal, &Scope, &HydrationHandle) -> SpokeResult<Option<KnowledgeHydrateSpan>>` with send/sync bounds and `KnowledgeHydrationPorts::as_knowledge_hydration`. The library calls it exactly once per valid handle, in request order, with the admitted principal and scope and the whole handle. The provider atomically re-authorizes that handle against the entry's current disclosure, the principal and the scope **inside that call**, then reads the pinned span or returns `undefined` / `None` without reading bytes. The library never authorizes, batches or caches on the provider's behalf, and the port carries no request id or batch context, so no grant can be amortized across requests by the contract. How the provider stores or retains span bytes is not prescribed.

**One call per handle bound.** The walk stops at the first fault: at most one port call per handle in request order until that point, at most one provider byte read per served span, and zero byte reads for an unservable handle. A mixed request succeeds with its servable spans as a subsequence of the requested handles.

**Serve budget versus walk.** On a served request, the Connect serve budget (`invoke_timeout_ms` / `invokeTimeoutMs`) bounds the signed response wait, not the walk. Expiry answers one `INTERNAL_ERROR` with `details.kind = "timeout"`; a walk already invoked for an N-handle request keeps issuing up to N serial provider calls whose result is discarded (Rust leaves the spawned invocation task to finish; TypeScript stops awaiting the promise and consumes the late settlement). A zero budget answers that timeout before invocation. Hosts size the budget for the largest handle set they serve, because `handles × provider latency` can exceed it.

**Generic absence.** A handle the host cannot serve — unknown entry, unknown section, pruned or not-retained revision, non-disclosable entry, out-of-scope entry — is answered by **omitting** its span. The response carries no marker, code or count for absent handles, so retention, disclosure and existence state cannot leak. Hydration never substitutes a newer revision, a sibling or a full entry.

**Verification and provider faults.** Each returned span is verified before it is admitted, first fault winning: the echoed `handle` must equal the requested handle member for member (`details.field = "handle"`), the UTF-8 length of `text` must equal `byte_size` (`"byte_size"`), and a carried `digest` must be recomputed as SHA-256 (`"digest"`). A verification fault rejects the whole request with `INVALID_PACKET_INPUT` and `details = {entry_id, section_id, field, capability: "spoke-knowledge-view"}`. A provider reject passes through unchanged — its code and details are the request's failure — and stops the walk. Neither fault is ever a success, a generic absence or a newer revision, and later handles get no call.

**No implicit traversal.** Hydration returns only the spans named by the request. It does not expand a container, list sibling sections or fetch descendants; a caller obtains another section by asking for its handle.

### Connect and RemoteAdapter surface

Connect declares the requirement on the raw payload: only an object-valued `knowledge_view` on `port.knowledge.get`, `port.scope.list_knowledge_entries` or `assemble` is a declared view request; an absent member declares nothing, and a present non-object is `INVALID_INPUT` at the shape gate. The signed `ErrorEnvelope` carries the same codes and details as the in-process `SpokeResult`; a malformed request answers `INVALID_INPUT`, and an unnegotiated view answers `capability_missing`, both before handler side effects.

`RemoteAdapter` adds two view methods next to the unchanged baseline methods:

| TypeScript | Rust | Sends | Returns |
|---|---|---|---|
| `getKnowledgeEntryView(entryId, knowledgeView, scope = null)` | `get_knowledge_entry_view(entry_id, knowledge_view, scope)` | `port.knowledge.get` with `{ entry_id, knowledge_view }` | bare `KnowledgeViewEntry` |
| `listKnowledgeEntriesView(scope, knowledgeView)` | `list_knowledge_entries_view(scope, knowledge_view)` | `port.scope.list_knowledge_entries` with `{ scope, knowledge_view }` | bare `KnowledgeViewEntry[]` |

The get view method follows the optional-scope marker rule of the baseline scoped get; the list method always sends its required scope. The client binds a success to the request it sent: an entry id mismatch, a layer list other than the requested canonical layers, `outline` present without L1 or absent with L1, or any malformed handle is a transport fault (`INTERNAL_ERROR`, `details.kind = "transport"`), never a success. The same gate rejects a view success a session did not negotiate.

Hydration is one whole-operation row, not a `port.*` method:

| TypeScript | Rust | `op` | Request `payload` | Success `payload` | Required capability |
|---|---|---|---|---|---|
| `hydrateKnowledge(request)` | `hydrate_knowledge(&request)` | `knowledge.hydrate` | `KnowledgeHydrateRequest` itself | `KnowledgeHydrateResponse` (`{ spans }`) | `spoke-knowledge-view` |

Both methods send the request object unwrapped and take no principal, scope or method-name argument: the session's authenticated peer is the only identity, and the host admits it. The TypeScript method snapshots the whole caller request before sending. The client binds the success to that snapshot: the session negotiated `spoke-knowledge-view`; the payload is the closed `{spans}` object; the bound request carries no duplicate `(entry_id, revision, section_id)` identity; each span is a closed `{handle, text}` whose handle deep-equals one requested handle, at most once, in request order (a subsequence); each `text` UTF-8 length equals `byte_size`; and a carried `digest` is recomputed over the text bytes. Any violation — including a success a session did not negotiate — is `INTERNAL_ERROR` with `details.kind = "transport"`, never a success. A server-detected digest fault arrives instead as the signed `INVALID_PACKET_INPUT` envelope.

On the serving side, `RemoteHydrationService` is the connect-owned seam in both stacks and `HydrationPortService` implements it over a provider `KnowledgeHydrationPort`: a foreign op answers `CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"`, the raw shape gate runs again, the authenticated peer is admitted through `HydrationAdmission` (`= HistoryAdmission`), and the call delegates to the shared `hydrateKnowledge` walk. The constant is `KNOWLEDGE_OP_HYDRATE = "knowledge.hydrate"` in both stacks. The service is read-only: no idempotency key, dedup or outcome-uncertainty envelope.

### Composition with assemble exclusion

`revision` appears on every returned `AssembleEntry` when either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated, and is set once. The view members `summary`, `layers` and `outline` appear only when the request carries `knowledge_view` and the capability is negotiated; `snippet` stays baseline-owned and independent of both capabilities. `AssemblePacket` gains no view echo or count.

A packet is byte-identical to the baseline shape only when neither capability is negotiated and no view is requested. A host serving both capabilities produces one packet that is conformant under both contracts.

## Invariants

- `spoke-knowledge-view` is optional, declared in the host manifest and negotiated by exact membership; a view-requiring request without it answers `capability_missing` with no handler side effect.
- `knowledge_view` is request-carried on `port.knowledge.get`, `port.scope.list_knowledge_entries` and `AssembleRequest`; it is never a member of the shared `Scope`.
- A layer set is non-empty and unique, and input order has no meaning. L1 implies L0; the only normalisation is adding L0.
- L0 returns identity, a concrete revision and a verbatim optional summary; L1 adds exactly one pinned handle per section and never section text.
- L2 is refused by every view-bearing read with `details.reason = "unsupported_view_layer"`; it is served only by `knowledge.hydrate`, never degraded to a full entry.
- `knowledge.hydrate` is a capability-gated read-only operation with one static row (`spoke-knowledge-view`), a 1–1000 closed handle set, and duplicate `(entry_id, revision, section_id)` rejection before capability, admission or any port call.
- Hydration calls the single-method provider port exactly once per valid handle, in request order, until the first fault; the provider re-authorizes that handle inside the call and reads at most one span byte range.
- An unservable handle is a generic absence: its span is omitted, with no marker, code or count, and never a newer revision or full entry.
- A provider reject passes through unchanged; an echo, UTF-8 length or digest fault rejects the whole request with `INVALID_PACKET_INPUT` and the fixed `details` shape; neither is a success.
- Both RemoteAdapter hydration clients bind a success to the sent request and reject an unnegotiated, unknown, reordered, duplicated or size/digest-inconsistent span as `INTERNAL_ERROR` with `details.kind = "transport"`.
- Unknown layers, empty sets and duplicates are schema failures (`INVALID_INPUT`, no `details.reason`).
- Every view candidate carries a concrete revision; absence fails the whole operation with `INVALID_PACKET_INPUT` and the fixed capability attribution.
- A handle pins `(entry_id, revision, section_id)`, carries a required non-empty label and exact UTF-8 byte size, and may carry a consistent half-open range and a verified SHA-256 digest; it grants no authority.
- Providers own section discovery, identifiers, labels, text, encoding, ranges, digests and deterministic outline order; no section catalog is added to `KnowledgeEntry.body`.
- Authorization, disclosure and scope filtering precede projection; revision validation precedes catalog reads; exclusion and truncation precede assemble catalog reads.
- Baseline get/list responses and baseline `AssembleEntry` remain unchanged when no view is requested and neither composing capability is negotiated.

## Where it lives

- Wire schemas: `schemas/data/knowledge-view.schema.json`; `schemas/ops/knowledge-hydrate-request.schema.json` / `knowledge-hydrate-response.schema.json`; the view member on `schemas/ops/assemble-request.schema.json`; view members on `schemas/data/assemble-packet.schema.json`. The `knowledge_view` member of the two knowledge-read port payloads has no standalone schema file; it is validated by the port and Connect payload validators (`validateKnowledgeViewCarrier`, `validateKnowledgeViewLayers`).
- Generated contracts: `packages/spoke-schemas/src/generated/` and `crates/spoke-schemas/src/generated/`.
- Projection, validation and composition: `packages/spoke-operations/src/knowledge-view.ts`, `packages/spoke-operations/src/knowledge-hydration.ts`, `packages/spoke-operations/src/adapter/orchestrate.ts`, `packages/spoke-operations/src/assemble/builder.ts`; Rust mirrors in `crates/spoke-operations/src/knowledge_view.rs`, `crates/spoke-operations/src/knowledge_hydration.rs`, `crates/spoke-operations/src/adapter/orchestrate.rs`, `crates/spoke-operations/src/assemble.rs`.
- Provider port: `KnowledgeViewPort` / `KnowledgeViewPorts` in `packages/spoke-operations/src/adapter/` and `crates/spoke-operations/src/adapter/ports.rs`; `KnowledgeHydrationPort` / `KnowledgeHydrationPorts` in the same locations.
- Connect and client: `packages/spoke-connect-ts/src/remote/responder.ts`, `packages/spoke-connect-ts/src/remote/serve_ports.ts`, `packages/spoke-connect-ts/src/remote/remote-adapter.ts`, `packages/spoke-connect-ts/src/remote/payload.ts`, `packages/spoke-connect-ts/src/core/dispatch.ts`, `packages/spoke-connect-ts/src/core/envelope-auth.ts`; Rust mirrors in `crates/spoke-connect/src/remote/` and `crates/spoke-connect/src/core/`.
- Shared provider-neutral vectors: `fixtures/knowledge-ops/assemble-exclusion-vectors.json`, groups `view-shape`, `section-handles`, `capability-composition`, `candidate-revision`; `fixtures/knowledge-ops/hydration-decision-vectors.json` for the hydration decision table; `fixtures/knowledge-ops/README.md` maps each vector group to its executable harness.

## Change obligations

- A change to the layer set, `KnowledgeViewEntry` or `HydrationHandle` shape updates `schemas/data/knowledge-view.schema.json`, both generated contract trees, this page, and §AssemblePacket in [`spoke-data-model.md`](spoke-data-model.md) together.
- A change to the view gate, refusal precedence or serving order updates this page, [`spoke-connect.md`](../connect/spoke-connect.md) §Op dispatch gate, and the shared vectors.
- A change to the assemble composition or `AssembleEntry.revision` updates this page, [`spoke-ops.md`](spoke-ops.md) §Capability-gated exclusion and revision composition, and the implemented ADR's composition table.
- A change to the hydration request/response shape, port signatures or verification order updates this page, both generated contract trees, [`spoke-data-model.md`](spoke-data-model.md) §Knowledge views and [`spoke-connect.md`](../connect/spoke-connect.md) §Op dispatch gate together.
- A change to the `RemoteAdapter` view or hydration methods updates this page and [`spoke-remote-adapter.md`](../adapters/spoke-remote-adapter.md).
