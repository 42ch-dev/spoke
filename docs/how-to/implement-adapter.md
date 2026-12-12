---
title: Implement an adapter
---

# Implement an adapter

Your product speaks SPOKE by implementing the **port families your claimed capabilities require** on one adapter type, then calling the matching `orchestrate*` entrypoints from the operations library. The adapter is the only place your product's storage and I/O touch the protocol — every read and write flows through it, and every protocol rule runs in the library before persistence.

<img class="diagram-light" alt="orchestratePromote loads state, runs gates, and persists through adapter ports" src="/diagrams/adapter-promote.light.svg">
<img class="diagram-dark" alt="orchestratePromote loads state, runs gates, and persists through adapter ports" src="/diagrams/adapter-promote.dark.svg">

## 1. Choose your capability level

The adapter port types are sliced by capability. Pick the alias that matches the capabilities your host claims:

| Capability flags | Ports to implement | Composed alias |
|------------------|--------------------|----------------|
| `spoke-baseline` | `KnowledgeEntryPort`, `KnowledgeQueryPort`, `RelationPort`, `ScopeQueryPort`, `FindingPort`, `RuleQueryPort`, `HostManifestPort` | `BaselineAdapter` |
| `spoke-knowledge` | standalone `ScopedKnowledgePort` plus per-peer scope admission for connect serving | none — attach it as the responder knowledge face |
| `spoke-baseline` + `l2-computable` | baseline + `ComputablePort` | `ComputableAdapter` |
| `spoke-baseline` + `l5-fork` | baseline + `ForkTimelineQueryPort` | `ForkAdapter` |
| `spoke-baseline` + `ke-extraction` | standalone `ExtractionPort` | none — the port is passed to `orchestrateExtract` directly |
| `spoke-baseline` + `spoke-memory` | standalone `MemoryPort` (+ `MemoryPorts` probe) | none — the port is your provider boundary and the connect serving seam entry point |
| `spoke-baseline` + `spoke-history` | standalone `HistoryPort` (+ `HistoryPorts` probe) | none — the port is your provider boundary and the connect serving seam entry point |
| `spoke-baseline` + `spoke-knowledge-adoption` | standalone `AdoptionPort` (+ `AdoptionPorts` probe); connect also requires `spoke-knowledge` | none — the port is called directly by your service layer |
| `spoke-baseline` + `spoke-knowledge-view` | standalone `KnowledgeViewPort` (+ `KnowledgeViewPorts` probe); `KnowledgeHydrationPort` (+ `KnowledgeHydrationPorts` probe) for `knowledge.hydrate` | none — L0/L1 section catalogs and L2 pinned spans |
| `spoke-baseline` + `l2-computable` + `l5-fork` | full composition | `FullAdapter` |

The aliases name the same port intersections as `BaselinePorts` / `ComputablePorts` / `ForkPorts` / `FullPorts`. Import them from the operations package:

```ts
import type {
  BaselineAdapter,
  ComputableAdapter,
  ForkAdapter,
  FullAdapter,
  KnowledgeEntryPort,
  KnowledgeQueryPort,
  ScopedKnowledgePort,
  RelationPort,
  ScopeQueryPort,
  FindingPort,
  RuleQueryPort,
  HostManifestPort,
  ComputablePort,
  ForkTimelineQueryPort,
  ExtractionPort,
  MemoryPort,
  MemoryPorts,
  HistoryPort,
  HistoryPorts,
  AdoptionPort,
  AdoptionPorts,
  KnowledgeViewPort,
  KnowledgeViewPorts,
  KnowledgeHydrationPort,
  KnowledgeHydrationPorts,
} from "@42ch/spoke-operations";
```

## 2. Implement the ports

Port methods are async on the normative surface: TypeScript methods return `Promise<SpokeResult<T>>` and Rust traits declare `async fn …(&self, …) -> SpokeResult<T>` — the orchestrators `await` every call.

### KnowledgeEntryPort — entry persistence

```ts
getKnowledgeEntry(entryId: string): Promise<SpokeResult<KnowledgeEntry>>;
putKnowledgeEntry(
  entry: KnowledgeEntry,
  expectedBaseRevision: number | null,
): Promise<SpokeResult<KnowledgeEntry>>;
```

`putKnowledgeEntry` is optimistic-concurrency controlled: `expectedBaseRevision: null` means the entry must be absent (create); a non-null value means the store's current revision must equal it (update). Reject with `STORED_REVISION_STALE` or `REVISION_CONFLICT` otherwise. For real concurrency safety, implement an atomic compare-and-put (CAS) in the adapter — the library stays I/O-free.

