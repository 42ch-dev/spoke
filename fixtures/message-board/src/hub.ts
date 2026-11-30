/**
 * Reference hub: one `connectResponder` per admitted member, all sharing one
 * `MessageLog`. Each member owns a two-party session with the hub, so the hub
 * is the single point that assigns `message_seq` (the board's total order) and
 * fans every accepted record out with a reverse `deliver` invoke.
 *
 * Membership is constructor-static (ADR: `allowlist` and `peerKeys` are fixed
 * at construction), so the hub appends one `join` event per member up front
 * and one `leave` event per member on close — membership changes share the
 * content log and every backfilled page explains the board's own state.
 */

import type { HostCapabilityManifest } from "@42ch/spoke-schemas";
import { ed25519PubkeyFromPeerId } from "@42ch/spoke-connect";
import {
  connectResponder,
  type ConnectResponder,
  type ToolHandler,
  type Transport,
} from "@42ch/spoke-connect/remote";
import {
  SpokeRejectCode,
  spokeOk,
  spokeReject,
} from "@42ch/spoke-operations";

import type { MessageLog } from "./log.js";
import {
  DELIVER_OP,
  HISTORY_OP,
  POST_OP,
  type BoardEvent,
  type DeliverRequest,
  type HistoryRequest,
  type PostRequest,
} from "./protocol.js";
import { verifyBoardMessage } from "./signature.js";

export interface HubMember {
  transport: Transport;
  seed: Uint8Array;
  manifest: HostCapabilityManifest;
  /** The exact `peer_id` this responder admits (invitation-based allowlist). */
  peerId: string;
}

export interface StartHubOptions {
  boardId: string;
  log: MessageLog;
  members: HubMember[];
}

export interface Hub {
  /** Append `leave` for every member, then close every responder. */
  close(): void;
  log: MessageLog;
  peers: ConnectResponder[];
}

export async function startHub(options: StartHubOptions): Promise<Hub> {
  const { boardId, log, members } = options;
  const peers: ConnectResponder[] = [];
  const now = (): string => new Date().toISOString();

  const deliver = async (message: BoardEvent): Promise<void> => {
    // Delivery is push-as-acceleration: an offline member's waiter fails, the
    // log keeps the record, and the member backfills it through history.
    await Promise.allSettled(
      peers.map(
        (peer) =>
          peer.invokeTool(DELIVER_OP, {
            message,
          } satisfies DeliverRequest),
      ),
    );
  };

  const postHandler = (peerId: string): ToolHandler => async (args) => {
    const request = args as unknown as PostRequest;
    if (request.board_id !== boardId) {
      return spokeReject(SpokeRejectCode.INVALID_INPUT, `board_id ${String(request.board_id)} is not this board`);
    }
    if (
      typeof request.client_message_id !== "string" ||
      typeof request.body !== "string" ||
      typeof request.ts !== "string" ||
      typeof request.author_sig !== "string"
    ) {
      return spokeReject(SpokeRejectCode.INVALID_INPUT, "post fields must be strings");
    }
    const fields = {
      board_id: boardId,
      client_message_id: request.client_message_id,
      author_peer_id: peerId,
      body: request.body,
      ts: request.ts,
    };
    if (!(await verifyBoardMessage(fields, request.author_sig))) {
      return spokeReject(SpokeRejectCode.INVALID_INPUT, "author signature does not verify");
    }
    const message_seq = log.append({
      kind: "message",
      ...fields,
      author_sig: request.author_sig,
    });
    // Fan-out is best effort: awaiting it would let a silent member hold the
    // poster's ack past its invoke timeout even though the record is saved.
    void deliver({
      kind: "message",
      ...fields,
      author_sig: request.author_sig,
      message_seq,
    });
    return spokeOk({ message_seq });
  };

  const historyHandler: ToolHandler = async (args) => {
    const request = args as unknown as HistoryRequest;
    if (request.board_id !== boardId) {
      return spokeReject(SpokeRejectCode.INVALID_INPUT, `board_id ${String(request.board_id)} is not this board`);
    }
    const sinceSeq = typeof request.since_seq === "number" ? request.since_seq : 0;
    const limit = typeof request.limit === "number" ? request.limit : undefined;
    return spokeOk(log.page(boardId, sinceSeq, limit));
  };

  const memberPubkeys = members.map((member) => {
    const pubkey = ed25519PubkeyFromPeerId(member.peerId);
    if (pubkey === undefined) {
      throw new Error(`hub member peer_id ${member.peerId} is not an Ed25519 peer id`);
    }
    return pubkey;
  });

  try {
    for (const [index, member] of members.entries()) {
      peers.push(
        await connectResponder({
          transport: member.transport,
          identity: { seed: member.seed },
          manifest: member.manifest,
          allowlist: [member.peerId],
          peerKeys: { [member.peerId]: memberPubkeys[index] },
        }),
      );
    }
  } catch (error) {
    for (const peer of peers) {
      peer.close();
    }
    throw error;
  }

  for (const member of members) {
    log.append({
      kind: "join",
      board_id: boardId,
      author_peer_id: member.peerId,
      ts: now(),
    });
  }

  // Handlers land last: until every responder exists and the joins are
  // recorded, a board op answers `op_unsupported`, so a half-started hub
  // cannot append a post that a later failure would not roll back.
  for (const [index, peer] of peers.entries()) {
    peer.registerToolHandler(POST_OP, postHandler(members[index].peerId));
    peer.registerToolHandler(HISTORY_OP, historyHandler);
  }

  return {
    log,
    peers,
    close(): void {
      for (const member of members) {
        log.append({
          kind: "leave",
          board_id: boardId,
          author_peer_id: member.peerId,
          ts: now(),
        });
      }
      for (const peer of peers) {
        peer.close();
      }
    },
  };
}
