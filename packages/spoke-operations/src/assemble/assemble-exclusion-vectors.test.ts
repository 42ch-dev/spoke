import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import type {
  AssembleRequest,
  CognitionSelection,
  KnowledgeEntry,
  Scope,
} from "@42ch/spoke-schemas";
import { describe, expect, it } from "vitest";

import {
  buildAssemblePacket,
  orchestrateAssemble,
  projectKnowledgeViewEntry,
  spokeOk,
  validateKnowledgeViewRequest,
  type AssembleCapabilities,
  type BaselinePorts,
  type KnowledgeViewSection,
  type KnowledgeViewSectionCatalog,
  type SpokeResult,
} from "../index.js";
import type {
  AssembleResponse,
  KnowledgeViewEntry,
  KnowledgeViewLayer,
  KnowledgeViewRequest,
} from "@42ch/spoke-schemas";
import { knowledgeEntryPassesScopeAuthorization } from "../scope/match.js";

// Shared parity harness: every executable `assemble`-surface vector in
// fixtures/knowledge-ops/assemble-exclusion-vectors.json runs through
// orchestrateAssemble and asserts the frozen expected outcome, so the
// TypeScript and Rust stacks sign the same canonical result per vector id.

interface VectorSubject {
  entry_id: string;
  entry_type: string;
  canonical_name: string;
  revision?: number;
  body: { summary: string };
}

interface VectorExpectedEntry {
  entry_id: string;
  revision?: number;
}

interface VectorSection {
  section_id: string;
  label: string;
  text: string;
  byte_size: number;
  byte_range?: { start: number; end: number };
  digest?: { algorithm: string; value: string };
}

interface AssembleVector {
  id: string;
  group: string;
  surface: string;
  input: {
    capabilities: string[];
    candidate_ids?: string[];
    authorized_entry_ids?: string[];
    scope_entry_ids?: string[];
    exclude_injected?: { entry_id: string; revision: number }[];
    max_entries?: number;
    cognition_projection?: { entry_ids: string[] };
    request?: {
      layers?: string[];
      knowledge_view?: { layers: string[] };
    };
    catalog_id?: string;
    section_id?: string;
    knowledge_view_requested?: boolean;
    view_layers?: string[];
  };
  expected: {
    success: boolean;
    entries?: VectorExpectedEntry[];
    error?: { code: string; details?: Record<string, unknown> };
    snippet?: string;
    revision_count?: number;
    view_fields_present?: boolean;
    entry_members?: string[];
    disclosed_entry_ids?: string[];
    authorization_observations?: {
      entry_id: string;
      authorized: boolean;
      disclosed: boolean;
    }[];
    cognition_projection?: { entry_ids: string[] };
    bare_response?: boolean;
    response?: KnowledgeViewEntry | KnowledgeViewEntry[];
    outline_present?: boolean;
    outline_from_catalog?: string;
    handle_count?: number;
    canonical_utf8_byte_length?: number;
    byte_size?: number;
    byte_range?: { start: number; end: number };
    byte_range_present?: boolean;
    digest?: { algorithm: string; value: string };
    layers?: string[];
  };
}

interface VectorCatalog {
  id: string;
  entry_id: string;
  revision: number;
  canonical_utf8: string;
  sections: VectorSection[];
}

const FIXTURE = JSON.parse(
  readFileSync(
    join(
      dirname(fileURLToPath(import.meta.url)),
      "../../../../fixtures/knowledge-ops/assemble-exclusion-vectors.json",
    ),
    "utf8",
  ),
) as {
  subjects: Record<string, VectorSubject>;
  section_catalogs: VectorCatalog[];
  vectors: AssembleVector[];
};

/**
 * Rows whose surface is the M4 knowledge-view delivery. The view suite below
 * executes them; this assemble-orchestrator suite keeps them out of its run so
 * each fixture row has exactly one owning surface.
 */
const VIEW_SURFACE_IDS: readonly string[] = [
  "revision.present.view",
  "revision.absent.view",
  "view.get.l0",
  "view.get.l1",
  "view.get.singleton-l1",
  "view.list.l1",
  "view.sectionless.l1",
  "view.l2.get",
  "view.l2.list",
  "view.l2.assemble",
  "view.invalid.empty",
  "view.invalid.duplicate",
  "view.invalid.unknown",
  "sections.utf8.consistency",
  "sections.utf8.zero-length",
  "sections.rangeless",
  "composition.both-view-request",
];

