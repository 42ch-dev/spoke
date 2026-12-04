# ADR: Pinned span hydration for knowledge views

Status: proposed — the layer, handle and revision contracts are frozen and L1 outlines already carry pinned handles; `knowledge.hydrate` and L2 byte delivery are not implemented
Date: 2026-12-02

## Problem

`spoke-knowledge-view` gives a caller an L1 outline: one `HydrationHandle` per section, each pinning `(entry_id, revision, section_id)` with a required label and exact UTF-8 byte size (`.agents/specs/protocol/spoke-knowledge-view.md`; `2026-12-02-knowledge-view-levels.md`). The outline says what an entry contains and how to name a section, but there is no protocol operation that returns the bytes a handle names. A caller that has decided what to read must fetch the whole entry and parse it with product-specific knowledge, which defeats the point of a bounded outline.

The hazard is the obvious shortcut: let a handle resolve to the entry's *current* revision. An outline and its hydration could then disagree after a write, and the caller would have no way to detect it. A second hazard is treating the handle as a capability: a handle issued while an entry was disclosable would keep working after disclosure changed, turning protocol data into a bearer token.

## Proposal

**Operation.** One new read-only operation, `knowledge.hydrate`, gated on `spoke-knowledge-view`. It takes a set of handles and returns the bytes each names:

```ts
interface KnowledgeHydrateRequest {
  handles: HydrationHandle[];
}

interface KnowledgeHydrateSpan {
  handle: HydrationHandle;
  text: string;
}

interface KnowledgeHydrateResponse {
  spans: KnowledgeHydrateSpan[];
}
```

A handle the host cannot serve is answered with a generic absence, never with a substitute. The operation adds no member to `KnowledgeEntry`, `AssemblePacket` or the view response, and it is the only surface that returns L2.

**Pinned revision semantics.** Hydration returns the bytes of the handle's exact `revision` or nothing; it never answers with a newer revision and never reports "stale". `section_id` is opaque and stable only within `(entry_id, revision)`. When the handle carries `byte_range`, the returned text is that half-open UTF-8 range of the provider's canonical representation for the revision, and its length equals `byte_size`. When the handle carries `digest`, the returned bytes hash to the declared SHA-256 value; a mismatch is a whole-request fault (below), not a success. Outline order remains provider-defined and deterministic, so two hydrations of the same revision agree.

**Authorization at hydration.** Every handle is authorized at hydration time against the entry's *current* disclosure and the caller's admitted scope, before any byte is read. A handle to an entry the caller may not read now is not found, even if the caller could read it when the handle was issued; a handle to an entry outside the admitted scope is answered the same way. Possession of a handle grants no authority, and view selection or hydration never widens scope. Re-authorization is per handle; a provider may amortize it per entry but must not cache a grant across requests. The reference port authorizes per call — it carries no request id or batch context — so amortization is a host-scoped provider optimization and never a property of this port shape.

**Generic absence.** Any handle the host cannot serve — unknown entry, unknown section, pruned or not-retained revision, non-disclosable entry, out-of-scope entry — receives the protocol's generic absence with no distinction that would leak existence. Hydration never substitutes a newer revision or a full entry for a missing handle.

**No implicit traversal.** Hydration returns only the spans named by the request. It does not expand a container, list sibling sections, or fetch descendants; a caller obtains another section by asking for its handle. This keeps the cost of a read visible in the request.

**First-refusal order and dispatch.** The complete handle set is validated first: a malformed handle — empty `section_id`, missing label, negative or non-integral revision, byte size outside `[0, 2^53]`, inconsistent range — an empty handle set, more than 1000 handles and two handles sharing `(entry_id, revision, section_id)` are all `INVALID_INPUT`, rejecting the whole request before capability, admission or any port call. What follows differs per layer. The in-process library goes shape → port availability → provider call. The Connect serving sequence goes envelope authentication (including the exact-integer guard) → shape → capability gate (`capability_missing` for an unnegotiated session) → service-face availability → admission (a refused admission is `NOT_AUTHORIZED`) → the library's port probe and provider call. A negotiated host with no hydration port, or no hydration service face on a Connect host, answers `CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"` — one protocol-facing camelCase value in both languages. Until the operation is registered, `knowledge.hydrate` is an unregistered reserved-prefix name and takes the ordinary `op_unsupported` dispatch branch; registration replaces that path for this operation, while `op_unsupported` stays on the pre-registration and unknown-operation paths.

