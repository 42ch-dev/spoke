/**
 * In-memory append-only board log. The hub is the single writer, so the
 * monotonic `message_seq` it assigns is the board's total order and the only
 * cursor that survives a reconnect (connect sequences restart per session).
 */

import {
  DEFAULT_PAGE_LIMIT,
  MAX_PAGE_LIMIT,
  type BoardEvent,
  type BoardEventInput,
  type HistoryResult,
} from "./protocol.js";

export class MessageLog {
  readonly #events: BoardEvent[] = [];
  #nextSeq = 1;

  /** Append one record and return its hub-assigned `message_seq`. */
  append(event: BoardEventInput): number {
    const message_seq = this.#nextSeq++;
    this.#events.push({ ...event, message_seq });
    return message_seq;
  }

  /** One page of `boardId` after `sinceSeq`, ordered by `message_seq`. */
  page(
    boardId: string,
    sinceSeq = 0,
    limit: number = DEFAULT_PAGE_LIMIT,
  ): HistoryResult {
    const requested = Number.isFinite(limit) ? Math.trunc(limit) : DEFAULT_PAGE_LIMIT;
    const size = Math.min(Math.max(1, requested), MAX_PAGE_LIMIT);
    const events = this.#events;
    // Append order is sequence order, so binary-search past the cursor instead
    // of scanning and materializing the whole matching suffix.
    let low = 0;
    let high = events.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (events[mid].message_seq > sinceSeq) {
        high = mid;
      } else {
        low = mid + 1;
      }
    }
    const messages: BoardEvent[] = [];
    let has_more = false;
    for (let i = low; i < events.length; i++) {
      if (events[i].board_id !== boardId) {
        continue;
      }
      if (messages.length === size) {
        has_more = true;
        break;
      }
      messages.push({ ...events[i] });
    }
    return {
      messages,
      next_seq: messages[messages.length - 1]?.message_seq ?? sinceSeq,
      has_more,
    };
  }
}
