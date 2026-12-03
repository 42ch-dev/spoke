import type {
  AssembleRequest,
  AssembleResponse,
  CheckRequest,
  CheckResponse,
  ComputeRequest,
  ComputeResponse,
  ExtractRequest,
  ExtractResponse,
  Finding,
  ForkId,
  KnowledgeEntry,
  ProjectRequest,
  ProjectResponse,
  PromoteRequest,
  PromoteResponse,
  RelateRequest,
  RelateResponse,
  Relation,
  Rule,
  Scope,
  TimelineEvent,
  UpsertRequest,
  UpsertResponse,
} from "@42ch/spoke-schemas";

import { assertAdoptionAnchorPreserved } from "../adoption.js";
import {
  buildAssemblePacket,
  selectAssembleSurvivors,
  validateAssembleCandidateRevisions,
  type AssembleCapabilities,
} from "../assemble/builder.js";
import type { CurrentViewPolicy } from "../cognition/select.js";
import {
  validateComputeRequest,
  validateProjectRequest,
} from "../computable/validate.js";
import { assertUniqueActiveKnowledgeEntry } from "../knowledge-entry/uniqueness.js";
import { isValidKnowledgeEntryStatusTransition } from "../knowledge-entry/transition.js";
import {
  validateKnowledgeViewLayers,
  validateKnowledgeViewRequest,
  type KnowledgeViewSectionCatalog,
  type ValidatedKnowledgeViewRequest,
} from "../knowledge-view.js";
import { assertRevisionMatch } from "../occ/assert-revision.js";
import {
  applyPromoteAcceptance,
  validatePromoteRequest,
} from "../promote/acceptance.js";
import { validateRelateRequest } from "../relate/validate.js";
import {
  SpokeRejectCode,
  spokeOk,
  spokeReject,
  type SpokeResult,
} from "../result.js";
import {
  assertSupportedCognitionSelection,
  filterKnowledgeEntriesByScope,
  filterTimelineEventsByScope,
  knowledgeEntryPassesScopeAuthorization,
} from "../scope/match.js";
import { validateUpsertKnowledgeEntry } from "../upsert/validate.js";

const TERMINAL_KNOWLEDGE_ENTRY_STATUSES = new Set(["merged", "deleted"]);

import type {
  BaselinePorts,
  ComputablePorts,
  ExtractionPort,
  ForkPorts,
  KnowledgeEntryPort,
  KnowledgeViewPort,
  KnowledgeViewPorts,
  RelationPort,
  RunExtractor,
} from "./ports.js";

/** Checker callback input after ports load scoped data and rules. */
export type CheckRunInput = {
  request: CheckRequest;
  entries: KnowledgeEntry[];
  events: TimelineEvent[];
  rules: Rule[];
};

async function loadStoredKnowledgeEntry(
  ports: KnowledgeEntryPort,
  entryId: string,
): Promise<SpokeResult<KnowledgeEntry | undefined>> {
  const result = await ports.getKnowledgeEntry(entryId);
  if (!result.ok) {
    if (result.code === SpokeRejectCode.KNOWLEDGE_ENTRY_NOT_FOUND) {
      return { ok: true, value: undefined };
    }
    return result;
  }
  return spokeOk(result.value);
}

async function loadStoredRelation(
  ports: RelationPort,
  relationId: string,
): Promise<SpokeResult<Relation | undefined>> {
  const result = await ports.getRelation(relationId);
  if (!result.ok) {
    if (result.code === SpokeRejectCode.RELATION_NOT_FOUND) {
      return { ok: true, value: undefined };
    }
    return result;
  }
  return spokeOk(result.value);
}

function assertStatusTransitionWhenApplicable(
  candidate: KnowledgeEntry,
  stored: KnowledgeEntry | undefined,
): SpokeResult<void> {
  if (stored === undefined || stored.status === candidate.status) {
    return spokeOk();
  }

  if (
    !isValidKnowledgeEntryStatusTransition(stored.status, candidate.status)
  ) {
    return spokeReject(
      SpokeRejectCode.INVALID_KNOWLEDGE_ENTRY_STATUS_TRANSITION,
      `Disallowed knowledge entry status transition: ${stored.status} -> ${candidate.status}`,
      { from: stored.status, to: candidate.status },
    );
  }

  return spokeOk();
}

