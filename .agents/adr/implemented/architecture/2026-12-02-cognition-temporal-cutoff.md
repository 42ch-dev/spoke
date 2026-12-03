# ADR: Same-context `effective_at` upper bound as an AND predicate

Status: implemented — `CognitionFilter.effective_at.max` is an inclusive, typed-instant predicate that requires an exact assessment context
Date: 2026-12-02

## Problem

A caller reconstructing what a holder believed at a story moment needs only records whose `effective_at` is not after that moment. Every completed record carries `effective_at` (`.agents/specs/cognition/spoke-cognition-data-contract.md` §3), yet `CognitionFilter` had no time predicate, so the caller fetched the authorized set and discarded later records itself. That client-side cut wastes the authorized read, cannot be pinned into a cursor or reflection basis the way other selection inputs are, and is implemented differently by each product — strictly before, at-or-before, by `assessed_at` — so two hosts answer the same question differently.

The constraint that shapes the fix is already standing: cognition timestamps "are primarily ordered within an identified context … No historical IERS lookup or cross-context total order is implied" (`.agents/specs/cognition/spoke-cognition-data-contract.md` §1). A cutoff is an ordering claim, so it can be made inside one context and cannot be made across contexts without inventing the total order the family refuses to define.

## Decision

`CognitionFilter` gains one optional member:

```ts
interface CognitionFilter {
  // ...existing predicates
  effective_at?: { max: Timestamp };   // inclusive upper bound, same timestamp grammar as a record
}
```

The object is closed and `max` is required inside it.

- **AND predicate.** `effective_at.max` conjoins with every other predicate on the same record, inside the existing rule that all predicates AND on one record with the same holder, target and context. It narrows; it never widens, reorders or ranks. `max` is inclusive: a record whose `effective_at` equals the bound matches.
- **No default, no lower bound.** An omitted member means no cutoff. A lower bound is not part of this member; it would be its own optional member on the same object.
- **Same context only.** A filter carrying `effective_at` must carry an exact `assessment_context.context_id`; a fork predicate alone is not enough, and the omitted-`fork_id` wildcard is unchanged. A filter that carries the bound without an exact `context_id` rejects the whole request through the existing unsupported-requirement envelope — `invalid_input`, `details.reason = "unsupported_cognition_requirement"`, `details.field = "effective_at"`. No partial or unfiltered response is returned, and no host may honour the bound by narrowing the request to the caller's context.
- **Typed instant, preserved spelling.** The bound is compared as a typed instant, not as a string: offset and `Z` spellings, leap second and the following minute, and padded or truncated fractions compare by instant order. Rust revalidates a typed filter by serializing the original wire spelling and re-running the same raw four-digit grammar, so the re-check never sees a normalized UTC form and a raw year that UTC-normalizes past 9999 is still accepted.
- **Views.** The cutoff applies to both `current` and `recorded_at` selections. On `current` it applies to records before the injected policy selects, so a policy never sees a record past the bound. On `recorded_at` it applies to each `Content.cognition` entry as the other predicates do.
- **Composability.** Lineage and validity are record data, not filter inputs: no filter member selects on `supersedes_record_id`, `valid_from` or `valid_until`. The cutoff only decides which records are candidates, and the protocol does not evaluate whether a validity interval is in force.
- **Cursor and basis identity.** Cursor identity and `ReflectionBasis` bind the cognition filter, so a cutoff is pinned automatically. The identity keeps the supplied spelling rather than normalizing it: a changed bound, or an offset-equivalent respelling of the same instant, invalidates cursor reuse with `CURSOR_INVALID`, and a reflection pinned under one spelling is not listed under another. An absent member is never synthesized, so a filter that never carried the member serializes byte-identically.
- **Visibility unchanged.** Authorization and disclosure precede selection. The cutoff narrows an already-authorized set and grants nothing; a record the caller may not read is never returned because it is before the bound.
- **Projection.** A record excluded only by the cutoff still suppresses a `no_record` item, because that item follows only an exactly addressed source key with no source record at all before optional predicates.

## Conformance