const CONNECT_SURFACES: readonly string[] = [
  "connect",
  "connect.responder",
  "remote-adapter",
];

const EXECUTABLE = FIXTURE.vectors.filter(
  (vector) => vector.surface === "assemble" && !VIEW_SURFACE_IDS.includes(vector.id),
);

const VIEW_EXPECTED_SURFACES: Readonly<Record<string, string>> = Object.fromEntries(
  VIEW_SURFACE_IDS.map((id) => [
    id,
    id === "view.l2.assemble" || id === "composition.both-view-request"
      ? "assemble"
      : id === "view.list.l1" || id === "view.l2.list"
        ? "knowledge.list"
        : "knowledge.get",
  ]),
);

/** Every fixture row must have exactly one owner by its expected surface. */
function accountingProblems(vectors: readonly AssembleVector[]): string[] {
  const problems: string[] = [];
  const seen = new Set<string>();
  for (const vector of vectors) {
    if (seen.has(vector.id)) {
      problems.push(`${vector.id}: duplicate id`);
    }
    seen.add(vector.id);
    const expectedViewSurface = VIEW_EXPECTED_SURFACES[vector.id];
    if (expectedViewSurface !== undefined) {
      if (vector.surface !== expectedViewSurface) {
        problems.push(
          `${vector.id}: view row has surface ${vector.surface}, expected ${expectedViewSurface}`,
        );
      }
      continue;
    }
    if (vector.surface === "assemble" || CONNECT_SURFACES.includes(vector.surface)) {
      continue;
    }
    problems.push(`${vector.id}: unowned surface ${vector.surface}`);
  }
  for (const id of VIEW_SURFACE_IDS) {
    if (!seen.has(id)) {
      problems.push(`${id}: missing view vector`);
    }
  }
  return problems;
}

const COGNITION_SELECTION: CognitionSelection = {
  view: "current",
  filter: {},
  selection_policy: { policy_id: "pol_vector", policy_version: "v1" },
};

const firstInputPolicy = {
  select: ({ assessments }: { assessments: readonly { record_id: string }[] }) =>
    assessments[0]!.record_id,
};

function seedEntry(vector: AssembleVector, entryId: string): KnowledgeEntry {
  const subject = FIXTURE.subjects[entryId];
  if (subject === undefined) {
    throw new Error(`${vector.id}: unknown subject ${entryId}`);
  }
  // Authorization seeding: a candidate outside authorized_entry_ids is
  // owner-private to a foreign holder, so the scope disclosure predicate
  // refuses it while the request carries no viewpoint.
  const authorized = vector.input.authorized_entry_ids?.includes(entryId) ?? true;
  return {
    schema_version: 1,
    entry_id: subject.entry_id,
    entry_type: subject.entry_type,
    canonical_name: subject.canonical_name,
    status: "confirmed",
    body: subject.body,
    extensions: {},
    ...(subject.revision === undefined ? {} : { revision: subject.revision }),
    ...(authorized
      ? {}
      : { owner: "fixture-foreign-owner", disclosure: "owner-private" }),
  };
}

function withCognitionCarrier(entry: KnowledgeEntry, recordId: string): KnowledgeEntry {
  return {
    ...entry,
    modules: {
      cognition: {
        records: [
          {
            kind: "belief",
            record_id: recordId,
            holder: { kind: "knowledge_entry", namespace: "world_a", id: entry.entry_id },
            target: {
              carrier: { kind: "knowledge_entry", namespace: "world_a", id: "kb_box" },
              target_id: "t_marble",
              kind: "proposition",
              text: "Mira hides the marble",
            },
            assessor: { kind: "principal", namespace: "world_a", id: "assessor_self" },
            assessor_role: "holder_self_report",
            basis: {
              kind: "evidence",
              evidence: [{ kind: "knowledge_entry", namespace: "world_a", id: "kb_box" }],
            },
            assessment_context: { context_id: "ctx_main", fork_id: "fork_alpha" },
            effective_at: "2026-07-23T09:00:00Z",
            assessed_at: "2026-07-23T09:05:00Z",
            view: "current",
            order: 1,
            q: {
              value: 0.9,
              assertion: "belief_attribution",
              method: "direct_report",
              calibration: "uncalibrated",
            },
            extensions: {},
          },
        ],
        world_facts: [],
        extensions: {},
      },
    },
  };
}