### RelationPort — relation persistence

```ts
getRelation(relationId: string): Promise<SpokeResult<Relation>>;
putRelation(
  relation: Relation,
  expectedBaseRevision: number | null,
): Promise<SpokeResult<Relation>>;
```

Revision assignment is adapter-owned: on create (`expectedBaseRevision: null`) seed `revision = 1`; on an accepted update persist `revision = stored + 1`. The returned Relation carries the assigned revision — callers do not set it.

### KnowledgeQueryPort — knowledge reads for check/assemble

```ts
listKnowledgeEntries(scope: Scope): Promise<SpokeResult<KnowledgeEntry[]>>;
```

### ScopeQueryPort — timeline reads for check/assemble

```ts
listTimelineEvents(scope: Scope): Promise<SpokeResult<TimelineEvent[]>>;
```

The orchestrators load scoped data through these ports, then apply the scope-filtering helpers (`filterKnowledgeEntriesByScope`, `filterTimelineEventsByScope`) to narrow to the request's `entry_ids` / `entry_types` / `timeline_scale` refinements.

### ScopedKnowledgePort — admitted connect knowledge serving

```ts
getScopedKnowledgeEntry(scope: Scope, entryId: string): Promise<SpokeResult<KnowledgeEntry>>;
putScopedKnowledgeEntry(
  scope: Scope,
  entry: KnowledgeEntry,
  expectedBaseRevision: number | null,
): Promise<SpokeResult<KnowledgeEntry>>;
listScopedKnowledgeEntries(scope: Scope): Promise<SpokeResult<KnowledgeEntry[]>>;
```

Attach this standalone port to the responder's knowledge face with an admission callback that maps the authenticated peer id to its permitted `Scope`. The three knowledge ops require `spoke-knowledge` explicitly in `negotiated_capabilities`; `spoke-baseline` authorizes only baseline ops, so a baseline host serving knowledge adds `spoke-knowledge` and attaches this face. The responder supplies the admitted scope to every method. For lists, `scope_id` and `viewpoint` equal the admitted values. Requested `entry_ids` and `timeline_event_ids` are intersected with their admitted sets, and those intersections are passed to the store; an empty intersection returns no results. These id filters never widen admission and never refuse because an id lies outside the admitted set. Requested `entry_types` must be a subset of the admitted set. For scalar constraints (`source_id`, `timeline_scale`, `fork_id`), when the admitted scope declares one, a request that omits it uses the admitted value and a request that names a different value refuses `NOT_AUTHORIZED` before the store; when the admitted scope omits it, the request's value is used as a wildcard-narrowing filter without refusal.

### FindingPort — checker output persistence

```ts
putFindings(findings: Finding[]): Promise<SpokeResult<Finding[]>>;
```

Findings are checker output, persisted through this port after `orchestrateCheck` runs your checker callback.

### RuleQueryPort — rule resolution

```ts
listRules(ruleRefs: string[]): Promise<SpokeResult<Rule[]>>;
```

Resolves `check` rule references. Embedded `rules[]` in the request override by `rule_id`; unresolved refs reject the check.

### HostManifestPort — collaboration metadata

```ts
getHostCapabilityManifest(): Promise<SpokeResult<HostCapabilityManifest>>;
listPeerHostCapabilityManifests(): Promise<SpokeResult<HostCapabilityManifest[]>>;
```

The self manifest and product-known peer manifests. This port is baseline-required — it is the in-process collaboration surface (host roles, capability flags, owned namespaces).

### ComputablePort — optional `l2-computable`

```ts
project(request: ProjectRequest): Promise<SpokeResult<ProjectResponse>>;
compute(request: ComputeRequest): Promise<SpokeResult<ComputeResponse>>;
```

Session-scoped computable I/O. `orchestrateProject` / `orchestrateCompute` validate the request, then delegate to these methods; absent methods surface `CAPABILITY_PORT_MISSING` at dynamic boundaries.

### ForkTimelineQueryPort — optional `l5-fork`

```ts
listForkTimelineEvents(
  scope: Scope & { fork_id: ForkId },
): Promise<SpokeResult<TimelineEvent[]>>;
```

Fork-scoped timeline reads. One object may satisfy both `ScopeQueryPort` and this port.

### ExtractionPort — optional `ke-extraction`

