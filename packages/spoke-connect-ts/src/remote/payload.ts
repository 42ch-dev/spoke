/**
 * Success-payload shape validation for `RemoteAdapter` invoke responses
 * (frozen contract §5.2 / §8.2 — Rust parity).
 *
 * The Rust adapter deserializes the success `payload` into the expected wire
 * type (`serde_json::from_value::<T>`); a payload that does not deserialize
 * rejects with `INTERNAL_ERROR` `details.kind = "transport"`. This module
 * mirrors that rejection for the TS side, where the generic `T` would
 * otherwise flow through `spokeOk` unvalidated (`spokeOk(garbage)`).
 *
 * Scope: the structural surface of the required fields — top-level JSON kind,
 * required-field presence, and the primitive JSON kind of each required
 * field (types mirrored from `schemas/data/*.schema.json`). Recursive
 * schema-level validation (enum membership, nested object bodies) is the
 * schema package's job and is intentionally not duplicated here.
 */

import canonicalize from "canonicalize";
import { sha256 } from "@noble/hashes/sha2.js";
import { bytesToHex } from "@noble/hashes/utils.js";

import {
  decodeHistoryCursor,
  isRevisionInteger,
  isStrictTimestamp,
  isValidSourceAnchor,
  validateCognitionProjection,
  type HistoryCursorBinding,
} from "@42ch/spoke-operations";
import type { HydrationHandle } from "@42ch/spoke-schemas";

type FieldKind =
  | "string"
  | "number"
  | "object"
  | "array"
  | "boolean"
  | "datetime"
  | "schema_version"
  | "revision"
  | "record_revision";

interface Field {
  name: string;
  kind: FieldKind;
  optional?: boolean;
  nested?: readonly Field[];
  elements?: readonly Field[];
}

interface SuccessShape {
  kind: "object" | "array";
  fields: readonly Field[];
}

const SOURCE_ANCHOR_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
] as const satisfies readonly Field[];

const ADOPTION_ANCHOR_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "source_revision", kind: "revision" },
] as const satisfies readonly Field[];

const KNOWLEDGE_ENTRY_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "entry_id", kind: "string" },
  { name: "entry_type", kind: "string" },
  { name: "canonical_name", kind: "string" },
  { name: "status", kind: "string" },
  { name: "body", kind: "object" },
  { name: "extensions", kind: "object" },
  {
    name: "source_anchor",
    kind: "object",
    optional: true,
    nested: SOURCE_ANCHOR_SCALARS,
  },
  {
    name: "adoption_anchor",
    kind: "object",
    optional: true,
    nested: ADOPTION_ANCHOR_SCALARS,
  },
  { name: "revision", kind: "revision", optional: true },
  { name: "created_at", kind: "datetime", optional: true },
  { name: "updated_at", kind: "datetime", optional: true },
  { name: "modules", kind: "object", optional: true },
  { name: "owner", kind: "string", optional: true },
  { name: "disclosure", kind: "string", optional: true },
] as const satisfies readonly Field[];

const HYDRATION_HANDLE_FIELDS = [
  { name: "entry_id", kind: "string" },
  { name: "revision", kind: "revision" },
  { name: "section_id", kind: "string" },
  { name: "label", kind: "string" },
  { name: "byte_size", kind: "revision" },
  {
    name: "byte_range",
    kind: "object",
    optional: true,
    nested: [
      { name: "start", kind: "revision" },
      { name: "end", kind: "revision" },
    ],
  },
  {
    name: "digest",
    kind: "object",
    optional: true,
    nested: [
      { name: "algorithm", kind: "string" },
      { name: "value", kind: "string" },
    ],
  },
] as const satisfies readonly Field[];

const KNOWLEDGE_VIEW_ENTRY_FIELDS = [
  { name: "entry_id", kind: "string" },
  { name: "entry_type", kind: "string" },
  { name: "canonical_name", kind: "string" },
  { name: "revision", kind: "revision" },
  { name: "summary", kind: "string", optional: true },
  { name: "layers", kind: "array" },
  { name: "outline", kind: "array", optional: true },
] as const satisfies readonly Field[];

const RELATION_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "relation_id", kind: "string" },
  { name: "relation_type", kind: "string" },
  { name: "from_id", kind: "string" },
  { name: "to_id", kind: "string" },
  { name: "extensions", kind: "object" },
  { name: "revision", kind: "revision", optional: true },
  { name: "created_at", kind: "datetime", optional: true },
  { name: "updated_at", kind: "datetime", optional: true },
  { name: "label", kind: "string", optional: true },
  { name: "metadata", kind: "object", optional: true },
] as const satisfies readonly Field[];

const FINDING_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "finding_id", kind: "string" },
  { name: "severity", kind: "string" },
  { name: "status", kind: "string" },
  { name: "title", kind: "string" },
  { name: "description", kind: "string" },
  { name: "extensions", kind: "object" },
  { name: "created_at", kind: "datetime", optional: true },
  { name: "updated_at", kind: "datetime", optional: true },
  {
    name: "source_anchor",
    kind: "object",
    optional: true,
    nested: SOURCE_ANCHOR_SCALARS,
  },
  { name: "text_position", kind: "object", optional: true },
] as const satisfies readonly Field[];

const RULE_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "rule_id", kind: "string" },
  { name: "canonical_name", kind: "string" },
  { name: "kind", kind: "string" },
  { name: "extensions", kind: "object" },
  { name: "created_at", kind: "datetime", optional: true },
  { name: "updated_at", kind: "datetime", optional: true },
] as const satisfies readonly Field[];

const TIMELINE_EVENT_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "timeline_event_id", kind: "string" },
  { name: "canonical_name", kind: "string" },
  { name: "extensions", kind: "object" },
  { name: "created_at", kind: "datetime", optional: true },
  { name: "updated_at", kind: "datetime", optional: true },
] as const satisfies readonly Field[];

const HOST_MANIFEST_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "host_id", kind: "string" },
  { name: "roles", kind: "array" },
  { name: "capabilities", kind: "array" },
  { name: "namespaces", kind: "array" },
  { name: "extensions", kind: "object" },
] as const satisfies readonly Field[];

const MEMORY_RECEIPT_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "receipt_id", kind: "string" },
  { name: "op", kind: "string" },
  { name: "space_id", kind: "string" },
  { name: "requester_principal_id", kind: "string" },
  { name: "payload_digest", kind: "string" },
  { name: "status", kind: "string" },
  { name: "created_at", kind: "datetime" },
  { name: "completed_at", kind: "datetime", optional: true },
  { name: "extensions", kind: "object" },
] as const satisfies readonly Field[];

const MEMORY_GRANT_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "created_at", kind: "datetime" },
  { name: "expires_at", kind: "datetime" },
  { name: "revoked_at", kind: "datetime" },
  { name: "revision", kind: "revision" },
] as const satisfies readonly Field[];

const MEMORY_CANDIDATE_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "occurred_at", kind: "datetime" },
  { name: "created_at", kind: "datetime" },
  { name: "expires_at", kind: "datetime" },
  { name: "revision", kind: "revision" },
] as const satisfies readonly Field[];

const MEMORY_RECORD_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "occurred_at", kind: "datetime" },
  { name: "created_at", kind: "datetime" },
  { name: "updated_at", kind: "datetime" },
  { name: "revision", kind: "record_revision" },
  {
    name: "provenance",
    kind: "object",
    nested: [{ name: "captured_at", kind: "datetime" }],
  },
  {
    name: "import_ref",
    kind: "object",
    optional: true,
    nested: [{ name: "source_revision", kind: "revision" }],
  },
  {
    name: "tombstone",
    kind: "object",
    optional: true,
    nested: [{ name: "deleted_at", kind: "datetime" }],
  },
] as const satisfies readonly Field[];

