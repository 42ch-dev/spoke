import { describe, expect, it, vi } from "vitest";

import type { HostCapabilityManifest } from "@42ch/spoke-schemas";
import {
  derivePeerIdFromEd25519Pubkey,
  getPublicKeyEd25519,
} from "@42ch/spoke-connect";
import {
  ConnectResponder,
  loopbackTransportPair,
  type EnvelopeBytes,
  type Transport,
} from "@42ch/spoke-connect/remote";

import { MessageLog } from "../src/log.js";
import { startHub, type Hub } from "../src/hub.js";
import { joinBoard, type BoardMember } from "../src/member.js";
import {
  BOARD_CAPABILITIES,
  DELIVER_OP,
  HISTORY_OP,
  POST_OP,
  boardManifest,
  type BoardEvent,
  type DeliverRequest,
} from "../src/protocol.js";
import { signBoardMessage } from "../src/signature.js";

const BOARD_ID = "board-harbor";

function seed(base: number): Uint8Array {
  return Uint8Array.from({ length: 32 }, (_, i) => base + i);
}

function peerIdOf(keySeed: Uint8Array): string {
  return derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(keySeed));
}

function sequence(count: number): number[] {
  return Array.from({ length: count }, (_, i) => i + 1);
}

interface ScriptedLink {
  online: boolean;
  /** Accept sends but never resolve them (an established peer that went silent). */
  silent: boolean;
  /** Drop the Nth send issued after this call (one-shot). */
  failAfter(n: number): void;
  transport: Transport;
}

