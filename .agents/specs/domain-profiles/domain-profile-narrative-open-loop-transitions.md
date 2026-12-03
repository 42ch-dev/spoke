# Domain Profile — OpenLoop status transitions

Status: normative. The pure one-way status predicate and non-mutating transition helpers for `OpenLoop` and `DyadicOpenLoop`, with exactly three allowed open-to-terminal edges.

## Scope

This profile defines `isOpenLoopStatusTransition` / `open_loop_status_transition`, `transitionOpenLoopStatus` / `transition_open_loop_status`, the refusal vocabulary, the shared 16-pair matrix and the TypeScript/Rust parity contract.

Out of scope: deciding that a loop should close, recall, ranking, automatic transitions, product inference, persistence, current-view selection and manifest/router negotiation.

## API

| TypeScript | Rust |
|---|---|
| `isOpenLoopStatusTransition(from: string, to: string): boolean` | `is_open_loop_status_transition(from: &str, to: &str) -> bool` |
| `transitionOpenLoopStatus<T extends OpenLoop \| DyadicOpenLoop>(loop: T, to: string, closedAt: Timestamp): SpokeResult<TransitionedOpenLoop<T>>` | `transition_open_loop_status<T: OpenLoopRecord>(loop: &T, to: &str, closed_at: &spoke_schemas::Timestamp) -> SpokeResult<T>` |

`TransitionedOpenLoop<T>` is the exported TypeScript result type: `T extends unknown ? Omit<T, "status" | "closed_at"> & { status: OpenLoopStatus; closed_at: Timestamp } : never`. The Rust helper returns the concrete `T` with the same two members assigned.

`OpenLoopStatus` is the canonical root four-value enum used by the TypeScript record field and the Rust `OpenLoopRecord` return type. The generated Rust Dyadic Pack module also declares a module-local `OpenLoopStatus` enum; the helper imports it as `DyadicOpenLoopStatus` only as an alias. The trait implementation maps that copy exhaustively to and from the canonical root `OpenLoopStatus`, while the shared `OpenLoop` field uses the canonical type directly. Predicate/helper status inputs are strings in both languages, matching the Finding precedent and allowing invalid values to produce `INVALID_STATUS`; the predicate returns false for an invalid string. `Timestamp` is the existing protocol timestamp type. The TypeScript generic and Rust `OpenLoopRecord` bound preserve the concrete `OpenLoop` or `DyadicOpenLoop` variant. Both helpers, `OpenLoopRecord` and the status type are exported from the package/crate root.

### Rust variant-preservation mechanism

`OpenLoopRecord` is a public trait with `Clone` as its only supertrait and exactly two required methods:

```rust
pub trait OpenLoopRecord: Clone {
    fn status(&self) -> OpenLoopStatus;
    fn set_closed(&mut self, status: OpenLoopStatus, closed_at: &spoke_schemas::Timestamp) -> SpokeResult<()>;
}
```

It is implemented for generated `OpenLoop` and `DyadicOpenLoop`. The helper validates string statuses, clones `T`, calls `set_closed` and propagates its refusal, and returns `SpokeResult<T>`; no `OpenLoop | DyadicOpenLoop` wrapper enum is introduced. `set_closed` assigns the generated status field and converts the already-typed `Timestamp` to the generated wire timestamp newtype. When the target is not `resolved`, it clears an existing `resolution`, because the wire contract forbids resolution on other statuses. A caller-constructed `Timestamp` whose UTC instant is outside `0000..=9999` is refused with `INVALID_INPUT` and details `{ field: "closed_at", reason: "out_of_range" }` before conversion; every representable timestamp converts without a second grammar. The shared parser keeps the common wire accept-set, so offset spellings that normalize past the four-digit UTC year remain readable.

## Transition matrix

| From \ To | `open` | `resolved` | `cancelled` | `invalidated` |
|---|---|---|---|---|
| `open` | false | true | true | true |
| `resolved` | false | false | false | false |
| `cancelled` | false | false | false | false |
| `invalidated` | false | false | false | false |

Exactly three of the 16 ordered pairs are valid.

## Product acceptance