const MEMORY_SPACE_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "created_at", kind: "datetime" },
  { name: "revision", kind: "revision" },
] as const satisfies readonly Field[];

const SUBJECT_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "created_at", kind: "datetime" },
  { name: "revision", kind: "revision" },
] as const satisfies readonly Field[];

const MEMORY_PROFILE_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "created_at", kind: "datetime" },
  { name: "updated_at", kind: "datetime" },
  { name: "revision", kind: "revision" },
] as const satisfies readonly Field[];

const MEMORY_REFLECTION_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "created_at", kind: "datetime" },
  { name: "revision", kind: "revision" },
] as const satisfies readonly Field[];

const MEMORY_EXPORT_HEADER_SCALARS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "created_at", kind: "datetime" },
  { name: "extensions", kind: "object", optional: true },
] as const satisfies readonly Field[];

const MEMORY_RECEIPT_SUMMARY_SCALARS = [
  { name: "created_at", kind: "datetime" },
] as const satisfies readonly Field[];

const MEMORY_GRANT_SUMMARY_SCALARS = [
  { name: "revision", kind: "revision" },
] as const satisfies readonly Field[];

const MEMORY_EXPORT_CHUNK_FIELDS = [
  { name: "export_id", kind: "string" },
  { name: "chunk_ordinal", kind: "number" },
  { name: "chunk_count", kind: "number" },
  { name: "bundle_digest", kind: "string" },
  { name: "chunk_digest", kind: "string" },
  { name: "bytes", kind: "number" },
  {
    name: "header",
    kind: "object",
    optional: true,
    nested: MEMORY_EXPORT_HEADER_SCALARS,
  },
  {
    name: "subjects",
    kind: "array",
    optional: true,
    elements: SUBJECT_SCALARS,
  },
  {
    name: "records",
    kind: "array",
    optional: true,
    elements: MEMORY_RECORD_SCALARS,
  },
  {
    name: "profiles",
    kind: "array",
    optional: true,
    elements: MEMORY_PROFILE_SCALARS,
  },
  {
    name: "reflections",
    kind: "array",
    optional: true,
    elements: MEMORY_REFLECTION_SCALARS,
  },
  {
    name: "candidates",
    kind: "array",
    optional: true,
    elements: MEMORY_CANDIDATE_SCALARS,
  },
  {
    name: "receipt_summaries",
    kind: "array",
    optional: true,
    elements: MEMORY_RECEIPT_SUMMARY_SCALARS,
  },
  {
    name: "grants",
    kind: "array",
    optional: true,
    elements: MEMORY_GRANT_SUMMARY_SCALARS,
  },
] as const satisfies readonly Field[];

const MEMORY_DESCRIBE_FIELDS = [
  { name: "memory_protocol_version", kind: "number" },
  { name: "capabilities", kind: "array" },
  { name: "limits", kind: "object" },
  { name: "required_profile_kinds", kind: "array" },
  { name: "engine_policy_version", kind: "string" },
] as const satisfies readonly Field[];

const MEMORY_RECALL_FIELDS = [
  { name: "records", kind: "array", elements: MEMORY_RECORD_SCALARS },
  { name: "total_authorized", kind: "number" },
  { name: "truncated", kind: "boolean" },
  { name: "engine_policy_version", kind: "string" },
] as const satisfies readonly Field[];

const MEMORY_RECORDS_LIST_FIELDS = [
  { name: "records", kind: "array", elements: MEMORY_RECORD_SCALARS },
  { name: "total_authorized", kind: "number" },
] as const satisfies readonly Field[];

const MEMORY_REFLECTION_STATE_FIELDS = [
  { name: "state_digest", kind: "string" },
  { name: "basis", kind: "object" },
  { name: "stale", kind: "boolean" },
  { name: "missing_required_profile_kinds", kind: "array" },
  { name: "data_sufficiency", kind: "string" },
] as const satisfies readonly Field[];

/** Success-payload shape per `port.*` op (contract §5.2 catalogue). */
const SUCCESS_SHAPES: Readonly<Record<string, SuccessShape>> = {
  "port.knowledge.get": { kind: "object", fields: KNOWLEDGE_ENTRY_FIELDS },
  "port.knowledge.put": { kind: "object", fields: KNOWLEDGE_ENTRY_FIELDS },
  "port.relation.get": { kind: "object", fields: RELATION_FIELDS },
  "port.relation.put": { kind: "object", fields: RELATION_FIELDS },
  "port.scope.list_knowledge_entries": {
    kind: "array",
    fields: KNOWLEDGE_ENTRY_FIELDS,
  },
  "port.scope.list_timeline_events": {
    kind: "array",
    fields: TIMELINE_EVENT_FIELDS,
  },
  "port.finding.put": { kind: "array", fields: FINDING_FIELDS },
  "port.rule.list": { kind: "array", fields: RULE_FIELDS },
  "port.host.list_peer_manifests": {
    kind: "array",
    fields: HOST_MANIFEST_FIELDS,
  },
  "memory.describe": { kind: "object", fields: MEMORY_DESCRIBE_FIELDS },
  "memory.spaces.list": {
    kind: "object",
    fields: [{ name: "spaces", kind: "array", elements: MEMORY_SPACE_SCALARS }],
  },
  "memory.subjects.get": {
    kind: "object",
    fields: [{ name: "subject", kind: "object", nested: SUBJECT_SCALARS }],
  },
  "memory.candidates.get": {
    kind: "object",
    fields: [
      { name: "candidate", kind: "object", nested: MEMORY_CANDIDATE_SCALARS },
    ],
  },
  "memory.candidates.list": {
    kind: "object",
    fields: [
      { name: "candidates", kind: "array", elements: MEMORY_CANDIDATE_SCALARS },
    ],
  },
  "memory.grants.list": {
    kind: "object",
    fields: [{ name: "grants", kind: "array", elements: MEMORY_GRANT_SCALARS }],
  },
  "memory.records.get": {
    kind: "object",
    fields: [{ name: "record", kind: "object", nested: MEMORY_RECORD_SCALARS }],
  },
  "memory.records.list": { kind: "object", fields: MEMORY_RECORDS_LIST_FIELDS },
  "memory.recall": { kind: "object", fields: MEMORY_RECALL_FIELDS },
  "memory.profile.get": {
    kind: "object",
    fields: [
      { name: "profiles", kind: "array", elements: MEMORY_PROFILE_SCALARS },
    ],
  },
  "memory.reflections.state": {
    kind: "object",
    fields: MEMORY_REFLECTION_STATE_FIELDS,
  },
  "memory.reflections.list": {
    kind: "object",
    fields: [
      {
        name: "reflections",
        kind: "array",
        elements: MEMORY_REFLECTION_SCALARS,
      },
    ],
  },
  "memory.exports.get": {
    kind: "object",
    fields: [
      {
        name: "chunk",
        kind: "object",
        nested: MEMORY_EXPORT_CHUNK_FIELDS,
      },
    ],
  },
  "memory.receipts.get": {
    kind: "object",
    fields: [
      { name: "receipt", kind: "object", nested: MEMORY_RECEIPT_FIELDS },
    ],
  },
  "memory.spaces.create": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.spaces.freeze": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.spaces.unfreeze": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.subjects.ensure": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.subjects.fence": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.grants.grant": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.grants.revoke": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.capture": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.candidates.dismiss": {
    kind: "object",
    fields: MEMORY_RECEIPT_FIELDS,
  },
  "memory.candidates.review": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.records.create": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.records.update": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.records.delete": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.records.promote": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.profile.update": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.reflections.generate": {
    kind: "object",
    fields: MEMORY_RECEIPT_FIELDS,
  },
  "memory.exports.create": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.imports.stage": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.imports.activate": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  "memory.imports.discard": { kind: "object", fields: MEMORY_RECEIPT_FIELDS },
  extract: {
    kind: "object",
    fields: [
      { name: "candidates", kind: "array", elements: KNOWLEDGE_ENTRY_FIELDS },
      { name: "run", kind: "object" },
    ],
  },
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function matchesFieldKind(value: unknown, kind: FieldKind): boolean {
  switch (kind) {
    case "string":
      return typeof value === "string";
    case "number":
      return typeof value === "number" && Number.isFinite(value);
    case "object":
      return isRecord(value);
    case "array":
      return Array.isArray(value);
    case "boolean":
      return typeof value === "boolean";
    case "datetime":
      return typeof value === "string" && isStrictTimestamp(value);
    case "schema_version":
      return (
        typeof value === "number" && Number.isSafeInteger(value) && value >= 1
      );
    case "revision":
      return isRevisionInteger(value);
    case "record_revision":
      return isRevisionInteger(value) && value >= 1;
  }
}

function matchesField(value: unknown, field: Field): boolean {
  if (!matchesFieldKind(value, field.kind)) {
    return false;
  }
  if (field.nested !== undefined) {
    if (!isRecord(value) || !matchesPresentFields(value, field.nested)) {
      return false;
    }
  }
  if (field.elements !== undefined) {
    if (
      !Array.isArray(value) ||
      !value.every(
        (element) =>
          isRecord(element) &&
          matchesPresentFields(element, field.elements as readonly Field[]),
      )
    ) {
      return false;
    }
  }
  return true;
}

function matchesPresentFields(
  value: Record<string, unknown>,
  fields: readonly Field[],
): boolean {
  return fields.every(
    (field) => !(field.name in value) || matchesField(value[field.name], field),
  );
}

function matchesShape(
  value: Record<string, unknown>,
  shape: SuccessShape,
): boolean {
  return shape.fields.every((field) => {
    if (!(field.name in value)) {
      return field.optional === true;
    }
    return matchesField(value[field.name], field);
  });
}

const EXTRACT_RESPONSE_WIRE_KEYS = new Set(["candidates", "run", "extensions"]);

const EXTRACTION_RUN_WIRE_KEYS = new Set(["run_id", "method", "coverage_hint"]);

const EXTENSION_MAP_KEY_PATTERN = /^[a-z][a-z0-9_-]*$/;

export function isValidExtensionMap(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const [key, namespaceValue] of Object.entries(value)) {
    if (!EXTENSION_MAP_KEY_PATTERN.test(key)) {
      return false;
    }
    if (!isRecord(namespaceValue)) {
      return false;
    }
  }
  return true;
}