function assertUniquenessWhenApplicable(
  candidate: KnowledgeEntry,
  existing: KnowledgeEntry[],
): SpokeResult<void> {
  return assertUniqueActiveKnowledgeEntry({
    scope_key: "upsert",
    entry_type: candidate.entry_type,
    canonical_name: candidate.canonical_name,
    candidate,
    existing,
  });
}

/**
 * Upsert KnowledgeEntries: load context, validate, optional status/uniqueness, put.
 */
export async function orchestrateUpsert(
  ports: BaselinePorts,
  request: UpsertRequest,
): Promise<SpokeResult<UpsertResponse>> {
  const persisted: KnowledgeEntry[] = [];
  const batchPeers: KnowledgeEntry[] = [];

  for (const candidate of request.knowledge_entries) {
    const storedResult = await loadStoredKnowledgeEntry(
      ports,
      candidate.entry_id,
    );
    if (!storedResult.ok) {
      return storedResult;
    }
    const stored = storedResult.value;

    const validation = validateUpsertKnowledgeEntry(candidate, { stored });
    if (!validation.ok) {
      return validation;
    }

    const statusGate = assertStatusTransitionWhenApplicable(candidate, stored);
    if (!statusGate.ok) {
      return statusGate;
    }

    const anchorGate = assertAdoptionAnchorPreserved(candidate, stored);
    if (!anchorGate.ok) {
      return anchorGate;
    }

    const uniqueness = assertUniquenessWhenApplicable(candidate, [
      ...batchPeers,
      ...(stored !== undefined ? [stored] : []),
    ]);
    if (!uniqueness.ok) {
      return uniqueness;
    }

    const expectedBaseRevision =
      stored === undefined ? null : (stored.revision ?? 0);

    const put = await ports.putKnowledgeEntry(candidate, expectedBaseRevision);
    if (!put.ok) {
      return put;
    }

    persisted.push(put.value);
    batchPeers.push(put.value);
  }

  return spokeOk({ knowledge_entries: persisted });
}

/**
 * Promote a provisional candidate, then persist via KnowledgeEntryPort.
 */
export async function orchestratePromote(
  ports: BaselinePorts,
  request: PromoteRequest,
): Promise<SpokeResult<PromoteResponse>> {
  const storedResult = await loadStoredKnowledgeEntry(
    ports,
    request.candidate.entry_id,
  );
  if (!storedResult.ok) {
    return storedResult;
  }
  const stored = storedResult.value;
  if (stored !== undefined) {
    if (TERMINAL_KNOWLEDGE_ENTRY_STATUSES.has(stored.status)) {
      return spokeReject(
        SpokeRejectCode.KNOWLEDGE_ENTRY_TERMINAL_STATUS,
        `Stored KnowledgeEntry has terminal status: ${stored.status}`,
        { status: stored.status },
      );
    }

    const revisionGate = assertRevisionMatch(
      request.candidate.revision ?? 0,
      stored.revision ?? 0,
    );
    if (!revisionGate.ok) {
      return revisionGate;
    }
  }

  const validation = validatePromoteRequest(request);
  if (!validation.ok) {
    return validation;
  }

  const accepted = applyPromoteAcceptance(request);
  if (!accepted.ok) {
    return accepted;
  }

  const toPersist =
    stored !== undefined
      ? {
          ...accepted.value,
          revision: (stored.revision ?? 0) + 1,
        }
      : accepted.value;

  const anchorGate = assertAdoptionAnchorPreserved(toPersist, stored);
  if (!anchorGate.ok) {
    return anchorGate;
  }

  const expectedBaseRevision =
    stored === undefined ? null : (stored.revision ?? 0);

  const put = await ports.putKnowledgeEntry(toPersist, expectedBaseRevision);
  if (!put.ok) {
    return put;
  }

  return spokeOk({
    knowledge_entry: put.value,
    ...(request.target_entry_id !== undefined
      ? { superseded_id: request.target_entry_id }
      : {}),
  });
}