function vectorPorts(
  entries: KnowledgeEntry[],
  calls: { listKnowledgeEntries: number; listTimelineEvents: number },
): BaselinePorts {
  const unexpected = (method: string) => () => {
    throw new Error(`assemble vector must not call ${method}`);
  };
  return {
    getKnowledgeEntry: unexpected("getKnowledgeEntry"),
    putKnowledgeEntry: unexpected("putKnowledgeEntry"),
    listKnowledgeEntries: () => {
      calls.listKnowledgeEntries += 1;
      return Promise.resolve(spokeOk(entries));
    },
    getRelation: unexpected("getRelation"),
    putRelation: unexpected("putRelation"),
    listTimelineEvents: () => {
      calls.listTimelineEvents += 1;
      return Promise.resolve(spokeOk([]));
    },
    putFindings: unexpected("putFindings"),
    listRules: unexpected("listRules"),
    getHostCapabilityManifest: unexpected("getHostCapabilityManifest"),
    listPeerHostCapabilityManifests: unexpected("listPeerHostCapabilityManifests"),
  };
}

interface VectorRun {
  result: SpokeResult<AssembleResponse>;
  entries: KnowledgeEntry[];
  scope: Scope;
}

async function runVector(vector: AssembleVector): Promise<VectorRun> {
  const input = vector.input;
  const cognitionIds = input.cognition_projection?.entry_ids ?? [];
  const entries = input.candidate_ids.map((entryId) => {
    const seeded = seedEntry(vector, entryId);
    return cognitionIds.includes(entryId)
      ? withCognitionCarrier(seeded, `rec-${entryId}`)
      : seeded;
  });
  const scope: Scope = {
    scope_id: "fixture-scope",
    ...(input.scope_entry_ids === undefined ? {} : { entry_ids: input.scope_entry_ids }),
    ...(input.cognition_projection === undefined
      ? {}
      : { cognition: COGNITION_SELECTION }),
  };
  const request = {
    scope,
    ...(input.exclude_injected === undefined
      ? {}
      : { exclude_injected: input.exclude_injected }),
    ...(input.max_entries === undefined ? {} : { max_entries: input.max_entries }),
  } as AssembleRequest;
  const capabilities: AssembleCapabilities = {
    excludeInjected: input.capabilities.includes("spoke-assemble-exclusion"),
    knowledgeView: input.capabilities.includes("spoke-knowledge-view"),
  };
  const calls = { listKnowledgeEntries: 0, listTimelineEvents: 0 };
  const result = await orchestrateAssemble(
    vectorPorts(entries, calls),
    request,
    capabilities,
    input.cognition_projection === undefined ? undefined : firstInputPolicy,
  );
  return { result, entries, scope };
}

function expectPacketEntries(
  vector: AssembleVector,
  actual: readonly { entry_id: string; revision?: number }[],
  expected: VectorExpectedEntry[],
): void {
  expect(actual.map((entry) => entry.entry_id), vector.id).toEqual(
    expected.map((entry) => entry.entry_id),
  );
  for (const [index, expectedEntry] of expected.entries()) {
    const actualEntry = actual[index]!;
    if (Object.hasOwn(expectedEntry, "revision")) {
      expect(actualEntry.revision, `${vector.id}#${expectedEntry.entry_id}`).toBe(
        expectedEntry.revision,
      );
    } else {
      expect(
        Object.hasOwn(actualEntry, "revision"),
        `${vector.id}#${expectedEntry.entry_id} must not carry revision`,
      ).toBe(false);
    }
  }
}