function isValidModulesMap(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const [key, moduleValue] of Object.entries(value)) {
    if (!EXTENSION_MAP_KEY_PATTERN.test(key)) {
      return false;
    }
    if (!isRecord(moduleValue) && !Array.isArray(moduleValue)) {
      return false;
    }
  }
  return true;
}

function isValidExtractionRunMetadata(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (!EXTRACTION_RUN_WIRE_KEYS.has(key)) {
      return false;
    }
  }
  if (typeof value.run_id !== "string" || value.run_id.length === 0) {
    return false;
  }
  if (
    "method" in value &&
    value.method !== undefined &&
    (typeof value.method !== "string" || value.method.length === 0)
  ) {
    return false;
  }
  return true;
}

const EXTRACT_CANDIDATE_SHAPE: SuccessShape = {
  kind: "object",
  fields: KNOWLEDGE_ENTRY_FIELDS,
};

function isValidExtractSuccessPayload(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (!EXTRACT_RESPONSE_WIRE_KEYS.has(key)) {
      return false;
    }
  }
  if (!Array.isArray(value.candidates)) {
    return false;
  }
  if (
    !value.candidates.every(
      (candidate) =>
        isRecord(candidate) && matchesShape(candidate, EXTRACT_CANDIDATE_SHAPE),
    )
  ) {
    return false;
  }
  if (!isValidExtractionRunMetadata(value.run)) {
    return false;
  }
  if (
    "extensions" in value &&
    value.extensions !== undefined &&
    !isValidExtensionMap(value.extensions)
  ) {
    return false;
  }
  return true;
}

const ASSEMBLE_ENTRY_FIELDS = [
  { name: "entry_id", kind: "string" },
  { name: "entry_type", kind: "string" },
  { name: "canonical_name", kind: "string" },
  { name: "snippet", kind: "string", optional: true },
  { name: "revision", kind: "revision", optional: true },
  { name: "summary", kind: "string", optional: true },
  { name: "layers", kind: "array", optional: true },
  { name: "outline", kind: "array", optional: true },
] as const satisfies readonly Field[];

const ASSEMBLE_ENTRY_SHAPE: SuccessShape = {
  kind: "object",
  fields: ASSEMBLE_ENTRY_FIELDS,
};

const ASSEMBLE_PACKET_FIELDS = [
  { name: "schema_version", kind: "schema_version" },
  { name: "packet_id", kind: "string" },
  { name: "entries", kind: "array" },
  { name: "extensions", kind: "object" },
  { name: "modules", kind: "object", optional: true },
  { name: "cognition", kind: "object", optional: true },
] as const satisfies readonly Field[];

const ASSEMBLE_PACKET_SHAPE: SuccessShape = {
  kind: "object",
  fields: ASSEMBLE_PACKET_FIELDS,
};

const ASSEMBLE_RESPONSE_WIRE_KEYS = new Set(["packet", "extensions"]);

const ASSEMBLE_PACKET_WIRE_KEYS = new Set([
  "schema_version",
  "packet_id",
  "entries",
  "extensions",
  "modules",
  "cognition",
]);

const ASSEMBLE_ENTRY_WIRE_KEYS = new Set([
  "entry_id",
  "entry_type",
  "canonical_name",
  "snippet",
  "revision",
  "summary",
  "layers",
  "outline",
]);

/**
 * Served `assemble` success payload (assemble-response schema `OneOf0`):
 * the closed top-level member set `{packet, extensions?}` with an
 * `ExtensionMap` when supplied, the closed packet member set (with
 * `modules` as a ModuleMap when present), and closed slim-entry members
 * with a non-empty `canonical_name`. Revision composition is negotiated:
 * when either composing capability (`spoke-assemble-exclusion` /
 * `spoke-knowledge-view`) was negotiated (`requireRevisions`), every entry
 * must carry its injected `revision`; under neither capability no entry may
 * carry one — a packet that disagrees with the session's negotiated set is
 * a provider fault, never a servable success (M3 contract).
 */