/** A loopback end whose sends can be failed or dropped on demand. */
function scriptedTransport(inner: Transport): ScriptedLink {
  let sends = 0;
  let failAt = -1;
  const link: ScriptedLink = {
    online: true,
    silent: false,
    failAfter(n: number): void {
      failAt = sends + n;
    },
    transport: {
      async send(bytes: EnvelopeBytes): Promise<void> {
        if (link.silent) {
          return new Promise<void>(() => {});
        }
        sends += 1;
        if (!link.online) {
          throw new Error("link is offline");
        }
        if (sends === failAt) {
          failAt = -1;
          throw new Error("simulated send failure");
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
  hubPeerId: string;
  linkB: ScriptedLink;
  memberB: ScriptedLink;
  joinA(): Promise<BoardMember>;
  joinB(sinceSeq?: number): Promise<BoardMember>;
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
  const linkB = scriptedTransport(pairB.server);
  const memberB = scriptedTransport(pairB.client);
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
    sinceSeq?: number,
    manifest: HostCapabilityManifest = boardManifest(hostId, BOARD_CAPABILITIES),
  ): Promise<BoardMember> =>
    joinBoard({
      boardId: BOARD_ID,
      transport,
      seed: memberSeed,
      manifest,
      remotePubkey: hubPubkey,
      allowlist: [hubPeerId],
      ...(sinceSeq !== undefined ? { sinceSeq } : {}),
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
    hubPeerId,
    linkB,
    memberB,
    joinA: () => join(pairA.client, seedA, "board-member-a"),
    joinB: (sinceSeq?: number) =>
      join(memberB.transport, seedB, "board-member-b", sinceSeq),
  };
}

describe("message board over connect tools.* ops", () => {
  it("backfills the complete earlier history for a late joiner across pages", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const bodies = Array.from({ length: 101 }, (_, i) => `m-${i}`);
    for (const body of bodies) {
      await a.post(body);
    }

    const b = await rig.joinB();
    const firstPage = await b.history(0, 1);
    expect(firstPage.messages).toHaveLength(1);
    expect(firstPage.has_more).toBe(true);

    // Two join events plus 101 messages span two default-size pages.
    const backfilled = await b.sync();
    expect(backfilled.map((event) => event.message_seq)).toEqual(sequence(103));
    expect(
      backfilled
        .filter((event) => event.kind === "message")
        .map((event) => event.body),
    ).toEqual(bodies);
    expect(backfilled.filter((event) => event.kind === "join")).toHaveLength(2);
    expect(b.cursor).toBe(103);
    rig.hub.close();
  }, 20_000);

  it("does not advance the cursor past a failed page and returns those records on retry", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const b = await rig.joinB();
    const bodies = Array.from({ length: 101 }, (_, i) => `p-${i}`);
    for (const body of bodies) {
      await a.post(body);
    }

    // Drop the hub's second-page response: that invoke times out, so the batch
    // is refused and the shared cursor must stay at its starting mark.
    rig.linkB.failAfter(2);
    await expect(b.sync()).rejects.toThrow();
    expect(b.cursor).toBe(0);

    const recovered = await b.sync();
    expect(recovered.map((event) => event.message_seq)).toEqual(sequence(103));
    expect(
      recovered
        .filter((event) => event.kind === "message")
        .map((event) => event.body),
    ).toEqual(bodies);
    rig.hub.close();
  }, 20_000);

  it("resumes a fresh member from a supplied cursor after a hub restart", async () => {
    const seedHub = seed(0x01);
    const seedA = seed(0x40);
    const hubPubkey = getPublicKeyEd25519(seedHub);
    const hubPeerId = derivePeerIdFromEd25519Pubkey(hubPubkey);
    const memberPeerId = peerIdOf(seedA);
    const hubManifest = boardManifest("board-hub", BOARD_CAPABILITIES);
    const memberManifest = boardManifest("board-member-a", BOARD_CAPABILITIES);
    const log = new MessageLog();

    const firstPair = loopbackTransportPair();
    const firstHub = await startHub({
      boardId: BOARD_ID,
      log,
      members: [
        {
          transport: firstPair.server,
          seed: seedHub,
          manifest: hubManifest,
          peerId: memberPeerId,
        },
      ],
    });
    const first = await joinBoard({
      boardId: BOARD_ID,
      transport: firstPair.client,
      seed: seedA,
      manifest: memberManifest,
      remotePubkey: hubPubkey,
      allowlist: [hubPeerId],
    });
    await first.post("before the restart");
    const before = await first.sync();
    expect(before.map((event) => event.body)).toContain("before the restart");
    const resumedAt = first.cursor;
    expect(resumedAt).toBe(2);
    firstHub.close();
    first.close();

    const secondPair = loopbackTransportPair();
    const secondHub = await startHub({
      boardId: BOARD_ID,
      log,
      members: [
        {
          transport: secondPair.server,
          seed: seedHub,
          manifest: hubManifest,
          peerId: memberPeerId,
        },
      ],
    });
    const resumed = await joinBoard({
      boardId: BOARD_ID,
      transport: secondPair.client,
      seed: seedA,
      manifest: memberManifest,
      remotePubkey: hubPubkey,
      allowlist: [hubPeerId],
      sinceSeq: resumedAt,
    });

    expect(resumed.cursor).toBe(resumedAt);
    const caughtUp = await resumed.sync();
    expect(caughtUp.every((event) => event.message_seq > resumedAt)).toBe(true);
    expect(caughtUp.map((event) => event.body)).not.toContain("before the restart");
    // The hub's shutdown leave reaches the member through wire history.
    expect(caughtUp.map((event) => event.kind)).toContain("leave");

    await resumed.post("after the restart");
    const newer = await resumed.sync();
    expect(newer.map((event) => event.body)).toEqual(["after the restart"]);
    secondHub.close();
  });

  it("rejects a delivered or replayed record whose author signature does not verify", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const ts = new Date().toISOString();
    const author_sig = await signBoardMessage(rig.seedA, {
      board_id: rig.boardId,
      client_message_id: "forged-client-id",
      author_peer_id: rig.peerIdA,
      body: "a different body",
      ts,
    });
    const forged: BoardEvent = {
      kind: "message",
      board_id: rig.boardId,
      message_seq: 999,
      author_peer_id: rig.peerIdA,
      client_message_id: "forged-client-id",
      body: "tampered body",
      ts,
      author_sig,
    };

    const before = a.inbox.length;
    const delivery = await rig.hub.peers[0].invokeTool(DELIVER_OP, {
      message: forged,
    } satisfies DeliverRequest);
    expect(delivery.ok).toBe(false);
    expect(a.inbox).toHaveLength(before);

    rig.log.append(forged);
    await expect(a.history(0, 500)).rejects.toThrow(/signature/);
    rig.hub.close();
  });

  it("keeps the log when a delivery fails and backfills on sync", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const b = await rig.joinB();

    rig.linkB.online = false;
    const posted = await a.post("sent while b was offline");
    const saved = await a.history(0, 500);
    expect(
      saved.messages.find((event) => event.body === "sent while b was offline")
        ?.message_seq,
    ).toBe(posted);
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

  it("advertises the post ABI without the wire author field", () => {
    const manifest = boardManifest("board-hub", BOARD_CAPABILITIES);
    const post = manifest.tools?.find((tool) => tool.capability_id === POST_OP);
    const input = post?.input as unknown as {
      additionalProperties: boolean;
      required: string[];
      properties: Record<string, unknown>;
    };
    expect(input.additionalProperties).toBe(false);
    expect(input.required).toEqual([
      "board_id",
      "client_message_id",
      "body",
      "ts",
      "author_sig",
    ]);
    expect(Object.keys(input.properties)).toEqual([
      "board_id",
      "client_message_id",
      "body",
      "ts",
      "author_sig",
    ]);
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

  it("refuses a record from another board on both read paths", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const ts = new Date().toISOString();
    const fields = {
      board_id: "board-other",
      client_message_id: "foreign-client-id",
      author_peer_id: rig.peerIdA,
      body: "foreign body",
      ts,
    };
    const foreign: BoardEvent = {
      kind: "message",
      ...fields,
      message_seq: 999,
      author_sig: await signBoardMessage(rig.seedA, fields),
    };

    const before = a.inbox.length;
    const delivery = await rig.hub.peers[0].invokeTool(DELIVER_OP, {
      message: foreign,
    } satisfies DeliverRequest);
    expect(delivery.ok).toBe(false);
    expect(a.inbox).toHaveLength(before);

    vi.spyOn(rig.log, "page").mockReturnValueOnce({
      messages: [foreign],
      next_seq: foreign.message_seq,
      has_more: false,
    });
    await expect(a.history(0, 500)).rejects.toThrow(/board/);
    rig.hub.close();
  });

  it("acknowledges a saved post without waiting for a silent member", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    await rig.joinB();
    rig.linkB.silent = true;

    const started = Date.now();
    const text = "saved while b is silent";
    const posted = await a.post(text);
    expect(Date.now() - started).toBeLessThan(2000);

    const page = await a.history(0, 500);
    expect(
      page.messages.find((event) => event.body === text)?.message_seq,
    ).toBe(posted);
    rig.linkB.silent = false;
    rig.hub.close();
  }, 15_000);

  it("keeps the cursor monotonic when syncs overlap", async () => {
    const rig = await startRig();
    const a = await rig.joinA();
    const b = await rig.joinB();
    await a.post("older");

    const invoke = b.adapter.invokeTool.bind(b.adapter);
    let release: () => void = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    let firstPageReady: () => void = () => {};
    const firstPage = new Promise<void>((resolve) => {
      firstPageReady = resolve;
    });
    let historyCalls = 0;
    vi.spyOn(b.adapter, "invokeTool").mockImplementation(
      async (capabilityId, args) => {
        if (capabilityId !== HISTORY_OP) {
          return invoke(capabilityId, args);
        }
        historyCalls += 1;
        const result = await invoke(capabilityId, args);
        if (historyCalls === 1) {
          firstPageReady();
          await held;
        }
        return result;
      },
    );

    const older = b.sync();
    await firstPage;
    await a.post("newer");
    const newerSeq = rig.log
      .page(rig.boardId, 0, 500)
      .messages.at(-1)?.message_seq;
    await b.sync();
    expect(b.cursor).toBe(newerSeq);
    release();
    await older;
    expect(b.cursor).toBe(newerSeq);
    rig.hub.close();
  });

  it("rejects an invalid member peer id before touching the log", async () => {
    const seedHub = seed(0x01);
    const hubManifest = boardManifest("board-hub", BOARD_CAPABILITIES);
    const log = new MessageLog();

    await expect(
      startHub({
        boardId: BOARD_ID,
        log,
        members: [
          {
            transport: loopbackTransportPair().server,
            seed: seedHub,
            manifest: hubManifest,
            peerId: "not-an-ed25519-peer",
          },
        ],
      }),
    ).rejects.toThrow(/peer id/);
    expect(log.page(BOARD_ID, 0, 500).messages).toHaveLength(0);
  });

  it("denies a board op on an early responder while a later member is still initializing", async () => {
    const seedHub = seed(0x01);
    const seedA = seed(0x40);
    const hubPubkey = getPublicKeyEd25519(seedHub);
    const hubPeerId = derivePeerIdFromEd25519Pubkey(hubPubkey);
    const hubManifest = boardManifest("board-hub", BOARD_CAPABILITIES);
    const pairA = loopbackTransportPair();
    const log = new MessageLog();

    // Hold the second responder's creation open so startup is observed in its
    // partially-initialized state, then fail it.
    const realConnect = ConnectResponder.connect.bind(ConnectResponder);
    let connectCalls = 0;
    let secondStarted: () => void = () => {};
    let failSecond: (error: Error) => void = () => {};
    // ES2022 target: Promise.withResolvers is unavailable.
    const secondGate = new Promise<void>((resolve) => {
      secondStarted = resolve;
    });
    const secondFailure = new Promise<never>((_, reject) => {
      failSecond = reject;
    });
    const connectSpy = vi
      .spyOn(ConnectResponder, "connect")
      .mockImplementation(async (options) => {
        connectCalls += 1;
        if (connectCalls === 2) {
          secondStarted();
          return secondFailure;
        }
        return realConnect(options);
      });

    try {
      const startup = startHub({
        boardId: BOARD_ID,
        log,
        members: [
          {
            transport: pairA.server,
            seed: seedHub,
            manifest: hubManifest,
            peerId: peerIdOf(seedA),
          },
          {
            transport: loopbackTransportPair().server,
            seed: seedHub,
            manifest: hubManifest,
            peerId: peerIdOf(seed(0x80)),
          },
        ],
      });
      await secondGate;

      // The first responder already exists and admits its invited member.
      const a = await joinBoard({
        boardId: BOARD_ID,
        transport: pairA.client,
        seed: seedA,
        manifest: boardManifest("board-member-a", BOARD_CAPABILITIES),
        remotePubkey: hubPubkey,
        allowlist: [hubPeerId],
      });
      const fields = {
        board_id: BOARD_ID,
        client_message_id: "early-client-id",
        author_peer_id: a.peerId,
        body: "posted before startup finished",
        ts: new Date().toISOString(),
      };
      const author_sig = await signBoardMessage(seedA, fields);

      try {
        const result = await a.adapter.invokeTool(POST_OP, {
          ...fields,
          author_sig,
        });
        expect(result.ok).toBe(false);
        if (!result.ok) {
          expect(result.details?.wire_code).toBe("op_unsupported");
        }
      } finally {
        failSecond(new Error("member b initialization failed"));
        await expect(startup).rejects.toThrow(
          "member b initialization failed",
        );
      }

      // No join records were appended and the early responder was closed.
      expect(log.page(BOARD_ID, 0, 500).messages).toHaveLength(0);
      a.close();
    } finally {
      connectSpy.mockRestore();
    }
  });

  it("closes already-created responders when startup fails", async () => {
    const seedHub = seed(0x01);
    const hubManifest = boardManifest("board-hub", BOARD_CAPABILITIES);
    const firstPair = loopbackTransportPair();
    const log = new MessageLog();

    await expect(
      startHub({
        boardId: BOARD_ID,
        log,
        members: [
          {
            transport: firstPair.server,
            seed: seedHub,
            manifest: hubManifest,
            peerId: peerIdOf(seed(0x40)),
          },
          {
            transport: loopbackTransportPair().server,
            seed: seed(0x01).subarray(0, 31),
            manifest: hubManifest,
            peerId: peerIdOf(seed(0x80)),
          },
        ],
      }),
    ).rejects.toThrow(/32 bytes/);

    expect(log.page(BOARD_ID, 0, 500).messages).toHaveLength(0);
    await expect(
      joinBoard({
        boardId: BOARD_ID,
        transport: firstPair.client,
        seed: seed(0x40),
        manifest: boardManifest("board-member-a", BOARD_CAPABILITIES),
        remotePubkey: getPublicKeyEd25519(seedHub),
        allowlist: [derivePeerIdFromEd25519Pubkey(getPublicKeyEd25519(seedHub))],
      }),
    ).rejects.toThrow();
  });

  it("returns copies so a reader cannot rewrite the log", () => {
    const log = new MessageLog();
    log.append({
      kind: "message",
      board_id: BOARD_ID,
      author_peer_id: "peer-a",
      ts: new Date().toISOString(),
      body: "original",
    });

    const page = log.page(BOARD_ID, 0);
    const record = page.messages[0];
    if (record === undefined) {
      throw new Error("expected one record");
    }
    record.body = "rewritten";
    record.message_seq = 999;

    const reread = log.page(BOARD_ID, 0);
    expect(reread.messages[0]?.body).toBe("original");
    expect(reread.messages[0]?.message_seq).toBe(1);
  });
});
