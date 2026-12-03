import type { CognitionSelection, KnowledgeEntry } from "@42ch/spoke-schemas";
import { describe, expect, it } from "vitest";

import {
  validateKnowledgeViewRequest,
  type KnowledgeViewSection,
  type KnowledgeViewSectionCatalog,
} from "../knowledge-view.js";
import { SpokeRejectCode } from "../result.js";
import {
  buildAssemblePacket,
  knowledgeEntryToAssembleEntry,
  type AssembleCapabilities,
} from "./builder.js";

// Vectors: fixtures/knowledge-ops/assemble-exclusion-vectors.json; contract:
// .mstar/iterations/knowledge-ops-m3-20261203/specs/assemble-exclusion-contract.md
const BASELINE_CAPABILITIES: AssembleCapabilities = {
  excludeInjected: false,
  knowledgeView: false,
};
const EXCLUSION_CAPABILITIES: AssembleCapabilities = {
  excludeInjected: true,
  knowledgeView: false,
};
const VIEW_CAPABILITIES: AssembleCapabilities = {
  excludeInjected: false,
  knowledgeView: true,
};
const BOTH_CAPABILITIES: AssembleCapabilities = {
  excludeInjected: true,
  knowledgeView: true,
};

function makeKnowledgeEntry(overrides: Partial<KnowledgeEntry> = {}): KnowledgeEntry {
  return {
    schema_version: 1,
    entry_id: "kb_1",
    entry_type: "character",
    canonical_name: "Mira Vale",
    status: "confirmed",
    body: {},
    extensions: {},
    ...overrides,
  };
}

describe("knowledgeEntryToAssembleEntry", () => {
  it("maps core fields", () => {
    const entry = knowledgeEntryToAssembleEntry(
      makeKnowledgeEntry({ body: { summary: "  Hero  " } }),
    );

    expect(entry).toEqual({
      entry_id: "kb_1",
      entry_type: "character",
      canonical_name: "Mira Vale",
      snippet: "Hero",
    });
  });

  it("omits snippet for non-string body.summary", () => {
    const entry = knowledgeEntryToAssembleEntry(
      makeKnowledgeEntry({ body: { summary: 42 } }),
    );

    expect(entry).not.toHaveProperty("snippet");
  });

  it("omits snippet for whitespace-only summary", () => {
    const entry = knowledgeEntryToAssembleEntry(
      makeKnowledgeEntry({ body: { summary: "   " } }),
    );

    expect(entry).not.toHaveProperty("snippet");
  });
});

describe("buildAssemblePacket", () => {
  it("builds packet with empty knowledge entry list", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_1",
      knowledgeEntries: [],
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value).toEqual({
        schema_version: 1,
        packet_id: "pkt_1",
        entries: [],
        extensions: {},
      });
    }
  });

  it("truncates entries in input order with maxEntries", () => {
    const knowledgeEntries = [
      makeKnowledgeEntry({ entry_id: "kb_a", canonical_name: "A" }),
      makeKnowledgeEntry({ entry_id: "kb_b", canonical_name: "B" }),
      makeKnowledgeEntry({ entry_id: "kb_c", canonical_name: "C" }),
    ];

    const result = buildAssemblePacket({
      packetId: "pkt_2",
      knowledgeEntries,
      maxEntries: 2,
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual([
        "kb_a",
        "kb_b",
      ]);
    }
  });

  it("passes extensions through", () => {
    const extensions = { nexus: { profile: "chat" } };
    const result = buildAssemblePacket({
      packetId: "pkt_3",
      knowledgeEntries: [],
      extensions,
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.extensions).toEqual(extensions);
    }
  });

  it("rejects empty packetId", () => {
    const result = buildAssemblePacket({
      packetId: "  ",
      knowledgeEntries: [],
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
    }
  });

  it("rejects maxEntries outside the safe-integer domain", () => {
    for (const maxEntries of [-1, 0, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
      const result = buildAssemblePacket({
        packetId: "pkt_4",
        knowledgeEntries: [],
        maxEntries,
        capabilities: BASELINE_CAPABILITIES,
      });

      expect(result.ok, `maxEntries ${maxEntries}`).toBe(false);
      if (!result.ok) {
        expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      }
    }
  });

  it("accepts maxEntries at the safe-integer boundaries", () => {
    for (const maxEntries of [1, Number.MAX_SAFE_INTEGER]) {
      const result = buildAssemblePacket({
        packetId: "pkt_4b",
        knowledgeEntries: [],
        maxEntries,
        capabilities: BASELINE_CAPABILITIES,
      });

      expect(result.ok, `maxEntries ${maxEntries}`).toBe(true);
    }
  });

  it("rejects knowledge entry with null body (F-002)", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_5",
      knowledgeEntries: [
        makeKnowledgeEntry({ body: null as unknown as KnowledgeEntry["body"] }),
      ],
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
    }
  });

  it("rejects non-string canonical_name (F-004)", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_6",
      knowledgeEntries: [
        makeKnowledgeEntry({ canonical_name: 99 as unknown as string }),
      ],
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
    }
  });
});

