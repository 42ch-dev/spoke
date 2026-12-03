import { describe, expect, it } from "vitest";

import {
  CAPABILITY_KE_EXTRACTION,
  CAPABILITY_L2_COMPUTABLE,
  CAPABILITY_SPOKE_ASSEMBLE_EXCLUSION,
  CAPABILITY_SPOKE_BASELINE,
  CAPABILITY_SPOKE_HISTORY,
  CAPABILITY_SPOKE_KNOWLEDGE_VIEW,
  CAPABILITY_SPOKE_MEMORY,
  CAPABILITY_SPOKE_MEMORY_REFLECTION,
  CAPABILITY_SPOKE_MEMORY_TRANSFER,
  assembleExclusionRequirementPresent,
  cognitionRequirementField,
  dispatchAllowed,
  requiredCapability,
  reservedPrefixOp,
  tokenAuthorizesOp,
} from "../src/core/dispatch.js";

const BASELINE_OPS = ["upsert", "promote", "relate", "check", "assemble"];
const COMPUTABLE_OPS = ["project", "compute"];

const MEMORY_CORE_OPS = [
  "memory.describe",
  "memory.spaces.list",
  "memory.spaces.freeze",
  "memory.spaces.unfreeze",
  "memory.subjects.ensure",
  "memory.subjects.get",
  "memory.subjects.fence",
  "memory.grants.list",
  "memory.grants.grant",
  "memory.grants.revoke",
  "memory.capture",
  "memory.candidates.list",
  "memory.candidates.get",
  "memory.candidates.dismiss",
  "memory.candidates.review",
  "memory.records.create",
  "memory.records.get",
  "memory.records.update",
  "memory.records.delete",
  "memory.records.list",
  "memory.records.promote",
  "memory.recall",
  "memory.profile.get",
  "memory.profile.update",
  "memory.receipts.get",
];
const MEMORY_REFLECTION_OPS = [
  "memory.reflections.state",
  "memory.reflections.list",
  "memory.reflections.generate",
];
const MEMORY_TRANSFER_OPS = [
  "memory.exports.create",
  "memory.exports.get",
  "memory.imports.stage",
  "memory.imports.activate",
  "memory.imports.discard",
];

const HISTORY_OPS = [
  "history.revisions.get",
  "history.revisions.list",
  "history.revisions.diff",
  "history.revisions.prune",
];

describe("dispatch gate (port of dispatch.rs)", () => {
  it("baseline ops require spoke-baseline", () => {
    for (const op of BASELINE_OPS) {
      expect(requiredCapability(op)).toBe(CAPABILITY_SPOKE_BASELINE);
      expect(dispatchAllowed(op, ["spoke-baseline"])).toBe(true);
      expect(dispatchAllowed(op, ["spoke-connect", "spoke-baseline"])).toBe(true);
      expect(dispatchAllowed(op, ["l2-computable"])).toBe(false);
      expect(dispatchAllowed(op, [])).toBe(false);
    }
  });

  it("compute ops require l2-computable", () => {
    for (const op of COMPUTABLE_OPS) {
      expect(requiredCapability(op)).toBe(CAPABILITY_L2_COMPUTABLE);
      expect(dispatchAllowed(op, ["l2-computable"])).toBe(true);
      expect(dispatchAllowed(op, ["spoke-baseline", "l2-computable"])).toBe(true);
      expect(dispatchAllowed(op, ["spoke-baseline"])).toBe(false);
    }
  });

  it("keeps knowledge views payload-dependent, never a static row", () => {
    expect(CAPABILITY_SPOKE_KNOWLEDGE_VIEW).toBe("spoke-knowledge-view");
    // The view flag adds a payload-dependent conjunct at the remote
    // boundary; it never becomes some op's static required capability.
    expect(requiredCapability("port.knowledge.get")).toBeUndefined();
    expect(
      dispatchAllowed("port.knowledge.get", [CAPABILITY_SPOKE_KNOWLEDGE_VIEW]),
    ).toBe(false);
    expect(
      dispatchAllowed("assemble", [CAPABILITY_SPOKE_KNOWLEDGE_VIEW]),
    ).toBe(false);
  });

  it("unknown ops fail closed", () => {
    expect(requiredCapability("custom-op")).toBeUndefined();
    expect(dispatchAllowed("custom-op", ["spoke-baseline"])).toBe(false);
    expect(dispatchAllowed("custom-op", ["spoke-connect"])).toBe(false);
    expect(dispatchAllowed("", ["spoke-baseline"])).toBe(false);
  });
});

