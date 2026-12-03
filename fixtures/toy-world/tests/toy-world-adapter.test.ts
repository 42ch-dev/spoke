import { readFileSync } from "node:fs";
import { join } from "node:path";

import type {
  AssembleRequest,
  CheckRequest,
  ComputeRequest,
  ComputeResponse,
  Finding,
  HostCapabilityManifest,
  KnowledgeEntry,
  ProjectRequest,
  ProjectResponse,
  PromoteRequest,
  RelateRequest,
  Relation,
  Rule,
  TimelineEvent,
  UpsertRequest,
} from "@42ch/spoke-schemas";
import {
  SpokeRejectCode,
  orchestrateAssemble,
  orchestrateCheck,
  orchestrateCompute,
  orchestrateProject,
  orchestratePromote,
  orchestrateRelate,
  orchestrateUpsert,
  spokeOk,
  type CheckRunInput,
  type ComputablePorts,
  type FullAdapter,
} from "@42ch/spoke-operations";
import { describe, expect, it } from "vitest";

import {
  ToyWorldAdapter,
  asBaselineOnly,
} from "../src/adapter/index.js";
import { normalizePeerManifests } from "../src/adapter/toy-world-adapter.js";
import { FIXTURES_ROOT } from "./schema-validator.js";

function loadFixture<T>(filename: string): T {
  const raw = readFileSync(join(FIXTURES_ROOT, filename), "utf8");
  return JSON.parse(raw) as T;
}

function makeManifest(
  overrides: Partial<HostCapabilityManifest> &
    Pick<HostCapabilityManifest, "host_id">,
): HostCapabilityManifest {
  return {
    schema_version: 1,
    roles: ["checker"],
    capabilities: ["spoke-baseline"],
    namespaces: ["peer_demo"],
    extensions: {},
    ...overrides,
  };
}

function provisionalMira(overrides: Partial<KnowledgeEntry> = {}): KnowledgeEntry {
  const mira = loadFixture<KnowledgeEntry>("kb_tw_mira.json");
  return {
    ...mira,
    status: "provisional",
    revision: 0,
    ...overrides,
  };
}

