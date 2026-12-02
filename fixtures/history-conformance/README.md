# History conformance vectors

Provider-neutral conformance corpus for the optional `spoke-history`
capability (`spoke-history` wire contract), plus the runner contract that
consumes it. One JSON file per scenario; each case names the contract
section under test, its seeded state, the step under test, and the expected
observable.

One runner shares the corpus:

| Runner   | Location                                                                                                                                          | Executes                                                                                                                                              |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Loopback | `crates/spoke-connect/tests/history_conformance.rs` (`cargo +nightly test -p spoke-connect --features remote-adapter --test history_conformance`) | `surface: "wire"` cases through a real responder ↔ `RemoteAdapter` loopback; `surface: "service"` cases through `HistoryPortService::invoke` directly |

The runner's scripted `HistoryPort` is deliberately dumb: it replays the
seeded snapshot re-stamped to the reconstructable revision, applies the
contract §Checkpoints pruning rule to seeded checkpoint sets, enumerates
every reconstructable stored revision up to the newest checkpoint and
below the seeded `live_revision`, honours declared `retention_gaps`, and
models a `hidden` entity as the same generic absence as a missing one —
it enforces no connect-layer behavior. Capability
gating, admission, effective-scope resolution, decode, dedup and served
validation are therefore measured on the shipped `HistoryPortService`,
responder dispatch and `RemoteAdapter`, never on the fixture.

The TS loopback leg (`packages/spoke-connect-ts/tests/remote/history-face.test.ts`)
asserts the same serving matrix with direct cases; the canonical snapshot
vectors, the cursor `vectors` and the diff `vectors` are also re-checked
there for byte parity.

## Scenario files

| File                      | Cases | Purpose                                                                                                                                                                                                                                                                                              |
| ------------------------- | ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `canonical-snapshot.json` | 7     | Replay byte-identity: nested entity revision equals envelope revision, present-empty members survive, extensions round-trip, relation kind, stored timestamp spellings                                                                                                                               |
| `prune-floor.json`        | 7     | `{1,3,5}` + `keep=2` worked example, below-floor `HISTORY_TRUNCATED`, at-floor reconstruction, no-op prune (`keep ≥ count`), `keep=0` deleting every checkpoint and reporting a new floor                                                                                                            |
| `refusals.json`           | 9     | Capability gate without a port call, absent face, `INVALID_INPUT` matrix, `HISTORY_ENTITY_UNSUPPORTED`, `HISTORY_NOT_RETAINED`, scope-mismatch refusals                                                                                                                                              |
| `dedup-replay.json`       | 4     | §9.1 recorded-outcome replay, `IDEMPOTENCY_CONFLICT`, `RECEIPT_EXPIRED` after eviction, absent `idempotency_key`                                                                                                                                                                                     |
| `revision-list.json`      | 6     | Cursor `vectors` (canonical encode/decode including the `2^53` endpoint, rebinding, byte cap) plus the ADR `{1,3,5}` `keep=2` + live-row-6 worked pagination (`[2,3]` then `[4,5]`, wide page `[2,3,4,5]`), cursor rebinding refusal, floor reporting and a positional-scope refusal                 |
| `revision-diff.json`      | 9     | Generator `vectors` (every ADR example, RFC 6901 escaping, extensions/modules, equal ranges) plus below-floor, declared in-range retention-gap, unsupported-kind, missing/hidden, reversed-range and scope refusals, the complete stored-entity `2^53` endpoint diff, and a positional-scope refusal |

`revision-list.json` and `revision-diff.json` carry both arrays: `vectors`
are the language-neutral pure-helper corpus (cursor encode/decode and
diff generation, asserted byte-for-byte by the TypeScript and Rust
helpers), while `cases` are the loopback/service scenarios below. Files
without `cases` are not scenario files.

Totals: 41 cases — 31 wire, 10 service.

## Case envelope

```json
{
  "id": "unique-case-id",
  "invariant": "contract section anchor (e.g. §RevisionSnapshot, §9.1)",
  "surface": "wire | service",
  "outcome": "identical",
  "what": "one line naming the observable",
  "input": {
    "entities": [
      {
        "entity_kind": "knowledge_entry",
        "entity_id": "ke_1",
        "checkpoints": [1, 3, 5],
        "live_revision": 6,
        "retention_gaps": [4],
        "hidden": false,
        "stored_snapshot": { "...": "RevisionSnapshot wire object" }
      }
    ],
    "client_capabilities": ["spoke-history"],
    "history_face": true,
    "dedup_capacity": 1024
  },
  "setup": [{ "op": "history.revisions.prune", "request": {} }],
  "op": "history.revisions.get",
  "request": { "entity_kind": "...", "entity_id": "...", "revision": 0 },
  "expect": { "...": "see below" },
  "then": [{ "op": "history.revisions.get", "request": {}, "expect": {} }],
  "requires": ["declarative precondition"]
}
```

- `input.entities[]` seeds the scripted provider: `checkpoints` is the
  retained checkpoint set `C` (sorted oldest→newest), `stored_snapshot` is
  the `RevisionSnapshot` wire object the provider replays (re-stamped to
  the reconstructable revision for revisions without their own checkpoint).
  The optional `live_revision` is the entity's head (never listed as a
  historical revision), `retention_gaps` are in-range revisions the
  provider explicitly cannot reconstruct, and `hidden: true` marks an
  existing entity whose reads answer the same detail-free `NOT_FOUND` as a
  missing one.
- `input.client_capabilities` overrides the dialing manifest's
  `capabilities` (default `["spoke-baseline", "spoke-history"]`); the host
  always advertises `["spoke-baseline", "spoke-history"]`.
- `input.history_face: false` dials a responder whose ports composite has
  no history service (the documented dispatch-deny branch).
- `input.dedup_capacity` injects a bounded `InMemoryHistoryDedupStore`.
- `surface: "service"` runs the steps through `HistoryPortService::invoke`
  instead of a dialed session (for requests the typed client cannot emit,
  like an absent `idempotency_key`).
- `setup` steps execute first and assume success unless they carry their
  own `expect`; `then` steps execute after the op under test. A `then`
  step's `expect.provider_calls` asserts the cumulative provider call
  count, which is how "replay without a second port call" is measured.
- `expect` vocabulary (closed):
  - `error_code` — a `SpokeRejectCode` name from the refusal vocabulary,
    or the dispatch-layer `capability_missing` / `op_unsupported` wire
    codes (asserted on the client as `CAPABILITY_PORT_MISSING` with
    `details.wire_code`).
  - `details` — object that must be contained in the reject `details`.
  - `no_details` — `true` asserts the reject carries no distinguishing
    details (absent or empty), e.g. the generic `NOT_FOUND` for a missing
    and for a hidden entity.
  - `success` — the step returns a success payload; the observed shape is
    `{ "snapshot": <RevisionSnapshot> }` for get and
    `{ "deleted": n, "floor_revision": n | null }` for prune.
  - `state` — `{ "path": "dotted.path[0]", "equals": <json> }` equality
    assertions against the success value.
  - `present` — dotted paths that must exist, including explicitly empty
    members (the wire-presence rule).
  - `absent` — dotted paths that must not exist (e.g. the last page's
    `next_cursor`).
  - `canonical_equal` — `{ "path": "...", "from": "stored_snapshot" }`:
    RFC 8785 canonical bytes of the response member must equal the
    canonical bytes of the seeded `stored_snapshot`.
  - `provider_calls` — the cumulative scripted-port call count.
- `requires` — declarative preconditions; not assertions.
