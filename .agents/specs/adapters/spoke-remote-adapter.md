# RemoteAdapter + message-oriented Transport

> **Owns:** Library-level decisions for the single-peer remote `BaselinePorts` adapter over connect, the multi-peer capability router over registered adapters, and the message-oriented Transport seam in spoke-connect.  
> **Status:** Implemented — normative surface in `@42ch/spoke-connect` (TS `./remote` subpath) and `spoke-connect` (Rust `remote-adapter` feature).  
> **Does not own:** Wire schema changes or in-repo WebSocket clients.

## Scope

This page records the shipped library-level decisions for the single-peer remote `BaselinePorts` adapter over connect, the multi-peer capability router built over registered adapters, the message-oriented `Transport` seam, and the native-binding FFI faces (D1–D17), together with the error mapping and the TS↔Rust parity boundary consumers build against. Wire schema changes and in-repo WebSocket clients are out of scope.

## Current state

### Relationship

| Document | Role |
|----------|------|
| [`spoke-connect.md`](../connect/spoke-connect.md) | Normative connect wire, session-core, framing, dispatch gate |
| [`spoke-operations.md`](../protocol/spoke-operations.md) | Port families, orchestration, `SpokeResult` |
| [`2026-08-01-spoke-connect-ts-route.md`](../../adr/implemented/architecture/2026-08-01-spoke-connect-ts-route.md) | Language-native client route decision (pure-TS primary, js-libp2p fallback) |
| This document | RemoteAdapter placement, Transport seam, port-method invoke mapping, error and concurrency rules |

### Surface rules

#### D1 — RemoteAdapter sits above session-core

`RemoteAdapter` lives in spoke-connect as an opt-in surface that **reuses** session-core (allowlist, hello crypto, nonce, sequence, correlation, dispatch gate, capability-token) and **does not** expand the TS↔Rust session-core parity table. Transports remain outside that parity surface.

#### D2 — Drop-in async BaselinePorts

`RemoteAdapter` implements the async `BaselinePorts` (seven families) in both TypeScript and Rust, so consumers call `orchestrateUpsert(remoteAdapter, request)` (and other baseline orchestrators) without transport or verification callsites. Public surface = async `BaselinePorts` + dial/connect constructor + read-only session metadata + `close`.

#### D3 — Message-oriented Transport seam

spoke-connect defines a **message-oriented** `Transport` (`send` / `recv` of one connect envelope’s bytes per call). This matches §Transport framing in [`spoke-connect.md`](../connect/spoke-connect.md) (one JSON document = one envelope). WebSocket and other product transports are **external**; spoke-connect ships a loopback/in-memory Transport for tests. Byte-stream carriers document length-prefix (or equivalent) delimiting as transport-adapter-owned.

Shipped shape (TS `Transport` interface; Rust `spoke_connect::remote::Transport` trait with `async fn send(&self, &[u8]) -> Result<(), TransportError>` / `async fn recv(&self) -> Result<Vec<u8>, TransportError>` / `async fn close(&self)` default no-op, `Send + Sync`):

```ts
export type EnvelopeBytes = Uint8Array; // bytes of exactly one UTF-8 JSON connect envelope

export interface Transport {
  send(envelope: EnvelopeBytes): Promise<void>; // one envelope per call
  recv(): Promise<EnvelopeBytes>;               // rejects on transport close (fail-fast)
  close?(): void | Promise<void>;               // optional, idempotent
}
```

`loopbackTransportPair()` / `loopback_transport_pair()` return the client+server ends of one in-memory connection; closing either end fails the peer's pending `recv` like a real connection drop.

#### D4 — Port-method ops over open vocabulary (no schema change)

Two remote shapes share one open vocabulary and one envelope family:

- **Port-method ops** — one `port.*` invoke per `BaselinePorts` method, so the caller keeps the orchestration (`orchestrate*` runs locally) and performs remote I/O per port call.
- **Whole-operation ops** — one core-op invoke whose `payload` is an existing ops request envelope and whose success `payload` is that operation’s response envelope, so the **serving** host runs the orchestration. `extract` and `assemble` are the shipped rows of this shape (see their rows below).
- **Family-prefixed typed-method ops** — one `memory.*` invoke per typed `MemoryPort` method, so the caller keeps the orchestration and the **serving** host owns the memory provider. 34 rows: 26 core, 3 reflection, 5 transfer ([`spoke-memory.md`](../memory/spoke-memory.md) §4.1, §7).

Each BaselinePorts method maps to a connect invoke with:

- `op` under the reserved product prefix `port.*` (open string; not the core ops list `upsert` / `check` / …);
- `payload` as existing `OpaqueJson` carrying method arguments (snake_case field names);
- success `payload` carrying the success value `T`;
- failure via existing `ConnectInvokeResponse` error branch + shared `ErrorEnvelope`.

Whole-operation ops use the core `op` string itself — no `port.*` prefix and no entry in the port-method catalogue — which is why the core ops vocabulary stays available to the remote surface. `port.knowledge.get`, `port.knowledge.put`, and `port.scope.list_knowledge_entries` require `spoke-knowledge` explicitly in `negotiated_capabilities`; `spoke-baseline` authorizes only baseline ops and satisfies neither that requirement nor the scoped face. A host that previously relied on its baseline declaration adds `spoke-knowledge` and attaches the scoped knowledge face. The remaining baseline port ops require `spoke-baseline`, authorized through the existing product `op_capability_requirements` map on hosts; the optional rows register `port.computable.project` / `port.computable.compute` → `l2-computable` and `port.fork.list_timeline_events` → `l5-fork` in the same map.

Catalogue (baseline + optional, shipped):

| Method | `op` | Request `payload` | Success `payload` |
|--------|------|-------------------|-------------------|
| `getKnowledgeEntry` | `port.knowledge.get` | `{ "entry_id": string, "scope"?: Scope }` | `KnowledgeEntry` |
| `putKnowledgeEntry` | `port.knowledge.put` | `{ "entry": KnowledgeEntry, "expected_base_revision": number \| null, "scope"?: Scope }` | `KnowledgeEntry` |
| `getRelation` | `port.relation.get` | `{ "relation_id": string }` | `Relation` |
| `putRelation` | `port.relation.put` | `{ "relation": Relation, "expected_base_revision": number \| null }` | `Relation` |
| `listKnowledgeEntries` | `port.scope.list_knowledge_entries` | `{ "scope": Scope }` | `KnowledgeEntry[]` |
| `listTimelineEvents` | `port.scope.list_timeline_events` | `{ "scope": Scope }` | `TimelineEvent[]` |
| `putFindings` | `port.finding.put` | `{ "findings": Finding[] }` | `Finding[]` |
| `listRules` | `port.rule.list` | `{ "rule_refs": string[] }` | `Rule[]` |
| `project` | `port.computable.project` | `ProjectRequest` (snake_case) | `ProjectResponse` |
| `compute` | `port.computable.compute` | `ComputeRequest` (snake_case) | `ComputeResponse` |
| `listForkTimelineEvents` | `port.fork.list_timeline_events` | `{ "scope": Scope }` — `fork_id` on the `Scope` | `TimelineEvent[]` |
| `listPeerHostCapabilityManifests` | `port.host.list_peer_manifests` | `{}` | `HostCapabilityManifest[]` |
| `getHostCapabilityManifest` | *(none — session cache)* | — | remote hello `host`, cached at establish, **no round-trip** |

Whole-operation rows (shipped):

| Method | `op` | Request `payload` | Success `payload` | Required capability |
|--------|------|-------------------|-------------------|---------------------|
| `extract` | `extract` — a core op, **not** `port.*`, not a `PORT_OPS` catalogue member | `ExtractRequest` itself (`run_id`, `sources`, optional `entry_types` / `extensions`) — no `{ request }` wrapper | `ExtractResponse` success branch `{ candidates, run, extensions? }` — no `{ result }` wrapper | `ke-extraction` |

Additional whole-operation row (shipped):

| Method | `op` | Request `payload` | Success `payload` | Required capability |
|--------|------|-------------------|-------------------|---------------------|
| `assemble` | `assemble` — a core op, **not** `port.*`, not a `PORT_OPS` catalogue member | `AssembleRequest` itself (`scope`, optional `max_entries` / `exclude_injected` / `extensions`) — no `{ request }` wrapper | `AssembleResponse` success branch `{ packet }` — no `{ result }` wrapper | `spoke-baseline`; **plus** `spoke-assemble-exclusion` when `exclude_injected` is present and non-empty |

The method is inherent and async on the adapter in both languages — `RemoteAdapter.extract(request: ExtractRequest): Promise<SpokeResult<ExtractResponse>>` / `RemoteAdapter::extract(&self, request: ExtractRequest) -> SpokeResult<ExtractResponse>` — and deliberately sits outside the `port.*` method catalogue, because it delegates a whole operation rather than one port call. The serving host owns the extraction port, the loaded input value and the run extractor; the request carries no loaded value, no host closure and no callback, so nothing from the in-process loader crosses the wire. A malformed success payload rejects `INTERNAL_ERROR` with `details.kind = "transport"` (the Rust decode failure and the TS success-shape gate agree), and the wire refusal is the D7 dispatch-deny row — the dialer holds no local capability table and never pre-denies. The FFI face of the same operation is D16: the dialer-side `RemoteAdapterFFI.extract(extract_request_json)` and the serving-side `PortsHandler.extract(extract_request_json)`, both synchronous `Result<String, FfiError>` over JSON-string boundaries.

`assemble` is a shipped whole-operation row: `RemoteAdapter.assemble(request: AssembleRequest): Promise<SpokeResult<AssembleResponse>>` / `RemoteAdapter::assemble(&self, request: AssembleRequest) -> SpokeResult<AssembleResponse>` sends the request itself and decodes the `AssembleResponse` success branch — no `{ request }` / `{ result }` wrapper. The serving host validates the full request, admits and narrows through its knowledge face, and serves through `orchestrateAssemble` on its existing baseline face; a valid non-empty `exclude_injected` reaches the handler only when the session negotiated `spoke-assemble-exclusion`, and a declared `knowledge_view` only when it negotiated `spoke-knowledge-view`, each refusal mapped by the dialer through D7 to `CAPABILITY_PORT_MISSING` with `details.wire_code` preserved. Full-request shape validation runs before the payload-dependent conjuncts on both Connect paths, ownership before cognition before exclusion before view, all before admission or handler activity, so a malformed pair is `INVALID_INPUT` and a shape-valid unnegotiated requirement is `capability_missing`, each with zero provider and raw-handler calls. The serving host also binds the request to the authenticated peer's admitted knowledge scope before any port read (the same admission seam as the scoped knowledge ops): a declared scope outside admission, or an absent admission face, is `NOT_AUTHORIZED` — an existing wire code, no new refusal — and reads no port. A conforming `INVALID_PACKET_INPUT` reject (absent candidate revision) maps back to `INVALID_PACKET_INPUT`; a malformed capability-gated success missing `revision` or carrying malformed view members is `INTERNAL_ERROR` with `details.kind = "transport"`.

**Knowledge view rows (shipped).** The view surface reuses the two knowledge-read ops rather than adding catalogue members; each method sends the op's payload with `knowledge_view` attached and decodes a bare view payload.

| TypeScript | Rust | `op` | Request `payload` | Success `payload` | Required capability |
|---|---|---|---|---|---|
| `getKnowledgeEntryView(entryId, knowledgeView, scope = null)` | `get_knowledge_entry_view(entry_id, knowledge_view, scope)` | `port.knowledge.get` | `{ entry_id, knowledge_view, scope? }` | `KnowledgeViewEntry` | `spoke-knowledge`; **plus** `spoke-knowledge-view` |
| `listKnowledgeEntriesView(scope, knowledgeView)` | `list_knowledge_entries_view(scope, knowledge_view)` | `port.scope.list_knowledge_entries` | `{ scope, knowledge_view }` | `KnowledgeViewEntry[]` | `spoke-knowledge`; **plus** `spoke-knowledge-view` |

The get view method follows the optional-scope marker rule of the baseline scoped get; the list method always sends its required scope. The client binds a success to the request it sent: an entry-id mismatch, a layer list other than the requested canonical layers, `outline` present without L1 or absent with L1, or a malformed handle is `INTERNAL_ERROR` with `details.kind = "transport"`, never a success, and the same gate rejects a view success a session did not negotiate. The layer, handle and refusal contracts are [`spoke-knowledge-view.md`](../protocol/spoke-knowledge-view.md).

**Hydration row.** Pinned L2 delivery is a whole-operation row, gated on `spoke-knowledge-view`, with no `port.*` catalogue member:

| TypeScript | Rust | `op` | Request `payload` | Success `payload` | Required capability |
|---|---|---|---|---|---|
| `hydrateKnowledge(request)` | `hydrate_knowledge(&request)` | `knowledge.hydrate` | `KnowledgeHydrateRequest` itself (`handles`) | `KnowledgeHydrateResponse` (`{ spans }`) | `spoke-knowledge-view` |

Both methods take no principal, scope or method-name argument — the authenticated peer is the identity — and send the request object unwrapped. The TypeScript method deep-snapshots the whole caller request before sending, so success binding never observes later caller mutation. The client binds the success to that snapshot: the session negotiated `spoke-knowledge-view`; `payload` is the closed `{spans}` object; the bound request carries no duplicate `(entry_id, revision, section_id)` identity; each span is a closed `{handle, text}` whose handle deep-equals one requested handle, at most once, in request order (a subsequence); each `text` UTF-8 length equals `byte_size`; and a carried `digest` is recomputed as SHA-256 over the text bytes. Any violation — an unnegotiated success included — is `INTERNAL_ERROR` with `details.kind = "transport"`, never a success. A server-detected digest fault instead arrives as the signed `INVALID_PACKET_INPUT` envelope, and a provider reject passes through with its original code and details.

