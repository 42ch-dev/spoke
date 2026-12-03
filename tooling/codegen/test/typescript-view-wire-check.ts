// Typed wire round-trip for the knowledge view surface (spoke-knowledge-view).
//
// This file is typechecked with `tsc --noEmit` against the generated
// TypeScript contracts and executed with Node's type stripping. It proves an
// explicitly present `outline: []` survives serialization while an absent
// outline stays absent on the typed carriers.

import type { KnowledgeViewEntry } from "../../../packages/spoke-schemas/src/generated/data/knowledge-view.ts";
import type { AssemblePacket } from "../../../packages/spoke-schemas/src/generated/data/assemble-packet.ts";

const sectionless: KnowledgeViewEntry = {
  entry_id: "ke_mira",
  entry_type: "character",
  canonical_name: "Mira",
  revision: 3,
  layers: ["l0", "l1"],
  outline: [],
};

const l0: KnowledgeViewEntry = {
  entry_id: "ke_mira",
  entry_type: "character",
  canonical_name: "Mira",
  revision: 0,
  layers: ["l0"],
  summary: "",
};

const packet: AssemblePacket = {
  schema_version: 1,
  packet_id: "pkt_1",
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
};

const encodedEntry = JSON.parse(JSON.stringify(sectionless)) as Record<string, unknown>;
const entryOutline = encodedEntry["outline"];
if (!Array.isArray(entryOutline) || entryOutline.length !== 0) {
  throw new Error(`present outline must round-trip as []: ${JSON.stringify(encodedEntry)}`);
}

const encodedL0 = JSON.parse(JSON.stringify(l0)) as Record<string, unknown>;
if ("outline" in encodedL0) {
  throw new Error(`an absent outline must not appear: ${JSON.stringify(encodedL0)}`);
}

const encodedPacket = JSON.parse(JSON.stringify(packet)) as Record<string, unknown>;
const entries = encodedPacket["entries"] as Array<Record<string, unknown>>;
const packetOutline = entries[0]["outline"];
if (!Array.isArray(packetOutline) || packetOutline.length !== 0) {
  throw new Error(`assemble entry outline must round-trip as []: ${JSON.stringify(encodedPacket)}`);
}
