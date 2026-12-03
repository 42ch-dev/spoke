# ADR: Capability-gated exact `(entry_id, revision)` exclusion of injected entries in `AssembleRequest`

Status: proposed — the capability gate, exact-pair rule, fail-closed revision contract, ordering and M3 Connect path are frozen; implementation is pending
Date: 2026-12-02

## Problem

A conversational product assembles context on every turn. Much of what the previous packet held is still in the model's context window, so re-injecting it is waste. `AssembleRequest` has no way to say "I already have these" (`schemas/ops/assemble-request.schema.json`; `.agents/specs/protocol/spoke-ops.md` § Per-operation contract, `assemble`), so each product solves it privately — under `request.extensions.<namespace>`, or by narrowing `scope.entry_ids` itself — and no host can honour the request generically.

A second gap sits on the response side. An `AssembleEntry` is `{entry_id, entry_type, canonical_name, snippet?}` (`.agents/specs/protocol/spoke-data-model.md` lines 808–817) and carries no `revision`. A caller that wants to exclude an entry next turn must know the revision it was injected at, and today nothing tells it.

The hazard is the obvious shortcut: describe *what the caller already holds* in terms of the host's cache. A "cached entries", "kv_prefix" or "snapshot_state" member would tie a wire request to one host's internal reuse machinery, would let a request assert host state it cannot know, and would make `AssembleRequest` a carrier for a product-local optimization. The standing boundary is that `assemble` is wire-only and carries no compute semantics (`spoke-ops.md` § assemble wire-only boundary).

Mindcore's public gap record at commit `6adc565a` plans re-presentation inputs such as a watermark and host-state inputs for its own frame tool (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). That is a product mechanism and not a requirement for this request.

A third hazard appears once the member exists on a baseline request: a host that ignores it is indistinguishable from one that honoured it, because both return a valid packet. An optional member with a silent-ignore fallback makes "excluded" a hope.

## Proposal

**Capability.** A new optional flag `spoke-assemble-exclusion`, declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership like `spoke-history`. It does not raise baseline conformance: a host that never declares it is exactly as conformant as today. The capability name is part of this decision.

**Request member.** Add one optional member to `AssembleRequest`:

```ts
exclude_injected?: Array<{ entry_id: string; revision: integer }>;
```

- **Neutral.** The list states a fact the caller owns — *I hold entry X at revision N* — and nothing about the host. It names no cache, snapshot, prefix, token count or budget.
- **Exact match, per pair.** Each `(entry_id, revision)` pair is evaluated independently. An entry is excluded from the returned packet's `entries` when, and only when, its `entry_id` appears in a pair **and** the revision the assembler would have injected equals that pair's `revision`.
- **Stale is not excluded.** If the assembler's candidate for `entry_id` is at any other revision, the entry is injected as if it were not listed: the caller holds an outdated copy and needs the current one. There is no partial match and no "exclude anyway".
- **Several pairs per entry are allowed.** A caller accumulates pairs across turns, so the same `entry_id` may appear at several revisions. Each pair is compared on its own; a stale pair is a no-op and never affects the outcome of another pair. Repeated pairs are valid input. At most one revision value per `entry_id` can equal the current candidate; duplicate identical pairs may both match and produce the same outcome.

**Candidate revision requirement.** `KnowledgeEntry.revision` remains optional in the data model for baseline compatibility. Every authorized candidate adapted to a capability-gated assemble or knowledge-view response must carry a concrete revision. Validation covers the full authorized candidate set before exclusion or `max_entries` truncation. An absent revision rejects the whole operation with no successful packet/list and no partial result; the host never synthesizes revision `0`, treats absence as a wildcard, silently omits the candidate or returns an unversioned entry. A pair at revision `0` matches only an actual candidate revision `0`.

| Boundary | Required absent-revision result |
|---|---|
| Local builder/orchestrator | `SpokeResult` reject `INVALID_PACKET_INPUT`; `details = {entry_id, field: "revision", capability}` |
| Connect responder | Signed `ErrorEnvelope` with `code: "INVALID_PACKET_INPUT"` and the same details; no success payload or partial packet/list |
| RemoteAdapter client receiving a conforming host reject | Maps back to `INVALID_PACKET_INPUT` |
| RemoteAdapter client receiving a malformed capability-gated success missing `revision` | `INTERNAL_ERROR` with `details.kind = "transport"` |
| Neither capability negotiated | Baseline `AssembleEntry` behavior; an absent revision is allowed and no revision member is emitted. Baseline knowledge get/list keep the full `KnowledgeEntry` / `KnowledgeEntry[]` shape and preserve any existing optional `revision` unchanged. |

