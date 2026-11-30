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
import { signBoardMessage } from "./signature.js";

export interface JoinBoardOptions {
  boardId: string;
  transport: Transport;
  seed: Uint8Array;
  manifest: HostCapabilityManifest;
  remotePubkey: Uint8Array;
  allowlist: readonly string[];
}

export interface BoardMember {
  peerId: string;
  /** The established session — exposed for raw ops the member API does not wrap. */
  adapter: RemoteAdapter;
  /** Records pushed by the hub's `deliver` reverse invokes, in arrival order. */
  inbox: BoardEvent[];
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
  let cursor = 0;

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
    return result.value as HistoryResult;
  };

  return {
    peerId,
    adapter,
    inbox,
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
        ...fields,
        author_sig,
      } satisfies PostRequest);
      if (!result.ok) {
        throw boardError(POST_OP, result);
      }
      return (result.value as PostResult).message_seq;
    },
    async sync(): Promise<BoardEvent[]> {
      const fetched: BoardEvent[] = [];
      for (;;) {
        const page = await history();
        fetched.push(...page.messages);
        cursor = page.next_seq;
        if (!page.has_more || page.messages.length === 0) {
          return fetched;
        }
      }
    },
    close(): void {
      adapter.close();
    },
  };
}