```ts
loadExtractionInput(request: ExtractRequest): Promise<SpokeResult<OpaqueJson>>;
```

Host-local source loading for the optional `extract` op: the port reads the referenced material and returns one in-process opaque value that stays local to the host. `ExtractionPort` is a standalone optional family, passed directly to `orchestrateExtract` together with your own async extractor callback. At a dynamic boundary, a missing port surfaces `CAPABILITY_PORT_MISSING` with `details.capability = "ke-extraction"`.

### MemoryPort — optional `spoke-memory`

```ts
describe(principal: Principal, request: MemoryDescribeRequest): Promise<SpokeResult<MemoryDescribeResponse>>;
createSpace(principal: Principal, request: MemorySpacesCreateRequest): Promise<SpokeResult<MemorySpacesCreateResponse>>;
capture(principal: Principal, request: MemoryCaptureRequest): Promise<SpokeResult<MemoryCaptureResponse>>;
// … 34 typed methods, one per memory.* op
```

`MemoryPort` is the standalone optional boundary for per-subject memory: 34 typed methods (26 core, 3 reflection, 5 transfer), each carrying the authenticated `Principal` your admission context established. `createSpace` is the space-creation path: one transaction writes the space row, its bindings and the creator's default grant row, and a repeat create answers `created: false` without changing the space. `ensureSubject` stays the subject-level get-or-create. It stands alongside the baseline port families the way `ExtractionPort` does — an optional interface beside the adapter aliases. When you serve memory, implement `MemoryPort` and expose the `MemoryPorts` probe (`asMemory()` / `MemoryPorts::as_memory()`); otherwise leave the probe unimplemented and dynamic boundaries read its absence directly.

Provider duties stay in your adapter's transaction layer: grant coverage and non-amplification, `revision` compare-and-set, durable idempotency keyed on `(space_id, principal, op, idempotency_key)`, receipts and dedup tombstones, space freeze and subject/context fencing, and atomic candidate review. The library supplies the deterministic helpers — request validators (`validateMemory*`), grant coverage (`grantCovers`), the freeze allowlist (`isFreezeAllowlisted`), and JCS/SHA-256 digests (`jcsSha256Hex`). Serving the family over connect means exposing the connect-owned `RemoteMemoryService`. RemoteAdapter consumers proxy memory ops through that service; the Rust `spoke-connect` crate also ships `MemoryPortService`, which adapts a `MemoryPort` to it with the same admission context.

Declaring `spoke-memory-reflection` or `spoke-memory-transfer` requires `spoke-memory`; a host that declares only `spoke-memory` answers the reflection and transfer ops with `capability_missing` before any handler runs. See the [Memory reference](/reference/memory) for the op table and the [family spec](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/memory/spoke-memory.md) for per-op grants, fields, and errors.

### HistoryPort — optional `spoke-history`

```ts
getHistorySnapshot(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  revision: number,
): Promise<SpokeResult<RevisionSnapshot>>;
pruneHistory(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  keep: number,
): Promise<SpokeResult<HistoryPruneResult>>;
listHistoryRevisions(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  limit: number,
  cursor?: string,
): Promise<SpokeResult<HistoryRevisionList>>;
diffHistoryRevisions(
  principal: Principal,
  scope: Scope,
  entityKind: string,
  entityId: string,
  fromRevision: number,
  toRevision: number,
): Promise<SpokeResult<HistoryRevisionDiff>>;
```

`HistoryPort` is the standalone `spoke-history` boundary for revision replay and explicit pruning. The provider owns checkpoints, reconstruction, and the refusals: `HISTORY_ENTITY_UNSUPPORTED` for a kind it does not serve, `HISTORY_TRUNCATED` below the retained floor, and `HISTORY_NOT_RETAINED` above it when the revision cannot be reconstructed. `principal` is the authenticated admission context and `scope` is required; over connect the serving face resolves both before the port runs, and the idempotency key stays a connect-layer concern. Expose the `HistoryPorts` probe (`asHistory()` / `as_history()`); connect serving adapts the port through `HistoryPortService`.

### AdoptionPort — optional `spoke-knowledge-adoption`

```ts
adoptKnowledgeEntry(
  principal: Principal,
  scope: Scope,
  request: KnowledgeAdoptRequest,
): Promise<SpokeResult<KnowledgeAdoptResponse>>;
```

