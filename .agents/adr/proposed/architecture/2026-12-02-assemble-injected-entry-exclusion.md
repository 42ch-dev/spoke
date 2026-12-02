# ADR: Capability-gated exact `(entry_id, revision)` exclusion of injected entries in `AssembleRequest`

Status: proposed — the exclusion list and its capability flag are designed; `AssembleRequest` today carries only `scope`, `max_entries` and `extensions`
Date: 2026-12-02

## Problem

A conversational product assembles context on every turn. Much of what the previous packet held is still in the model's context window, so re-injecting it is waste. `AssembleRequest` has no way to say "I already have these" (`schemas/ops/assemble-request.schema.json`; `.agents/specs/protocol/spoke-ops.md` § Per-operation contract, `assemble`), so each product solves it privately — under `request.extensions.<namespace>`, or by narrowing `scope.entry_ids` itself — and no host can honour the request generically.

The hazard is the obvious shortcut: describe *what the caller already holds* in terms of the host's cache. A "cached entries", "kv_prefix" or "snapshot_state" member would tie a wire request to one host's internal reuse machinery, would let a request assert host state it cannot know, and would make `AssembleRequest` a carrier for a product-local optimization. The standing boundary is that `assemble` is wire-only and carries no compute semantics (`spoke-ops.md` § assemble wire-only boundary; `spoke-data-model.md` lines 796–819).

Mindcore's public gap record at commit `6adc565a` plans re-presentation inputs such as a watermark and host-state inputs for its own frame tool (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). That is a product mechanism and not a requirement for this request.

A second hazard appears once the member exists on a baseline request: a host that ignores it is indistinguishable from one that honoured it, because both return a valid packet. An optional member with a silent-ignore fallback makes "excluded" a hope.

## Proposal

**Capability.** A new optional flag `spoke-assemble-exclusion` (provisional name), declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership like `spoke-history`. It does not raise baseline conformance: a host that never declares it is exactly as conformant as today.

**Member.** Add one optional member to `AssembleRequest`:

```ts
exclude_injected?: Array<{ entry_id: string; revision: integer }>;
```

- **Neutral.** The list states a fact the caller owns — *I hold entry X at revision N* — and nothing about the host. It names no cache, snapshot, prefix, token count or budget.
- **Exact match.** An entry is excluded from the returned packet's `entries` when, and only when, its `entry_id` is in the list **and** the revision the assembler would have injected equals the listed `revision`.
- **Stale is not excluded.** If the assembler's candidate for `entry_id` is at any other revision, the entry is injected as if it were not listed: the caller holds an outdated copy and needs the current one. There is no partial match and no "exclude anyway".
- **Packet shape unchanged.** `AssemblePacket` gains no member: no "excluded" echo, no count, no revision list. A host that returns a stale entry thereby tells the caller it is current.

**Dispatch rule.** A request whose `exclude_injected` is present and non-empty requires negotiated `spoke-assemble-exclusion`. Without it, Connect refuses with the existing `capability_missing` branch before invoking the handler and without side effects, following the payload-dependent requirement pattern the cognition family already uses (`.agents/specs/cognition/spoke-cognition-consumer-contract.md` §2.1). There is no silent-ignore fallback. An absent or empty list declares no requirement and behaves exactly as today.

**Scope and authorization unchanged.** The list never widens scope, never names an entry outside `scope`, and grants no visibility. An `entry_id` in the list that the caller may not read, that is outside scope, or that does not exist produces nothing: it is not injected and not reported. Authorization, disclosure and `Scope.cognition` projection run exactly as today; exclusion applies only to which authorized entries become packet `entries`.

**Shape validation.** `entry_id` non-empty, `revision` an integer `>= 0` representable exactly. A repeated `entry_id` with the same `revision` is harmless; a repeated `entry_id` with different revisions is `INVALID_INPUT`, because the caller cannot hold one entry at two revisions.

**What stays product-local.** `snapshot_state`, `dirty_overlay`, `base_snapshot_ref`, KV-cache state and prefixes, token budgeting, and packet caching are host-internal mechanisms. Whether a host uses `exclude_injected` to protect a cache prefix is its own affair and never crosses the wire. No cache vocabulary enters any schema.

## Alternatives considered

- **A baseline optional member with a silent-ignore fallback.** Rejected. A caller could never learn whether its list was honoured, so it would have to diff the returned packet against its own holdings on every turn — the work the member exists to remove. The capability flag makes support negotiable and the refusal explicit.
- **A cache-shaped member (`cached_entries`, `kv_prefix_length`, `snapshot_state`).** Rejected. It asserts host state from a request, ties the wire to one reuse mechanism, and turns `AssembleRequest` into a compute carrier the wire-only boundary forbids.
- **Exclude by `entry_id` alone.** Rejected. It would suppress an entry the caller holds at a stale revision, so the model would keep reasoning from outdated content with no signal.
- **Exclude if the listed revision is `>=` the candidate's.** Rejected for the same reason in the other direction: it hides a host-side rollback or a lower current revision.
- **Echo the honoured list in `AssemblePacket`.** Rejected. It changes the packet shape for information the caller can already infer, since every returned entry is one the host did not exclude.
- **Put the list under `request.extensions.<namespace>`.** Rejected. Excluding already-held content is a cross-product need, and an extension member cannot be honoured by a host that does not know the product's namespace.
- **Reuse an existing flag instead of a new one.** Rejected. `spoke-baseline` cannot carry it without raising baseline conformance, and `spoke-cognition` or `spoke-history` describe unrelated served surfaces.

## Acceptance criteria

- A host without negotiated `spoke-assemble-exclusion` refuses a request carrying a non-empty `exclude_injected` with `capability_missing` before the handler runs and without side effects; the same request with the member absent or `[]` succeeds as today.
- On a host with the flag, a request whose `exclude_injected` names the exact `(entry_id, revision)` of an in-scope authorized entry returns a packet whose `entries` omit it; the same request without the member returns it. A host with the flag that returns an exact pair is non-conformant.
- A pair whose `revision` is one below or one above the candidate's returns the entry at the candidate's revision.
- `AssemblePacket` schema, `AssembleEntry` and `assemble-response.schema.json` are unchanged; the response carries no exclusion echo.
- A listed `entry_id` that is private to another viewer, outside scope or absent yields no entry and no error, and the `Scope.cognition` projection is identical to the request without the member.
- A list with one `entry_id` at two revisions returns `INVALID_INPUT`; a negative or non-integer `revision` returns `INVALID_INPUT`.
- No schema member named `cache`, `cached`, `kv_*`, `snapshot_state`, `dirty_overlay` or `base_snapshot_ref` exists on any assemble request or packet.

## Risks

- A caller that reports the wrong revision for what it holds silently gets a duplicate injection or, if it reports the current revision while holding older bytes, keeps stale content. The caller owns the accuracy of its own list.
- Excluding an entry from `entries` does not remove it from the cognition projection or from `modules.placement`, so a caller that excludes an entry may still receive its current cognition. That is intended — the projection is a current view — but it means exclusion is not a byte-for-byte saving.
- The flag name is provisional; a future record may rename it when implemented. The decision is the capability gate and the exact-match rule, not the name.
