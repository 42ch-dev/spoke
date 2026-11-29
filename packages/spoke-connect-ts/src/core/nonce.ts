// see docs/reference/connect.md §Signed hello

import { base64UrlEncode } from "../crypto.js";

/**
 * In-memory `(peer_id, nonce)` store of accepted hellos. The composite key
 * uses a NUL separator — peer ids (base58btc) and nonces (base64url/hex)
 * never contain NUL, so the pair is unambiguous.
 */
export class NonceStore {
  private readonly seen = new Set<string>();

  checkAndRecord(peerId: string, nonce: string): boolean {
    const key = `${peerId}\u0000${nonce}`;
    if (this.seen.has(key)) {
      return false;
    }
    this.seen.add(key);
    return true;
  }
}

/**
 * Fresh hello nonce: 16 CSPRNG bytes encoded base64url without padding
 * (22 chars, ≥ the minLength 16 wire floor; ≥128 bits entropy as the spec
 * recommends for generators).
 */
export function generateNonce(): string {
  const bytes = new Uint8Array(16);
  globalThis.crypto.getRandomValues(bytes);
  return base64UrlEncode(bytes);
}