Serving uses the connect-owned `RemoteHydrationService` seam in both stacks: `HydrationPortService` implements it over a provider `KnowledgeHydrationPort`, answers a foreign op with `CAPABILITY_PORT_MISSING` (`details.method = "readKnowledgeHydrationSpan"`), re-runs the raw shape gate, admits the authenticated peer through `HydrationAdmission` (the history admission context; a refusal answers `NOT_AUTHORIZED` with no `details` and no port call), and delegates to the shared `hydrateKnowledge` walk. The service is read-only: no idempotency key, dedup or outcome-uncertainty envelope, and a zero serve budget answers the ordinary serve timeout before invocation. The serve budget bounds the signed response, not the walk: after expiry an invoked walk continues one serial provider call per remaining handle and discards the result.

**`memory.*` rows (shipped, reserved product prefix).** The optional family maps one `MemoryPort` method to one `memory.*` op — 26 core, 3 reflection (`memory.reflections.state` / `.list` / `.generate`), 5 transfer (`memory.exports.create` / `.get`, `memory.imports.stage` / `.activate` / `.discard`) — and the method→op table is exported and parity-tested in both languages (`packages/spoke-connect-ts/src/remote/remote-adapter.ts`, `crates/spoke-connect/src/remote/remote_adapter.rs`). `payload` carries the op's existing request envelope and the success `payload` its response envelope — no `{ request }` / `{ result }` wrapper and no `port.*` catalogue entry, because each row delegates a whole typed operation. The client surface is `RemoteAdapter implements BaselinePorts, MemoryPort` (TS) and `impl MemoryPort for RemoteAdapter` (Rust); required capabilities follow the family split (§4.1 of [`spoke-memory.md`](../memory/spoke-memory.md)). Memory rows carry no `Scope`, so the `ke-ownership` conjunct never applies (`MEM-R020`), and an unnegotiated family has no emulation path through baseline objects (`MEM-R019`).

**Scope-bearing rows.** `listKnowledgeEntries` / `listTimelineEvents` / `listForkTimelineEvents` send `{ "scope": <Scope> }` and pass the declared Scope through unchanged (semantic field/value preservation — `viewpoint`, owner and disclosure values are never stripped to make a request succeed). When the declared scope carries a non-empty string `viewpoint`, the request additionally requires the `ke-ownership` capability next to its row capability (`spoke-knowledge` for knowledge listing, `spoke-baseline` for timeline listing, or `l5-fork` for the fork timeline op); the normative predicate lives in [`spoke-connect.md`](../connect/spoke-connect.md) §Op dispatch gate, and its placement across dialer / router / responder is in D7 / D11 / D14. `extract` carries no Scope and is never ownership-gated.

**Optional request scope on knowledge get/put.** `getKnowledgeEntry` / `putKnowledgeEntry` accept an absent or present `scope`, and the scoped dialer surface names it explicitly and requires the argument: `getKnowledgeEntryInScope(entryId: string, scope: Scope | null)` / `putKnowledgeEntryInScope(entry: KnowledgeEntry, expectedBaseRevision: number | null, scope: Scope | null)` in TypeScript (`get_knowledge_entry_in_scope(entry_id: &str, scope: Option<&Scope>)` / `put_knowledge_entry_in_scope(entry: KnowledgeEntry, expected_base_revision: Option<u64>, scope: Option<&Scope>)` in Rust). A `null` scope (Rust `None`) is the unscoped request. Both attach the member only when the session negotiated `spoke-knowledge-scoped`; a caller-named scope without the marker refuses locally as `CAPABILITY_PORT_MISSING` with `details.wire_code = "op_unsupported"`, sending nothing, so a declared scope is never dropped silently. Omitting the scope sends the plain `{ entry_id }` / `{ entry, expected_base_revision }` payload, and a declared scope whose `viewpoint` is non-empty takes the same `ke-ownership` conjunct the query ops take (a `cognition` selection likewise takes `spoke-cognition`). On the responder side the marker gate runs after the declaration-shape check and before those conjuncts, and the declared scope must equal the admitted one.

Optional families (shipped): `project` / `compute` → `port.computable.*` (required capability `l2-computable`); `listForkTimelineEvents` → `port.fork.list_timeline_events` (required capability `l5-fork`). The optional rows are capability-gated exactly like the baseline rows: the responder's dispatch gate evaluates the required capability against `negotiated_capabilities` (the both-hellos intersection, computed at establish), and a gate deny answers the existing dispatch-deny branch (`op_unsupported` / `capability_missing`), mapped by the dialer through the D7 row to `CAPABILITY_PORT_MISSING` with `details.wire_code` preserved. Serving additionally probes the injected provider for the declared family after the gate passes (D14); a declared-but-not-provided fa…

**No schema shape changes** — open `op` + opaque `payload` already carry this design. The connect invoke-request schema’s `op` `description` lists `extract` among the core values; that is documentation inside the existing annotation and changes no shape, schema count or wire code.

#### D5 — HostManifestPort on a single-peer RemoteAdapter

- `getHostCapabilityManifest` → remote peer’s `HostCapabilityManifest` (hello `host`, cached at session establish). Not the local client manifest.
- `listPeerHostCapabilityManifests` → proxy to the remote via `port.host.list_peer_manifests` (peers-only semantics enforced on the host; empty list valid).

Session state is per peer so the multi-peer router (D11) composes multiple RemoteAdapters without changing consumer orchestrator callsites.

#### D6 — Concurrent invokes

Concurrent port calls on one established session are allowed. Outbound `sequence` is allocated atomically at send time (per-peer counter starting at 0, no wrap — exhaustion closes the session). Responses demultiplex on `request_id` (plus echo checks for `session_id` and `sequence`). Completions may arrive out of order. RemoteAdapter owns one receive loop over `Transport.recv`; BaselinePorts callers do not call `recv` directly. Each pending invoke carries an adapter-owned timeout timer; on elapse only that waiter fails (`details.kind = "timeout"`) and the session stays usable. Protocol v1 defines no retry — callers may re-invoke with a fresh `request_id`. In-flight `request_id`s are never reused; duplicate/unknown responses are dropped.

#### D7 — Error mapping

| Class | Surface |
|-------|---------|
| Application / lifecycle rejects (including remote `SpokeRejectCode` on the error branch) | `SpokeResult` reject (preserve codes via existing envelope mapping) |
| Dispatch deny (`op_unsupported` / `capability_missing`) | `SpokeResult` reject `CAPABILITY_PORT_MISSING` with `details.wire_code` |
| Unknown wire codes | `SpokeResult` reject `INVALID_INPUT` with `details.wire_code` |
| Transport I/O | `SpokeResult` reject `INTERNAL_ERROR`, `details.kind = "transport"` |
| Session closed / connection loss | `SpokeResult` reject `INTERNAL_ERROR`, `details.kind = "session_closed"`; adapter → `Closed`, all pending failed |
| Invoke timeout (local outbound waiter) | `SpokeResult` reject `INTERNAL_ERROR`, `details.kind = "timeout"` — synthesized locally when the dialer's own waiter deadline expires (waiter only; the served peer is not informed) |
| Serve wait expiry (serving side) | **Signed** response from the peer: one error envelope with code `INTERNAL_ERROR` and `details.kind = "timeout"`, which the dialer surfaces through the application-reject row above. The responder's local serve budget bounds the signed response wait only; provider work already invoked is not cancelled (D14 serving — an N-handle `knowledge.hydrate` walk continues its serial calls) — the session stays `Established`, the consumed inbound sequence is preserved, and no retry / counter rollback / extra response / capability mutation / forced close follows |
| Panic containment at FFI boundary | `SpokeResult` reject `INTERNAL_ERROR`, `details.kind = "panic"` for panics caught by `catch_unwind` around futures driven by exported FFI-object `block_on` sites (sync port methods, dial, and smoke-host start); waiter only, never unwinds across FFI — `message` carries the raw panic payload (developer-oriented, consistent with uniffi scaffolding). Foreign-callback panics inside `ForeignCallbackTransport` `spawn_blocking` do not use `kind = "panic"`; they fail the blocking join and surface as transport `Io`. |
| Correlation mismatch | `SpokeResult` reject `INTERNAL_ERROR`, `details.kind = "correlation_mismatch"` |
| Sequence exhaustion | `SpokeResult` reject `INTERNAL_ERROR`, `details.kind = "sequence_exhausted"`; session closed |
| Envelope-auth rejection (missing / invalid / session-unbound response or request) | `SpokeResult` reject `INTERNAL_ERROR`, `details.kind` ∈ {`envelope_auth_missing`, `envelope_auth_invalid`, `envelope_auth_session_unbound`} (waiter only; session state untouched, session stays usable) |
| Dial / hello / allowlist / nonce failure | Constructor error — no adapter instance (dial kinds: `config` / `handshake` / `timeout` / `protocol_version_mismatch`) |

**Refusal vocabulary (no new wire codes).** Every capability refusal answers an existing wire code and maps through the dispatch-deny row above to `CAPABILITY_PORT_MISSING` with `details.wire_code` preserved. `op_unsupported` covers the static core-table requirement (`extract → ke-extraction`), the product port-map families, and the conditional `ke-ownership` conjunct of a viewpoint-bearing request; `capability_missing` is the frozen answer for the conditional `spoke-cognition` requirement of a cognition-bearing request (consumer contract §2.1). Both codes are one dialer class; no new `kind` and no new wire code is introduced, and existing recognition of either code from interoperating peers stays intact. A malformed Scope on a Scope-bearing op is the application reject `INVALID_INPUT` — validation before any provider call, not a capability verdict, and it answers first. Router exhaustion is the local terminal `CAPABILITY_PORT_MISSING` with `details.kind = details.wire_code = "no_capable_peer"` (D11): a router label, never a peer-answer code, and never conflated with an injected service's own application reject. The dialer holds no local capability table and never pre-denies an op — a missing requirement always surfaces as the peer's answer through these rows, so no retry against a different peer follows a selected adapter's reject.

Port methods always settle to `SpokeResult`; typed transport errors stay on lower-level connect APIs.

#### D8 — Async Rust ports use `async-trait` + Send futures

Operations port traits use the `async-trait` crate so existing dyn availability probes (`as_computable`, `as_fork_timeline`) stay object-safe. Port method futures are `Send`. The operations crate does not take a runtime dependency for the library itself. The Rust `Transport` trait and the `RemoteAdapter` port impls follow the same `async-trait` + Send convention.

#### D9 — spoke-connect may depend on spoke-operations

spoke-connect depends on spoke-operations for port and result types used by RemoteAdapter — gated so default builds stay lean: the TS `./remote` subpath export (root bundle excludes RemoteAdapter symbols) and the Rust `remote-adapter` cargo feature (default `spoke-connect` builds do not require spoke-operations). Operations stays pure (no reverse dependency on connect).

#### D10 — Per-envelope authentication enforcement (protocol_version 2)

