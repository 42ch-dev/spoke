# ADR: Revision listing and diff as extensions of `spoke-history`

Status: proposed — the list and diff operations are designed; `spoke-history` today serves only exact-revision get and prune
Date: 2026-12-02

## Problem

`spoke-history` answers one question: what was this entity at revision *n* (`.agents/specs/protocol/spoke-history.md` § Connect operations and gates). A caller that wants to review how an entry changed must already know which revisions exist and must fetch each one, then diff them itself. Mindcore's public gap record at commit `6adc565a` names the same absence — "no listing, no diff, no attribution" — and fills it with product tools (https://github.com/42ch-dev/mindcore/blob/6adc565a/.agents/adr/proposed/architecture/2026-11-27-spoke-knowledge-protocol-gaps.md). That is evidence of a shared need, not a requirement to copy its receivers.

The decision the gap forces is where the answer lives. A second capability such as `spoke-knowledge-history` would give history two negotiation surfaces, two refusal vocabularies and two retention models for the same checkpoints, and would let a host advertise one without the other while both read the same store.

## Proposal

Extend `spoke-history` in place. No new capability, port family or dispatch family.

**Operations.** Two read-only Connect operations join the existing two, gated by the same exact negotiated membership in `spoke-history`:

| Operation | Required members | Optional members | Success value |
|---|---|---|---|
| `history.revisions.list` | `entity_kind`, `entity_id` | `scope`, `extensions`, `limit`, `cursor` | `{ revisions: [{ revision, created_at? }], floor_revision, next_cursor? }` |
| `history.revisions.diff` | `entity_kind`, `entity_id`, `from_revision`, `to_revision` | `scope`, `extensions` | `{ from_revision, to_revision, operations: JSON Patch operation[] }` |

`HistoryPort` gains `list_history_revisions(principal, scope, entity_kind, entity_id, limit, cursor?)` and `diff_history_revisions(principal, scope, entity_kind, entity_id, from_revision, to_revision)`. The service keeps ownership of peer admission, effective-scope resolution and the `HISTORY_ENTITY_UNSUPPORTED` probe, exactly as for get.

**List is bounded.** Every list response is one finite page:

- `limit` is a positive integer with a protocol-declared maximum (proposed 1000). An omitted `limit` uses a declared default (proposed 100). A `limit` above the maximum refuses with `INVALID_INPUT`; it is never silently clamped.
- `revisions` holds at most `limit` entries, ascending, each `>= floor_revision`, and only revisions the provider can reconstruct are listed; a page is never padded with unreachable revisions.
- `cursor` is opaque and binds `(effective scope, entity_kind, entity_id, limit)` plus the last returned revision. A cursor replayed against another entity, scope or `limit` returns `INVALID_INPUT`. A cursor is a position, not a snapshot: revisions written after the page was returned appear on later pages.
- `next_cursor` is present exactly when more reconstructable revisions exist above the last returned one; absent on the last page.
- `floor_revision` is the current retained floor, so a caller can tell a short page from a truncated history.

Enumeration of every derived revision between checkpoints is therefore never implied: a caller walks pages and stops when it chooses.

**Diff is one total, deterministic generator.** The diff is between the two complete stored entities as `history.revisions.get` would return them. It uses only three operation kinds — `add`, `remove`, `replace` — and never `move`, `copy` or `test`, so no operation carries a `from` path and every path is absolute. Array tail operations must still be applied in emitted order: each `add` or `remove` at an array index shifts the indices after it, which is exactly why the generator emits removals in descending and additions in ascending index order. For two decoded JSON values `a` (at `from_revision`) and `b` (at `to_revision`), the generator walks from root path `""`:

| Case at the current path | Emitted operations, in order |
|---|---|
| `a` and `b` have different JSON types, or both are scalars (null, boolean, number, string) and not equal | one `replace` with the current path and `value: b` |
| Both are scalars and equal | none |
| Both are objects | Take the sorted union of their keys. For each key in sorted order: a key missing from `b` emits `remove`; a key missing from `a` emits `add` with `value: b[key]`; a common key recurses at `path + "/" + escape(key)` |
| Both are arrays | Recurse index-by-index up to the common length, at `path + "/" + i`. If `b` is shorter, emit `remove` for each extra index of `a` in **descending** order. If `b` is longer, emit `add` for each extra index of `b` in **ascending** order with that element as `value` |

`escape` is RFC 6901 (`~` → `~0`, `/` → `~1`). Descending removal and ascending addition are what keep every index valid when the operations are applied in emitted order. Object member order inside any emitted `value` is irrelevant to byte identity because the whole `operations[]` is serialized as RFC 8785 canonical JSON; two providers diffing the same two revisions therefore produce identical bytes.

Examples:

| `a` | `b` | `operations` |
|---|---|---|
| `[1, 2]` | `[1, 3]` | `[{ "op": "replace", "path": "/1", "value": 3 }]` |
| `{ "a": { "x": 1, "y": 2 }, "b": 1 }` | `{ "a": { "x": 1, "z": 3 }, "c": 2 }` | `remove /a/y`, `add /a/z` (3), `remove /b`, `add /c` (2) |
| `[1, 2, 3]` | `[1]` | `remove /2`, `remove /1` |
| `[1]` | `[1, 2, 3]` | `add /1` (2), `add /2` (3) |
| `{}` | `[]` | `[{ "op": "replace", "path": "", "value": [] }]` |