/**
 * Validate and persist a Relation: load stored, validate (create vs update),
 * run OCC-aware put. Mirrors orchestrateUpsert.
 */
export async function orchestrateRelate(
  ports: BaselinePorts,
  request: RelateRequest,
): Promise<SpokeResult<RelateResponse>> {
  const storedResult = await loadStoredRelation(
    ports,
    request.relation.relation_id,
  );
  if (!storedResult.ok) {
    return storedResult;
  }
  const stored = storedResult.value;

  const validation = validateRelateRequest(request.relation, {
    stored,
    mode: stored === undefined ? "create" : "update",
  });
  if (!validation.ok) {
    return validation;
  }

  const expectedBaseRevision =
    stored === undefined ? null : (stored.revision ?? 0);

  const put = await ports.putRelation(request.relation, expectedBaseRevision);
  if (!put.ok) {
    return put;
  }

  return spokeOk({ relation: put.value });
}

async function resolveCheckRules(
  ports: BaselinePorts,
  request: CheckRequest,
): Promise<SpokeResult<Rule[]>> {
  const embedded = request.rules ?? [];
  if (request.rule_refs === undefined || request.rule_refs.length === 0) {
    return spokeOk([...embedded]);
  }

  const resolved = await ports.listRules(request.rule_refs);
  if (!resolved.ok) {
    return resolved;
  }

  const merged = [...resolved.value];
  for (const rule of embedded) {
    const index = merged.findIndex((item) => item.rule_id === rule.rule_id);
    if (index >= 0) {
      merged[index] = rule;
    } else {
      merged.push(rule);
    }
  }
  return spokeOk(merged);
}

/**
 * Load scoped data and rules, invoke product checker callback, persist findings.
 */
export async function orchestrateCheck(
  ports: BaselinePorts,
  request: CheckRequest,
  runChecker: (input: CheckRunInput) => SpokeResult<Finding[]>,
): Promise<SpokeResult<CheckResponse>> {
  const cognition = assertSupportedCognitionSelection(
    request.scope.cognition,
    "scope.cognition",
  );
  if (!cognition.ok) {
    return cognition;
  }

  const rulesResult = await resolveCheckRules(ports, request);
  if (!rulesResult.ok) {
    return rulesResult;
  }

  const scope = baselineScope(request.scope);

  const entriesResult = await ports.listKnowledgeEntries(scope);
  if (!entriesResult.ok) {
    return entriesResult;
  }

  const eventsResult = await ports.listTimelineEvents(scope);
  if (!eventsResult.ok) {
    return eventsResult;
  }

  const authorizedEntries = filterKnowledgeEntriesByScope(
    entriesResult.value,
    request.scope,
  );
  if (!authorizedEntries.ok) {
    return authorizedEntries;
  }
  const entries = authorizedEntries.value;
  const events = filterTimelineEventsByScope(eventsResult.value, scope);

  const checkResult = runChecker({
    request,
    entries,
    events,
    rules: rulesResult.value,
  });
  if (!checkResult.ok) {
    return checkResult;
  }

  const put = await ports.putFindings(checkResult.value);
  if (!put.ok) {
    return put;
  }

  return spokeOk({ findings: put.value });
}

function baselineScope<T extends Scope>(scope: T): T {
  if (scope.cognition === undefined) {
    return scope;
  }
  const baseline: T = { ...scope };
  delete baseline.cognition;
  return baseline;
}

/**
 * Payload-dependent gate: a non-empty `exclude_injected` requires the
 * caller-supplied exclusion capability; absent or empty lists are baseline.
 */
function assertAssembleExclusionCapability(
  request: AssembleRequest,
  capabilities: AssembleCapabilities,
): SpokeResult<void> {
  if (
    !capabilities.excludeInjected &&
    request.exclude_injected !== undefined &&
    request.exclude_injected.length > 0
  ) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "exclude_injected requires the negotiated spoke-assemble-exclusion capability",
      { field: "exclude_injected", capability: "spoke-assemble-exclusion" },
    );
  }
  return spokeOk();
}