const cognitionModule = {
  records: [
    {
      kind: "belief" as const,
      record_id: "rec_a",
      holder: { kind: "knowledge_entry" as const, namespace: "world_a", id: "kb_a" },
      target: {
        carrier: { kind: "knowledge_entry" as const, namespace: "world_a", id: "kb_box" },
        target_id: "t_marble",
        kind: "proposition" as const,
        text: "Mira hides the marble",
      },
      assessor: { kind: "principal" as const, namespace: "world_a", id: "assessor_self" },
      assessor_role: "holder_self_report" as const,
      basis: {
        kind: "evidence" as const,
        evidence: [{ kind: "knowledge_entry" as const, namespace: "world_a", id: "kb_box" }],
      },
      assessment_context: { context_id: "ctx_main", fork_id: "fork_alpha" },
      effective_at: "2026-07-23T09:00:00Z",
      assessed_at: "2026-07-23T09:05:00Z",
      view: "current" as const,
      order: 1,
      q: {
        value: 0.9,
        assertion: "belief_attribution" as const,
        method: "direct_report" as const,
        calibration: "uncalibrated" as const,
      },
      extensions: {},
    },
  ],
  world_facts: [],
  extensions: {},
};

const carrierEntry = (entryId: string, recordId: string): KnowledgeEntry =>
  makeKnowledgeEntry({
    entry_id: entryId,
    modules: {
      cognition: {
        ...cognitionModule,
        records: [
          {
            ...cognitionModule.records[0]!,
            record_id: recordId,
            holder: { kind: "knowledge_entry", namespace: "world_a", id: entryId },
          },
        ],
      },
    },
  });

const currentSelection: CognitionSelection = {
  view: "current",
  filter: {},
  selection_policy: { policy_id: "pol_first", policy_version: "v1" },
};

const firstInputPolicy = {
  select: ({ assessments }: { assessments: readonly { record_id: string }[] }) =>
    assessments[0]!.record_id,
};

describe("buildAssemblePacket cognition availability", () => {
  it("rejects the unavailable recorded-at view instead of an empty projection", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_recorded",
      knowledgeEntries: [carrierEntry("kb_a", "rec_a")],
      cognitionSelection: {
        view: "recorded_at",
        filter: { holder: { kind: "knowledge_entry", namespace: "world_a", id: "kb_a" } },
      },
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_INPUT);
      expect(result.details).toMatchObject({
        reason: "unsupported_cognition_requirement",
        field: "cognitionSelection.view",
      });
    }
  });

  it("projects the authorized source set before max_entries truncation", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_limit",
      knowledgeEntries: [
        carrierEntry("kb_a", "rec_a"),
        carrierEntry("kb_b", "rec_b"),
        carrierEntry("kb_c", "rec_c"),
      ],
      maxEntries: 1,
      cognitionSelection: currentSelection,
      currentViewPolicy: firstInputPolicy,
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.entries.map((entry) => entry.entry_id)).toEqual(["kb_a"]);
    expect(result.value.cognition?.items.map((item) => item.selection?.selected_record_id)).toEqual([
      "rec_a",
      "rec_b",
      "rec_c",
    ]);
  });
});

// Frozen vectors (fixtures/knowledge-ops/assemble-exclusion-vectors.json):
// subjects entry-a rev 4, entry-b rev 5, entry-c rev 6, entry-zero rev 0,
// entry-missing-revision (absent).
const vectorEntry = (
  entryId: string,
  name: string,
  revision?: number,
): KnowledgeEntry =>
  makeKnowledgeEntry({
    entry_id: entryId,
    canonical_name: name,
    body: { summary: `${name} summary` },
    ...(revision === undefined ? {} : { revision }),
  });