The diff is over stored data only. It never re-derives cognition or other derived state (invariant 3 of the history spec), and it carries no attribution: who wrote a revision is not stored on a `RevisionSnapshot` and is not invented here.

**Retention floor.** A list reports the floor. A diff whose `from_revision` or `to_revision` is below the floor refuses with `HISTORY_TRUNCATED` and `details.floor_revision`; a revision at or above the floor that the provider declares unreconstructable refuses with `HISTORY_NOT_RETAINED` and `details.retention_reason`. `from_revision == to_revision` yields `operations: []`.

**Everything else is reused.** Open `entity_kind` with core `knowledge_entry` and `relation`; unsupported kinds refuse with `HISTORY_ENTITY_UNSUPPORTED` and are never routed approximately. Reads follow the selected entity's existing read and disclosure rules; a scope different from the admitted scope is `NOT_FOUND`; missing and non-disclosable entities are the same generic absence. Neither operation takes an idempotency key. `revision` values that a runtime cannot represent exactly refuse with `INVALID_INPUT`.

## Alternatives considered

- **A parallel `spoke-knowledge-history` capability.** Rejected. It splits one checkpoint store across two negotiation surfaces and two refusal vocabularies, and lets a host advertise listing without replay. The standing decision keeps history on one standalone port (`2026-11-22-spoke-history.md`).
- **Product tools only, as Mindcore does.** Rejected for the standard. Tools work inside one product; a peer needs a negotiated operation to learn that a host serves listing at all.
- **An unbounded list of every reconstructable revision.** Rejected. Derived revisions between checkpoints can outnumber checkpoints by any factor, so the response size is unbounded and a provider would have to reconstruct all of them before answering the first byte.
- **Offset pagination.** Rejected. An offset shifts when a prune raises the floor or a write appends a revision; a cursor that names the last returned revision is stable under both.
- **A JSON Patch generator that also emits `move` and `copy`.** Rejected. Those operations carry a `from` path whose validity depends on the operations emitted before them and on the document state at that point, so two providers that detect a move differently produce different patches, and a consumer cannot validate an operation's `from` without applying everything before it. Absolute-path `add`, `remove` and `replace` need no such dependency; only array index shifts remain, and the emitted order already handles those.
- **Emitting `test` operations as assertions.** Rejected. A diff of two stored revisions describes; it does not pre-verify a client-side state the provider never saw.
- **An LCS-style array diff that rewrites shifted elements.** Rejected. It is shorter but not total: tie-breaking depends on the algorithm, so two providers would legitimately differ. Index-wise recursion plus ordered tail operations is the smallest total rule.
- **A write-side change log with author attribution.** Rejected. Stored revisions do not carry an author, and adding one would change every `put` path and the `RevisionSnapshot` shape; a diff of stored bytes answers "what changed" without inventing "who changed it".
- **Return both snapshots and let the caller diff.** Rejected. It costs two full reads per comparison, and each caller's diff would differ in operation order, so two products would present different patches for one change.
- **Fold listing into `history.revisions.get` with a wildcard revision.** Rejected. It overloads a success shape that today is exactly one `RevisionSnapshot`, which both Connect ends validate.

## Acceptance criteria

- A host advertising `spoke-history` for a core kind answers list and diff; a host that serves no history refuses both with `op_unsupported` or `capability_missing` before invoking the handler and without side effects.
- For checkpoints `{1,3,5}`, `keep = 2` and a live row at revision 6, a list with `limit = 2` returns `revisions = [{2}, {3}]` (or `[{3}, {4}]` if revision 2 is a declared retention gap), `floor_revision = 2`, and a `next_cursor`; the same list with `limit = 100` returns every reconstructable revision from 2 to 5 with no `next_cursor`. A diff from 1 to 3 returns `HISTORY_TRUNCATED` with `details.floor_revision = 2`.
- A cursor issued for `(entity A, limit 2)` returns `INVALID_INPUT` when replayed against entity B or with `limit = 3`; `limit = 0`, `limit = -1` and `limit` above the declared maximum each return `INVALID_INPUT`.
- The generator returns exactly the operations in each row of the examples table, in the stated order, and applies cleanly to `a` to produce `b`; no emitted operation has `op` outside `add`, `remove`, `replace`.
- Two providers return byte-identical RFC 8785 `operations[]` for the same pair of revisions across TypeScript and Rust conformance vectors, including for a change inside `modules`, a change inside `extensions`, an object key containing `/` and `~`, and an array that both shrinks and changes an element.
- `from_revision == to_revision` returns `operations: []`; a reversed pair (`from > to`) returns `INVALID_INPUT`.
- An unsupported `entity_kind` returns `HISTORY_ENTITY_UNSUPPORTED` with the exact value; a different-scope request returns `NOT_FOUND` without invoking the port.
- No schema, capability or port named `spoke-knowledge-history` exists, and `history.revisions.get` and `prune` request and response schemas are unchanged.

## Risks

- Diff cost is proportional to entity size, and a KnowledgeEntry with a large `modules.cognition` or `body.attributes` yields a large patch. Index-wise array diffing turns a single insertion into a tail of `replace` operations. Providers may bound `operations[]` only by refusing explicitly, never by truncating silently.
- A page limit caps response size, not reconstruction cost: a provider still reconstructs the revisions on the page. Derived revisions are cheap only where a provider stores them; where it must rebuild, page latency grows with the distance from the last checkpoint.
- Without stored attribution a diff cannot say who made a change; a product needing that keeps it privately until a record justifies a write-side change.
