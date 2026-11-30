import { describe, expect, it } from "vitest";

import type { HostCapabilityManifest } from "@42ch/spoke-schemas";
import {
  derivePeerIdFromEd25519Pubkey,
  getPublicKeyEd25519,
} from "@42ch/spoke-connect";
import {
  loopbackTransportPair,
  type EnvelopeBytes,
  type Transport,
} from "@42ch/spoke-connect/remote";

import { MessageLog } from "../src/log.js";
import { startHub, type Hub } from "../src/hub.js";
import { joinBoard, type BoardMember } from "../src/member.js";
import {
  BOARD_CAPABILITIES,
  POST_OP,
  boardManifest,
} from "../src/protocol.js";
import { signBoardMessage } from "../src/signature.js";

const BOARD_ID = "board-harbor";

function seed(base: number): Uint8Array {
  return Uint8Array.from({ length: 32 }, (_, i) => base + i);
}

function peerIdOf(keySeed: Uint8Array): string {
  return derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(keySeed));
}

interface ToggleLink {
  online: boolean;
  transport: Transport;
}

/** One hub end of a loopback pair whose `send` can be failed on demand. */
function toggleTransport(inner: Transport): ToggleLink {
  const link: ToggleLink = {
    online: true,
    transport: {
      async send(bytes: EnvelopeBytes): Promise<void> {
        if (!link.online) {
          throw new Error("member is offline");
        }
        await inner.send(bytes);
      },
      recv: () => inner.recv(),
      close: () => inner.close?.(),
    },
  };
  return link;
}

interface Rig {
  boardId: string;
  log: MessageLog;
  hub: Hub;
  seedA: Uint8Array;
  seedB: Uint8Array;
  peerIdA: string;
  peerIdB: string;
  hubPubkey: Uint8Array;
  linkB: ToggleLink;
  joinA(): Promise<BoardMember>;
  joinB(): Promise<BoardMember>;
}

async function startRig(): Promise<Rig> {
  const seedHub = seed(0x01);
  const seedA = seed(0x40);
  const seedB = seed(0x80);
  const hubPubkey = getPublicKeyEd25519(seedHub);
  const hubPeerId = derivePeerIdFromEd25519Pubkey(hubPubkey);
  const peerIdA = peerIdOf(seedA);
  const peerIdB = peerIdOf(seedB);
  const hubManifest = boardManifest("board-hub", BOARD_CAPABILITIES);
  const pairA = loopbackTransportPair();
  const pairB = loopbackTransportPair();
  const linkB = toggleTransport(pairB.server);
  const log = new MessageLog();

  const hub = await startHub({
    boardId: BOARD_ID,
    log,
    members: [
      {
        transport: pairA.server,
        seed: seedHub,
        manifest: hubManifest,
        peerId: peerIdA,
      },
      {
        transport: linkB.transport,
        seed: seedHub,
        manifest: hubManifest,
        peerId: peerIdB,
      },
    ],
  });

  const join = (
    transport: Transport,
    memberSeed: Uint8Array,
    hostId: string,
    manifest: HostCapabilityManifest = boardManifest(hostId, BOARD_CAPABILITIES),
  ): Promise<BoardMember> =>
    joinBoard({
      boardId: BOARD_ID,
      transport,
      seed: memberSeed,
      manifest,
      remotePubkey: hubPubkey,
      allowlist: [hubPeerId],
    });

  return {
    boardId: BOARD_ID,
    log,
    hub,
    seedA,
    seedB,
    peerIdA,
    peerIdB,
    hubPubkey,
    linkB,
    joinA: () => join(pairA.client, seedA, "board-member-a"),
    joinB: () => join(pairB.client, seedB, "board-member-b"),
  };
}

