export {
  listBodyAttributes,
  filterBodyAttributesByTraitType,
  findBodyAttribute,
  type BodyAttributesInput,
} from "./body/attributes.js";

export {
  mergeExtensionMaps,
  preserveExtensionMaps,
  mergeModuleMaps,
  preserveModuleMaps,
} from "./extensions/merge.js";

export {
  isValidFindingStatusTransition,
  transitionFindingStatus,
} from "./finding/transition.js";

export {
  applyPromoteAcceptance,
  validatePromoteRequest,
} from "./promote/acceptance.js";

export {
  buildAssemblePacket,
  knowledgeEntryToAssembleEntry,
  selectAssembleSurvivors,
  type AssembleCapabilities,
  type AssembleExclusionPair,
  type BuildAssemblePacketInput,
} from "./assemble/builder.js";

export { assertRevisionMatch } from "./occ/assert-revision.js";

export {
  isValidKnowledgeEntryStatusTransition,
  transitionKnowledgeEntryStatus,
} from "./knowledge-entry/transition.js";

export {
  assertUniqueActiveKnowledgeEntry,
  type AssertUniqueActiveKnowledgeEntryInput,
} from "./knowledge-entry/uniqueness.js";

export {
  getKnowledgeEntryOwner,
  knowledgeEntryVisibleToViewpoint,
} from "./knowledge-entry/ownership.js";

export {
  assertSupportedCognitionSelection,
  cognitionRecordsOfAuthorizedEntries,
  filterKnowledgeEntriesByScope,
  timelineEventMatchesScope,
  filterTimelineEventsByScope,
} from "./scope/match.js";

export {
  filterTimelineEventsByMomentScale,
  orderTimelineEventsByIds,
  orderTimelineEventsByPrecedes,
  type OrderTimelineEventsByPrecedesOptions,
} from "./timeline/sequence.js";

export {
  validateUpsertKnowledgeEntry,
  type ValidateUpsertKnowledgeEntryContext,
} from "./upsert/validate.js";

export {
  validateRelateRequest,
  type ValidateRelateRequestContext,
} from "./relate/validate.js";

export {
  validateComputableFieldMap,
  validateComputableLogEntry,
  validateProjectRequest,
  validateComputeRequest,
} from "./computable/validate.js";

export { validateMindState } from "./mind-state/validate.js";
export {
  validateSlotItem,
  validateSlotItems,
  type KnownSlotInventory,
  type NarrativeModule,
  type NarrativePackId,
  type SlotItemScope,
} from "./narrative/slot-item.js";
export {
  narrativePackRequirement,
  validateNarrativeModule,
  type NarrativeContainerPartition,
  type NarrativeModulePartition,
  type NarrativePackRequirement,
  type NarrativeValidationContext,
} from "./narrative/validate.js";
export { narrativePacksFromManifest } from "./narrative/manifest-packs.js";
export {
  isOpenLoopStatusTransition,
  transitionOpenLoopStatus,
  validateOpenLoop,
  validateOpenLoopItems,
  type TransitionedOpenLoop,
} from "./narrative/open-loop.js";
export type { OpenLoopStatus } from "@42ch/spoke-schemas";
export {
  DYADIC_PACK_VERSION,
  DYADIC_RESERVED_METADATA,
  NARRATIVE_PACK_IDS,
  NARRATIVE_PACK_INVENTORY,
  PARTICIPANT_PACK_VERSION,
  PARTICIPANT_RESERVED_METADATA,
  SHARED_PACK_VERSION,
  SHARED_RESERVED_METADATA,
} from "./narrative/packs.js";
export { isValidSourceAnchor } from "./source-anchor/validate.js";
export {
  KNOWLEDGE_VIEW_CAPABILITY,
  projectKnowledgeViewEntry,
  validateKnowledgeViewLayers,
  validateKnowledgeViewRequest,
  type KnowledgeViewSection,
  type KnowledgeViewSectionByteRange,
  type KnowledgeViewSectionCatalog,
  type KnowledgeViewSectionDigest,
  type ValidatedKnowledgeViewRequest,
} from "./knowledge-view.js";
export {
  hydrateKnowledge,
  MAX_HYDRATION_HANDLES,
  validateKnowledgeHydrateRequest,
} from "./knowledge-hydration.js";
export { isStrictTimestamp } from "./timestamp.js";
export {
  isRevisionInteger,
  isSchemaVersion,
  MAX_REVISION,
  MAX_SCHEMA_VERSION,
} from "./wire-scalars.js";

