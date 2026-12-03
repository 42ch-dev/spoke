# @42ch/spoke-operations

Hand-written TypeScript lifecycle helpers for [SPOKE](https://github.com/42ch-dev/spoke): extension merge/preserve, Finding status transitions, OpenLoop status transitions, promote acceptance gates, Scope/upsert/relate validators, `body.attributes` read helpers, timeline sequence helpers, `AssemblePacket` builders, **knowledge-view projection** (`spoke-knowledge-view`), **capability-sliced adapter ports**, and **injection orchestration**.

Depends on [`@42ch/spoke-schemas`](https://www.npmjs.com/package/@42ch/spoke-schemas) for wire types. Behavioral parity with the Rust crate [`spoke-operations`](https://crates.io/crates/spoke-operations).

## Install

```bash
pnpm add @42ch/spoke-schemas @42ch/spoke-operations
# Pin both to the same lockstep SemVer (e.g. @X.Y.Z)
```

Pin both packages to the same lockstep SemVer.

## Usage — pure helpers

```ts
import type { PromoteRequest } from "@42ch/spoke-schemas";
import {
  validatePromoteRequest,
  applyPromoteAcceptance,
  buildAssemblePacket,
  transitionFindingStatus,
  mergeExtensionMaps,
  SpokeRejectCode,
} from "@42ch/spoke-operations";

const request: PromoteRequest = { candidate /* KnowledgeEntry */ };
const gate = validatePromoteRequest(request);

if (gate.ok) {
  const accepted = applyPromoteAcceptance(request);
  // Persist via your product adapter
} else {
  console.error(gate.code, gate.message); // e.g. SpokeRejectCode.CANDIDATE_NOT_PROVISIONAL
}
```

## Usage — adapter ports and orchestration

Implement capability-sliced ports (`KnowledgeEntryPort`, `RelationPort`, `ScopeQueryPort`, `FindingPort`, `RuleQueryPort`, `HostManifestPort`, plus optional `ComputablePort` / `ForkTimelineQueryPort`) on one adapter type. Ergonomic composed-port aliases (`BaselineAdapter`, `ComputableAdapter`, `ForkAdapter`, `FullAdapter`) name the same intersections as `BaselinePorts`, `ComputablePorts`, `ForkPorts`, and `FullPorts`. Then call the matching orchestrator:

```ts
import type { CheckRequest, UpsertRequest } from "@42ch/spoke-schemas";
import {
  orchestrateUpsert,
  orchestrateCheck,
  spokeOk,
  type BaselinePorts,
  type CheckRunInput,
} from "@42ch/spoke-operations";

declare const ports: BaselinePorts;
declare const upsertRequest: UpsertRequest;
declare const checkRequest: CheckRequest;

async function runBaseline() {
  const upserted = await orchestrateUpsert(ports, upsertRequest);

  const checked = await orchestrateCheck(ports, checkRequest, (_input: CheckRunInput) => {
    // Product-owned checker; library loads scope data and persists findings via ports
    return spokeOk([]);
  });
}
```

Optional capabilities use the composed port types (`ComputablePorts`, `ForkPorts`) with `orchestrateProject` / `orchestrateCompute` and `orchestrateForkCheck` / `orchestrateForkAssemble`.

**Integrator notes**

- Adapters own **transaction boundaries** for multi-entry upsert and other multi-write sequences.
- Active-uniqueness helpers take **caller-supplied peer sets**. Orchestration supplies batch-local peers; pass a store-wide snapshot when product uniqueness must span the whole store.
- Absent optional ports at a dynamic boundary surface `SpokeRejectCode.CAPABILITY_PORT_MISSING`. `HostManifestPort` is baseline-required — not gated behind that code.

## Helper families

- `SpokeResult` / `SpokeReject` / `SpokeRejectCode` — unified reject envelope (stable code strings shared with Rust)
- `mergeExtensionMaps`, `preserveExtensionMaps`
- `isValidFindingStatusTransition`, `transitionFindingStatus`
- `validateOpenLoop`, `validateOpenLoopItems` — OpenLoop record validation on the Pack v2 open-loop slots (`relationship.open_loop`, `storyworld.open_loop`)
- `isOpenLoopStatusTransition` — boolean predicate over string status inputs: `true` for exactly `open → resolved | cancelled | invalidated`, `false` for an unknown status or any other pair. `transitionOpenLoopStatus` — non-mutating helper returning `SpokeResult<TransitionedOpenLoop<T>>`: an unknown string refuses `INVALID_STATUS` with `{ status }`, every refused edge refuses `INVALID_STATUS_TRANSITION` with `{ from, to }`, and an allowed edge yields a new record preserving the concrete `OpenLoop` / `DyadicOpenLoop` variant and every member except `status` / `closed_at`. Rust parity: `is_open_loop_status_transition` (same boolean contract) and `transition_open_loop_status<T: OpenLoopRecord>`; the public `OpenLoopRecord` trait (`status()`, `set_closed() -> SpokeResult<()>`) preserves the variant, and `set_closed` refuses a caller-constructed `Timestamp` outside the four-digit UTC year with `INVALID_INPUT` (`{ field: "closed_at", reason: "out_of_range" }`) instead of panicking
- `validatePromoteRequest`, `applyPromoteAcceptance`
- `knowledgeEntryToAssembleEntry`, `buildAssemblePacket`
- `validateKnowledgeViewRequest`, `projectKnowledgeViewEntry`, `KNOWLEDGE_VIEW_CAPABILITY` — L0 cards and L1 hydration-handle outlines for scoped get/list and `assemble`; malformed layer sets and a negotiated L2 refuse `INVALID_INPUT`, an unnegotiated view refuses `capability_missing` before admission, and `orchestrateAssemble` composes view fields only under the negotiated capability
- Scope matchers, OCC revision assert, KnowledgeEntry status/uniqueness, upsert/relate gates, computable validators, `validateMindState` (wire-shape gate for the optional `spoke-cognition` capability)
- `listBodyAttributes`, `filterBodyAttributesByTraitType`, `findBodyAttribute` — read/filter `body.attributes` by `trait_type`
- `filterTimelineEventsByMomentScale`, `orderTimelineEventsByIds`, `orderTimelineEventsByPrecedes` — filter and order moment-scale TimelineEvents from caller-supplied sets
- Adapter ports + orchestration: `KnowledgeEntryPort` … `HostManifestPort` … `FullAdapter`, `CheckRunInput`, `orchestrateUpsert` … `orchestrateForkAssemble`

Reference **FullAdapter** implementation: [`fixtures/toy-world/`](https://github.com/42ch-dev/spoke/tree/main/fixtures/toy-world) (`ToyWorldAdapter` in TypeScript `src/adapter/`).

Helpers and orchestrators are pure relative to host I/O — all reads and writes go through injected ports. Normative behavior: [spoke-operations.md](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/protocol/spoke-operations.md).
