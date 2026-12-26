# Contributing to SPOKE

Maintainer and local-development guide. Integrators consuming published packages should start at [`README.md`](README.md) / [`README_CN.md`](README_CN.md).

Agent and harness invariants live in [`AGENTS.md`](AGENTS.md). Normative release policy: [`.agents/specs/protocol/spoke-version-release.md`](.agents/specs/protocol/spoke-version-release.md).

## Prerequisites

- Node.js `^22.18.0 || ^24.11.0 || >=26.0.0` and pnpm ≥ 11.21 (Node range tracks tsup 9's `engines`; pnpm pinned via the root packageManager field). Published runtime packages set their own consumer floor instead: `@42ch/spoke-operations` and `@42ch/spoke-connect` declare `engines.node: ">=22"`, and `@42ch/spoke-connect` keeps `canonicalize` at 5.1.0
- Rust toolchain (stable) for `spoke-schemas` / `spoke-operations` crates
- git-lfs — the committed Swift xcframework static libraries and C carrier dynamic libraries are LFS objects

```bash
git clone https://github.com/42ch-dev/spoke.git
cd spoke
git lfs install
pnpm install
```

## Local development

Useful scripts (repo root):

| Script | Purpose |
|--------|---------|
| `pnpm run codegen` | Regenerate TypeScript and Rust types from `schemas/` |
| `pnpm run verify-codegen` | `test:codegen` plus typecheck and compile of the committed generated trees |
| `pnpm run test:codegen` | Codegen-only checks: schema-count assert, opaque-JSON type contract, and the deep-ref hoist test |
| `pnpm run typecheck` | Typecheck all workspace TS packages (`@42ch/spoke-schemas`, `@42ch/spoke-operations`, `@42ch/spoke-connect`, `@42ch/spoke-demo-server`, `@42ch/spoke-demo-client`) — warm-tree helper; the cold-clone gate is `ci:typescript` |
| `pnpm run ci:typescript` | The gate the ci.yml `typescript` job runs: full stage chain in dependency order, including the demo typechecks + `test:demo` |
| `pnpm run build:schema` / `build:operations` | Build published npm packages |
| `pnpm run test` / `test:fixtures` | Operations unit tests / toy-world fixture harness |
| `pnpm run verify:version` | Lockstep SemVer assert across publish surfaces |
| `pnpm run release:changelog -- --unreleased` | Preview CHANGELOG section |

Schema changes and generated output belong in the **same** commit.

The Kotlin Gradle wrapper verifies the pinned distribution's SHA-256 checksum and uses a 60-second network timeout when downloading it.

Rust crates (from repo root):

```bash
cargo check -p spoke-schemas
cargo test -p spoke-operations
cargo test -p spoke-fixture-toy-world
cargo test -p spoke-connect
```

When `~/.cargo/config.toml` sets the nightly-only `-Zno-embed-metadata` flag, run local cargo commands with the nightly toolchain:

```bash
cargo +nightly test -p spoke-connect
```

CI runs on stable rustc and needs no local override.

### Workspace / path dependencies

When this repo is a pnpm workspace member of another monorepo:

```json
{
  "dependencies": {
    "@42ch/spoke-schemas": "workspace:*",
    "@42ch/spoke-operations": "workspace:*"
  }
}
```

From another repo during development:

```json
{
  "dependencies": {
    "@42ch/spoke-schemas": "file:../spoke/packages/spoke-schemas",
    "@42ch/spoke-operations": "file:../spoke/packages/spoke-operations"
  }
}
```

Then at the SPOKE root: `pnpm install`, `pnpm --filter @42ch/spoke-schemas build`, `pnpm --filter @42ch/spoke-operations build`.

Published consumers should prefer npm / crates.io at lockstep SemVer (see root README).

### Workspace-private packages

These stay private to the monorepo (not published to registries):

| Package | Path |
|---------|------|
| `@42ch/spoke-fixture-toy-world` | `fixtures/toy-world/` |
| `@42ch/spoke-codegen` | `tooling/codegen/` |
| `@42ch/spoke-demo-server` | `examples/connect-demo/server/` |
| `@42ch/spoke-demo-client` | `examples/connect-demo/client/` |
| `spoke-fixture-memory-engine` (Rust, `publish = false`) | `fixtures/memory-engine/rust/` |

## Pull requests and CI

Every pull request must pass the required checks bound to the `main` ruleset: the PR validation contexts produced by [`.github/workflows/ci.yml`](.github/workflows/ci.yml) (`verify-codegen`, `typescript`, `rust`, `verify-version`, `golden-vector-sync`, `csharp-connect`, `kotlin-connect-smoke`), `windows-smoke` and `macos-smoke` ([`cpp-connect.yml`](.github/workflows/cpp-connect.yml)), `xcframework` ([`xcframework.yml`](.github/workflows/xcframework.yml)), `Build docs site` ([`docs.yml`](.github/workflows/docs.yml)), the managed `Analyze (…)` / `CodeQL` analysis, and the Cursor Approval Agent and Greptile review checks. The pull-request triggers of those workflows are deliberately unfiltered — a path filter would leave a required context unscheduled, and an unscheduled required check can never be satisfied.

Two maintenance rules follow. When a new PR validation check is added, register it in the `main` ruleset required checks in the same round; an unregistered check gates nothing. And a PR is ready only once every required check has finished successfully — a pending CodeQL or Greptile run is not a pass, and "no review comments" is not the same as a green review.

Every `changes` job writes `code=…` into its step summary; the two rebuild-producing workflows ([`xcframework.yml`](.github/workflows/xcframework.yml) and [`cpp-connect.yml`](.github/workflows/cpp-connect.yml)) additionally emit a `rebuild=…` output and summary, where the three outcomes are distinct evidence. `code=false` (a docs-only diff) ends every job behind that gate after its assertion step — no checkout, no toolchain setup, no cache restore, no build and no upload — while every required context still reports because the pull-request trigger is unfiltered and each job's assertion step always runs. Pull requests always use `rebuild=false`: they run the committed-artifact checks only (the `*-smoke-committed` lanes and the xcframework consumer smoke) without rebuilding. `rebuild=true` rebuilds from source and runs only on `schedule` / `workflow_dispatch`; the Swift lane assembles the rebuilt xcframework but does not execute it, so a green there is an assembly result, not a runtime one. The `Build …` step in those jobs shows the same thing step by step — `skipped` for a validated-only run, `success` for a rebuild. Rename detection is off in the `changes` jobs, so a file moved out of a rebuild prefix still reports its old path and still triggers the rebuild.

## Integrator docs site

The integrator-facing VitePress site lives in `docs/` (config: `docs/.vitepress/config.mts`).

| Command | Purpose |
|---------|---------|
| `pnpm docs:dev` | Local dev server with hot reload |
| `pnpm docs:build` | Static build to `docs/.vitepress/dist` (the CI gate) |
| `pnpm docs:preview` | Serve the built site locally |

Pages summarize each topic and link the normative body in `.agents/specs/` — the specs remain the single source of truth for normative detail. The build gate runs on PRs and the Pages deploy runs on `main` via [`.github/workflows/docs.yml`](.github/workflows/docs.yml); the Pages source must be **GitHub Actions** (repo Settings → Pages → Source).

## Refreshing the Swift xcframework

The three-slice `spoke_connectFFI.xcframework` is assembled in CI on `schedule` / `workflow_dispatch` with `host`, `slice-macos` and the gate on `[self-hosted, macOS, ARM64]` and the iOS slices + `assemble` on GitHub-hosted `macos-15` (fork PRs stay on `macos-15`) from the checkout's Rust sources — pinned toolchain 1.98.1, four Apple targets, `--locked` builds via `tooling/connect/build-swift-xcframework.sh --phase …`. [`.github/workflows/xcframework.yml`](.github/workflows/xcframework.yml) splits the rebuild across six jobs gated on `changes.outputs.rebuild`: a `host` job for the cdylib + Swift bindings, one `slice-*` job per Apple target, and an `assemble` job that downloads the five worker artifacts, validates they share one run attempt, assembles the xcframework, and uploads it with its hash manifest and a `producer.json` record as refresh artifacts. The required `xcframework` job always runs: it asserts every worker result and keeps the committed Swift consumer smoke on `code`.

Refresh the committed artifact from a run in one command (requires the `gh` CLI, `rsync`, `python3`, and `shasum`):

```bash
./tooling/connect/apply-xcframework-artifact.sh <run-id>
```

The script verifies the run's provenance — the `Xcframework` workflow, completed producer steps for the build, manifest, provenance, and upload, and either success or failures limited to the consumer-smoke check. The producer record must name the run head as both its declared `sourceHead` and its actual `checkoutRevision`, so a run built from a different checkout — a pull-request virtual merge records the merge commit, not the PR head — can never be applied as a head build. The run `headSha` must match the current checkout (override with `--allow-sha <sha>` only to deliberately pin an older build; the override never relaxes the producer-record checks). It verifies the artifact's hash manifest and producer record before applying the built tree and staging the LFS pointers. The copy itself is content-aware — `rsync -c` compares checksums rather than size and mtime, because same-size files sharing a coarse mtime would otherwise be skipped, reporting success while leaving the old bytes — and after the copy the script re-verifies the delivered tree against the artifact's hash manifest before any staging or sidecar write, so a transfer that reports success without delivering the authenticated bytes refuses with no staged changes and no provenance sidecar. Commit with the suggested line — `build(connect): refresh xcframework from CI artifact <run-id>` — using normal maintainer credentials. Bit-identical output requires identical inputs (source, lockfile, toolchain, target and output path); a rebuild on a different dependency or toolchain basis need not match. The transfer manifest and producer record identify the applied bytes.

## Refreshing the C carrier natives

`crates/spoke-connect/bindings/cpp/native/` holds the two committed C carriers (`osx-arm64/libspoke_connect_capi.dylib`, `win-x64/spoke_connect_capi.dll`) with the Windows import library and `provenance.json`. The dynamic libraries are git-lfs objects; `spoke_connect_capi.dll.lib` and `provenance.json` stay ordinary Git objects, so a checkout can read and diff the record without an LFS fetch. A converted or refreshed carrier needs `git add --renormalize <path>` — a plain `git add` sees unchanged bytes and stages nothing.

The Windows lane of [`cpp-connect.yml`](.github/workflows/cpp-connect.yml) checks out with `lfs: true`, builds the carrier (`node tooling/connect/cpp-build.mjs --target x86_64-pc-windows-msvc --toolchain 1.98.1`) and uploads `spoke-connect-win-x64`: the DLL, the import library and the refreshed `provenance.json`. Refresh the committed carrier by copying that artifact over `native/win-x64/` and committing the binaries together with the `provenance.json` the build wrote.

Both carrier lanes check the C ABI and run the C++ smoke against the committed carrier before building, then repeat those checks on the rebuilt carrier. The C `.h` and C++ `.hpp` headers are pinned to LF (`text eol=lf` in `.gitattributes`) so the recorded `headerSha256` and `hppSha256` describe their bytes on every platform.

## Release

Primary path — **New release** on GitHub Actions, then merge the PR:

1. Open [Actions → New release](https://github.com/42ch-dev/spoke/actions/workflows/new-release.yml) → **Run workflow**.
2. Set **version** to the lockstep SemVer (e.g. `0.1.0-alpha.3`). Optional summary fills the PR body.
3. Merge the opened PR (keep the `release` label), or close it to abort. CI runs [**Release**](https://github.com/42ch-dev/spoke/actions/workflows/release.yml): creates annotated tag `vX.Y.Z`, verify gates, GitHub Release from [`CHANGELOG.md`](CHANGELOG.md), and on stable / alpha tags (no `-rc.` suffix) publishes npm + crates.io.

[`CHANGELOG.md`](CHANGELOG.md) is the release-notes source (Keep a Changelog via [git-cliff](https://git-cliff.org)). Preview locally: `pnpm run release:changelog -- --unreleased`.

The changelog runner resolves the workspace `git-cliff` first, then a PATH installation, followed by `pnpm dlx` or `npx` using the root `devDependencies` pin.

Pre-release tags `vX.Y.Z-rc.N` create a GitHub pre-release. Tags without `-rc.` publish to npm and crates.io.

### Registry auth

| Auth | Use |
|------|-----|
| npm **Trusted Publisher** | OIDC from `release.yml` → `publish-npm` (each package: org `42ch-dev`, repo `spoke`, workflow `release.yml`) |
| crates.io **Trusted Publishing** | OIDC from `release.yml` → `publish-crates` via `rust-lang/crates-io-auth-action` (each crate: org `42ch-dev`, repo `spoke`, workflow `release.yml`) |
| PyPI **Trusted Publishing** | OIDC from `release.yml` → `publish-pypi` (publisher registered to org `42ch-dev`, repo `spoke`, workflow `release.yml`) — no long-lived `PYPI_TOKEN` |
| GitHub Packages **Maven** | `GITHUB_TOKEN` with `packages: write` on `release.yml` → `publish-maven` (registry `maven.pkg.github.com/42ch-dev/spoke`) |

If `publish-crates` fails after npm succeeded, re-run the failed job (or push the annotated tag with a non-`GITHUB_TOKEN` credential so `push.tags` starts **Release** again).

Re-running Release at an already-published tag is safe for **PyPI** and **Maven**: both jobs pre-check the registry for the full expected artifact set and skip build + publish when it is complete. PyPI's pre-check queries the `https://pypi.org/pypi/spoke-connect/<version>/json` JSON API for the three platform wheels (no sdist); Maven's pre-check performs authenticated GETs for the `dev.42ch:spoke-connect` POM, Gradle module metadata, and jar (JNA natives verified inside the jar) on GitHub Packages. Partial uploads are attempted — `skip-existing` lets PyPI resume, `gradle publish` re-attempts Maven — and an unconditional re-probe closes each job: green requires the verified full set. Any registry doubt (network error, HTTP 401/403/5xx, malformed payload) fails the job loud instead of skipping.

## Further reading

| Doc | Audience |
|-----|----------|
| [`README.md`](README.md) | Package consumers |
| [`CONCEPTS.md`](CONCEPTS.md) | Protocol vocabulary |
| [`STRATEGY.md`](STRATEGY.md) | Product direction |
| [`.agents/specs/`](.agents/specs) | Normative protocol and release specs |
| [`.agents/adr/`](.agents/adr) | Architecture decision records (one decision, alternatives and cost each) |
| [`AGENTS.md`](AGENTS.md) | Agent / harness boundaries |
