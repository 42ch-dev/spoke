---
layout: home
hero:
  name: SPOKE
  text: Standardized Programmable Ontology Knowledge Engine
  tagline: Integrator documentation — a wire dialect for narrative knowledge, with one path for every job.
  actions:
    - { theme: brand, text: Build an Adapter, link: /how-to/implement-adapter }
    - { theme: alt, text: Open a Connect session, link: /tutorials/first-connect-session }
features:
  - { title: Tutorials, details: "Two end-to-end paths: install and upsert your first KnowledgeEntry, then open your first connect session.", link: /tutorials/install-and-first-entry }
  - { title: How-to guides, details: "The integrator journey: implement the adapter ports your capabilities require, then connect hosts with the TypeScript client, a RemoteAdapter over a consumer Transport, multi-peer routing, or a native binding — C#, Kotlin, Swift, Go, Python, and C/C++.", link: /how-to/implement-adapter }
  - { title: Reference, details: "Verify wire facts on-site: protocol, data-model, ops, memory, knowledge views, and connect field tables sourced from the schemas.", link: /reference/protocol }
  - { title: Explanation, details: "The concepts behind the wire: nine layers, capability flags, dual-concern pairs, and the four Domain Profiles.", link: /explanation/concepts }
---

<img class="diagram-light" alt="Two products exchange SPOKE wire shapes through their adapters" src="/diagrams/spoke-overview.light.svg">
<img class="diagram-dark" alt="Two products exchange SPOKE wire shapes through their adapters" src="/diagrams/spoke-overview.dark.svg">

## Start here

If you run a product that stores narrative knowledge, [implement an adapter](/how-to/implement-adapter) — pick the port families for the capabilities you claim, and call the matching orchestrators. If you run a separate SPOKE host and want to talk to another host, [open a connect session](/tutorials/first-connect-session) or jump straight to the [TypeScript client](/how-to/connect-ts-client) / [native bindings](/how-to/connect-native-bindings) / [Connect from C and C++](/how-to/connect-cpp-binding). Integrating your own message-oriented `Transport`? Dial remote hosts through a [RemoteAdapter over a Transport](/how-to/connect-remote-adapter), [route across multiple peers](/how-to/multi-peer-routing), or drive the same adapter surface through a [native binding](/how-to/remote-adapter-native-binding). Expose tools the host can discover and reverse-invoke mid-orchestration with [remote tools](/how-to/connect-remote-tools). Complete beginners follow the two tutorials in order: [Install and create your first KnowledgeEntry](/tutorials/install-and-first-entry), then [Open your first connect session](/tutorials/first-connect-session).

## Why SPOKE

SPOKE is a protocol of JSON Schema wire contracts for narrative knowledge: independent products exchange consistency-check and context-assembly I/O through shared data and ops shapes, so each product stops inventing local formats for the same concepts. The repository is the SSOT — hand-authored schemas, generated TypeScript and Rust wire types, and pure operations libraries.

- **One wire dialect** — 32 data schemas (19 outside Memory) and five baseline ops (plus the optional `project` / `compute`, `extract`, `spoke-history`, `spoke-knowledge-adoption`, `spoke-judgment`, and 34-op `spoke-memory` families)
- **Domain Profiles over open strings** — ontology vocabulary publishes over open strings and optional `modules.*` bags
- **Capability flags** — claim `spoke-baseline`, or declare the optional families explicitly: `l2-computable`, `l5-fork`, `spoke-cognition`, `narrative-modules`, `ke-extraction`, `ke-ownership`, `spoke-knowledge` (+ `spoke-knowledge-scoped`), `spoke-assemble-exclusion`, `spoke-knowledge-view` (with pinned hydration), `spoke-history`, `spoke-knowledge-adoption`, `spoke-judgment`, `spoke-connect`, and `spoke-memory` (+ `spoke-memory-reflection` / `spoke-memory-transfer`)
- **Language parity** — one lockstep SemVer across npm and crates.io
- **Opt-in connect** — signed cross-process interaction envelopes with per-session ordering and extensible auth

## Further reading

- [CONCEPTS.md](https://github.com/42ch-dev/spoke/blob/main/CONCEPTS.md) — protocol vocabulary, defined in wire terms
- [Knowledge views](/reference/knowledge-view) — L0 cards, L1 outlines, and pinned L2 hydration
- [History](/reference/history) · [Knowledge adoption](/reference/knowledge-adoption) · [Judgment](/reference/judgment) — the optional knowledge families
- [README.md](https://github.com/42ch-dev/spoke/blob/main/README.md) — repository overview, install, and quick start
- [Package quick-start](/packages/quick-start) — npm and crates.io install pins
- [Version & release](/release/versioning) — lockstep SemVer for integrators