describe("ToyWorldAdapter baseline orchestration", () => {
  it("orchestrateUpsert creates a KnowledgeEntry through OCC put", async () => {
    const adapter = new ToyWorldAdapter();
    const candidate: KnowledgeEntry = {
      schema_version: 1,
      entry_id: "kb_tw_new_cartographer",
      entry_type: "character",
      canonical_name: "New Cartographer",
      status: "provisional",
      body: { summary: "Fresh provisional entry" },
      extensions: {},
    };
    const request: UpsertRequest = { knowledge_entries: [candidate] };

    const result = await orchestrateUpsert(adapter, request);

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.knowledge_entries).toEqual([candidate]);
    expect(adapter.store.entries.get("kb_tw_new_cartographer")).toEqual(
      candidate,
    );
  });

  it("orchestratePromote persists a confirmed KnowledgeEntry", async () => {
    const candidate = provisionalMira({
      entry_id: "kb_tw_promote",
      canonical_name: "Promote Candidate",
    });
    const adapter = new ToyWorldAdapter();
    const request: PromoteRequest = { candidate };

    const result = await orchestratePromote(adapter, request);

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.knowledge_entry.status).toBe("confirmed");
    expect(result.value.knowledge_entry.revision).toBe(1);
    expect(adapter.store.entries.get("kb_tw_promote")?.status).toBe(
      "confirmed",
    );
  });

  it("orchestrateRelate persists a Relation", async () => {
    const adapter = new ToyWorldAdapter();
    const relation = loadFixture<Relation>("rel_tw_mira_harbor.json");
    // Create path: revision must be absent/0; the adapter seeds revision 1.
    const { revision: _stripForCreate, ...createCandidate } = relation;
    const request: RelateRequest = {
      relation: {
        ...createCandidate,
        relation_id: "rel_tw_adapter_demo",
      },
    };

    const result = await orchestrateRelate(adapter, request);

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.relation.relation_id).toBe("rel_tw_adapter_demo");
    expect(result.value.relation.revision).toBe(1);
    expect(adapter.store.relations.get("rel_tw_adapter_demo")?.revision).toBe(
      1,
    );
  });

  it("orchestrateCheck runs a trivial checker and puts findings", async () => {
    const mira = loadFixture<KnowledgeEntry>("kb_tw_mira.json");
    const harbor = loadFixture<KnowledgeEntry>("kb_tw_harbor.json");
    const rule = loadFixture<Rule>("rule_tw_consistency.json");
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const request: CheckRequest = {
      scope: {
        scope_id: "toy-scope-001",
        entry_ids: ["kb_tw_mira", "kb_tw_harbor"],
      },
      rule_refs: ["rule_tw_consistency"],
    };
    const finding = loadFixture<Finding>("fnd_tw_open.json");

    const result = await orchestrateCheck(
      adapter,
      request,
      (input: CheckRunInput) => {
        expect(input.entries.map((e) => e.entry_id).sort()).toEqual([
          "kb_tw_harbor",
          "kb_tw_mira",
        ]);
        expect(input.rules).toEqual([rule]);
        expect(input.entries).toEqual(
          expect.arrayContaining([mira, harbor]),
        );
        return spokeOk([
          {
            ...finding,
            finding_id: "fnd_tw_adapter_check",
          },
        ]);
      },
    );

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.findings).toHaveLength(1);
    expect(result.value.findings[0]?.finding_id).toBe("fnd_tw_adapter_check");
    expect(
      adapter.store.findings.some((f) => f.finding_id === "fnd_tw_adapter_check"),
    ).toBe(true);
  });

  it("orchestrateAssemble builds a packet from scoped KnowledgeEntries", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const request: AssembleRequest = {
      scope: {
        scope_id: "toy-scope-001",
        entry_ids: ["kb_tw_mira", "kb_tw_harbor"],
      },
    };

    const result = await orchestrateAssemble(adapter, request, {
      excludeInjected: false,
      knowledgeView: false,
    });

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.packet.packet_id).toBe("assemble:toy-scope-001");
    expect(result.value.packet.entries).toHaveLength(2);
    expect(result.value.packet.entries.map((e) => e.entry_id).sort()).toEqual([
      "kb_tw_harbor",
      "kb_tw_mira",
    ]);
  });

  it("orchestrateAssemble composes the adapter knowledge view", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const request: AssembleRequest = {
      scope: {
        scope_id: "toy-scope-001",
        entry_ids: ["kb_tw_mira", "kb_tw_harbor"],
      },
      knowledge_view: { layers: ["l0", "l1"] },
    };

    const result = await orchestrateAssemble(adapter, request, {
      excludeInjected: false,
      knowledgeView: true,
    });

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    const mira = result.value.packet.entries.find(
      (entry) => entry.entry_id === "kb_tw_mira",
    );
    expect(mira?.revision).toBe(1);
    expect(mira?.summary).toBe(
      "Reluctant cartographer who charts coastal towns.",
    );
    expect(mira?.layers).toEqual(["l0", "l1"]);
    expect(mira?.outline).toHaveLength(1);
    expect(mira?.outline?.[0]?.section_id).toBe("summary");
  });

  it("asKnowledgeView refuses a revision that is not the current entry revision", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const view = adapter.asKnowledgeView();
    const result = await view.getKnowledgeViewSectionCatalog("kb_tw_mira", 99);

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.NOT_FOUND);
    }
  });

  it("keeps a blank summary verbatim while publishing an empty L1 outline", async () => {
    const adapter = new ToyWorldAdapter({
      entries: [
        provisionalMira({
          entry_id: "kb_tw_blank",
          revision: 1,
          body: { summary: "" },
        }),
      ],
    });
    const request: AssembleRequest = {
      scope: { scope_id: "toy-scope-blank", entry_ids: ["kb_tw_blank"] },
      knowledge_view: { layers: ["l0", "l1"] },
    };

    const result = await orchestrateAssemble(adapter, request, {
      excludeInjected: false,
      knowledgeView: true,
    });

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    const entry = result.value.packet.entries[0];
    expect(entry).toMatchObject({
      entry_id: "kb_tw_blank",
      revision: 1,
      summary: "",
      layers: ["l0", "l1"],
      outline: [],
    });
    expect(entry).not.toHaveProperty("snippet");
  });

  it.each([
    ["\uFEFF", 3],
    ["\u0085", 2],
  ])(
    "treats a non-empty Unicode summary (%j) as a summary section",
    async (summary, byteSize) => {
      const adapter = new ToyWorldAdapter({
        entries: [
          provisionalMira({
            entry_id: "kb_tw_unicode",
            revision: 1,
            body: { summary },
          }),
        ],
      });
      const request: AssembleRequest = {
        scope: { scope_id: "toy-scope-unicode", entry_ids: ["kb_tw_unicode"] },
        knowledge_view: { layers: ["l0", "l1"] },
      };

      const result = await orchestrateAssemble(adapter, request, {
        excludeInjected: false,
        knowledgeView: true,
      });

      expect(result.ok).toBe(true);
      if (!result.ok) {
        return;
      }
      const entry = result.value.packet.entries[0];
      expect(entry?.summary).toBe(summary);
      expect(entry?.outline).toEqual([
        {
          entry_id: "kb_tw_unicode",
          revision: 1,
          section_id: "summary",
          label: "Summary",
          byte_size: byteSize,
        },
      ]);
    },
  );

  it("putKnowledgeEntry rejects OCC mismatch (STORED_REVISION_STALE)", async () => {
    const stored = provisionalMira({
      entry_id: "kb_tw_occ",
      revision: 2,
    });
    const adapter = new ToyWorldAdapter({ entries: [stored] });
    const updated: KnowledgeEntry = {
      ...stored,
      canonical_name: "Stale write",
      revision: 3,
    };

    const result = await adapter.putKnowledgeEntry(updated, 1);

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.STORED_REVISION_STALE);
    }
  });

  it("putRelation rejects create when relation already exists (RELATION_ALREADY_EXISTS)", async () => {
    const existing = loadFixture<Relation>("rel_tw_mira_harbor.json");
    const adapter = new ToyWorldAdapter({ relations: [existing] });

    // Create path: expectedBaseRevision null, but the id already exists in the
    // store — the adapter's CAS rejects with RELATION_ALREADY_EXISTS.
    const result = await adapter.putRelation(existing, null);

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.RELATION_ALREADY_EXISTS);
    }
  });

  it("returns CAPABILITY_PORT_MISSING for baseline-only adapter at dynamic boundary", async () => {
    const full = new ToyWorldAdapter();
    const baseline = asBaselineOnly(full);
    const ports = baseline as unknown as ComputablePorts;
    const request: ProjectRequest = loadFixture<ProjectRequest>(
      "op_tw_project_request.json",
    );

    const result = await orchestrateProject(ports, request);

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.CAPABILITY_PORT_MISSING);
    }
  });
});

