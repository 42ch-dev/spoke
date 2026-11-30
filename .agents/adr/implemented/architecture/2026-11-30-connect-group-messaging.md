# ADR: Group messaging over connect `tools.*` ops

Status: implemented — group messaging stays outside the connect wire; the reference hub and member implementation live under `fixtures/message-board/`

Date: 2026-11-30

## Problem

Agents that cooperate through connect need a message board: members post into one conversation, every member reads the same history, and a member that joins later receives what was said before it arrived. Connect gives each pair of peers a two-party session with per-direction sequencing, request/response invokes, and envelope signatures bound to that one session. Nothing in that wire names a group, orders messages across sessions, or stores a conversation.

The composition choices affect every product host. A new envelope family would reopen the closed envelope set and the version negotiation for every interoperating peer. A peer-to-peer mesh would move ordering, membership, and backfill into replication. Storing messages as knowledge entries would tie a transient conversation to settled knowledge state. A `port.*` family would add a product capability map beside a dispatch gate that already carries a rule for self-describing tools.

## Decision

Group messaging rides the existing `tools.<ns>.<tool_id>` channel. A board is a set of self-describing tool ops: each host declares the ABI it serves through a `ToolDescriptor` in `HostCapabilityManifest.tools[]` and lists the same id in `capabilities[]`, so the op string is the required capability and enters `negotiated_capabilities` when both hellos list it. A post, a delivery, and a history read are each an ordinary `ConnectInvokeRequest` answered by an ordinary `ConnectInvokeResponse`, and the two payload shapes are the whole wire contract:

```json
{ "arguments": <opaque JSON> }
```

```json
{ "result": <opaque JSON> }
```

The connect envelope family, `protocol_version`, and error vocabulary stay as they are.

Topology is hub-and-spoke. Each member dials the hub, which gives one two-party session per member with the hub as responder, and the hub fans a new message out with a reverse `invokeTool` on each member's session. Either Established peer may issue an invoke, and the reverse direction runs the same dispatch gate, sequence rule, and signature construction as the forward one.

The hub owns the message log. It assigns every accepted message a monotonic `message_seq`, persists the message, and fans it out; one hub assigning the counter is what gives the board a total order.

History backfill is an ordinary op. `tools.<ns>.history` takes `{since_seq, limit}` and answers `{messages, next_seq, has_more}`, and paging is mandatory because a served call runs inside the host's serve budget, 5000 ms by default.

Authenticity beyond one hop is application-layer. Every message carries an author Ed25519 signature over `{board_id, client_message_id, author_peer_id, body, ts}`, and a joining member verifies that signature against the public key that derives `author_peer_id`. The hub assigns `message_seq` after accepting a post, so the author signs only fields the author controls; the sequence's integrity rests on the hub's hop signature.

Membership is product-side. `allowlist` and `peerKeys` are constructor-static exact `peer_id` matches with fail-closed empty semantics, so admission is invitation-based — an out-of-band `peer_id` plus public key — and the hub constructs one responder per admitted peer. Connect defines no join handshake.

Delivery is push-as-acceleration. A reverse invoke to an offline member fails its waiter — `INTERNAL_ERROR` with `details.kind = "timeout"` while the hub's session is still established, `session_closed` once the hub has observed the close — the message stays in the log, and the member recovers it through `history`. Member join and leave events are appended to the same log so that a backfilled history explains its own membership, and deletion is an appended tombstone.

This decision changes no protocol surface. The reference hub and member ship under `fixtures/message-board/`, outside the published connect crates and packages.

### Wire and dispatch rationale

Connect extends through vocabulary, capabilities, and opaque payload while the six envelope shapes stay closed. A tool op is the op family whose required capability is its own string: no registry, no umbrella flag, and no product capability map entry. Each board op is therefore gated on its exact name, and a host that declares one board op and omits another denies the omitted one with `op_unsupported` before any handler runs. The declaring manifest lists the tool's namespace in `namespaces[]`, which is the ownership check for `<ns>`.

A board op needs no core vocabulary entry. `tools.<ns>.<tool_id>` is an open reserved prefix, the id matches `^tools\.[a-z][a-z0-9_-]*\.[a-z0-9][a-z0-9_-]*$` with `op` equal to `capability_id`, and `registerToolHandler` accepts only ids of that grammar, so `tools.<ns>.history` and the posting and delivery ops are valid the moment a manifest declares them.