`details.capability` is `spoke-assemble-exclusion` whenever exclusion is active, otherwise `spoke-knowledge-view` when view is active; with neither capability active baseline behavior applies and no absent-revision reject exists. The attribution is fixed so TypeScript and Rust sign the same detail (vectors `revision.absent.exclusion`, `revision.absent.view`, `revision.absent.both`).

The returned value is the revision observed on the `KnowledgeEntry` read for this assemble; the protocol does not promise snapshot locking.

**Dispatch rule and M3 Connect path.** A shape-valid request whose `exclude_injected` is present and non-empty requires negotiated `spoke-assemble-exclusion`. Without it, Connect refuses with the existing `capability_missing` branch before invoking the provider or raw-node handler and without side effects, following the payload-dependent requirement pattern the cognition family already uses (`.agents/specs/cognition/spoke-cognition-consumer-contract.md` §2.1). Shape validation of the full raw request runs after envelope/static/token checks and before every payload-dependent gate on both serving paths — the `spoke-cognition` conjunct as well as the exclusion verdict: a malformed pair or field is `INVALID_INPUT` with zero provider and zero raw-handler calls even when a capability is absent, so a malformed pair plus an unnegotiated cognition requirement is `INVALID_INPUT`, not `capability_missing` or `op_unsupported` (vector `connect.exclusion.invalid-input-cognition`). There is no silent-ignore fallback. An absent or empty list adds no payload-dependent dispatch requirement and preserves baseline dispatch. If `spoke-assemble-exclusion` is negotiated, revision composition still applies to every returned `AssembleEntry` even when the list is absent or empty.

M3 is not local-only. `assemble` keeps its static `spoke-baseline` requirement. Both Connect implementations add the exclusion and knowledge-view capability constants plus a payload-dependent exclusion predicate. A responder assemble arm validates the full raw request, applies the exclusion capability gate to a shape-valid non-empty list before orchestration, resolves the authenticated peer's admitted scope through the serving host's knowledge admission face — the request-scoped face first, then the peer-only face, never the baseline face — refuses an out-of-admission declared scope or an absent admission face with the existing `NOT_AUTHORIZED` refusal and no port read, narrows the request scope to the effective scope, derives `AssembleCapabilities` from the signed negotiated set, calls `orchestrateAssemble` through the existing baseline serve face with the host-local `CurrentViewPolicy`, and validates the response before signing. TypeScript and Rust expose `RemoteAdapter.assemble(request)`. The Rust raw node applies the same payload-dependent gate before its configured invoke handler runs. Peer selection for a non-empty exclusion list considers only peers advertising `spoke-assemble-exclusion`. No new `RemoteAssembleService`, composite face, cache, replay store or product-runtime semantic is introduced.

**Response member.** When either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated, every `AssembleEntry` in the returned packet carries `revision: integer` exactly once — the revision at which the host injected it. This is what lets a caller build its next exclusion list from the packets it has received instead of guessing. When neither capability is negotiated, the `AssembleEntry` shape is unchanged and `revision` is absent; the composition table below is the single authority for which members appear.

`AssemblePacket` itself gains no member: no "excluded" echo, no count, no honoured-list. Every returned entry is one the host did not exclude, so an echo would repeat what the packet already shows. A host that returns a stale entry thereby tells the caller it is current.

**Composition with knowledge views.** `2026-12-02-knowledge-view-levels-and-hydration.md` adds the same `revision` member to `AssembleEntry` under `spoke-knowledge-view`, plus M4 view fields. The two capabilities compose by one rule per member:

| `AssembleEntry` member | Present when |
|---|---|
| `revision` | Either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated |
| `summary`, `layers`, `outline` | Only when the request carries `knowledge_view` and `spoke-knowledge-view` is negotiated; M4 surface, not added by M3 |

M3 implements only the `revision` row. It recognizes `spoke-knowledge-view` when deriving assemble capabilities so a host that negotiated the view flag still emits `revision` exactly once; it does not yet accept `knowledge_view` or emit view fields. The existing `snippet` member remains governed by baseline behavior and is independent of both capabilities. The sibling record's bare get/list view shape and provider-defined section handles remain M4 contract surfaces and do not change this table. A packet is byte-identical to today's only when neither capability is negotiated and no view is requested. A host serving both capabilities produces one packet that is conformant under both records.

