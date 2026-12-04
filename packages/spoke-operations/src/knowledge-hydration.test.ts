import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import type {
  HydrationHandle,
  KnowledgeHydrateSpan,
  Principal,
  Scope,
} from "@42ch/spoke-schemas";

import type { KnowledgeHydrationPort, KnowledgeHydrationPorts } from "./adapter/ports.js";
import { KNOWLEDGE_VIEW_CAPABILITY } from "./knowledge-view.js";
import {
  hydrateKnowledge,
  validateKnowledgeHydrateRequest,
} from "./knowledge-hydration.js";
import {
  spokeOk,
  spokeReject,
  type SpokeRejectCode,
  type SpokeResult,
} from "./result.js";

interface FixtureSection {
  section_id: string;
  label: string;
  byte_size: number;
  byte_range?: { start: number; end: number };
  digest?: { algorithm: string; value: string };
  text: string;
}

interface FixtureCatalog {
  id: string;
  entry_id: string;
  revision: number;
  canonical_utf8: string;
  sections: FixtureSection[];
}

interface FixtureSubject {
  entry_id: string;
  entry_type: string;
  revision: number;
  pruned_revisions: number[];
  not_retained_revisions: number[];
}

interface FixtureProviderSpan {
  ref: string;
  text?: string;
  handle?: HydrationHandle;
}

interface FixtureVector {
  id: string;
  group: string;
  input: {
    capabilities?: string[];
    port?: "present" | "absent";
    scope_entry_ids?: string[];
    disclosable_entry_ids?: string[];
    request: { handles: unknown };
    provider_spans?: FixtureProviderSpan[];
    provider_reject?: {
      ref: string;
      error: { code: string; details?: Record<string, unknown> };
    };
  };
  expected: {
    success: boolean;
    error?: { code: string; details?: Record<string, unknown> };
    spans: string[];
    provider_calls: { read: number; byte_reads: number };
  };
}

interface Fixture {
  fixture: string;
  version: number;
  subjects: Record<string, FixtureSubject>;
  section_catalogs: FixtureCatalog[];
  disclosable_entry_ids: string[];
  vectors: FixtureVector[];
}

const FIXTURE = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../fixtures/knowledge-ops/hydration-decision-vectors.json",
    ),
    "utf8",
  ),
) as Fixture;

const principal: Principal = { principal_id: "principal-fixture", extensions: {} };
/**
 * The `hydrate-connect` group is served by the Connect surfaces (Tasks 3/4);
 * this harness owns every vector the library itself can execute.
 */
const LIBRARY_GROUPS = [
  "hydrate-shape",
  "hydrate-capability",
  "hydrate-authorization",
  "hydrate-pinned",
  "hydrate-fault",
  "hydrate-traversal",
] as const;

const LIBRARY_VECTORS = FIXTURE.vectors.filter((vector) =>
  (LIBRARY_GROUPS as readonly string[]).includes(vector.group),
);

function refOf(handle: HydrationHandle): string {
  return `${handle.entry_id}-r${handle.revision}/${handle.section_id}`;
}

interface Counts {
  read: number;
  byte_reads: number;
}

interface Observation {
  success: boolean;
  code?: string;
  details?: Record<string, unknown>;
  spans: string[];
  calls: Counts;
  called: string[];
}

/**
 * Provider-neutral fake: it re-authorizes each handle against the fixture
 * subject/scope/disclosure state, reads bytes only for a servable span, and
 * records one `read` per call plus one `byte_reads` per actual byte read.
 */
