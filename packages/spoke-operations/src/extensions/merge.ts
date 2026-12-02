import type { ExtensionMap, ModuleMap } from "@42ch/spoke-schemas";

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function cloneValue(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map((item) => cloneValue(item));
  }

  if (isPlainObject(value)) {
    // Object.fromEntries defines own data properties, so an own `__proto__`
    // member survives instead of being swallowed by ordinary assignment.
    return Object.fromEntries(
      Object.entries(value).map(([key, nested]) => [key, cloneValue(nested)]),
    );
  }

  return value;
}

function deepMergeRecords(
  base: Record<string, unknown> | undefined,
  overlay: Record<string, unknown> | undefined,
): Record<string, unknown> {
  const merged = new Map<string, unknown>();

  for (const [key, value] of Object.entries(base ?? {})) {
    merged.set(key, cloneValue(value));
  }

  for (const [key, overlayValue] of Object.entries(overlay ?? {})) {
    const baseValue = merged.get(key);

    merged.set(
      key,
      isPlainObject(baseValue) && isPlainObject(overlayValue)
        ? deepMergeRecords(baseValue, overlayValue)
        : cloneValue(overlayValue),
    );
  }

  return Object.fromEntries(merged);
}

function mergeJsonValues(base: unknown, overlay: unknown): unknown {
  if (isPlainObject(base) && isPlainObject(overlay)) {
    return deepMergeRecords(base, overlay);
  }

  return overlay !== undefined ? cloneValue(overlay) : cloneValue(base);
}

function mergeNamespaceMaps(
  base: Record<string, unknown>,
  overlay: Record<string, unknown>,
): Record<string, unknown> {
  const namespaces = new Set([
    ...Object.keys(base),
    ...Object.keys(overlay),
  ]);
  const result: Record<string, unknown> = {};

  for (const namespace of namespaces) {
    result[namespace] = mergeJsonValues(base[namespace], overlay[namespace]);
  }

  return result;
}

/**
 * Deep-merge two extension maps; overlay wins on scalar conflicts.
 */
export function mergeExtensionMaps(
  base: ExtensionMap,
  overlay: ExtensionMap,
): ExtensionMap {
  return mergeNamespaceMaps(base, overlay) as ExtensionMap;
}

/**
 * Merge maps for round-trip preserve: target wins on known keys;
 * unknown namespaces and keys from source are retained.
 */
export function preserveExtensionMaps(
  source: ExtensionMap,
  target: ExtensionMap,
): ExtensionMap {
  return mergeNamespaceMaps(source, target) as ExtensionMap;
}

/**
 * Deep-merge two module maps; object-valued namespaces are deep-merged while
 * array-valued namespaces are replaced by the overlay. Round-trip only — no
 * matching, activation, or scoring.
 */
export function mergeModuleMaps(
  base: ModuleMap,
  overlay: ModuleMap,
): ModuleMap {
  return mergeNamespaceMaps(base, overlay) as ModuleMap;
}

/**
 * Merge module maps for round-trip preserve: target wins on known keys;
 * unknown namespaces and keys from source are retained. Round-trip only — no
 * matching, activation, or scoring.
 */
export function preserveModuleMaps(
  source: ModuleMap,
  target: ModuleMap,
): ModuleMap {
  return mergeNamespaceMaps(source, target) as ModuleMap;
}
