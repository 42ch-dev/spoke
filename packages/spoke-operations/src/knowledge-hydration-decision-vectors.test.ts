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
    scope_entry_ids?: string[];
    disclosable_entry_ids?: string[];
    request: { handles: HydrationHandle[] };
    provider_reject?: { ref: string; error: { code: string; details?: unknown } };
    [member: string]: unknown;
  };
  expected: {
    success: boolean;
    error?: { code: string; details?: Record<string, unknown> };
    spans: string[];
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

/** Largest exactly representable integral JSON number. */
const MAX_EXACT_INTEGER = 2 ** 53;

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
      // Presence-exact: an omitted or null `spans` is corpus drift, not `[]`.
      expect(Array.isArray(entry.expected.spans), entry.id).toBe(true);
      if (entry.expected.success) {
        expect(Object.hasOwn(entry.expected, "error"), entry.id).toBe(false);
      } else {
        expect(typeof entry.expected.error?.code, entry.id).toBe("string");
        expect(entry.expected.error?.code.length, entry.id).toBeGreaterThan(0);
      }
      // Presence-exact: an extra call member is corpus drift, not an ignored count.
      expect(
        Object.keys(entry.expected.provider_calls).sort(),
        entry.id,
      ).toEqual(["byte_reads", "read"]);
      for (const member of ["read", "byte_reads"] as const) {
        const value = entry.expected.provider_calls[member];
        expect(Number.isInteger(value), `${entry.id}: ${member}`).toBe(true);
        expect(value, `${entry.id}: ${member}`).toBeGreaterThanOrEqual(0);
        expect(value, `${entry.id}: ${member}`).toBeLessThanOrEqual(MAX_EXACT_INTEGER);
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
      expect(entry.expected.spans, id).toEqual([]);
      expect(entry.expected.provider_calls, id).toEqual({
        read: entry.input.request.handles.length,
        byte_reads: 0,
      });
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
      expect(entry.input.request.handles, id).toEqual([]);
      expect(entry.expected.provider_calls, id).toEqual(ZERO_CALLS);
    }
    // Shape runs before the dispatch gate, so it rejects unnegotiated sessions too.
    expect(vector("hydrate.connect.shape-before-gate").input.capabilities).toEqual([]);
  });

  it("freezes authorization per handle against the scenario scope and disclosure", () => {
    const scenarios: {
      id: string;
      allowedEntryIds: (entry: HydrationVector) => string[] | undefined;
    }[] = [
      {
        id: "hydrate.auth.out-of-scope",
        allowedEntryIds: (entry) => entry.input.scope_entry_ids,
      },
      {
        id: "hydrate.auth.disclosure-changed",
        allowedEntryIds: (entry) => entry.input.disclosable_entry_ids,
      },
    ];

    for (const scenario of scenarios) {
      const entry = vector(scenario.id);
      const allowedIds = scenario.allowedEntryIds(entry);
      if (allowedIds === undefined) {
        throw new Error(`${scenario.id}: no authorization input`);
      }
      const allowed = new Set(allowedIds);
      const handles = entry.input.request.handles;
      const served = handles.filter((handle) => allowed.has(handle.entry_id));
      const refused = handles.filter((handle) => !allowed.has(handle.entry_id));

      expect(entry.expected.success, scenario.id).toBe(true);
      expect(served.length, scenario.id).toBeGreaterThan(0);
      expect(refused.length, scenario.id).toBeGreaterThan(0);
      expect(entry.expected.spans, scenario.id).toEqual(served.map(handleRef));
      for (const handle of refused) {
        expect(entry.expected.spans, scenario.id).not.toContain(handleRef(handle));
      }
      expect(entry.expected.provider_calls, scenario.id).toEqual({
        read: handles.length,
        byte_reads: served.length,
      });
    }

    const perHandle = vector("hydrate.auth.one-call-per-handle");
    const handles = perHandle.input.request.handles;
    expect(perHandle.expected.success).toBe(true);
    expect(handles.length).toBeGreaterThan(1);
    expect(new Set(handles.map((handle) => handle.entry_id)).size).toBe(1);
    expect(perHandle.expected.provider_calls).toEqual({
      read: handles.length,
      byte_reads: handles.length,
    });
  });

  it("freezes the whole-request fault at the rejecting call bound", () => {
    const entry = vector("hydrate.fault.provider-reject");
    const reject = entry.input.provider_reject;
    if (reject === undefined) throw new Error("provider-reject vector has no reject");
    const handles = entry.input.request.handles;
    const rejectedIndex = handles.findIndex(
      (handle) => handleRef(handle) === reject.ref,
    );

    // First handle served, second rejected, third present but never called.
    expect(handles.length).toBe(3);
    expect(rejectedIndex).toBe(1);
    expect(entry.expected.success).toBe(false);
    expect(entry.expected.error).toEqual(reject.error);
    expect(entry.expected.spans).toEqual([]);
    expect(entry.expected.provider_calls).toEqual({
      read: rejectedIndex + 1,
      byte_reads: rejectedIndex,
    });
  });

  it("freezes the verification-fault stop at the failing call bound", () => {
    const entry = vector("hydrate.fault.digest-mismatch");
    const handles = entry.input.request.handles;
    const providerSpans = entry.input.provider_spans as { ref?: string }[];
    const refs = providerSpans.map((span) => {
      if (span.ref === undefined) throw new Error("provider span has no ref");
      return span.ref;
    });

    // The second handle is servable: a walk that continued would consume a call.
    expect(handles.length).toBe(2);
    expect(handleRef(handles[0])).toBe("entry-a-r4/intro");
    expect(refs).toEqual(["entry-a-r4/intro", "entry-b-r5/summary"]);
    expect(refs).toContain(handleRef(handles[1]));
    expect(entry.expected.success).toBe(false);
    expect(entry.expected.spans).toEqual([]);
    expect(entry.expected.provider_calls).toEqual({ read: 1, byte_reads: 1 });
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