/**
 * Entry gate: a malformed `knowledge_view` layer set is `INVALID_INPUT` before
 * every capability verdict (cognition, exclusion and view) and before any port
 * read. A schema-valid set, including L2, passes here; receiver support is a
 * later capability decision.
 */
function validateAssembleViewShape(request: AssembleRequest): SpokeResult<void> {
  if (request.knowledge_view === undefined) {
    return spokeOk();
  }
  const shape = validateKnowledgeViewLayers(request.knowledge_view);
  return shape.ok ? spokeOk() : shape;
}

/**
 * Parse the wire `max_entries` hint before any port read or catalog fetch; the
 * builder keeps the same refusal for direct callers.
 */
function validateAssembleMaxEntries(
  request: AssembleRequest,
): SpokeResult<void> {
  const maxEntries = request.max_entries;
  if (maxEntries === undefined) {
    return spokeOk();
  }
  if (!Number.isSafeInteger(maxEntries) || maxEntries < 1) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "maxEntries must be a safe integer >= 1",
      { maxEntries },
    );
  }
  return spokeOk();
}

/**
 * Payload-dependent gate: a requested `knowledge_view` requires the negotiated
 * view capability; its shape was already validated at entry.
 */
function resolveAssembleKnowledgeView(
  request: AssembleRequest,
  capabilities: AssembleCapabilities,
): SpokeResult<ValidatedKnowledgeViewRequest | undefined> {
  const view = request.knowledge_view;
  if (view === undefined) {
    return spokeOk<ValidatedKnowledgeViewRequest | undefined>(undefined);
  }
  // Shape first: a malformed set is INVALID_INPUT whether or not the
  // capability was negotiated.
  const shape = validateKnowledgeViewLayers(view);
  if (!shape.ok) {
    return shape;
  }
  if (!capabilities.knowledgeView) {
    return spokeReject(
      SpokeRejectCode.CAPABILITY_MISSING,
      "knowledge_view requires the negotiated spoke-knowledge-view capability",
      {
        reason: "capability_missing",
        field: "knowledge_view",
        capability: "spoke-knowledge-view",
      },
    );
  }
  return validateKnowledgeViewRequest(view);
}

/**
 * Read provider section catalogs for the already authorized, revision-checked
 * survivors, keyed by `(entry_id, revision)`.
 */
async function loadAssembleSectionCatalogs(
  provider: KnowledgeViewPort,
  entries: readonly KnowledgeEntry[],
): Promise<
  SpokeResult<Map<string, Map<number, KnowledgeViewSectionCatalog>>>
> {
  const catalogs = new Map<string, Map<number, KnowledgeViewSectionCatalog>>();
  for (const entry of entries) {
    const revision = entry.revision;
    if (revision === undefined) {
      continue; // unreachable after validateAssembleCandidateRevisions
    }
    const catalog = await provider.getKnowledgeViewSectionCatalog(
      entry.entry_id,
      revision,
    );
    if (!catalog.ok) {
      return catalog;
    }
    const byRevision = catalogs.get(entry.entry_id) ?? new Map();
    byRevision.set(revision, catalog.value);
    catalogs.set(entry.entry_id, byRevision);
  }
  return spokeOk(catalogs);
}

/**
 * L0 projection returns before reading sections, so a pinned empty catalog
 * serves it without a provider.
 */
function emptyAssembleSectionCatalogs(
  entries: readonly KnowledgeEntry[],
): Map<string, Map<number, KnowledgeViewSectionCatalog>> {
  const catalogs = new Map<string, Map<number, KnowledgeViewSectionCatalog>>();
  for (const entry of entries) {
    const revision = entry.revision;
    if (revision === undefined) {
      continue; // unreachable after validateAssembleCandidateRevisions
    }
    const byRevision = catalogs.get(entry.entry_id) ?? new Map();
    byRevision.set(revision, {
      entry_id: entry.entry_id,
      revision,
      sections: [],
    });
    catalogs.set(entry.entry_id, byRevision);
  }
  return catalogs;
}