describe("assemble-exclusion shared vectors (TypeScript parity)", () => {
  it("accounts for every fixture vector exactly once by expected surface", () => {
    expect(new Set(FIXTURE.vectors.map((vector) => vector.id)).size).toBe(
      FIXTURE.vectors.length,
    );
    expect(VIEW_SURFACE_IDS).toHaveLength(17);
    expect(accountingProblems(FIXTURE.vectors)).toEqual([]);

    const reassigned = FIXTURE.vectors.map((vector) =>
      vector.id === "view.get.l0" ? { ...vector, surface: "connect" } : vector,
    );
    expect(accountingProblems(reassigned)).not.toEqual([]);

    const duplicated = [...FIXTURE.vectors, FIXTURE.vectors[0]!];
    expect(accountingProblems(duplicated)).not.toEqual([]);

    const missing = FIXTURE.vectors.filter((vector) => vector.id !== "view.get.l1");
    expect(accountingProblems(missing)).not.toEqual([]);
  });

  for (const vector of EXECUTABLE) {
    it(vector.id, async () => {
      const { result, entries, scope } = await runVector(vector);
      const expected = vector.expected;

      if (!expected.success) {
        expect(result.ok, vector.id).toBe(false);
        if (result.ok) return;
        expect(result.code, vector.id).toBe(expected.error?.code);
        if (expected.error?.details !== undefined) {
          expect(result.details, vector.id).toEqual(expected.error.details);
        }
        return;
      }

      expect(result.ok, vector.id).toBe(true);
      if (!result.ok) return;
      const packet = result.value.packet;

      if (expected.entries !== undefined) {
        expectPacketEntries(vector, packet.entries, expected.entries);
      }
      if (expected.snippet !== undefined) {
        expect(packet.entries[0]?.snippet, vector.id).toBe(expected.snippet);
      }
      if (expected.revision_count !== undefined) {
        expect(
          packet.entries.filter((entry) => Object.hasOwn(entry, "revision")).length,
          vector.id,
        ).toBe(expected.revision_count);
      }
      if (expected.view_fields_present === false) {
        for (const entry of packet.entries) {
          for (const member of ["summary", "layers", "outline"]) {
            expect(
              Object.hasOwn(entry, member),
              `${vector.id}: baseline entry must not carry ${member}`,
            ).toBe(false);
          }
        }
      }
      if (expected.entry_members !== undefined) {
        expect(
          Object.keys(packet.entries[0]!).sort(),
          vector.id,
        ).toEqual([...expected.entry_members].sort());
      }
      if (expected.disclosed_entry_ids !== undefined) {
        expect(
          packet.entries.map((entry) => entry.entry_id),
          vector.id,
        ).toEqual(expected.disclosed_entry_ids);
      }
      if (expected.authorization_observations !== undefined) {
        // Predicate assertion: observations cover every in-scope candidate
        // before exclusion, computed through the implementation's own
        // authorization predicate. The behavioral control below proves the
        // same filtering end to end.
        const disclosed = new Set(packet.entries.map((entry) => entry.entry_id));
        const inScope = new Set(vector.input.scope_entry_ids ?? []);
        const observations = entries
          .filter((entry) => inScope.has(entry.entry_id))
          .map((entry) => ({
            entry_id: entry.entry_id,
            authorized: knowledgeEntryPassesScopeAuthorization(entry, scope),
            disclosed: disclosed.has(entry.entry_id),
          }));
        expect(observations, vector.id).toEqual(expected.authorization_observations);
      }
      if (expected.cognition_projection !== undefined) {
        const selected = packet.cognition?.items.map(
          (item) => item.selection?.selected_record_id,
        );
        expect(selected, vector.id).toEqual(
          expected.cognition_projection.entry_ids.map((entryId) => `rec-${entryId}`),
        );
      }
    });
  }

  it("ordering.cognition-with-exclusion: cognition is invariant under exclusion", async () => {
    const baselineVector = EXECUTABLE.find(
      (vector) => vector.id === "ordering.cognition-baseline",
    );
    const excludedVector = EXECUTABLE.find(
      (vector) => vector.id === "ordering.cognition-with-exclusion",
    );
    expect(baselineVector).toBeDefined();
    expect(excludedVector).toBeDefined();
    if (baselineVector === undefined || excludedVector === undefined) return;
    const baseline = await runVector(baselineVector);
    const excluded = await runVector(excludedVector);
    expect(baseline.result.ok, baselineVector.id).toBe(true);
    expect(excluded.result.ok, excludedVector.id).toBe(true);
    if (!baseline.result.ok || !excluded.result.ok) return;
    expect(excluded.result.value.packet.cognition).toEqual(
      baseline.result.value.packet.cognition,
    );
  });

  it("authorization control: an unauthorized candidate with cognition is neither served nor projected", async () => {
    // Behavioral control for the exclusion.unauthorized-noop /
    // ordering.authorization-before-exclusion seeding: the same private
    // candidate carries a cognition record and no exact pair names it, so
    // its absence from the packet and from the projection is observable
    // authorization behavior, not a predicate re-read. The frozen vector
    // expectations stay untouched.
    const control: AssembleVector = {
      id: "control.authorization-observability",
      group: "ordering",
      surface: "assemble",
      input: {
        capabilities: ["spoke-assemble-exclusion"],
        candidate_ids: ["entry-a", "entry-private"],
        authorized_entry_ids: ["entry-a"],
        scope_entry_ids: ["entry-a", "entry-private"],
        cognition_projection: { entry_ids: ["entry-a", "entry-private"] },
      },
      expected: { success: true },
    };
    const { result } = await runVector(control);
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const packet = result.value.packet;
    expect(packet.entries.map((entry) => entry.entry_id)).toEqual(["entry-a"]);
    expect(
      packet.cognition?.items.map((item) => item.selection?.selected_record_id),
    ).toEqual(["rec-entry-a"]);
  });
});

