// Typed assemble-response wire fixture for the knowledge view surface.
//
// This file is typechecked by `tsc -p tooling/codegen/test/tsconfig.typed-wire.json`
// (run from the repeatable `test:typed-wire` script) and executed with Node's
// type stripping. It proves the generated `AssembleResponse` carrier keeps a
// present `outline: []` while omitting the member for a baseline entry.

import type { AssembleResponse } from "../../../packages/spoke-schemas/src/generated/ops/assemble-response.ts";

const viewResponse: AssembleResponse = {
  packet: {
    schema_version: 1,
    packet_id: "pkt_view",
    entries: [
      {
        entry_id: "ke_mira",
        entry_type: "character",
        canonical_name: "Mira",
        revision: 3,
        layers: ["l0", "l1"],
        outline: [],
      },
    ],
    extensions: {},
  },
};

const baselineResponse: AssembleResponse = {
  packet: {
    schema_version: 1,
    packet_id: "pkt_baseline",
    entries: [
      {
        entry_id: "ke_mira",
        entry_type: "character",
        canonical_name: "Mira",
      },
    ],
    extensions: {},
  },
};

const encodedView = JSON.parse(JSON.stringify(viewResponse)) as {
  packet: { entries: Array<Record<string, unknown>> };
};
const viewOutline = encodedView.packet.entries[0]["outline"];
if (!Array.isArray(viewOutline) || viewOutline.length !== 0) {
  throw new Error(`view response must keep outline: [] — got ${JSON.stringify(encodedView)}`);
}

const encodedBaseline = JSON.parse(JSON.stringify(baselineResponse)) as {
  packet: { entries: Array<Record<string, unknown>> };
};
if ("outline" in encodedBaseline.packet.entries[0]) {
  throw new Error(
    `baseline response must omit outline — got ${JSON.stringify(encodedBaseline)}`,
  );
}
