/**
 * Capability-gated knowledge view projection (spoke-knowledge-view).
 *
 * Pure L0/L1 projection over an authorized `KnowledgeEntry`, a validated
 * `KnowledgeViewRequest`, and the provider-owned section catalog for the
 * entry's pinned revision. The provider owns section discovery, ids, labels,
 * text and outline order; this module only validates and packages those
 * facts into deterministic hydration handles.
 */

import { sha256 } from "@noble/hashes/sha2.js";
import { bytesToHex } from "@noble/hashes/utils.js";

import type {
  HydrationHandle,
  KnowledgeEntry,
  KnowledgeViewEntry,
  KnowledgeViewRequest,
} from "@42ch/spoke-schemas";

import {
  SpokeRejectCode,
  spokeOk,
  spokeReject,
  type SpokeReject,
  type SpokeResult,
} from "./result.js";

/** Capability flag that gates the M4 view surface. */
export const KNOWLEDGE_VIEW_CAPABILITY = "spoke-knowledge-view";

/** One provider-defined section of an entry's canonical representation. */
export interface KnowledgeViewSection {
  /** Opaque and stable only within one `(entry_id, revision)`. */
  section_id: string;
  /** Required navigation text. */
  label: string;
  /** Exact section text; its UTF-8 byte length becomes the handle `byte_size`. */
  text: string;
  /** Optional half-open UTF-8 byte range within the canonical representation. */
  byte_range?: KnowledgeViewSectionByteRange;
  /** Optional digest over the exact UTF-8 section bytes. */
  digest?: KnowledgeViewSectionDigest;
}

/** Provider-declared half-open UTF-8 byte range. */
export interface KnowledgeViewSectionByteRange {
  start: number;
  end: number;
}

/** Provider-declared digest of the section bytes. */
export interface KnowledgeViewSectionDigest {
  algorithm: string;
  value: string;
}

/** Provider section catalog for exactly one `(entry_id, revision)`. */
export interface KnowledgeViewSectionCatalog {
  entry_id: string;
  revision: number;
  sections: KnowledgeViewSection[];
}

/** Shape-validated request: the set is now a canonical layer list. */
export interface ValidatedKnowledgeViewRequest {
  layers: ["l0"] | ["l0", "l1"];
}

const SHA256_HEX = /^[0-9a-f]{64}$/;
const utf8Encoder = new TextEncoder();

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.length > 0;
}

function isByteOffset(value: unknown): value is number {
  return (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    value <= 2 ** 53
  );
}

function sectionReject(
  entryId: string,
  field: string,
  message: string,
  sectionId?: string,
): SpokeReject {
  return spokeReject(SpokeRejectCode.INVALID_PACKET_INPUT, message, {
    entry_id: entryId,
    ...(sectionId === undefined ? {} : { section_id: sectionId }),
    field,
  });
}

/**
 * Shape-only layer validation: non-empty, unique, known layer strings.
 *
 * `l2` is schema-valid here; whether the receiver can serve it is a separate
 * decision made only after shape validity (ADR: shape first, then gate).
 */
export function validateKnowledgeViewLayers(
  request: KnowledgeViewRequest,
): SpokeResult<Array<"l0" | "l1" | "l2">> {
  const layers = (request as { layers?: unknown } | null | undefined)?.layers;
  if (!Array.isArray(layers) || layers.length === 0) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "knowledge view layers must be a non-empty array",
      { field: "layers" },
    );
  }
  const seen = new Set<string>();
  for (const layer of layers as unknown[]) {
    if (layer !== "l0" && layer !== "l1" && layer !== "l2") {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        "knowledge view layer is outside l0/l1/l2",
        { field: "layers" },
      );
    }
    if (seen.has(layer)) {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        "knowledge view layers must be unique",
        { field: "layers" },
      );
    }
    seen.add(layer);
  }
  return spokeOk([...seen] as Array<"l0" | "l1" | "l2">);
}

/**
 * Validate the requested layer set.
 *
 * Malformed sets (empty, duplicate, unknown value) are ordinary shape
 * failures: `INVALID_INPUT` with no `details.reason`. `l2` is schema-valid
 * but receiver-unsupported for get/list/assemble and is refused as
 * `unsupported_view_layer` after shape validity. No layer is silently dropped.
 */
export function validateKnowledgeViewRequest(
  request: KnowledgeViewRequest,
): SpokeResult<ValidatedKnowledgeViewRequest> {
  const shape = validateKnowledgeViewLayers(request);
  if (!shape.ok) {
    return shape;
  }
  if (shape.value.includes("l2")) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "l2 is served only by knowledge.hydrate",
      { reason: "unsupported_view_layer", layer: "l2" },
    );
  }
  return spokeOk({
    layers: shape.value.includes("l1") ? ["l0", "l1"] : ["l0"],
  });
}