Discovery rides the signed hello. A peer observes the other host's tool descriptors only after hello verification, so a member learns the hub's board ABI and the hub learns each member's delivery ABI from the same authenticated manifest that establishes the session. `ToolDescriptor` carries `input` and `output` as JSON Schema, which is where the `{since_seq, limit}` and `{messages, next_seq, has_more}` shapes are declared; the `{ arguments }` and `{ result }` bodies stay opaque on the wire.

Every board exchange is one request and one response on a session that already authenticates both ends. The author's post returns a response, each delivery returns a response, and a history page returns a response, so acknowledgement, ordering, and replay protection come from the session rather than from a second envelope class.

### Ordering and history rationale

Connect sequences order envelopes within one session and one direction; they are not a total order across directions or across sessions. Two members posting on two sessions hold counters that cannot be compared. Routing every post through one hub that assigns `message_seq` at a single point turns those unrelated counters into one ordered log, and the fan-out carries that `message_seq` so a member places each message by sequence however its deliveries interleave.

`message_seq` is also the right history cursor because it is a log coordinate. A connect sequence restarts at zero whenever a member dials again, so a page position expressed as a sequence would be meaningless on the next session, while a `message_seq` position holds across reconnects and across members.

A served call runs inside the responder's local serve budget. Expiry answers one signed `INTERNAL_ERROR` / `details.kind = "timeout"`, keeps the session Established, and preserves the consumed inbound sequence, so a history read that returned the whole log could spend its budget on serialization and answer a timeout instead of data. `limit` bounds one page, `next_seq` is the resume point, and `has_more` tells the caller whether to repeat; a caller that already holds part of the log passes its highest `message_seq` as `since_seq` and receives only what is newer.

A member that joins late walks the log from its beginning in pages. Because join, leave, and tombstone events share the log, each page it reads is a complete account of the board's state up to that `message_seq`, and a member that was offline for a window closes the same gap with one paged read.

### Authenticity and membership rationale

An envelope signature is verified against the hello public key of the peer at the other end of the session. For every member that peer is the hub, so a fan-out envelope proves that the hub sent it and says nothing about who wrote the content; a hub that re-emits an edited message produces envelopes that verify. The author signature covers the board, a client-chosen message id, the author, the body, and the timestamp — the fields the author controls before the hub assigns `message_seq` — so the verification key is recovered from `author_peer_id` and origin verification stands independent of the hub's storage. The hub remains the authority for order: its hop signature protects the sequence it assigned, but neither signature proves that a hub omitted a message.

One key serves both the session and the content. The Ed25519 key that signs a member's hello is the key that derives its `peer_id`, and the author signature verifies against that same derived key, so a member holds no second identity to publish and a verifier consults no key server.

The responder's `allowlist` and `peerKeys` are fixed at construction. An allowlist entry matches one exact `peer_id`, an empty allowlist rejects every peer, and an allowlisted peer without a preconfigured key fails the handshake closed. The hub therefore holds its full membership before the first dial, admission is an out-of-band exchange of `peer_id` and public key followed by a responder for that peer, and the connect handshake stays what it is: hello, allowlist, nonce, and dial binding. A peer outside the configuration never reaches `Established`.

### Delivery rationale

A reverse invoke carries a per-waiter timeout. When a member is offline the hub's waiter fails — `INTERNAL_ERROR` with `details.kind = "timeout"` while the session is still established, `session_closed` after the close is observed — a timeout leaves the session usable, and the hub's other waiters are unaffected. The log is the record of the board and the fan-out only shortens the time until an online member sees a message, so a failed delivery needs no retry, queue, or dead-letter path: the member reads the missed range through `history` when it returns.

Fan-out still earns its cost for members that are online. A delivery arrives as a reverse invoke on a session the member already holds, so the member's registered handler receives the message without a poll, and `history` stays reserved for recovery and backfill. Concurrent invokes are allowed on one session and the registered handler runs off the receive loop, so the hub sends to many members at once without serializing them behind one member's response.

Membership changes and tombstones take the same append path as content, which keeps `history` the single surface through which a member reconstructs the board.

## Reference implementation

`fixtures/message-board/` (`@42ch/spoke-fixture-message-board`, private) ships the reference board on the published connect packages.