// ── M4 knowledge-view vectors (TypeScript parity) ────────────────────────────
// The view surfaces (`knowledge.get` / `knowledge.list` plus the two
// assemble-surface view rows) run through the same fixture. Vector error codes
// are wire-lowercase for the M4 refusal; SpokeRejectCode values are uppercase,
// so the comparison is case-insensitive and the details stay exact.

const VIEW_VECTORS = FIXTURE.vectors.filter((vector) =>
  VIEW_SURFACE_IDS.includes(vector.id),
);

function fixtureCatalog(catalogId: string): VectorCatalog {
  const catalog = FIXTURE.section_catalogs.find((row) => row.id === catalogId);
  if (catalog === undefined) {
    throw new Error(`unknown section catalog ${catalogId}`);
  }
  return catalog;
}

function viewSections(catalog: VectorCatalog): KnowledgeViewSection[] {
  return catalog.sections.map((section) => ({
    section_id: section.section_id,
    label: section.label,
    text: section.text,
    ...(section.byte_range === undefined ? {} : { byte_range: section.byte_range }),
    ...(section.digest === undefined
      ? {}
      : { digest: section.digest as KnowledgeViewSection["digest"] }),
  }));
}

function sectionCatalog(catalog: VectorCatalog): KnowledgeViewSectionCatalog {
  return {
    entry_id: catalog.entry_id,
    revision: catalog.revision,
    sections: viewSections(catalog),
  };
}

function viewCatalogFor(vector: AssembleVector, entryId: string): KnowledgeViewSectionCatalog {
  const catalogId = vector.expected.outline_from_catalog ?? vector.input.catalog_id;
  if (catalogId !== undefined) {
    return sectionCatalog(fixtureCatalog(catalogId));
  }
  const revision = FIXTURE.subjects[entryId]?.revision;
  // A capability-gated candidate without a revision rejects before the
  // catalog identity is compared, so this placeholder is never read.
  return { entry_id: entryId, revision: revision ?? 0, sections: [] };
}

function expectViewReject(
  vector: AssembleVector,
  result: { ok: boolean; code?: string; details?: unknown },
): void {
  expect(result.ok, vector.id).toBe(false);
  if (result.ok) return;
  const expected = vector.expected.error;
  if (expected === undefined) return;
  // Vector codes are wire-lowercase for the M4 refusal; reject codes are uppercase.
  expect(result.code?.toUpperCase(), vector.id).toBe(expected.code.toUpperCase());
  if (expected.details !== undefined) {
    expect(result.details, vector.id).toEqual(expected.details);
  } else {
    expect(
      (result.details as Record<string, unknown> | undefined)?.reason,
      vector.id,
    ).toBeUndefined();
  }
}

