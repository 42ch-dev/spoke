# @42ch/spoke-connect

SPOKE connect client library (TypeScript) — peer identity derivation, Ed25519 hello signing, RFC 8785 JCS canonicalization, one-JSON-per-message WebSocket framing, and the pure session-core port (sequence, correlation, dispatch gate, nonce store, allowlist).

Published on npm as `@42ch/spoke-connect`; the version tracks the monorepo lockstep SemVer (asserted by `verify:version`, bumped by `release:bump`). The transport is a direct WebSocket ordered reliable stream using plain JSON + WebSocket framing; transport and crypto are dependency-light by design.

## What it provides

- **Identity** — `derivePeerIdFromEd25519Pubkey`: protobuf PublicKey → identity multihash `0x00` → base58btc; the normative formula lives in `.agents/specs/connect/spoke-connect.md` § Identity binding.
- **Crypto** — Ed25519 sign/verify over raw 32-byte keys, WebCrypto primary with an `@noble/ed25519` fallback on the same code path; base64url without padding.
- **JCS** — `canonicalHelloBytes(peerId, nonce, host, peerNonce?)`: RFC 8785 canonicalization of the signed hello object via the pinned `canonicalize` package — `{protocol_version, peer_id, nonce, host}` for the initiator hello (4 fields), plus `peer_nonce` for the responder hello (5 fields, dial binding). Absent optional members are omitted; only present members appear in the canonical object.
- **Session core** (`src/core/`) — behavior port of `crates/spoke-connect/src/core/`: `OutboundSequence` / `InboundSequence` (start 0, exhaustion instead of wrap past `2^53−1`), response correlation (session_id / sequence / request_id echo), op dispatch gate (capability ⊆ negotiated, unknown op fails closed), per-sender `NonceStore`, fail-closed allowlist, thin `Session` helper, `PROTOCOL_VERSION`.
- **Node client** (`src/node/`) — `connectClient({ url, identity, manifest, remotePubkey, allowlist })`: dials a WebSocket, performs the signed hello exchange, validates the session snapshot (peer binding, `initial_sequence` 0), then routes correlated invokes by `request_id` with bounded waits. Node-only because it uses `ws`; the isomorphic `src/` modules stay browser-swappable.
- **Remote surface** (`src/remote/`) — the message-oriented `Transport` seam (one envelope per `send` / `recv`), `RemoteAdapter` + `connectRemoteAdapter` as an async baseline-port proxy, `ConnectResponder` + `connectResponder` for the accept side, `MultiPeerRouter` + `connectMultiPeerRouter` for capability routing, the tool faces, and the in-repo `loopbackTransportPair` for tests.
- **Noise transport** (`src/noise/`) — the opt-in libp2p Noise XX handshake and length-prefixed transport (`NoiseHandshake`, `NoiseTransport`, `createNoiseStaticKeypair`, identity payload helpers).

**Golden-vector parity:** tests assert peer_id / JCS bytes / signature byte-identical to the Rust golden vectors. The golden hello vector has a single cross-language source of truth at `crates/spoke-connect/tests/fixtures/golden-hello.json`; this package loads its registered byte-identical copy (`tests/fixtures/golden-hello.json`) through the thin test-only loader `tests/fixtures/golden.ts` (not part of the package `exports` or npm `files`).

## Install

```bash
pnpm add @42ch/spoke-connect
```

The package exposes four subpaths: `.` (identity, crypto, JCS, framing, session core), `./node` (the Node `connectClient`), `./noise` (Noise XX transport), and `./remote` (`RemoteAdapter`, responder, router). The base subpath carries no `ws` dependency.

## Usage

```ts
import { derivePeerIdFromEd25519Pubkey } from "@42ch/spoke-connect";
import { connectClient } from "@42ch/spoke-connect/node";

const seed = new TextEncoder().encode("..."); // 32-byte Ed25519 seed
const remotePubkey = /* the server's 32-byte Ed25519 public key */;

const client = await connectClient({
  url: "ws://127.0.0.1:8080",
  identity: { seed },
  manifest: {
    capabilities: ["spoke-baseline"],
    extensions: {},
    host_id: "host_primary",
    namespaces: ["toy_world"],
    roles: ["data-store"],
    schema_version: 1,
  },
  remotePubkey,
  allowlist: [derivePeerIdFromEd25519Pubkey(remotePubkey)],
});

const response = await client.invoke("check", { /* op payload */ });
client.close();
```

Core helpers are importable without the client: `signHelloEd25519` / `verifyHelloEd25519`, `OutboundSequence`, `checkResponseCorrelation`, `dispatchAllowed`, `NonceStore`, `isAllowlisted`, `Session` — all from `@42ch/spoke-connect`.

### Remote adapter over a consumer Transport

`RemoteAdapter` is a drop-in async `BaselinePorts` client. The consumer supplies the message transport (WebSocket, IPC, in-memory); `loopbackTransportPair` is the in-repo test pair.