const ENTRY_A = vectorEntry("entry-a", "A", 4);
const ENTRY_B = vectorEntry("entry-b", "B", 5);
const ENTRY_C = vectorEntry("entry-c", "C", 6);
const ENTRY_ZERO = vectorEntry("entry-zero", "Zero", 0);
const ENTRY_MISSING_REVISION = vectorEntry("entry-missing-revision", "Missing revision");

describe("buildAssemblePacket revision composition (capability-composition vectors)", () => {
  it("composition.neither: baseline emits no revision member", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_comp_neither",
      knowledgeEntries: [ENTRY_A],
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries[0]).toEqual({
        entry_id: "entry-a",
        entry_type: "character",
        canonical_name: "A",
        snippet: "A summary",
      });
      expect(result.value.entries[0]).not.toHaveProperty("revision");
    }
  });

  it.each([
    ["composition.exclusion-only", EXCLUSION_CAPABILITIES],
    ["composition.view-only", VIEW_CAPABILITIES],
    ["composition.both", BOTH_CAPABILITIES],
  ] as const)("%s: revision appears exactly once", (_id, capabilities) => {
    const result = buildAssemblePacket({
      packetId: "pkt_comp",
      knowledgeEntries: [ENTRY_A],
      capabilities,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries[0]).toEqual({
        entry_id: "entry-a",
        entry_type: "character",
        canonical_name: "A",
        snippet: "A summary",
        revision: 4,
      });
    }
  });
});

describe("buildAssemblePacket absent candidate revision (candidate-revision vectors)", () => {
  it("revision.absent.baseline: neither capability keeps the unversioned candidate", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_absent_baseline",
      knowledgeEntries: [ENTRY_MISSING_REVISION],
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries[0]).not.toHaveProperty("revision");
    }
  });

  it.each([
    ["revision.absent.exclusion", EXCLUSION_CAPABILITIES, "spoke-assemble-exclusion"],
    ["revision.absent.view", VIEW_CAPABILITIES, "spoke-knowledge-view"],
    ["revision.absent.both", BOTH_CAPABILITIES, "spoke-assemble-exclusion"],
  ] as const)("%s: fails closed naming %s", (_id, capabilities, capability) => {
    const result = buildAssemblePacket({
      packetId: "pkt_absent",
      knowledgeEntries: [ENTRY_A, ENTRY_MISSING_REVISION],
      capabilities,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toEqual({
        entry_id: "entry-missing-revision",
        field: "revision",
        capability,
      });
    }
  });

  it("ordering.absent-revision-before-truncation: validates the full set before maxEntries", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_absent_truncate",
      knowledgeEntries: [ENTRY_A, ENTRY_MISSING_REVISION],
      maxEntries: 1,
      capabilities: EXCLUSION_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toMatchObject({
        entry_id: "entry-missing-revision",
        field: "revision",
        capability: "spoke-assemble-exclusion",
      });
    }
  });

  it.each([
    ["fractional", 1.5],
    ["negative", -1],
    // 2^53 + 1 rounds to 2^53 in IEEE-754; 2^53 + 2 is the next
    // representable value past the wire ceiling.
    ["above 2^53", 2 ** 53 + 2],
  ])("rejects a capability-gated candidate with a %s revision", (_label, revision) => {
    const result = buildAssemblePacket({
      packetId: "pkt_revision_domain",
      knowledgeEntries: [vectorEntry("entry-bad", "Bad", revision)],
      capabilities: EXCLUSION_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toEqual({
        entry_id: "entry-bad",
        field: "revision",
        capability: "spoke-assemble-exclusion",
      });
    }
  });

  it("accepts revision 0 and exactly 2^53 under a capability", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_revision_bounds",
      knowledgeEntries: [
        vectorEntry("entry-zero", "Zero", 0),
        vectorEntry("entry-max", "Max", 2 ** 53),
      ],
      capabilities: EXCLUSION_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.revision)).toEqual([
        0,
        2 ** 53,
      ]);
    }
  });
});