- `cognitionRecordMatchesFilter` / `cognition_record_matches_filter` returns `true` for a record whose `effective_at` equals `max` and `false` for one after it; the result ANDs with an existing predicate on the same record.
- The closed filter grammar accepts `{assessment_context: {context_id}, effective_at: {max}}`, `{assessment_context: {context_id, fork_id: {eq}}, effective_at: {max}}` and `{assessment_context: {context_id, fork_id: {absent: true}}, effective_at: {max}}`. A bound without an exact `context_id` is a typed filter-grammar failure reported at `effective_at`; a bound that fails the strict timestamp grammar is the raw wire grammar's failure reported at `effective_at.max`. On a served selection both answer `invalid_input` with `details.reason = "unsupported_cognition_requirement"` and the field preserved, and the selection root's own path is kept when the filter is nested.
- Offset-equivalent spellings select the same records, and a raw four-digit year whose UTC instant crosses the year-10000 boundary is accepted because the re-check sees the original spelling rather than a normalized `+10000` form.
- A no-cursor Memory list or recall under a cutoff excludes later sources by the predicate, and a cursor or reflection basis answers `CURSOR_INVALID` or a changed `state_digest` when the bound or its spelling moves; unchanged pins resume.
- A filter without `effective_at` produces byte-identical selections, cursors and `state_digest` values; `source_set_digest` stays record id plus revision.
- A current-view policy sees only records at or before the bound, and an exactly addressed post-bound-only source yields an empty projection rather than `no_record`.

## Alternatives considered

- **Cut in the client after an unfiltered read.** Rejected. It cannot be pinned into cursors, so a page can shift under a concurrent write; it reads more than it needs; and every product chooses its own boundary rule.
- **A cross-context cutoff.** Rejected. It requires a total order across contexts that the family explicitly does not define, and cognition time may be fictional per context, so two contexts' `effective_at` values are not commensurable.
- **Silently ignore the cutoff when `context_id` is omitted.** Rejected. The family forbids silent stripping, ignored conjunction, partial response and unfiltered fallback; an ignored bound is an unfiltered answer to a bounded question.
- **Cut on `assessed_at`.** Rejected as the default. `assessed_at` is when the assessor estimated, not when the record applies; a story-moment reconstruction needs the latter. An `assessed_at` cutoff is a different question and would be its own optional member if required.
- **A range object with `min` and `max` mirroring `QRange`.** Rejected. `QRange` requires at least one bound because a `q` filter is a selection over a distribution; the time cutoff has one confirmed need, and a lower bound would be a separate optional member rather than a required-partner of this one.
- **Fold the cutoff into `assessment_context` as a context-level parameter.** Rejected. `assessment_context` is part of target identity; adding a bound there would change what a target *is* rather than which records are *selected*.
- **Normalize the bound before binding it into cursors and the reflection basis.** Rejected. Normalization would silently make two caller-visible spellings the same identity, which hides a changed request instead of invalidating a stale cursor; preserving the typed spelling keeps each supplied request one identity.

## Consequences

- Callers stop re-reading the authorized set to discard later records, and a bounded question becomes a pinned, cursor-safe selection instead of a product convention.
- Callers that today rely on a product-private cutoff under `Scope.extensions` must move to the protocol member to gain cursor pinning; until they do, two cutoff paths coexist. The cost is borne by each product's migration.
- Inclusive `max` with equal timestamps means a record at the exact story moment is included; a product wanting "strictly before" must bind a moment epsilon earlier, because the protocol adds no second comparison mode.
- Because the cutoff applies before current-view policy, a policy that needs the full record set to choose cannot be combined with a cutoff in one selection; the caller makes two selections.
- Spelling-preserving identity makes an offset-equivalent respelling a different selection identity. That is deliberate — a cursor never silently resumes over a request the caller did not send — and consumers that generate bounds from local time must keep their serialization stable between pages.
- Normative pages: `.agents/specs/cognition/spoke-cognition-data-contract.md` §5.1 for the predicate and §7 for cursor and reflection identity; the consumer contract states the served-surface envelope paths.