function isValidAssembleSuccessPayload(
  value: unknown,
  requireRevisions: boolean,
  viewLayers?: readonly ("l0" | "l1")[],
  viewNegotiated = false,
): boolean {
  // Fail closed at the response layer: a requested view that was not
  // negotiated, or an invalid/L2 request (empty canonical layers), can
  // never be a servable success — even an empty packet.
  if (viewLayers !== undefined && (viewLayers.length === 0 || !viewNegotiated)) {
    return false;
  }
  if (!isRecord(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (!ASSEMBLE_RESPONSE_WIRE_KEYS.has(key)) {
      return false;
    }
  }
  if (
    "extensions" in value &&
    value.extensions !== undefined &&
    !isValidExtensionMap(value.extensions)
  ) {
    return false;
  }
  const packet = value.packet;
  if (!isRecord(packet)) {
    return false;
  }
  for (const key of Object.keys(packet)) {
    if (!ASSEMBLE_PACKET_WIRE_KEYS.has(key)) {
      return false;
    }
  }
  if (!matchesShape(packet, ASSEMBLE_PACKET_SHAPE)) {
    return false;
  }
  if (!isValidExtensionMap(packet.extensions)) {
    return false;
  }
  if ("modules" in packet && !isValidModulesMap(packet.modules)) {
    return false;
  }
  // A served cognition projection must satisfy the full projection
  // contract (required `view` / `items` / `extensions` and per-item
  // shape), not merely be an object — an empty or partial projection is a
  // provider fault.
  if (
    "cognition" in packet &&
    packet.cognition !== undefined &&
    !validateCognitionProjection(packet.cognition)
  ) {
    return false;
  }
  const entries = packet.entries;
  if (!Array.isArray(entries)) {
    return false;
  }
  return entries.every((entry) => {
    if (!isRecord(entry)) {
      return false;
    }
    for (const key of Object.keys(entry)) {
      if (!ASSEMBLE_ENTRY_WIRE_KEYS.has(key)) {
        return false;
      }
    }
    if (!matchesShape(entry, ASSEMBLE_ENTRY_SHAPE)) {
      return false;
    }
    if (
      typeof entry.canonical_name !== "string" ||
      entry.canonical_name.length === 0
    ) {
      return false;
    }
    if (
      requireRevisions || viewLayers !== undefined
        ? !isRevisionInteger(entry.revision)
        : "revision" in entry
    ) {
      return false;
    }
    if (viewLayers === undefined) {
      return !("summary" in entry) && !("layers" in entry) && !("outline" in entry);
    }
    if (!sameLayers(entry.layers, viewLayers)) {
      return false;
    }
    if (viewLayers.length === 2) {
      return isValidPinnedOutline(
        entry.outline,
        entry.entry_id as string,
        entry.revision as number,
      );
    }
    return !("outline" in entry);
  });
}

export { isRevisionInteger } from "@42ch/spoke-operations";

export function isValidRevisionSnapshot(
  value: unknown,
  selectors?: { entity_kind: string; entity_id: string; revision: number },
): boolean {
  if (!isRecord(value) || !isValidRevisionSnapshotEnvelope(value)) {
    return false;
  }
  if (
    selectors !== undefined &&
    (value.entity_kind !== selectors.entity_kind ||
      value.entity_id !== selectors.entity_id ||
      value.revision !== selectors.revision)
  ) {
    return false;
  }
  const entity = value.snapshot;
  const isKnowledgeEntry =
    isRecord(entity) && isValidKnowledgeEntryDeep(entity);
  const isRelation = isRecord(entity) && isValidRelationDeep(entity);
  if (value.entity_kind === "knowledge_entry" && !isKnowledgeEntry) {
    return false;
  }
  if (value.entity_kind === "relation" && !isRelation) {
    return false;
  }
  if (!isKnowledgeEntry && !isRelation) {
    return false;
  }
  if (isKnowledgeEntry && entity.entry_id !== value.entity_id) {
    return false;
  }
  if (isRelation && entity.relation_id !== value.entity_id) {
    return false;
  }
  return (
    isRevisionInteger(entity.revision) && entity.revision === value.revision
  );
}

const REVISION_SNAPSHOT_ENVELOPE_KEYS: Record<string, true> = {
  schema_version: true,
  entity_kind: true,
  entity_id: true,
  revision: true,
  snapshot: true,
  extensions: true,
};

function isValidRevisionSnapshotEnvelope(snapshot: unknown): boolean {
  return (
    isRecord(snapshot) &&
    Object.keys(snapshot).every(
      (key) => REVISION_SNAPSHOT_ENVELOPE_KEYS[key] === true,
    ) &&
    typeof snapshot.schema_version === "number" &&
    Number.isSafeInteger(snapshot.schema_version) &&
    snapshot.schema_version > 0 &&
    typeof snapshot.entity_kind === "string" &&
    typeof snapshot.entity_id === "string" &&
    isRevisionInteger(snapshot.revision) &&
    isRecord(snapshot.snapshot) &&
    isValidExtensionMap(snapshot.extensions)
  );
}

const KNOWLEDGE_ENTRY_SHAPE: SuccessShape = {
  kind: "object",
  fields: KNOWLEDGE_ENTRY_FIELDS,
};

const RELATION_SHAPE: SuccessShape = {
  kind: "object",
  fields: RELATION_FIELDS,
};

const BODY_ATTRIBUTE_OPTIONAL_FIELDS = [
  { name: "display_type", kind: "string" },
  { name: "max_value", kind: "number" },
] as const satisfies readonly Field[];

function matchesOptionalFields(
  value: Record<string, unknown>,
  fields: readonly Field[],
): boolean {
  return fields.every(
    (field) =>
      !(field.name in value) || matchesFieldKind(value[field.name], field.kind),
  );
}

const BODY_ATTRIBUTE_WIRE_KEYS: Record<string, true> = {
  trait_type: true,
  value: true,
  display_type: true,
  max_value: true,
};

function isValidBodyAttribute(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  if (
    !Object.keys(value).every((key) => BODY_ATTRIBUTE_WIRE_KEYS[key] === true)
  ) {
    return false;
  }
  if (typeof value.trait_type !== "string" || value.trait_type.length === 0) {
    return false;
  }
  if (
    !("value" in value) ||
    (typeof value.value !== "string" &&
      typeof value.value !== "number" &&
      typeof value.value !== "boolean")
  ) {
    return false;
  }
  return matchesOptionalFields(value, BODY_ATTRIBUTE_OPTIONAL_FIELDS);
}

const KNOWLEDGE_ENTRY_BODY_WIRE_KEYS: Record<string, true> = {
  summary: true,
  tags: true,
  attributes: true,
  state: true,
  computable: true,
};

function isValidKnowledgeEntryBody(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  if (
    !Object.keys(value).every(
      (key) => KNOWLEDGE_ENTRY_BODY_WIRE_KEYS[key] === true,
    )
  ) {
    return false;
  }
  if ("summary" in value && typeof value.summary !== "string") {
    return false;
  }
  if (
    "tags" in value &&
    (!Array.isArray(value.tags) ||
      !value.tags.every((tag) => typeof tag === "string"))
  ) {
    return false;
  }
  if (
    "attributes" in value &&
    (!Array.isArray(value.attributes) ||
      !value.attributes.every(isValidBodyAttribute))
  ) {
    return false;
  }
  if ("state" in value && !isRecord(value.state)) {
    return false;
  }
  return !("computable" in value) || isRecord(value.computable);
}

const ADOPTION_ANCHOR_WIRE_KEYS: Record<string, true> = {
  schema_version: true,
  source_scope_id: true,
  source_entry_id: true,
  source_revision: true,
  extensions: true,
};

/**
 * The `AdoptionAnchor` schema check (adoption-anchor.schema.json, closed
 * member set): an integer `schema_version >= 1`, non-empty
 * `source_scope_id` / `source_entry_id`, a non-negative integer
 * `source_revision`, and a shared-`ExtensionMap` `extensions` member.
 */
export function isWellFormedAdoptionAnchor(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (ADOPTION_ANCHOR_WIRE_KEYS[key] !== true) {
      return false;
    }
  }
  if (
    typeof value.schema_version !== "number" ||
    !Number.isSafeInteger(value.schema_version) ||
    value.schema_version < 1 ||
    typeof value.source_scope_id !== "string" ||
    value.source_scope_id.length === 0 ||
    typeof value.source_entry_id !== "string" ||
    value.source_entry_id.length === 0 ||
    !isRevisionInteger(value.source_revision)
  ) {
    return false;
  }
  return isValidExtensionMap(value.extensions);
}