describe("buildAssemblePacket exact-pair exclusion (exclusion-pairs/scope vectors)", () => {
  const build = (
    knowledgeEntries: KnowledgeEntry[],
    excludeInjected: { entry_id: string; revision: number }[],
    maxEntries?: number,
  ) =>
    buildAssemblePacket({
      packetId: "pkt_exclusion",
      knowledgeEntries,
      excludeInjected,
      capabilities: EXCLUSION_CAPABILITIES,
      ...(maxEntries === undefined ? {} : { maxEntries }),
    });

  it("exclusion.exact: an exact authorized in-scope pair excludes the candidate", () => {
    const result = build([ENTRY_A], [{ entry_id: "entry-a", revision: 4 }]);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries).toEqual([]);
    }
  });

  it("revision.zero.exact: revision 0 matches only an actual revision 0", () => {
    const result = build([ENTRY_ZERO], [{ entry_id: "entry-zero", revision: 0 }]);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries).toEqual([]);
    }
  });

  it.each([
    ["exclusion.stale-lower", "entry-b", 5, 4],
    ["exclusion.stale-higher", "entry-a", 4, 5],
  ] as const)("%s: a stale pair is a no-op", (_id, entryId, actual, stale) => {
    const entry = entryId === "entry-b" ? ENTRY_B : ENTRY_A;
    const result = build([entry], [{ entry_id: entryId, revision: stale }]);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual([entryId]);
      expect(result.value.entries[0]?.revision).toBe(actual);
    }
  });

  it("exclusion.duplicate: duplicate identical pairs behave like one pair", () => {
    const result = build([ENTRY_A], [
      { entry_id: "entry-a", revision: 4 },
      { entry_id: "entry-a", revision: 4 },
    ]);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries).toEqual([]);
    }
  });

  it("exclusion.mixed-revisions: any exact pair among repeated ids excludes", () => {
    const result = build([ENTRY_A], [
      { entry_id: "entry-a", revision: 3 },
      { entry_id: "entry-a", revision: 4 },
    ]);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries).toEqual([]);
    }
  });

  it("exclusion.mixed-stale: all-stale repeated ids keep the candidate", () => {
    const result = build([ENTRY_B], [
      { entry_id: "entry-b", revision: 3 },
      { entry_id: "entry-b", revision: 4 },
    ]);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual(["entry-b"]);
    }
  });

  it.each([
    ["exclusion.unauthorized-noop", "entry-private", 7],
    ["exclusion.nonexistent-noop", "entry-ghost", 1],
    ["exclusion.out-of-scope-noop", "entry-outside", 8],
  ] as const)("%s: pairs outside the authorized set are no-ops", (_id, entryId, revision) => {
    const result = build([ENTRY_A], [{ entry_id: entryId, revision }]);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual(["entry-a"]);
    }
  });

  it("rejects non-empty pairs when the exclusion capability is not active", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_exclusion_inactive",
      knowledgeEntries: [ENTRY_A],
      excludeInjected: [{ entry_id: "entry-a", revision: 4 }],
      capabilities: BASELINE_CAPABILITIES,
    });
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
    expect(result.details).toMatchObject({
      field: "exclude_injected",
      capability: "spoke-assemble-exclusion",
    });
  });
});

