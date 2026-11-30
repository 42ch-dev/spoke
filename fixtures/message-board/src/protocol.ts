/**
 * Board ABI: the three `tools.message-board.*` ops, their opaque payload
 * shapes, and the hub manifest that declares them (ADR
 * `.agents/adr/implemented/architecture/2026-11-30-connect-group-messaging.md`).
 *
 * A board op needs no core vocabulary row: `tools.<ns>.<tool_id>` is gated on
 * its own exact string, so declaring the descriptor here is the whole wire
 * contract. `message_seq` is hub-assigned after signing and is deliberately
 * absent from the author-signed fields.
 */

import type { HostCapabilityManifest, ToolDescriptor } from "@42ch/spoke-schemas";

export const BOARD_NAMESPACE = "message-board";

export const POST_OP = "tools.message-board.post";
export const HISTORY_OP = "tools.message-board.history";
export const DELIVER_OP = "tools.message-board.deliver";

/**
 * Session capabilities are the both-sided hello intersection, so every peer
 * that posts or pages declares all three ops: the hub must serve post and
 * history on that session, and each member must accept the hub's deliver.
 */
export const BOARD_CAPABILITIES: [string, ...string[]] = [
  POST_OP,
  HISTORY_OP,
  DELIVER_OP,
];

/** One history page holds at most 100 records unless the caller asks for more. */
export const DEFAULT_PAGE_LIMIT = 100;

/** One page never exceeds 500 records — a page is served inside the serve budget. */
export const MAX_PAGE_LIMIT = 500;

/** Content and membership share one append-only log. */
export type BoardEventKind = "message" | "join" | "leave" | "tombstone";

/**
 * One log record. `client_message_id` / `body` / `author_sig` are absent on
 * membership and tombstone events; `ts` is always present.
 */
export interface BoardEvent {
  kind: BoardEventKind;
  board_id: string;
  message_seq: number;
  author_peer_id: string;
  ts: string;
  client_message_id?: string;
  body?: string;
  author_sig?: string;
}

/** A log record before the hub assigns `message_seq`. */
export type BoardEventInput = Omit<BoardEvent, "message_seq">;

/** The author-controlled fields the author signature covers. */
export interface SignedBoardFields {
  board_id: string;
  client_message_id: string;
  author_peer_id: string;
  body: string;
  ts: string;
}

export interface PostRequest {
  board_id: string;
  client_message_id: string;
  body: string;
  ts: string;
  author_sig: string;
}

export interface PostResult {
  message_seq: number;
}

export interface HistoryRequest {
  board_id: string;
  since_seq: number;
  limit?: number;
}

export interface HistoryResult {
  messages: BoardEvent[];
  next_seq: number;
  has_more: boolean;
}

export interface DeliverRequest {
  message: BoardEvent;
}

export interface DeliverResult {
  ack: true;
}

const POST_INPUT = {
  type: "object",
  required: ["board_id", "client_message_id", "body", "ts", "author_sig"],
  properties: {
    board_id: { type: "string" },
    client_message_id: { type: "string" },
    body: { type: "string" },
    ts: { type: "string" },
    author_sig: { type: "string" },
  },
  additionalProperties: false,
} as const;

const POST_OUTPUT = {
  type: "object",
  required: ["message_seq"],
  properties: { message_seq: { type: "integer", minimum: 1 } },
  additionalProperties: false,
} as const;

const HISTORY_INPUT = {
  type: "object",
  required: ["board_id", "since_seq"],
  properties: {
    board_id: { type: "string" },
    since_seq: { type: "integer", minimum: 0 },
    limit: {
      type: "integer",
      minimum: 1,
      maximum: MAX_PAGE_LIMIT,
    },
  },
  additionalProperties: false,
} as const;

const HISTORY_OUTPUT = {
  type: "object",
  required: ["messages", "next_seq", "has_more"],
  properties: {
    messages: { type: "array", items: { type: "object" } },
    next_seq: { type: "integer", minimum: 0 },
    has_more: { type: "boolean" },
  },
  additionalProperties: false,
} as const;

const DELIVER_INPUT = {
  type: "object",
  required: ["message"],
  properties: { message: { type: "object" } },
  additionalProperties: false,
} as const;

const DELIVER_OUTPUT = {
  type: "object",
  required: ["ack"],
  properties: { ack: { const: true } },
  additionalProperties: false,
} as const;

const TOOL_SPECS: Record<
  string,
  Pick<ToolDescriptor, "description" | "input" | "output">
> = {
  [POST_OP]: {
    description:
      "Post a message to the board. The hub verifies author_sig, appends with a hub-assigned message_seq, then fans out deliver.",
    input: { ...POST_INPUT },
    output: { ...POST_OUTPUT },
  },
  [HISTORY_OP]: {
    description:
      "Read one page of the board log ordered by message_seq, resuming after since_seq.",
    input: { ...HISTORY_INPUT },
    output: { ...HISTORY_OUTPUT },
  },
  [DELIVER_OP]: {
    description:
      "Reverse invoke from the hub carrying one appended log record to a member.",
    input: { ...DELIVER_INPUT },
    output: { ...DELIVER_OUTPUT },
  },
};

function toolDescriptor(capabilityId: string): ToolDescriptor | undefined {
  const spec = TOOL_SPECS[capabilityId];
  if (spec === undefined) {
    return undefined;
  }
  return {
    schema_version: 1,
    capability_id: capabilityId,
    op: capabilityId,
    description: spec.description,
    input: spec.input,
    output: spec.output,
  };
}

/**
 * Board host manifest: owns the `message-board` namespace, lists every
 * declared board op in `capabilities[]`, and carries the matching
 * `tools[]` descriptors.
 */
export function boardManifest(
  hostId: string,
  capabilities: [string, ...string[]],
): HostCapabilityManifest {
  const tools: ToolDescriptor[] = [];
  for (const capabilityId of capabilities) {
    const descriptor = toolDescriptor(capabilityId);
    if (descriptor !== undefined) {
      tools.push(descriptor);
    }
  }
  return {
    schema_version: 1,
    host_id: hostId,
    roles: ["assembler"],
    capabilities,
    namespaces: [BOARD_NAMESPACE],
    extensions: {},
    tools,
  };
}