export {
  cognitionModuleProblem,
  validateCognitionRecord,
  validateCognitionContent,
  validateCognitionModule,
  validateObservationModule,
  validateCognitionFilter,
  validateCognitionSelection,
  validateCognitionProjection,
} from "./cognition/validate.js";

export {
  cognitionRecordMatchesFilter,
  selectCognitionRecords,
  projectCognitionRecords,
  type CurrentViewPolicy,
  type CognitiveView,
  type CognitionContext,
  type CognitionTarget,
  type CognitionProjection,
  type CognitionProjectionItem,
  type CognitionProjectionItemSelection,
  type LineageCognitionRecord,
} from "./cognition/select.js";

export {
  toolCapabilityId,
  parseToolCapabilityId,
  validateToolDescriptor,
  validateManifestTools,
  validateToolArguments,
  listTools,
  findTool,
  type ToolCapabilityId,
} from "./tools/helpers.js";

export type {
  ToolInvokePort,
  ToolInvokeRequest,
  ToolInvokeResponse,
} from "./tools/port.js";

export { orchestrateInvokeTool } from "./tools/orchestrate.js";

export { toErrorEnvelope, fromErrorEnvelope } from "./error/envelope.js";

export {
  contentSerializedBytes,
  isFreezeAllowlisted,
  validateMemoryCandidatesList,
  validateMemoryCandidatesReview,
  validateMemoryCapture,
  validateMemoryGrantsGrant,
  validateMemoryGrantsList,
  validateMemoryImportsStage,
  validateMemoryRecall,
  validateMemoryRecordsCreate,
  validateMemoryRecordsList,
  validateMemoryRecordsUpdate,
  validateMemoryReflectionsGenerate,
  validateMemoryReflectionsList,
  validateMemoryReflectionsState,
  validateMemorySpacesList,
  validateMemorySubjectsFence,
} from "./memory/validate.js";

export { grantCovers, validateGrantIssuance } from "./memory/grants.js";
export type { GrantRequirement, IssuedGrant } from "./memory/grants.js";

export { jcsSha256Hex, jcsSha256HexExcluding } from "./memory/digests.js";

export {
  judgmentsEqualCanonical,
  validateJudgment,
} from "./judgment.js";

export {
  HISTORY_CURSOR_MAX_BYTES,
  HISTORY_CURSOR_VERSION,
  HISTORY_LIST_DEFAULT_LIMIT,
  HISTORY_LIST_MAX_LIMIT,
  decodeHistoryCursor,
  diffJsonValues,
  encodeHistoryCursor,
  revisionSnapshotsEqualCanonical,
  type HistoryCursorBinding,
  type HistoryPruneResult,
  type HistoryRevisionDiff,
  type HistoryRevisionEntry,
  type HistoryRevisionList,
  type JsonPatchOp,
  type JsonPatchOperation,
} from "./history.js";

export {
  ADOPTION_LEGACY_EXTENSIONS_NAMESPACE,
  RETIREMENT_CHAIN_MAX_EDGES,
  assertAdoptionAnchorPreserved,
  resolveRetirementChain,
  type RetirementChainEntry,
  type RetirementLoadEntry,
  type RetirementSuccessorsOf,
  type RetirementTerminal,
} from "./adoption.js";

export {
  SpokeRejectCode,
  spokeOk,
  spokeReject,
  type SpokeOk,
  type SpokeReject,
  type SpokeResult,
} from "./result.js";

export type {
  KnowledgeEntryPort,
  KnowledgeQueryPort,
  ScopedKnowledgePort,
  RelationPort,
  ScopeQueryPort,
  FindingPort,
  RuleQueryPort,
  HostManifestPort,
  ComputablePort,
  ForkTimelineQueryPort,
  BaselinePorts,
  ComputablePorts,
  ForkPorts,
  FullPorts,
  BaselineAdapter,
  ComputableAdapter,
  ForkAdapter,
  FullAdapter,
  ExtractionPort,
  ExtractRunInput,
  ExtractionResult,
  RunExtractor,
  OpaqueJson,
  MemoryPort,
  MemoryPorts,
  HistoryPort,
  HistoryPorts,
  AdoptionPort,
  AdoptionPorts,
  KnowledgeViewPort,
  KnowledgeViewPorts,
  KnowledgeHydrationPort,
  KnowledgeHydrationPorts,
} from "./adapter/ports.js";

export {
  orchestrateUpsert,
  orchestratePromote,
  orchestrateRelate,
  orchestrateCheck,
  orchestrateAssemble,
  orchestrateProject,
  orchestrateCompute,
  orchestrateForkCheck,
  orchestrateForkAssemble,
  orchestrateExtract,
  type CheckRunInput,
} from "./adapter/orchestrate.js";