describe("buildAssemblePacket exclusion ordering (ordering vectors)", () => {
  it("ordering.max-entries-baseline: truncation keeps input order", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_order_baseline",
      knowledgeEntries: [ENTRY_A, ENTRY_B, ENTRY_C],
      maxEntries: 2,
      capabilities: EXCLUSION_CAPABILITIES,
    });
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-a",
        "entry-b",
      ]);
    }
  });

  it("ordering.max-entries-after-exclusion: excluded entries do not consume the budget", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_order_after_exclusion",
      knowledgeEntries: [ENTRY_A, ENTRY_B, ENTRY_C],
      maxEntries: 2,
      excludeInjected: [{ entry_id: "entry-a", revision: 4 }],
      capabilities: EXCLUSION_CAPABILITIES,
    });
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-b",
        "entry-c",
      ]);
    }
  });

  it("ordering.cognition-with-exclusion: cognition is computed from the original authorized set", () => {
    const selection: CognitionSelection = {
      view: "current",
      filter: {},
      selection_policy: { policy_id: "pol_first", policy_version: "v1" },
    };
    const entries = [
      { ...carrierEntry("entry-a", "rec_a"), revision: 4 },
      { ...carrierEntry("entry-b", "rec_b"), revision: 5 },
      { ...carrierEntry("entry-c", "rec_c"), revision: 6 },
    ];

    const baseline = buildAssemblePacket({
      packetId: "pkt_cog_baseline",
      knowledgeEntries: entries,
      cognitionSelection: selection,
      currentViewPolicy: firstInputPolicy,
      capabilities: EXCLUSION_CAPABILITIES,
    });
    const excluded = buildAssemblePacket({
      packetId: "pkt_cog_excluded",
      knowledgeEntries: entries,
      cognitionSelection: selection,
      currentViewPolicy: firstInputPolicy,
      excludeInjected: [{ entry_id: "entry-a", revision: 4 }],
      capabilities: EXCLUSION_CAPABILITIES,
    });

    expect(baseline.ok).toBe(true);
    expect(excluded.ok).toBe(true);
    if (baseline.ok && excluded.ok) {
      expect(excluded.value.cognition).toEqual(baseline.value.cognition);
      expect(
        excluded.value.cognition?.items.map(
          (item) => item.selection?.selected_record_id,
        ),
      ).toEqual(["rec_a", "rec_b", "rec_c"]);
      expect(excluded.value.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-b",
        "entry-c",
      ]);
    }
  });
});

// Composition with `spoke-knowledge-view`: view fields appear only for a
// requested view under the negotiated capability; `snippet` stays baseline.
function validatedView(layers: ("l0" | "l1")[] = ["l0"]) {
  const result = validateKnowledgeViewRequest({ layers } as never);
  if (!result.ok) {
    throw new Error("test view request must validate");
  }
  return result.value;
}

function catalogOf(
  entryId: string,
  revision: number,
  sections: KnowledgeViewSection[] = [],
): KnowledgeViewSectionCatalog {
  return { entry_id: entryId, revision, sections };
}

/** Authorized catalogs keyed by `(entry_id, revision)`. */
function catalogMap(
  ...catalogs: KnowledgeViewSectionCatalog[]
): Map<string, Map<number, KnowledgeViewSectionCatalog>> {
  const byEntry = new Map<string, Map<number, KnowledgeViewSectionCatalog>>();
  for (const catalog of catalogs) {
    const byRevision = byEntry.get(catalog.entry_id) ?? new Map();
    byRevision.set(catalog.revision, catalog);
    byEntry.set(catalog.entry_id, byRevision);
  }
  return byEntry;
}

const VIEW_ENTRY = makeKnowledgeEntry({
  entry_id: "entry-view",
  canonical_name: "View",
  revision: 4,
  body: { summary: "  Hero  " },
});

