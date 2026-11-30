/**
 * Reference member: dials the hub with `RemoteAdapter`, registers the
 * `deliver` handler into a local inbox, and reads missed ranges through paged
 * `history`. `sync()` persists its `message_seq` cursor in memory, so it
 * resumes where the previous session stopped and never re-reads.
 */

import type { HostCapabilityManifest } from "@42ch/spoke-schemas";
import {
  derivePeerIdFromEd25519Pubkey,
  getPublicKeyEd25519,
} from "@42ch/spoke-connect";
import {
  connectRemoteAdapter,
  type RemoteAdapter,
  type Transport,
} from "@42ch/spoke-connect/remote";
import {
  SpokeRejectCode,
  spokeOk,
  spokeReject,
  type SpokeReject,
  type SpokeResult,
} from "@42ch/spoke-operations";

import {
  DELIVER_OP,
  HISTORY_OP,
  POST_OP,
  type BoardEvent,
  type DeliverRequest,
  type HistoryResult,
  type PostRequest,
  type PostResult,
} from "./protocol.js";
import { signBoardMessage, verifyBoardMessage } from "./signature.js";

export interface JoinBoardOptions {
  boardId: string;
  transport: Transport;
  seed: Uint8Array;
  manifest: HostCapabilityManifest;
  remotePubkey: Uint8Array;
  allowlist: readonly string[];
  /** Resume the read cursor from a previous session (default: nothing read yet). */
  sinceSeq?: number;
}

export interface BoardMember {
  peerId: string;
  /** The established session — exposed for raw ops the member API does not wrap. */
  adapter: RemoteAdapter;
  /** Records pushed by the hub's `deliver` reverse invokes, in arrival order. */
  inbox: BoardEvent[];
  /** Highest `message_seq` this member has read; survives into a new session. */
  readonly cursor: number;
  /** Sign and post `body`; resolves with the hub-assigned `message_seq`. */
  post(body: string): Promise<number>;
  /** One page ordered by `message_seq`, after `sinceSeq` (default: nothing read yet). */
  history(sinceSeq?: number, limit?: number): Promise<HistoryResult>;
  /** Page `history` from the persisted cursor until `has_more` is false. */
  sync(): Promise<BoardEvent[]>;
  close(): void;
}

function boardError(op: string, result: SpokeReject): Error {
  return new Error(`${op} rejected: ${result.code} ${result.message}`);
}

/**
 * Author authenticity is a reader obligation: a hub-authenticated envelope only
 * proves the hub sent it. Membership and tombstone events carry no author
 * signature, so a member trusts them only as hub log positions.
 */
async function authorAuthentic(event: BoardEvent): Promise<boolean> {
  if (event.kind !== "message") {
    return true;
  }
  if (
    typeof event.board_id !== "string" ||
    typeof event.client_message_id !== "string" ||
    typeof event.author_peer_id !== "string" ||
    typeof event.body !== "string" ||
    typeof event.ts !== "string" ||
    typeof event.author_sig !== "string"
  ) {
    return false;
  }
  return verifyBoardMessage(
    {
      board_id: event.board_id,
      client_message_id: event.client_message_id,
      author_peer_id: event.author_peer_id,
      body: event.body,
      ts: event.ts,
    },
    event.author_sig,
  );
}

export async function joinBoard(options: JoinBoardOptions): Promise<BoardMember> {
  const adapter = await connectRemoteAdapter({
    transport: options.transport,
    localIdentity: { seed: options.seed },
    localManifest: options.manifest,
    remotePubkey: options.remotePubkey,
    allowlist: options.allowlist,
  });
  const peerId = derivePeerIdFromEd25519Pubkey(
    getPublicKeyEd25519(options.seed),
  );
  const inbox: BoardEvent[] = [];
  let cursor = options.sinceSeq ?? 0;

  adapter.registerToolHandler(
    DELIVER_OP,
    async (args): Promise<SpokeResult<unknown>> => {
      const request = args as unknown as DeliverRequest;
      if (typeof request?.message?.message_seq !== "number") {
        return spokeReject(
          SpokeRejectCode.INVALID_INPUT,
          "deliver payload carries no message record",
        );
      }
      if (request.message.board_id !== options.boardId) {
        return spokeReject(
          SpokeRejectCode.INVALID_INPUT,
          `delivered record belongs to board ${String(request.message.board_id)}, not ${options.boardId}`,
        );
      }
      if (!(await authorAuthentic(request.message))) {
        return spokeReject(
          SpokeRejectCode.INVALID_INPUT,
          "delivered record author signature does not verify",
        );
      }
      inbox.push(request.message);
      return spokeOk({ ack: true });
    },
  );

  const history = async (
    sinceSeq = cursor,
    limit?: number,
  ): Promise<HistoryResult> => {
    const result = await adapter.invokeTool(HISTORY_OP, {
      board_id: options.boardId,
      since_seq: sinceSeq,
      ...(limit !== undefined ? { limit } : {}),
    });
    if (!result.ok) {
      throw boardError(HISTORY_OP, result);
    }
    const page = result.value as HistoryResult;
    for (const event of page.messages) {
      if (event.board_id !== options.boardId) {
        throw new Error(
          `${HISTORY_OP} returned a record from board ${String(event.board_id)}, not ${options.boardId}`,
        );
      }
      if (!(await authorAuthentic(event))) {
        throw new Error(
          `${HISTORY_OP} returned a record whose author signature does not verify`,
        );
      }
    }
    return page;
  };

  return {
    peerId,
    adapter,
    inbox,
    get cursor(): number {
      return cursor;
    },
    history,
    async post(body: string): Promise<number> {
      const fields = {
        board_id: options.boardId,
        client_message_id: globalThis.crypto.randomUUID(),
        author_peer_id: peerId,
        body,
        ts: new Date().toISOString(),
      };
      const author_sig = await signBoardMessage(options.seed, fields);
      const result = await adapter.invokeTool(POST_OP, {
        board_id: fields.board_id,
        client_message_id: fields.client_message_id,
        body: fields.body,
        ts: fields.ts,
        author_sig,
      } satisfies PostRequest);
      if (!result.ok) {
        throw boardError(POST_OP, result);
      }
      return (result.value as PostResult).message_seq;
    },
    async sync(): Promise<BoardEvent[]> {
      const fetched: BoardEvent[] = [];
      // Commit the shared cursor only once the whole batch is ready to return,
      // so a failed page leaves the caller's retry reading from the old mark.
      let since = cursor;
      for (;;) {
        const page = await history(since);
        fetched.push(...page.messages);
        since = page.next_seq;
        if (!page.has_more || page.messages.length === 0) {
          // Overlapping syncs can finish out of order; never lower the mark.
          cursor = Math.max(cursor, since);
          return fetched;
        }
      }
    },
    close(): void {
      adapter.close();
    },
  };
}
