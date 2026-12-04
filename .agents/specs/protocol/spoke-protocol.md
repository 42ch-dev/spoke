# SPOKE Protocol (umbrella)

> **Status:** Normative (v0.1)  
> **Document class:** Master  
> **Owns:** Cross-cutting protocol framing for data + ops layers

## Scope

Cross-cutting framing for the SPOKE wire dialect: the three columns (data wire, ops wire, hand-written
operations library), the committed schema inventory, the `extensions` contract, the schema URI convention, the
language-package and codegen layout, the repository layout, and the umbrella v0.1 acceptance bar.

It does not define per-object field tables (see `spoke-data-model.md`), per-op request/response payloads (see
`spoke-ops.md`), helper or port behavior (see `spoke-operations.md`), or the L0–L8 layer model (see
`spoke-protocol-layers.md`).

## Current state

### Problem & user value

Story-AI products each invent local shapes for knowledge units, checker I/O, and context assembly. SPOKE provides a **shared wire dialect** so products can exchange KnowledgeEntry data and ops on a common protocol surface.

**v0.1 delivers:** schema SSOT, generated language packages, a hand-written operations library (pure helpers plus adapter ports/orchestration), and normative docs. Protocol conformance JSON and the AJV/Vitest harness live under `fixtures/toy-world/` (`@42ch/spoke-fixture-toy-world`).

### Three columns (Thrust A)

SPOKE Thrust A spans **data wire**, **ops wire**, and a **hand-written operations behavior library**.

| Column | Responsibility | Normative doc | Artifact home |
|--------|----------------|---------------|---------------|
| **1. Data** | Committed data-object families: KnowledgeEntry, Relation, SourceAnchor, Finding, AssemblePacket, **HostCapabilityManifest**, **Rule**, **TimelineEvent**, **MindState**, ToolDescriptor, plus the closed **cognition** family under `spoke-cognition`; optional `spoke-memory` adds thirteen memory models under the same authoring rules; optional `spoke-history` adds `RevisionSnapshot`, `spoke-knowledge-adoption` adds `AdoptionAnchor`, and `spoke-judgment` adds the `Judgment` envelope | [`spoke-data-model.md`](spoke-data-model.md), [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md), [`spoke-memory.md`](../memory/spoke-memory.md), [`spoke-history.md`](spoke-history.md), [`spoke-judgment.md`](spoke-judgment.md), [`spoke-knowledge-adoption.md`](spoke-knowledge-adoption.md) | `schemas/data/`, `schemas/common/` |
| **2. Ops wire** | Five baseline operations (10 request/response schemas): upsert, extract→promote, relate, check, assemble; optional `project` / `compute` under `l2-computable` (+4 schemas), optional `extract` under `ke-extraction` (+2 schemas), the optional `spoke-memory` family's 34 operations (+68 schemas), `spoke-history` `history.revisions.get` / `history.revisions.list` / `history.revisions.diff` / `history.revisions.prune` (+8 schemas), and `spoke-knowledge-adoption` `knowledge.adopt` (+2 schemas) | [`spoke-ops.md`](spoke-ops.md), [`spoke-memory.md`](../memory/spoke-memory.md), [`spoke-history.md`](spoke-history.md), [`spoke-knowledge-adoption.md`](spoke-knowledge-adoption.md) | `schemas/ops/` |
| **3. Ops library** | Pure lifecycle invariants and injected adapter orchestration that JSON Schema cannot express | [`spoke-operations.md`](spoke-operations.md) | `packages/spoke-operations/` (`@42ch/spoke-operations`); `crates/spoke-operations/` (`spoke-operations`) |