- `src/protocol.ts` holds the board ABI: `BOARD_NAMESPACE`, the `tools.message-board.post` / `history` / `deliver` op ids, `BOARD_CAPABILITIES`, the `BoardEvent` record (`message` | `join` | `leave` | `tombstone`), the request and result shapes, their JSON Schema descriptors, and `boardManifest()`.
- `src/signature.ts` holds the canonical signing bytes and the Ed25519 `signBoardMessage` / `verifyBoardMessage` pair.
- `src/log.ts` holds `MessageLog`, the in-memory append-only log the hub owns: `append` assigns `message_seq`, and `page` binary-searches past `since_seq` with `limit` clamped to `[1, MAX_PAGE_LIMIT]`.
- `src/hub.ts` holds `startHub()`: it appends a `join` per configured member, builds one responder per member with `allowlist: [peerId]` and the key derived from that id, registers the `post` and `history` handlers, fans each accepted message out through `deliver`, and `close()` appends a `leave` per member. The log is injected by the caller, so it outlives a hub restart.
- `src/member.ts` holds `joinBoard()`: it dials the hub, registers the `deliver` handler, and exposes `post`, `history`, `sync`, `inbox`, and `cursor`.

`tests/message-board.test.ts` (vitest) proves:

- Author signature on read: the hub rejects a post whose signature does not verify against the key derived from the session's `author_peer_id` and never appends it; a member refuses a delivered or history record whose author signature does not verify.
- Hub-assigned sequence: `post` resolves with the `message_seq` the hub assigned, and `history` returns the log in that order.
- Paged history: a late joiner reads the complete earlier log across pages, a failed page does not advance the cursor, and a fresh member resumes from a supplied cursor after a hub restart.
- Membership events: `join`, `leave`, and tombstone records share the content log and the same paged reads.
- Best-effort delivery: an offline member's failed delivery leaves the log intact and the member backfills through `sync`; the post request carries no author field on the wire; a peer outside the hub allowlist fails the handshake; an undeclared board op answers `op_unsupported`.

## Risks

- The hub is a single point of availability, storage, and fan-out bandwidth.
- Each message costs one signed post plus one signed reverse invoke per member, so fan-out grows linearly with membership.
- A hub can omit or reorder entries without detection by either signature class; an author signature proves that a stored message is genuine, not that the log is complete.
- `allowlist` and `peerKeys` are constructor-static, so admitting a member reconfigures the hub and may interrupt its sessions.
- A large backfill is bounded by the per-call serve budget; a client pages across several rounds to catch up.
- A client that loses its persisted `message_seq` cursor must re-read from the beginning, because connect sequences do not survive a new session.

## Alternatives considered

- **A new unidirectional notify/subscribe envelope (protocol_version 3):** would add a signed envelope family, a receive-loop third class beside request and response, and new sequence semantics, and every interoperating peer would negotiate a new version. It saves only the per-message acknowledgement that a reverse invoke already returns.
- **Peer-to-peer mesh with gossip/CRDT history:** removes the hub but moves total ordering, membership, and backfill into replication, which is a larger system than the whole messaging feature.
- **Storing messages as KnowledgeEntry revisions via `upsert`:** conflates a transient conversation with settled knowledge state and pulls every message through baseline write authorization and revision accounting.
- **A reserved `port.*` op family instead of `tools.*`:** `port.*` is the proxied `BaselinePorts` surface with a product capability map; a board is a self-describing tool, and `tools.*` already gives per-op capability gating with no product map entry.

## Consequences

- A product host adds a board by declaring tool descriptors and capabilities and registering handlers with `registerToolHandler`. Connect envelopes, schemas, `protocol_version`, and wire codes stay as they are.
- Each board op is gated on its own exact capability string, so a host exposes exactly the board ops it declares and every other op is denied before any handler runs.
- The board's op set is product-defined under its own namespace. Connect gates each op by name and carries its arguments and result as opaque JSON, so two products can declare different board ABIs without a shared schema.
- Board order depends on one hub assigning `message_seq`. Posting requires the hub, and the hub's persisted log is the record of that order.
- Every message carries two signatures — the hub's on the delivering envelope and the author's on the content — and a verifying member recovers each author's key from `author_peer_id`.
- Membership is fixed when the hub constructs its responders. Adding or removing a member is a hub reconfiguration, and the membership change is itself an event in the log.
- Fan-out is best-effort by design. An offline member's delivery fails its waiter, the message stays in the log, and the member closes the gap through paged `history` reads.
- Each message costs one post plus one reverse invoke per member, each signed and verified under the existing envelope rules, so fan-out cost grows with membership size.
- `history` is the single recovery surface. Content, join and leave events, and tombstones share one append-only log, so a late joiner reads the same record as a founding member.
- A `message_seq` position survives reconnects, so a member that dials the hub again resumes `history` from where its previous session stopped.
- This repository carries the boundary and a reference implementation. The reference hub and member live under `fixtures/message-board/`, outside the published connect crates and packages; no published connect crate or package gains a board runtime.