function projectHandle(
  entryId: string,
  revision: number,
  section: KnowledgeViewSection,
): SpokeResult<HydrationHandle> {
  if (!isNonEmptyString(section.section_id)) {
    return sectionReject(
      entryId,
      "section_id",
      "provider section_id must be a non-empty string",
    );
  }
  if (!isNonEmptyString(section.label)) {
    return sectionReject(
      entryId,
      "label",
      "provider section label must be a non-empty string",
      section.section_id,
    );
  }
  if (typeof section.text !== "string") {
    return sectionReject(
      entryId,
      "text",
      "provider section text must be a string",
      section.section_id,
    );
  }

  const sectionBytes = utf8Encoder.encode(section.text);
  const byteSize = sectionBytes.length;
  const handle: HydrationHandle = {
    entry_id: entryId,
    revision,
    section_id: section.section_id,
    label: section.label,
    byte_size: byteSize,
  };

  if (section.byte_range !== undefined) {
    const range: unknown = section.byte_range;
    const start = isPlainObject(range) ? range.start : undefined;
    const end = isPlainObject(range) ? range.end : undefined;
    if (
      !isByteOffset(start) ||
      !isByteOffset(end) ||
      start > end ||
      end - start !== byteSize
    ) {
      return sectionReject(
        entryId,
        "byte_range",
        "provider byte_range must be a consistent half-open UTF-8 range",
        section.section_id,
      );
    }
    handle.byte_range = { start, end };
  }

  if (section.digest !== undefined) {
    const digest: unknown = section.digest;
    const algorithm = isPlainObject(digest) ? digest.algorithm : undefined;
    const value = isPlainObject(digest) ? digest.value : undefined;
    if (
      algorithm !== "sha256" ||
      typeof value !== "string" ||
      !SHA256_HEX.test(value)
    ) {
      return sectionReject(
        entryId,
        "digest",
        "provider digest must be a lowercase sha256 hex value",
        section.section_id,
      );
    }
    if (value !== bytesToHex(sha256(sectionBytes))) {
      return sectionReject(
        entryId,
        "digest",
        "provider digest does not match the section bytes",
        section.section_id,
      );
    }
    handle.digest = { algorithm: "sha256", value };
  }

  return spokeOk(handle);
}

/**
 * Project one authorized entry into its bare `KnowledgeViewEntry`.
 *
 * The whole projection fails closed on an absent revision or malformed
 * provider catalog data: no candidate is silently dropped, and no partial
 * view is returned.
 */
export function projectKnowledgeViewEntry(
  entry: KnowledgeEntry,
  request: ValidatedKnowledgeViewRequest,
  catalog: KnowledgeViewSectionCatalog,
): SpokeResult<KnowledgeViewEntry> {
  const revision = entry.revision;
  if (
    typeof revision !== "number" ||
    !Number.isInteger(revision) ||
    revision < 0 ||
    revision > 2 ** 53
  ) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "knowledge view candidate requires a concrete revision",
      {
        entry_id: entry.entry_id,
        field: "revision",
        capability: KNOWLEDGE_VIEW_CAPABILITY,
      },
    );
  }
  if (
    !catalog ||
    catalog.entry_id !== entry.entry_id ||
    catalog.revision !== revision ||
    !Array.isArray(catalog.sections)
  ) {
    return spokeReject(
      SpokeRejectCode.INVALID_PACKET_INPUT,
      "provider section catalog does not match the pinned entry revision",
      { entry_id: entry.entry_id, field: "sections" },
    );
  }

  const view: KnowledgeViewEntry = {
    entry_id: entry.entry_id,
    entry_type: entry.entry_type,
    canonical_name: entry.canonical_name,
    revision,
    layers: ["l0"],
  };
  const summary = entry.body?.summary;
  if (typeof summary === "string") {
    view.summary = summary;
  }

  const carriesL1 = request.layers.length === 2;
  if (!carriesL1) {
    return spokeOk(view);
  }

  const outline: HydrationHandle[] = [];
  const seenSectionIds = new Set<string>();
  for (const section of catalog.sections) {
    if (!isPlainObject(section)) {
      return sectionReject(
        entry.entry_id,
        "sections",
        "provider section must be an object",
      );
    }
    const projected = projectHandle(entry.entry_id, revision, section);
    if (!projected.ok) {
      return projected;
    }
    if (seenSectionIds.has(projected.value.section_id)) {
      return sectionReject(
        entry.entry_id,
        "section_id",
        "provider section_id must be unique within one revision",
        projected.value.section_id,
      );
    }
    seenSectionIds.add(projected.value.section_id);
    outline.push(projected.value);
  }
  view.layers = ["l0", "l1"];
  view.outline = outline;
  return spokeOk(view);
}