describe("ke remote", () => {
  it("extract requires ke-extraction in the core dispatch table", () => {
    expect(requiredCapability("extract")).toBe(CAPABILITY_KE_EXTRACTION);
    expect(dispatchAllowed("extract", ["ke-extraction"])).toBe(true);
    expect(dispatchAllowed("extract", ["spoke-baseline"])).toBe(false);
    expect(dispatchAllowed("extract", [])).toBe(false);
  });
});

describe("memory family", () => {
  const ALL_MEMORY = [
    CAPABILITY_SPOKE_MEMORY,
    CAPABILITY_SPOKE_MEMORY_REFLECTION,
    CAPABILITY_SPOKE_MEMORY_TRANSFER,
  ];

  it("maps every protocol op to its gating flag", () => {
    for (const op of MEMORY_CORE_OPS) {
      expect(requiredCapability(op)).toBe(CAPABILITY_SPOKE_MEMORY);
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY])).toBe(true);
    }
    for (const op of MEMORY_REFLECTION_OPS) {
      expect(requiredCapability(op)).toBe(CAPABILITY_SPOKE_MEMORY_REFLECTION);
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY_REFLECTION])).toBe(true);
    }
    for (const op of MEMORY_TRANSFER_OPS) {
      expect(requiredCapability(op)).toBe(CAPABILITY_SPOKE_MEMORY_TRANSFER);
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY_TRANSFER])).toBe(true);
    }
  });

  it("unnegotiated memory op denies while unknown memory op stays unsupported", () => {
    expect(requiredCapability("memory.capture")).toBe(CAPABILITY_SPOKE_MEMORY);
    expect(dispatchAllowed("memory.capture", [])).toBe(false);
    expect(
      dispatchAllowed("memory.capture", ["spoke-baseline", "l2-computable", "ke-extraction"]),
    ).toBe(false);
    expect(requiredCapability("memory.archive.purge")).toBeUndefined();
    expect(dispatchAllowed("memory.archive.purge", ALL_MEMORY)).toBe(false);
  });

  it("memory flags never cross-authorize other families", () => {
    for (const op of MEMORY_CORE_OPS) {
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY_REFLECTION])).toBe(false);
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY_TRANSFER])).toBe(false);
    }
    for (const op of MEMORY_REFLECTION_OPS) {
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY])).toBe(false);
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY_TRANSFER])).toBe(false);
    }
    for (const op of MEMORY_TRANSFER_OPS) {
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY])).toBe(false);
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_MEMORY_REFLECTION])).toBe(false);
    }
    expect(
      dispatchAllowed("memory.recall", [
        CAPABILITY_SPOKE_BASELINE,
        CAPABILITY_L2_COMPUTABLE,
        CAPABILITY_KE_EXTRACTION,
      ]),
    ).toBe(false);
  });

  it("sub-flag without core leaves core ops unnegotiated", () => {
    expect(dispatchAllowed("memory.reflections.list", [CAPABILITY_SPOKE_MEMORY_REFLECTION])).toBe(
      true,
    );
    expect(dispatchAllowed("memory.capture", [CAPABILITY_SPOKE_MEMORY_REFLECTION])).toBe(false);
  });

  it("fully negotiated session dispatches the whole family", () => {
    for (const op of [...MEMORY_CORE_OPS, ...MEMORY_REFLECTION_OPS, ...MEMORY_TRANSFER_OPS]) {
      expect(dispatchAllowed(op, ALL_MEMORY)).toBe(true);
      expect(tokenAuthorizesOp(requiredCapability(op), ALL_MEMORY)).toBe(true);
    }
  });
});

describe("history family", () => {
  it("maps both ops to spoke-history", () => {
    for (const op of HISTORY_OPS) {
      expect(requiredCapability(op)).toBe(CAPABILITY_SPOKE_HISTORY);
      expect(dispatchAllowed(op, [CAPABILITY_SPOKE_HISTORY])).toBe(true);
      expect(tokenAuthorizesOp(requiredCapability(op), [CAPABILITY_SPOKE_HISTORY])).toBe(true);
    }
  });

  it("no other flag satisfies the history gate", () => {
    for (const op of HISTORY_OPS) {
      expect(dispatchAllowed(op, [])).toBe(false);
      expect(
        dispatchAllowed(op, [
          CAPABILITY_SPOKE_BASELINE,
          "spoke-knowledge",
          CAPABILITY_SPOKE_MEMORY,
        ]),
      ).toBe(false);
    }
    expect(requiredCapability("history.checkpoints.list")).toBeUndefined();
    expect(dispatchAllowed("history.checkpoints.list", [CAPABILITY_SPOKE_HISTORY])).toBe(false);
  });

  it("history requests carrying a Scope.cognition selection declare a cognition requirement", () => {
    for (const op of HISTORY_OPS) {
      expect(
        cognitionRequirementField(op, { scope: { scope_id: "s", cognition: {} } }),
      ).toBe("scope.cognition");
      expect(cognitionRequirementField(op, { scope: { scope_id: "s" } })).toBeUndefined();
    }
  });
});

