/**
 * Thin session helper (per-session core state, AD-P0-3).
 *
 * Holds the per-direction sequence counters, `session_id`,
 * `negotiated_capabilities`, and the two session peer ids bound to the
 * authenticated hellos (see `.agents/specs/connect/spoke-connect.md`
 * contract §Session-core state machine: Established ⇒
 * outbound counter = 0, inbound expected = 0). This is the optional thin
 * helper, not a full `Disconnected→…→Closed` state-machine class — the
 * guards it wraps (sequence, dispatch gate) are the pure core port; the
 * transport layer owns dialing and stream lifecycle.
 *
 * `negotiatedCapabilities` implements the spec's "agreed subset": the
 * intersection of both hosts' manifest `capabilities[]` (which naturally
 * includes `spoke-connect` only when both declare it).
 */

import {
  CAPABILITY_SPOKE_CONNECT,
  dispatchAllowed as coreDispatchAllowed,
} from "./dispatch.js";
import { CoreError } from "./error.js";
import { InboundSequence, OutboundSequence } from "./sequence.js";

/** Intersection (agreed subset) of two hosts' capability lists, in local order. */
export function negotiatedCapabilities(
  local: readonly string[],
  remote: readonly string[],
): string[] {
  const remoteSet = new Set(remote);
  return local.filter((capability) => remoteSet.has(capability));
}

/**
 * The agreed subset a session may be opened with: `negotiatedCapabilities`
 * narrowed to a non-empty tuple, so a snapshot cannot sign an empty set.
 * An empty intersection means the hosts agree on nothing — fail the
 * handshake instead of inventing a capability neither side declared.
 */
export function requireNegotiatedCapabilities(
  local: readonly string[],
  remote: readonly string[],
): [string, ...string[]] {
  const [first, ...rest] = negotiatedCapabilities(local, remote);
  if (first === undefined) {
    throw new CoreError(
      "handshake_failed",
      "negotiated capabilities empty: local and remote manifests share no capability",
    );
  }
  return [first, ...rest];
}

/**
 * The signed snapshot set a dialer may bind: non-empty and a subset of its
 * own computed intersection. Returns the signed set so the caller binds the
 * peer's value instead of recomputing it.
 */
export function requireSignedNegotiatedCapabilities(
  signed: readonly string[],
  local: readonly string[],
  remote: readonly string[],
): [string, ...string[]] {
  const [first, ...rest] = signed;
  if (first === undefined) {
    throw new CoreError(
      "handshake_failed",
      "signed negotiated capabilities empty",
    );
  }
  const agreed = new Set(negotiatedCapabilities(local, remote));
  for (const capability of signed) {
    if (!agreed.has(capability)) {
      throw new CoreError(
        "handshake_failed",
        `signed capability ${capability} was not negotiated`,
      );
    }
  }
  if (
    local.includes(CAPABILITY_SPOKE_CONNECT) &&
    remote.includes(CAPABILITY_SPOKE_CONNECT) &&
    !signed.includes(CAPABILITY_SPOKE_CONNECT)
  ) {
    throw new CoreError(
      "handshake_failed",
      "signed capability set omits spoke-connect declared by both peers",
    );
  }
  return [first, ...rest];
}

export interface SessionOptions {
  session_id: string;
  initiator_peer_id: string;
  responder_peer_id: string;
  negotiated_capabilities: readonly string[];
}

/** Per-session core state: counters, session id, negotiated capabilities, peer ids. */
export class Session {
  readonly session_id: string;
  readonly initiator_peer_id: string;
  readonly responder_peer_id: string;
  readonly negotiated_capabilities: readonly string[];

  private readonly outbound: OutboundSequence;
  private readonly inbound: InboundSequence;

  constructor(options: SessionOptions) {
    this.session_id = options.session_id;
    this.initiator_peer_id = options.initiator_peer_id;
    this.responder_peer_id = options.responder_peer_id;
    this.negotiated_capabilities = options.negotiated_capabilities;
    this.outbound = new OutboundSequence();
    this.inbound = new InboundSequence();
  }

  get nextOutboundSequence(): number {
    return this.outbound.next();
  }

  get nextExpectedInboundSequence(): number {
    return this.inbound.nextExpected();
  }

  allocateOutboundSequence(): number {
    return this.outbound.allocate();
  }

  acceptInboundSequence(sequence: number): void {
    this.inbound.advance(sequence);
  }

  /**
   * Validate an inbound invoke sequence against the next expected one
   * WITHOUT advancing the expectation (auth-before-advance — envelope-auth
   * contract §7 amendment: the wire position is checked at acceptance, but
   * the counter only advances after envelope-auth verify passes). Throws
   * `inbound_sequence_mismatch` on mismatch and leaves the expectation
   * unchanged, exactly like `acceptInboundSequence`.
   */
  peekInboundSequence(sequence: number): void {
    this.inbound.peek(sequence);
  }

  dispatchAllowed(op: string): boolean {
    return coreDispatchAllowed(op, this.negotiated_capabilities);
  }
}