**Ordering, scope and authorization unchanged.** The normative order is:

1. Validate the request shape, then enforce the pre-handler capability gate.
2. Authorize/disclose and scope candidates; on the Connect responder path, admit the authenticated peer for the declared `scope.scope_id` through the knowledge admission face, require admitted-scope equality and narrow to the effective scope before any port read (`NOT_AUTHORIZED` otherwise, with zero reads). Validate revisions across the full authorized candidate set and compute the cognition projection from that set exactly as today.
3. Apply exact `(entry_id, revision)` exclusion only to the packet's `entries`.
4. Truncate the surviving entries to `max_entries`.

Excluded entries do not consume the packet budget. The list never widens scope, never names an entry outside `scope`, and grants no visibility. An `entry_id` in the list that the caller may not read, that is outside scope, or that does not exist produces nothing: it is not injected and not reported. Authorization, disclosure and `Scope.cognition` projection are unchanged; exclusion applies only to which authorized entries become packet `entries`. The returned `revision` is the entry's own stored revision and discloses nothing beyond what a `get` of the same entry would return to the same caller.

`max_entries` stays an advisory wire hint under v0.1 conformance: conformance means emitting or consuming a valid `AssemblePacket`, not running assembly. The reference builder and the M3 responder guarantee steps 3–4, and the `ordering.max-entries-*` vectors bind that reference boundary only.

**Shape validation.** `entry_id` non-empty, `revision` an exact integer in `[0, 2^53]`. Nothing else about the list is rejected: repeated `entry_id` values at equal or different revisions are ordinary input.

**What stays product-local.** `snapshot_state`, `dirty_overlay`, `base_snapshot_ref`, KV-cache state and prefixes, token budgeting, and packet caching are host-internal mechanisms. Whether a host uses `exclude_injected` to protect a cache prefix is its own affair and never crosses the wire. No cache vocabulary enters any schema.

## Alternatives considered

- **A baseline optional member with a silent-ignore fallback.** Rejected. A caller could never learn whether its list was honoured, so it would have to diff the returned packet against its own holdings on every turn — the work the member exists to remove. The capability flag makes support negotiable and the refusal explicit.
- **No `revision` on `AssembleEntry`; the caller looks each entry up.** Rejected. It costs one `get` per returned entry to learn the revision, and a lookup after the packet can already observe a newer revision than the one injected, which would make the next exclusion list stale by construction.
- **One pair per `entry_id`, with a different revision for the same `entry_id` rejected as `INVALID_INPUT`.** Rejected. A caller that accumulates returned revisions across turns legitimately holds several pairs per entry — the previous packet's and the one before it — and forcing it to prune the list would move the bookkeeping back onto the caller. Evaluating each pair independently needs no such rule.
- **A cache-shaped member (`cached_entries`, `kv_prefix_length`, `snapshot_state`).** Rejected. It asserts host state from a request, ties the wire to one reuse mechanism, and turns `AssembleRequest` into a compute carrier the wire-only boundary forbids.
- **Exclude by `entry_id` alone.** Rejected. It would suppress an entry the caller holds at a stale revision, so the model would keep reasoning from outdated content with no signal.
- **Exclude if the listed revision is `>=` the candidate's.** Rejected for the same reason in the other direction: it hides a host-side rollback or a lower current revision.
- **Echo the honoured exclusion list in `AssemblePacket`.** Rejected. It changes the packet object for information the `entries` already imply, and it adds a second place where the packet and the entries could disagree.
- **Put the list under `request.extensions.<namespace>`.** Rejected. Excluding already-held content is a cross-product need, and an extension member cannot be honoured by a host that does not know the product's namespace.
- **Reuse an existing flag instead of a new one.** Rejected. `spoke-baseline` cannot carry it without raising baseline conformance, and `spoke-cognition` or `spoke-history` describe unrelated served surfaces.
- **Treat an absent candidate revision as `0`, a wildcard or a reason to skip the candidate.** Rejected. Each choice would make a capability-gated success assert a revision the provider never supplied. The whole operation fails closed instead, while baseline behavior remains unchanged.
- **Deliver M3 as a local-only operations change.** Rejected. The responder has no assemble arm and the adapter has no assemble method, so a local-only change cannot provide the negotiated pre-handler refusal or the TypeScript/Rust remote contract.
- **Add a new `RemoteAssembleService` or composite face for M3.** Rejected. The existing baseline serve face already supplies every port assemble needs; another face would only wrap the same orchestration path.

## Acceptance criteria

