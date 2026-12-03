import type {
  AssemblePacket,
  CognitionSelection,
  ExtensionMap,
  KnowledgeEntry,
} from "@42ch/spoke-schemas";

import {
  projectCognitionRecords,
  type CognitionProjection,
  type CurrentViewPolicy,
} from "../cognition/select.js";
import { spokeOk, spokeReject, type SpokeResult } from "../result.js";
import { SpokeRejectCode } from "../result.js";
import {
  projectKnowledgeViewEntry,
  type KnowledgeViewSectionCatalog,
  type ValidatedKnowledgeViewRequest,
} from "../knowledge-view.js";
import {
  assertSupportedCognitionSelection,
  cognitionRecordsOfAuthorizedEntries,
} from "../scope/match.js";
import { isRevisionInteger } from "../wire-scalars.js";

type AssembleEntry = AssemblePacket["entries"][number];

const DEFAULT_SCHEMA_VERSION = 1;

function extractSnippet(knowledgeEntry: KnowledgeEntry): string | undefined {
  const { body } = knowledgeEntry;

  if (typeof body !== "object" || body === null || Array.isArray(body)) {
    return undefined;
  }

  const summary = body.summary;

  if (typeof summary !== "string") {
    return undefined;
  }

  const trimmed = summary.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

function validateAssembleKnowledgeEntry(
  knowledgeEntry: KnowledgeEntry,
): SpokeResult<void> {
  if (
    typeof knowledgeEntry.body !== "object" ||
    knowledgeEntry.body === null ||
    Array.isArray(knowledgeEntry.body)
  ) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "KnowledgeEntry body must be an object",
      { entry_id: knowledgeEntry.entry_id, field: "body" },
    );
  }

  if (typeof knowledgeEntry.canonical_name !== "string") {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "KnowledgeEntry canonical_name must be a string",
      {
        entry_id: knowledgeEntry.entry_id,
        field: "canonical_name",
      },
    );
  }

  if (knowledgeEntry.canonical_name.trim().length === 0) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "KnowledgeEntry canonical_name must be non-empty",
      {
        entry_id: knowledgeEntry.entry_id,
        field: "canonical_name",
      },
    );
  }

  return spokeOk();
}

/**
 * Map a KnowledgeEntry to a slim AssembleEntry per wire rules.
 */
export function knowledgeEntryToAssembleEntry(
  knowledgeEntry: KnowledgeEntry,
): AssembleEntry {
  const entry: AssembleEntry = {
    entry_id: knowledgeEntry.entry_id,
    entry_type: knowledgeEntry.entry_type,
    canonical_name: knowledgeEntry.canonical_name,
  };

  const snippet = extractSnippet(knowledgeEntry);
  if (snippet !== undefined) {
    entry.snippet = snippet;
  }

  return entry;
}

export type AssembleCapabilities = {
  excludeInjected: boolean;
  knowledgeView: boolean;
};

/**
 * Fail closed on the full authorized set before cognition, exclusion and
 * truncation: a capability-gated candidate must carry an exact integer
 * revision in [0, 2^53] (never synthesized, never a wildcard, never silently
 * omitted). Exclusion takes attribution precedence when it is active.
 *
 * Shared by the builder and by orchestration's pre-catalog-read gate so one
 * rule governs both.
 */
export function validateAssembleCandidateRevisions(
  knowledgeEntries: readonly KnowledgeEntry[],
  capabilities: AssembleCapabilities,
): SpokeResult<void> {
  if (!capabilities.excludeInjected && !capabilities.knowledgeView) {
    return spokeOk();
  }
  const capability = capabilities.excludeInjected
    ? "spoke-assemble-exclusion"
    : "spoke-knowledge-view";
  for (const knowledgeEntry of knowledgeEntries) {
    if (!isRevisionInteger(knowledgeEntry.revision)) {
      return spokeReject(
        SpokeRejectCode.INVALID_PACKET_INPUT,
        "Capability-gated assemble candidate must carry an exact integer revision in [0, 2^53]",
        {
          entry_id: knowledgeEntry.entry_id,
          field: "revision",
          capability,
        },
      );
    }
  }
  return spokeOk();
}

