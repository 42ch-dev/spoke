// see docs/reference/connect.md §Signed hello

import type { ConnectHello, HostCapabilityManifest } from "@42ch/spoke-schemas";

import {
  base64UrlDecode,
  base64UrlEncode,
  getPublicKeyEd25519,
  signEd25519,
  verifyEd25519,
} from "../crypto.js";
import { derivePeerIdFromEd25519Pubkey } from "../identity.js";
import { canonicalHelloBytes } from "../jcs.js";
import { CoreError } from "./error.js";
import { PROTOCOL_VERSION } from "./version.js";

// Closed member sets of the generated `HostCapabilityManifest` schema: the
// Rust decoder is `#[serde(deny_unknown_fields)]` at every closed level.
const HOST_MANIFEST_MEMBERS: Record<string, true> = {
  schema_version: true,
  host_id: true,
  roles: true,
  capabilities: true,
  namespaces: true,
  authority: true,
  extensions: true,
  tools: true,
  module_packs: true,
};
const HOST_AUTHORITY_MEMBERS: Record<string, true> = { scope_key: true };
const HOST_MODULE_PACK_MEMBERS: Record<string, true> = {
  participant: true,
  dyadic: true,
  shared: true,
};
const TOOL_DESCRIPTOR_MEMBERS: Record<string, true> = {
  schema_version: true,
  capability_id: true,
  op: true,
  description: true,
  input: true,
  output: true,
  idempotent: true,
};

function assertClosedMembers(
  value: unknown,
  allowed: Record<string, true>,
  path: string,
): void {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new CoreError("handshake_failed", `hello ${path} must be an object`);
  }
  for (const key of Object.keys(value)) {
    if (allowed[key] !== true) {
      throw new CoreError(
        "handshake_failed",
        `hello ${path} has unknown member ${key}`,
      );
    }
  }
}

function assertClosedHostManifest(host: unknown): void {
  assertClosedMembers(host, HOST_MANIFEST_MEMBERS, "host manifest");
  const manifest = host as Record<string, unknown>;
  if (manifest.authority !== undefined) {
    assertClosedMembers(
      manifest.authority,
      HOST_AUTHORITY_MEMBERS,
      "host manifest authority",
    );
  }
  if (manifest.module_packs !== undefined) {
    assertClosedMembers(
      manifest.module_packs,
      HOST_MODULE_PACK_MEMBERS,
      "host manifest module_packs",
    );
  }
  if (manifest.tools !== undefined) {
    if (!Array.isArray(manifest.tools)) {
      throw new CoreError(
        "handshake_failed",
        "hello host manifest tools must be an array",
      );
    }
    manifest.tools.forEach((tool, index) => {
      assertClosedMembers(
        tool,
        TOOL_DESCRIPTOR_MEMBERS,
        `host manifest tools[${index}]`,
      );
    });
  }
}

function canonicalBytes(
  peerId: string,
  nonce: string,
  host: HostCapabilityManifest,
  peerNonce?: string,
): Uint8Array {
  try {
    return canonicalHelloBytes(peerId, nonce, host, peerNonce);
  } catch (error) {
    throw new CoreError(
      "jcs",
      error instanceof Error ? error.message : String(error),
    );
  }
}

/**
 * Sign a hello with a raw Ed25519 secret key (32-byte seed), producing the
 * full `ConnectHello` wire envelope.
 *
 * `peer_id` is derived from the public key of `secret`; the hello
 * `protocol_version` is the core protocol version. The `nonce` must meet the
 * wire floor (minLength 16) or `invalid_nonce` is thrown.
 *
 * Role: `peerNonce` is `undefined` for the **initiator** hello (4-field
 * signed object — the byte-identical pre-dial-binding path; the wire
 * envelope omits `peer_nonce` entirely) and the initiator's nonce for the
 * **responder** hello (5-field signed object, dial binding).
 */
export async function signHelloEd25519(
  secret: Uint8Array,
  nonce: string,
  manifest: HostCapabilityManifest,
  peerNonce?: string,
): Promise<ConnectHello> {
  if (secret.length !== 32) {
    throw new CoreError("crypto", "secret must be 32 bytes");
  }
  if (nonce.length < 16) {
    throw new CoreError("invalid_nonce", `nonce must be at least 16 characters (got ${nonce.length})`);
  }
  if (peerNonce !== undefined && peerNonce.length < 16) {
    throw new CoreError("invalid_nonce", `peer_nonce must be at least 16 characters (got ${peerNonce.length})`);
  }
  const publicKey = getPublicKeyEd25519(secret);
  const peerId = derivePeerIdFromEd25519Pubkey(publicKey);
  const bytes = canonicalBytes(peerId, nonce, manifest, peerNonce);
  const signature = base64UrlEncode(await signEd25519(secret, bytes));

  return {
    protocol_version: PROTOCOL_VERSION,
    peer_id: peerId,
    nonce,
    ...(peerNonce !== undefined ? { peer_nonce: peerNonce } : {}),
    host: manifest,
    signature,
    extensions: {},
  };
}