/**
 * Query scoped KnowledgeEntries/events, apply scope helpers, build AssemblePacket.
 * A current cognition selection requires the injected product policy; it is
 * called only after authorization and its identity is traced in the packet.
 * Capabilities are caller-supplied negotiated flags; the library never
 * negotiates. A non-empty `exclude_injected` without the exclusion capability
 * rejects before any port I/O.
 */
export async function orchestrateAssemble(
  ports: Pick<
    BaselinePorts,
    "listKnowledgeEntries" | "listTimelineEvents"
  > &
    KnowledgeViewPorts,
  request: AssembleRequest,
  capabilities: AssembleCapabilities,
  currentViewPolicy?: CurrentViewPolicy,
): Promise<SpokeResult<AssembleResponse>> {
  const viewShape = validateAssembleViewShape(request);
  if (!viewShape.ok) {
    return viewShape;
  }

  const cognition = assertSupportedCognitionSelection(
    request.scope.cognition,
    "scope.cognition",
  );
  if (!cognition.ok) {
    return cognition;
  }

  const exclusionGate = assertAssembleExclusionCapability(
    request,
    capabilities,
  );
  if (!exclusionGate.ok) {
    return exclusionGate;
  }

  const knowledgeView = resolveAssembleKnowledgeView(request, capabilities);
  if (!knowledgeView.ok) {
    return knowledgeView;
  }
  // Section catalogs are provider work only for L1; L0 is served without one.
  const servesL1 =
    knowledgeView.value !== undefined &&
    knowledgeView.value.layers.length === 2;
  const viewProvider = servesL1 ? ports.asKnowledgeView?.() : undefined;
  if (servesL1 && viewProvider === undefined) {
    return spokeReject(
      SpokeRejectCode.CAPABILITY_PORT_MISSING,
      "Optional port method missing: getKnowledgeViewSectionCatalog",
      { method: "getKnowledgeViewSectionCatalog" },
    );
  }

  // Refuse an invalid hint before any port read or catalog fetch.
  const maxEntriesGate = validateAssembleMaxEntries(request);
  if (!maxEntriesGate.ok) {
    return maxEntriesGate;
  }

  const scope = baselineScope(request.scope);

  const entriesResult = await ports.listKnowledgeEntries(scope);
  if (!entriesResult.ok) {
    return entriesResult;
  }

  const eventsResult = await ports.listTimelineEvents(scope);
  if (!eventsResult.ok) {
    return eventsResult;
  }

  filterTimelineEventsByScope(eventsResult.value, scope);

  const entries = entriesResult.value.filter((knowledgeEntry) =>
    knowledgeEntryPassesScopeAuthorization(knowledgeEntry, scope),
  );

  let sectionCatalogs:
    | Map<string, Map<number, KnowledgeViewSectionCatalog>>
    | undefined;
  if (knowledgeView.value !== undefined) {
    // Validate every authorized candidate revision before any catalog read so
    // a provider error can never mask the frozen missing-revision refusal.
    const revisionGate = validateAssembleCandidateRevisions(
      entries,
      capabilities,
    );
    if (!revisionGate.ok) {
      return revisionGate;
    }
    // Exclusion first, then `max_entries`: a dropped candidate never needs a
    // catalog and cannot fail the request through one.
    const survivors = selectAssembleSurvivors(entries, {
      excludeInjected: request.exclude_injected,
      maxEntries: request.max_entries,
      capabilities,
    });
    if (viewProvider === undefined) {
      sectionCatalogs = emptyAssembleSectionCatalogs(survivors);
    } else {
      const catalogs = await loadAssembleSectionCatalogs(
        viewProvider,
        survivors,
      );
      if (!catalogs.ok) {
        return catalogs;
      }
      sectionCatalogs = catalogs.value;
    }
  }

  const packetResult = buildAssemblePacket({
    packetId: `assemble:${request.scope.scope_id}`,
    knowledgeEntries: entries,
    maxEntries: request.max_entries,
    extensions: request.extensions,
    cognitionSelection: request.scope.cognition,
    currentViewPolicy,
    excludeInjected: request.exclude_injected,
    ...(knowledgeView.value === undefined
      ? {}
      : { knowledgeView: knowledgeView.value }),
    ...(sectionCatalogs === undefined ? {} : { sectionCatalogs }),
    capabilities,
  });
  if (!packetResult.ok) {
    return packetResult;
  }

  return spokeOk({ packet: packetResult.value });
}

