/**
 * Pinned hydration for `knowledge.hydrate` (spoke-knowledge-view).
 *
 * Shape-validates a `KnowledgeHydrateRequest`, then asks the standalone
 * hydration port for exactly one span per handle in request order,
 * re-authorizing nothing on the provider's behalf. A provider absence
 * (`undefined`) omits the span; a provider reject passes through unchanged;
 * a span failing echo/length/digest verification rejects the whole request.
 */

import { sha256 } from "@noble/hashes/sha2.js";
import { bytesToHex } from "@noble/hashes/utils.js";

import type {
  HydrationHandle,
  KnowledgeHydrateResponse,
  KnowledgeHydrateSpan,
  Principal,
  Scope,
} from "@42ch/spoke-schemas";

import type { KnowledgeHydrationPorts } from "./adapter/ports.js";
import { KNOWLEDGE_VIEW_CAPABILITY } from "./knowledge-view.js";
import {
  SpokeRejectCode,
  spokeOk,
  spokeReject,
  type SpokeReject,
  type SpokeResult,
} from "./result.js";

/** Bounded handle set accepted by `knowledge.hydrate` (`maxItems: 1000`). */
export const MAX_HYDRATION_HANDLES = 1000;

/** Protocol-facing port method named by `CAPABILITY_PORT_MISSING` details. */
const PORT_METHOD = "readKnowledgeHydrationSpan";

const MAX_BYTE_OFFSET = 2 ** 53;
const SHA256_HEX = /^[0-9a-f]{64}$/;
const HANDLE_MEMBERS: Readonly<Record<string, true>> = {
  entry_id: true,
  revision: true,
  section_id: true,
  label: true,
  byte_size: true,
  byte_range: true,
  digest: true,
};
const BYTE_RANGE_MEMBERS: Readonly<Record<string, true>> = {
  start: true,
  end: true,
};
const DIGEST_MEMBERS: Readonly<Record<string, true>> = {
  algorithm: true,
  value: true,
};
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
    value <= MAX_BYTE_OFFSET
  );
}

function shapeReject(field: string, message: string): SpokeReject {
  return spokeReject(SpokeRejectCode.INVALID_INPUT, message, { field });
}

/**
 * Validate the complete handle set before capability, admission or any port
 * call. A violation rejects the whole request with `INVALID_INPUT` and no
 * partial result; `details.field` names `handles` or `handles[i].<member>`.
 */
