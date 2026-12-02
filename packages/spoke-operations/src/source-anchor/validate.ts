import { isSchemaVersion } from "../wire-scalars.js";

/**
 * Closed-shape predicate for `SourceAnchor` (schemas/data/source-anchor.schema.json).
 *
 * A member that is present but `null`/`undefined` is malformed: the wire
 * object is closed, so absent members must be omitted rather than spelled
 * with a nullish value.
 */

const SOURCE_ANCHOR_KEYS: Record<string, true> = {
  schema_version: true,
  source_id: true,
  span: true,
  label: true,
  mime_type: true,
  span_digest: true,
  source_snapshot: true,
  extensions: true,
};

const SOURCE_SPAN_KEYS: Record<string, true> = { start: true, end: true };
const BYTE_DIGEST_KEYS: Record<string, true> = { algorithm: true, value: true };
const SOURCE_SNAPSHOT_KEYS: Record<string, true> = { system: true, revision: true };

const SHA256_HEX = /^[0-9a-f]{64}$/;
const EXTENSION_NAMESPACE = /^[a-z][a-z0-9_-]*$/;

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function hasOnlyKeys(value: Record<string, unknown>, keys: Record<string, true>): boolean {
  return Object.keys(value).every((key) => keys[key] === true);
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.length > 0;
}

function isExtensionMap(value: unknown): boolean {
  return (
    isPlainObject(value) &&
    Object.entries(value).every(
      ([namespace, bag]) =>
        EXTENSION_NAMESPACE.test(namespace) && isPlainObject(bag),
    )
  );
}

function isSourceSpan(value: unknown): boolean {
  return (
    isPlainObject(value) &&
    hasOnlyKeys(value, SOURCE_SPAN_KEYS) &&
    typeof value.start === "number" &&
    Number.isFinite(value.start) &&
    typeof value.end === "number" &&
    Number.isFinite(value.end)
  );
}

function isByteDigest(value: unknown): boolean {
  return (
    isPlainObject(value) &&
    hasOnlyKeys(value, BYTE_DIGEST_KEYS) &&
    value.algorithm === "sha256" &&
    typeof value.value === "string" &&
    SHA256_HEX.test(value.value)
  );
}

function isSourceSnapshot(value: unknown): boolean {
  return (
    isPlainObject(value) &&
    hasOnlyKeys(value, SOURCE_SNAPSHOT_KEYS) &&
    isNonEmptyString(value.revision) &&
    (!("system" in value) || isNonEmptyString(value.system))
  );
}

export function isValidSourceAnchor(anchor: unknown): boolean {
  if (!isPlainObject(anchor) || !hasOnlyKeys(anchor, SOURCE_ANCHOR_KEYS)) {
    return false;
  }
  if (
    !isSchemaVersion(anchor.schema_version) ||
    typeof anchor.source_id !== "string" ||
    !isExtensionMap(anchor.extensions)
  ) {
    return false;
  }
  if ("span" in anchor && !isSourceSpan(anchor.span)) {
    return false;
  }
  if ("label" in anchor && typeof anchor.label !== "string") {
    return false;
  }
  if ("mime_type" in anchor && typeof anchor.mime_type !== "string") {
    return false;
  }
  if ("span_digest" in anchor && !isByteDigest(anchor.span_digest)) {
    return false;
  }
  return !("source_snapshot" in anchor) || isSourceSnapshot(anchor.source_snapshot);
}