const KNOWLEDGE_ENTRY_WIRE_KEYS: Record<string, true> = {
  schema_version: true,
  entry_id: true,
  entry_type: true,
  canonical_name: true,
  status: true,
  body: true,
  source_anchor: true,
  adoption_anchor: true,
  revision: true,
  created_at: true,
  updated_at: true,
  extensions: true,
  modules: true,
  owner: true,
  disclosure: true,
};

export function isValidKnowledgeEntryDeep(
  entity: Record<string, unknown>,
): boolean {
  if (
    !Object.keys(entity).every((key) => KNOWLEDGE_ENTRY_WIRE_KEYS[key] === true)
  ) {
    return false;
  }
  if (!matchesShape(entity, KNOWLEDGE_ENTRY_SHAPE)) {
    return false;
  }
  // SchemaVersion is an integer >= 1; `canonical_name` is minLength 1.
  if (
    !Number.isSafeInteger(entity.schema_version) ||
    (entity.schema_version as number) < 1 ||
    (entity.canonical_name as string).length === 0
  ) {
    return false;
  }
  if (!isValidExtensionMap(entity.extensions)) {
    return false;
  }
  if ("modules" in entity && !isValidModulesMap(entity.modules)) {
    return false;
  }
  // `revision` is revision-typed payload: the interoperable integer
  // domain is `[0, 2^53]` inclusive (contract E1); `owner` / `disclosure`
  // are non-empty when present.
  if ("revision" in entity && !isRevisionInteger(entity.revision)) {
    return false;
  }
  for (const key of ["owner", "disclosure"] as const) {
    if (key in entity && (entity[key] as string).length === 0) {
      return false;
    }
  }
  if (!isValidKnowledgeEntryBody(entity.body)) {
    return false;
  }
  if ("source_anchor" in entity && !isValidSourceAnchor(entity.source_anchor)) {
    return false;
  }
  return (
    !("adoption_anchor" in entity) ||
    isWellFormedAdoptionAnchor(entity.adoption_anchor)
  );
}

function isValidRelationDeep(entity: Record<string, unknown>): boolean {
  return (
    matchesShape(entity, RELATION_SHAPE) &&
    isValidExtensionMap(entity.extensions)
  );
}

const HYDRATION_HANDLE_SHAPE: SuccessShape = {
  kind: "object",
  fields: HYDRATION_HANDLE_FIELDS,
};

const KNOWLEDGE_VIEW_ENTRY_SHAPE: SuccessShape = {
  kind: "object",
  fields: KNOWLEDGE_VIEW_ENTRY_FIELDS,
};

const HYDRATION_HANDLE_WIRE_KEYS: Record<string, true> = {
  entry_id: true,
  revision: true,
  section_id: true,
  label: true,
  byte_size: true,
  byte_range: true,
  digest: true,
};

const KNOWLEDGE_VIEW_ENTRY_WIRE_KEYS: Record<string, true> = {
  entry_id: true,
  entry_type: true,
  canonical_name: true,
  revision: true,
  summary: true,
  layers: true,
  outline: true,
};

const SHA256_HEX = /^[0-9a-f]{64}$/;

function isCanonicalViewLayers(value: unknown): value is ["l0"] | ["l0", "l1"] {
  if (!Array.isArray(value)) {
    return false;
  }
  return (
    (value.length === 1 && value[0] === "l0") ||
    (value.length === 2 && value[0] === "l0" && value[1] === "l1")
  );
}

function isValidHydrationHandle(
  value: unknown,
  parentEntryId: string,
  parentRevision: number,
): boolean {
  if (
    !isRecord(value) ||
    !Object.keys(value).every((key) => HYDRATION_HANDLE_WIRE_KEYS[key] === true) ||
    !matchesShape(value, HYDRATION_HANDLE_SHAPE)
  ) {
    return false;
  }
  if (
    (value.section_id as string).length === 0 ||
    (value.label as string).length === 0
  ) {
    return false;
  }
  // A handle is pinned to its containing entry/revision (ADR identity).
  if (
    value.entry_id !== parentEntryId ||
    value.revision !== parentRevision
  ) {
    return false;
  }
  if ("byte_range" in value) {
    const range = value.byte_range;
    if (!isRecord(range) || !("start" in range) || !("end" in range)) {
      return false;
    }
    if (
      Object.keys(range).length !== 2 ||
      !isRevisionInteger(range.start) ||
      !isRevisionInteger(range.end) ||
      (range.start as number) > (range.end as number) ||
      (range.end as number) - (range.start as number) !== value.byte_size
    ) {
      return false;
    }
  }
  // The wire shape closes the digest to exactly `algorithm` and `value`.
  if ("digest" in value) {
    const digest = value.digest as Record<string, unknown>;
    if (
      Object.keys(digest).length !== 2 ||
      digest.algorithm !== "sha256" ||
      typeof digest.value !== "string" ||
      !SHA256_HEX.test(digest.value)
    ) {
      return false;
    }
  }
  return true;
}

/**
 * A pinned L1 outline: one handle per `section_id` (a repeated handle is a
 * conflicting section map), each valid for the containing entry/revision.
 */
function isValidPinnedOutline(
  outline: unknown,
  parentEntryId: string,
  parentRevision: number,
): boolean {
  if (!Array.isArray(outline)) {
    return false;
  }
  const sectionIds = new Set<string>();
  return outline.every((handle) => {
    if (!isValidHydrationHandle(handle, parentEntryId, parentRevision)) {
      return false;
    }
    const { section_id: sectionId } = handle as { section_id: string };
    if (sectionIds.has(sectionId)) {
      return false;
    }
    sectionIds.add(sectionId);
    return true;
  });
}

function sameLayers(
  value: unknown,
  expected: readonly ("l0" | "l1")[],
): boolean {
  return (
    isCanonicalViewLayers(value) &&
    value.length === expected.length &&
    value.every((layer, index) => layer === expected[index])
  );
}

/**
 * Served bare `KnowledgeViewEntry` (knowledge-view schema; closed member
 * set), bound to the request's canonical layers and, for a bare get, its
 * entry selector. `outline` is present exactly when L1 is carried, each
 * handle must pin this entry/revision, and no two handles may share a
 * `section_id`.
 */
export function isValidKnowledgeViewEntry(
  value: unknown,
  layers: readonly ("l0" | "l1")[],
  entryId?: string,
): boolean {
  if (
    !isRecord(value) ||
    !Object.keys(value).every(
      (key) => KNOWLEDGE_VIEW_ENTRY_WIRE_KEYS[key] === true,
    ) ||
    !matchesShape(value, KNOWLEDGE_VIEW_ENTRY_SHAPE)
  ) {
    return false;
  }
  if ((value.canonical_name as string).length === 0) {
    return false;
  }
  if (entryId !== undefined && value.entry_id !== entryId) {
    return false;
  }
  if (!sameLayers(value.layers, layers)) {
    return false;
  }
  return layers.length === 2
    ? isValidPinnedOutline(
        value.outline,
        value.entry_id as string,
        value.revision as number,
      )
    : !("outline" in value);
}