export function validateKnowledgeHydrateRequest(
  request: unknown,
): SpokeResult<HydrationHandle[]> {
  if (!isPlainObject(request)) {
    return shapeReject("handles", "knowledge hydrate request must be an object");
  }
  if (Object.keys(request).some((member) => member !== "handles")) {
    return shapeReject(
      "handles",
      "knowledge hydrate request carries no such member",
    );
  }
  const handles = request.handles;
  if (!Array.isArray(handles)) {
    return shapeReject("handles", "knowledge hydrate handles must be an array");
  }
  if (handles.length === 0) {
    return shapeReject(
      "handles",
      "knowledge hydrate requires at least one handle",
    );
  }
  if (handles.length > MAX_HYDRATION_HANDLES) {
    return shapeReject(
      "handles",
      `knowledge hydrate accepts at most ${MAX_HYDRATION_HANDLES} handles`,
    );
  }

  const seen = new Set<string>();
  for (let index = 0; index < handles.length; index += 1) {
    const handle: unknown = handles[index];
    const field = `handles[${index}]`;
    if (!isPlainObject(handle)) {
      return shapeReject("handles", "hydration handle must be an object");
    }
    const unknownMember = Object.keys(handle)
      .filter((member) => HANDLE_MEMBERS[member] !== true)
      .sort()[0];
    if (unknownMember !== undefined) {
      return shapeReject(
        `${field}.${unknownMember}`,
        "hydration handle carries no such member",
      );
    }
    if (typeof handle.entry_id !== "string") {
      return shapeReject(
        `${field}.entry_id`,
        "hydration handle entry_id must be a string",
      );
    }
    if (!isByteOffset(handle.revision)) {
      return shapeReject(
        `${field}.revision`,
        "hydration handle revision must be an exact integer in [0, 2^53]",
      );
    }
    if (!isNonEmptyString(handle.section_id)) {
      return shapeReject(
        `${field}.section_id`,
        "hydration handle section_id must be a non-empty string",
      );
    }
    if (!isNonEmptyString(handle.label)) {
      return shapeReject(
        `${field}.label`,
        "hydration handle label must be a non-empty string",
      );
    }
    if (!isByteOffset(handle.byte_size)) {
      return shapeReject(
        `${field}.byte_size`,
        "hydration handle byte_size must be an exact integer in [0, 2^53]",
      );
    }

    const byteRange: unknown = handle.byte_range;
    if (byteRange !== undefined) {
      if (
        !isPlainObject(byteRange) ||
        Object.keys(byteRange).some((key) => BYTE_RANGE_MEMBERS[key] !== true) ||
        !isByteOffset(byteRange.start) ||
        !isByteOffset(byteRange.end) ||
        byteRange.start > byteRange.end ||
        byteRange.end - byteRange.start !== handle.byte_size
      ) {
        return shapeReject(
          `${field}.byte_range`,
          "hydration handle byte_range must be a consistent half-open UTF-8 range",
        );
      }
    }

    const digest: unknown = handle.digest;
    if (digest !== undefined) {
      if (
        !isPlainObject(digest) ||
        Object.keys(digest).some((key) => DIGEST_MEMBERS[key] !== true) ||
        digest.algorithm !== "sha256" ||
        typeof digest.value !== "string" ||
        !SHA256_HEX.test(digest.value)
      ) {
        return shapeReject(
          `${field}.digest`,
          "hydration handle digest must be a lowercase sha256 hex value",
        );
      }
    }

    const key = JSON.stringify([
      handle.entry_id,
      handle.revision,
      handle.section_id,
    ]);
    if (seen.has(key)) {
      return shapeReject(
        "handles",
        "hydration handle set contains a duplicate (entry_id, revision, section_id)",
      );
    }
    seen.add(key);
  }

  return spokeOk((handles as HydrationHandle[]).map(snapshotHandle));
}

/**
 * Own a validated handle, including its nested range and digest objects, so
 * neither the caller nor the port can reach the verification baseline after
 * validation has passed.
 */
function snapshotHandle(handle: HydrationHandle): HydrationHandle {
  const copy: HydrationHandle = {
    entry_id: handle.entry_id,
    revision: handle.revision,
    section_id: handle.section_id,
    label: handle.label,
    byte_size: handle.byte_size,
  };
  if (handle.byte_range !== undefined) {
    copy.byte_range = {
      start: handle.byte_range.start,
      end: handle.byte_range.end,
    };
  }
  if (handle.digest !== undefined) {
    copy.digest = { algorithm: handle.digest.algorithm, value: handle.digest.value };
  }
  return copy;
}

function sameOwnKeys(left: object, right: object): boolean {
  // Reflect.ownKeys includes non-enumerable and symbol keys; Object.keys does not.
  const leftKeys = Reflect.ownKeys(left);
  const rightKeys = Reflect.ownKeys(right);
  return (
    leftKeys.length === rightKeys.length &&
    leftKeys.every((key) => rightKeys.includes(key))
  );
}

/**
 * Exact echo of the requested handle: equal own-key sets at every level and
 * strict primitive values. An absent optional member, a boxed number or any
 * changed value therefore cannot pass.
 */
