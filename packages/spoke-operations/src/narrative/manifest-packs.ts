import type { HostCapabilityManifest } from "@42ch/spoke-schemas";

import {
  spokeOk,
  spokeReject,
  SpokeRejectCode,
  type SpokeReject,
  type SpokeResult,
} from "../result.js";
import { MAX_SCHEMA_VERSION } from "../wire-scalars.js";
import { NARRATIVE_PACK_IDS } from "./packs.js";
import type { NarrativePackId } from "./slot-item.js";
import type { NarrativeValidationContext } from "./validate.js";

type DeclaredPacks = NarrativeValidationContext["declared_packs"];

function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return false;
  }
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

/** Advertisement arrays: exact integers in the closed `[0, 2^53-1]` domain. */
function isAdvertisedIntegers(value: unknown): value is number[] {
  return (
    Array.isArray(value) &&
    value.every(
      (version) =>
        typeof version === "number" &&
        Number.isInteger(version) &&
        version >= 0 &&
        version <= MAX_SCHEMA_VERSION,
    )
  );
}

/** Extension restatement shape: integer arrays, without the advertisement interval. */
function isIntegerArray(value: unknown): value is number[] {
  return (
    Array.isArray(value) &&
    value.every((version) => typeof version === "number" && Number.isInteger(version))
  );
}

/**
 * UTF-8 byte order for member names: the project's string ordering (never a
 * default sort). UTF-8 byte order equals Unicode code-point order.
 */
function compareUtf8(left: string, right: string): number {
  const a = Array.from(left, (char) => char.codePointAt(0) ?? 0);
  const b = Array.from(right, (char) => char.codePointAt(0) ?? 0);
  for (let index = 0; index < Math.min(a.length, b.length); index += 1) {
    if (a[index] !== b[index]) {
      return a[index] - b[index];
    }
  }
  return a.length - b.length;
}

/**
 * A restatement of `module_packs` (`spoke-data-model.md` § Module packs): a
 * non-empty object keyed only by Pack ids whose values are integer arrays.
 */
function isPackDeclaration(value: unknown): boolean {
  if (!isPlainObject(value)) {
    return false;
  }
  const entries = Object.entries(value);
  return (
    entries.length > 0 &&
    entries.every(
      ([key, versions]) =>
        (NARRATIVE_PACK_IDS as readonly string[]).includes(key) &&
        isIntegerArray(versions),
    )
  );
}

/** The first `extensions.<ns>.<key>` restatement in UTF-8 byte order. */
function duplicateModulePacks(
  manifest: HostCapabilityManifest,
): SpokeReject | undefined {
  const extensions = manifest.extensions ?? {};
  for (const namespace of Object.keys(extensions).sort(compareUtf8)) {
    const bag = extensions[namespace];
    if (!isPlainObject(bag)) {
      continue;
    }
    const key = Object.keys(bag)
      .sort(compareUtf8)
      .find((member) => isPackDeclaration(bag[member]));
    if (key !== undefined) {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        "Host capability manifest rejected: duplicate_module_packs",
        {
          reason: "duplicate_module_packs",
          field: "extensions",
          namespace,
          key,
        },
      );
    }
  }
  return undefined;
}

/**
 * Builds the validator context's `declared_packs` from the manifest's optional
 * `module_packs` member, refusing an `extensions` restatement of it first.
 *
 * All three Pack keys are always present; an absent member or Pack maps to an
 * empty array (the explicit opt-out), a present member that is not a plain
 * object or carries a key outside the three Pack ids is rejected, and each
 * array is copied exactly — same order, same duplicates. No validator entry
 * point is involved.
 */
export function narrativePacksFromManifest(
  manifest: HostCapabilityManifest,
): SpokeResult<DeclaredPacks> {
  const duplicate = duplicateModulePacks(manifest);
  if (duplicate !== undefined) {
    return duplicate;
  }

  const member = manifest.module_packs;
  if (member !== undefined && !isPlainObject(member)) {
    return spokeReject(
      SpokeRejectCode.INVALID_INPUT,
      "Host capability manifest rejected: invalid_module_packs",
      { reason: "invalid_module_packs", field: "module_packs" },
    );
  }
  if (member !== undefined) {
    for (const key of Object.keys(member).sort(compareUtf8)) {
      if (!NARRATIVE_PACK_IDS.some((pack) => pack === key)) {
        return spokeReject(
          SpokeRejectCode.INVALID_INPUT,
          "Host capability manifest rejected: invalid_module_packs",
          { reason: "invalid_module_packs", field: `module_packs.${key}` },
        );
      }
    }
  }
  const declared: Record<NarrativePackId, number[]> = {
    participant: [],
    dyadic: [],
    shared: [],
  };
  for (const pack of NARRATIVE_PACK_IDS) {
    const versions = member === undefined ? undefined : member[pack];
    if (versions === undefined) {
      continue;
    }
    if (!isAdvertisedIntegers(versions)) {
      return spokeReject(
        SpokeRejectCode.INVALID_INPUT,
        "Host capability manifest rejected: invalid_module_packs",
        { reason: "invalid_module_packs", field: `module_packs.${pack}` },
      );
    }
    declared[pack] = [...versions];
  }
  return spokeOk(declared);
}
