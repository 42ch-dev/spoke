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

export type AssembleExclusionPair = {
  entry_id: string;
  revision: number;
};

export type BuildAssemblePacketInput = {
  packetId: string;
  knowledgeEntries: KnowledgeEntry[];
  extensions?: ExtensionMap;
  maxEntries?: number;
  cognitionSelection?: CognitionSelection;
  currentViewPolicy?: CurrentViewPolicy;
  excludeInjected?: AssembleExclusionPair[];
  capabilities: AssembleCapabilities;
};

/**
 * Build a wire-valid AssemblePacket from KnowledgeEntries (order-preserving truncate only).
 *
 * Order: validate the full authorized set (including capability-gated
 * revisions) → compose entries with `revision` under either capability →
 * cognition projection from the original authorized set → exact-pair
 * exclusion → `maxEntries` truncation.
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

  const revisionCapability = capabilities.excludeInjected
    ? "spoke-assemble-exclusion"
    : "spoke-knowledge-view";
  const composeRevision =
    capabilities.excludeInjected || capabilities.knowledgeView;

  // Fail closed on the full authorized set before cognition, exclusion and
  // truncation: a capability-gated candidate must carry an exact integer
  // revision in [0, 2^53] (never synthesized, never a wildcard, never
  // silently omitted).
  if (composeRevision) {
    for (const knowledgeEntry of knowledgeEntries) {
      if (!isRevisionInteger(knowledgeEntry.revision)) {
        return spokeReject(
          SpokeRejectCode.INVALID_PACKET_INPUT,
          "Capability-gated assemble candidate must carry an exact integer revision in [0, 2^53]",
          {
            entry_id: knowledgeEntry.entry_id,
            field: "revision",
            capability: revisionCapability,
          },
        );
      }
    }
  }

  const entries = knowledgeEntries.map((knowledgeEntry) => {
    const entry = knowledgeEntryToAssembleEntry(knowledgeEntry);
    if (composeRevision) {
      entry.revision = knowledgeEntry.revision;
    }
    return entry;
  });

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

  // Exact-pair exclusion over the composed entries; stale, duplicate,
  // unauthorized, nonexistent and out-of-scope pairs are no-ops.
  const pairs = capabilities.excludeInjected ? (excludeInjected ?? []) : [];
  const pairIndex = new Map<string, Set<number>>();
  for (const pair of pairs) {
    const revisions = pairIndex.get(pair.entry_id) ?? new Set<number>();
    revisions.add(pair.revision);
    pairIndex.set(pair.entry_id, revisions);
  }
  const survivingEntries =
    pairIndex.size === 0
      ? entries
      : entries.filter(
          (entry) =>
            entry.revision === undefined ||
            !pairIndex.get(entry.entry_id)?.has(entry.revision),
        );
  if (maxEntries !== undefined && maxEntries < survivingEntries.length) {
    // Truncate in place: the survivor array is builder-owned, so applying the
    // limit needs no copy.
    survivingEntries.length = maxEntries;
  }

  return spokeOk({
    schema_version: DEFAULT_SCHEMA_VERSION,
    packet_id: packetId,
    entries: survivingEntries,
    extensions: extensions ?? {},
    ...(cognition === undefined ? {} : { cognition }),
  });
}