function echoedHandleMatches(
  requested: HydrationHandle,
  echoed: unknown,
): boolean {
  if (!isPlainObject(echoed) || !sameOwnKeys(requested, echoed)) {
    return false;
  }
  if (
    echoed.entry_id !== requested.entry_id ||
    echoed.revision !== requested.revision ||
    echoed.section_id !== requested.section_id ||
    echoed.label !== requested.label ||
    echoed.byte_size !== requested.byte_size
  ) {
    return false;
  }
  const requestedRange = requested.byte_range;
  if (requestedRange !== undefined) {
    const echoedRange = echoed.byte_range;
    if (
      !isPlainObject(echoedRange) ||
      !sameOwnKeys(requestedRange, echoedRange) ||
      echoedRange.start !== requestedRange.start ||
      echoedRange.end !== requestedRange.end
    ) {
      return false;
    }
  }
  const requestedDigest = requested.digest;
  if (requestedDigest !== undefined) {
    const echoedDigest = echoed.digest;
    if (
      !isPlainObject(echoedDigest) ||
      !sameOwnKeys(requestedDigest, echoedDigest) ||
      echoedDigest.algorithm !== requestedDigest.algorithm ||
      echoedDigest.value !== requestedDigest.value
    ) {
      return false;
    }
  }
  return true;
}

function verificationFault(
  handle: HydrationHandle,
  field: string,
  message: string,
): SpokeReject {
  return spokeReject(SpokeRejectCode.INVALID_PACKET_INPUT, message, {
    entry_id: handle.entry_id,
    section_id: handle.section_id,
    field,
    capability: KNOWLEDGE_VIEW_CAPABILITY,
  });
}

function verifySpan(
  handle: HydrationHandle,
  span: KnowledgeHydrateSpan,
): SpokeReject | undefined {
  if (!echoedHandleMatches(handle, span.handle)) {
    return verificationFault(
      handle,
      "handle",
      "hydrated span does not echo the requested handle",
    );
  }
  const bytes = utf8Encoder.encode(span.text);
  if (bytes.length !== handle.byte_size) {
    return verificationFault(
      handle,
      "byte_size",
      "hydrated span UTF-8 length does not match the handle byte_size",
    );
  }
  if (handle.digest !== undefined && bytesToHex(sha256(bytes)) !== handle.digest.value) {
    return verificationFault(
      handle,
      "digest",
      "hydrated span digest does not match the handle digest",
    );
  }
  return undefined;
}

/**
 * Serve the requested pinned spans, in request order.
 *
 * Exactly one port call per valid handle; a reject stops the walk and the
 * whole request carries the provider's code. `undefined` appends nothing, so
 * a mixed request succeeds with its servable spans as a subsequence of the
 * requested handles. The library never authorizes, batches or caches.
 */
export async function hydrateKnowledge(
  ports: KnowledgeHydrationPorts,
  principal: Principal,
  scope: Scope,
  request: unknown,
): Promise<SpokeResult<KnowledgeHydrateResponse>> {
  const validated = validateKnowledgeHydrateRequest(request);
  if (!validated.ok) {
    return validated;
  }
  const port = ports.asKnowledgeHydration?.();
  if (port === undefined) {
    return spokeReject(
      SpokeRejectCode.CAPABILITY_PORT_MISSING,
      "spoke-knowledge-view hydration port is not attached",
      { method: PORT_METHOD },
    );
  }

  const spans: KnowledgeHydrateSpan[] = [];
  for (const handle of validated.value) {
    // The port gets its own copy, so mutating it cannot change the echo
    // baseline this walk verifies against.
    const read = await port.readKnowledgeHydrationSpan(
      principal,
      scope,
      snapshotHandle(handle),
    );
    if (!read.ok) {
      return read;
    }
    if (read.value === undefined) {
      continue;
    }
    const fault = verifySpan(handle, read.value);
    if (fault !== undefined) {
      return fault;
    }
    // Publish only the closed `{handle, text}` span: a provider's extra
    // members must never reach the signed wire shape.
    spans.push({ handle, text: read.value.text });
  }
  return spokeOk({ spans });
}