**Provider boundary.** Section bytes, retention and the canonical UTF-8 representation stay provider-owned, exposed through an independent single-method port beside `KnowledgeViewPort`; `HistoryPort` is never consulted and no revision snapshot is parsed. The protocol does not prescribe a storage engine, a retention policy, a parser or a digest cache. A provider that prunes a revision makes its handles unservable; it does not shift them to a newer revision.

```ts
export interface KnowledgeHydrationPort {
  readKnowledgeHydrationSpan(
    principal: Principal,
    scope: Scope,
    handle: HydrationHandle,
  ): Promise<SpokeResult<KnowledgeHydrateSpan | undefined>>;
}

export interface KnowledgeHydrationPorts {
  asKnowledgeHydration?: () => KnowledgeHydrationPort | undefined;
}
```

```rust
#[async_trait]
pub trait KnowledgeHydrationPort: Send + Sync {
    async fn read_knowledge_hydration_span(
        &self,
        principal: &Principal,
        scope: &Scope,
        handle: &HydrationHandle,
    ) -> SpokeResult<Option<KnowledgeHydrateSpan>>;
}

pub trait KnowledgeHydrationPorts {
    fn as_knowledge_hydration(&self) -> Option<&dyn KnowledgeHydrationPort> {
        None
    }
}
```

The library calls the port once per valid handle, in request order, with the admitted principal, scope and the whole requested handle; it never authorizes, batches or caches on the provider's behalf. Within that single call the provider atomically re-authorizes the handle against *current* disclosure, the principal and the scope and reads the pinned span, or returns absence without reading bytes. The port receives the full handle, not only `(entry_id, revision, section_id)`, because its optional members decide what must be echoed: a returned span carries the exact handle passed in, so a request handle with `byte_range` and `digest` and one with neither are distinguishable to the provider. How the provider stores or retains span bytes is not prescribed.

**Absence carrier.** The port answers a handle it cannot serve with `undefined` (TypeScript) or `None` (Rust) without reading bytes — one value for every absence cause, so retention, scope and existence state cannot leak. On the wire an absent handle is the *omission* of its span: a mixed request succeeds with only its servable spans, in request order, and the response carries no marker, code or count for absent handles. Each returned span is verified in a fixed order, first fault winning and naming `details.field`: `handle` echoed member for member (`field = "handle"`), UTF-8 length of `text` equal to `byte_size` (`field = "byte_size"`), then SHA-256 of `text` equal to a carried `digest` (`field = "digest"`).

**Whole-request fault rule.** First refusal wins; no partial result is ever returned. The walk stops on the first provider reject or verification failure: a port reject rejects the whole request with the provider's code and details unchanged, a span that fails verification rejects it with `INVALID_PACKET_INPUT` and `details = {entry_id, section_id, field, capability: "spoke-knowledge-view"}`, and in both cases later handles get no call. Neither is ever a success, a generic absence or a newer revision. The bound per request is therefore one port call per handle in request order until the first fault, at most one provider byte read per served span, and zero provider byte reads for an unservable handle.

**Client verification.** Both RemoteAdapter clients bind a success to the request they sent: the session must have negotiated `spoke-knowledge-view`; the payload is the closed `{spans}` object; each returned span is a closed `{handle, text}` whose handle deep-equals one requested handle at most once, in request order (a subsequence), and the bound requested set carries no duplicate `(entry_id, revision, section_id)`; each text's UTF-8 length equals `byte_size`; and a carried `digest` is recomputed as SHA-256 over the text bytes. Any violation — including a success an unnegotiated session never earned — is `INTERNAL_ERROR` with `details.kind = "transport"`, never a success; a server-detected digest fault arrives as the signed `INVALID_PACKET_INPUT` envelope.

## Alternatives considered