function requirePortMethod(
  ports: object,
  method: string,
): SpokeResult<void> {
  const candidate = (ports as Record<string, unknown>)[method];
  if (typeof candidate !== "function") {
    return spokeReject(
      SpokeRejectCode.CAPABILITY_PORT_MISSING,
      `Optional port method missing: ${method}`,
      { method },
    );
  }
  return spokeOk();
}

function requireForkScope(
  scope: Scope,
): SpokeResult<Scope & { fork_id: ForkId }> {
  if (
    typeof scope.fork_id !== "string" ||
    scope.fork_id.trim().length === 0
  ) {
    return spokeReject(
      SpokeRejectCode.MISSING_REQUIRED_FIELD,
      "Fork orchestration requires scope.fork_id",
      { field: "scope.fork_id" },
    );
  }

  return spokeOk({ ...scope, fork_id: scope.fork_id });
}

/**
 * Project Session computable view via ComputablePort after request validation.
 */
export async function orchestrateProject(
  ports: ComputablePorts,
  request: ProjectRequest,
): Promise<SpokeResult<ProjectResponse>> {
  const capability = requirePortMethod(ports, "project");
  if (!capability.ok) {
    return capability;
  }

  const validation = validateProjectRequest(request);
  if (!validation.ok) {
    return validation;
  }

  return await ports.project(request);
}

/**
 * Compute Session updates via ComputablePort after request validation.
 * Settled-state persistence remains an explicit adapter step.
 */
export async function orchestrateCompute(
  ports: ComputablePorts,
  request: ComputeRequest,
): Promise<SpokeResult<ComputeResponse>> {
  const capability = requirePortMethod(ports, "compute");
  if (!capability.ok) {
    return capability;
  }

  const validation = validateComputeRequest(request);
  if (!validation.ok) {
    return validation;
  }

  return await ports.compute(request);
}

/**
 * Fork-aware check: KE via ScopeQueryPort; timeline via ForkTimelineQueryPort.
 */
export async function orchestrateForkCheck(
  ports: ForkPorts,
  request: CheckRequest,
  runChecker: (input: CheckRunInput) => SpokeResult<Finding[]>,
): Promise<SpokeResult<CheckResponse>> {
  const capability = requirePortMethod(ports, "listForkTimelineEvents");
  if (!capability.ok) {
    return capability;
  }

  const cognition = assertSupportedCognitionSelection(
    request.scope.cognition,
    "scope.cognition",
  );
  if (!cognition.ok) {
    return cognition;
  }

  const forkScope = requireForkScope(request.scope);
  if (!forkScope.ok) {
    return forkScope;
  }

  const rulesResult = await resolveCheckRules(ports, request);
  if (!rulesResult.ok) {
    return rulesResult;
  }

  const scope = baselineScope(request.scope);

  const entriesResult = await ports.listKnowledgeEntries(scope);
  if (!entriesResult.ok) {
    return entriesResult;
  }

  const eventsResult = await ports.listForkTimelineEvents(
    baselineScope(forkScope.value),
  );
  if (!eventsResult.ok) {
    return eventsResult;
  }

  const authorizedEntries = filterKnowledgeEntriesByScope(
    entriesResult.value,
    request.scope,
  );
  if (!authorizedEntries.ok) {
    return authorizedEntries;
  }
  const entries = authorizedEntries.value;
  const events = filterTimelineEventsByScope(eventsResult.value, scope);

  const checkResult = runChecker({
    request,
    entries,
    events,
    rules: rulesResult.value,
  });
  if (!checkResult.ok) {
    return checkResult;
  }

  const put = await ports.putFindings(checkResult.value);
  if (!put.ok) {
    return put;
  }

  return spokeOk({ findings: put.value });
}