describe("assemble exclusion family (M3)", () => {
  it("has canonical family constants and no op-table row", () => {
    expect(CAPABILITY_SPOKE_ASSEMBLE_EXCLUSION).toBe("spoke-assemble-exclusion");
    expect(CAPABILITY_SPOKE_KNOWLEDGE_VIEW).toBe("spoke-knowledge-view");
    for (const op of ["assemble", "check", "upsert", "port.knowledge.get"]) {
      expect(requiredCapability(op), `${op} must keep its own row`).not.toBe(
        CAPABILITY_SPOKE_ASSEMBLE_EXCLUSION,
      );
      expect(requiredCapability(op), `${op} must keep its own row`).not.toBe(
        CAPABILITY_SPOKE_KNOWLEDGE_VIEW,
      );
    }
    // The static row is unchanged: assemble stays a spoke-baseline op and
    // the exclusion flag alone never authorizes it.
    expect(requiredCapability("assemble")).toBe(CAPABILITY_SPOKE_BASELINE);
    expect(
      dispatchAllowed("assemble", [CAPABILITY_SPOKE_ASSEMBLE_EXCLUSION]),
    ).toBe(false);
    expect(
      dispatchAllowed("assemble", [
        CAPABILITY_SPOKE_BASELINE,
        CAPABILITY_SPOKE_ASSEMBLE_EXCLUSION,
      ]),
    ).toBe(true);
  });

  it("declares the conjunct only for a present non-empty exclude_injected on assemble", () => {
    expect(
      assembleExclusionRequirementPresent("assemble", {
        scope: { scope_id: "s" },
        exclude_injected: [{ entry_id: "e", revision: 4 }],
      }),
    ).toBe(true);
    expect(
      assembleExclusionRequirementPresent("assemble", {
        scope: { scope_id: "s" },
      }),
    ).toBe(false);
    expect(
      assembleExclusionRequirementPresent("assemble", {
        scope: { scope_id: "s" },
        exclude_injected: [],
      }),
    ).toBe(false);
    // A malformed carrier declares nothing — the full-request shape
    // validator answers INVALID_INPUT before this conjunct is evaluated.
    expect(
      assembleExclusionRequirementPresent("assemble", {
        scope: { scope_id: "s" },
        exclude_injected: null,
      }),
    ).toBe(false);
    expect(
      assembleExclusionRequirementPresent("assemble", {
        scope: { scope_id: "s" },
        exclude_injected: "e:4",
      }),
    ).toBe(false);
    // Only assemble's declared carrier counts: the same member on any other
    // op is ordinary payload data.
    expect(
      assembleExclusionRequirementPresent("check", {
        scope: { scope_id: "s" },
        exclude_injected: [{ entry_id: "e", revision: 4 }],
      }),
    ).toBe(false);
    expect(
      assembleExclusionRequirementPresent("tools.math.add", {
        arguments: { exclude_injected: [{ entry_id: "e", revision: 4 }] },
      }),
    ).toBe(false);
  });
});

describe("reserved-prefix classification", () => {
  it("only unregistered knowledge.* names are reserved", () => {
    expect(reservedPrefixOp("knowledge.adopt")).toBe(false);
    expect(reservedPrefixOp("knowledge.archive")).toBe(true);
    expect(reservedPrefixOp("knowledge.")).toBe(true);
    // Other prefixes are not reserved — their unregistered names keep the
    // ordinary product-map path.
    expect(reservedPrefixOp("memory.archive.purge")).toBe(false);
    expect(reservedPrefixOp("knowledgeless")).toBe(false);
    expect(reservedPrefixOp("port.knowledge.get")).toBe(false);
  });

  it("the registered row still carries its capability requirement", () => {
    expect(requiredCapability("knowledge.adopt")).toBe(
      "spoke-knowledge-adoption",
    );
    expect(requiredCapability("knowledge.archive")).toBeUndefined();
    expect(
      dispatchAllowed("knowledge.archive", [
        CAPABILITY_SPOKE_BASELINE,
        "spoke-knowledge",
        "spoke-knowledge-adoption",
      ]),
    ).toBe(false);
  });
});
