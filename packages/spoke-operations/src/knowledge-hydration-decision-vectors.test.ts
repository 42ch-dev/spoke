import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

// Structural guard for the shared hydration corpus. It freezes the
// contract-table ids, fixture shape and decision outcomes; it imports no
// production symbol because Plan 2 owns the executable harness.

interface HydrationHandle {
  entry_id: string;
  revision: number;
  section_id: string;
  label: string;
  byte_size: number;
  byte_range?: { start: number; end: number };
  digest?: { algorithm: string; value: string };
}

interface HydrationVector {
  id: string;
  group: string;
  input: {
    capabilities: string[];
    client?: boolean;
    request: { handles: HydrationHandle[] };
    provider_reject?: { ref: string; error: { code: string; details?: unknown } };
    [member: string]: unknown;
  };
  expected: {
    success: boolean;
    error?: { code: string; details?: Record<string, unknown> };
    spans?: string[];
    provider_calls: { read: number; byte_reads: number };
  };
}

interface HydrationFixture {
  fixture: string;
  version: number;
  groups: Record<string, unknown>;
  vectors: HydrationVector[];
}

const FIXTURE = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../fixtures/knowledge-ops/hydration-decision-vectors.json",
    ),
    "utf8",
  ),
) as HydrationFixture;

/** Contract table (§Decision vectors) group rows; ids are frozen verbatim. */
const CONTRACT_IDS: Readonly<Record<string, readonly string[]>> = {
  "hydrate-shape": [
    "hydrate.shape.empty",
    "hydrate.shape.malformed-handle",
    "hydrate.shape.duplicate-handle",
    "hydrate.shape.range-inconsistent",
  ],
  "hydrate-capability": [
    "hydrate.capability.missing",
    "hydrate.capability.port-missing",
  ],
  "hydrate-authorization": [
    "hydrate.auth.out-of-scope",
    "hydrate.auth.disclosure-changed",
    "hydrate.auth.one-call-per-handle",
  ],
  "hydrate-pinned": [
    "hydrate.pinned.exact",
    "hydrate.pinned.write-between",
    "hydrate.pinned.pruned",
    "hydrate.pinned.not-retained",
    "hydrate.pinned.unknown-section",
    "hydrate.pinned.unknown-entry",
  ],
  "hydrate-fault": [
    "hydrate.fault.digest-mismatch",
    "hydrate.fault.digest-match",
    "hydrate.fault.size-mismatch",
    "hydrate.fault.provider-reject",
    "hydrate.fault.handle-echo",
  ],
  "hydrate-traversal": [
    "hydrate.traversal.single-section",
    "hydrate.mixed.servable-unservable",
  ],
  "hydrate-connect": [
    "hydrate.connect.op-unsupported-preregistration",
    "hydrate.connect.unknown-reserved-name",
    "hydrate.connect.service-missing",
    "hydrate.connect.shape-before-gate",
    "hydrate.connect.client.unnegotiated-success",
    "hydrate.connect.client.unknown-handle",
    "hydrate.connect.client.order",
    "hydrate.connect.client.digest-match",
    "hydrate.connect.client.digest-mismatch",
  ],
};

const BY_ID = new Map(FIXTURE.vectors.map((vector) => [vector.id, vector]));

function vector(id: string): HydrationVector {
  const found = BY_ID.get(id);
  if (found === undefined) throw new Error(`missing vector: ${id}`);
  return found;
}

/** Catalog reference a requested handle expands to: `<entry>-r<revision>/<section>`. */
function handleRef(handle: HydrationHandle): string {
  return `${handle.entry_id}-r${handle.revision}/${handle.section_id}`;
}

const ZERO_CALLS = { read: 0, byte_reads: 0 };