/**
 * Fork-aware assemble: KE via ScopeQueryPort; timeline via ForkTimelineQueryPort.
 * Capabilities are caller-supplied negotiated flags; the library never
 * negotiates. A non-empty `exclude_injected` without the exclusion capability
 * rejects before any port I/O.
 */
export async function orchestrateForkAssemble(
  ports: ForkPorts & KnowledgeViewPorts,
  request: AssembleRequest,
  capabilities: AssembleCapabilities,
  currentViewPolicy?: CurrentViewPolicy,
): Promise<SpokeResult<AssembleResponse>> {
  const viewShape = validateAssembleViewShape(request);
  if (!viewShape.ok) {
    return viewShape;
  }

  const capability = requirePortMethod(ports, "listForkTimelineEvents");
  if (!capability.ok) {
    return capability;
  }

  const forkScope = requireForkScope(request.scope);
  if (!forkScope.ok) {
    return forkScope;
  }

  const cognition = assertSupportedCognitionSelection(
    request.scope.cognition,
    "scope.cognition",
  );
  if (!cognition.ok) {
    return cognition;
  }

  const exclusionGate = assertAssembleExclusionCapability(
    request,
    capabilities,
  );
  if (!exclusionGate.ok) {
    return exclusionGate;
  }

  const knowledgeView = resolveAssembleKnowledgeView(request, capabilities);
  if (!knowledgeView.ok) {
    return knowledgeView;
  }
  // Section catalogs are provider work only for L1; L0 is served without one.
  const servesL1 =
    knowledgeView.value !== undefined &&
    knowledgeView.value.layers.length === 2;
  const viewProvider = servesL1 ? ports.asKnowledgeView?.() : undefined;
  if (servesL1 && viewProvider === undefined) {
    return spokeReject(
      SpokeRejectCode.CAPABILITY_PORT_MISSING,
      "Optional port method missing: getKnowledgeViewSectionCatalog",
      { method: "getKnowledgeViewSectionCatalog" },
    );
  }

  // Refuse an invalid hint before any port read or catalog fetch.
  const maxEntriesGate = validateAssembleMaxEntries(request);
  if (!maxEntriesGate.ok) {
    return maxEntriesGate;
  }

  const scope = baselineScope(request.scope);

  const entriesResult = await ports.listKnowledgeEntries(scope);
  if (!entriesResult.ok) {
    return entriesResult;
  }

  const forkEventsScope = { ...forkScope.value };
  delete forkEventsScope.cognition;
  const eventsResult = await ports.listForkTimelineEvents(forkEventsScope);
  if (!eventsResult.ok) {
    return eventsResult;
  }

  filterTimelineEventsByScope(eventsResult.value, scope);

  const entries = entriesResult.value.filter((knowledgeEntry) =>
    knowledgeEntryPassesScopeAuthorization(knowledgeEntry, scope),
  );

  let sectionCatalogs:
    | Map<string, Map<number, KnowledgeViewSectionCatalog>>
    | undefined;
  if (knowledgeView.value !== undefined) {
    // Validate every authorized candidate revision before any catalog read so
    // a provider error can never mask the frozen missing-revision refusal.
    const revisionGate = validateAssembleCandidateRevisions(
      entries,
      capabilities,
    );
    if (!revisionGate.ok) {
      return revisionGate;
    }
    // Exclusion first, then `max_entries`: a dropped candidate never needs a
    // catalog and cannot fail the request through one.
    const survivors = selectAssembleSurvivors(entries, {
      excludeInjected: request.exclude_injected,
      maxEntries: request.max_entries,
      capabilities,
    });
    if (viewProvider === undefined) {
      sectionCatalogs = emptyAssembleSectionCatalogs(survivors);
    } else {
      const catalogs = await loadAssembleSectionCatalogs(
        viewProvider,
        survivors,
      );
      if (!catalogs.ok) {
        return catalogs;
      }
      sectionCatalogs = catalogs.value;
    }
  }

  const packetResult = buildAssemblePacket({
    packetId: `assemble:${request.scope.scope_id}`,
    knowledgeEntries: entries,
    maxEntries: request.max_entries,
    extensions: request.extensions,
    cognitionSelection: request.scope.cognition,
    currentViewPolicy,
    excludeInjected: request.exclude_injected,
    ...(knowledgeView.value === undefined
      ? {}
      : { knowledgeView: knowledgeView.value }),
    ...(sectionCatalogs === undefined ? {} : { sectionCatalogs }),
    capabilities,
  });
  if (!packetResult.ok) {
    return packetResult;
  }

  return spokeOk({ packet: packetResult.value });
}