/**
 * Verify a received hello against a raw Ed25519 public key (32 bytes).
 *
 * Checks, in order:
 * 1. `protocol_version` equals the core protocol version
 *    (`protocol_version_mismatch` — a mixed-version peer or downgrade
 *    attempt; the dedicated kind, not `handshake_failed`).
 * 2. `nonce` meets the wire floor (minLength 16).
 * 3. The verify key derives `expectedPeerId` — the authenticated remote
 *    peer. A key that derives a different peer id cannot attest that peer's
 *    identity.
 * 4. The claimed `hello.peer_id` equals `expectedPeerId`.
 * 5. The signature verifies over the JCS-canonicalized signed object.
 *
 * Role-aware (dial binding): a hello carrying `peer_nonce` (responder) is
 * verified over the 5-field signed object, and when `expectedPeerNonce` is
 * supplied the initiator asserts the responder's `peer_nonce` equals its own
 * nonce — a replayed responder hello (signed over a different or absent
 * initiator nonce) fails here, which is the cross-restart replay defense.
 * Fail-closed: when `expectedPeerNonce` is supplied (the dial expects a
 * responder), a hello WITHOUT `peer_nonce` is rejected — the mixed-version
 * downgrade (an old responder omits the field) must not bypass the binding.
 * A hello without `peer_nonce` is verified over the 4-field signed object
 * only when no `expectedPeerNonce` is asserted.
 *
 * Allowlist and nonce gates are separate core checks (`allowlist` and
 * `nonce` modules).
 */
export async function verifyHelloEd25519(
  publicKey: Uint8Array,
  expectedPeerId: string,
  hello: ConnectHello,
  expectedPeerNonce?: string,
): Promise<void> {
  assertClosedHostManifest(hello.host);
  if (hello.protocol_version !== PROTOCOL_VERSION) {
    throw new CoreError(
      "protocol_version_mismatch",
      `unsupported protocol_version ${hello.protocol_version} (expected ${PROTOCOL_VERSION})`,
    );
  }
  if (hello.nonce.length < 16) {
    throw new CoreError("invalid_nonce", `hello nonce must be at least 16 characters (got ${hello.nonce.length})`);
  }
  if (hello.peer_nonce !== undefined && hello.peer_nonce.length < 16) {
    throw new CoreError("invalid_nonce", `hello peer_nonce must be at least 16 characters (got ${hello.peer_nonce.length})`);
  }
  if (publicKey.length !== 32) {
    throw new CoreError("crypto", "public key must be 32 bytes");
  }
  const derivedPeerId = derivePeerIdFromEd25519Pubkey(publicKey);
  if (derivedPeerId !== expectedPeerId) {
    throw new CoreError(
      "handshake_failed",
      `public key derives peer id ${derivedPeerId} instead of the authenticated peer ${expectedPeerId}`,
    );
  }
  if (hello.peer_id !== expectedPeerId) {
    throw new CoreError(
      "handshake_failed",
      `hello peer_id ${hello.peer_id} does not match authenticated peer ${expectedPeerId}`,
    );
  }

  let bytes: Uint8Array;
  if (hello.peer_nonce !== undefined) {
    if (
      expectedPeerNonce !== undefined &&
      hello.peer_nonce !== expectedPeerNonce
    ) {
      throw new CoreError(
        "handshake_failed",
        `responder hello peer_nonce does not match the initiator nonce (dial binding)`,
      );
    }
    bytes = canonicalBytes(
      expectedPeerId,
      hello.nonce,
      hello.host,
      hello.peer_nonce,
    );
  } else {
    if (expectedPeerNonce !== undefined) {
      throw new CoreError(
        "handshake_failed",
        "responder hello is missing peer_nonce (dial binding)",
      );
    }
    bytes = canonicalBytes(expectedPeerId, hello.nonce, hello.host);
  }

  let signature: Uint8Array;
  try {
    signature = base64UrlDecode(hello.signature);
  } catch {
    throw new CoreError("invalid_hello_signature");
  }
  if (signature.length !== 64) {
    throw new CoreError("invalid_hello_signature");
  }
  const ok = await verifyEd25519(publicKey, bytes, signature);
  if (!ok) {
    throw new CoreError("invalid_hello_signature");
  }
}