describe("normalizePeerManifests (ToyWorldAdapter integrator path)", () => {
  it("accepts an empty peer list", () => {
    const primary = loadFixture<HostCapabilityManifest>("host_tw_primary.json");

    const result = normalizePeerManifests(primary.host_id, []);

    expect(result).toEqual([]);
  });

  it("excludes self, dedupes by host_id last-wins, and sorts ascending by host_id", () => {
    const primary = loadFixture<HostCapabilityManifest>("host_tw_primary.json");
    const peer = loadFixture<HostCapabilityManifest>("host_tw_peer.json");
    const peerZulu = makeManifest({
      host_id: "host_tw_zulu",
      namespaces: ["zulu-ns"],
    });
    const peerAlphaDupe = makeManifest({
      host_id: "host_tw_alpha",
      namespaces: ["alpha-ns-dup"],
      roles: ["checker"],
    });
    const peerAlpha = makeManifest({
      host_id: "host_tw_alpha",
      namespaces: ["alpha-ns"],
      roles: ["assembler"],
    });

    const result = normalizePeerManifests(primary.host_id, [
      peerZulu,
      primary,
      peer,
      peerAlphaDupe,
      peerAlpha,
    ]);

    expect(result.map((manifest) => manifest.host_id)).toEqual([
      "host_tw_alpha",
      "host_tw_peer",
      "host_tw_zulu",
    ]);
    expect(result[0]).toEqual(peerAlpha);
    expect(result[1]).toEqual(peer);
    expect(result[2]).toEqual(peerZulu);
  });
});