/** Request context a caller must supply to validate a context-bearing success. */
export type SuccessContext =
  | {
      readonly kind: "list";
      readonly binding: HistoryCursorBinding;
      readonly limit: number;
      readonly after: number | undefined;
    }
  | {
      readonly kind: "diff";
      readonly fromRevision: number;
      readonly toRevision: number;
    }
  | {
      /**
       * `assemble` (M3): when either composing capability
       * (`spoke-assemble-exclusion` / `spoke-knowledge-view`) was negotiated,
       * every served `AssembleEntry` must carry its injected `revision`;
       * under neither capability the baseline packet carries none.
       */
      readonly kind: "assemble";
      readonly requireRevisions: boolean;
      /**
       * The validated `knowledge_view` the request declared. Present only
       * when the session negotiated `spoke-knowledge-view`: every entry then
       * carries these canonical `layers`, `outline` exactly when L1 is
       * requested, and an optional verbatim `summary`.
       */
      readonly knowledgeView?: {
        readonly layers: readonly ("l0" | "l1")[];
        readonly negotiated: boolean;
      };
    }
  | {
      /**
       * Bare `KnowledgeViewEntry` / `KnowledgeViewEntry[]` success shape,
       * bound to the request's canonical layers and (bare get) entry
       * selector. An empty layer list marks an invalid request, so no
       * success can satisfy it.
       */
      readonly kind: "knowledgeView";
      readonly layers: readonly ("l0" | "l1")[];
      readonly negotiated: boolean;
      readonly entryId?: string;
    }
  | {
      /**
       * `knowledge.hydrate` (spoke-knowledge-view): the success binds every
       * returned span to the exact requested handle set, order and (when
       * present) digest; an unnegotiated session can never accept one.
       */
      readonly kind: "knowledgeHydrate";
      readonly handles: readonly HydrationHandle[];
      readonly negotiated: boolean;
    };

/** Largest integral magnitude allowed inside a generic patch `value` (`2^53 - 1`). */
const PATCH_VALUE_EXACT_BOUND = 2 ** 53 - 1;
/** Deepest container nesting an interoperable patch `value` may carry. */
const PATCH_VALUE_MAX_DEPTH = 128;

type PatchValueWork =
  | { readonly kind: "visit"; readonly value: unknown; readonly depth: number }
  | { readonly kind: "leave"; readonly value: object };

/**
 * Stack-safe walk over one patch `value`: a decoded JSON tree may contain
 * only null, booleans, strings, finite numbers, arrays and objects; non-JSON
 * leaves (undefined, functions, symbols, bigints) and cyclic references are
 * refused. Integers are bounded to `[-(2^53 - 1), 2^53 - 1]` at any depth,
 * and container nesting is capped at {@link PATCH_VALUE_MAX_DEPTH} so the
 * signed envelope's recursive framing never sees a deeper tree. Iterative so
 * deeply nested provider JSON cannot exhaust the call stack; active-ancestor
 * tracking refuses back-edges while leaving acyclic shared subtrees legal.
 * `allowRevisionEndpoint` admits the scalar `2^53` a complete stored-entity
 * diff emits at `/revision` (owner decision D17).
 */
function isValidPatchValue(
  root: unknown,
  allowRevisionEndpoint: boolean,
): boolean {
  if (allowRevisionEndpoint && root === 2 ** 53) {
    return true;
  }
  const stack: PatchValueWork[] = [{ kind: "visit", value: root, depth: 1 }];
  const ancestors = new Set<object>();
  while (stack.length > 0) {
    const work = stack.pop()!;
    if (work.kind === "leave") {
      ancestors.delete(work.value);
      continue;
    }
    const { value, depth } = work;
    if (
      value === null ||
      typeof value === "string" ||
      typeof value === "boolean"
    ) {
      continue;
    }
    if (typeof value === "number") {
      if (!Number.isFinite(value)) {
        return false;
      }
      if (
        Number.isInteger(value) &&
        Math.abs(value) > PATCH_VALUE_EXACT_BOUND
      ) {
        return false;
      }
      continue;
    }
    if (typeof value !== "object") {
      return false;
    }
    // Decoded JSON containers only: ordinary arrays and plain objects.
    // Array subclasses, boxed primitives, dates, maps and other non-plain
    // instances are refused.
    const prototype = Object.getPrototypeOf(value);
    const isArray = Array.isArray(value);
    if (
      isArray
        ? prototype !== Array.prototype
        : prototype !== Object.prototype && prototype !== null
    ) {
      return false;
    }
    if (ancestors.has(value) || depth > PATCH_VALUE_MAX_DEPTH) {
      return false;
    }
    ancestors.add(value);
    stack.push({ kind: "leave", value });
    const members: Iterable<unknown> = isArray
      ? (value as unknown[])
      : Object.values(value);
    for (const item of members) {
      stack.push({ kind: "visit", value: item, depth: depth + 1 });
    }
  }
  return true;
}

/** Deepest container nesting the Rust peer's inbound frame parser accepts. */
const RECEIVE_FRAME_MAX_DEPTH = 256;
/**
 * Envelope containers enclosing a history success value in the deepest wire
 * form the signer emits: the response envelope object, `payload` and the
 * reverse-invoke `result`. The value's own root is the next container.
 */
const WRAPPED_SUCCESS_ENVELOPE_DEPTH = 2;
/**
 * Envelope containers enclosing a reject `details` map in the deepest wire
 * form the signer emits: the response envelope object, `payload` and the
 * served `error` member. Its direct members start one container deeper.
 */
const WRAPPED_REJECT_ENVELOPE_DEPTH = 3;
/** Maximum container depth of an entire raw history success value. */
const HISTORY_SUCCESS_MAX_DEPTH =
  RECEIVE_FRAME_MAX_DEPTH - WRAPPED_SUCCESS_ENVELOPE_DEPTH;
/** Maximum container depth of a reject `details` map (the root counts as one). */
const REJECT_DETAILS_MAX_DEPTH =
  RECEIVE_FRAME_MAX_DEPTH - WRAPPED_REJECT_ENVELOPE_DEPTH;

/**
 * Container-depth walk over a decoded value with the root counted as one
 * container. Iterative; active ancestors are released on leaving so acyclic
 * shared subtrees are legal, and a cycle is refused so the walk terminates.
 */
function jsonWithinDepthCap(root: unknown, maxDepth: number): boolean {
  const stack: PatchValueWork[] = [{ kind: "visit", value: root, depth: 1 }];
  const ancestors = new Set<object>();
  while (stack.length > 0) {
    const work = stack.pop()!;
    if (work.kind === "leave") {
      ancestors.delete(work.value);
      continue;
    }
    const { value, depth } = work;
    if (typeof value !== "object" || value === null) {
      continue;
    }
    if (ancestors.has(value) || depth > maxDepth) {
      return false;
    }
    ancestors.add(value);
    stack.push({ kind: "leave", value });
    const members: Iterable<unknown> = Array.isArray(value)
      ? (value as unknown[])
      : Object.values(value);
    for (const member of members) {
      stack.push({ kind: "visit", value: member, depth: depth + 1 });
    }
  }
  return true;
}

/**
 * Container-depth-only view of one patch `value`: the responder applies this
 * to raw `history.revisions.diff` output before signing/framing, because a
 * raw `RemoteHistoryService` bypasses the typed success validator.
 */
