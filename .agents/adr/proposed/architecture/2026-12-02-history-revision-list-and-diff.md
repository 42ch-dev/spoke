# ADR: Revision listing and diff as extensions of `spoke-history`

Status: proposed — the list and diff operations are designed; `spoke-history` today serves only exact-revision get and prune
Date: 2026-12-02

## Problem

`spoke-history` answers one question: what was this entity at revision *n* (`.agents/specs/protocol/spoke-history.md` § Connect operations and gates). A caller that wants to review how an entry changed must already know which revisions exist and must fetch each one, then diff them itself. Mindcore's public gap record at commit `6adc565a` names the same absence — "no listing, no diff, no attribution" — and fills it with product tools (`2026-11-27-spoke-knowledge-protocol-gaps.md` in that repository). That is evidence of a shared need, not a requirement to copy its receivers.

The decision the gap forces is where the answer lives. A second capability such as `spoke-knowledge-history` would give history two negotiation surfaces, two refusal vocabularies and two retention models for the same checkpoints, and would let a host advertise one without the other while both read the same store.

## Proposal

Extend `spoke-history` in place. No new capability, port family or dispatch family.

**Operations.** Two read-only Connect operations join the existing two, gated by the same exact negotiated membership in `spoke-history`:

| Operation | Required members | Success value |
|---|---|---|
| `history.revisions.list` | `entity_kind`, `entity_id`; optional `scope`, `extensions` | `{ revisions: [{ revision, created_at? }], floor_revision, next_cursor? }` |
| `history.revisions.diff` | `entity_kind`, `entity_id`, `from_revision`, `to_revision`; optional `scope`, `extensions` | `{ from_revision, to_revision, operations: JSON Patch operation[] }` |

`HistoryPort` gains `list_history_revisions(principal, scope, entity_kind, entity_id, cursor?)` and `diff_history_revisions(principal, scope, entity_kind, entity_id, from_revision, to_revision)`. The service keeps ownership of peer admission, effective-scope resolution and the `HISTORY_ENTITY_UNSUPPORTED` probe, exactly as for get.

**List.** Revisions are returned ascending, each `>= 0`, and only revisions the provider can reconstruct are listed; a list is never padded with unreachable revisions. Revisions below the retained floor are not listed and `floor_revision` reports the boundary. Pagination is cursor-based and the cursor binds `(scope, entity_kind, entity_id)` so a cursor cannot be replayed against another entity. `created_at` is optional because `StoredTimestamp` on a replayed snapshot may be absent.

**Diff.** The diff is between the two complete stored entities as `history.revisions.get` would return them. It is deterministic and canonical:

1. Both snapshots are serialized to RFC 8785 canonical JSON, as replay already requires (`spoke-history.md` § `RevisionSnapshot`).
2. Operations are a JSON Patch (RFC 6902) `operations[]` computed over the canonical documents with object members visited in canonical (sorted) order and array positions in index order.
3. Two providers diffing the same two revisions produce identical `operations[]` bytes.

The diff is over stored data only. It never re-derives cognition or other derived state (invariant 3 of the history spec), and it carries no attribution: who wrote a revision is not stored on a `RevisionSnapshot` and is not invented here.

**Retention floor.** A list reports the floor. A diff whose `from_revision` or `to_revision` is below the floor refuses with `HISTORY_TRUNCATED` and `details.floor_revision`; a revision at or above the floor that the provider declares unreconstructable refuses with `HISTORY_NOT_RETAINED` and `details.retention_reason`. `from_revision == to_revision` yields `operations: []`.

**Everything else is reused.** Open `entity_kind` with core `knowledge_entry` and `relation`; unsupported kinds refuse with `HISTORY_ENTITY_UNSUPPORTED` and are never routed approximately. Reads follow the selected entity's existing read and disclosure rules; a scope different from the admitted scope is `NOT_FOUND`; missing and non-disclosable entities are the same generic absence. Neither operation takes an idempotency key. `revision` values that a runtime cannot represent exactly refuse with `INVALID_INPUT`.

## Alternatives considered

- **A parallel `spoke-knowledge-history` capability.** Rejected. It splits one checkpoint store across two negotiation surfaces and two refusal vocabularies, and lets a host advertise listing without replay. The standing decision keeps history on one standalone port (`2026-11-22-spoke-history.md`).
- **Product tools only, as Mindcore does.** Rejected for the standard. Tools work inside one product; a peer needs a negotiated operation to learn that a host serves listing at all.
- **A write-side change log with author attribution.** Rejected. Stored revisions do not carry an author, and adding one would change every `put` path and the `RevisionSnapshot` shape; a diff of stored bytes answers "what changed" without inventing "who changed it".
- **Return both snapshots and let the caller diff.** Rejected. It costs two full reads per comparison, and each caller's diff would differ in operation order, so two products would present different patches for one change.
- **A bespoke diff format instead of JSON Patch.** Rejected. RFC 6902 over canonical JSON is already the vocabulary `MindDelta` borrows its pointer grammar from (RFC 6901), and a second format would need its own consumers.
- **Fold listing into `history.revisions.get` with a wildcard revision.** Rejected. It overloads a success shape that today is exactly one `RevisionSnapshot`, which both Connect ends validate.

## Acceptance criteria

- A host advertising `spoke-history` for a core kind answers list and diff; a host that serves no history refuses both with `op_unsupported` or `capability_missing` before invoking the handler and without side effects.
- For checkpoints `{1,3,5}` and `keep = 2`, list returns revisions `>= 2` ascending with `floor_revision = 2`; a diff from 1 to 3 returns `HISTORY_TRUNCATED` with `details.floor_revision = 2`.
- Two providers return byte-identical `operations[]` for the same pair of revisions across TypeScript and Rust conformance vectors, including for a change inside `modules` and inside `extensions`.
- `from_revision == to_revision` returns `operations: []`; a reversed pair (`from > to`) returns `INVALID_INPUT`.
- An unsupported `entity_kind` returns `HISTORY_ENTITY_UNSUPPORTED` with the exact value; a different-scope request returns `NOT_FOUND` without invoking the port.
- No schema, capability or port named `spoke-knowledge-history` exists, and `history.revisions.get` and `prune` request and response schemas are unchanged.

## Risks

- Diff cost is proportional to entity size, and a KnowledgeEntry with a large `modules.cognition` or `body.attributes` yields a large patch. Providers may bound `operations[]` only by refusing explicitly, never by truncating silently.
- Listing every reconstructable revision can be long for an entity with many derived revisions between checkpoints; the cursor bounds a page, not the total.
- Without stored attribution a diff cannot say who made a change; a product needing that keeps it privately until a record justifies a write-side change.