describe("buildAssemblePacket knowledge view composition", () => {
  it("composes L0 for a requested view: verbatim summary and baseline snippet", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_l0",
      knowledgeEntries: [VIEW_ENTRY],
      knowledgeView: validatedView(["l0"]),
      sectionCatalogs: catalogMap(catalogOf("entry-view", 4)),
      capabilities: VIEW_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries[0]).toEqual({
        entry_id: "entry-view",
        entry_type: "character",
        canonical_name: "View",
        snippet: "Hero",
        revision: 4,
        summary: "  Hero  ",
        layers: ["l0"],
      });
    }
  });

  it("composes provider-ordered L1 outline handles", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_l1",
      knowledgeEntries: [VIEW_ENTRY],
      knowledgeView: validatedView(["l1"]),
      sectionCatalogs: catalogMap(
        catalogOf("entry-view", 4, [
          { section_id: "first", label: "First", text: "Hello" },
          { section_id: "second", label: "Second", text: "World!" },
        ]),
      ),
      capabilities: VIEW_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries[0]?.layers).toEqual(["l0", "l1"]);
      expect(result.value.entries[0]?.outline).toEqual([
        {
          entry_id: "entry-view",
          revision: 4,
          section_id: "first",
          label: "First",
          byte_size: 5,
        },
        {
          entry_id: "entry-view",
          revision: 4,
          section_id: "second",
          label: "Second",
          byte_size: 6,
        },
      ]);
    }
  });

  it("emits only revision when the view capability is negotiated without a request", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_unrequested",
      knowledgeEntries: [VIEW_ENTRY],
      capabilities: VIEW_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries[0]).toEqual({
        entry_id: "entry-view",
        entry_type: "character",
        canonical_name: "View",
        snippet: "Hero",
        revision: 4,
      });
    }
  });

  it("rejects a requested view without the negotiated capability", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_unnegotiated",
      knowledgeEntries: [VIEW_ENTRY],
      knowledgeView: validatedView(["l0"]),
      sectionCatalogs: catalogMap(catalogOf("entry-view", 4)),
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toEqual({
        field: "knowledge_view",
        capability: "spoke-knowledge-view",
      });
    }
  });

  it("rejects the whole packet when a requested catalog is missing", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_no_catalog",
      knowledgeEntries: [VIEW_ENTRY],
      knowledgeView: validatedView(["l0"]),
      capabilities: VIEW_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toMatchObject({
        entry_id: "entry-view",
        field: "sections",
      });
    }
  });

  it("does not project an excluded candidate that has no catalog", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_excluded_catalog",
      knowledgeEntries: [ENTRY_A, ENTRY_B],
      knowledgeView: validatedView(["l1"]),
      sectionCatalogs: catalogMap(catalogOf("entry-b", 5)),
      excludeInjected: [{ entry_id: "entry-a", revision: 4 }],
      capabilities: BOTH_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-b",
      ]);
    }
  });

  it("does not project a max_entries-dropped candidate that has no catalog", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_truncated_catalog",
      knowledgeEntries: [ENTRY_A, ENTRY_B],
      maxEntries: 1,
      knowledgeView: validatedView(["l1"]),
      sectionCatalogs: catalogMap(catalogOf("entry-a", 4)),
      capabilities: VIEW_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.entries.map((entry) => entry.entry_id)).toEqual([
        "entry-a",
      ]);
    }
  });

  it("keeps exclusion attribution for an absent revision under a view request", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_absent_revision",
      knowledgeEntries: [VIEW_ENTRY, ENTRY_MISSING_REVISION],
      knowledgeView: validatedView(["l0"]),
      sectionCatalogs: catalogMap(catalogOf("entry-view", 4)),
      capabilities: BOTH_CAPABILITIES,
    });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(SpokeRejectCode.INVALID_PACKET_INPUT);
      expect(result.details).toEqual({
        entry_id: "entry-missing-revision",
        field: "revision",
        capability: "spoke-assemble-exclusion",
      });
    }
  });

  it("keeps neither-capability packets byte-identical", () => {
    const result = buildAssemblePacket({
      packetId: "pkt_view_neither",
      knowledgeEntries: [ENTRY_A],
      capabilities: BASELINE_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(JSON.stringify(result.value)).toBe(
        JSON.stringify({
          schema_version: 1,
          packet_id: "pkt_view_neither",
          entries: [
            {
              entry_id: "entry-a",
              entry_type: "character",
              canonical_name: "A",
              snippet: "A summary",
            },
          ],
          extensions: {},
        }),
      );
    }
  });
});

describe("buildAssemblePacket pinned catalog identity", () => {
  it("keys catalogs by entry and revision so two pinned revisions compose independently", () => {
    const rev4 = makeKnowledgeEntry({
      entry_id: "entry-dup",
      revision: 4,
      body: { summary: "v4" },
    });
    const rev5 = makeKnowledgeEntry({
      entry_id: "entry-dup",
      revision: 5,
      body: { summary: "v5" },
    });

    const result = buildAssemblePacket({
      packetId: "pkt_view_pinned",
      knowledgeEntries: [rev4, rev5],
      knowledgeView: validatedView(["l1"]),
      sectionCatalogs: catalogMap(
        catalogOf("entry-dup", 4, [
          { section_id: "four", label: "Four", text: "a" },
        ]),
        catalogOf("entry-dup", 5, [
          { section_id: "five", label: "Five", text: "bb" },
        ]),
      ),
      capabilities: VIEW_CAPABILITIES,
    });

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.entries.map((entry) => entry.revision)).toEqual([4, 5]);
    expect(result.value.entries.map((entry) => entry.outline?.[0]?.section_id)).toEqual([
      "four",
      "five",
    ]);
  });
});