- A shape-valid non-empty `exclude_injected` without negotiated `spoke-assemble-exclusion` returns `capability_missing` before provider or raw-node handler side effects; the refusal makes zero calls on both Connect paths. Full raw-request shape validation precedes that verdict and the `spoke-cognition` conjunct, so a malformed pair is `INVALID_INPUT` with zero calls even without the capability or with an unnegotiated cognition requirement (vector `connect.exclusion.invalid-input-cognition`). An absent or empty list adds no payload-dependent dispatch requirement and preserves baseline dispatch. When `spoke-assemble-exclusion` is negotiated, revision composition still applies to every returned `AssembleEntry` for an absent or empty list. Vectors: `connect.exclusion.capability-missing`, `connect.exclusion.invalid-input`, `connect.exclusion.absent-baseline`, `connect.exclusion.empty-baseline`, `revision.present.exclusion`.
- An exact authorized in-scope pair excludes the candidate; a pair one revision below or above the candidate does not; duplicate identical pairs are idempotent; mixed current/stale pairs exclude only when one pair is exact. Every surviving entry carries its current revision. Vectors: `revision.present.exclusion`, `revision.zero.exact`, `exclusion.exact`, `exclusion.stale-lower`, `exclusion.stale-higher`, `exclusion.duplicate`, `exclusion.mixed-revisions`, `exclusion.mixed-stale`.
- Every returned `AssembleEntry` carries `revision` exactly once when either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated, including a non-view request on a view-capable host. With neither capability, baseline `AssembleEntry` emits no `revision` and keeps the baseline `snippet` shape. Baseline knowledge get/list keep the full `KnowledgeEntry` / `KnowledgeEntry[]` shape and preserve any existing optional `revision` unchanged. Vectors: `composition.neither`, `composition.exclusion-only`, `composition.view-only`, `composition.both`.
- A capability-gated authorized candidate without `KnowledgeEntry.revision` rejects the whole operation with `INVALID_PACKET_INPUT` and `details = {entry_id, field: "revision", capability}`; no packet/list or partial result is returned. When both capabilities are negotiated, `capability` is `spoke-assemble-exclusion`. Validation covers the full authorized candidate set before exclusion and `max_entries`. Revision `0` is never synthesized, absence is never a wildcard and the candidate is never silently omitted. Vectors: `revision.absent.exclusion`, `revision.absent.view`, `revision.absent.both`, `ordering.absent-revision-before-truncation`.
- Connect returns the same absent-revision failure in a signed `ErrorEnvelope`; a conforming host reject maps back to `INVALID_PACKET_INPUT`; a malformed capability-gated success missing `revision` maps to `INTERNAL_ERROR` with `details.kind = "transport"`. Baseline candidates may still omit `revision`. Vectors: `revision.absent.connect`, `revision.malformed-success.client`, `revision.absent.baseline`.
- Authorization/disclosure/scope filtering and cognition projection run before exact-pair exclusion; exclusion runs before `max_entries`. Excluded entries do not consume the packet budget, surviving order is preserved, and cognition is identical with and without exclusion. `max_entries` truncation is the reference builder/responder guarantee; the wire member stays advisory under v0.1 conformance and these vectors bind only that reference boundary. Vectors: `ordering.authorization-before-exclusion`, `ordering.cognition-baseline`, `ordering.cognition-with-exclusion`, `ordering.max-entries-baseline`, `ordering.max-entries-after-exclusion`.
- A responder-served `assemble` reads no port under the caller's declared scope alone: admission and the admitted scope come from the knowledge admission face, the declared scope must match them, and the effective scope is narrowed before any port read. An out-of-admission scope or an absent admission face answers `NOT_AUTHORIZED` with zero provider calls, with or without a non-empty exclusion list. A matching selector with a wider request entry set still delivers only the narrowed effective scope. Vectors: `connect.scope.out-of-admission-baseline`, `connect.scope.out-of-admission-exclusion`, `connect.scope.matching-selector-narrowing`.
- Shape validation of the full raw request precedes every payload-dependent gate on both serving paths: a malformed non-empty pair is `INVALID_INPUT` with zero provider and zero raw-handler calls even without the capability or with an unnegotiated cognition requirement, while a shape-valid non-empty list without the capability is `capability_missing`. Vectors: `connect.exclusion.invalid-input`, `connect.exclusion.invalid-input-cognition`.
- A listed `entry_id` that is private to another viewer, outside scope or absent yields no entry and no error, does not widen scope or disclosure, and does not suppress authorization/disclosure observations for other in-scope candidates. Vectors: `exclusion.unauthorized-noop`, `exclusion.nonexistent-noop`, `exclusion.out-of-scope-noop`.
- `AssemblePacket` and `assemble-response.schema.json` gain no exclusion echo or count. M3 adds only `exclude_injected` and capability-gated optional `revision`; it does not add `knowledge_view`, `summary`, `layers` or `outline`. The M4 composition row adds view fields only for a requested view under `spoke-knowledge-view`, while `snippet` remains baseline-owned. Vector: `composition.both-view-request`.
- M3 exposes a responder assemble arm and `RemoteAdapter.assemble(request)` in TypeScript and Rust and keeps the static `spoke-baseline` requirement. A valid non-empty exclusion request reaches orchestration only when `spoke-assemble-exclusion` is negotiated; without it, the responder and Rust raw node refuse before provider or handler side effects. An absent or empty list adds no payload-dependent requirement and still reaches the baseline handler. Vectors: `connect.exclusion.capability-missing`, `connect.exclusion.capability-present`, `connect.exclusion.absent-baseline`, `connect.exclusion.empty-baseline`, `revision.absent.connect`.
- A negative, non-integer or greater-than-`2^53` revision returns `INVALID_INPUT`; a repeated `entry_id` at any valid revisions does not.
- No schema member named `cache`, `cached`, `kv_*`, `snapshot_state`, `dirty_overlay` or `base_snapshot_ref` exists on any assemble request or packet.