describe("ToyWorldAdapter HostManifestPort", () => {
  it("returns the primary host manifest from getHostCapabilityManifest", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const primary = loadFixture<HostCapabilityManifest>("host_tw_primary.json");

    const result = await adapter.getHostCapabilityManifest();

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value).toEqual(primary);
    expect(result.value.host_id).toBe("host_tw_primary");
    expect(result.value.roles).toContain("assembler");
    expect(result.value.roles).toContain("data-store");
  });

  it("lists peer manifests excluding self with ascending host_id sort", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const primary = loadFixture<HostCapabilityManifest>("host_tw_primary.json");
    const peer = loadFixture<HostCapabilityManifest>("host_tw_peer.json");

    const result = await adapter.listPeerHostCapabilityManifests();

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value).toEqual([peer]);
    expect(result.value.map((manifest) => manifest.host_id)).toEqual([
      "host_tw_peer",
    ]);
    expect(result.value[0]?.host_id).not.toBe(primary.host_id);

    const primaryNamespaces = new Set(primary.namespaces);
    const peerNamespaces = new Set(peer.namespaces);
    const overlap = [...primaryNamespaces].filter((ns) =>
      peerNamespaces.has(ns),
    );
    expect(overlap).toEqual([]);
  });

  it("returns defensive copies that callers cannot mutate", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const primary = loadFixture<HostCapabilityManifest>("host_tw_primary.json");

    const selfResult = await adapter.getHostCapabilityManifest();
    expect(selfResult.ok).toBe(true);
    if (!selfResult.ok) {
      return;
    }
    selfResult.value.host_id = "mutated-self";

    const selfAgain = await adapter.getHostCapabilityManifest();
    expect(selfAgain.ok).toBe(true);
    if (!selfAgain.ok) {
      return;
    }
    expect(selfAgain.value).toEqual(primary);
    expect(selfAgain.value.host_id).toBe("host_tw_primary");

    const peersResult = await adapter.listPeerHostCapabilityManifests();
    expect(peersResult.ok).toBe(true);
    if (!peersResult.ok) {
      return;
    }
    expect(peersResult.value.length).toBeGreaterThan(0);
    peersResult.value[0]!.host_id = "mutated-peer";

    const peersAgain = await adapter.listPeerHostCapabilityManifests();
    expect(peersAgain.ok).toBe(true);
    if (!peersAgain.ok) {
      return;
    }
    expect(peersAgain.value[0]!.host_id).toBe("host_tw_peer");
  });
});

describe("ToyWorldAdapter FullAdapter optional ports", () => {
  it("satisfies FullAdapter and orchestrateProject returns fixture-shaped success", async () => {
    const adapter: FullAdapter = ToyWorldAdapter.withCommittedFixtures();
    const request = loadFixture<ProjectRequest>("op_tw_project_request.json");
    const fixtureResponse = loadFixture<ProjectResponse>(
      "op_tw_project_response.json",
    );

    const result = await orchestrateProject(adapter, request);

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value).toEqual({
      session_id: request.session_id,
      entry_id: request.entry_id,
      computable: fixtureResponse.computable,
    });
  });

  it("orchestrateCompute settle returns wire-valid success from settle response fixture", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const request = loadFixture<ComputeRequest>(
      "op_tw_compute_settle_request.json",
    );
    const fixtureResponse = loadFixture<ComputeResponse>(
      "op_tw_compute_settle_response.json",
    );

    const result = await orchestrateCompute(adapter, request);

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.session_id).toBe(request.session_id);
    expect(result.value.entry_id).toBe(request.entry_id);
    expect(result.value.computable).toEqual(request.computable);
    expect(result.value.state).toEqual(fixtureResponse.state);
  });

  it("listForkTimelineEvents returns seeded events for fork_tw_storm_branch", async () => {
    const adapter = ToyWorldAdapter.withCommittedFixtures();
    const storm = loadFixture<TimelineEvent>("evt_tw_harbor_storm_delay.json");

    const result = await adapter.listForkTimelineEvents({
      scope_id: "toy-scope-001",
      fork_id: "fork_tw_storm_branch",
    });

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value).toEqual([storm]);
  });
});