export function isPatchValueWithinDepthCap(root: unknown): boolean {
  return jsonWithinDepthCap(root, PATCH_VALUE_MAX_DEPTH);
}

/**
 * Whole-value depth cap for any raw history success before the responder
 * signs or frames it: the recursive signer clones and serializes the entire
 * value, not only patch values.
 */
export function isHistorySuccessWithinDepthCap(value: unknown): boolean {
  return jsonWithinDepthCap(value, HISTORY_SUCCESS_MAX_DEPTH);
}

/**
 * Depth cap over a raw history reject `details` map: the map's own root counts
 * as one container, so every accepted map serializes into a frame the Rust
 * peer parses under its fixed receive-frame budget.
 */
export function isHistoryRejectDetailsWithinDepthCap(
  details: unknown,
): boolean {
  return jsonWithinDepthCap(details, REJECT_DETAILS_MAX_DEPTH);
}

/**
 * Depth cap over a raw `history.revisions.diff` success value: each
 * operation `value` must stay within {@link PATCH_VALUE_MAX_DEPTH}. A value
 * without the diff shape is left to the signer.
 */
export function isHistoryDiffOutputWithinDepthCap(value: unknown): boolean {
  if (!isRecord(value)) {
    return true;
  }
  const operations = value.operations;
  if (!Array.isArray(operations)) {
    return true;
  }
  return operations.every(
    (operation) =>
      !isRecord(operation) ||
      operation.value === undefined ||
      isPatchValueWithinDepthCap(operation.value),
  );
}

/**
 * Linear RFC 6901 pointer check: the empty root pointer, or `/`-prefixed
 * segments whose only escapes are `~0` / `~1`.
 */
function isJsonPointer(path: string): boolean {
  if (path === "") {
    return true;
  }
  if (!path.startsWith("/")) {
    return false;
  }
  for (let index = 1; index < path.length; index += 1) {
    if (path[index] !== "~") {
      continue;
    }
    const escape = path[index + 1];
    if (escape !== "0" && escape !== "1") {
      return false;
    }
    index += 1;
  }
  return true;
}

/**
 * Whether a provider's `history.revisions.list` success value is the exact
 * page the request binds: ascending revision integers at or above
 * `floor_revision`, at most `limit` entries, `created_at` within the schema
 * string cap, and a present `next_cursor` that decodes against `binding`
 * and names the last returned revision (spoke-history contract §Connect
 * operations). A continuation page must carry only revisions strictly above
 * the decoded input position `after`, so a provider that ignores its cursor
 * cannot replay a page. Absence of `next_cursor` on a non-final page is a
 * provider truthfulness obligation, not checked.
 */
export function isValidHistoryListSuccess(
  value: unknown,
  binding: HistoryCursorBinding,
  limit: number,
  after: number | undefined,
): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (
      key !== "revisions" &&
      key !== "floor_revision" &&
      key !== "next_cursor"
    ) {
      return false;
    }
  }
  const revisions = value.revisions;
  const floorRevision = value.floor_revision;
  if (!Array.isArray(revisions) || revisions.length > limit) {
    return false;
  }
  if (!isRevisionInteger(floorRevision)) {
    return false;
  }
  let previous = -1;
  for (const entry of revisions) {
    if (!isRecord(entry)) {
      return false;
    }
    for (const key of Object.keys(entry)) {
      if (key !== "revision" && key !== "created_at") {
        return false;
      }
    }
    const revision = entry.revision;
    if (
      !isRevisionInteger(revision) ||
      revision < floorRevision ||
      revision <= previous ||
      (after !== undefined && revision <= after)
    ) {
      return false;
    }
    if (
      entry.created_at !== undefined &&
      (typeof entry.created_at !== "string" ||
        [...entry.created_at].length > 64)
    ) {
      return false;
    }
    previous = revision;
  }
  if (value.next_cursor !== undefined) {
    if (typeof value.next_cursor !== "string" || revisions.length === 0) {
      return false;
    }
    const decoded = decodeHistoryCursor(value.next_cursor, binding);
    if (!decoded.ok || decoded.value !== previous) {
      return false;
    }
  }
  return true;
}

/**
 * Whether a provider's `history.revisions.diff` success value answers the
 * request: both endpoint revisions echo the request, an equal-endpoint diff
 * carries no operations, operations use the closed `add`/`remove`/`replace`
 * vocabulary with absolute RFC 6901 paths (the empty root pointer allowed),
 * `value` is present iff `op !== "remove"`, and every number inside a patch
 * value is finite and within the exact range (spoke-history contract
 * §Connect operations).
 */
export function isValidHistoryDiffSuccess(
  value: unknown,
  fromRevision: number,
  toRevision: number,
): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const key of Object.keys(value)) {
    if (
      key !== "from_revision" &&
      key !== "to_revision" &&
      key !== "operations"
    ) {
      return false;
    }
  }
  if (
    value.from_revision !== fromRevision ||
    value.to_revision !== toRevision ||
    !Array.isArray(value.operations)
  ) {
    return false;
  }
  if (fromRevision === toRevision && value.operations.length > 0) {
    return false;
  }
  for (const operation of value.operations) {
    if (!isRecord(operation)) {
      return false;
    }
    for (const key of Object.keys(operation)) {
      if (key !== "op" && key !== "path" && key !== "value") {
        return false;
      }
    }
    const op = operation.op;
    if (op !== "add" && op !== "remove" && op !== "replace") {
      return false;
    }
    if (typeof operation.path !== "string" || !isJsonPointer(operation.path)) {
      return false;
    }
    const hasValue = operation.value !== undefined;
    if (op === "remove" ? hasValue : !hasValue) {
      return false;
    }
    // Owner decision D17: a complete stored-entity diff from `2^53 - 1` to
    // `2^53` changes `/revision` to the endpoint itself; every other patch
    // value stays inside `±(2^53 - 1)`.
    const allowEndpoint =
      toRevision === 2 ** 53 &&
      (op === "add" || op === "replace") &&
      operation.path === "/revision";
    if (hasValue && !isValidPatchValue(operation.value, allowEndpoint)) {
      return false;
    }
  }
  return true;
}

function isValidHistorySuccessPayload(
  op: string,
  value: unknown,
  context: SuccessContext | undefined,
): boolean {
  if (op === "history.revisions.get") {
    return (
      isRecord(value) &&
      "snapshot" in value &&
      isValidRevisionSnapshot(value.snapshot)
    );
  }
  if (op === "history.revisions.prune") {
    return (
      isRecord(value) &&
      isRevisionInteger(value.deleted) &&
      "floor_revision" in value &&
      (value.floor_revision === null || isRevisionInteger(value.floor_revision))
    );
  }
  if (op === "history.revisions.list") {
    return (
      context?.kind === "list" &&
      isValidHistoryListSuccess(
        value,
        context.binding,
        context.limit,
        context.after,
      )
    );
  }
  return (
    context?.kind === "diff" &&
    isValidHistoryDiffSuccess(value, context.fromRevision, context.toRevision)
  );
}

/** A `knowledge.adopt` response payload that carries the failure `error`
 * member at all (valid or not): lets the client gate separate a malformed
 * failure — a MIXED envelope (`outcome`/`entry` alongside `error`)
 * included — from the success shape. Rust's typed untagged decode refuses
 * a mixed envelope, so neither branch may accept it (qc1 F-032). */
export function carriesAdoptFailureMember(value: unknown): boolean {
  return isRecord(value) && "error" in value;
}

