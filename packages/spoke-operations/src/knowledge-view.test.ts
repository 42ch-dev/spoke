import { describe, expect, it } from "vitest";

import type { KnowledgeEntry, KnowledgeViewLayer } from "@42ch/spoke-schemas";

import {
  KNOWLEDGE_VIEW_CAPABILITY,
  projectKnowledgeViewEntry,
  validateKnowledgeViewRequest,
  type KnowledgeViewSection,
  type KnowledgeViewSectionCatalog,
} from "./knowledge-view.js";

const HELLO_DIGEST =
  "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

function entry(overrides: Partial<KnowledgeEntry> = {}): KnowledgeEntry {
  return {
    schema_version: 1,
    entry_id: "ke_1",
    entry_type: "character",
    canonical_name: "Ada",
    status: "confirmed",
    body: { summary: "One-line summary" },
    revision: 3,
    extensions: {},
    ...overrides,
  };
}

function section(overrides: Partial<KnowledgeViewSection> = {}): KnowledgeViewSection {
  return {
    section_id: "intro",
    label: "Introduction",
    text: "Hello",
    ...overrides,
  };
}

function catalog(
  sections: KnowledgeViewSection[],
  overrides: Partial<KnowledgeViewSectionCatalog> = {},
): KnowledgeViewSectionCatalog {
  return { entry_id: "ke_1", revision: 3, sections, ...overrides };
}

function validated(...requested: KnowledgeViewLayer[]) {
  const result = validateKnowledgeViewRequest({ layers: requested });
  if (!result.ok) {
    throw new Error(`expected a validated request, got ${result.code}`);
  }
  return result.value;
}

describe("validateKnowledgeViewRequest", () => {
  it("canonicalizes l0", () => {
    expect(validated("l0")).toEqual({ layers: ["l0"] });
  });

  it("adds l0 to a singleton l1 and canonicalizes order", () => {
    expect(validated("l1")).toEqual({ layers: ["l0", "l1"] });
    expect(validated("l0", "l1")).toEqual({ layers: ["l0", "l1"] });
    expect(validated("l1", "l0")).toEqual({ layers: ["l0", "l1"] });
  });

  it.each([
    ["empty", [] as KnowledgeViewLayer[]],
    ["duplicate", ["l0", "l0"] as KnowledgeViewLayer[]],
    ["unknown", ["l3" as KnowledgeViewLayer]],
    ["duplicate plus l2", ["l2", "l2"] as KnowledgeViewLayer[]],
    ["non-string", [0 as unknown as KnowledgeViewLayer]],
  ])("rejects malformed %s layer sets without a reason detail", (_name, requested) => {
    const result = validateKnowledgeViewRequest({ layers: requested });
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_INPUT");
      expect(result.details?.reason).toBeUndefined();
      expect(result.value).toBeUndefined();
    }
  });

  it("refuses l2 with the named semantic refusal", () => {
    const result = validateKnowledgeViewRequest({ layers: ["l2"] });
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_INPUT");
      expect(result.details).toEqual({
        reason: "unsupported_view_layer",
        layer: "l2",
      });
    }
  });

  it("treats a missing layers member as malformed", () => {
    const result = validateKnowledgeViewRequest(
      {} as unknown as { layers: KnowledgeViewLayer[] },
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_INPUT");
      expect(result.details?.reason).toBeUndefined();
    }
  });
});