describe("message board over connect tools.* ops", () => {
  it("backfills the complete earlier history for a late joiner", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const posted = await a.post("first post before b arrived");
    expect(posted).toBeGreaterThan(0);

    const b = await rig.joinB();
    const firstPage = await b.history(0, 1);
    expect(firstPage.messages).toHaveLength(1);
    expect(firstPage.has_more).toBe(true);

    const backfilled = await b.sync();
    expect(backfilled.map((event) => event.body)).toContain(
      "first post before b arrived",
    );
    expect(backfilled.some((event) => event.kind === "join")).toBe(true);
    rig.hub.close();
  });

  it("keeps the log when a delivery fails and backfills on sync", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const b = await rig.joinB();

    rig.linkB.online = false;
    const posted = await a.post("sent while b was offline");
    expect(posted).toBeGreaterThan(0);
    expect(b.inbox.map((event) => event.body)).not.toContain(
      "sent while b was offline",
    );
    expect(rig.log.page(rig.boardId, 0).messages.map((event) => event.body)).toContain(
      "sent while b was offline",
    );

    rig.linkB.online = true;
    const backfilled = await b.sync();
    expect(backfilled.map((event) => event.body)).toContain(
      "sent while b was offline",
    );
    rig.hub.close();
  });

  it("refuses a tampered author signature and never appends it", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const before = rig.log.page(rig.boardId, 0).messages.length;
    const fields = {
      board_id: rig.boardId,
      client_message_id: "forged-client-id",
      author_peer_id: a.peerId,
      body: "tampered body",
      ts: new Date().toISOString(),
    };
    const author_sig = await signBoardMessage(rig.seedA, {
      ...fields,
      body: "a different body",
    });

    const result = await a.adapter.invokeTool(POST_OP, { ...fields, author_sig });

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe("INVALID_INPUT");
      expect(result.message).toContain("signature");
    }
    const after = rig.log.page(rig.boardId, 0).messages;
    expect(after).toHaveLength(before);
    expect(after.map((event) => event.body)).not.toContain("tampered body");
    rig.hub.close();
  });

  it("fails the handshake for a peer outside the hub allowlist", async () => {
    const seedHub = seed(0x01);
    const hubPubkey = getPublicKeyEd25519(seedHub);
    const hubPeerId = derivePeerIdFromEd25519Pubkey(hubPubkey);
    const invitedPeerId = peerIdOf(seed(0x40));
    const pair = loopbackTransportPair();
    const hub = await startHub({
      boardId: "board-invite-only",
      log: new MessageLog(),
      members: [
        {
          transport: pair.server,
          seed: seedHub,
          manifest: boardManifest("board-hub", BOARD_CAPABILITIES),
          peerId: invitedPeerId,
        },
      ],
    });

    await expect(
      joinBoard({
        boardId: "board-invite-only",
        transport: pair.client,
        seed: seed(0x80),
        manifest: boardManifest("board-outsider", BOARD_CAPABILITIES),
        remotePubkey: hubPubkey,
        allowlist: [hubPeerId],
      }),
    ).rejects.toThrow();
    hub.close();
  });

  it("answers op_unsupported for an undeclared board op", async () => {
    const rig = await startRig();
    const a = await rig.joinA();

    const result = await a.adapter.invokeTool(
      "tools.message-board.tombstone",
      { board_id: rig.boardId },
    );

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.details?.wire_code).toBe("op_unsupported");
    }
    rig.hub.close();
  });

  it("shares one paged history between content and membership events", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const b = await rig.joinB();
    await a.post("content next to membership");
    rig.log.append({
      kind: "tombstone",
      board_id: rig.boardId,
      author_peer_id: b.peerId,
      ts: new Date().toISOString(),
    });

    const page = await b.history(0, 500);
    const kinds = page.messages.map((event) => event.kind);
    expect(kinds.filter((kind) => kind === "join")).toHaveLength(2);
    expect(kinds).toContain("message");
    expect(kinds).toContain("tombstone");
    expect(page.messages.map((event) => event.message_seq)).toEqual(
      [...page.messages.map((event) => event.message_seq)].sort((x, y) => x - y),
    );

    rig.hub.close();
    const afterClose = rig.log.page(rig.boardId, 0, 500);
    expect(afterClose.messages.map((event) => event.kind)).toContain("leave");
  });
});