**Invariant:** generated `@42ch/spoke-schemas` / `spoke-schemas` types are wire truth; `@42ch/spoke-operations` / `spoke-operations` are hand-written behavior on those types, including capability-sliced adapter ports and injection orchestration. TypeScript package is behavioral SSOT; Rust crate is a port at lockstep SemVer. Adapter interfaces are defined in [`spoke-operations.md` §Adapter Interfaces](spoke-operations.md#adapter-interfaces-normative); per-operation orchestration sequences in [`§Injection Orchestration`](spoke-operations.md#injection-orchestration-normative).

**Connect family (opt-in `spoke-connect`):** cross-process interaction envelopes — hello (signed manifest exchange), session, invoke request/response, auth challenge/response — live in `schemas/connect/` under the optional `spoke-connect` capability flag. Connect reuses `HostCapabilityManifest` (hello embeds it by `$ref`) and `error-envelope` (invoke failures), wraps existing ops envelopes as opaque JSON, and keeps peer identity opaque (`peer_id`). Normative interaction semantics: [`spoke-connect.md`](../connect/spoke-connect.md).

**Protocol layers (Rule + TimelineEvent + HostCapabilityManifest + ToolDescriptor):** `Rule` (L6) and `TimelineEvent` (L5) in `schemas/data/`; `HostCapabilityManifest` for in-process host collaboration (baseline `HostManifestPort`); `ToolDescriptor` for self-describing tool ABIs on the manifest; field tables in [`spoke-data-model.md`](spoke-data-model.md). Shared `Scope`, `TimelineScale`, and `ForkId` in `common.schema.json`; `check-request` / `assemble-request` `$ref` shared `Scope`; all ops responses use `oneOf` success | `{ error: ErrorEnvelope }`, except `knowledge.hydrate`, whose success payload is a bare closed `{spans}` object and whose failures travel as the shared error envelope or `SpokeResult` reject rather than a branch inside the response schema — see [`spoke-ops.md`](spoke-ops.md). **136** hand-authored schema files (126 common/data/ops + 4 narrative models + 6 opt-in connect envelopes).

**Narrative Pack discovery:** `HostCapabilityManifest` carries an optional `module_packs` member — keys limited to the three Pack ids `participant`, `dyadic`, `shared`, each key optional and each value an array of exact integers in `[0, 2^53-1]` naming served `pack_version` versions compared by exact integer equality; an omitted member, an omitted Pack key or an explicit empty array opts the Pack out and preserves its containers without a version refusal, while a Pack declared with a non-empty list refuses a recognized container whose stored version passes the schema-version gate but is unlisted with `unsupported_pack_version` — a stored version outside that gate never raises it and follows [`domain-profile-narrative-pack-validation.md`](../domain-profiles/domain-profile-narrative-pack-validation.md): `invalid_pack_version`, or preservation on an opted-out host; manifest `extensions` MUST NOT restate it. A multi-peer router composes the member as a per-Pack, per-integer-version union over connected peers' cached authenticated manifests (a discovery summary, never a routing input), and, for a `port.knowledge.put` request with a non-empty derived requirement — recognized Pack containers whose stored `pack_version` passes the schema-version gate —, routes only to peers whose cached manifest lists every requested `(Pack, version)`: a terminal filter with no retry, failing with the existing `no_capable_peer` reject. An empty requirement leaves selection as the baseline router's. A receiver whose closed manifest schema does not define `module_packs` rejects a hello carrying the member; that reject is enforced by the Rust decoder (`deny_unknown_fields`) and by schema validation only, while the baseline TypeScript hello path accepts and caches instead (see the ADR). Member shape: [`spoke-data-model.md`](spoke-data-model.md) §Module packs; composition and routing: [`spoke-remote-adapter.md`](../adapters/spoke-remote-adapter.md); decision: [`2026-12-02-module-packs-manifest-discovery.md`](../../adr/implemented/architecture/2026-12-02-module-packs-manifest-discovery.md).

### Nine-layer model (L0–L8)

Normative chapter: [`spoke-protocol-layers.md`](spoke-protocol-layers.md). Integrators declare **baseline** (`spoke-baseline`) vs optional **`l2-computable`** / **`l5-fork`** / **`spoke-cognition`** / **`ke-ownership`** / **`ke-extraction`** / **`spoke-knowledge`** / **`spoke-connect`** / **`spoke-memory`** capability flags. **`l2-computable`** covers optional `body.state` / `body.computable`, `TimelineEvent.computable_logs`, and optional `project` / `compute` ops (Session lifecycle via op `session_id` — no durable Session wire object). **`l5-fork`** covers optional `TimelineEvent.fork_id` / `parent_fork_id` and optional `Scope.fork_id` filter (`ForkId` in `common.schema.json`). **`spoke-cognition`** covers closed attributable Belief, epistemic and actual-Perception records with mandatory `q`, separate WorldFact records, holder `modules.cognition`, observation access, Scope selection/projection, derivative MindState and recorded-at-time Memory content — see [`2026-11-07-spoke-cognition-family.md`](../../adr/implemented/architecture/2026-11-07-spoke-cognition-family.md), [`spoke-cognition-data-contract.md`](../cognition/spoke-cognition-data-contract.md) and [`spoke-cognition-consumer-contract.md`](../cognition/spoke-cognition-consumer-contract.md). **`ke-ownership`** covers optional `KnowledgeEntry.owner` / `KnowledgeEntry.disclosure` governance fields and the shared `Scope.viewpoint` reader selector — optional properties on existing objects, so the flag adds no schema file, port, or required field and leaves baseline claims unchanged; core disclosure boundaries, rejected alternatives, and helper signatures: [`2026-09-17-ke-ownership-disclosure.md`](../../adr/implemented/feature/2026-09-17-ke-ownership-disclosure.md). **`ke-extraction`** covers the optional `extract` op plus its standalone `ExtractionPort` and injected asynchronous extractor — referenced content in, provisional candidates out, using the existing `input-source` host role; `promote` stays baseline — see [`2026-09-17-ke-extraction.md`](../../adr/implemented/feature/2026-09-17-ke-extraction.md). L5 Timeline projection tiers use wire vocabulary **`brief` / `narrative` / `moment`** via optional `timeline_scale` — distinct from L8 **`AssemblePacket`** context assembly (see layers spec §L5 rule 4: L5 `moment` tier ≠ L8 `assemble` op). **`spoke-knowledge`** covers the three connect knowledge port ops (`port.knowledge.get`, `port.knowledge.put`, `port.scope.list_knowledge_entries`) served through a standalone `ScopedKnowledgePort` with per-peer scope admission; it must appear explicitly in `negotiated_capabilities`, and `spoke-baseline` authorizes only baseline ops — see [`spoke-connect.md`](../connect/spoke-connect.md) §Op dispatch gate. **`spoke-connect`** covers the opt-in interaction envelopes in `schemas/connect/` — see [`spoke-connect.md`](../connect/spoke-connect.md). **`spoke-memory`** (with optional sub-flags **`spoke-memory-reflection`** / **`spoke-memory-transfer`**) covers the per-subject memory family — 34 `memory.*` ops across the three flags (26 core + 3 reflection + 5 transfer), thirteen memory data models, and a standalone `MemoryPort`; it adds no field to any baseline object, no baseline port, and no core op — see [`spoke-memory.md`](../memory/spoke-memory.md).

**Schema file count:**

| Inventory | Count | Breakdown |
|-----------|-------|-----------|
| **Committed `*.schema.json` files** | **136** | 2 common + 28 data (9 baseline + 1 `cognition` + 1 optional `spoke-cognition` `mind-state` + 13 optional `spoke-memory` models + 1 `spoke-history` `revision-snapshot` + 1 `spoke-knowledge-adoption` `adoption-anchor` + 1 `spoke-judgment` `judgment` + 1 optional `spoke-knowledge-view` `knowledge-view`) + 4 narrative models (`SlotItem`, `NarrativeParticipantPack`, `NarrativeDyadicPack`, `NarrativeSharedPack`) + 96 ops (10 baseline + 4 optional `l2-computable` `project` / `compute` + 2 optional `ke-extraction` `extract` + 68 optional `spoke-memory` files (34 pairs) + 8 `spoke-history` files (four pairs) + 2 `spoke-knowledge-adoption` `knowledge.adopt` files (one pair) + 2 optional `spoke-knowledge-view` `knowledge.hydrate` files (one pair)) + 6 connect (opt-in `spoke-connect`) |

Protocol wire inventory is **136** files. `schemas/README.md`, `EXPECTED_SCHEMA_COUNT`, and generated output must match in the same commit as schema changes.

Shared defs in `common.schema.json` include `Scope`, `TimelineScale`, `ForkId`, `OpaqueJson`, `ComputableFieldMap`, `ComputableLogEntry`, and `BodyAttribute`. All ops responses use `oneOf` success branch or `{ "error": ErrorEnvelope }`, except `knowledge.hydrate`, whose success schema is the bare closed `{spans}` object and whose failures are carried by the shared error envelope instead of a `oneOf` branch. Baseline integrators use **21** schema files (2 common + 9 data + 10 baseline ops); optional `l2-computable` adds four ops schemas, the optional `ke-extraction` capability adds two ops schemas (`extract` request + response), the opt-in `spoke-connect` family adds six connect envelopes, `spoke-cognition` adds `cognition.schema.json` and `mind-state.schema.json`, the optional `spoke-memory` family adds thirteen memory models plus 34 request/response pairs, `spoke-history` adds `revision-snapshot` plus four op pairs (`get`, `list`, `diff`, and `prune`), `spoke-knowledge-adoption` adds `adoption-anchor` plus the `knowledge.adopt` pair, `spoke-judgment` adds `judgment`, `spoke-knowledge-view` adds `knowledge-view` plus the `knowledge.hydrate` request/response pair, plus the four narrative models (`SlotItem` `narrative-slot-item` and the `narrative-participant-pack`, `narrative-dyadic-pack`, `narrative-shared-pack` Packs), for **136** total.

Update [`schemas/README.md`](../../../schemas/README.md) checklist in the same commit as schema changes.

### Extensions

Every durable data object MUST include:

```json
"extensions": { "<namespace>": { } }
```

| Rule | Requirement |
|------|-------------|
| Namespace keys | Product-chosen ids matching `^[a-z][a-z0-9_-]*$` |
| Values | Opaque JSON objects |
| Round-trip | Adapters MUST preserve unknown namespaces and unknown keys inside a namespace |
| Core fields | Protocol objects use `additionalProperties: false`; extensions are the sole product-specific bag |

### Schema URI convention

Committed schemas use `https://spoke42.invalid` in `$id` / `$ref` (RFC 6761 reserved; production domain TBD). Do not embed unresolved template placeholders inside JSON `$id` strings.

### Language packages

| Language | Package | Generator | Output path |
|----------|---------|-----------|-------------|
| TypeScript | `@42ch/spoke-schemas` | `json-schema-to-typescript` | `packages/spoke-schemas/src/generated/` |
| Rust | `spoke-schemas` | `typify` | `crates/spoke-schemas/src/generated/` |
| TypeScript (hand-written) | `@42ch/spoke-operations` | — (not codegen) | `packages/spoke-operations/src/` |
| Rust (hand-written) | `spoke-operations` | — (not codegen) | `crates/spoke-operations/src/` |
| Rust (hand-written) | `spoke-fixture-memory-engine` | — (not codegen) | `fixtures/memory-engine/rust/src/` — optional memory reference engine (algorithm policy only; unpublished fixture) |

`schemas/` is the only hand-authored wire truth. Generated output is committed; drift fails `verify-codegen`.

#### Codegen layout (v0.1)

```text
spoke/
├── package.json                 # scripts: codegen, verify-codegen
├── pnpm-workspace.yaml          # packages: ["packages/*", "tooling/*", "fixtures/*"]
├── Cargo.toml                   # workspace; members include crates/* and fixtures/toy-world/rust (private)
├── schemas/                     # SSOT (hand-authored)
├── tooling/codegen/             # orchestrates jstt + typify (private package)
├── packages/spoke-schemas/       # @42ch/spoke-schemas (npm; stable-tag releases)
│   ├── package.json
│   ├── tsconfig.json
│   └── src/
│       ├── index.ts             # flat re-exports
│       └── generated/           # COMMITTED; mirrors schemas/ tree
│           ├── common/
│           ├── data/
│           ├── ops/
│           └── connect/
└── crates/spoke-schemas/
    ├── Cargo.toml
    └── src/
        ├── lib.rs               # pub mod generated; flat re-exports
        └── generated/           # COMMITTED; mirrors schemas/ tree
            ├── mod.rs
            ├── common/
            ├── data/
            ├── ops/
            └── connect/
└── crates/spoke-operations/
    ├── Cargo.toml
    └── src/
        ├── lib.rs               # flat re-exports; hand-written pure helpers
        └── *.rs                 # family modules (result, extensions, finding, memory, …)
└── fixtures/memory-engine/
    └── rust/                    # spoke-fixture-memory-engine crate (publish = false)
        ├── Cargo.toml
        └── src/                 # optional memory reference engine (pure algorithm policy)
            ├── lib.rs           # MemoryEngine façade + ENGINE_POLICY_VERSION
            └── {classify,recall,reflect,transfer}.rs
└── fixtures/toy-world/
    ├── src/adapter/             # TS ToyWorldAdapter (private; not published)
    ├── rust/                    # spoke-fixture-toy-world crate (publish = false)
    └── tests/                   # AJV/Vitest conformance + adapter orchestration tests
```

**Codegen rules:**

| Rule | Detail |
|------|--------|
| Trigger | `pnpm run codegen` from repo root |
| Verify | `pnpm run verify-codegen` → non-zero if generated tree differs from `schemas/` |
| Commit policy | Schema change + regenerated output in the **same commit** |
| Edit policy | Never hand-edit `*/generated/**` |
| Module mirror | Generated folder names mirror `schemas/{common,data,ops,connect}` |
| Public API | Both packages re-export all leaf types from `index.ts` / `lib.rs` |
| Schema inventory | **136** `*.schema.json` files under `schemas/`; `EXPECTED_SCHEMA_COUNT` in `tooling/codegen/assert-schema-count.mjs` and rust-gen must match |
| Opaque JSON fields | Wire shape: `#/definitions/OpaqueJson` (empty schema `{}`) with `$ref` from consuming properties (e.g. `ComputableLogChange.previous` / `.next`). Generators MUST emit any-JSON types (`unknown` / `OpaqueJson` in TS; `serde_json::Value` in Rust) — not object-index maps |
| Duplicate generated types | typify and jstt may emit duplicate nominal types across `common/` and `data/` modules after `$ref` dereference. Integrators import canonical types from `generated/common` (TS barrel or `spoke_schemas::generated::common` / crate root re-exports). Duplicates are generator output, not separate wire shapes |
| Release script tests | `pnpm run test:release` exercises `tooling/release/` assert/bump scripts (pure fixtures; no registry I/O). CI runs it in the `typescript` job |

Detail: [`schemas/README.md`](../../../schemas/README.md).

### Repository layout (v0.1)

| Path | v0.1 expectation |
|------|------------------|
| `.agents/specs/` | Normative protocol docs (this file + data + ops + operations detail) |
| `schemas/` | JSON Schema SSOT |
| `tooling/codegen/` | Codegen runner (not published) |
| `packages/spoke-schemas/` | Generated TypeScript |
| `packages/spoke-operations/` | Hand-written TypeScript operations library — pure helpers plus injected adapter ports/orchestration |
| `packages/spoke-connect-ts/` | TypeScript connect client — published as `@42ch/spoke-connect` |
| `crates/spoke-schemas/` | Generated Rust wire types |
| `crates/spoke-operations/` | Hand-written Rust operations library — behavioral port of TS helpers plus injected adapter traits/orchestration |
| `fixtures/memory-engine/rust/` | Optional memory reference engine — pure algorithm policy for the `spoke-memory` family (no storage, I/O, or enforcement); fixture crate `spoke-fixture-memory-engine`, `publish = false` |
| `crates/spoke-connect/` | Rust connect reference — session core, libp2p transport, uniffi binding surface (`bindings/`); published as `spoke-connect` |
| `fixtures/toy-world/` | Protocol conformance JSON + AJV/Vitest harness (`tests/`; `@42ch/spoke-fixture-toy-world`) + reference `ToyWorldAdapter` (TS: `src/adapter/`; Rust: `rust/` crate `spoke-fixture-toy-world`, `publish = false`) |

### v0.1 acceptance (umbrella)

Current wire bar: nine baseline data objects (including `HostCapabilityManifest`, `Rule`, `TimelineEvent`, `ToolDescriptor`) plus the optional `spoke-cognition` family — one conditional family on actually served surfaces adding `cognition.schema.json` and `MindState` (`mind-state.schema.json`) — five baseline ops plus optional `project` / `compute` under `l2-computable`, optional `extract` under `ke-extraction`, six opt-in connect envelopes (`spoke-connect`), the optional `spoke-memory` family (thirteen models + 34 ops under `spoke-memory` / `spoke-memory-reflection` / `spoke-memory-transfer`), optional `spoke-history` (`revision-snapshot` + `history.revisions.get` / `history.revisions.list` / `history.revisions.diff` / `history.revisions.prune`), optional `spoke-knowledge-adoption` (`adoption-anchor` + `knowledge.adopt`), optional `spoke-judgment` (`judgment`), optional `spoke-knowledge-view` (`knowledge-view` plus the `knowledge.hydrate` request/response pair), and the narrative `SlotItem` model (`narrative-slot-item`) plus the three Pack models (`narrative-participant-pack`, `narrative-dyadic-pack`, `narrative-shared-pack`), **136** schema files; normative vocabulary locks `KnowledgeEntry` / `TimelineEvent` in this tree and [`CONCEPTS.md`](../../../CONCEPTS.md). Baseline adapters implement `HostManifestPort` per [`spoke-operations.md`](spoke-operations.md).

**CI + inventory (required):**

1. Spec trio (`spoke-protocol`, `spoke-data-model`, `spoke-ops`) aligned with `schemas/` tree for baseline data objects + five ops
2. **CI green on PR** — [`.github/workflows/ci.yml`](../../../.github/workflows/ci.yml) runs on `pull_request` and on pushes to `main` / `iteration/**`; all four jobs must pass:
   - `verify-codegen` — `pnpm run test:codegen` (schema-count and opaque-JSON asserts plus the deep-ref hoist test)
   - `typescript` — `pnpm run ci:typescript` (full TypeScript cold-clone gate, including the demo typechecks and `test:demo`)
   - `rust` — `cargo check -p spoke-schemas`; `cargo check -p spoke-connect-capi`; `cargo test -p spoke-operations`; `cargo test -p spoke-fixture-toy-world` (private fixture crate; not published); `cargo test -p spoke-connect`; the `ffi,remote-adapter` build + test suite
   - `verify-version` — `pnpm run verify:version` (lockstep SemVer across manifests and README badges; see [`spoke-version-release.md`](spoke-version-release.md))
3. Same checks pass locally (`pnpm run verify-codegen`, package typecheck/build, `cargo check -p spoke-schemas`, `cargo test -p spoke-operations`, `cargo test -p spoke-fixture-toy-world`, `pnpm run verify:version`)
4. Extensions contract enforced in data schemas
5. Protocol conformance fixtures and reference Adapter examples at `fixtures/toy-world/` (`@42ch/spoke-fixture-toy-world` harness under `tests/`)

**Current data inventory (normative):**

| Object | Schema |
|--------|--------|
| KnowledgeEntry, Relation, SourceAnchor, Finding, AssemblePacket | `schemas/data/*.schema.json` |
| HostCapabilityManifest | `schemas/data/host-capability-manifest.schema.json` — see [`spoke-data-model.md`](spoke-data-model.md) §HostCapabilityManifest |
| Rule | `schemas/data/rule.schema.json` — see [`spoke-data-model.md`](spoke-data-model.md) |
| TimelineEvent | `schemas/data/timeline-event.schema.json` — see [`spoke-data-model.md`](spoke-data-model.md) |
| ToolDescriptor | `schemas/data/tool-descriptor.schema.json` — see [`spoke-data-model.md`](spoke-data-model.md) §Tools |

### Non-goals (v0.1)

| Out of scope | Rationale |
|--------------|-----------|
| Product ↔ SPOKE binding packages in this repo | Reference `ToyWorldAdapter` in `fixtures/toy-world/`; consumer-repo product bindings when scheduled |
| Required WASM / compute engines in protocol | Optional `l2-computable` shapes I/O only — engines are product-owned |
| Fork merge / rebase engines and world-history stores | Product-owned — protocol documents interchange fields only (`fork_id`, `parent_fork_id`, `Scope.fork_id`) |
| Shared runtime, daemon, or MCP server | Protocol repo only |
| Ad-hoc or unversioned registry publish | Registry publish happens only from stable tags via the top-level `release.yml` (Trusted Publishing); fixture and codegen packages remain private |

### Roadmap pointer

| Phase | Deliverable |
|-------|-------------|
| **v0.1 (delivered)** | Data + ops **wire** SSOT, `@42ch/spoke-schemas` / `spoke-schemas`, codegen packages, CI verify gate |
| **Operations library first slice** | Hand-written `@42ch/spoke-operations` (column 3) + integrator README EN/CN — see [`spoke-operations.md`](spoke-operations.md) |
| **Protocol layers + Rule/TimelineEvent** | Normative L0–L8 + capability levels; `Rule` + `TimelineEvent` field semantics; ops harden (Scope neutrality, Check≠Assemble, error-envelope R3) |
| **Operations library deepen + fixtures** | Deepen `@42ch/spoke-operations` helpers + `fixtures/toy-world/` conformance graph; AJV/Vitest harness at `fixtures/toy-world/tests/` (`@42ch/spoke-fixture-toy-world`) — **no adapters** |
| **Rust operations library** | Hand-written `spoke-operations` crate — behavioral port of TS package at lockstep SemVer — see [`spoke-operations.md`](spoke-operations.md) |
| **Adapter aliases (delivered)** | `*Adapter` composed-port aliases in `@42ch/spoke-operations` and `spoke-operations`; integrator path via operations packages + `fixtures/toy-world/` reference examples — see [`spoke-operations.md`](spoke-operations.md#adapter-aliases-normative) § Adapter aliases |
| **Host collaboration (normative)** | `HostCapabilityManifest` wire + baseline-required `HostManifestPort`; five host roles; namespace exclusivity — see [`spoke-data-model.md`](spoke-data-model.md) §HostCapabilityManifest |
| **Next** | `ToyWorldAdapter` multi-host manifest proof; then product adapter packages in consumer repos (product DTO ↔ SPOKE) |
| **North star** | Cross-product narrative **KnowledgeEntry** dialect for consistency-check and context-assembly I/O on a shared protocol surface |

### See also

| Doc | Topic |
|-----|-------|
| [`spoke-version-release.md`](spoke-version-release.md) | Lockstep SemVer, annotated tags, CI-gated GitHub Release and registry publish |
| [`spoke-protocol-layers.md`](spoke-protocol-layers.md) | Nine layers L0–L8, capability levels, Domain Profile, layer ↔ artifact map |
| [`spoke-data-model.md`](spoke-data-model.md) | Data objects, extensions, open vocabulary, Rule/TimelineEvent |
| [`spoke-ops.md`](spoke-ops.md) | Five ops, error envelope, Scope neutrality, `assemble` wire-only boundary |
| [`spoke-operations.md`](spoke-operations.md) | Operations behavior library — pure helpers; [adapter interfaces](spoke-operations.md#adapter-interfaces-normative); [injection orchestration](spoke-operations.md#injection-orchestration-normative) |
| [`spoke-connect.md`](../connect/spoke-connect.md) | Connect envelope family — session ordering, auth model, discovery boundary (opt-in `spoke-connect`) |
| [`spoke-memory.md`](../memory/spoke-memory.md) | `spoke-memory` family — capability flags, invariants `MEM-R001`–`MEM-R027`, 13 models, 34 ops, errors, transfer, ProfileDocument |
| [`2026-10-29-spoke-memory-family.md`](../../adr/implemented/feature/2026-10-29-spoke-memory-family.md) | Memory capability decision — optional family, single authority, receipt model, engine/provider split, conformance providers |
| [`domain-profile-narrative-structure.md`](../domain-profiles/domain-profile-narrative-structure.md) | Narrative-structure Domain Profile — Beat mapping, `precedes`, `structural_role` |
| [`domain-profile-lore-activation.md`](../domain-profiles/domain-profile-lore-activation.md) | Lore-activation Domain Profile — `modules.activation` (capability-flagged) |
| [`schemas/README.md`](../../../schemas/README.md) | Schema file checklist (136 files committed) |
| [`CONCEPTS.md`](../../../CONCEPTS.md) | KnowledgeEntry / TimelineEvent vocabulary; dual-concern rule |
| [`STRATEGY.md`](../../../STRATEGY.md) | Protocol-not-runtime positioning and v0.1 scope |

## Invariants

- `schemas/` is the only hand-authored wire truth. Generated `@42ch/spoke-schemas` / `spoke-schemas` types are wire truth; `@42ch/spoke-operations` / `spoke-operations` are hand-written behavior on those types.
- Generated output is committed. `pnpm run verify-codegen` MUST fail when the generated tree differs from `schemas/`, and a schema change plus its regenerated output MUST land in the **same commit**. Never hand-edit `*/generated/**`.
- `schemas/README.md`, `EXPECTED_SCHEMA_COUNT` and the generated output MUST match in the same commit as a schema change; the committed inventory is **136** `*.schema.json` files.
- Every durable data object MUST include `extensions`. Namespace keys match `^[a-z][a-z0-9_-]*$`, values are opaque JSON objects, and adapters MUST preserve unknown namespaces and unknown keys inside a namespace on round-trip. Protocol objects use `additionalProperties: false`; `extensions` is the sole product-specific bag.
- Committed schemas use `https://spoke42.invalid` in `$id` / `$ref` (RFC 6761 reserved) — unresolved template placeholders MUST NOT appear inside a JSON `$id`.
- Baseline compliance consists of the baseline objects, the five baseline ops, `HostCapabilityManifest` plus `HostManifestPort`, and the `error-envelope` failure branch; every optional flag (`l2-computable`, `l5-fork`, `spoke-cognition`, `ke-ownership`, `ke-extraction`, `spoke-connect`, `spoke-memory`, `narrative-modules`) is opt-in and MUST NOT be required for a baseline claim.
- A manifest without `module_packs` MUST pass structural schema validation unchanged and MUST stay byte-identical through hello signing and canonicalization; the absent member does not exempt the manifest from the no-duplication helper, which rejects a Pack-declaration-shaped `extensions.<ns>.<key>` value with `duplicate_module_packs`. A stored `pack_version` MUST match a manifest version only by exact integer equality. An omitted member, an omitted Pack key or an explicit empty array MUST preserve the Pack's container without a version refusal. `unsupported_pack_version` MUST be returned only for a recognized container of a Pack declared with a non-empty list whose stored `pack_version` passes the schema-version gate but is not listed; a stored `pack_version` outside that gate MUST NOT raise it and follows the Pack-validation profile: `invalid_pack_version` on a declaring host, or preservation on an opted-out host.
- All four CI jobs (`verify-codegen`, `typescript`, `rust`, `verify-version`) MUST pass on a PR; the same checks MUST pass locally.
- Registry publish happens only from stable tags via the top-level `release.yml`; fixture and codegen packages stay private.

## Where it lives

| Path | Role |
|------|------|
| `schemas/` | JSON Schema SSOT (hand-authored); `README.md` holds the file checklist |
| `schemas/common/common.schema.json` | Shared defs: `Scope`, `TimelineScale`, `ForkId`, `OpaqueJson`, `ComputableFieldMap`, `ComputableLogEntry`, `BodyAttribute` |
| `tooling/codegen/` | Codegen runner; `assert-schema-count.mjs` carries `EXPECTED_SCHEMA_COUNT` |
| `packages/spoke-schemas/` | Generated TypeScript (`@42ch/spoke-schemas`) |
| `packages/spoke-operations/` | Hand-written TypeScript operations library (`@42ch/spoke-operations`) |
| `crates/spoke-schemas/` | Generated Rust wire types (`spoke-schemas`) |
| `crates/spoke-operations/` | Hand-written Rust operations library (`spoke-operations`) |
| `fixtures/toy-world/` | Protocol conformance JSON + AJV/Vitest harness + reference adapter |
| `schemas/README.md`, `CONCEPTS.md`, `STRATEGY.md`, `.github/workflows/ci.yml` | Inventory checklist, vocabulary locks, positioning, CI gate |

Commands: `pnpm run codegen`, `pnpm run verify-codegen`, `pnpm run test:release`, `pnpm run verify:version`.

## Change obligations

- Schema added, removed or renamed → update §Current state schema file count and inventory tables here, plus `schemas/README.md` and `EXPECTED_SCHEMA_COUNT`, in the **same commit** as the regenerated output.
- New capability flag → update the §Current state nine-layer capability list here and the capability tables in `spoke-protocol-layers.md`.
- Change to a language package path, generator or module mirror → update §Current state language packages and codegen layout in this page.
- Change to a committed repo path → update §Current state repository layout in this page.
- Change to the CI job set or local verification commands → update §Current state v0.1 acceptance (umbrella) in this page and `spoke-version-release.md`.
