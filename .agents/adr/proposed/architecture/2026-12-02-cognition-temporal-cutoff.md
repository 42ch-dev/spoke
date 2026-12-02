# ADR: Same-context `effective_at` upper bound as an AND predicate

Status: proposed — the filter member and its single-context refusal are designed; the filter grammar, validators and selection helpers do not implement them yet
Date: 2026-12-02

## Problem

A caller reconstructing what a holder believed at a story moment needs only records whose `effective_at` is not after that moment. Every completed record carries `effective_at` (`.agents/specs/cognition/spoke-cognition-data-contract.md` lines 145–160), yet `CognitionFilter` has no time predicate (lines 318–332), so the caller fetches the authorized set and discards later records itself. That client-side cut has three defects: it wastes the authorized read, it cannot be pinned into a cursor or reflection basis the way other selection inputs are, and each product cuts differently — strictly before, at-or-before, by `assessed_at` — so two hosts answer the same question differently.

The constraint that shapes any fix is already standing: "cognition timestamps … are primarily ordered within an identified context … No … cross-context total order is implied" (data contract line 35). A cutoff is an ordering claim, so it can be made inside one context and cannot be made across contexts without inventing the total order the family refuses to define.

## Proposal

Add one optional member to `CognitionFilter`:

```ts
interface CognitionFilter {
  // ...existing predicates
  effective_at?: { max: Timestamp };   // inclusive upper bound; RFC 3339, same grammar as record effective_at
}
```

- **AND predicate.** `effective_at.max` conjoins with every other predicate on the same record, inside the existing "all predicates AND on one record with the same holder/target/context" rule (data contract line 339). It narrows; it never widens, reorders or ranks. `max` is inclusive: a record whose `effective_at` equals the bound matches.
- **No default, no lower bound.** An omitted member means no cutoff. A lower bound is not added because no requirement names one; if one appears it is an additive optional member on the same object.
- **Same context only.** A filter carrying `effective_at` MUST carry an exact `assessment_context.context_id`. Omitted `fork_id` keeps its existing wildcard (line 341). A filter that carries the cutoff without an exact `context_id` rejects the whole request through the existing unsupported-requirement envelope: `invalid_input`, `details.reason = "unsupported_cognition_requirement"`, `details.field` = the carrier-relative path to `effective_at` (consumer contract §2.2). No partial or unfiltered response is returned.
- **Views.** The cutoff is valid for both `current` and `recorded_at` selections. On `current`, it applies to records before the injected policy selects, so a policy never sees a record past the bound. On `recorded_at`, it applies to each `Content.cognition` entry as today's predicates do (data contract §7 step 2).
- **Composability.** The cutoff ANDs with the validity-interval data of `2026-12-02-cognition-supersession-and-scope.md` only in the sense that both are filter inputs on the same records; the protocol does not evaluate whether a validity interval is in force.
- **Cursor and basis.** Because cursor identity and `ReflectionBasis` bind the canonical filter (data contract §7 steps 5–6), a cutoff is pinned automatically; a changed bound invalidates cursor reuse with `CURSOR_INVALID`.
- **Visibility unchanged.** Authorization and disclosure precede selection (consumer contract § Invariants). The cutoff narrows an already-authorized set and grants nothing; a record the caller may not read is never returned because it is before the bound.

## Alternatives considered

- **Cut in the client after an unfiltered read.** Rejected. It cannot be pinned into cursors, so a page can shift under a concurrent write; it reads more than it needs; and every product chooses its own boundary rule.
- **A cross-context cutoff.** Rejected. It requires a total order across contexts that the family explicitly does not define (data contract line 35), and cognition time may be fictional per context, so two contexts' `effective_at` values are not commensurable.
- **Silently ignore the cutoff when `context_id` is omitted.** Rejected. The family forbids "silent stripping, ignored conjunction, partial response or unfiltered fallback" (consumer contract §2.2); an ignored bound is an unfiltered answer to a bounded question.
- **Cut on `assessed_at`.** Rejected as the default. `assessed_at` is when the assessor estimated, not when the record applies; a story-moment reconstruction needs the latter. An `assessed_at` cutoff is a different question and would be its own optional member if required.
- **A range object with `min` and `max` mirroring `QRange`.** Rejected for now. `QRange` requires at least one bound because a `q` filter is a selection over a distribution; a time cutoff today has one confirmed need. Adding `min` later is additive.
- **Fold the cutoff into `assessment_context` as a context-level parameter.** Rejected. `assessment_context` is part of target identity (line 62); adding a bound there would change what a target *is* rather than which records are *selected*.

## Acceptance criteria

- `cognitionRecordMatchesFilter` returns `true` for a record whose `effective_at` equals `max`, and `false` for one after it; the result ANDs with an existing `category` predicate on the same record.
- `validateCognitionFilter` accepts `{ context_id, effective_at: { max } }` and `{ context_id, fork_id: { eq }, effective_at: { max } }`; `assertSupportedCognitionSelection` rejects `{ effective_at: { max } }` without `context_id` with `details.reason = "unsupported_cognition_requirement"` and `details.field` naming `effective_at`, and rejects a malformed timestamp with `invalid_input`.
- A Memory list whose `cognition_filter` carries a cutoff is served under negotiated `spoke-cognition`, and the returned cursor is refused with `CURSOR_INVALID` when the bound changes.
- A filter without `effective_at` produces byte-identical selections, cursors and `state_digest` values to the current implementation.
- Visibility tests show a private record before the bound is still excluded for a viewer without disclosure.

## Risks

- Callers who today rely on a product-private cutoff under `Scope.extensions` must move to the protocol member to gain cursor pinning; until they do, two cutoff paths coexist. The cost is borne by each product's migration.
- Inclusive `max` with equal timestamps means a record at the exact story moment is included; a product wanting "strictly before" must bind a moment epsilon earlier, because the protocol will not add a second comparison mode.
- Because the cutoff applies before current-view policy, a policy that needs to see the full record set to choose cannot be combined with a cutoff in one selection; the caller makes two selections.