RemoteAdapter enforces envelope-authentication (protocol_version 2 post-hello rules) on every post-hello envelope it emits or accepts, while the hello exchange remains at the core `PROTOCOL_VERSION` until a dedicated hello bump (normative field sets, canonicalization, and verify rules: [`spoke-connect.md`](../connect/spoke-connect.md) §[Envelope authentication (protocol_version 2)](../connect/spoke-connect.md#envelope-authentication-protocol_version-2)):

- **Establish:** the dial verifies the responder hello (`peer_nonce` dial-binding assert) and then the responder's `ConnectSession` snapshot with `spoke-connect-session-jcs-v1` against the responder's hello Ed25519 public key — wire form, before typed deserialization — including the step-6 peer-id binding (`initiator_peer_id` / `responder_peer_id` equal the authenticated hello peer ids). A snapshot that fails verification fails the dial; no adapter instance is created.
- **Invoke — outbound:** every `ConnectInvokeRequest` carries a `spoke-connect-invoke-request-jcs-v1` signature over `{session_id, sequence, request_id, op, payload}` (plus `auth` when attached), computed with the adapter's hello-identity seed. The pending waiter registers synchronously before signing, and sends serialize in allocation order.
- **Invoke — inbound:** every `ConnectInvokeResponse` runs the correlation echo check first and then `spoke-connect-invoke-response-jcs-v1` verification over the exact wire branch against the peer's hello Ed25519 public key. A forged, tampered, stripped-signature, or session-unbound response fails only that waiter and leaves session state untouched; the session stays usable.

The `authenticate_*` / `verify_*` helpers are module-internal (TS) / crate-private (Rust); dialer/client consumers reach enforcement through the adapter surface, and responder-side hosts through the public responder faces (D14 `connectResponder`; serving/FFI faces D13/D16), which keep the helpers unexported. Rejections surface as `SpokeResult` rejects with `INTERNAL_ERROR` and `details.kind` ∈ {`envelope_auth_missing`, `envelope_auth_invalid`, `envelope_auth_session_unbound`} (D7 rows).

#### D11 — Multi-peer capability router (shipped)

A multi-peer capability router (`connectMultiPeerRouter` / `connect_multi_peer_router`) composes N registered per-peer `RemoteAdapter` instances behind the same async `BaselinePorts` surface, so `orchestrate*(router, req)` selects and reaches a capable peer without a per-op `peer_id`. The router sits above the per-peer adapters and below `orchestrate*`; consumers dial each peer's adapter (signed-hello handshake, allowlist, session establishment) and register the established adapter. Shipped in TypeScript (`@42ch/spoke-connect/remote`) and Rust (`remote-adapter` feature) with behavioral parity.

**Registry (`registerPeer` / `unregisterPeer` / `listPeers`):** `registerPeer(adapter)` accepts an established adapter, returns its `peer_id`, and caches the peer's `HostCapabilityManifest` (the `host` field from the authenticated hello) at registration; re-registering the same `peer_id` replaces the stored adapter. `unregisterPeer(peer_id)` removes the peer from selection and leaves the adapter's lifecycle with the consumer; unregistering an unknown `peer_id` leaves the registry unchanged. `listPeers()` returns the registered `peer_id`s in registration order. A registered peer whose session leaves `Established` (e.g. `Closed`, `Disconnected`, `Handshaking`) is excluded from selection on the next call; the registry keeps the peer until the consumer unregisters it.

**Selection (inputs + algorithm):** selection matches each registered peer's cached `HostCapabilityManifest` against the operation request:
- **Hard filters:** the peer's `capabilities[]` includes the operation's required capability (`spoke-baseline` for the `upsert` / `promote` / `relate` / `check` / `assemble` families and the remaining baseline `port.*` ops; explicit `spoke-knowledge` for the three knowledge ops, with no `spoke-baseline` substitution; `l2-computable` for `project` / `compute` and the `port.computable.*` ops; `l5-fork` for `port.fork.list_timeline_events`; `ke-extraction` for the `extract` core op). The `extract` selection row is **inert for the fixed public router surface**: the router keeps its baseline + tools methods and exposes no `extract` method, so the row is exercised through the pure `selectPeerForOp` / `select_peer_for_op` and consumers call `extract` on their per-peer adapter; it carries no preferred role either — serving extraction is a role (`input-source`) that is descriptive, not a selection input, so there is no soft-preference row. When the request declares a non-empty `payload.scope.viewpoint` on a Scope-bearing op, the peer's `capabilities[]` MUST ALSO include `ke-ownership` — the same hard capability filter, never a soft preference, and advertisement alone is not authorization (the selected peer's responder still evaluates the conjunct against its own negotiated set). When the request carries a cognition selection or filter, the peer's `capabilities[]` MUST ALSO include `spoke-cognition`, under the same hard-filter rule. When the request carries a namespace (derived from the payload `Scope`), the peer's `namespaces[]` includes it exactly — v1 namespace matching is exact, so a peer declaring `namespaces: ["*"]` declares the literal string `"*"`; when the peer manifest and the request both declare `authority.scope_key`, the two match exactly, and a single-sided declaration passes that gate. For an `assemble` request carrying a present, non-empty `exclude_injected`, the peer's `capabilities[]` MUST ALSO include `spoke-assemble-exclusion` under the same hard-filter rule. An absent or empty list adds no exclusion conjunct, while every other applicable hard filter — row capability, declared viewpoint, cognition, namespace and authority — still applies.
- **Soft preference:** peers whose `roles[]` include the operation's preferred role (`checker` for `check`, `assembler` for `assemble`, `l2-computable` for `project` / `compute`) sort ahead of equally capable peers; capable peers without the role stay eligible.
- **Deterministic tie-break:** the surviving candidates resolve to the lowest `peer_id` in lexicographic UTF-8 byte order — a pure function of the candidate set, so the same peers and the same request always select the same peer.

**Aggregation:** the router implements `HostManifestPort` over the composed peer set with two views, both aggregated locally from the cached per-peer manifests. `getHostCapabilityManifest` returns a synthesized manifest carrying the router's own `host_id`, the set-union (deduplicated) of connected peers' `capabilities` / `roles` / `namespaces` plus the `tools[]` union (dedup by `capability_id`, lexicographic order — per D14), and `extensions.router.peers` listing the contributing `peer_id`s in lexicographic UTF-8 byte order; per-peer authority reads use the per-peer view. `listPeerHostCapabilityManifests` returns one entry per connected peer — each peer's own cached hello manifest — ordered by `peer_id` in lexicographic UTF-8 byte order; a router with zero registered peers returns `[]`. The composed view is an introspection surface and stays advisory: capability and tool routing decisions always re-check the cached per-peer manifests.

**Failure policy:** when no registered peer passes the hard filters, the router rejects with the locked terminal reject — `SpokeResult` `CAPABILITY_PORT_MISSING` with `details.wire_code = "no_capable_peer"` and `details.kind = "no_capable_peer"`. An ownership-filter miss is this same terminal reject, with the missing capability named in the message (the subject `ke-ownership` in both languages). The reject is deterministic for a given peer set and terminal for that request; the consumer registers a satisfying peer and re-invokes with a fresh `request_id`. When the selected peer's session fails mid-operation, the router returns the underlying `SpokeResult` reject exactly as the peer's adapter produced it (`INTERNAL_ERROR` with `details.kind` preserved, e.g. `transport` or `session_closed`), keeping the failure attributable to the peer that served the call; the router re-selects against the current peer set on the consumer's next invocation.

**Public surface:** `connectMultiPeerRouter(options)` / `connect_multi_peer_router(options)` plus `registerPeer` / `register_peer`, `unregisterPeer` / `unregister_peer`, `listPeers` / `list_peers`, the async `BaselinePorts` seven families, and the tool-invoke face `invokeTool` / `invoke_tool` (D14). Per-peer adapters stay encapsulated after registration — the router holds only the adapter references the consumer dialed. The constructor carries no dial options; consumers dial each peer's `RemoteAdapter` and register the established adapter, and an unconfigured router uses the `multi-peer-router` host id.

#### D12 — Native-binding FFI surface (delivered)

The RemoteAdapter contract ships over FFI as a synchronous surface on the `spoke-connect` cdylib (`ffi` + `remote-adapter` features), so native binding hosts consume the same adapter lifecycle as the Rust and TypeScript clients. The surface is generated into all five native binding channels (C#, Go, Kotlin, Python, Swift).

- **Cdylib-owned runtime:** the cdylib owns a process-wide multi-thread tokio runtime, initialized once. Every exported adapter call is a synchronous block-on-async call over that runtime; foreign callbacks run through the runtime's `spawn_blocking` pool, so a blocking `recv` never monopolizes an async worker.
- **`RemoteAdapterFFI` object:** `connect_remote_adapter_ffi(transport, local_seed, local_manifest_json, remote_pubkey, allowlist, invoke_timeout_ms)` dials through the binding's transport (signed-hello handshake, allowlist, session establishment) and returns an established adapter handle. The object exposes session info — `state` / `session_id` / `remote_peer_id` / `remote_manifest` — and the async `BaselinePorts` methods as synchronous calls. Payloads and manifests cross the boundary as JSON strings, keys as raw 32-byte arrays, peer ids as strings.
- **Foreign-callback `Transport` interface:** the binding implements the message-oriented `Transport` (`send` accepts exactly one envelope's bytes; `recv` blocks until one envelope arrives or the connection closes; `close` is idempotent resource release). `loopback_transport_pair()` / `LoopbackTransport` / `LoopbackTransportPair` expose the in-memory loopback over FFI so bindings exercise the surface without a network carrier.
- **`FfiError` (D7 mapping):** `Dial { kind, message }` for constructor / dial failures before an adapter exists (`config` / `handshake` / `timeout` / `protocol_version_mismatch` kinds); `Rejected { code, message, kind, wire_code }` for invoke-path `SpokeResult` rejects — application codes preserved, `INTERNAL_ERROR` rows carry `kind`, dispatch deny and unknown wire codes carry `wire_code`. The callback transport's own failures surface as `TransportError` (`Closed` / `Io`).
- **`MultiPeerRouterFFI`:** `new_multi_peer_router_ffi()` returns the router as a synchronous object — registry (`register_peer` / `unregister_peer` / `list_peers`), the async `BaselinePorts` seven families, and the two `HostManifestPort` aggregation views, all block-on-async over the same runtime. `register_peer` accepts an established `RemoteAdapterFFI` handle and returns its `peer_id`.
- **D15/D16 tool faces:** the tool-invoke face `invoke_tool` (`RemoteAdapterFFI` / `MultiPeerRouterFFI`, D15; `ConnectResponderFFI`, D16) and the tool-serving faces `register_tool_handler` (`RemoteAdapterFFI` / `ConnectResponderFFI`, D16) extend this cdylib FFI surface as a whole.

#### D13 — Reverse tool invocation + RemoteAdapter tool serving (shipped)

The `RemoteAdapter` receive loop classifies inbound envelopes **request-first**: a document carrying `op` is a `ConnectInvokeRequest` and is classified before the response demux, so a reverse invoke can never satisfy the response discriminator. Both response discriminators are hardened accordingly — TS `isConnectInvokeResponse` rejects `op`-bearing documents and Rust `wire_response_correlation` returns `None` when the document carries `op` (the shared TS guard also covers the node connect-client demux; no response ever carried `op` per the wire field tables). A reverse invoke arriving at the dialer is served through the frozen pipeline order (mirrors spec §Envelope authentication — Verify rules; both implementations follow exactly):

1. **Stray check** — a `session_id` bound to a different live session is ignored (no response); a `session_id` bound to no established session stays on this path and is rejected `auth_failed` at step 3. The adapter is single-session, so only the unbound case is reachable here (rejected `auth_failed` with `details.kind = envelope_auth_session_unbound`).
2. **Sequence peek** (non-mutating) — mismatch → error branch `invalid_sequence`, no side effect, counter NOT advanced.
3. **Envelope-auth verify** against the peer's hello Ed25519 public key — failure → `auth_failed` with `details.kind` ∈ {`envelope_auth_missing`, `envelope_auth_invalid`, `envelope_auth_session_unbound`}; session state NOT advanced (auth-before-advance — the inbound counter advances only after verify passes).
4. **Advance** the inbound counter.
5. **Dispatch gate** — `Session.dispatchAllowed`-level check (never a raw requirements-map composition): the `tools.*` required capability is the op string itself, evaluated against `negotiated_capabilities` (the intersection of the two authenticated hello manifests, computed and stored at session establish).
6. **Handler or deny** — the registered handler runs off the receive loop (gate steps 2–4 are awaited inline so they serialize per session; dispatch may interleave); denial answers the error branch.
7. **Signed response** — `authenticateInvokeResponse` with correlation echo of `session_id` / `sequence` / `request_id`.

**Deny-code matrix (shipped — existing wire codes; no new envelope error codes):**

| Condition | Wire error code | Notes |
|---|---|---|
| Gate fail: `tools.*` op ∉ `negotiated_capabilities` | `op_unsupported` | No handler side effect |
| Gate pass but no registered handler for that `capability_id` | `op_unsupported` | Fail-closed serving |
| Unknown non-`tools` op (no core-table row, no product map row) | `op_unsupported` | Existing behavior |
| Signature missing/invalid/session-unbound | `auth_failed` | Existing envelope-auth branch |
| Sequence gap/duplicate | `invalid_sequence` | No counter advance |

The invoker-side mapping is the **existing D7 row**: an error branch carrying `op_unsupported` / `capability_missing` maps at the invoking library surface to `SpokeResult` reject `CAPABILITY_PORT_MISSING` with `details.wire_code` preserved — the connect-layer blame, distinct from the operations-layer `CAPABILITY_PORT_MISSING` (port-family absence, `details.capability`).

**Tool-handler registry:** `registerToolHandler(capabilityId, handler)` — grammar-validated via `parseToolCapabilityId`: a non-`tools.` id is never registered, and the failure surfaces per face — the TS faces throw on both sides, the **dialer-side** Rust face (`RemoteAdapter::register_tool_handler`) keeps its programmer-error panic, and the **responder-side** Rust face (`ConnectResponder::register_tool_handler`) returns the existing library result `SpokeResult<()>`: the grammar reject passes through verbatim (`INVALID_INPUT`, `details.capability_id`) and `Ok(())` is answered only after the insertion (`SpokeResult` is not `#[must_use]`, so the prevalidating FFI wrapper's discarding call site is unaffected); duplicate registration for the same `capability_id` overwrites (last-wins, documented); the registry MUST NOT mutate the local manifest — the manifest's `tools[]` (carried through hello) is the discovery source. A registry/manifest mismatch is surfaced at invoke time: a manifest-declared tool with no registered handler is denied fail-closed (`op_unsupported` → `CAPABILITY_PORT_MISSING`); `validateManifestTools` checks manifest-internal consistency only. A throwing/rejecting handler answers the error branch — a crash maps to a synthesized `INTERNAL_ERROR` (Rust: `catch_unwind` containment at the future-poll boundary, mirroring the existing invoke path; TS: `toErrorEnvelope`) — an application `SpokeReject` passes through verbatim.

**Tool-invoke face:** `invokeTool(capabilityId, arguments): Promise<SpokeResult<unknown>>` / `invoke_tool(&self, capability_id, arguments: Value) -> SpokeResult<Value>` is the public forward tool-invoke face (at the session layer "forward" vs "reverse" is the same envelope machinery — per-direction counters, symmetric envelopes). It reuses the existing `#invokeOp` / `invoke_op` wire-order serialization (allocate → sign → send tail) including the deferred-send poison-close, fails fast on a non-`tools.` id (`INVALID_INPUT` with `details.capability_id`, no wire traffic), maps denies through the D7 row, and gates the success payload to the frozen `{ result: <opaque JSON> }` shape — a success payload without a `result` key rejects `INTERNAL_ERROR` `details.kind = "transport"` (session stays usable).

Handler type (TS surface names the parameter `args` — `arguments` is rejected as a binding identifier by TypeScript strict mode; the positional contract is unchanged):

```ts
export type ToolHandler = (
  args: Record<string, unknown>,
) => Promise<SpokeResult<unknown>>;
```

Rust: `pub type ToolHandler = Arc<dyn Fn(Value) -> BoxFuture<'static, SpokeResult<Value>> + Send + Sync>`.

#### D14 — `connectResponder` + tool-aware multi-peer routing (shipped)

**Responder:** `connectResponder(options)` / `connect_responder(options)` productizes the demo-server responder recipe into the library with the same gating as `RemoteAdapter` (the demo consumes it from `examples/connect-demo/server/src/transport/ws-server.ts`; TS `./remote` subpath; Rust `remote-adapter` feature; default builds stay lean). Options shape (frozen): `{ transport, identity, manifest, allowlist, peerKeys, ports?, assembleViewPolicy?, invokeTimeoutMs? }` (Rust `assemble_view_policy`) — **no `toolHandlers` constructor option** (handlers register post-construction via `registerToolHandler`, one registration path mirroring `RemoteAdapter`); `peerKeys` is the responder-owned trust config (preconfigured hello public keys for allowlisted peers); `invokeTimeoutMs` (default 5000) is one local value with two uses — the reverse-invoke waiter deadline **and** the serve-wait budget for served provider work (below). It is local: it does not inherit the dialer's budget and promises nothing about the reply beating the dialer's own timeout.

**Intentional TS↔Rust surface divergence (documented in code):** TS `connectResponder(options): Promise<ConnectResponder>` returns the responder instance; Rust `connect_responder(options) -> Arc<ConnectResponder>` returns the instance directly with **no `Result`** — the TS construction-time seed-length throw is type-enforced in Rust (`RemoteIdentity.seed: [u8; 32]`), so the contract's error slot is uninhabitable; handshake failures surface via `state → Closed` + transport close, exactly like TS. `ConnectResponderState` is the same vocabulary as the adapter (`Disconnected` / `Handshaking` / `Established` / `Closed`; Rust aliases `RemoteAdapterState`).

**Handshake recipe (ported verbatim):** allowlist-first (fail-closed before any signature work) → `verifyHelloEd25519` (peer_id binding against the preconfigured peer key) → nonce single-use record → dial-bound responder hello (5-field signed object carrying the initiator's nonce as `peer_nonce`) → signed `ConnectSession` snapshot (`authenticateSession`). The signed set is non-empty and is the single authority for capability gating on both peers: an empty hello intersection fails the handshake closed on the responder (no snapshot is sent, `state → Closed`), and a dialer rejects a snapshot whose signed set is empty or carries a member outside its own intersection before binding it. Unparseable inbound closes the connection (demo semantics).

**Serving faces and gate order:** the serve loop uses the same gate serialization as the adapter (peek → verify → advance, awaited inline; dispatch fires without blocking the loop). TypeScript `RemoteServePorts` carries the `baseline?` / `knowledge?` provider faces plus optional service seams (`asHistory?`, `asAdoption?`, `asHydration?`, `asKnowledgeView?`); Rust exposes the matching `as_*` probes. `RemoteServePortsComposite::with_knowledge` / `withKnowledge` add a knowledge face to a mixed host, and `knowledge_only` / `knowledgeOnlyServePorts` construct a knowledge-only host. The three knowledge ops require `spoke-knowledge` explicitly in `negotiated_capabilities`; the remaining baseline `port.*` ops require `spoke-baseline`; `port.computable.project` / `port.computable.compute` require `l2-computable`; `port.fork.list_timeline_events` requires `l5-fork`. `spoke-baseline` never substitutes for `spoke-knowledge` at this gate or in router selection; a baseline host serving knowledge adds `spoke-knowledge` and attaches the scoped face.

For `port.*`, the responder runs the dispatch gate first, then the Scope declaration validation and the `spoke-knowledge-scoped` marker gate, then the Scope ownership/cognition conjuncts, then decodes the call. A knowledge get/put that declares a `scope` without a negotiated marker answers `op_unsupported` at that gate; a payload without `scope` keeps the order it always had. Knowledge ops next probe `ports.knowledge` / `as_knowledge()` and run `admission(peer_id)`; baseline ops probe `ports.baseline` / `as_baseline()`. `knowledge.hydrate` probes the hydration service seam (`asHydration?.()` / `as_hydration()`); the shared `HydrationPortService` runs the same `admission(peer_id)` before delegating to the provider walk. An absent face answers wire `op_unsupported`, which the dialer maps to `CAPABILITY_PORT_MISSING` with `details.wire_code = "op_unsupported"` preserved; a negotiated hydrate request with no hydration seam answers `CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"` (no `details.wire_code`). An admission refusal or scope mismatch answers `NOT_AUTHORIZED` on the wire and at the operations surface, with message `knowledge scope not authorized` and no existence details. For `port.scope.list_knowledge_entries`, the requested and admitted `scope_id` and `viewpoint` must both match exactly. Requested `entry_ids` and `timeline_event_ids` are intersected with their admitted sets and passed to the store; an empty intersection remains an empty filter and yields an empty result, never an error. Requested `entry_types` must be a subset of the admitted set, and the requested subset is passed to the store; a value outside that set refuses `NOT_AUTHORIZED` before the store. A requested `source_id`, `timeline_scale` or `fork_id` that contradicts the admitted value likewise refuses `NOT_AUTHORIZED` before the store. Knowledge get/put use the admitted Scope directly when the request declares none; a declared `scope` must equal it (`scope_id` and `viewpoint`, the same equality as the knowledge listing), and the admitted scope bounds the effective one.

The port success payload is the raw D4 value `T`. The served response runs inside the responder's local serve-wait budget (`invokeTimeoutMs` / `invoke_timeout_ms`, default 5000 ms), starting after decode immediately before provider dispatch. The budget is a response wait, not a work budget: expiry answers one signed `INTERNAL_ERROR` response with `details.kind = "timeout"` and does not cancel provider work already invoked — `knowledge.hydrate` continues up to one serial provider call per requested handle and discards the result. The session stays `Established`, the consumed inbound sequence is preserved, and no retry or second response follows. A zero budget answers that timeout with zero provider calls. `tools.*` is served through registered handlers per D13; unknown `port.*` methods and unknown ops answer `op_unsupported`.

**`extract` service seam:** the core `extract` op is served by an optional injected service, never by a port-method row. `ConnectResponderOptions.ports` is typed `RemoteServePorts & Partial<RemoteExtractService> & Partial<RemoteMemoryService>`; `extract` and `memory` are served through that intersection rather than by `RemoteServePorts` itself, while hydration is exposed by `RemoteServePorts` through `asHydration`. `RemoteExtractService` is `{ extract(request: ExtractRequest): Promise<SpokeResult<ExtractResponse>> }` (exported from `./remote`); the Rust seam is the connect-owned `RemoteExtractService` trait (`Send + Sync`) probed through `RemoteServePorts::as_extract()` and attached with the consuming `RemoteServePortsComposite::with_extract(Arc<dyn RemoteExtractService>)` — the three-argument `new(baseline, computable, fork)` composes genuine absence, and the blanket impl answers `None`, so a full baseline + optional-family provider never discovers extraction implicitly. The trait is deliberately **not** `spoke_operations::ExtractionPort`: the port is an in-process loader boundary, while this is the responder's service seam, and neither language claims the adapter implements the loader port.

Serving order for `extract` is **capability gate → service probe → decode/validate → call once → signed response**. The gate is the core-table row (`extract → ke-extraction`) evaluated against `negotiated_capabilities`; the probe requires `ports !== undefined && typeof ports.extract === "function"` (Rust `as_extract().is_some()`), and an absent `ports` face and a face without the service are the same dispatch-deny branch (`op_unsupported`) answered **before any source loading** — so a host that declares `ke-extraction` without providing the service denies rather than succeeding emptily. The payload is decoded and validated as `ExtractRequest` before the call; the service is invoked exactly once with `this` bound to the ports object; its `SpokeResult` reject travels the existing application-reject mapping (`toErrorEnvelope` / `to_error_envelope`), and an injected `ExtractResponse` error branch is normalized through the same map to that path (`fromErrorEnvelope` / `from_error_envelope`) — the responder invents no wire code of its own. The success payload is the raw `ExtractResponse` success branch. The whole service call — loader and extractor alike — shares **one** local serve-wait budget (`invokeTimeoutMs` / `invoke_timeout_ms`, the D14 `port.*` budget above): the wait starts at provider invocation and is never restarted per stage, expiry answers the same signed `INTERNAL_ERROR` / `details.kind = "timeout"` response, and a zero budget answers it without starting the service. The Scope validation and the `ke-ownership` conjunct below never apply to `extract`, which carries no Scope. A host's service face may instead run the operations `orchestrate_extract` orchestration itself; because that orchestration future is `!Send` while this face is `Send + Sync`, the documented recipe owns a `Send + Sync + 'static` host clone plus a clone of the active multi-thread runtime handle and drives the orchestration inside a blocking worker (`spawn_blocking` + `Handle::block_on`, the `!Send` future built in that closure) — the worker's `JoinError` maps onto the D7 `INTERNAL_ERROR` row, and the bounded serve wait above stays a wait: it never terminates an already-running worker. Recipe, ownership, `JoinError` mapping and bounded-wait note, with their executable witness (`extract_send_bridge_*`, `crates/spoke-connect/tests/remote_loopback.rs`): [`examples/connect-demo/README.md`](../../../examples/connect-demo/README.md#rust-connect-host-bridge-recipe).

**`memory.*` service seam:** the memory family is served by an optional injected service, never by a port-method row. TS: the responder `ports` option uses the same `RemoteServePorts & Partial<RemoteExtractService> & Partial<RemoteMemoryService>` intersection, with `memory` supplied by `Partial<RemoteMemoryService>` rather than by `RemoteServePorts` itself; `RemoteMemoryService` is exported from `./remote`. Rust: the connect-owned `RemoteMemoryService` trait (`Send + Sync`) is probed through `RemoteServePorts::as_memory()` and attached with `RemoteServePortsComposite::with_memory(Arc<dyn RemoteMemoryService>)`. `MemoryPortService` implements the seam over a provider `MemoryPort` plus a `MemoryAdmission` closure that maps the authenticated connect peer to a `Principal`, so the 34 typed `memory.*` operations — not a second serving trait — are the decode surface, and the provider keeps every storage, authorization, CAS, idempotency, and fencing duty.

Serving order for a `memory.*` op is **capability gate → service probe → decode/validate → call once → signed response**. The gate is the family row of §[Op dispatch gate](../connect/spoke-connect.md#op-dispatch-gate) (26 core ops → `spoke-memory`, 3 reflection → `spoke-memory-reflection`, 5 transfer → `spoke-memory-transfer`); an absent `ports` face and a face without the memory service are the same dispatch-deny branch (`op_unsupported`), answered before any handler runs — so a host that declares a memory flag without providing the service denies rather than succeeding emptily. Memory serving reads no `Scope`: the `ke-ownership` conjunct applies only to the Scope-bearing `port.*` rows, and no memory op needs or accepts one (`MEM-R020`). Without the negotiated family there is no emulation through `KnowledgeEntry`, `modules.*`, `Scope.viewpoint`, or `port.*` (`MEM-R019`).

**Scope validation + conditional conjuncts:** a Scope-bearing `port.*` invoke validates its declared Scope first — a present `viewpoint` must be a non-empty string, otherwise the responder answers `INVALID_INPUT` before the provider probe or any host call — then applies the `spoke-knowledge-scoped` marker to a declared optional scope on knowledge get/put, then evaluates the conditional `ke-ownership` requirement for a viewpoint-bearing Scope and the conditional `spoke-cognition` requirement for a cognition-bearing selection/filter against `negotiated_capabilities`: an absent `ke-ownership` answers `op_unsupported` (the frozen deny matrix), while an absent `spoke-cognition` answers `capability_missing` (consumer contract §2.1). Each check runs after the static capability gate and before the provider is probed or called, and no static core/product gate path returns success ahead of the supplementary check. `port.*` serving otherwise keeps the order and the dispatch-deny shape described above (`op_unsupported` for the ownership conjunct, `capability_missing` for the cognition family); each conditional requirement is a supplementary conjunct on the existing rows, never a replacement for their row capability.

**Reverse face:** `invokeTool` / `invoke_tool` on the responder — outbound counter, `authenticateInvokeRequest` signing, send-tail wire-order serialization, response demux by `request_id` with correlation echo + `verifyInvokeResponseAuth`, per-waiter timeout (**waiter-only** — a timed-out request that did hit the wire leaves the session usable), and the deferred-send poison-close mirror (a waiter that settles while its send is still queued ⇒ the allocated outbound sequence never hit the wire ⇒ close the session). Same success-payload gate and D7 deny mapping as the adapter.

**Public surface:** `invokeTool`, `registerToolHandler`, session info (`sessionId`, `remotePeerId`, `remoteManifest`, `state`), `close`. `registerToolHandler` answers the registration outcome natively — Rust `SpokeResult<()>` (grammar reject passed through verbatim, `Ok(())` only after the insertion), TS `void` with a throw (D13 registry). No envelope-auth/sequence internals exported (`#`-private in TS; no pub internals in Rust).

**Router tool awareness:** `MultiPeerRouter.invokeTool(capabilityId, arguments)` / `invoke_tool(…)` (name frozen — **no `invokeToolOnPeer`**; peer selection is internal):

- **Hard filter:** the registered peer's cached (hello) manifest `capabilities[]` contains the exact tool capability string — the router's private selection table gains the `tools.` prefix rule (required capability IS the op string; same `Option<&str>` widening as core dispatch). No namespace/authority/role filters for tools: the capability string is already ns-scoped and tool payloads carry no `Scope`.
- **Deterministic tie-break:** lowest `peer_id` (UTF-8 byte order).
- **None → terminal reject:** the existing `no_capable_peer` reject — `CAPABILITY_PORT_MISSING` with `details.wire_code` / `details.kind = "no_capable_peer"` and `details.op = capability_id`. The selected peer's underlying reject is returned as-is (no alternate-retry).
- **Delegation boundary:** the router never crafts envelopes — it delegates through the selected adapter's `invokeTool` / `invoke_tool`; `RoutedRemoteAdapter` gains the tool face, satisfied by `RemoteAdapter`.
- **Composed manifest:** `getHostCapabilityManifest` unions `tools[]` alongside the existing unions — dedup by `capability_id`, sorted by `capability_id` lexicographically (UTF-8 byte order) for stability; `listPeerHostCapabilityManifests` unchanged (per-peer views already carry their own `tools`).
- **Topology note:** router-registered adapters are locally dialed (local = initiator), so router tool invokes travel initiator→responder and are served by the **peer's responder-side** tool serving — the dual-peer proofs drive tool-serving responder doubles (connectResponder-based or minimal test responders with the D13 pipeline), not dialer-side `registerToolHandler` alone.

#### D15 — Reverse-invoke FFI face (invokeTool over FFI)

`RemoteAdapterFFI` and `MultiPeerRouterFFI` expose the shipped tool-invoke library faces — `RemoteAdapter::invoke_tool` and `MultiPeerRouter::invoke_tool` (D13/D14) — as synchronous methods for native binding hosts, joining the existing objects on the D12 cdylib surface (`ffi` + `remote-adapter` features; the surface is generated into the same five native binding channels — C#, Go, Kotlin, Python, Swift). Every call is a block-on-async call over the cdylib-owned runtime (D12): the foreign thread blocks while the library future resolves. Tool arguments cross the boundary as a JSON string (`arguments_json`, parsed inside Rust); success returns the tool's `result` payload value serialized as a JSON string.

```rust
impl RemoteAdapterFFI {
    /// `capability_id` must match the `tools.<ns>.<tool_id>` grammar — otherwise
    /// fail-fast `FfiError::Rejected { code: "INVALID_INPUT", .. }` with zero wire
    /// traffic. Success returns the tool's `result` payload as a JSON string;
    /// deny / timeout / session failures map through the D7 rows (table below).
    fn invoke_tool(&self, capability_id: String, arguments_json: String) -> Result<String, FfiError>;
}
impl MultiPeerRouterFFI {
    /// Same invoke semantics. No capable peer → `Rejected {
    /// code: "CAPABILITY_PORT_MISSING", kind: Some("no_capable_peer"),
    /// wire_code: Some("no_capable_peer") }` with the capability id embedded
    /// in the message.
    fn invoke_tool(&self, capability_id: String, arguments_json: String) -> Result<String, FfiError>;
}
```

**Grammar fail-fast:** `capability_id` is foreign input. A non-`tools.<ns>.<tool_id>` id fails fast with `FfiError::Rejected { code: "INVALID_INPUT", kind: None, wire_code: None }` and zero wire traffic on both faces — the library grammar reject (`parse_tool_capability_id`, the `spoke-operations` public API) passes through, the offending id rides in `message`, and the router rejects before any peer selection. `arguments_json` parses before the library call through the FFI face's JSON convention (`parse_json_field`): malformed JSON rejects `INVALID_INPUT` with the parse error in `message` (`kind` / `wire_code` `None`), also with zero wire traffic.

**Router semantics:** `MultiPeerRouterFFI.invoke_tool` adds no routing logic of its own. Exact-capability hard filter over the cached hello manifest, lowest-`peer_id` (UTF-8 byte order) tie-break, and the terminal `no_capable_peer` reject are the library router's (D14); the selected peer's underlying reject returns as-is. With no registered peer advertising the exact tool capability, the terminal reject crosses as `Rejected { code: "CAPABILITY_PORT_MISSING", kind: Some("no_capable_peer"), wire_code: Some("no_capable_peer") }` with the capability id embedded in `message`.

**Concurrency:** concurrent `invoke_tool` calls from multiple foreign threads are allowed — each call blocks its own calling thread and the shared runtime multiplexes the library futures (D6).

**Error rows (D7 extension by reference):** every library `SpokeResult` reject crosses through the existing D7 mapping — `code` and `message` preserved, `details.kind` → `kind`, `details.wire_code` → `wire_code`; no other detail field is surfaced separately (the library reject's `details.capability_id` and `details.op` ride in `message`). The `FfiError` shape is unchanged and no wire semantics are added.

| Invoke-path failure | `FfiError` row | Library source |
|---------------------|----------------|-----------------|
| Malformed `arguments_json` (FFI-boundary parse) | `Rejected { code: "INVALID_INPUT", kind: None, wire_code: None }`, parse error in `message` | FFI JSON convention (D12 face) |
| `capability_id` fails the `tools.<ns>.<tool_id>` grammar | `Rejected { code: "INVALID_INPUT", kind: None, wire_code: None }`, offending id in `message`; zero wire traffic | D13 grammar fail-fast |
| Dispatch deny — capability not negotiated, or serving side has no registered handler (peer answers `op_unsupported`; `capability_missing` is the same class) | `Rejected { code: "CAPABILITY_PORT_MISSING", kind: None, wire_code: Some("op_unsupported" | "capability_missing") }` — the preserved peer answer code | D13 deny matrix + D7 dispatch-deny row |
| Peer answers `auth_failed` (envelope-auth failure) | `Rejected { code: "INTERNAL_ERROR", kind: Some("envelope_auth_missing" \| "envelope_auth_invalid" \| "envelope_auth_session_unbound") }` | D13 serving pipeline + D7 envelope-auth row |
| Peer answers `invalid_sequence` | `Rejected { code: "INVALID_INPUT", kind: None, wire_code: Some("invalid_sequence") }` | D13 deny matrix + D7 unknown-wire-code row |
| Router has no capable peer for the tool | `Rejected { code: "CAPABILITY_PORT_MISSING", kind: Some("no_capable_peer"), wire_code: Some("no_capable_peer") }`, capability id in `message` | D14 router tool face |
| Per-waiter invoke timeout | `Rejected { code: "INTERNAL_ERROR", kind: Some("timeout") }` — waiter only, session stays usable | D7 invoke-timeout row |
| Session closed / invoke after `close` | `Rejected { code: "INTERNAL_ERROR", kind: Some("session_closed") }` | D7 session-closed row |
| Transport I/O failure during the invoke | `Rejected { code: "INTERNAL_ERROR", kind: Some("transport") }` | D7 transport row |
| Success payload without a `result` key | `Rejected { code: "INTERNAL_ERROR", kind: Some("transport") }` — session stays usable | D13 success-payload gate |
| Response correlation mismatch | `Rejected { code: "INTERNAL_ERROR", kind: Some("correlation_mismatch") }` | D7 correlation-mismatch row |
| Response envelope-auth verify failure (forged / tampered / stripped-signature / session-unbound response) | `Rejected { code: "INTERNAL_ERROR", kind: Some("envelope_auth_missing" \| "envelope_auth_invalid" \| "envelope_auth_session_unbound") }` — waiter only, session stays usable | D7 envelope-auth row (D10 enforcement) |
| Sequence exhaustion at send allocation | `Rejected { code: "INTERNAL_ERROR", kind: Some("sequence_exhausted") }`; the session closes | D7 sequence-exhaustion row |
| Panic inside the block-on-async invoke future | `Rejected { code: "INTERNAL_ERROR", kind: Some("panic") }` — waiter only, never unwinds across the FFI boundary; `message` carries the raw panic payload | D7 panic-containment row (D12 runtime) |

**Bindings note (the `auth_failed` / `invalid_sequence` rows):** the split follows the shipped D7 mapping — a peer `auth_failed` answer crosses through the envelope-auth row (`INTERNAL_ERROR` + envelope-auth `kind`; `wire_code` stays `None`), while `invalid_sequence` crosses through the unknown-wire-code row (`INVALID_INPUT` + `wire_code`; `kind` stays `None`) — neither row populates both fields.

#### D16 — Responder / tool-serving FFI face (ToolHandler + ConnectResponderFFI)

The tool-serving library faces — `ToolHandler` registration and serving on `RemoteAdapter` / `ConnectResponder`, and the `connect_responder` factory (D13/D14) — cross to native binding hosts as the `ToolHandler` callback interface, `RemoteAdapterFFI.register_tool_handler`, and the `ConnectResponderFFI` object; the whole-operation `extract` face (D4) crosses as the dialer-side `RemoteAdapterFFI.extract` and the serving-side `PortsHandler.extract`, joining the D12/D15 surface on the `spoke-connect` cdylib (`ffi` + `remote-adapter` features; generated into the same five native binding channels — C#, Go, Kotlin, Python, Swift). Every method is a sync block-on-async call over the cdylib-owned runtime (D12). `RemoteAdapterFFI.register_tool_handler` is the dialer-side serving face — the registration surface for responder→dialer reverse invokes, the serving direction the bidirectional loopback smokes exercise. Tool arguments and results cross as JSON strings, keys as raw byte arrays, peer ids as strings (D12 boundary conventions).

**Names:** the foreign callback interfaces are **`ToolHandler`** and **`PortsHandler`**, unprefixed — the callback-`Transport` naming precedent: a callback face carries the library-face concept name, while wrapper objects carry the `FFI` suffix (`RemoteAdapterFFI`, `ConnectResponderFFI`). The Rust-side name collision with the library handler types resolves by import alias (`use crate::remote::ToolHandler as RemoteToolHandler`; the ports seam's `RemoteServePorts` needs no alias — the callback trait is `PortsHandler`), the mirror of the existing `use super::foreign_transport::Transport as FfiTransport`. Boundary-type discipline follows the D12 compile face: callback parameters are `Box<dyn Trait>` (the `connect_remote_adapter_ffi(transport: Box<dyn FfiTransport>, …)` precedent; `Arc<dyn …>` parameters are not a compile precedent here), with Rust converting to a long-held `Arc` via `Arc::from(box)` exactly as dial does. Data crosses the boundary only as `String` / `Vec<u8>` / `Vec<String>` / `HashMap<String, Vec<u8>>` / `Option<u64>`, plus object handles and the two callback interfaces.

```rust
// D16 — tool-serving faces
#[uniffi::export(callback_interface)]
trait ToolHandler: Send + Sync {
    /// Sync foreign callback; the bridge runs each call on the cdylib runtime's
    /// `spawn_blocking` pool (the `ForeignCallbackTransport` bridge, including
    /// the JoinError mapping; see the threading model below).
    /// Ok(json) → SpokeResult::Ok; Err(Rejected{..}) → the application
    /// SpokeReject passes through verbatim; Err(Dial{..}) (non-contract) /
    /// foreign exception / panic → INTERNAL_ERROR reject (details: None,
    /// mirroring the library `catch_unwind` containment).
    fn handle(&self, arguments_json: String) -> Result<String, FfiError>;
}

// D16 — responder ports serving face: the exact D4 serve catalogue
// (six baseline-face ops + three scoped knowledge ops + three optional
// families; getHostCapabilityManifest is a session-cache face, not a D4
// serve op, and stays out) plus knowledge_scope admission and the core-op
// `extract` service face, every method Result<String, FfiError> over
// JSON-string boundaries.
#[uniffi::export(callback_interface)]
trait PortsHandler: Send + Sync {
    fn get_knowledge_entry(&self, entry_id: String) -> Result<String, FfiError>;
    fn put_knowledge_entry(&self, entry_json: String, expected_base_revision: Option<u64>) -> Result<String, FfiError>;
    fn get_relation(&self, relation_id: String) -> Result<String, FfiError>;
    fn put_relation(&self, relation_json: String, expected_base_revision: Option<u64>) -> Result<String, FfiError>;
    fn list_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError>;
    fn list_timeline_events(&self, scope_json: String) -> Result<String, FfiError>;
    fn put_findings(&self, findings_json: String) -> Result<String, FfiError>;
    fn list_rules(&self, rule_refs: Vec<String>) -> Result<String, FfiError>;
    fn list_peer_host_capability_manifests(&self) -> Result<String, FfiError>;
    fn project(&self, project_request_json: String) -> Result<String, FfiError>;
    fn compute(&self, compute_request_json: String) -> Result<String, FfiError>;
    fn list_fork_timeline_events(&self, scope_json: String) -> Result<String, FfiError>;
    fn knowledge_scope(&self, peer_id: String) -> Result<String, FfiError>;
    fn get_scoped_knowledge_entry(&self, scope_json: String, entry_id: String) -> Result<String, FfiError>;
    fn put_scoped_knowledge_entry(&self, scope_json: String, entry_json: String, expected_base_revision: Option<u64>) -> Result<String, FfiError>;
    fn list_scoped_knowledge_entries(&self, scope_json: String) -> Result<String, FfiError>;

    /// Core `extract` service (D4 whole-operation row, F3) — a service face,
    /// not a D4 port method: the callback runs the whole host-local
    /// extraction (loader, extractor, provisional-candidate assembly) and
    /// answers the wire `ExtractResponse` JSON; the loaded input value is
    /// host-local and never a parameter here.
    fn extract(&self, extract_request_json: String) -> Result<String, FfiError>;
}

impl RemoteAdapterFFI {
    /// Dialer-side `extract` (D4 whole-operation row, F1/F3): delegate the
    /// whole extraction to a peer that negotiated `ke-extraction` and return
    /// its `ExtractResponse` success branch as a JSON string. `extract_request_json`
    /// is the `ExtractRequest` itself — no wrapper, and no loader value is an
    /// argument here or a field on the wire. Malformed request JSON rejects
    /// `INVALID_INPUT` at the boundary with zero wire traffic; no local
    /// capability pre-gate — the responder's deny crosses through the D7 rows.
    fn extract(&self, extract_request_json: String) -> Result<String, FfiError>;

    /// Dialer-side serving registration (serves responder→dialer reverse
    /// invokes): the capability id is pre-validated via
    /// `parse_tool_capability_id` — an invalid id rejects
    /// `FfiError::Rejected { code: "INVALID_INPUT", .. }` with zero wire
    /// traffic; a valid id registers on the library face (last-wins; the
    /// registry never mutates the manifest).
    fn register_tool_handler(&self, capability_id: String, handler: Box<dyn ToolHandler>) -> Result<(), FfiError>;
}

#[derive(uniffi::Object)]
struct ConnectResponderFFI { inner: Arc<ConnectResponder> }

#[uniffi::export]
fn connect_responder_ffi(
    transport: Box<dyn Transport>,        // connected (host-accepted) callback Transport
    seed: Vec<u8>,                        // 32-byte Ed25519 seed (Vec<u8> boundary convention; length validated inside Rust)
    manifest_json: String,                // HostCapabilityManifest JSON (optional tools[] included)
    allowlist: Vec<String>,               // fail-closed dialer allowlist
    peer_keys: HashMap<String, Vec<u8>>,  // peer_id → 32-byte Ed25519 pubkey (responder-owned trust config)
    ports: Option<Box<dyn PortsHandler>>, // OPTIONAL foreign-callback ports face; None → the documented absent-ports deny branch
    invoke_timeout_ms: Option<u64>,       // None → the library default (DEFAULT_INVOKE_TIMEOUT_MS = 5000 ms); one local value: reverse-invoke waiter deadline AND serve-wait budget for served port.* / extract / hydration responses (a response wait only — an invoked walk is never cancelled)
) -> Result<Arc<ConnectResponderFFI>, FfiError>;

impl ConnectResponderFFI {
    fn register_tool_handler(&self, capability_id: String, handler: Box<dyn ToolHandler>) -> Result<(), FfiError>;
    fn invoke_tool(&self, capability_id: String, arguments_json: String) -> Result<String, FfiError>;
    fn state(&self) -> String;            // "Disconnected" | "Handshaking" | "Established" | "Closed"
    fn session_id(&self) -> Option<String>;
    fn remote_peer_id(&self) -> Option<String>;
    fn remote_manifest(&self) -> Option<String>;  // manifest JSON string (same as RemoteAdapterFFI)
    fn close(&self);
}
```

**Options mirror (1:1 with the shipped `ConnectResponderOptions`, `crates/spoke-connect/src/remote/responder.rs`):**

| Library field | FFI parameter | Notes |
|---|---|---|
| `transport: Arc<dyn Transport>` | `transport: Box<dyn Transport>` | callback → `Arc::from` wrapped in the `ForeignCallbackTransport` bridge (dial same) |
| `identity: RemoteIdentity` (`seed: [u8;32]`) | `seed: Vec<u8>` | FFI layer validates exactly 32 bytes; failure → `Dial { kind: "config" }` (dial seed-length precedent) |
| `manifest: HostCapabilityManifest` | `manifest_json: String` | parsed inside Rust with `serde_json`; failure → `Dial { kind: "config" }` (dial precedent) |
| `allowlist: Vec<String>` | `allowlist: Vec<String>` | passed through |
| `peer_keys: HashMap<String, [u8;32]>` | `peer_keys: HashMap<String, Vec<u8>>` | each value validated as 32 bytes (failure → `Dial { kind: "config" }`). **Mandatory parameter**: an allowlisted peer without a preconfigured key fails the handshake fail-closed — an FFI responder without this parameter could never establish a session |
| `ports: Option<Arc<dyn RemoteServePorts>>` | `ports: Option<Box<dyn PortsHandler>>` | **optional** — mirrors the library `Option`; passing nothing preserves the documented absent-ports deny branch. A supplied callback is bridged via `into_remote_serve_ports` (the `ToolHandler`-analog `spawn_blocking` bridge) and serves the full D4 catalogue: baseline + optional families |
| `invoke_timeout_ms: Option<u64>` | `invoke_timeout_ms: Option<u64>` | passed through (None → library default 5000 ms). One value per responder with two uses: the reverse-invoke waiter deadline **and** the local serve-wait budget bounding each served response for `port.*`, `extract` and `knowledge.hydrate` (D14 Serving — expiry answers the signed `INTERNAL_ERROR` / `details.kind = "timeout"` and never cancels provider work already invoked; zero means immediate serve timeout with zero provider calls) |

**Constructor semantics (library-faithful — not a block-on handshake):** the library `connect_responder` factory returns a `Handshaking` responder immediately (the handshake runs on the background serve loop; the dialer hello is the sync point; the factory has **no error path** — the intentional TS↔Rust divergence recorded in D14). The FFI constructor carries the same semantics: the block-on covers only the factory future, which completes immediately, and the returned responder is in `Handshaking`. The `Result` slot carries FFI-side config-validation failures only — manifest JSON, seed length, or peer-key length → `Dial { kind: "config" }`. Handshake failures (allowlist deny, hello-verify deny) produce **no error row**: they surface as `state() → "Closed"` with the transport closing. A peer that never appears is not a handshake failure — this layer imposes no timeout on the hello `recv`, so the responder stays `Handshaking` until the transport closes (hosts that need a bound apply one at their transport accept layer). Hosts / tests / smokes poll `state()` to `Established` under a bounded wait, matching the TS and Rust consumers.

**Grammar pre-validation on registration (resolved):** over FFI, `capability_id` is foreign input, so `register_tool_handler` returns `Result<(), FfiError>` — a non-`tools.` grammar id rejects `Rejected { code: "INVALID_INPUT", kind: None, wire_code: None }` with the offending id in `message` and zero wire traffic. The wrapper pre-validates with `parse_tool_capability_id` (the `spoke-operations` public API) before the library call, so no library grammar-handling face is reachable from foreign input — the dialer-side panic and the responder-side `SpokeResult<()>` (D13 registry) both stay behind the wrapper, and the FFI signature stays `Result<(), FfiError>` on both wrapper objects. Rationale: the `ffi.rs` convention validates foreign input before calling the library (`parse_json_field` / seed-length precedents); the mapping is symmetric with `invoke_tool` on the same grammar failure (same input, same row); a panic is not a contractable cross-uniffi error channel; and bindings smokes assert an error row instead of catching a crash. The library faces keep their own native semantics — TS throws, and Rust splits by side (dialer panic / responder `SpokeResult<()>`).

**`ToolHandler.handle` error type (resolved):** the callback throws `FfiError` — the existing exported error enum is reused, adding no new error surface. uniffi 0.32 callback methods support `Result<T, E>` over an exported error enum, so the reuse is zero-surface, and a single error vocabulary lowers the error-mapping cost across the five bindings. Guardrails: a `Dial` throw from a handler is non-contract — the bridge routes it to the `INTERNAL_ERROR` containment branch — and handler documentation states that handlers should only throw `Rejected`. The residual risk — whether the vendored C#/Go fork binders fully support fielded error enums in callbacks — is covered by a callback-error positive control in the core suite plus per-language handler-error smokes in every binding channel.

**Threading and containment model:** every FFI method is a sync block-on-async call over the cdylib-owned tokio runtime (D12); concurrent calls from multiple foreign threads are allowed — each blocks its own calling thread while the shared runtime multiplexes the library futures (D6). Foreign callbacks (`Transport::recv`, `ToolHandler::handle`, `PortsHandler` methods) bridge through `spawn_blocking` so a blocking foreign call never monopolizes an async worker (D12 precedent — the `ForeignCallbackTransport` bridge: `spawn_blocking` plus `JoinError → error` mapping). The `ToolHandler` bridge stores the callback via `Arc::from(box)` in the closure and runs each call as `runtime.spawn_blocking(move || handler.handle(json))`: `Ok(json)` parses with `serde_json` into a `Value` (malformed → containment branch); `Err(Rejected)` constructs a `SpokeReject` (kind / wire_code re-hung onto `details` — the inverse of `map_spoke_reject`) and passes through; `Err(Dial)` (non-contract) and `JoinError` (foreign-crash signal) map to the `INTERNAL_ERROR` reject with `details: None`. The library serve loop's `catch_unwind` at the future-poll boundary remains the last line of defense — two containment layers with the same semantics, so the serve loop never dies from a foreign crash; the bridge treats every non-`Rejected` `Err` as containment regardless of uniffi's internal exception handling. The `PortsHandler` bridge (`call_ports`) is the same shape with a typed `T`: one `spawn_blocking` task per call runs the foreign callback *and* the `serde_json` decode of its returned JSON, so the D4 serve ops and the `extract` service inherit the blocking-pool threading and the containment rows verbatim.

**Error rows (D7 extension by reference — `FfiError` shape unchanged):** `ConnectResponderFFI.invoke_tool` (the responder→dialer reverse invoke) follows the D15 table verbatim — grammar fail-fast, dispatch deny, deny codes, per-waiter timeout, session-closed, transport I/O, success-payload gate, correlation, panic containment. The D16-specific rows:

| Failure | `FfiError` row |
|---|---|
| `register_tool_handler` non-`tools.` grammar (either wrapper object) | `Rejected { code: "INVALID_INPUT", kind: None, wire_code: None }`, offending id in `message`, zero wire traffic — FFI-layer pre-validation via `parse_tool_capability_id`; the library grammar reject's `details.capability_id` is not surfaced separately (`map_spoke_reject` extracts only `kind` / `wire_code`) |
| Foreign `ToolHandler` returns `Err(Rejected{..})` | Application reject passes through verbatim — `code` / `message` preserved; `kind` / `wire_code` preserved on the `FfiError::Rejected` top-level fields (the inverse of `map_spoke_reject`). A `code` string outside the locked wire vocabulary is not representable in the typed wire enum, so the bridge downgrades it to `INTERNAL_ERROR` with the `message` preserved; every locked code passes through verbatim |
| Foreign `ToolHandler` returns `Err(Dial{..})` / a non-contract exception / panics / the bridge sees `JoinError` | `Rejected { code: "INTERNAL_ERROR", kind: None }` — containment, `details: None` mirroring the library `catch_unwind`; the serve loop survives |
| `connect_responder_ffi` config-validation failure (manifest JSON / seed length / peer-key length) | `Dial { kind: "config", message }` — the constructor `Result` slot's only inhabitant |
| Responder handshake failure (allowlist deny / hello-verify deny) | **No error row** — `state() → "Closed"`, `session_id() → None` (library semantics passthrough; the D14 divergence) |
| FFI responder constructed without a `PortsHandler` receives a `port.*` invoke | Peer answers the documented deny branch → the caller gets `Rejected { code: "CAPABILITY_PORT_MISSING", kind: None, wire_code: Some("op_unsupported") }` |
| Foreign `PortsHandler` returns `Err(Rejected{..})` | Application reject passes through verbatim — `code` / `message` preserved; `kind` / `wire_code` preserved on the `FfiError::Rejected` top-level fields (the inverse of `map_spoke_reject`). A `code` string outside the locked wire vocabulary is not representable in the typed wire enum, so the bridge downgrades it to `INTERNAL_ERROR` with the `message` preserved; every locked code passes through verbatim. A callback rejecting an op it does not serve is ordinary deny, not containment |
| Foreign `PortsHandler` returns `Err(Dial{..})` / a non-contract exception / panics / the bridge sees `JoinError` | `Rejected { code: "INTERNAL_ERROR", kind: None }` — containment, `details: None` mirroring the library `catch_unwind`; the serve loop survives |
| Foreign `PortsHandler` returns malformed success JSON for a served op | `Rejected { code: "INTERNAL_ERROR", kind: None }` — containment (foreign-produced output never lands on an async worker; it parses inside the same blocking task) |

**Responder ports serving face (`PortsHandler`, shipped):** `connect_responder_ffi` takes an OPTIONAL `ports: Option<Box<dyn PortsHandler>>` — seventeen synchronous foreign callbacks: nine baseline callbacks (including the three unscoped knowledge methods used by local `BaselinePorts`), of which six remotely served baseline ops have callbacks; `knowledge_scope` plus three scoped knowledge ops; three optional-family ops; and the core-op `extract` service; `getHostCapabilityManifest` is not a D4 serve op and stays out. `into_remote_serve_ports` bridges the callback into independent baseline and knowledge faces on the library `RemoteServePorts` seam with the `ToolHandler` threading + outcome model: `Arc::from(box)` long-hold, every call on the runtime's `spawn_blocking` pool, `Ok(json)` parsed inside the same blocking task, `Err(Rejected{..})` passing through verbatim, and `Err(Dial{..})` / `JoinError` contained to `INTERNAL_ERROR`. `knowledge_scope(peer_id)` returns the admitted Scope JSON; the scoped knowledge callbacks receive that admitted Scope, and the knowledge face is exposed when the resolver is present. The returned composite also carries the computable, fork and extract faces. Capability gating stays in the library responder, and a callback rejecting an op it does not serve is ordinary deny, not containment. The optional dialer faces mirror the library delegation 1:1 with JSON pre-validation and no local pre-gate. Re-entrancy caveat: a binding must NOT call back into the FFI surface from inside a ports callback; ports callbacks behave like tool handlers, one blocking-pool thread per in-flight callback.

**C ABI revision:** `SPOKE_CONNECT_ABI_VERSION = 2`. `SpokeConnectPortsHandlerTable` appends `knowledge_scope`, `get_scoped_knowledge_entry`, `put_scoped_knowledge_entry`, and `list_scoped_knowledge_entries` after the existing callbacks; null scoped callbacks leave the knowledge face absent. The generated native bindings and committed C/C++ headers expose the same revision and appended layout.

**Three distinct `extract` unavailability outcomes (shipped):** an `extract` invoke that cannot be served settles on one of three rows, each distinguishable at the binding:

| Outcome | Condition | `FfiError` row | Foreign callback calls |
|---|---|---|---|
| Capability-gate deny | `ke-extraction` absent from the negotiated intersection (either hello omits it) | `Rejected { code: "CAPABILITY_PORT_MISSING", kind: None, wire_code: Some("op_unsupported") }` | 0 — the static core-table gate precedes any host work, even when a callback exists |
| Absent-provider probe deny | negotiated, the optional `ports` parameter omitted (`None`) | the same `CAPABILITY_PORT_MISSING` + `wire_code: Some("op_unsupported")` row | none — no callback exists |
| Callback application refusal | negotiated, the callback answers `Err(Rejected{..})` (the binding does not serve extraction) | `CAPABILITY_PORT_MISSING`, `wire_code: None`, the callback `message` preserved | exactly 1 |

A callback declining an op it does not serve is ordinary application deny — never recast as a missing-method probe or as containment.

**Ownership conjunct over FFI (`list_scoped_knowledge_entries` witness, shipped):** the conditional `ke-ownership` requirement a viewpoint-bearing Scope adds needs no FFI surface of its own — it rides the scoped knowledge callback methods, with `list_scoped_knowledge_entries(scope_json)` as the shipped witness. With `ke-ownership` negotiated, the effective admitted Scope JSON reaches the scoped callback (including its admitted `viewpoint`) and the callback is reached exactly once; when either hello omits the flag, the invoke settles on the gate-deny row above with zero callback calls.

**Accept topology (the responder FFI face's one new shape):** the FFI surface never builds a listener. The host product process owns listen/accept in its own language's network stack, wraps the connected socket as its callback `Transport` implementation, and passes that to `connect_responder_ffi` — symmetric with dial: `connect_remote_adapter_ffi` takes a connected outbound `Transport`; `connect_responder_ffi` takes a connected inbound `Transport`. Loopback proofs run over `loopback_transport_pair()`: one end dials through the dialer FFI face, the other serves through the responder FFI face, with invokes in both directions; tests and smokes poll `state()` to `Established` (the constructor does not wait for the handshake).

**Non-goals (this decision):**

- The `FfiError` shape is unchanged; no new error enums are added (including the handler error type — `FfiError` is reused).
- The session-core parity surface is untouched; the six envelope schemas are unchanged; no new wire codes.
- No host-callable verify/sign helpers are exported (the encapsulation hard rule stands).
- True-async FFI and listeners inside the FFI surface are out of scope.

#### D17 — Validator helpers stay library-level (no FFI export)

The FFI surface (D12/D15/D16) carries the session faces — `RemoteAdapterFFI` / `MultiPeerRouterFFI` / `ConnectResponderFFI`, the callback `Transport` and `ToolHandler` interfaces, `invoke_tool`, and `register_tool_handler`. The pure validators `validateManifestTools` and `validateToolArguments` are library-level host-side helpers in `@42ch/spoke-operations` / `spoke-operations` (public API in both languages, with dedicated test coverage) and are not exported over FFI. They sit outside the parity surface as thin conveniences (`2026-08-01-spoke-connect-ts-route.md` §Decision: thin client conveniences stay outside the parity surface), and the connect library adds no pure helpers of its own (`spoke-connect.md` §Relationship to the existing three pillars: connect does not add pure helpers; remote dispatch stays adapter-owned). What the wire path does guarantee is authentication, negotiation, and fail-closed gating — not structural validation: the signed hello cryptographically authenticates the embedded manifest at session establish (signature + identity verify), the negotiated capability set is the intersection of the two authenticated hello manifests, and the `tools.*` dispatch gate evaluates each op against the negotiated capabilities, denying fail-closed — a manifest-declared-but-unregistered tool answers `op_unsupported` → `CAPABILITY_PORT_MISSING` (D13 deny matrix) at invoke time, and the handler-registration gate admits only `tools.` ids. Structural manifest/tool-descriptor validation — namespace ownership, `tools[].capability_id ∈ capabilities[]` membership, descriptor uniqueness, `op === capability_id` — is performed only by the operations-library helpers (`validateManifestTools` / `validateToolArguments`); native hosts that want pre-dial or pre-invoke validation call those helpers directly in their own language, and the wire-path gates are not a substitute for those calls.

#### D18 — Narrative Pack discovery: `module_packs` composition and request routing

The decision is recorded in [`2026-12-02-module-packs-manifest-discovery.md`](../../adr/implemented/architecture/2026-12-02-module-packs-manifest-discovery.md); the member's wire shape is in [`spoke-data-model.md`](../protocol/spoke-data-model.md) §Module packs (optional). Both routers read the member. This section is the normative owner of composition, per-peer selection and the shared vector contract; it extends D11 and changes no other selection row.

**Composition.** The composed `module_packs` is a per-Pack, per-integer-version **union** over the connected (Established) peers' cached authenticated manifests, deterministic and independent of peer order:

1. For each Pack id `p` in the frozen order `participant`, `dyadic`, `shared`, collect every integer listed under `module_packs[p]` by a connected peer whose cached manifest carries `module_packs` with key `p`.
2. `composed.module_packs[p]` is the collected set deduplicated and sorted in ascending numeric order. Omit `p` when the set is empty.
3. Omit `module_packs` from the composed manifest when no Pack survives step 2.

| Connected peer set | Composed `module_packs` |
|---|---|
| No connected peers | Omitted |
| One peer carrying the member | That peer's member normalized by the same union rules: each array deduplicated and sorted ascending, empty Packs dropped, and `module_packs` omitted when no Pack survives (`{ "participant": [] }` → omitted) |
| One peer without the member | Omitted |
| Several peers with identical version sets | The shared set |
| Several peers with overlapping or disjoint version sets | The union |
| A peer omits the member | Contributes nothing; it never suppresses another peer's entries |
| A peer lists one Pack and omits another | The omitted Pack is composed only from peers that list it |
| A peer lists an empty version array | Explicit opt-out for that peer; contributes nothing, and the Pack survives only when another peer lists a version |

The composed view is a **discovery summary, never a routing input**. An entry `(pack, version)` states that at least one connected peer's authenticated manifest lists it; it has the same standing as the `capabilities`, `roles` and `namespaces` unions. Every request is constrained by the selection rule below, and a consumer that needs a per-peer promise reads `listPeerHostCapabilityManifests`.

**Integer domain.** An advertised `module_packs` value is an array of exact integers in the closed interval `[0, 2^53-1]` — `[0, 2]` is a well-formed advertisement, and negatives, non-integers and larger values are refused by the schema. The shared schema-version gate `[1, 2^53-1]` applies to a stored `pack_version` and to a derived requirement pair, never to the advertised arrays, and composition collects every listed integer: an out-of-gate advertisement can never match a requirement but stays in the discovery union. The member contract is in [`spoke-data-model.md`](../protocol/spoke-data-model.md) §Module packs (optional).

**Requirement source.** The selection payload's `entry` member, a `KnowledgeEntry`. `putKnowledgeEntry(entry, expectedBaseRevision)` sends the selection payload `{ entry, expected_base_revision }` for op `port.knowledge.put`, and the scoped variant `putKnowledgeEntryInScope(entry, expectedBaseRevision, scope)` adds `scope` when the session negotiated `spoke-knowledge-scoped`; every other router method keeps its current selection payload. Read operations are not constrained: a host returns stored containers verbatim and needs to serve no Pack to return one.

**Requirement derivation.** One pure function derives the requirement, the same in both languages, living beside the validator because it uses its inventory, its settled mental-field order and its recognition rule:

- TypeScript, `packages/spoke-operations/src/narrative/validate.ts`: `export type NarrativePackRequirement = readonly (readonly [pack: NarrativePackId, version: number])[];` and `export function narrativePackRequirement(entry: unknown): NarrativePackRequirement;`
- Rust, `crates/spoke-operations/src/narrative/validate.rs`: `pub type NarrativePackRequirement = Vec<(NarrativePackId, u64)>;` and `pub fn narrative_pack_requirement(entry: &serde_json::Value) -> NarrativePackRequirement;`

Both mean an ordered list of `(pack, version)` pairs, the shared vector's `[pack, version]` pair. `number` and `u64` both hold a schema-version integer `[1, 2^53-1]`; the shared gate is applied before a pair is contributed. The function is total: an `entry` that is not an object, or that carries no recognized container, yields an empty requirement.

1. Read `entry.modules` (the top-level `KnowledgeEntry` member, not under `body`) and visit `entry.modules.mental` → `participant`, `entry.modules.relational` → `dyadic`, `entry.modules.shared` → `shared`, in that order.
2. `mental` yields one container per object-valued mental field in the settled nine-field order; `relational` and `shared` yield the module value itself when it is an object.
3. A container is recognized exactly when the pure validator recognizes it under its own rule ([`domain-profile-narrative-pack-validation.md`](../domain-profiles/domain-profile-narrative-pack-validation.md) § Recognition and version behavior): a container with no key that is a known slot for its scope is unrecognized. Participant recognition requires a known slot of the current mental field group; a slot known to another group is an extension slot in this container, so a Participant container whose only Pack-known slot belongs to another field group is unrecognized and contributes no requirement.
4. Each recognized container whose `pack_version` passes the shared schema-version gate contributes `(pack, pack_version)`. A recognized container with a `pack_version` outside the gate contributes nothing; the selected peer's validator owns that refusal (`invalid_pack_version`), or preserves the container when the peer is opted out.
5. The result is deduplicated, with Packs in frozen order and versions ascending.

**Eligibility.** When the requirement is non-empty, a candidate survives only when its cached manifest carries `module_packs` and, for every `(p, v)` in the requirement, `module_packs[p]` exists and contains `v` by exact integer equality — no string form, conversion or prefix match.

- A peer that omits the member is never eligible for a requirement-bearing request, and is unaffected for every other request.
- A peer that lists the Pack but not the stored version is excluded.
- A peer that lists other Packs but not this one is excluded.
- An empty version array is the explicit opt-out and is excluded.

When the requirement is empty the filter is skipped and selection is byte-identical to the baseline router.

**Placement.** The Pack filter is the **last hard filter**: it runs after the cognition conjunct and before role preference. Every existing hard filter keeps its first-denial, so a request that fails an earlier filter is rejected with the same message as the baseline router. Role preference and the lowest-`peer_id` UTF-8 byte-order tie-break are unchanged and apply only to Pack-eligible survivors. `selectPeerForOp` / `select_peer_for_op` stay the pure entry points: both call the shared requirement derivation, both read `module_packs` from the candidate's cached manifest, and both consume the `routing` family of the shared vector file below.

**Failure.** When no candidate survives, the router returns the existing terminal reject: `CAPABILITY_PORT_MISSING` with `details.wire_code = details.kind = "no_capable_peer"` and `details.op`. The message names the whole requirement in requirement order — `no peer serves narrative Pack versions participant@1, dyadic@2`. No new `details` member is introduced.

**No retry.** Selection is a one-shot pure function of the candidate set. When the selected peer rejects at runtime, the router returns the peer's reject unchanged (D11 failure policy). The authenticated manifest already established eligibility, so a runtime `unsupported_pack_version` after selection means the peer's manifest is stale or false; an alternate retry would hide that.

**Undeclaring peers.** A peer whose cached manifest lacks `module_packs` contributes nothing to composition and is never eligible for a requirement-bearing request. Why such a peer exists — the closed-schema handshake reject and the sender that never trims — is in [`spoke-connect.md`](../connect/spoke-connect.md) §Signature canonicalization (hello).

**Validation boundary.** The host adapter that serves `port.knowledge.put` obtains the validator context's `declared_packs` from its own manifest through `narrativePacksFromManifest` / `narrative_packs_from_manifest` and propagates the helper's reject; pure validation keeps receiving only the context ([`domain-profile-narrative-pack-validation.md`](../domain-profiles/domain-profile-narrative-pack-validation.md) §Host adapter duty). The hello path does not call the helper.

**Shared vector contract.** `fixtures/narrative/module-packs-decision-vectors.json` is provider-neutral JSON shared by both language suites, which already load the sibling `pack-validation-vectors.json`. The file and its coverage guard exist; the router selection, the requirement derivation, the manifest helper and the test suites consume the `routing`, `adapter` and `no_duplication` families.

Envelope: an object with `version: 1` and a `vectors` array. Every vector carries a unique `id`, a `family`, a non-empty `covers` list of branch keys and an `expect` object.

| Family | Input members | `expect` |
|---|---|---|
| `composition` | `peers: [{ peer_id, module_packs? }]` | `module_packs`: the composed object, or `null` for an omitted member |
| `routing` | `op`, `payload`, `candidates: [{ peer_id, manifest }]` with full manifests | `requirement`: an array of `[pack, version]` pairs; then `select: peer_id`, or `reject: { code, wire_code, kind, op, message }` |
| `older_peer` | `manifest` | `closed_schema_without_member: "reject"`, `typescript_baseline: "accepts-and-caches"`, or `declared_packs` |
| `adapter` | `module_packs?` | `declared_packs` |
| `no_duplication` | `extensions`, `module_packs?` | `ok: true`, or `reject: { reason, field, namespace, key }` |
| `hello` | `golden`: a top-level key of `crates/spoke-connect/tests/fixtures/golden-hello.json` | Pinned by the golden SSOT, never duplicated here |

Required branches — the coverage guard asserts every key below is covered by at least one vector's `covers`:

- `composition`: `zero-peers`, `single-peer`, `identical-sets`, `overlapping-sets`, `disjoint-sets`, `peer-omits-member`, `partial-pack`, `empty-array-opt-out`, `unsorted-arrays`
- `routing`: `no-requirement`, `unrecognized-container`, `non-schema-version-pack-version`, `exact-version-match`, `version-mismatch-excluded`, `pack-omitted-excluded`, `peer-omits-member-excluded`, `empty-array-excluded`, `multi-container-requirement`, `terminal-no-capable-peer`, `hard-filter-precedence`, `role-preference-preserved`, `tie-break-preserved`
- `older_peer`: `closed-schema-rejects-member`, `typescript-baseline-accepts-member`, `older-sender-preserved`
- `adapter`: `absent-member`, `absent-pack`, `empty-array`, `exact-integers`
- `no_duplication`: `clean`, `restatement-rejected`, `module-packs-key-rejected`, `non-pack-shape-accepted`, `mixed-shape-accepted`, `empty-object-accepted`, `without-member-rejected`
- `hello`: `no-member` (the existing golden `manifest`), `with-member` (a new golden top-level key `with_module_packs`)

Coverage guard: `packages/spoke-operations/src/narrative/decision-vectors.test.ts`, a Vitest test co-located with `validate.test.ts`, asserting the envelope, unique ids, the family-specific member shapes and the full required-branch set above. It validates the fixture's shape and coverage and executes no router, derivation or helper code. Removing any required vector fails it; no `package.json` script changes.

Consumers: the manifest helper tests consume `adapter`, `no_duplication` and the `requirement` of `routing`; both router suites consume `routing`; `older_peer.closed-schema-rejects-member` is consumed by the focused Ajv manifest-schema test at `tooling/codegen/test/host-capability-manifest-schema.test.mjs` and by a Rust decode test beside the hello crypto tests; `older_peer.typescript-baseline-accepts-member` by a TypeScript hello characterization test. The `hello` vectors are consumed through the golden hello suites: each names a `golden` top-level key of `crates/spoke-connect/tests/fixtures/golden-hello.json` — `manifest` and `with_module_packs` carry the absent-member and with-member golden hellos. The TypeScript baseline branch characterizes current behavior; it is not an endorsement.

### TS↔Rust parity

The TS and Rust RemoteAdapter/Transport are behaviorally aligned (loopback interop suites in both languages):

- **Public surface:** async `BaselinePorts` (seven families) + dial (`connectRemoteAdapter` / `connect_remote_adapter`) + tool registry (`registerToolHandler` / `register_tool_handler`) + tool invoke face (`invokeTool` / `invoke_tool` on the adapter, the responder, and the router) + read-only session info (`sessionId`, `remotePeerId`, `remoteManifest`, `state`; Rust returns `Option` where TS returns `""` / throws) + `close` (TS sync, Rust sync; the Rust `Transport::close` itself is async, matching the trait).
- **Signature mapping:** TS `async`/`Promise` ↔ Rust `#[async_trait] async fn → SpokeResult` (Send futures). `orchestrateUpsert(remoteAdapter, req)` / `orchestrate_upsert(&remote_adapter, req)` compile against the same `BaselinePorts` surface.
- **Port-method → invoke mapping:** identical `port.*` catalogue, snake_case payloads, `ConnectInvokeRequest`/`ConnectInvokeResponse` reuse, no core-op reuse.
- **Encapsulation:** all connect verification (hello sign/verify, allowlist, nonce, sequence, correlation, dispatch awareness, capability-token attach, protocol_version 2 per-envelope auth sign/verify) is internal in both; consumers never call it.
- **Multi-peer parity:** identical `MultiPeerRouter` surface in both languages — registry (`registerPeer` / `unregisterPeer` / `listPeers`), selection inputs + algorithm (D11), composed/per-peer aggregation, and the `no_capable_peer` + as-is failure policy; dual-peer loopback routing proofs in both languages (disjoint manifests route `orchestrateUpsert` / `orchestrateCheck` to the capable peer, the deterministic tie-break resolves a third matching peer, and a no-match request returns `no_capable_peer`).
- **Tool serving (D13):** `registerToolHandler` / `register_tool_handler` — grammar-validated (TS throws on both sides; Rust splits by side — dialer-side `RemoteAdapter` panics, responder-side `ConnectResponder` returns the library `SpokeResult<()>` with the reject passed through verbatim and `Ok(())` only after the insertion; D13 registry row), last-wins overwrite, registry never mutates the manifest; handler containment (TS `toErrorEnvelope` / Rust `catch_unwind` at the future-poll boundary) with the application `SpokeReject` passing through verbatim; deny-code matrix identical (`op_unsupported` gate-fail / no-handler, `auth_failed`, `invalid_sequence`); signed responses with correlation echo. Handler type parity: TS `(args: Record<string, unknown>) => Promise<SpokeResult<unknown>>` (parameter named `args` — `arguments` is rejected by TypeScript strict mode; positional contract unchanged) ↔ Rust `Arc<dyn Fn(Value) -> BoxFuture<'static, SpokeResult<Value>> + Send + Sync>`.
- **Tool invoke face (D13/D14):** `invokeTool` / `invoke_tool` on `RemoteAdapter`, `ConnectResponder`, and `MultiPeerRouter` — grammar fail-fast (`INVALID_INPUT` with `details.capability_id`, no wire traffic), `#invokeOp` / `invoke_op` wire-order serialization, deferred-send poison-close, per-waiter timeout (waiter-only), D7 deny mapping (`CAPABILITY_PORT_MISSING` + `details.wire_code`), `{ result }` success-payload gate (`INTERNAL_ERROR` `details.kind = "transport"` on malformed success).
- **Responder (D14):** `connectResponder` / `connect_responder` — same options shape, allowlist-first handshake recipe, `port.*` serving via the D4 catalogue (each served response for `port.*`, the whole `extract` service call and `knowledge.hydrate` run inside the responder's local serve budget — expiry answers one signed `INTERNAL_ERROR` / `details.kind = "timeout"` and leaves the session usable in both languages; the budget bounds the wait, never work already invoked: Rust drops the future of a directly awaited single-call provider, leaves a spawned hydration walk to finish, and TS stops awaiting and consumes the late settlement), reverse tool face, session info + `close`; **intentional divergence** — TS returns `Promise<ConnectResponder>` (instance), Rust returns `Arc<ConnectResponder>` with **no `Result`** (the TS seed-length throw is type-enforced via `[u8; 32]`, so the error slot is uninhabitable); handshake failures surface via `state → Closed` + transport close in both; registration grammar failure is native to each language (TS throws / Rust returns the library `SpokeResult<()>`).
- **Router tool face (D14):** `RoutedRemoteAdapter.invokeTool` / `invoke_tool` + `MultiPeerRouter.invokeTool` / `invoke_tool` — exact-capability hard filter over the cached hello manifest, lowest-`peer_id` UTF-8 byte-order tie-break, terminal `no_capable_peer` reject (`CAPABILITY_PORT_MISSING` + `details.op = capability_id`), selected-peer reject as-is; composed manifest `tools[]` union (dedup by `capability_id`, lexicographic order for stability).
- **FFI mirror (D15/D16):** the FFI surface mirrors the locked D13–D16 library faces — `invoke_tool` on the adapter / router / responder, `register_tool_handler`, and the `connect_responder_ffi` factory — as synchronous block-on-async calls over the cdylib-owned runtime (D12); native bindings consume only the FFI surface, and the mirror adds no behavior of its own (error rows extend the D7 mapping by reference), so the TS↔Rust parity rows remain the D13/D14 library rows above.
- **Memory surface (`spoke-memory`):** `RemoteAdapter implements BaselinePorts, MemoryPort` (TS) / `impl MemoryPort for RemoteAdapter` (Rust) — one method per `memory.*` op over the same invoke path, method→op table exported for parity, no `port.*` catalogue entry; responder-side `RemoteMemoryService` seam with `MemoryPortService` + admission context in both languages; loopback proofs (TS `tests/remote/memory-golden.test.ts`, Rust `tests/memory_loopback.rs` + `tests/memory_golden.rs`) cover round-trips, capability-gate denies, and the memory reject classification rows. The family is optional in both languages (TS `./remote` subpath, Rust `remote-adapter` feature) and adds no session-core parity row.
- **Dispatch prefix rule + guard hardening (D13):** `requiredCapability` / `required_capability` return the op string itself for the `tools.` prefix (Rust widens `Option<&'static str>` → `Option<&str>`, source-compatible — `ffi.rs` untouched); parity golden vector in both languages (authorized / not-negotiated / token-membership); TS `isConnectInvokeResponse` and Rust `wire_response_correlation` reject `op`-bearing documents (request-first classification).
- **Deviations (both languages, by design):** `remotePubkey` in dial options (hello verification requires the remote public key; the derived peer_id is checked against the allowlist — key acquisition is transport-adapter-owned); `close()` and `state` on the public surface (lifecycle resource release + read-only session info, not verification helpers).
- **Surface non-widening:** RemoteAdapter / responder / router surfaces sit strictly above session-core and are D13/D14 parity-table additions, not session-core; the session-core parity table is touched exactly once — the `tools.` dispatch-gate prefix rule (TS + Rust in lockstep, golden vectors in both languages). Transports remain intentionally asymmetric and outside parity.

### Non-goals

- WebSocket (or libp2p) implementation inside the Transport interface module beyond loopback tests  
- New connect or ops JSON Schema files  
- Silent sync compatibility shims on operations  

## Invariants

- `RemoteAdapter` sits **above** session-core: it reuses allowlist, hello crypto, nonce, sequence, correlation, dispatch gate, and capability-token handling, and does **not** expand the TS↔Rust session-core parity table. Transports remain outside that parity surface.
- `Transport` is message-oriented: one connect envelope's bytes per `send` / `recv`; byte-stream carriers own length-prefix (or equivalent) delimiting.
- No new wire codes. Dispatch denials answer existing codes (`op_unsupported` / `capability_missing`), which the dialer maps to `SpokeResult` reject `CAPABILITY_PORT_MISSING` with `details.wire_code` preserved; port methods always settle to `SpokeResult`.
- Concurrent port calls on one established session are allowed: outbound `sequence` is allocated atomically at send time, responses demultiplex on `request_id` plus echo checks, in-flight `request_id`s are never reused, and protocol v1 defines no retry.
- Every post-hello envelope is authenticated (protocol_version 2); a forged, tampered, stripped-signature, or session-unbound envelope fails only that waiter and leaves the session usable.
- Multi-peer selection is a pure function of the registered peer set: hard capability filter, role soft preference, then lowest `peer_id` in UTF-8 byte order. Capability selection never takes a per-op `peer_id`.
- D18: a `port.knowledge.put` request with a non-empty derived Narrative Pack requirement is served only by a peer whose cached manifest lists every `(pack, version)` pair by exact integer equality; the Pack filter is the last hard filter, an undeclaring peer is never eligible, a miss is the terminal `no_capable_peer` reject with no retry, and the composed `module_packs` union is a discovery summary that never selects a peer.
- Serving order is **capability gate → Scope declaration validation → `spoke-knowledge-scoped` marker gate → Scope conjuncts → decode → provider face probe → serve or deny**; knowledge admission and scope matching follow the knowledge-face probe, and a declared-but-not-provided family denies (`op_unsupported`) instead of succeeding emptily.
- Knowledge serving derives `scope_id` and `viewpoint` from authenticated-peer admission; admission and scope mismatches answer `NOT_AUTHORIZED` without existence details. A `scope` declared on `port.knowledge.get` / `put` is honoured or refused, never dropped: the dialer sends it only under a negotiated `spoke-knowledge-scoped` and the responder refuses an unnegotiated one.
- The native ports table is ABI revision 2, with the knowledge admission and scoped callbacks appended after the existing layout.
- Over FFI every exported call is a synchronous block-on-async call over the cdylib-owned runtime, panics never unwind across the boundary (`INTERNAL_ERROR`, `details.kind = "panic"`), and no envelope-auth / sequence internals are exported.

## Where it lives

| Surface | Path |
|---------|------|
| TS remote surface | `packages/spoke-connect-ts/src/remote/` (`./remote` subpath export) |
| Rust remote surface | `crates/spoke-connect/src/remote/` (`remote-adapter` cargo feature) |
| FFI surface | `spoke-connect` cdylib (`ffi` + `remote-adapter` features) |
| Connect wire, session-core, framing, dispatch gate | `.agents/specs/connect/spoke-connect.md` |
| Port families, orchestration, `SpokeResult` | `.agents/specs/protocol/spoke-operations.md` |
| Narrative Pack requirement derivation | `packages/spoke-operations/src/narrative/validate.ts`, `crates/spoke-operations/src/narrative/validate.rs` |
| Module packs decision vectors and coverage guard | `fixtures/narrative/module-packs-decision-vectors.json`, `packages/spoke-operations/src/narrative/decision-vectors.test.ts` (D18) |
| Language-native client route decision (pure-TS primary, js-libp2p fallback) | `.agents/adr/implemented/architecture/2026-08-01-spoke-connect-ts-route.md` |
| Memory port families and their op table | `.agents/specs/memory/spoke-memory.md` |
| Reference responder (demo drives the public `connectResponder` factory) | `examples/connect-demo/server/src/transport/ws-server.ts` |
| Loopback test suites | `packages/spoke-connect-ts/tests/remote/`, `crates/spoke-connect/tests/remote_loopback.rs` |

## Change obligations

- Changing a port-method row, op string, payload shape, or required capability → update the D4 catalogue, the ownership-conjunct text, and the parity rows in §Current state here same PR, and keep `.agents/specs/connect/spoke-connect.md` dispatch-gate rules in step.
- Adding a decision rule → add it as a `D<n>` section in §Current state here, and record the decision and its real alternatives in an ADR under `.agents/adr/implemented/architecture/` in the same PR.
- Changing an error mapping row → update D7 and every face that cites it (D13 deny matrix, D15/D16 `FfiError` rows) in the same PR.
- Changing `module_packs` composition, the Narrative Pack selection rule or the shared vector contract → update D18 and `fixtures/narrative/module-packs-decision-vectors.json` with its coverage guard in the same PR, and keep the ADR under `.agents/adr/proposed/architecture/` in step.
- Widening or narrowing the public surface → update the parity section and the encapsulation row here same PR; touching session-core parity itself requires a corresponding `.agents/specs/connect/spoke-connect.md` change.
- Changing an FFI signature or boundary type convention → update D12/D15/D16 here in the same PR as the wrapper code.
- Changing a connect wire shape → that change belongs to `.agents/specs/connect/spoke-connect.md` and `schemas/`; update this page's references in the same PR.