## Risks

- A provider that omits `KnowledgeEntry.revision` now fails the whole capability-gated operation rather than producing a partial success. Providers supplying assemble/view candidates must therefore expose a concrete revision; baseline consumers remain unaffected.
- A caller that reports a revision it does not actually hold silently keeps an entry out of the packet. The returned `revision` removes the guessing but not the caller's duty to track what it holds; an accumulated list makes a wrong exclusion more likely, not less, so a caller should prune pairs for content it has dropped.
- An accumulated list grows with every turn until the caller prunes it. The host evaluates each pair independently and never depends on list length for correctness, but the request carries the bytes.
- Excluding an entry from `entries` does not remove it from the cognition projection or from `modules.placement`, so a caller that excludes an entry may still receive its current cognition. That is intended — the projection is a current view — but it means exclusion is not a byte-for-byte saving.
- M3 adds a remote assemble surface in two languages. The responder and Rust raw-node gates must stay aligned so a missing capability is refused before any provider or handler call; the shared Connect vectors fix that observable boundary.
- M3 recognizes `spoke-knowledge-view` only for revision composition. A host that negotiates the view flag still emits no view fields until the M4 request and projection surfaces exist.

## Contract basis

The shared provider-neutral corpus is `fixtures/knowledge-ops/assemble-exclusion-vectors.json`.

| Contract | Frozen decision | Shared vectors |
|---|---|---|
| Candidate revision requirement and fail-closed mapping | Q1; D9/D14 | `revision.present.exclusion`, `revision.present.view`, `revision.absent.exclusion`, `revision.absent.view`, `revision.absent.both`, `revision.absent.baseline`, `revision.absent.connect`, `revision.malformed-success.client`, `revision.zero.exact`, `ordering.absent-revision-before-truncation` |
| Exact-pair exclusion, scope and ordering | Q4; D10 | `exclusion.exact`, `exclusion.stale-lower`, `exclusion.stale-higher`, `exclusion.duplicate`, `exclusion.mixed-revisions`, `exclusion.mixed-stale`, `exclusion.unauthorized-noop`, `exclusion.nonexistent-noop`, `exclusion.out-of-scope-noop`, `ordering.authorization-before-exclusion`, `ordering.cognition-baseline`, `ordering.cognition-with-exclusion`, `ordering.max-entries-baseline`, `ordering.max-entries-after-exclusion` |
| Capability composition | Q1/Q3; D9/D12/D14 | `composition.neither`, `composition.exclusion-only`, `composition.view-only`, `composition.both`, `composition.both-view-request` |
| M3 Connect path and pre-handler gate | Q4; D13 | `revision.present.exclusion`, `revision.absent.connect`, `revision.malformed-success.client`, `connect.exclusion.capability-missing`, `connect.exclusion.invalid-input`, `connect.exclusion.absent-baseline`, `connect.exclusion.empty-baseline`, `connect.exclusion.capability-present`, `connect.scope.out-of-admission-baseline`, `connect.scope.out-of-admission-exclusion` |