function buildPort(
  vector: FixtureVector,
  counts: Counts,
  called: string[],
): KnowledgeHydrationPort {
  const input = vector.input;
  const disclosable = input.disclosable_entry_ids ?? FIXTURE.disclosable_entry_ids;
  const spansByRef = new Map(
    (input.provider_spans ?? []).map((span) => [span.ref, span]),
  );

  return {
    async readKnowledgeHydrationSpan(
      admittedPrincipal: Principal,
      admittedScope: Scope,
      handle: HydrationHandle,
    ): Promise<SpokeResult<KnowledgeHydrateSpan | undefined>> {
      counts.read += 1;
      const ref = refOf(handle);
      called.push(ref);

      const reject = input.provider_reject;
      if (reject !== undefined && reject.ref === ref) {
        return spokeReject(
          reject.error.code as SpokeRejectCode,
          "fixture provider reject",
          reject.error.details,
        );
      }

      const subject = FIXTURE.subjects[handle.entry_id];
      if (
        admittedPrincipal.principal_id !== principal.principal_id ||
        subject === undefined ||
        (admittedScope.entry_ids !== undefined &&
          !admittedScope.entry_ids.includes(handle.entry_id)) ||
        !disclosable.includes(handle.entry_id) ||
        subject.pruned_revisions.includes(handle.revision) ||
        subject.not_retained_revisions.includes(handle.revision)
      ) {
        return spokeOk<KnowledgeHydrateSpan | undefined>(undefined);
      }

      const catalog = FIXTURE.section_catalogs.find(
        (candidate) =>
          candidate.entry_id === handle.entry_id &&
          candidate.revision === handle.revision,
      );
      const section = catalog?.sections.find(
        (candidate) => candidate.section_id === handle.section_id,
      );
      if (section === undefined) {
        return spokeOk<KnowledgeHydrateSpan | undefined>(undefined);
      }

      counts.byte_reads += 1;
      const override = spansByRef.get(ref);
      return spokeOk({
        handle: override?.handle ?? handle,
        text: override?.text ?? section.text,
      });
    },
  };
}

async function runVector(vector: FixtureVector): Promise<Observation> {
  const calls: Counts = { read: 0, byte_reads: 0 };
  const called: string[] = [];

  // The capability gate lives on the Connect dispatch surface (Task 3/4);
  // here it models only the refusal hydrateKnowledge would never observe.
  if (!(vector.input.capabilities ?? []).includes(KNOWLEDGE_VIEW_CAPABILITY)) {
    return { success: false, code: "capability_missing", spans: [], calls, called };
  }

  const port =
    vector.input.port === "absent" ? undefined : buildPort(vector, calls, called);
  const ports: KnowledgeHydrationPorts =
    port === undefined ? {} : { asKnowledgeHydration: () => port };
  const scope: Scope = {
    scope_id: "scope-fixture",
    ...(vector.input.scope_entry_ids === undefined
      ? {}
      : { entry_ids: vector.input.scope_entry_ids }),
  };

  const result = await hydrateKnowledge(ports, principal, scope, vector.input.request);
  if (!result.ok) {
    return {
      success: false,
      code: result.code,
      details: result.details,
      spans: [],
      calls,
      called,
    };
  }
  return {
    success: true,
    spans: result.value.spans.map((span) => refOf(span.handle)),
    calls,
    called,
  };
}

function expectObserved(observed: Observation, expected: FixtureVector["expected"]): void {
  expect(observed.success).toBe(expected.success);
  if (!expected.success) {
    expect(observed.code).toBe(expected.error?.code);
    expect(observed.details).toEqual(expected.error?.details);
  }
  expect(observed.spans).toEqual(expected.spans);
  expect(observed.calls).toEqual(expected.provider_calls);
}

function handle(sectionId: string): HydrationHandle {
  return {
    entry_id: "entry-a",
    revision: 4,
    section_id: sectionId,
    label: "Intro",
    byte_size: 12,
  };
}

describe("knowledge hydration decision vectors", () => {
  for (const vector of LIBRARY_VECTORS) {
    it(vector.id, async () => {
      expectObserved(await runVector(vector), vector.expected);
    });
  }

  it("hydrate.mixed.servable-unservable calls once per requested handle in request order", async () => {
    const vector = LIBRARY_VECTORS.find(
      (candidate) => candidate.id === "hydrate.mixed.servable-unservable",
    );
    expect(vector).toBeDefined();
    const observed = await runVector(vector as FixtureVector);
    expect(observed.called).toEqual([
      "entry-a-r4/intro",
      "entry-a-r4/missing",
      "entry-b-r5/summary",
      "entry-private-r2/notes",
    ]);
    expect(observed.spans).toEqual(["entry-a-r4/intro", "entry-b-r5/summary"]);
    expect(observed.calls).toEqual({ read: 4, byte_reads: 2 });
  });

  it("hydrate.fault.provider-reject stops the walk before later handles", async () => {
    const vector = LIBRARY_VECTORS.find(
      (candidate) => candidate.id === "hydrate.fault.provider-reject",
    );
    expect(vector).toBeDefined();
    const observed = await runVector(vector as FixtureVector);
    expect(observed.called).toEqual(["entry-a-r4/intro", "entry-a-r4/body"]);
    expect(observed.calls).toEqual({ read: 2, byte_reads: 1 });
  });
});