describe("hydration decision-vector corpus", () => {
  it("declares the fixture header, unique ids and the contract group set", () => {
    expect(FIXTURE.fixture).toBe("hydration-decision");
    expect(FIXTURE.version).toBe(1);
    expect(Array.isArray(FIXTURE.vectors)).toBe(true);

    const ids = FIXTURE.vectors.map((vector) => vector.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of ids) {
      expect(id).toMatch(/^[a-z0-9]+(?:[.-][a-z0-9]+)+$/);
    }

    const groups = [...new Set(FIXTURE.vectors.map((vector) => vector.group))].sort();
    expect(Object.keys(FIXTURE.groups).sort()).toEqual(groups);
  });

  it("covers every id of the contract table in its declared group", () => {
    for (const [group, requiredIds] of Object.entries(CONTRACT_IDS)) {
      expect(FIXTURE.groups).toHaveProperty(group);
      for (const id of requiredIds) {
        expect(vector(id).group).toBe(group);
      }
    }
  });

  it("keeps success and error exclusive with integer provider calls", () => {
    for (const entry of FIXTURE.vectors) {
      expect(typeof entry.expected.success, entry.id).toBe("boolean");
      if (entry.expected.success) {
        expect(Object.hasOwn(entry.expected, "error"), entry.id).toBe(false);
      } else {
        expect(typeof entry.expected.error?.code, entry.id).toBe("string");
        expect(entry.expected.error?.code.length, entry.id).toBeGreaterThan(0);
      }
      for (const member of ["read", "byte_reads"] as const) {
        const value = entry.expected.provider_calls[member];
        expect(Number.isInteger(value), `${entry.id}: ${member}`).toBe(true);
        expect(value, `${entry.id}: ${member}`).toBeGreaterThanOrEqual(0);
      }
    }
  });

  it("freezes generic absence as success with the handle omitted", () => {
    for (const id of [
      "hydrate.pinned.pruned",
      "hydrate.pinned.not-retained",
      "hydrate.pinned.unknown-section",
      "hydrate.pinned.unknown-entry",
    ]) {
      const entry = vector(id);
      expect(entry.expected.success, id).toBe(true);
      expect(entry.expected.spans ?? [], id).toEqual([]);
      expect(entry.expected.provider_calls.byte_reads, id).toBe(0);
    }
  });

  it("freezes port refusal as CAPABILITY_PORT_MISSING with no port call", () => {
    for (const id of [
      "hydrate.capability.port-missing",
      "hydrate.connect.service-missing",
    ]) {
      const entry = vector(id);
      expect(entry.expected.success, id).toBe(false);
      expect(entry.expected.error, id).toEqual({
        code: "CAPABILITY_PORT_MISSING",
        details: { method: "readKnowledgeHydrationSpan" },
      });
      expect(entry.expected.provider_calls, id).toEqual(ZERO_CALLS);
    }
  });

  it("freezes shape rejection before any dispatch gate or port call", () => {
    for (const id of ["hydrate.shape.empty", "hydrate.connect.shape-before-gate"]) {
      const entry = vector(id);
      expect(entry.expected.success, id).toBe(false);
      expect(entry.expected.error, id).toEqual({
        code: "INVALID_INPUT",
        details: { field: "handles" },
      });
      expect(entry.input.capabilities, id).toBeInstanceOf(Array);
      expect(entry.expected.provider_calls, id).toEqual(ZERO_CALLS);
    }
    // Shape runs before the dispatch gate, so it rejects unnegotiated sessions too.
    expect(vector("hydrate.connect.shape-before-gate").input.capabilities).toEqual([]);
  });

  it("freezes one authorization call per handle and no byte read for a refusal", () => {
    const outOfScope = vector("hydrate.auth.out-of-scope");
    const handles = outOfScope.input.request.handles;
    expect(outOfScope.expected.success).toBe(true);
    expect(outOfScope.expected.provider_calls.read).toBe(handles.length);
    // `byte_reads` counts served spans; the refused handle contributes none.
    expect(outOfScope.expected.provider_calls.byte_reads).toBe(
      outOfScope.expected.spans?.length ?? 0,
    );
    expect(outOfScope.expected.spans).toEqual([handleRef(handles[0]!)]);
    expect(outOfScope.expected.spans).not.toContain(handleRef(handles[1]!));

    const perHandle = vector("hydrate.auth.one-call-per-handle");
    expect(perHandle.expected.success).toBe(true);
    expect(perHandle.expected.provider_calls.read).toBe(
      perHandle.input.request.handles.length,
    );
  });

  it("freezes the whole-request fault at the rejecting call bound", () => {
    const entry = vector("hydrate.fault.provider-reject");
    const reject = entry.input.provider_reject;
    if (reject === undefined) throw new Error("provider-reject vector has no reject");
    const rejectedIndex = entry.input.request.handles.findIndex(
      (handle) => handleRef(handle) === reject.ref,
    );
    expect(rejectedIndex).toBeGreaterThanOrEqual(0);
    expect(entry.expected.success).toBe(false);
    expect(entry.expected.error).toEqual(reject.error);
    expect(entry.expected.spans ?? []).toEqual([]);
    // The library walk stops at the rejecting handle: no later handle is called.
    expect(entry.expected.provider_calls.read).toBe(rejectedIndex + 1);
    expect(entry.expected.provider_calls.byte_reads).toBe(rejectedIndex);
  });

  it("freezes client digest verification on both outcomes", () => {
    const match = vector("hydrate.connect.client.digest-match");
    expect(match.input.client).toBe(true);
    expect(match.expected.success).toBe(true);
    expect(match.expected.provider_calls).toEqual(ZERO_CALLS);

    const mismatch = vector("hydrate.connect.client.digest-mismatch");
    expect(mismatch.expected.success).toBe(false);
    expect(mismatch.expected.error).toEqual({
      code: "INTERNAL_ERROR",
      details: { kind: "transport" },
    });
    expect(mismatch.expected.provider_calls).toEqual(ZERO_CALLS);
  });
});
