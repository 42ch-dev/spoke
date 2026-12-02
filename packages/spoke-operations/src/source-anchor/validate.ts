import { isSchemaVersion } from "../wire-scalars.js";

/**
 * Closed-shape predicate for `SourceAnchor` (schemas/data/source-anchor.schema.json).
 *
 * Wire members must be own enumerable properties: a value inherited from the
 * prototype (or an own `null`/`undefined`) never satisfies a member. The wire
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
  if (!isPlainObject(value) || !hasOnlyKeys(value, SOURCE_SPAN_KEYS)) {
    return false;
  }
  const own = new Set(Object.keys(value));
  return (
    own.has("start") &&
    own.has("end") &&
    typeof value.start === "number" &&
    Number.isFinite(value.start) &&
    typeof value.end === "number" &&
    Number.isFinite(value.end)
  );
}

function isByteDigest(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, BYTE_DIGEST_KEYS)) {
    return false;
  }
  const own = new Set(Object.keys(value));
  return (
    own.has("algorithm") &&
    own.has("value") &&
    value.algorithm === "sha256" &&
    typeof value.value === "string" &&
    SHA256_HEX.test(value.value)
  );
}

function isSourceSnapshot(value: unknown): boolean {
  if (!isPlainObject(value) || !hasOnlyKeys(value, SOURCE_SNAPSHOT_KEYS)) {
    return false;
  }
  const own = new Set(Object.keys(value));
  return (
    own.has("revision") &&
    isNonEmptyString(value.revision) &&
    (!own.has("system") || isNonEmptyString(value.system))
  );
}

export function isValidSourceAnchor(anchor: unknown): boolean {
  if (!isPlainObject(anchor) || !hasOnlyKeys(anchor, SOURCE_ANCHOR_KEYS)) {
    return false;
  }
  const own = new Set(Object.keys(anchor));
  if (
    !own.has("schema_version") ||
    !own.has("source_id") ||
    !own.has("extensions") ||
    !isSchemaVersion(anchor.schema_version) ||
    typeof anchor.source_id !== "string" ||
    !isExtensionMap(anchor.extensions)
  ) {
    return false;
  }
  if (own.has("span") && !isSourceSpan(anchor.span)) {
    return false;
  }
  if (own.has("label") && typeof anchor.label !== "string") {
    return false;
  }
  if (own.has("mime_type") && typeof anchor.mime_type !== "string") {
    return false;
  }
  if (own.has("span_digest") && !isByteDigest(anchor.span_digest)) {
    return false;
  }
  return !own.has("source_snapshot") || isSourceSnapshot(anchor.source_snapshot);
}
