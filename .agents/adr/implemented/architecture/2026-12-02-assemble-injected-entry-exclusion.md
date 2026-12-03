# ADR: Capability-gated exact `(entry_id, revision)` exclusion of injected entries in `AssembleRequest`

Status: implemented — `AssembleRequest.exclude_injected`, the `spoke-assemble-exclusion` capability flag, and the capability-gated `AssembleEntry.revision` are part of the wire and Connect serving surfaces
Date: 2026-12-02

## Problem

A conversational product assembles context on every turn. Much of what the previous packet held is still in the model's context window, so re-injecting it is waste. `AssembleRequest` has no way to say "I already have these" (`schemas/ops/assemble-request.schema.json`; `.agents/specs/protocol/spoke-ops.md` § Per-operation contract, `assemble`), so each product solves it privately — under `request.extensions.<namespace>`, or by narrowing `scope.entry_ids` itself — and no host can honour the request generically.

A second gap sits on the response side. An `AssembleEntry` is `{entry_id, entry_type, canonical_name, snippet?}` (`.agents/specs/protocol/spoke-data-model.md` lines 808–817) and carries no `revision`. A caller that wants to exclude an entry next turn must know the revision it was injected at, and today nothing tells it.

The hazard is the obvious shortcut: describe *what the caller already holds* in terms of the host's cache. A "cached entries", "kv_prefix" or "snapshot_state" member would tie a wire request to one host's internal reuse machinery, would let a request assert host state it cannot know, and would make `AssembleRequest` a carrier for a product-local optimization. The standing boundary is that `assemble` is wire-only and carries no compute semantics (`spoke-ops.md` § assemble wire-only boundary).

Mindcore's public gap record at commit `6adc565a` plans re-presentation inputs such as a watermark and host-state inputs for its own frame tool (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). That is a product mechanism and not a requirement for this request.

A third hazard appears once the member exists on a baseline request: a host that ignores it is indistinguishable from one that honoured it, because both return a valid packet. An optional member with a silent-ignore fallback makes "excluded" a hope.

## Decision

**Capability.** An optional flag `spoke-assemble-exclusion`, declared in `HostCapabilityManifest.capabilities` and negotiated by exact membership like `spoke-history`. It does not raise baseline conformance: a host that never declares it is exactly as conformant as today.

**Request member.** Add one optional member to `AssembleRequest`:

```ts
exclude_injected?: Array<{ entry_id: string; revision: integer }>;
```

- **Neutral.** The list states a fact the caller owns — *I hold entry X at revision N* — and nothing about the host. It names no cache, snapshot, prefix, token count or budget.
- **Exact match, per pair.** Each `(entry_id, revision)` pair is evaluated independently. An entry is excluded from the returned packet's `entries` when, and only when, its `entry_id` appears in a pair **and** the revision the assembler would have injected equals that pair's `revision`.
- **Stale is not excluded.** If the assembler's candidate for `entry_id` is at any other revision, the entry is injected as if it were not listed: the caller holds an outdated copy and needs the current one. There is no partial match and no "exclude anyway".
- **Several pairs per entry are allowed.** A caller accumulates pairs across turns, so the same `entry_id` may appear at several revisions. Each pair is compared on its own; a stale pair is a no-op and never affects the outcome of another pair. Repeated pairs are valid input. At most one revision value per `entry_id` can equal the current candidate; duplicate identical pairs may both match and produce the same outcome.

**Dispatch rule.** A request whose `exclude_injected` is present and non-empty requires negotiated `spoke-assemble-exclusion`. Without it, Connect refuses with the existing `capability_missing` branch before invoking the handler and without side effects, following the payload-dependent requirement pattern the cognition family already uses (`.agents/specs/cognition/spoke-cognition-consumer-contract.md` §2.1). There is no silent-ignore fallback. An absent or empty list declares no requirement and behaves exactly as today.

**Response member.** When `spoke-assemble-exclusion` is negotiated, every `AssembleEntry` in the returned packet carries `revision: integer` — the revision at which the host injected it. This is what lets a caller build its next exclusion list from the packets it has received instead of guessing. When neither `spoke-assemble-exclusion` nor `spoke-knowledge-view` is negotiated, the `AssembleEntry` shape is unchanged and `revision` is absent; the composition table below is the single authority for which members appear.

`AssemblePacket` itself gains no member: no "excluded" echo, no count, no honoured-list. Every returned entry is one the host did not exclude, so an echo would repeat what the packet already shows. A host that returns a stale entry thereby tells the caller it is current.

**Composition with knowledge views.** `2026-12-02-knowledge-view-levels-and-hydration.md` adds the same `revision` member to `AssembleEntry` under `spoke-knowledge-view`, plus view fields. The two capabilities compose by one rule per member:

| `AssembleEntry` member | Present when |
|---|---|
| `revision` | Either `spoke-assemble-exclusion` or `spoke-knowledge-view` is negotiated; set once |
| `summary`, `layers`, `outline` | Only when the request carries `knowledge_view` and `spoke-knowledge-view` is negotiated |

A packet is byte-identical to today's only when neither capability is negotiated and no view is requested. A host serving both capabilities produces one packet that is conformant under both records.

**Scope and authorization unchanged.** The list never widens scope, never names an entry outside `scope`, and grants no visibility. An `entry_id` in the list that the caller may not read, that is outside scope, or that does not exist produces nothing: it is not injected and not reported. Authorization, disclosure and `Scope.cognition` projection run exactly as today; exclusion applies only to which authorized entries become packet `entries`. The returned `revision` is the entry's own stored revision and discloses nothing beyond what a `get` of the same entry would return to the same caller.

**Shape validation.** `entry_id` non-empty, `revision` an integer `>= 0` representable exactly. Nothing else about the list is rejected: repeated `entry_id` values at equal or different revisions are ordinary input.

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

## Verified behavior

- A host without negotiated `spoke-assemble-exclusion` refuses a request carrying a non-empty `exclude_injected` with `capability_missing` before the handler runs and without side effects; the same request with the member absent or `[]` succeeds as today, and its `AssembleEntry` items carry no `revision` when `spoke-knowledge-view` is not negotiated either.
- On a host with the flag, a request whose `exclude_injected` names the exact `(entry_id, revision)` of an in-scope authorized entry returns a packet whose `entries` omit it; the same request without the member returns it. A host with the flag that returns an exact pair is non-conformant.
- With the flag negotiated, every returned `AssembleEntry` carries `revision` equal to the revision the host injected, whether or not the request carried `exclude_injected`; a caller using those values as the next turn's `exclude_injected` observes every unchanged entry excluded.
- A list containing one `entry_id` at revisions 3 and 4, where the current candidate is at 4, returns no entry for that `entry_id`; with the candidate at 5 it returns the entry at 5; a list containing the same pair twice behaves exactly as the list containing it once.
- A list carrying revisions from three consecutive prior packets excludes every entry whose current revision is among them and returns every entry that has moved past all of them, each with its current `revision`.
- A pair whose `revision` is one below or one above the candidate's returns the entry at the candidate's revision, and the returned `revision` is that candidate's.
- `AssemblePacket` schema and `assemble-response.schema.json` are unchanged; the response carries no exclusion echo; the only `AssembleEntry` change is the capability-gated optional `revision`.
- A packet from a host with both `spoke-assemble-exclusion` and `spoke-knowledge-view` negotiated carries `revision` once on every entry and `summary`/`layers`/`outline` only when `knowledge_view` was requested; a packet from a host with neither negotiated carries none of these members and is byte-identical to today's.
- A listed `entry_id` that is private to another viewer, outside scope or absent yields no entry and no error, and the `Scope.cognition` projection is identical to the request without the member.
- A negative or non-integer `revision` returns `INVALID_INPUT`; a repeated `entry_id` at any revisions does not.
- No schema member named `cache`, `cached`, `kv_*`, `snapshot_state`, `dirty_overlay` or `base_snapshot_ref` exists on any assemble request or packet.

## Consequences

- Baseline `assemble` requests and packets are unchanged. A request with a non-empty `exclude_injected` and no negotiated `spoke-assemble-exclusion` is refused before the handler, so no host silently ignores the list.
- Callers that negotiate the capability receive one `revision` per returned entry and can build the next turn's exclusion list from the packet they already hold.
- The request carries one pair per injected entry and revision; callers prune pairs for content they no longer hold. The host evaluates pairs independently and never depends on list length for correctness.
- TypeScript and Rust Connect serve the same shape-first gate, admission/narrowing, exact-pair exclusion, revision composition and refusal codes; direct operations builders apply the same ordering and capability rules.
- Exclusion affects packet `entries` only. Cognition projection and module placement remain current views, so an excluded entry can still contribute cognition.

## Risks

- A caller that reports a revision it does not actually hold silently keeps an entry out of the packet. The returned `revision` removes the guessing but not the caller's duty to track what it holds; an accumulated list makes a wrong exclusion more likely, not less, so a caller should prune pairs for content it has dropped.
- An accumulated list grows with every turn until the caller prunes it. The host evaluates each pair independently and never depends on list length for correctness, but the request carries the bytes.
- Excluding an entry from `entries` does not remove it from the cognition projection or from `modules.placement`, so a caller that excludes an entry may still receive its current cognition. That is intended — the projection is a current view — but it means exclusion is not a byte-for-byte saving.
- The capability name is `spoke-assemble-exclusion`; consumers negotiate exact membership. The decision is the capability gate, the per-pair exact-match rule and the returned `revision`.