function assertExtractRequestBoundaries(
  request: ExtractRequest,
): SpokeResult<void> {
  if (typeof request.run_id !== "string" || request.run_id.length === 0) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "ExtractRequest run_id must be a non-empty string",
      { field: "run_id" },
    );
  }

  if (!Array.isArray(request.sources) || request.sources.length === 0) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "ExtractRequest sources must be a non-empty SourceAnchor list",
      { field: "sources" },
    );
  }

  return spokeOk();
}

function requireExtractionLoadMethod(
  ports: ExtractionPort,
): SpokeResult<void> {
  if (ports == null || typeof ports.loadExtractionInput !== "function") {
    return spokeReject(
      SpokeRejectCode.CAPABILITY_PORT_MISSING,
      'Missing ExtractionPort for capability "ke-extraction" (port is null/undefined or loadExtractionInput is not a function)',
      { capability: "ke-extraction" },
    );
  }

  return spokeOk();
}

function assertExtractionCandidatesProvisional(
  candidates: KnowledgeEntry[],
): SpokeResult<void> {
  for (const candidate of candidates) {
    if (TERMINAL_KNOWLEDGE_ENTRY_STATUSES.has(candidate.status)) {
      return spokeReject(
        SpokeRejectCode.CANDIDATE_TERMINAL_STATUS,
        `Candidate KnowledgeEntry has terminal status: ${candidate.status}`,
        { entry_id: candidate.entry_id, status: candidate.status },
      );
    }

    if (candidate.status !== "provisional") {
      return spokeReject(
        SpokeRejectCode.CANDIDATE_NOT_PROVISIONAL,
        `Candidate KnowledgeEntry status must be provisional (got ${candidate.status})`,
        { entry_id: candidate.entry_id, status: candidate.status },
      );
    }
  }

  return spokeOk();
}

/**
 * Extraction: gate request boundaries, load product-defined input through the
 * injected port, await the injected extraction callback exactly once, gate
 * candidate statuses, then assemble the success response with the caller's
 * exact run id and the supplied advisory metadata. No manifest lookup,
 * persistence, status upgrade, or promote.
 */
export async function orchestrateExtract(
  ports: ExtractionPort,
  request: ExtractRequest,
  runExtractor: RunExtractor,
): Promise<SpokeResult<ExtractResponse>> {
  const boundaries = assertExtractRequestBoundaries(request);
  if (!boundaries.ok) {
    return boundaries;
  }

  const capability = requireExtractionLoadMethod(ports);
  if (!capability.ok) {
    return capability;
  }

  const loaded = await ports.loadExtractionInput(request);
  if (!loaded.ok) {
    return loaded;
  }

  const extracted = await runExtractor({ request, input: loaded.value });
  if (!extracted.ok) {
    return extracted;
  }

  const candidates = extracted.value.candidates;
  const candidateGate = assertExtractionCandidatesProvisional(candidates);
  if (!candidateGate.ok) {
    return candidateGate;
  }

  const { method, coverage_hint: coverageHint } = extracted.value;

  return spokeOk({
    candidates,
    run: {
      run_id: request.run_id,
      ...(typeof method === "string" && method.length > 0 ? { method } : {}),
      ...(coverageHint !== undefined ? { coverage_hint: coverageHint } : {}),
    },
  });
}
