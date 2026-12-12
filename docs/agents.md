---
title: For agents
---

# For agents

This page is the reading contract for code assistants and automated integrators. The rest of the site is written for human integrators; the facts here tell an agent where to read, which source wins, and which mistakes generated code usually makes.

## Ground truth

When sources disagree, use this order:

| Rank | Source | Why |
|------|--------|-----|
| 1 | `schemas/` | Hand-authored JSON Schema. Field names, required sets, patterns and closed objects are defined here |
| 2 | `.agents/specs/` | Normative protocol prose: layers, data model, ops, memory, connect, bindings |
| 3 | `/reference/*` | Field tables and envelopes derived from the schemas |
| 4 | `/how-to/*`, `/tutorials/*` | Procedures and code samples; they assume the reference facts |
| 5 | `/explanation/*` | Concepts and boundaries |
| 6 | `README.md` | Human entry point; not normative |

A docs page that contradicts `schemas/` is a docs bug. Do not generate code from the contradiction.

## Read order

1. `/reference/protocol` — schema inventory, capability flags, `extensions` and `modules` contract.
2. `/reference/data-model` — object fields. Read the object before writing a literal.
3. `/reference/ops` — request and response envelopes, `Scope`, `ErrorEnvelope`.
4. The capability reference you need: `/reference/memory`, `/reference/mind-state`, `/reference/connect`, `/reference/history`, `/reference/knowledge-adoption`, `/reference/judgment`, `/reference/knowledge-view`.
5. `/how-to/implement-adapter` and `/how-to/orchestrate-ops` — ports and `orchestrate*` sequences.
6. `/explanation/concepts` — layers and dual-concern pairs, when a name looks ambiguous.

## Task routing

| Task | Read first | Then |
|------|-----------|------|
| Persist KnowledgeEntry data | `/reference/data-model` | `/how-to/implement-adapter` |
| Call an op | `/reference/ops` | `/how-to/orchestrate-ops` |
| Add a capability flag | `/reference/protocol` | `/explanation/concepts` |
| Serve memory | `/reference/memory` | `/how-to/implement-adapter` |
| Replay or bound stored history | `/reference/history` | `/reference/connect` |
| Adopt a shared entry | `/reference/knowledge-adoption` | `/reference/data-model` |
| Validate a verdict payload | `/reference/judgment` | `/reference/ops` |
| Read a browsing card or an outline | `/reference/knowledge-view` | `/reference/data-model` |
| Serve or fetch pinned section text | `/reference/knowledge-view` | `/reference/connect` |
| Open a cross-process session | `/reference/connect` | `/how-to/connect-ts-client` |
| Proxy adapter ports over a transport | `/how-to/connect-remote-adapter` | `/reference/connect` |
| Call or expose a remote tool | `/reference/connect` | `/how-to/connect-remote-tools` |
| Bind from another language | `/how-to/connect-native-bindings` | `/how-to/remote-adapter-native-binding` |
| Pin versions | `/packages/quick-start` | `/release/versioning` |

## Capability flags

`spoke-baseline` is the only baseline claim. Every other flag is additive and declared explicitly.

| Flag | Adds |
|------|------|
| `l2-computable` | `body.state` / `body.computable`, `TimelineEvent.computable_logs`, `project` and `compute` |
| `l5-fork` | `fork_id` / `parent_fork_id` on TimelineEvent, `Scope.fork_id` |
| `spoke-cognition` | `modules.cognition`, `Scope.cognition`, `modules.observation`, derivative `MindState` |
| `narrative-modules` | the `modules` bag on KnowledgeEntry, AssemblePacket and TimelineEvent |
| `ke-extraction` | the `extract` op family and `ExtractionPort` |
| `ke-ownership` | `KnowledgeEntry.owner` / `disclosure`, `Scope.viewpoint` |
| `spoke-knowledge` | the three connect knowledge port ops behind a standalone `ScopedKnowledgePort` with per-peer scope admission |
| `spoke-connect` | the six connect envelopes |
| `spoke-memory` | 13 memory models and 34 `memory.*` ops; `spoke-memory-reflection` and `spoke-memory-transfer` are sub-flags |
| `spoke-knowledge-scoped` | the optional `scope` member on `port.knowledge.get` / `port.knowledge.put`; declare it on both peers before sending a declared scope |
| `spoke-assemble-exclusion` | exact `(entry_id, revision)` `exclude_injected` pairs on `assemble`, plus `revision` on every returned entry |
| `spoke-knowledge-view` | `knowledge_view: { layers }` on the scoped get/list reads and `assemble` (L0 card, L1 handle outline), plus `knowledge.hydrate` for L2 spans |
| `spoke-history` | the four `history.revisions.*` ops and the `HistoryPort` replay/prune contract |
| `spoke-knowledge-adoption` | `knowledge.adopt` and the immutable `KnowledgeEntry.adoption_anchor`; also requires `spoke-knowledge` |
| `spoke-judgment` | the `Judgment` data envelope and its pure validation and canonical comparison; no operation of its own |

## Common traps

- `Rule` is checker **input**; `Finding` is checker **output**. `entry_type: "rule"` is an ontology label, not the L6 object.
- `TimelineEvent` is the L5 when-axis object. `entry_type: "event"` is an ontology label; one concept may map to both.
- `MindState` is derivative. The authority stays on the holder KnowledgeEntry `modules.cognition` and `modules.mental`.
- Connect envelopes carry `signature` in the committed schema, which encodes the protocol_version 2 wire shape.
- Sequences are per direction and start at 0. A response echoes `session_id`, `sequence` and `request_id`.
- Ops results are `SpokeResult`. Branch on `ok` and `SpokeRejectCode`, never on thrown exception types.
- Adapter writes are optimistic-concurrency controlled: `expectedBaseRevision: null` means create; a number must equal the stored revision.
- Op dispatch rejects before any handler runs. Unknown or unnegotiated tools, static `port.*` families, `extract`, a viewpoint-bearing Scope without `ke-ownership`, and a declared `scope` on knowledge get/put without `spoke-knowledge-scoped` answer `op_unsupported`. `capability_missing` answers a known `memory.*` op whose family is not negotiated, and a cognition-bearing request (`Scope.cognition` or `cognition_filter`) without `spoke-cognition`. Do not emulate a family you did not declare.
- `knowledge.hydrate` refuses in one fixed order: envelope authentication and exact-integer checks, then the raw request shape gate (an empty, oversized or duplicate-handle set is `INVALID_INPUT` even on an unnegotiated session), then `capability_missing` for an unnegotiated flag, then `CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"` for a missing service face, then `NOT_AUTHORIZED` for a refused admission. Never reorder these into one capability lookup.
- An unservable hydration handle is a generic absence: its span is omitted with no marker, code or count. A malformed span, an echoed-handle mismatch, a byte-length mismatch or a digest mismatch is `INVALID_PACKET_INPUT`, never a partial success.

## Machine-readable bundle

- [`/llms.txt`](/llms.txt) — index with one line per page.
- [`/llms-full.txt`](/llms-full.txt) — every English page concatenated in reading order, generated from the page sources by `tooling/docs/build-llms.mjs`.