```ts
import {
  connectRemoteAdapter,
  connectResponder,
  connectMultiPeerRouter,
} from "@42ch/spoke-connect/remote";

const adapter = await connectRemoteAdapter({
  transport: clientEnd,
  localIdentity: { seed },
  localManifest: manifest,
  remotePubkey,
  allowlist: [derivePeerIdFromEd25519Pubkey(remotePubkey)],
});

const entries = await adapter.listKnowledgeEntries(scope);
const hydrated = await adapter.hydrateKnowledge(hydrateRequest);
adapter.registerToolHandler("tools.toy_world.roll_dice", async (args) => ({ ok: true, value: await rollDice(args) }));
await adapter.invokeTool("tools.toy_world.roll_dice", { sides: 6 });
adapter.close();

const responder = await connectResponder({
  transport: serverEnd,
  identity: { seed: serverSeed },
  manifest: serverManifest,
  allowlist: [derivePeerIdFromEd25519Pubkey(clientPubkey)],
  peerKeys: { [clientPeerId]: clientPubkey },
  ports: { baseline: baselinePorts },
});

const router = connectMultiPeerRouter({ hostId: "router_primary" });
router.registerPeer(adapter);
const peers = router.listPeers();
```

`connectResponder` accepts optional `ports` (baseline + knowledge faces and the optional service seams); an absent face answers `port.*` with the documented dispatch deny. The router selects a peer by required capability and a deterministic lowest-`peer_id` tie-break. Full contract: [RemoteAdapter over Transport](https://spoke.42ch.dev/how-to/connect-remote-adapter) and [multi-peer routing](https://spoke.42ch.dev/how-to/multi-peer-routing).

### Noise XX transport

```ts
import {
  createNoiseStaticKeypair,
  NoiseHandshake,
} from "@42ch/spoke-connect/noise";

const staticKeyPair = createNoiseStaticKeypair();
const handshake = new NoiseHandshake({
  initiator: true,
  staticKeyPair,
  identity: { seed },
});

await peer.send(await handshake.writeMessage());
await handshake.readMessage(await peer.recv());
await peer.send(await handshake.writeMessage());
await handshake.readMessage(await peer.recv());
const { transport, remotePeerId } = await handshake.finish();
```

`NoiseHandshake` frames the libp2p Noise XX flights (u16-BE length prefix), carries and verifies the identity payload, and yields a `NoiseTransport` for one envelope per frame.

## Test

From the repo root:

```bash
pnpm run test:connect-ts
```

From this directory:

```bash
pnpm test
pnpm run typecheck
```

The two-node interop test (`tests/two-node.test.ts`) runs an in-process `ws` server and client over `127.0.0.1:<ephemeral>` with bounded waits only. CI runs the suite on Node 24. The package engine floor is Node ≥ 22. At runtime the production capability probe selects WebCrypto Ed25519 when the host accepts it and falls back to `@noble/ed25519` otherwise; both backends are held to the same golden sign/verify vectors.

## Scope

- Published on npm (`@42ch/spoke-connect`); ships a built `dist/` via tsup (dual CJS/ESM, four isolated subpaths — `.`, `./node`, `./noise`, `./remote`).
- The package consumes the existing connect schemas as-is (`@42ch/spoke-schemas` runtime dependency; types only from the consumer's perspective); the schema inventory is unchanged.
- Envelope-level interop over any ordered reliable stream; framing is direct WebSocket per `.agents/specs/connect/spoke-connect.md` § Transport framing.
- The client targets the direct ordered-stream transport.
- `connectClient` lives in the Node `src/node/` subpath (uses `ws`); the isomorphic `src/` modules are browser-swappable with the native WebSocket.
- `RemoteAdapter` and the responder use the caller-supplied `Transport`; product transports stay outside this package, and `loopbackTransportPair` is the only shipped implementation.

## Publishing

Published via the monorepo `release.yml` on stable lockstep tags (npm Trusted Publishing OIDC). The build emits `dist/` (tsup, dual CJS/ESM); the tarball is packed with pnpm (rewrites `workspace:*`) and published with the npm CLI.

- **Entry points** — four subpaths: `.` (isomorphic core: identity, crypto, JCS, session core), `./node` (the Node `connectClient`, which depends on `ws`), `./noise` (Noise XX transport), and `./remote` (RemoteAdapter, responder, router, `Transport`). Browser consumers import `.` and, when needed, `./noise` / `./remote` with their own transport.
- **License** — Apache-2.0 via the `license` field; authoritative text at repository root `LICENSE`.
- **Versioning** — lockstep SemVer with the monorepo (`verify:version`, `release:bump`); `@42ch/spoke-schemas` resolves at the same version from npm.
- **Installation** — `pnpm add @42ch/spoke-connect` installs from the npm registry at the lockstep version.
