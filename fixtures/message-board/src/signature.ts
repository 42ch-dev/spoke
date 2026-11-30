/**
 * Application-layer author signature: RFC 8785 JCS bytes over the fields the
 * author controls before the hub assigns `message_seq`, signed with the same
 * Ed25519 seed as the connect identity. Any reader recovers the key from
 * `author_peer_id`, so authenticity survives a hub that stores or replays the
 * message — the signature is bound to the content, not to one session.
 */

import canonicalize from "canonicalize";
import {
  base64UrlDecode,
  base64UrlEncode,
  ed25519PubkeyFromPeerId,
  signEd25519,
  verifyEd25519,
} from "@42ch/spoke-connect";

import type { SignedBoardFields } from "./protocol.js";

/** JCS UTF-8 bytes the author signature covers: exactly the five signed fields. */
export function boardSigningBytes(fields: SignedBoardFields): Uint8Array {
  const jcs = canonicalize({
    board_id: fields.board_id,
    client_message_id: fields.client_message_id,
    author_peer_id: fields.author_peer_id,
    body: fields.body,
    ts: fields.ts,
  });
  if (jcs === undefined) {
    throw new Error(
      "canonicalize returned undefined — signed board fields are not JSON-serializable",
    );
  }
  return new TextEncoder().encode(jcs);
}

/** Sign the five fields with a raw 32-byte Ed25519 seed; returns base64url. */
export async function signBoardMessage(
  seed: Uint8Array,
  fields: SignedBoardFields,
): Promise<string> {
  return base64UrlEncode(await signEd25519(seed, boardSigningBytes(fields)));
}

/**
 * Verify `authorSig` against the public key derived from
 * `fields.author_peer_id`. A malformed peer id or signature is a failed
 * verification, never a throw — this runs on untrusted wire input.
 */
export async function verifyBoardMessage(
  fields: SignedBoardFields,
  authorSig: string,
): Promise<boolean> {
  try {
    const pubkey = ed25519PubkeyFromPeerId(fields.author_peer_id);
    if (pubkey === undefined) {
      return false;
    }
    return await verifyEd25519(
      pubkey,
      boardSigningBytes(fields),
      base64UrlDecode(authorSig),
    );
  } catch {
    return false;
  }
}
