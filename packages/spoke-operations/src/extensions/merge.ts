import type { ExtensionMap, ModuleMap } from "@42ch/spoke-schemas";

import { NARRATIVE_PACK_INVENTORY } from "../narrative/packs.js";

type SlotKeyMatcher = (key: string) => boolean;

const MENTAL_SLOTS = new Map<string, ReadonlySet<string>>(
  Object.entries(NARRATIVE_PACK_INVENTORY.mental).map(
    ([field, slots]): [string, ReadonlySet<string>] => [field, new Set(slots)],
  ),
);
const DYADIC_SLOTS = new Set(NARRATIVE_PACK_INVENTORY.dyadic);
const SHARED_SLOTS = new Set(NARRATIVE_PACK_INVENTORY.shared);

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

/**
 * Pair known-slot item arrays: equal length and matching string `item_key` at
 * every index. Each pair merges as a single-item slot; anything else is
 * `undefined` so the caller falls back to target replacement.
 */
function mergeItemArrays(
  base: readonly unknown[],
  overlay: readonly unknown[],
): unknown[] | undefined {
  if (base.length !== overlay.length) {
    return undefined;
  }

  const merged: unknown[] = [];
  for (const [index, baseItem] of base.entries()) {
    const overlayItem = overlay[index];
    if (!isPlainObject(baseItem) || !isPlainObject(overlayItem)) {
      return undefined;
    }

    const baseKey = baseItem.item_key;
    if (typeof baseKey !== "string" || baseKey !== overlayItem.item_key) {
      return undefined;
    }

    merged.push(deepMergeRecords(baseItem, overlayItem));
  }

  return merged;
}

function deepMergeRecords(
  base: Record<string, unknown> | undefined,
  overlay: Record<string, unknown> | undefined,
  slotKeys?: SlotKeyMatcher,
  childSlotKeys?: (key: string) => SlotKeyMatcher | undefined,
): Record<string, unknown> {
  const merged = new Map<string, unknown>();

  for (const [key, value] of Object.entries(base ?? {})) {
    merged.set(key, cloneValue(value));
  }

  for (const [key, overlayValue] of Object.entries(overlay ?? {})) {
    const baseValue = merged.get(key);

    if (
      slotKeys !== undefined &&
      slotKeys(key) &&
      Array.isArray(baseValue) &&
      Array.isArray(overlayValue)
    ) {
      const paired = mergeItemArrays(baseValue, overlayValue);
      if (paired !== undefined) {
        merged.set(key, paired);
        continue;
      }
    }

    merged.set(
      key,
      isPlainObject(baseValue) && isPlainObject(overlayValue)
        ? deepMergeRecords(baseValue, overlayValue, childSlotKeys?.(key))
        : cloneValue(overlayValue),
    );
  }

  return Object.fromEntries(merged);
}

function mergeJsonValues(
  base: unknown,
  overlay: unknown,
  slotKeys?: SlotKeyMatcher,
  childSlotKeys?: (key: string) => SlotKeyMatcher | undefined,
): unknown {
  if (isPlainObject(base) && isPlainObject(overlay)) {
    return deepMergeRecords(base, overlay, slotKeys, childSlotKeys);
  }

  return overlay !== undefined ? cloneValue(overlay) : cloneValue(base);
}

function mentalChildSlots(field: string): SlotKeyMatcher | undefined {
  const slots = MENTAL_SLOTS.get(field);
  return slots === undefined ? undefined : (key) => slots.has(key);
}

/**
 * Namespace-level merge. Only the three narrative carriers opt into inventory
 * slot pairing; every other namespace keeps target replacement for arrays.
 */
function mergeNamespaceValue(
  namespace: string,
  base: unknown,
  overlay: unknown,
  slotAware: boolean,
): unknown {
  if (!slotAware) {
    return mergeJsonValues(base, overlay);
  }

  switch (namespace) {
    case "relational":
      return mergeJsonValues(base, overlay, (key) => DYADIC_SLOTS.has(key));
    case "shared":
      return mergeJsonValues(base, overlay, (key) => SHARED_SLOTS.has(key));
    case "mental":
      return mergeJsonValues(base, overlay, undefined, mentalChildSlots);
    default:
      return mergeJsonValues(base, overlay);
  }
}

function mergeNamespaceMaps(
  base: Record<string, unknown>,
  overlay: Record<string, unknown>,
  slotAware = false,
): Record<string, unknown> {
  // Own entries only: an inherited member such as `constructor` must never
  // stand in for a namespace either side omits.
  const namespaces = new Map<
    string,
    { base?: unknown; overlay?: unknown }
  >();

  for (const [namespace, value] of Object.entries(base)) {
    namespaces.set(namespace, { base: value });
  }
  for (const [namespace, value] of Object.entries(overlay)) {
    const entry = namespaces.get(namespace);
    if (entry === undefined) {
      namespaces.set(namespace, { overlay: value });
    } else {
      entry.overlay = value;
    }
  }

  const result = new Map<string, unknown>();
  for (const [namespace, entry] of namespaces) {
    result.set(
      namespace,
      mergeNamespaceValue(namespace, entry.base, entry.overlay, slotAware),
    );
  }

  return Object.fromEntries(result);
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
 * array-valued namespaces are replaced by the overlay. The exception is a
 * known narrative slot path, where matching item arrays pair per item so
 * source-only members survive. Round-trip only — no matching, activation, or
 * scoring.
 */
export function mergeModuleMaps(
  base: ModuleMap,
  overlay: ModuleMap,
): ModuleMap {
  return mergeNamespaceMaps(base, overlay, true) as ModuleMap;
}

/**
 * Merge module maps for round-trip preserve: target wins on known keys;
 * unknown namespaces and keys from source are retained. Known narrative slot
 * item arrays pair per item, so opaque source members survive; every other
 * array is replaced by the target. Round-trip only — no matching, activation,
 * or scoring.
 */
export function preserveModuleMaps(
  source: ModuleMap,
  target: ModuleMap,
): ModuleMap {
  return mergeNamespaceMaps(source, target, true) as ModuleMap;
}
