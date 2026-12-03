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
  orchestrateAssemble,
  spokeOk,
  type AssembleCapabilities,
  type BaselinePorts,
  type SpokeResult,
} from "../index.js";
import type { AssembleResponse } from "@42ch/spoke-schemas";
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

interface AssembleVector {
  id: string;
  group: string;
  surface: string;
  input: {
    capabilities: string[];
    candidate_ids: string[];
    authorized_entry_ids?: string[];
    scope_entry_ids?: string[];
    exclude_injected?: { entry_id: string; revision: number }[];
    max_entries?: number;
    cognition_projection?: { entry_ids: string[] };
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
  };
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
  vectors: AssembleVector[];
};

/**
 * Frozen rows whose surface is the M4 knowledge-view delivery
 * (`knowledge.get` / `knowledge.list`, plus the two assemble-surface view
 * rows). No M3 implementation serves them; the fixture README validator pins
 * their structure until the view plan lands.
 */
const M4_FROZEN_IDS: readonly string[] = [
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
  (vector) => vector.surface === "assemble" && !M4_FROZEN_IDS.includes(vector.id),
);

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
  it("accounts for every fixture vector exactly once", () => {
    const executableIds = new Set(EXECUTABLE.map((vector) => vector.id));
    const accounted = FIXTURE.vectors.filter(
      (vector) =>
        executableIds.has(vector.id) ||
        M4_FROZEN_IDS.includes(vector.id) ||
        CONNECT_SURFACES.includes(vector.surface),
    );
    expect(accounted).toHaveLength(FIXTURE.vectors.length);
    expect(EXECUTABLE.length + M4_FROZEN_IDS.length).toBeLessThanOrEqual(
      FIXTURE.vectors.length,
    );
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
