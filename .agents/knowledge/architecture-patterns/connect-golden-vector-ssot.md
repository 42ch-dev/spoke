---
module: spoke-connect
date: 2026-08-04
last_updated: 2026-12-04
problem_type: architecture_pattern
category: architecture-patterns
severity: medium
tags:
  - connect
  - golden-vector
  - cross-language
  - parity
  - ssot
  - test-fixture
  - uniffi
applies_when:
  - consolidating hardcoded test constants shared across multiple language bindings
---

# Cross-language golden vector SSOT pattern

## Context

When a protocol crate has bindings in multiple languages (Rust core + TypeScript + C# + Go + Python + Swift + Kotlin), the golden test vector — the pinned input bytes and independently captured output bytes used to assert cross-language parity — is typically duplicated as hardcoded constants in each language's test module. This duplication creates drift risk: a change in one language's golden constant silently breaks parity.

## Guidance

Use a **single shared JSON artifact** as the golden vector SSOT, with registered byte-identical copies for languages that cannot easily read the monorepo-relative path at test time.

### SSOT design

| Element | Rule |
|---------|------|
| **Write authority** | One path, owned by the language that is the historical capture authority (for `spoke-connect` hello: Rust crate, because the libp2p capture was first done there) |
| **Artifact path** | `crates/spoke-connect/tests/fixtures/golden-hello.json` — crate-local `tests/fixtures/` |
| **Field schema** | BOTH inputs (`seed_hex`, `nonce`, `manifest`) AND pinned outputs (`pubkey_hex`, `peer_id`, `jcs_hex`, `signature_b64u`). Outputs are **transcribed from existing committed constants**, never regenerated via code-under-test |
| **Manifest completeness** | `authority` omitted (never `null`); `namespaces: []` preserved verbatim |

### Per-language load strategy

| Surface | Load approach |
|---------|---------------|
| Rust test modules | `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/golden-hello.json"))` + `serde_json` in `#[cfg(test)]` only |
| TypeScript | Registered copy at `packages/spoke-connect-ts/tests/fixtures/`; thin loader in a non-exported module (not in npm `exports`/`files`) |
| Go / Python smokes | Read SSOT via monorepo-relative path from the test file |
| C# / Kotlin / Swift smokes | Registered local `Smoke/fixtures/` copy (Content/resource / file read next to smoke) — cwd and sandbox often make deep monorepo relative paths fragile |

### Sync gate

A zero-dep script (`tooling/connect/golden-vector-sync.mjs`) holds a **manifest of all registered copy paths** and verifies byte-equality with the SSOT. Default mode: verify, exit non-zero on drift. Optional `--write` refreshes copies from SSOT.

**Critical:** the sync gate must cover ALL copies (TS + every binding), not only Rust↔TS. A TS-only sync gate leaves binding copies free to drift.

## Signed-host presence cases

When a signed host contains optional collections whose empty and absent forms are distinct on the wire, the golden set covers absent, explicit-empty and non-empty values. The fixture gate validates the schema domain but permits an explicit `[]`; a non-empty fixture restriction hides typed-serialization regressions instead of testing them.

The receiver-side regression deserializes the received envelope from the raw fixture host and pinned signature, then calls the production verifier on that decoded envelope. Comparing only a locally constructed host or the local signer's output can miss a decoder that drops a legal empty member before verification. For hello, only the absent-member pin is pre-existing and byte-identical; the non-empty and explicit-empty `module_packs` vectors are added together.

## Structural guards in both languages

A corpus that lands before its executable harness is still guarded, and the guard is written twice (TypeScript and Rust) against the same JSON. The invariant is identical presence and integer semantics in both guards: each one reads the JSON as JSON, never through a typed model whose decoder substitutes defaults.

| Concern | Rule |
|---------|------|
| Presence | Read every asserted member from the raw object. An omitted member must fail: TypeScript asserts `Array.isArray(expected.spans)` with no `?? []` fallback, and Rust treats a missing key as an error while an explicit `null` stays a present `Null`. Deserializing into a struct with `#[serde(default)]`, optional members or pointer fields lets an omission pass as a legal empty value. |
| Exact integers | Parse each integral member in its widest exact form: a handle `revision` reads as `u64`, so a contract-valid value above `i32`/`i64` is not rejected. Counts accept any integral JSON spelling (`0.0`) but reject negative, fractional and above-`2^53` values, so a float artifact cannot pass silently. |
| Object keys | Assert the whole key set of the objects the guard counts (`read`, `byte_reads`), not only the members it reads: an extra member is drift, and a sorted comparison keeps the failure message exact. |
| Stub input | The stub provider receives exactly what the production port receives — the whole handle — and answers under that exact handle. A stub that rebuilds a handle from `(entry_id, revision, section_id)` hides echo regressions whenever a request carries or omits an optional member. |
| Stop witnesses | A negative control that asserts "the walk stops" carries a later servable handle, so a walk that continued would consume one more call. Assert the call bound (`read` / `byte_reads`), not only the error code: without the later item the stop assertion passes vacuously. |

The corpus also pins the interface echo: a port returns the exact handle it was passed, member for member, and verification names the echoed `handle` before length and digest, so a substituted handle is the reported first fault rather than a downstream size or digest mismatch.

### Actual coverage of the decision-vector pair

The two guards are behavioral twins, not line-for-line identical, and the difference is worth knowing before trusting the pair as parity proof.

- **Identical:** both load the fixture once, assert the fixture header and the frozen group/id table, assert `expected.success` and `expected.error` exclusivity, parse provider-call counts as non-negative exact integers including `0.0` spellings, assert the whole `{read, byte_reads}` key set, and drive the same shapes: generic absence, port refusal, shape-before-gate, per-handle authorization partitions, provider-reject stop bound, verification-fault stop bound, and both client digest outcomes. For the digest-mismatch vector both assert the full hardcoded provider-ref list `["entry-a-r4/intro", "entry-b-r5/summary"]` and that `handles[0]` is `entry-a-r4/intro`.
- **TypeScript-only assertion:** the digest-mismatch stop witness also asserts that the second requested handle is one of those provider refs (`expect(refs).toContain(handleRef(handles[1]))`).
- **Rust gap:** `knowledge_hydration_decision_vectors.rs` asserts the same provider-ref list and the exact `read` / `byte_reads` bound, but never relates `handles[1]` to that list. The escaping counterfactual is changing the second requested handle to one outside the hardcoded provider-ref list: the served list and call bound stay valid, the TS guard fails on its `toContain`, and the Rust guard stays green. The Rust stop witness therefore pins "the walk stopped after one call" but not that a later request handle was servable.
- **Fixture assertions, not adapter execution:** neither guard invokes the production validator or a `RemoteAdapter`; both assert the frozen fixture's `expected` block. Actual client binding is executed by the connect suites (`packages/spoke-connect-ts/tests/remote/remote-adapter.test.ts`, Rust `remote_loopback`). The Rust decision guard additionally pins `error.details.field = "digest"` for the verification fault; the TypeScript guard pins only success/failure, empty spans and the call bound.

`hydrate.fault.handle-echo` and `hydrate.fault.size-mismatch` are listed in both group tables, so a missing or misnamed vector fails, but neither guard drives their expected error explicitly: the behavioral verification tests stop at the digest fault. The echo and byte-length rules are therefore table-covered, not behavior-covered, in both languages; the TypeScript and Rust operation unit suites (`knowledge-hydration.test.ts`, `knowledge_hydration.rs` tests) are where those two refusals are exercised.

## Why this matters

- **Drift prevention:** with N languages hardcoding the same constant, any change requires N coordinated edits. With a SSOT + sync gate, one edit + `--write` propagates.
- **Parity integrity:** pinned outputs must be independently captured (transcribed from historical constants or a one-time generation run), never written back by a generator that runs the code under test — otherwise the test asserts code-vs-itself.
- **Production boundary:** the artifact is test-only. Rust `#[cfg(test)]` gating and TS non-exported modules ensure production library code never depends on the test fixture.

## When to apply

- Any cross-language protocol crate with golden-parity smokes
- When the same test vector is hardcoded in ≥2 languages
- When adding a new binding language to an existing multi-language crate

## Examples

- `spoke-connect` hello vector: `crates/spoke-connect/tests/fixtures/golden-hello.json` + 5 registered copies (TS, C#, Kotlin, Swift `Smoke/`, Swift `IosSmoke/`) + Go/Python reading SSOT directly. `golden-vector-sync.mjs` registers four vectors (`hello`, `hello-version-mismatch`, `envelope-auth`, `capability-token-ts`); the three non-hello vectors carry a single TS copy.
- Capability-token golden vectors use a **bidirectional** model: the TS-minted vector (`capability-token-ts-golden.json`) has its SSOT under `crates/spoke-connect/tests/fixtures/` with a gate-managed registered TypeScript copy; the Rust-minted vector (`capability-token-golden.json`) stays TS-local and unregistered, with its own drift test (`capability-token-golden.test.ts`)
- Sync gate: `tooling/connect/golden-vector-sync.mjs` (verify mode; CI-wired as a `golden-vector-sync` job in `ci.yml`)
- Structural-guard pair over one frozen corpus: `fixtures/knowledge-ops/hydration-decision-vectors.json` guarded by `packages/spoke-operations/src/knowledge-hydration-decision-vectors.test.ts` and `crates/spoke-operations/tests/knowledge_hydration_decision_vectors.rs`; both read the raw JSON and assert the same group/id table