function requestLayers(vector: AssembleVector): KnowledgeViewLayer[] {
  if (vector.input.request?.layers !== undefined) {
    return vector.input.request.layers as KnowledgeViewLayer[];
  }
  // Section-only vectors name a catalog and observe its handles: L1 includes L0.
  return vector.input.catalog_id === undefined ? [] : ["l0", "l1"];
}

function projectVectorEntry(
  vector: AssembleVector,
  entryId: string,
  request: { layers: ["l0"] | ["l0", "l1"] },
): ReturnType<typeof projectKnowledgeViewEntry> {
  return projectKnowledgeViewEntry(
    seedEntry(vector, entryId),
    request,
    viewCatalogFor(vector, entryId),
  );
}

describe("knowledge-view shared vectors (TypeScript parity)", () => {
  it("executes every M4 view-surface vector", () => {
    expect(VIEW_VECTORS.map((vector) => vector.id)).toEqual(VIEW_SURFACE_IDS);
  });

  for (const vector of VIEW_VECTORS) {
    it(vector.id, async () => {
      if (vector.id === "view.l2.assemble") {
        let providerCalls = 0;
        const calls = { listKnowledgeEntries: 0, listTimelineEvents: 0 };
        const ports = {
          ...vectorPorts([], calls),
          asKnowledgeView: () => ({
            getKnowledgeViewSectionCatalog: async () => {
              providerCalls += 1;
              return spokeOk({ entry_id: "entry-a", revision: 4, sections: [] });
            },
          }),
        };
        const result = await orchestrateAssemble(
          ports,
          {
            scope: { scope_id: "fixture-scope" },
            knowledge_view: {
              layers: (vector.input.request?.knowledge_view?.layers ?? []) as KnowledgeViewLayer[],
            },
          } as AssembleRequest,
          { excludeInjected: false, knowledgeView: true },
        );
        expectViewReject(vector, result);
        expect(calls.listKnowledgeEntries, vector.id).toBe(0);
        expect(calls.listTimelineEvents, vector.id).toBe(0);
        expect(providerCalls, vector.id).toBe(0);
        return;
      }

      if (vector.id === "composition.both-view-request") {
        const view = validateKnowledgeViewRequest({
          layers: (vector.input.view_layers ?? []) as KnowledgeViewLayer[],
        } as KnowledgeViewRequest);
        expect(view.ok, vector.id).toBe(true);
        if (!view.ok) return;
        const entry = seedEntry(vector, "entry-a");
        const catalogs = new Map([
          [
            entry.entry_id,
            new Map<number, KnowledgeViewSectionCatalog>([
              [entry.revision!, { entry_id: entry.entry_id, revision: entry.revision!, sections: [] }],
            ]),
          ],
        ]);
        const built = buildAssemblePacket({
          packetId: "vector",
          knowledgeEntries: [entry],
          knowledgeView: view.value,
          sectionCatalogs: catalogs,
          capabilities: { excludeInjected: true, knowledgeView: true },
        });
        expect(built.ok, vector.id).toBe(true);
        if (!built.ok) return;
        const packetEntry = built.value.entries[0]!;
        const expected = vector.expected;
        expect(packetEntry.snippet, vector.id).toBe(expected.snippet);
        expect(packetEntry.revision, vector.id).toBe(entry.revision);
        expect(packetEntry.layers, vector.id).toEqual(expected.layers);
        expect(
          built.value.entries.filter((row) => "revision" in row).length,
          vector.id,
        ).toBe(expected.revision_count);
        expect(Object.keys(packetEntry).sort(), vector.id).toEqual(
          [...(expected.entry_members ?? [])].sort(),
        );
        return;
      }

      const validated = validateKnowledgeViewRequest({
        layers: requestLayers(vector),
      } as KnowledgeViewRequest);

      if (!vector.expected.success) {
        if (validated.ok) {
          const projected = projectVectorEntry(
            vector,
            vector.input.candidate_ids![0]!,
            validated.value,
          );
          expectViewReject(vector, projected);
        } else {
          expectViewReject(vector, validated);
        }
        return;
      }

      expect(validated.ok, vector.id).toBe(true);
      if (!validated.ok) return;

      if (vector.input.catalog_id !== undefined) {
        const catalog = fixtureCatalog(vector.input.catalog_id);
        const catalogWire = sectionCatalog(catalog);
        const projected = projectKnowledgeViewEntry(
          seedEntry(vector, catalog.entry_id),
          validated.value,
          catalogWire,
        );
        expect(projected.ok, vector.id).toBe(true);
        if (!projected.ok) return;
        const handles = projected.value.outline ?? [];
        const expectedHandles: NonNullable<KnowledgeViewEntry["outline"]> =
          catalog.sections.map((section) => ({
          entry_id: catalog.entry_id,
          revision: catalog.revision,
          section_id: section.section_id,
          label: section.label,
          byte_size: section.byte_size,
          ...(section.byte_range === undefined ? {} : { byte_range: section.byte_range }),
          ...(section.digest === undefined
            ? {}
            : { digest: section.digest as KnowledgeViewSection["digest"] }),
        }));
        // Exact ordered equality pins section_id, parent entry/revision,
        // label, byte_size, range and digest for every handle.
        expect(handles, vector.id).toEqual(expectedHandles);
        if (vector.expected.handle_count !== undefined) {
          expect(handles.length, vector.id).toBe(vector.expected.handle_count);
        }
        if (vector.expected.canonical_utf8_byte_length !== undefined) {
          expect(Buffer.byteLength(catalog.canonical_utf8, "utf8"), vector.id).toBe(
            vector.expected.canonical_utf8_byte_length,
          );
        }
        if (vector.input.section_id !== undefined) {
          const expectedSection = catalog.sections.find(
            (section) => section.section_id === vector.input.section_id,
          )!;
          const handle = handles.find(
            (row) => row.section_id === vector.input.section_id,
          )!;
          expect(handle.byte_size, vector.id).toBe(vector.expected.byte_size);
          expect(handle.byte_size, vector.id).toBe(expectedSection.byte_size);
          if (vector.expected.byte_range_present === false) {
            expect("byte_range" in handle, vector.id).toBe(false);
          } else {
            expect(handle.byte_range, vector.id).toEqual(vector.expected.byte_range);
          }
          expect(handle.digest, vector.id).toEqual(vector.expected.digest);
        }
        return;
      }

      const candidateIds = vector.input.candidate_ids ?? [];
      const projected = candidateIds.map((entryId) =>
        projectVectorEntry(vector, entryId, validated.value),
      );
      for (const result of projected) {
        expect(result.ok, vector.id).toBe(true);
      }

      if (vector.surface === "knowledge.list") {
        expect(
          projected.map((result) => (result.ok ? result.value : undefined)),
          vector.id,
        ).toEqual(vector.expected.response);
        return;
      }

      const view = projected[0];
      if (!view?.ok) return;
      const expected = vector.expected.response as KnowledgeViewEntry;
      let expectedView: KnowledgeViewEntry = { ...expected };
      if (vector.expected.outline_present === false) {
        expect("outline" in view.value, vector.id).toBe(false);
      } else if (vector.expected.outline_from_catalog !== undefined) {
        const catalog = fixtureCatalog(vector.expected.outline_from_catalog);
        expectedView = {
          ...expected,
          outline: catalog.sections.map((section) => ({
            entry_id: catalog.entry_id,
            revision: catalog.revision,
            section_id: section.section_id,
            label: section.label,
            byte_size: section.byte_size,
            ...(section.byte_range === undefined ? {} : { byte_range: section.byte_range }),
            ...(section.digest === undefined
              ? {}
              : { digest: section.digest as KnowledgeViewSection["digest"] }),
          })),
        };
        for (const handle of view.value.outline ?? []) {
          expect(handle.entry_id, vector.id).toBe(catalog.entry_id);
          expect(handle.revision, vector.id).toBe(catalog.revision);
        }
      }
      // Exact deep equality rejects extra members such as body/status and
      // pins the explicit `outline: []` case.
      expect(view.value, vector.id).toEqual(expectedView);
    });
  }
});