- The predicate is true only for `open -> resolved`, `open -> cancelled` and `open -> invalidated`; the other thirteen pairs, including `open -> open` and every terminal-to-terminal or terminal-to-open pair, are false.
- An allowed helper call returns a new record, preserves the concrete OpenLoop/DyadicOpenLoop variant and every other member except `status` and `closed_at`; Rust additionally clears an existing `resolution` when the target is not `resolved`, because the wire contract forbids it there.
- Invalid target status strings return `INVALID_STATUS` with `{ status }`; TypeScript also rejects a non-string or invalid runtime current status with the same code/detail. Every refused edge returns `INVALID_STATUS_TRANSITION` with `{ from, to }`; the predicate returns false for invalid strings.
- The helper does not parse a `closedAt` string in TypeScript without using the shared strict timestamp grammar: it rejects a malformed value with `INVALID_INPUT` and details `{ field: "closed_at" }`, and copies a valid timestamp verbatim. It does not set `resolution`, decide that a loop should close, or perform recall, ranking, automatic closure or product inference. Rust refuses a caller-constructed `Timestamp` outside the four-digit UTC year with `INVALID_INPUT` and otherwise converts without a second grammar.
- The full shared matrix and focused TypeScript/Rust checks provide local evidence; no live provider, installed artifact, real browser, device or deployed environment is required.

## Behavior

- `isOpenLoopStatusTransition` returns false if either string is outside the four statuses and otherwise returns true only for the three allowed edges.
- `transitionOpenLoopStatus` reads `loop.status` as the source state and applies the predicate.
- On an allowed edge it returns a new record with `status = to` and `closed_at = closedAt`; every other member is preserved and the concrete OpenLoop/DyadicOpenLoop variant is retained.
- The input is unchanged in memory in both languages.
- An invalid target status returns `INVALID_STATUS` with `{ status }`; TypeScript applies the same refusal to an invalid runtime current status, using a non-coercing string check. A refused edge returns `INVALID_STATUS_TRANSITION` with `{ from, to }` details.
- Rust clones `T`, calls `set_closed` and propagates an `INVALID_INPUT` refusal; it does not deserialize through `serde_json::Value` or erase the variant.
- TypeScript validates `closedAt` with the existing strict timestamp grammar, returns `INVALID_INPUT` with `{ field: "closed_at" }` for a malformed value and copies a valid string verbatim. Rust refuses an unrepresentable typed `Timestamp` with `INVALID_INPUT`. Neither helper decides that a loop should close, sets `resolution`, reopens a terminal loop or validates/ranks recalled loops.

## Shared vectors and parity

- `fixtures/narrative/open-loop-transition-vectors.json` covers all 16 ordered pairs; each row records `from`, `to`, the predicate result and, for allowed edges, the expected result status and `closed_at`.
- Invalid-status rows cover the predicate and helper, expecting false / `INVALID_STATUS` with `{ status }`.
- Every allowed and refused helper row runs against both `OpenLoop` and `DyadicOpenLoop`.
- TypeScript and Rust agree on every predicate result.
- Allowed-edge tests assert that the input object/value is unchanged, that the result differs only in `status` and `closed_at`, and that the concrete OpenLoop/DyadicOpenLoop variant is preserved.
- Refused-edge tests assert the same code, `from` and `to` in both languages.
- Timestamp values use the existing protocol timestamp spelling; TypeScript rejects a malformed value with `INVALID_INPUT` and copies a valid string verbatim. Rust tests a caller-constructed `Timestamp` outside the four-digit UTC year on both record variants, expecting `INVALID_INPUT` and no panic; a representable typed timestamp converts without a second grammar.

## Invariants

- A closed loop is never reopened.
- Terminal-to-terminal transitions are refused.
- A renewed commitment is a new item, not a transition.
- Transition helpers are pure and non-mutating.
- A typed `Timestamp` outside the four-digit UTC year is refused with `INVALID_INPUT`, never panicked.
- No helper decides that a loop is closed.
- No recall, ranking, automatic closure, product inference, `Finding.kind`, `Relation.relation_type`, `loop_id` or assemble field is introduced.

## Where it lives

| Surface | Path |
|---|---|
| TypeScript helper and tests | `packages/spoke-operations/src/narrative/open-loop.ts`, `packages/spoke-operations/src/narrative/open-loop.test.ts` |
| Rust helper, trait and tests | `crates/spoke-operations/src/narrative/open_loop.rs` (`OpenLoopRecord`, predicate and generic helper) |
| Shared transition fixture | `fixtures/narrative/open-loop-transition-vectors.json` |
| Package/crate exports | `packages/spoke-operations/src/index.ts`, `crates/spoke-operations/src/lib.rs` (helpers, `OpenLoopRecord` and status type) |

## Change obligations

- Changing the status vocabulary or transition table updates the generated enum, predicate, helper, full matrix fixture and this contract together.
- Changing refusal details updates both language suites and this contract together.
- Changing the helper signature updates the package/crate barrels, callers, tests and this contract together.

## References

- [OpenLoop record](domain-profile-narrative-open-loop-record.md)
- [Narrative Pack Reference Bundle](narrative-pack-reference-bundle.md)
- [ADR: OpenLoop as a portable record with a pure one-way status transition helper](../../adr/implemented/architecture/2026-12-02-open-loop-lifecycle.md)