export type AssembleExclusionPair = {
  entry_id: string;
  revision: number;
};

export type AssembleSurvivorInput = {
  excludeInjected?: AssembleExclusionPair[];
  maxEntries?: number;
  capabilities: AssembleCapabilities;
};

/**
 * Select the candidates a packet may serve, in input order: exact-pair
 * exclusion under the negotiated capability, then `max_entries`.
 *
 * Shared with orchestration so section catalogs are read only for survivors;
 * an invalid `maxEntries` is not applied here and stays the builder's refusal.
 */
export function selectAssembleSurvivors(
  knowledgeEntries: readonly KnowledgeEntry[],
  input: AssembleSurvivorInput,
): readonly KnowledgeEntry[] {
  const pairs = input.capabilities.excludeInjected
    ? (input.excludeInjected ?? [])
    : [];
  let survivors = knowledgeEntries;
  if (pairs.length > 0) {
    const pairIndex = new Map<string, Set<number>>();
    for (const pair of pairs) {
      const revisions = pairIndex.get(pair.entry_id) ?? new Set<number>();
      revisions.add(pair.revision);
      pairIndex.set(pair.entry_id, revisions);
    }
    survivors = knowledgeEntries.filter(
      (entry) =>
        entry.revision === undefined ||
        !pairIndex.get(entry.entry_id)?.has(entry.revision),
    );
  }
  const { maxEntries } = input;
  if (
    maxEntries !== undefined &&
    Number.isSafeInteger(maxEntries) &&
    maxEntries >= 1 &&
    maxEntries < survivors.length
  ) {
    survivors = survivors.slice(0, maxEntries);
  }
  return survivors;
}

export type BuildAssemblePacketInput = {
  packetId: string;
  knowledgeEntries: KnowledgeEntry[];
  extensions?: ExtensionMap;
  maxEntries?: number;
  cognitionSelection?: CognitionSelection;
  currentViewPolicy?: CurrentViewPolicy;
  excludeInjected?: AssembleExclusionPair[];
  /** Validated view request; view fields appear only when present and capable. */
  knowledgeView?: ValidatedKnowledgeViewRequest;
  /** Authorized provider catalogs keyed by `(entry_id, revision)`. */
  sectionCatalogs?: ReadonlyMap<
    string,
    ReadonlyMap<number, KnowledgeViewSectionCatalog>
  >;
  capabilities: AssembleCapabilities;
};

/**
 * Build a wire-valid AssemblePacket from KnowledgeEntries (order-preserving truncate only).
 *
 * Order: validate the full authorized set (including capability-gated
 * revisions) → cognition projection from the original authorized set →
 * exact-pair exclusion and `maxEntries` truncation → compose only the
 * survivors with `revision` under either capability and the requested view
 * fields (`summary`, `layers`, `outline`) under `spoke-knowledge-view`. An
 * excluded or truncated candidate never reaches a catalog.
 */
