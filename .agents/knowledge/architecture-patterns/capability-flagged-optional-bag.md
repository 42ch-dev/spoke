---
module: schemas/codegen
date: 2026-07-30
last_updated: 2026-12-03
problem_type: architecture_pattern
category: architecture-patterns
severity: low
plan_id: 2026-07-30-modules-wire-ship
tags:
  - modules
  - capability-flag
  - narrative-modules
  - narrative-packs
  - module-map
  - extension-map
  - preserve
  - value-identity
  - codegen
  - wire
  - ops
applies_when:
  - adding an optional cross-product functional-dialect bag (or any optional open namespace bag) to SPOKE durable objects behind a capability flag
  - changing raw ModuleMap preserve behavior for narrative Pack known slots
---

# SPOKE capability-flagged optional namespace bag (`modules`)

## Context

SPOKE ships optional capabilities via **capability flags** (`l2-computable`, `l5-fork`, `narrative-modules`, `spoke-connect`) — opt-in fields declared in `spoke-protocol-layers.md` §Capability levels. The open namespace bag **`modules`** carries cross-product functional dialects (`modules.activation` on KnowledgeEntry; `modules.placement` / `modules.activation_trace` on AssemblePacket), alongside the product-owned `extensions` bag. Knowledge Pack catalog metadata is product-envelope (not a module key). The demand-gate question ("ship now or wait for ≥2 consumers") was resolved by shipping `modules` **capability-flagged** so the first consumer gets a standard, round-trippable home without forcing all hosts or breaking baseline.

## Guidance — how to ship an optional open namespace bag

1. **Definition in `schemas/common/common.schema.json`**, sibling to `ExtensionMap`. For `ModuleMap`, values must accept **both** object (e.g. `modules.activation`) and array (e.g. `modules.placement`) namespaces without hard-coding inner field tables:
   ```jsonc
   "ModuleMap": { "type": "object",
     "additionalProperties": { "anyOf": [ { "type": "object", "additionalProperties": true }, { "type": "array" } ] },
     "propertyNames": { "pattern": "^[a-z][a-z0-9_-]*$" } }
   ```
   Inner shapes stay **handbook-defined**; the schema is an open envelope only.
2. **Optional field** on the durable objects: `$ref ModuleMap`, **NOT** in `required`; `additionalProperties: false` preserved. (Mirrors `Scope.extensions` — wire-optional via `#[serde(default, skip_serializing_if = …::is_empty)]`.)
3. **Capability flag** in `spoke-protocol-layers.md` §Capability levels (e.g. `narrative-modules`), worded like `l2-computable`/`l5-fork`: "optional `modules` on KnowledgeEntry + AssemblePacket; not `spoke-baseline`; adapters round-trip unknown namespaces verbatim."
4. **Pure ops helpers** `mergeModuleMaps` / `preserveModuleMaps` — generalize the namespace-merge **core** (`mergeNamespaceMaps` / `merge_json_values`): object namespaces deep-merge, generic array namespaces replace (last-write), unknown namespaces are preserved value-identically. Narrative Pack known-slot item arrays have one narrow exception below. Extension helpers remain thin wrappers over the same core. **No engine/matcher/scoring.**
5. **Demand-gate resolution**: shipping capability-flagged satisfies the gate — baseline hosts need not emit/parse; only capability-declaring hosts do. Record the resolution in the triad ADR (`spoke-extension-modules.md`).
6. **Codegen**: a definition (not a new `.schema.json` file) does not change the schema count; bump both counters only when a new schema file is added. Regen TS + Rust; TS renders optional `?`; Rust renders `HashMap` with `#[serde(default, skip_serializing_if)]` unless a presence-sensitive map rule applies.

## Narrative Pack preservation

The shipped `NARRATIVE_PACK_INVENTORY` defines the only paths where a raw `ModuleMap` preserve helper pairs item arrays: `relational.<slot>`, `shared.<slot>`, and `mental.<field>.<slot>` when the slot belongs to that field group. When source and target arrays have equal length and corresponding objects carry the same string `item_key`, each pair uses the ordinary object merge: target-supplied members win and source-only opaque members survive. Arrays inside `extensions` remain target-replaced.

Every other array keeps generic target replacement: changed length or `item_key` sequence, non-item arrays, wrong-group paths, extension-slot arrays, payload-internal arrays, and non-narrative namespaces. A pure structural rule is insufficient because an opaque extension value can itself be an array of objects with `item_key`; the inventory boundary is what preserves payload opacity.

The raw path promises the parsed value, not serialized member order. Rust `ModuleMap` is a `HashMap` and `serde_json` is built without `preserve_order`, so cross-language callers compare values or deterministic re-serialization, while a caller that needs original wire bytes retains them. The TypeScript shipped inventory is deeply frozen at runtime so a JavaScript consumer cannot change later omitted-inventory validation; callers who need a different inventory pass one explicitly.

The generated Rust typed path has a narrow narrative guarantee for the lineage and validity members: `supersedes_item_key`, `valid_from` and `valid_until` reject a present `null`, and the two timestamp bounds preserve their validated wire spelling through decode → encode. TypeScript generated interfaces have no runtime decoder; TypeScript consumers get null rejection from `validateSlotItem`. The generator-owned rule lives in [`spoke-codegen-pipeline.md`](spoke-codegen-pipeline.md) § Narrative wire-member normalization; it does not widen optional-field handling across other schemas.

## Why This Matters

This pattern lets SPOKE add a shared functional vocabulary (activation/pack/placement) to the wire **without** (a) breaking baseline, (b) forcing all consumers, or (c) hard-coding dialect field tables that should evolve via handbooks. It keeps the wire closed (`additionalProperties: false`) while giving cross-product dialects a standard, round-trippable home — so consumers don't invent interim product bags (`extensions.nexus.activation`) that later need migration.

## When to Apply

- A new cross-product functional dialect needs a wire carrier and the demand-gate has at least one credible consumer (Nexus + intent to standardize).
- An optional open namespace bag (object and/or array values) on durable objects, opt-in via capability.
- **Not** for product-specific data (use `extensions.<product>`) or baseline-required fields (core).

## See also

- [`spoke-extension-modules.md`](../../specs/extensions/spoke-extension-modules.md) — core / modules / extensions triad; demand-gate resolution.
- [`spoke-codegen-pipeline.md`](spoke-codegen-pipeline.md) — codegen inventory, `verify-codegen`, Rust typify optionality.
- [`proposed-wire-shape-companion-fixture.md`](proposed-wire-shape-companion-fixture.md) — staging proposed shapes before they ship.
- [`spoke-protocol-layers.md`](../../specs/protocol/spoke-protocol-layers.md) — capability levels (`l2-computable`, `l5-fork`, `narrative-modules`).
