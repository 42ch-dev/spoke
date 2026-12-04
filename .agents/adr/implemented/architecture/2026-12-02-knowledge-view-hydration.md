# ADR: Pinned span hydration for knowledge views

Status: implemented — `knowledge.hydrate` serves pinned L2 span bytes under `spoke-knowledge-view` in both stacks, and the layer, handle and revision contracts it relies on are frozen
Date: 2026-12-02

## Problem

`spoke-knowledge-view` gives a caller an L1 outline: one `HydrationHandle` per section, each pinning `(entry_id, revision, section_id)` with a required label and exact UTF-8 byte size (`.agents/specs/protocol/spoke-knowledge-view.md`; `2026-12-02-knowledge-view-levels.md`). The outline says what an entry contains and how to name a section, but before this decision no protocol operation returned the bytes a handle names. A caller that had decided what to read had to fetch the whole entry and parse it with product-specific knowledge, which defeats the point of a bounded outline.

The hazard was the obvious shortcut: let a handle resolve to the entry's *current* revision. An outline and its hydration could then disagree after a write, and the caller would have no way to detect it. A second hazard was treating the handle as a capability: a handle issued while an entry was disclosable would keep working after disclosure changed, turning protocol data into a bearer token.

## Decision

**Operation.** One read-only operation, `knowledge.hydrate`, gated on `spoke-knowledge-view` and registered under the reserved `knowledge.*` prefix. It takes a set of handles and returns the bytes each names:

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

A handle the host cannot serve is answered with a generic absence, never with a substitute. The operation adds no member to `KnowledgeEntry`, `AssemblePacket` or the view response, and it is the only surface that returns L2: every view-bearing read refuses a schema-valid `l2` as `invalid_input` with `details.reason = "unsupported_view_layer"` rather than degrade to a full entry.

**Shape validation first.** The complete handle set is validated before capability, admission or any port call: an empty set, more than 1000 handles (`minItems: 1` / `maxItems: 1000`), two handles sharing `(entry_id, revision, section_id)`, or a malformed handle — empty `section_id`, missing label, negative or non-integral revision, byte size outside `[0, 2^53]`, inconsistent range — is `INVALID_INPUT` for the whole request.

**Serving order (first refusal wins).** The in-process library goes request shape → hydration-port availability (`CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"`, never `op_unsupported`) → one port call per handle in request order. The Connect server goes envelope authentication, including the exact-integer guard over `handles[].revision`, `.byte_size`, `.byte_range.start` and `.byte_range.end` → raw request-shape gate, placed **before** the dispatch gate so a malformed, empty or oversized set answers `INVALID_INPUT` even on an unnegotiated session → dispatch gate (`capability_missing` when `spoke-knowledge-view` is not negotiated) → hydration service-face availability (`CAPABILITY_PORT_MISSING` with `details.method = "readKnowledgeHydrationSpan"`) → authenticated-peer admission (a refused admission is `NOT_AUTHORIZED` with no `details` and zero port calls) → the same per-handle walk. Capability membership is a dispatch precondition, not a property of the pure operation, and unregistered operation names still answer `op_unsupported`.

**Pinned revision semantics.** Hydration returns the bytes of the handle's exact `revision` or nothing; it never answers with a newer revision and never reports "stale". `section_id` is opaque and stable only within `(entry_id, revision)`. When the handle carries `byte_range`, the returned text is that half-open UTF-8 range of the provider's canonical representation for the revision, and its length equals `byte_size`. When the handle carries `digest`, the returned bytes hash to the declared SHA-256 value; a mismatch is a whole-request fault (below), not a success. Outline order remains provider-defined and deterministic, so two hydrations of the same revision agree.

**Authorization at hydration.** Every handle is authorized at hydration time against the entry's *current* disclosure and the caller's admitted scope, before any byte is read. A handle to an entry the caller may not read now is not found, even if the caller could read it when the handle was issued; a handle to an entry outside the admitted scope is answered the same way. Possession of a handle grants no authority, and view selection or hydration never widens scope. Re-authorization is per handle; a provider may amortize it per entry but must not cache a grant across requests. The reference port authorizes per call — it carries no request id or batch context — so amortization is a host-scoped provider optimization and never a property of this port shape.

**Generic absence.** Any handle the host cannot serve — unknown entry, unknown section, pruned or not-retained revision, non-disclosable entry, out-of-scope entry — receives the protocol's generic absence with no distinction that would leak existence. Hydration never substitutes a newer revision or a full entry for a missing handle.