`AdoptionPort` adopts a shared `KnowledgeEntry` into a destination scope and writes the resolved `adoption_anchor`. The provider owns source visibility (one generic `NOT_FOUND` for a missing, out-of-scope, or owner-private source), retirement-chain resolution, the copy rules, create-only OCC, anchor repeat rules, and the destination write's atomicity. Declaring `spoke-knowledge-adoption` also declares `spoke-knowledge`; connect dispatch requires both. Expose the `AdoptionPorts` probe (`asAdoption()` / `as_adoption()`); connect serving adapts the port through `AdoptionPortService`.

### KnowledgeViewPort — optional `spoke-knowledge-view`

```ts
getKnowledgeViewSectionCatalog(
  entryId: string,
  revision: number,
): Promise<SpokeResult<KnowledgeViewSectionCatalog>>;
```

The provider-owned section catalog behind L0 cards and L1 outlines. One call is keyed by exactly one pinned `(entry_id, revision)`; the provider owns section identities, labels, text, byte ranges, digests, deterministic outline order, and any document parsing. The library reads the catalog only after the entry has been authorized, disclosed, and scope-filtered. Expose the `KnowledgeViewPorts` probe (`asKnowledgeView()` / `as_knowledge_view()`).

### KnowledgeHydrationPort — optional `spoke-knowledge-view` pinned hydration

```ts
readKnowledgeHydrationSpan(
  principal: Principal,
  scope: Scope,
  handle: HydrationHandle,
): Promise<SpokeResult<KnowledgeHydrateSpan | undefined>>;
```

The L2 delivery boundary for `knowledge.hydrate`. The provider atomically re-authorizes the whole handle against current disclosure, the admitted principal, and the scope inside the call, then reads the pinned span or returns `undefined` without reading bytes. The library calls the port exactly once per valid handle, in request order; authorization happens inside that provider call. Expose the `KnowledgeHydrationPorts` probe (`asKnowledgeHydration()` / `as_knowledge_hydration()`).

### Orchestrator or direct port?

The `orchestrate*` entrypoints cover the baseline families, `l2-computable`, `l5-fork`, and `ke-extraction`. The remaining optional families use the call paths below:

- `HistoryPort`, `AdoptionPort`, and `MemoryPort` are typed provider ports. Call their methods from your service layer; connect serving exposes them through `RemoteMemoryService` and adapts them with `HistoryPortService` / `AdoptionPortService`.
- Pinned hydration is the pure `hydrateKnowledge(ports, principal, scope, request)` walk over `KnowledgeHydrationPort`.
- `KnowledgeViewPort` is read by `orchestrateAssemble` and the fork assemble path when the request carries a `knowledge_view`; the scoped get/list reads project the same catalog through their connect service face.

See the [Knowledge view reference](/reference/knowledge-view) for the layer, handle, and refusal contract.

## 3. Keep the adapter I/O-bound

The operations library is pure relative to host I/O: storage access, LLM calls, ranking, retrieval, and transport binding are supplied by your product through these injected ports. The adapter implements the ports; the library runs the gates. The reference `ToyWorldAdapter` in [`fixtures/toy-world/`](https://github.com/42ch-dev/spoke/tree/main/fixtures/toy-world) demonstrates the pattern — see [Walk the ToyWorld reference adapter](/how-to/walk-toy-world) for the walkthrough.

## 4. Integrator notes

- **Transaction boundaries are adapter-owned.** Multi-entry upsert and other multi-write sequences span several `put*` calls; your adapter decides where the atomic boundary lies.
- **Active-uniqueness helpers take caller-supplied peer sets.** Orchestration supplies batch-local peers; pass a store-wide snapshot when uniqueness must span the whole store.
- **Missing optional ports surface `CAPABILITY_PORT_MISSING`** when an orchestrator needs them at a dynamic boundary. `HostManifestPort` is baseline-required and never gated behind that code.

## Next steps

- [Orchestrate operations](/how-to/orchestrate-ops) — the `orchestrate*` calls your adapter enables.
- [Walk the ToyWorld reference adapter](/how-to/walk-toy-world) — a complete `FullAdapter` in TypeScript and Rust, with a conformance harness.
- [Data model reference](/reference/data-model) — the wire objects your ports persist.
- [Ops wire reference](/reference/ops) — request/response envelope shapes.
- [Memory reference](/reference/memory) — the optional `spoke-memory` family, its op table, and provider guidance.
- [Knowledge view reference](/reference/knowledge-view) — L0 cards, L1 outlines, and pinned L2 hydration.