export function buildAssemblePacket(
  input: BuildAssemblePacketInput,
): SpokeResult<AssemblePacket> {
  const {
    packetId,
    knowledgeEntries,
    extensions,
    maxEntries,
    cognitionSelection,
    currentViewPolicy,
    excludeInjected,
    knowledgeView,
    sectionCatalogs,
    capabilities,
  } = input;

  if (typeof packetId !== "string" || packetId.trim().length === 0) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "packetId must be a non-empty string",
      { packetId },
    );
  }

  if (maxEntries !== undefined) {
    if (!Number.isSafeInteger(maxEntries) || maxEntries < 1) {
      return spokeReject(
        SpokeRejectCode.INVALID_PACKET_INPUT,
        "maxEntries must be a safe integer >= 1",
        { maxEntries },
      );
    }
  }

  for (const knowledgeEntry of knowledgeEntries) {
    const knowledgeEntryResult = validateAssembleKnowledgeEntry(knowledgeEntry);
    if (!knowledgeEntryResult.ok) {
      return knowledgeEntryResult;
    }
  }

  // Fail closed: a non-empty exclusion list without the negotiated capability
  // is never silently dropped (the orchestrator rejects the same input).
  if (
    !capabilities.excludeInjected &&
    excludeInjected !== undefined &&
    excludeInjected.length > 0
  ) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "exclude_injected requires the negotiated spoke-assemble-exclusion capability",
      { field: "exclude_injected", capability: "spoke-assemble-exclusion" },
    );
  }

  // A requested view without the negotiated capability is never silently
  // served as a baseline entry (no requested layer is dropped).
  if (knowledgeView !== undefined && !capabilities.knowledgeView) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "knowledge_view requires the negotiated spoke-knowledge-view capability",
      { field: "knowledge_view", capability: "spoke-knowledge-view" },
    );
  }

  const composeRevision =
    capabilities.excludeInjected || capabilities.knowledgeView;

  const revisionGate = validateAssembleCandidateRevisions(
    knowledgeEntries,
    capabilities,
  );
  if (!revisionGate.ok) {
    return revisionGate;
  }

  // Survivors first: a dropped candidate must never need a catalog.
  const survivors = selectAssembleSurvivors(knowledgeEntries, {
    excludeInjected,
    maxEntries,
    capabilities,
  });

  const entries: AssembleEntry[] = [];
  for (const knowledgeEntry of survivors) {
    const entry = knowledgeEntryToAssembleEntry(knowledgeEntry);
    if (composeRevision) {
      entry.revision = knowledgeEntry.revision;
    }
    if (knowledgeView !== undefined) {
      // The revision gate above guarantees a concrete revision here; an
      // unversioned candidate can never match an authorized catalog.
      const revision = knowledgeEntry.revision ?? -1;
      // L0 reads no sections, so an L0-only view ignores caller catalogs and
      // uses the pinned empty one. L1 still requires the provider's catalog.
      const catalog =
        knowledgeView.layers.length === 1
          ? { entry_id: knowledgeEntry.entry_id, revision, sections: [] }
          : sectionCatalogs?.get(knowledgeEntry.entry_id)?.get(revision);
      if (catalog === undefined) {
        return spokeReject(
          SpokeRejectCode.INVALID_PACKET_INPUT,
          "provider section catalog missing for the pinned entry revision",
          { entry_id: knowledgeEntry.entry_id, field: "sections" },
        );
      }
      const projected = projectKnowledgeViewEntry(
        knowledgeEntry,
        knowledgeView,
        catalog,
      );
      if (!projected.ok) {
        return projected;
      }
      if (projected.value.summary !== undefined) {
        entry.summary = projected.value.summary;
      }
      entry.layers = projected.value.layers;
      if (projected.value.outline !== undefined) {
        entry.outline = projected.value.outline;
      }
    }
    entries.push(entry);
  }

  let cognition: CognitionProjection | undefined;
  if (cognitionSelection !== undefined) {
    const supported = assertSupportedCognitionSelection(
      cognitionSelection,
      "cognitionSelection",
    );
    if (!supported.ok) {
      return supported;
    }

    const recordsResult = cognitionRecordsOfAuthorizedEntries(knowledgeEntries);
    if (!recordsResult.ok) {
      return recordsResult;
    }

    const projectionResult = projectCognitionRecords(
      recordsResult.value,
      cognitionSelection,
      currentViewPolicy,
    );
    if (!projectionResult.ok) {
      return projectionResult;
    }
    cognition = projectionResult.value;
  }

  // Exact-pair exclusion and `maxEntries` ran before composition; stale,
  // duplicate, unauthorized, nonexistent and out-of-scope pairs were no-ops.
  return spokeOk({
    schema_version: DEFAULT_SCHEMA_VERSION,
    packet_id: packetId,
    entries,
    extensions: extensions ?? {},
    ...(cognition === undefined ? {} : { cognition }),
  });
}