**No implicit traversal.** Hydration returns only the spans named by the request. It does not expand a container, list sibling sections or fetch descendants; a caller obtains another section by asking for its handle. This keeps the cost of a read visible in the request.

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

pub trait KnowledgeHydrationPorts: Send + Sync {
    fn as_knowledge_hydration(&self) -> Option<&dyn KnowledgeHydrationPort> {
        None
    }
}
```

In Rust a type that implements `KnowledgeHydrationPort` gets the `Some(self)` probe through a blanket implementation, while a dynamically assembled boundary implements `KnowledgeHydrationPorts` with the default `None`. The library calls the port once per valid handle, in request order, with the admitted principal, scope and the whole requested handle; it never authorizes, batches or caches on the provider's behalf. Within that single call the provider atomically re-authorizes the handle against *current* disclosure, the principal and the scope and reads the pinned span, or returns absence without reading bytes. The port receives the full handle, not only `(entry_id, revision, section_id)`, because its optional members decide what must be echoed: a returned span carries the exact handle passed in, so a request handle with `byte_range` and `digest` and one with neither are distinguishable to the provider. How the provider stores or retains span bytes is not prescribed.

**Absence carrier.** The port answers a handle it cannot serve with `undefined` (TypeScript) or `None` (Rust) without reading bytes — one value for every absence cause, so retention, scope and existence state cannot leak. On the wire an absent handle is the *omission* of its span: a mixed request succeeds with only its servable spans, in request order, and the response carries no marker, code or count for absent handles. Each returned span is verified in a fixed order, first fault winning and naming `details.field`: `handle` echoed member for member (`field = "handle"`), UTF-8 length of `text` equal to `byte_size` (`field = "byte_size"`), then SHA-256 of `text` equal to a carried `digest` (`field = "digest"`).

**Whole-request fault rule.** First refusal wins; no partial result is ever returned. The walk stops on the first provider reject or verification failure: a port reject rejects the whole request with the provider's code and details unchanged, a span that fails verification rejects it with `INVALID_PACKET_INPUT` and `details = {entry_id, section_id, field, capability: "spoke-knowledge-view"}`, and in both cases later handles get no call. Neither is ever a success, a generic absence or a newer revision. The bound per request is therefore one port call per handle in request order until the first fault, at most one provider byte read per served span, and zero provider byte reads for an unservable handle.

**Client verification.** Both RemoteAdapter clients bind a success to the request they sent: the session must have negotiated `spoke-knowledge-view`; the payload is the closed `{spans}` object; each returned span is a closed `{handle, text}` whose handle deep-equals one requested handle at most once, in request order (a subsequence), and the bound requested set carries no duplicate `(entry_id, revision, section_id)`; each text's UTF-8 length equals `byte_size`; and a carried `digest` is recomputed as SHA-256 over the text bytes. Any violation — including a success an unnegotiated session never earned — is `INTERNAL_ERROR` with `details.kind = "transport"`, never a success; a server-detected digest fault arrives as the signed `INVALID_PACKET_INPUT` envelope.

Both stacks implement the same request and response shapes, refusal codes, pinned-revision outcomes and generic absence behavior, exercised by shared provider-neutral vectors.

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

## Consequences

- Pinned handles and retention interact: a handle outlives the revision it names once that revision is pruned. The caller gets the generic absence and must re-open the outline; a provider that promises long-lived handles must retain accordingly.
- Re-authorizing every handle costs a disclosure check per span. A provider may amortize it per entry only with a host-scoped request context of its own; the port shape promises no amortization, and providers must not cache a grant across requests.
- Provider-defined section catalogs must keep identifiers, labels, byte ranges, digests and text deterministic for a revision. A provider that changes those facts under the same `(entry_id, revision)` would make an outline and its hydration disagree, and no protocol check can prevent it.
- A caller can construct handles it was never issued. Authorization per handle at hydration time is what keeps the handle from becoming a grant; a provider that trusts a handle's presence reintroduces the bearer-token hazard.
- Per-handle generic absence means a caller cannot distinguish "pruned", "not visible" and "never existed". That is deliberate, and it also means a client cannot tell a retention problem from an authorization change; it should treat all three as "re-open the outline".
- Hydration is whole-request atomic: one malformed handle or one verification fault rejects the whole batch and later handles get no call, so a caller mixing servable and unservable handles pays for an all-or-nothing read.
- Registering the operation changed the reserved `knowledge.*` name surface: the name now answers the capability gate instead of `op_unsupported`, which is left for unregistered names only.