- **Unpinned handles that resolve to the current revision.** Rejected. An outline and its hydration could then disagree after a write, and the caller would have no way to detect it. Pinning makes "that version's bytes or not found" the only outcomes.
- **Authorize at outline time and trust the handle afterwards.** Rejected. Disclosure can change between outline and hydration; a handle would become a bearer token the protocol never issued.
- **Report "stale" or a newer revision instead of absence.** Rejected. It discloses existence and revision movement the caller did not ask for, and it gives the caller a result it cannot verify against the handle.
- **Return the whole entry when a section cannot be found.** Rejected. A fallback to unbounded content defeats the bounded outline and makes the layer label a lie.
- **Implicit traversal so one hydrate call returns a subtree.** Rejected. It hides the cost of a read and makes the response size depend on entry shape rather than the request.
- **Add a `sections` catalog to `KnowledgeEntry.body` so hydration can be derived from a get.** Rejected. It prescribes a provider document model and duplicates the catalog the outline already carries.
- **Make hydration part of the view response (L1 plus text).** Rejected. It collapses outline and text into one unbounded read and removes the caller's decision point.
- **A separate capability flag for hydration.** Rejected. The handle contract and L2 already belong to `spoke-knowledge-view`; a second flag would let a host advertise handles it cannot serve.
- **Buffer spans in a host cache to avoid repeated reads.** Rejected as a protocol concern. Caching is product-local; the wire contract promises pinned bytes, not a cache.

## Acceptance criteria

- `knowledge.hydrate` is registered under the reserved `knowledge.*` prefix, requires negotiated `spoke-knowledge-view`, and refuses without it as `capability_missing` before any read.
- An empty handle set, more than 1000 handles (`minItems: 1` / `maxItems: 1000`) and a duplicate `(entry_id, revision, section_id)` are `INVALID_INPUT` at shape validation, before port availability, capability or any port call.
- A negotiated host missing the hydration port or service face answers `CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"` in both languages.
- Before registration `knowledge.hydrate` answers `op_unsupported`; registration replaces that path with `capability_missing` for an unnegotiated session, and unknown operation names keep `op_unsupported`.
- A valid request returns one span per servable handle whose `handle` is the exact handle passed to the port, member for member, and whose text is the exact bytes of the pinned `(entry_id, revision, section_id)`; when the handle carries a digest, the returned bytes hash to it; when it carries a range, the text is that half-open range and its length equals `byte_size`.
- A write between outline and hydration leaves the hydrated bytes at the pinned revision; a handle whose revision was pruned answers the generic absence and never a newer revision.
- A handle whose entry has become non-disclosable, or lies outside the admitted scope, answers the generic absence and reads no bytes; possession of a handle grants no authority.
- Each valid handle costs one port call, in request order, until the first fault; the provider re-authorizes that handle inside the call, an unauthorized or unservable handle costs zero provider byte reads, and no grant is cached across requests.
- A mixed request succeeds with only its servable spans, in request order, with no marker for the absent handles.
- Both RemoteAdapter clients recompute a carried `digest`; a client-detected mismatch is `INTERNAL_ERROR` with `details.kind = "transport"`.
- A request naming one section returns exactly that section and no sibling, descendant or full-entry body.
- A malformed handle and a shape-valid unknown handle are distinguishable: the first is `INVALID_INPUT`, the second a generic absence.
- Baseline operations and the shipped L0/L1 view responses are unchanged; L2 is still refused by get/list/assemble with `details.reason = "unsupported_view_layer"` and is served only by `knowledge.hydrate`.
- TypeScript and Rust implement the same request/response shapes, refusal codes, pinned-revision outcomes and generic absence behavior, exercised by shared provider-neutral vectors.

## Risks

- Pinned handles and retention interact: a handle outlives the revision it names once that revision is pruned. The caller gets not found and must re-open the outline; providers that promise long-lived handles must retain accordingly.
- Re-authorizing every handle costs a disclosure check per span. A provider may amortize it per entry only with a host-scoped request context of its own; the port shape promises no amortization, and providers must not cache a grant across requests.
- Provider-defined section catalogs must keep identifiers, labels, byte ranges, digests and text deterministic for a revision. A provider that changes those facts under the same `(entry_id, revision)` would make an outline and its hydration disagree, and no protocol check can prevent it.
- A caller can construct handles it was never issued. The operation must be authorized per handle at hydration time, and a provider that trusts a handle's presence as a grant reintroduces the bearer-token hazard.
- Per-handle generic absence means a caller cannot distinguish "pruned", "not visible" and "never existed"; that is deliberate, but it also means a client cannot tell a retention problem from an authorization change and should treat all three as "re-open the outline".
- Registering the operation changes the `knowledge.*` reserved-name surface: an unregistered name currently answers `op_unsupported`, so the capability gate takes effect only once the operation is registered and both stacks serve it.