/** Served `knowledge.adopt` failure branch (contract §`KnowledgeAdoptResponse`
 * `OneOf1`, E3): a closed `{error, extensions?}` envelope. A provider
 * refusal travels as the response PAYLOAD (a successful port outcome),
 * never a connect error envelope — the client gate must accept it
 * verbatim (qc2 QC2-21 / F-030; Rust `invoke_mapped<KnowledgeAdoptResponse>`
 * decodes both branches). */
export function isAdoptFailurePayload(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const member of Object.keys(value)) {
    if (member !== "error" && member !== "extensions") {
      return false;
    }
  }
  const error = value.error;
  if (!isRecord(error)) {
    return false;
  }
  for (const member of Object.keys(error)) {
    if (
      member !== "code" &&
      member !== "message" &&
      member !== "details" &&
      member !== "extensions"
    ) {
      return false;
    }
  }
  if (
    typeof error.code !== "string" ||
    typeof error.message !== "string" ||
    !isValidExtensionMap(error.extensions)
  ) {
    return false;
  }
  if ("details" in error) {
    if (!isRecord(error.details)) {
      return false;
    }
    if (
      "adopted_revision" in error.details &&
      !isRevisionInteger(error.details.adopted_revision)
    ) {
      return false;
    }
  }
  if ("extensions" in value && !isValidExtensionMap(value.extensions)) {
    return false;
  }
  return true;
}

/** Served `knowledge.adopt` success branch (knowledge-adopt-response
 * schema `OneOf0`, `additionalProperties: false`): the closed top-level
 * member set `{outcome, entry, extensions?}`; `outcome` is the closed
 * vocabulary `"adopted" | "already_present"`; `extensions` is an
 * `ExtensionMap` when supplied; and `entry` is a COMPLETE `KnowledgeEntry`
 * carrying a well-formed `adoption_anchor` — the same bar the serving face
 * and the typed Rust `OneOfEntry` decode apply. Accepting the shallow
 * `{outcome, entry}` shape alone would surface `spokeOk` for a payload the
 * Rust client refuses (qc1 F-033 / round-15). */
export function isValidAdoptSuccessPayload(value: unknown): boolean {
  if (!isRecord(value)) {
    return false;
  }
  for (const member of Object.keys(value)) {
    if (member !== "outcome" && member !== "entry" && member !== "extensions") {
      return false;
    }
  }
  if (value.outcome !== "adopted" && value.outcome !== "already_present") {
    return false;
  }
  if ("extensions" in value && !isValidExtensionMap(value.extensions)) {
    return false;
  }
  const entry = value.entry;
  return (
    isRecord(entry) &&
    isValidKnowledgeEntryDeep(entry) &&
    isWellFormedAdoptionAnchor(entry.adoption_anchor)
  );
}

const HYDRATION_SPAN_MEMBERS: Readonly<Record<string, true>> = {
  handle: true,
  text: true,
};
const hydrationUtf8Encoder = new TextEncoder();

function hydrationHandleIdentity(handle: HydrationHandle): string {
  // JSON tuple is injective: a NUL inside one member cannot impersonate a
  // member boundary.
  return JSON.stringify([handle.entry_id, handle.revision, handle.section_id]);
}

/**
 * Request-aware `knowledge.hydrate` success validation
 * (spoke-knowledge-view hydration contract §Request-aware success
 * validation): the session negotiated `spoke-knowledge-view`; the payload is
 * the closed `{spans}` object; the bound request carries no duplicate
 * `(entry_id, revision, section_id)` identity; each span is a closed
 * `{handle, text}` whose handle deep-equals one requested handle, at most
 * once, in request order (a subsequence); each text's UTF-8 length equals
 * the handle's `byte_size`; and a carried `digest` is recomputed over the
 * text bytes.
 */
export function isValidKnowledgeHydrateResponse(
  value: unknown,
  handles: readonly HydrationHandle[],
  negotiated: boolean,
): boolean {
  if (!negotiated || !isRecord(value) || !("spans" in value)) {
    return false;
  }
  if (!Object.keys(value).every((member) => member === "spans")) {
    return false;
  }
  if (!Array.isArray(value.spans)) {
    return false;
  }
  const requestedCanonical: string[] = [];
  const requestedIdentities = new Set<string>();
  for (const handle of handles) {
    if (!isRecord(handle)) {
      return false;
    }
    const identity = hydrationHandleIdentity(handle as HydrationHandle);
    if (requestedIdentities.has(identity)) {
      return false;
    }
    requestedIdentities.add(identity);
    requestedCanonical.push(canonicalize(handle) as string);
  }
  let cursor = 0;
  const returnedIdentities = new Set<string>();
  for (const span of value.spans) {
    if (
      !isRecord(span) ||
      !Object.keys(span).every(
        (member) => HYDRATION_SPAN_MEMBERS[member] === true,
      ) ||
      !("handle" in span) ||
      typeof span.text !== "string"
    ) {
      return false;
    }
    let index = -1;
    for (let candidate = cursor; candidate < handles.length; candidate += 1) {
      if (requestedCanonical[candidate] === canonicalize(span.handle)) {
        index = candidate;
        break;
      }
    }
    if (index < 0) {
      return false;
    }
    cursor = index + 1;
    const handle = handles[index];
    const identity = hydrationHandleIdentity(handle);
    if (returnedIdentities.has(identity)) {
      return false;
    }
    returnedIdentities.add(identity);
    const bytes = hydrationUtf8Encoder.encode(span.text);
    if (bytes.length !== handle.byte_size) {
      return false;
    }
    if (
      handle.digest !== undefined &&
      (handle.digest.algorithm !== "sha256" ||
        bytesToHex(sha256(bytes)) !== handle.digest.value)
    ) {
      return false;
    }
  }
  return true;
}

export function isValidSuccessPayload(
  op: string,
  value: unknown,
  successContext?: SuccessContext,
): boolean {
  if (
    op === "history.revisions.get" ||
    op === "history.revisions.prune" ||
    op === "history.revisions.list" ||
    op === "history.revisions.diff"
  ) {
    return isValidHistorySuccessPayload(op, value, successContext);
  }
  if (op === "assemble") {
    const context = successContext?.kind === "assemble" ? successContext : undefined;
    return isValidAssembleSuccessPayload(
      value,
      context?.requireRevisions === true,
      context?.knowledgeView?.layers,
      context?.knowledgeView?.negotiated === true,
    );
  }
  if (successContext?.kind === "knowledgeHydrate") {
    return isValidKnowledgeHydrateResponse(
      value,
      successContext.handles,
      successContext.negotiated,
    );
  }
  if (successContext?.kind === "knowledgeView") {
    if (!successContext.negotiated || successContext.layers.length === 0) {
      return false;
    }
    if (op === "port.scope.list_knowledge_entries") {
      return (
        Array.isArray(value) &&
        value.every((entry) =>
          isValidKnowledgeViewEntry(entry, successContext.layers),
        )
      );
    }
    return (
      op === "port.knowledge.get" &&
      isValidKnowledgeViewEntry(
        value,
        successContext.layers,
        successContext.entryId,
      )
    );
  }
  const shape = SUCCESS_SHAPES[op];
  if (shape === undefined) {
    return true;
  }
  if (op === "extract") {
    return isValidExtractSuccessPayload(value);
  }
  if (shape.kind === "object") {
    return isRecord(value) && matchesShape(value, shape);
  }
  return (
    Array.isArray(value) &&
    value.every((element) => isRecord(element) && matchesShape(element, shape))
  );
}
