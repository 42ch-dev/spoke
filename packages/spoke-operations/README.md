# @42ch/spoke-operations

Hand-written TypeScript lifecycle helpers for [SPOKE](https://github.com/42ch-dev/spoke): baseline gates and validators, the knowledge-view projection and hydration decision library, the optional memory / history / adoption / extraction / cognition / narrative / tools helper families, **capability-sliced adapter ports** (including standalone family ports), and **injection orchestration**.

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

Implement capability-sliced ports (`KnowledgeEntryPort`, `RelationPort`, `ScopeQueryPort`, `FindingPort`, `RuleQueryPort`, `HostManifestPort`, plus optional `ComputablePort` / `ForkTimelineQueryPort`) on one adapter type. Ergonomic composed-port aliases (`BaselineAdapter`, `ComputableAdapter`, `ForkAdapter`, `FullAdapter`) name the same intersections as `BaselinePorts`, `ComputablePorts`, `ForkPorts`, and `FullPorts`. The optional families are **standalone** ports — `MemoryPort` / `MemoryPorts`, `HistoryPort` / `HistoryPorts`, `AdoptionPort` / `AdoptionPorts`, `ExtractionPort`, `KnowledgeViewPort` / `KnowledgeViewPorts`, `KnowledgeHydrationPort` / `KnowledgeHydrationPorts` — and are deliberately not members of `BaselinePorts` / `FullPorts`. Then call the matching orchestrator:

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

Extraction is a standalone callback run: the library loads source material through `ExtractionPort.loadExtractionInput`, then hands the request and loaded input to your extractor, and enforces the provisional-candidate boundary on the result.

```ts
import type { ExtractRequest } from "@42ch/spoke-schemas";
import {
  orchestrateExtract,
  type ExtractionPort,
  type RunExtractor,
} from "@42ch/spoke-operations";

declare const extractionPort: ExtractionPort;
declare const runExtractor: RunExtractor;
declare const extractRequest: ExtractRequest;

const extracted = await orchestrateExtract(extractionPort, extractRequest, runExtractor);
```

**Integrator notes**

- Adapters own **transaction boundaries** for multi-entry upsert and other multi-write sequences.
- Active-uniqueness helpers take **caller-supplied peer sets**. Orchestration supplies batch-local peers; pass a store-wide snapshot when product uniqueness must span the whole store.
- Absent optional ports at a dynamic boundary surface `SpokeRejectCode.CAPABILITY_PORT_MISSING`. `HostManifestPort` is baseline-required — not gated behind that code.

## Helper families

Links are the normative reference pages: [Protocol](https://spoke.42ch.dev/reference/protocol), [Data model](https://spoke.42ch.dev/reference/data-model), [Ops wire](https://spoke.42ch.dev/reference/ops), [Memory](https://spoke.42ch.dev/reference/memory), [History](https://spoke.42ch.dev/reference/history), [Knowledge adoption](https://spoke.42ch.dev/reference/knowledge-adoption), [Knowledge view reference](https://spoke.42ch.dev/reference/knowledge-view), [Judgment](https://spoke.42ch.dev/reference/judgment), and [Connect](https://spoke.42ch.dev/reference/connect).

**Result and baseline lifecycle**

- `SpokeResult` / `SpokeReject` / `SpokeRejectCode` — unified reject envelope (stable code strings shared with Rust)
- `mergeExtensionMaps`, `preserveExtensionMaps`, `mergeModuleMaps`, `preserveModuleMaps`
- `isValidFindingStatusTransition`, `transitionFindingStatus`; `isValidKnowledgeEntryStatusTransition`, `transitionKnowledgeEntryStatus`
- `assertRevisionMatch`, `assertUniqueActiveKnowledgeEntry`, `getKnowledgeEntryOwner`, `knowledgeEntryVisibleToViewpoint`
- `toErrorEnvelope`, `fromErrorEnvelope`; `isStrictTimestamp`, `isRevisionInteger`, `isSchemaVersion`, `MAX_REVISION`, `MAX_SCHEMA_VERSION`
- `isValidSourceAnchor`
- `validatePromoteRequest`, `applyPromoteAcceptance`
- `knowledgeEntryToAssembleEntry`, `buildAssemblePacket`, `selectAssembleSurvivors`
- Scope matchers (`filterKnowledgeEntriesByScope`, `timelineEventMatchesScope`, `filterTimelineEventsByScope`, `assertSupportedCognitionSelection`, `cognitionRecordsOfAuthorizedEntries`), upsert/relate gates, computable validators, `validateMindState`
- `listBodyAttributes`, `filterBodyAttributesByTraitType`, `findBodyAttribute` — read/filter `body.attributes` by `trait_type`
- `filterTimelineEventsByMomentScale`, `orderTimelineEventsByIds`, `orderTimelineEventsByPrecedes` — filter and order moment-scale TimelineEvents from caller-supplied sets

**Memory** ([reference](https://spoke.42ch.dev/reference/memory))

- `validateMemoryCapture`, `validateMemoryCandidatesList`, `validateMemoryCandidatesReview`, `validateMemoryRecall`, `validateMemoryRecordsCreate`, `validateMemoryRecordsList`, `validateMemoryRecordsUpdate`, `validateMemoryReflectionsGenerate`, `validateMemoryReflectionsList`, `validateMemoryReflectionsState`, `validateMemorySpacesList`, `validateMemorySubjectsFence`, `validateMemoryGrantsGrant`, `validateMemoryGrantsList`, `validateMemoryImportsStage`
- `grantCovers`, `validateGrantIssuance`, `contentSerializedBytes`, `isFreezeAllowlisted`, `jcsSha256Hex`, `jcsSha256HexExcluding`

**History** ([reference](https://spoke.42ch.dev/reference/history))

- `encodeHistoryCursor`, `decodeHistoryCursor`, `diffJsonValues`, `revisionSnapshotsEqualCanonical`
- `HISTORY_CURSOR_MAX_BYTES`, `HISTORY_CURSOR_VERSION`, `HISTORY_LIST_DEFAULT_LIMIT`, `HISTORY_LIST_MAX_LIMIT`

**Knowledge adoption** ([reference](https://spoke.42ch.dev/reference/knowledge-adoption))

- `assertAdoptionAnchorPreserved`, `resolveRetirementChain`, `ADOPTION_LEGACY_EXTENSIONS_NAMESPACE`, `RETIREMENT_CHAIN_MAX_EDGES`

**Extraction** ([reference](https://spoke.42ch.dev/reference/ops))

- `orchestrateExtract` with `ExtractionPort`, `ExtractRunInput`, `ExtractionResult`, `RunExtractor`

**Knowledge views and hydration** ([reference](https://spoke.42ch.dev/reference/knowledge-view))

- `validateKnowledgeViewRequest`, `validateKnowledgeViewLayers`, `projectKnowledgeViewEntry`, `KNOWLEDGE_VIEW_CAPABILITY`
- `validateKnowledgeHydrateRequest`, `hydrateKnowledge`, `MAX_HYDRATION_HANDLES`

**Cognition and narrative**

- `validateCognitionRecord`, `validateCognitionContent`, `validateCognitionModule`, `validateObservationModule`, `validateCognitionFilter`, `validateCognitionSelection`, `validateCognitionProjection`, `cognitionModuleProblem`, `cognitionRecordMatchesFilter`, `selectCognitionRecords`, `projectCognitionRecords`
- `validateSlotItem`, `validateSlotItems`, `validateNarrativeModule`, `narrativePackRequirement`, `narrativePacksFromManifest`, narrative pack constants
- `validateOpenLoop`, `validateOpenLoopItems` — OpenLoop record validation on the Pack v2 open-loop slots (`relationship.open_loop`, `storyworld.open_loop`)
- `isOpenLoopStatusTransition` — boolean predicate over string status inputs: `true` for exactly `open → resolved | cancelled | invalidated`, `false` for an unknown status or any other pair. `transitionOpenLoopStatus` — non-mutating helper returning `SpokeResult<TransitionedOpenLoop<T>>`: an unknown string refuses `INVALID_STATUS` with `{ status }`, every refused edge refuses `INVALID_STATUS_TRANSITION` with `{ from, to }`, and an allowed edge yields a new record preserving the concrete `OpenLoop` / `DyadicOpenLoop` variant and every member except `status` / `closed_at`. Rust parity: `is_open_loop_status_transition` (same boolean contract) and `transition_open_loop_status<T: OpenLoopRecord>`; the public `OpenLoopRecord` trait (`status()`, `set_closed() -> SpokeResult<()>`) preserves the variant, and `set_closed` refuses a caller-constructed `Timestamp` outside the four-digit UTC year with `INVALID_INPUT` (`{ field: "closed_at", reason: "out_of_range" }`) instead of panicking

**Tools** ([reference](https://spoke.42ch.dev/reference/connect))

- `toolCapabilityId`, `parseToolCapabilityId`, `validateToolDescriptor`, `validateManifestTools`, `validateToolArguments`, `listTools`, `findTool`, `orchestrateInvokeTool`

**Judgment** ([reference](https://spoke.42ch.dev/reference/judgment))

- `validateJudgment`, `judgmentsEqualCanonical`

**Adapter ports and orchestration**

- `KnowledgeEntryPort` … `HostManifestPort` … `FullAdapter`, `CheckRunInput`
- `orchestrateUpsert`, `orchestratePromote`, `orchestrateRelate`, `orchestrateCheck`, `orchestrateAssemble`, `orchestrateProject`, `orchestrateCompute`, `orchestrateForkCheck`, `orchestrateForkAssemble`, `orchestrateExtract`, `orchestrateInvokeTool`
- Standalone family ports: `MemoryPort` / `MemoryPorts`, `HistoryPort` / `HistoryPorts`, `AdoptionPort` / `AdoptionPorts`, `ExtractionPort`, `KnowledgeViewPort` / `KnowledgeViewPorts`, `KnowledgeHydrationPort` / `KnowledgeHydrationPorts`

Reference **FullAdapter** implementation: [`fixtures/toy-world/`](https://github.com/42ch-dev/spoke/tree/main/fixtures/toy-world) (`ToyWorldAdapter` in TypeScript `src/adapter/`).

Helpers and orchestrators are pure relative to host I/O — all reads and writes go through injected ports. Normative behavior: [spoke-operations.md](https://github.com/42ch-dev/spoke/blob/main/.agents/specs/protocol/spoke-operations.md).