describe("projectKnowledgeViewEntry", () => {
  it("projects an L0 card without an outline", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l0"),
      catalog([section()]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value).toEqual({
        entry_id: "ke_1",
        entry_type: "character",
        canonical_name: "Ada",
        revision: 3,
        summary: "One-line summary",
        layers: ["l0"],
      });
      expect("outline" in result.value).toBe(false);
    }
  });

  it("copies the summary verbatim when present", () => {
    const result = projectKnowledgeViewEntry(
      entry({ body: { summary: "  padded\nsummary  " } }),
      validated("l0"),
      catalog([]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.summary).toBe("  padded\nsummary  ");
    }
  });

  it("omits the summary when the body has none", () => {
    const result = projectKnowledgeViewEntry(
      entry({ body: {} }),
      validated("l0"),
      catalog([]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect("summary" in result.value).toBe(false);
    }
  });

  it("projects an L1 outline with canonical layers in provider order", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([
        section({ section_id: "b", label: "Second" }),
        section({ section_id: "a", label: "First" }),
      ]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.layers).toEqual(["l0", "l1"]);
      expect(result.value.outline?.map((handle) => handle.section_id)).toEqual([
        "b",
        "a",
      ]);
      expect(result.value.outline?.[0]).toMatchObject({
        entry_id: "ke_1",
        revision: 3,
        label: "Second",
        byte_size: 5,
      });
    }
  });

  it("emits an explicitly present empty outline for a section-less entry", () => {
    const result = projectKnowledgeViewEntry(entry(), validated("l1"), catalog([]));
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.layers).toEqual(["l0", "l1"]);
      expect(Array.isArray(result.value.outline)).toBe(true);
      expect(result.value.outline).toEqual([]);
    }
  });

  it("measures exact UTF-8 byte sizes", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([section({ text: "é中🙂" })]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.outline?.[0].byte_size).toBe(2 + 3 + 4);
    }
  });

  it("accepts zero-length sections and zero-length ranges", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([
        section({ text: "", byte_range: { start: 4, end: 4 } }),
      ]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.outline?.[0]).toEqual({
        entry_id: "ke_1",
        revision: 3,
        section_id: "intro",
        label: "Introduction",
        byte_size: 0,
        byte_range: { start: 4, end: 4 },
      });
    }
  });

  it("keeps a consistent non-zero range and omits a rangeless claim", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([
        section({ byte_range: { start: 10, end: 15 } }),
        section({ section_id: "plain", label: "Plain" }),
      ]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.outline?.[0].byte_range).toEqual({
        start: 10,
        end: 15,
      });
      expect("byte_range" in result.value.outline![1]).toBe(false);
    }
  });

  it("accepts range endpoints at the exact 2^53 domain boundary", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([
        section({
          text: "abc",
          byte_range: { start: 2 ** 53 - 3, end: 2 ** 53 },
        }),
      ]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.outline?.[0].byte_range).toEqual({
        start: 2 ** 53 - 3,
        end: 2 ** 53,
      });
    }
  });

  it("carries a matching sha256 digest", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([
        section({
          text: "hello",
          digest: { algorithm: "sha256", value: HELLO_DIGEST },
        }),
      ]),
    );
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.outline?.[0].digest).toEqual({
        algorithm: "sha256",
        value: HELLO_DIGEST,
      });
    }
  });

  it.each([
    ["uppercase hex", { algorithm: "sha256", value: "A".repeat(64) }],
    ["short hex", { algorithm: "sha256", value: "a".repeat(63) }],
    ["wrong algorithm", { algorithm: "sha512", value: HELLO_DIGEST }],
    ["digest over other bytes", { algorithm: "sha256", value: "a".repeat(64) }],
  ])("rejects a %s digest", (_name, digest) => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([section({ digest })]),
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_PACKET_INPUT");
      expect(result.details).toMatchObject({ entry_id: "ke_1", field: "digest" });
    }
  });

  it.each([
    ["empty section id", section({ section_id: "" })],
    ["empty label", section({ label: "" })],
    ["mismatched range", section({ byte_range: { start: 0, end: 4 } })],
    ["negative range", section({ byte_range: { start: -1, end: 4 } })],
    ["fractional range", section({ byte_range: { start: 0.5, end: 5.5 } })],
    ["non-text section", section({ text: 1 as unknown as string })],
  ])("rejects a malformed provider section (%s)", (_name, malformed) => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([malformed]),
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_PACKET_INPUT");
      expect(result.details?.entry_id).toBe("ke_1");
    }
  });

  it("rejects the whole projection when a later section is malformed", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([
        section(),
        section({ section_id: "broken", label: "" }),
      ]),
    );
    expect(result.ok).toBe(false);
    expect(result.ok === false && result.details?.section_id).toBe("broken");
  });

  it("rejects a non-object section after a valid one without a success value", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([section(), null as unknown as KnowledgeViewSection]),
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_PACKET_INPUT");
      expect(result.details?.field).toBe("sections");
      expect("value" in result).toBe(false);
    }
  });

  it("rejects a sparse section slot without throwing", () => {
    const sections = new Array<KnowledgeViewSection>(2);
    sections[0] = section();
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog(sections),
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_PACKET_INPUT");
      expect(result.details?.field).toBe("sections");
      expect("value" in result).toBe(false);
    }
  });

  it("rejects duplicate section ids even when label and text differ", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([
        section(),
        section({ label: "Other label", text: "Other text" }),
      ]),
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_PACKET_INPUT");
      expect(result.details).toMatchObject({
        entry_id: "ke_1",
        section_id: "intro",
        field: "section_id",
      });
      expect("value" in result).toBe(false);
    }
  });

  it("rejects mismatched section catalog identity", () => {
    const result = projectKnowledgeViewEntry(
      entry(),
      validated("l1"),
      catalog([section()], { revision: 4 }),
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_PACKET_INPUT");
      expect(result.details).toMatchObject({ entry_id: "ke_1", field: "sections" });
    }
  });

  it("fails closed on an absent capability-gated revision", () => {
    const result = projectKnowledgeViewEntry(
      entry({ revision: undefined }),
      validated("l0"),
      catalog([]),
    );
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_PACKET_INPUT");
      expect(result.details).toEqual({
        entry_id: "ke_1",
        field: "revision",
        capability: KNOWLEDGE_VIEW_CAPABILITY,
      });
    }
  });
});