describe("validateKnowledgeHydrateRequest bounds", () => {
  it("accepts exactly 1000 unique handles", () => {
    const handles = Array.from({ length: 1000 }, (_, index) => handle(`section-${index}`));
    const result = validateKnowledgeHydrateRequest({ handles });
    expect(result.ok).toBe(true);
  });

  it("refuses 1001 handles with zero port calls", async () => {
    const handles = Array.from({ length: 1001 }, (_, index) => handle(`section-${index}`));
    const calls: Counts = { read: 0, byte_reads: 0 };
    const port: KnowledgeHydrationPort = {
      async readKnowledgeHydrationSpan() {
        calls.read += 1;
        return spokeOk<KnowledgeHydrateSpan | undefined>(undefined);
      },
    };
    const result = await hydrateKnowledge(
      { asKnowledgeHydration: () => port },
      principal,
      { scope_id: "scope-fixture" },
      { handles },
    );
    expect(result).toEqual({
      ok: false,
      code: "INVALID_INPUT",
      message: expect.any(String),
      details: { field: "handles" },
    });
    expect(calls).toEqual({ read: 0, byte_reads: 0 });
  });

  it("refuses unknown request members and non-object handles but allows an empty entry_id", () => {
    const unknownTopLevel = validateKnowledgeHydrateRequest({
      handles: [handle("intro")],
      layers: ["l0"],
    });
    expect(unknownTopLevel).toEqual({
      ok: false,
      code: "INVALID_INPUT",
      message: expect.any(String),
      details: { field: "handles" },
    });

    const nonObjectHandle = validateKnowledgeHydrateRequest({ handles: ["intro"] });
    expect(nonObjectHandle.ok).toBe(false);
    expect(nonObjectHandle.ok ? undefined : nonObjectHandle.details).toEqual({
      field: "handles",
    });

    const smallestUnknown = validateKnowledgeHydrateRequest({
      handles: [{ ...handle("intro"), 10: true, 2: true }],
    });
    expect(smallestUnknown).toEqual({
      ok: false,
      code: "INVALID_INPUT",
      message: expect.any(String),
      details: { field: "handles[0].10" },
    });

    const emptyEntryId = validateKnowledgeHydrateRequest({
      handles: [{ ...handle("intro"), entry_id: "" }],
    });
    expect(emptyEntryId.ok).toBe(true);
  });

  it("refuses non-integer offsets, empty labels and non-sha256 digests at shape time", () => {
    const malformed = [
      { ...handle("intro"), revision: 1.5 },
      { ...handle("intro"), byte_size: -1 },
      { ...handle("intro"), label: "" },
      { ...handle("intro"), digest: { algorithm: "sha256", value: "ABC" } },
      { ...handle("intro"), byte_range: { start: 2, end: 1 } },
      { ...handle("intro"), extra: true },
    ];
    for (const candidate of malformed) {
      const result = validateKnowledgeHydrateRequest({ handles: [candidate] });
      expect(result.ok).toBe(false);
      expect(result.ok ? undefined : result.code).toBe("INVALID_INPUT");
    }
  });
});

describe("hydrated span echo verification", () => {
  it("rejects an echoed handle with an extra, missing or type-changed member before byte_size", async () => {
    const requested = handle("intro");
    const nonEnumerableDigest: Record<string, unknown> = { ...requested };
    Object.defineProperty(nonEnumerableDigest, "digest", {
      value: undefined,
      enumerable: false,
      configurable: true,
    });
    const echoes: unknown[] = [
      { ...requested, extra: true },
      {
        entry_id: requested.entry_id,
        revision: requested.revision,
        section_id: requested.section_id,
        byte_size: requested.byte_size,
      },
      // Optional-member presence must match exactly.
      { ...requested, digest: undefined },
      // Non-enumerable own members are still own members.
      nonEnumerableDigest,
      // Strict primitive types: a boxed number is not the requested revision.
      { ...requested, revision: new Number(4) },
    ];
    for (const echo of echoes) {
      const port: KnowledgeHydrationPort = {
        async readKnowledgeHydrationSpan() {
          // 12 UTF-8 bytes match byte_size, so only the echo check can refuse.
          return spokeOk({ handle: echo as HydrationHandle, text: "Alpha intro." });
        },
      };
      const result = await hydrateKnowledge(
        { asKnowledgeHydration: () => port },
        principal,
        { scope_id: "scope-fixture" },
        { handles: [requested] },
      );
      expect(result).toEqual({
        ok: false,
        code: "INVALID_PACKET_INPUT",
        message: expect.any(String),
        details: {
          entry_id: "entry-a",
          section_id: "intro",
          field: "handle",
          capability: "spoke-knowledge-view",
        },
      });
    }
  });
});
