# ADR: Neutral exact `(entry_id, revision)` exclusion of injected entries in `AssembleRequest`

Status: proposed — the exclusion list is designed; `AssembleRequest` today carries only `scope`, `max_entries` and `extensions`
Date: 2026-12-02

## Problem

A conversational product assembles context on every turn. Much of what the previous packet held is still in the model's context window, so re-injecting it is waste. `AssembleRequest` has no way to say "I already have these" (`schemas/ops/assemble-request.schema.json`; `.agents/specs/protocol/spoke-ops.md` lines 149–155), so each product solves it privately — under `request.extensions.<namespace>`, or by narrowing `scope.entry_ids` itself — and no host can honour the request generically.

The hazard is the obvious shortcut: describe *what the caller already holds* in terms of the host's cache. A "cached entries", "kv_prefix" or "snapshot_state" member would tie a wire request to one host's internal reuse machinery, would let a request assert host state it cannot know, and would make `AssembleRequest` a carrier for a product-local optimization. The standing boundary is that `assemble` is wire-only and carries no compute semantics (`spoke-ops.md` § assemble wire-only boundary; `spoke-data-model.md` lines 796–819).

Mindcore's public gap record at commit `6adc565a` plans re-presentation inputs such as a watermark and host-state inputs for its own frame tool (`2026-11-27-spoke-knowledge-protocol-gaps.md` in that repository). That is a product mechanism and not a requirement for this request.

## Proposal

Add one optional member to `AssembleRequest`:

```ts
exclude_injected?: Array<{ entry_id: string; revision: integer }>;
```

- **Neutral.** The list states a fact the caller owns — *I hold entry X at revision N* — and nothing about the host. It names no cache, snapshot, prefix, token count or budget.
- **Exact match, MUST exclude.** An entry is excluded from the returned packet's `entries` when, and only when, its `entry_id` is in the list **and** the revision the assembler would have injected equals the listed `revision`. A matching pair MUST be excluded; a host that returns it is non-conformant.
- **Stale is not excluded.** If the assembler's candidate for `entry_id` is at any other revision, the entry is injected as if it were not listed: the caller holds an outdated copy and needs the current one. There is no partial match and no "exclude anyway".
- **Packet shape unchanged.** `AssemblePacket` gains no member: no "excluded" echo, no count, no revision list. The caller already knows what it asked to exclude; a host that could not honour a pair simply returns the entry.
- **Scope and authorization unchanged.** The list never widens scope, never names an entry outside `scope`, and grants no visibility. An `entry_id` in the list that the caller may not read, that is outside scope, or that does not exist produces nothing: it is not injected and not reported. Authorization, disclosure and `Scope.cognition` projection run exactly as today; exclusion applies only to which authorized entries become packet `entries`.
- **Shape validation only.** `entry_id` non-empty, `revision` an integer `>= 0` representable exactly. A repeated `entry_id` with the same `revision` is harmless; a repeated `entry_id` with different revisions is `INVALID_INPUT`, because the caller cannot hold one entry at two revisions.
- **No capability.** The member is an additive optional baseline field. A host that does not implement it ignores it and returns the entry, which is the safe direction: the caller gets more context, never less.

**What stays product-local.** `snapshot_state`, `dirty_overlay`, `base_snapshot_ref`, KV-cache state and prefixes, token budgeting, and packet caching are host-internal mechanisms. Whether a host uses `exclude_injected` to protect a cache prefix is its own affair and never crosses the wire. No cache vocabulary enters any schema.

## Alternatives considered

- **A cache-shaped member (`cached_entries`, `kv_prefix_length`, `snapshot_state`).** Rejected. It asserts host state from a request, ties the wire to one reuse mechanism, and turns `AssembleRequest` into a compute carrier the wire-only boundary forbids.
- **Exclude by `entry_id` alone.** Rejected. It would suppress an entry the caller holds at a stale revision, so the model would keep reasoning from outdated content with no signal.
- **Exclude if the listed revision is `>=` the candidate's.** Rejected for the same reason in the other direction: it hides a host-side rollback or a lower current revision.
- **Echo the honoured list in `AssemblePacket`.** Rejected. It changes the packet shape for information the caller already has; the fallback of returning a stale entry is self-describing.
- **Put the list under `request.extensions.<namespace>`.** Rejected. Excluding already-held content is a cross-product need, and an extension member cannot be honoured by a host that does not know the product's namespace.
- **A new capability flag.** Rejected. The member is optional and its safe fallback is "ignore"; a flag would add negotiation for no protection.

## Acceptance criteria

- A request whose `exclude_injected` names the exact `(entry_id, revision)` of an in-scope authorized entry returns a packet whose `entries` omit it; the same request without the member returns it.
- A pair whose `revision` is one below or one above the candidate's returns the entry at the candidate's revision.
- `AssemblePacket` schema, `AssembleEntry` and `assemble-response.schema.json` are unchanged; the response carries no exclusion echo.
- A listed `entry_id` that is private to another viewer, outside scope or absent yields no entry and no error, and the `Scope.cognition` projection is identical to the request without the member.
- A list with one `entry_id` at two revisions returns `INVALID_INPUT`; a negative or non-integer `revision` returns `INVALID_INPUT`.
- No schema member named `cache`, `cached`, `kv_*`, `snapshot_state`, `dirty_overlay` or `base_snapshot_ref` exists on any assemble request or packet.

## Risks

- A caller that reports the wrong revision for what it holds silently gets a duplicate injection or, if it reports the current revision while holding older bytes, keeps stale content. The caller owns the accuracy of its own list.
- A host that ignores the member is conformant, so a caller cannot assume exclusion happened; it must treat a returned entry as authoritative over its local copy.
- Excluding an entry from `entries` does not remove it from the cognition projection or from `modules.placement`, so a caller that excludes an entry may still receive its current cognition. That is intended — the projection is a current view — but it means exclusion is not a byte-for-byte saving.
