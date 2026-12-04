//! RemoteAdapter + message-oriented Transport (frozen contract:
//! `.agents/specs/adapters/spoke-remote-adapter.md`).
//!
//! This module is gated behind the `remote-adapter` cargo feature;
//! `spoke-operations` is an unconditional dependency of every connect build
//! (the generic node dispatch shares its cognition-requirement diagnosis
//! regardless of this feature). The TS equivalent is the `./remote` subpath
//! export.
//!
//! Public surface: [`RemoteAdapter`] (async `BaselinePorts` + read-only
//! session info + `close` + tool serving via
//! [`RemoteAdapter::register_tool_handler`] / [`RemoteAdapter::invoke_tool`]
//! — reverse invokes served per the frozen §4 pipeline + the `extract` core
//! op via [`RemoteAdapter::extract`]),
//! [`connect_remote_adapter`] (dial), [`connect_responder`] (the
//! productized responder: handshake recipe + `port.*` serving through the
//! [`RemoteServePorts`] seam + the reverse `invoke_tool` face + the
//! optional [`RemoteExtractService`] `extract` face + the optional
//! [`RemoteHistoryService`] `history.*` face + the optional
//! [`RemoteAdoptionService`] `knowledge.*` face), the
//! [`Transport`] trait, the in-repo loopback transport pair for tests, and
//! the multi-peer capability router ([`MultiPeerRouter`] +
//! [`connect_multi_peer_router`] — capability-selected async `BaselinePorts`
//! over N registered per-peer adapters, frozen multi-peer routing contract).

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;
use spoke_operations::{SpokeReject, SpokeRejectCode};
use spoke_schemas::{HydrationHandle, Scope};

use crate::core::{
    capability_satisfies, dispatch_allowed, reserved_prefix_op, CAPABILITY_L2_COMPUTABLE,
    CAPABILITY_SPOKE_BASELINE, CAPABILITY_SPOKE_KNOWLEDGE,
};

mod multi_peer_router;
mod remote_adapter;
mod responder;
mod serve_ports;
pub mod transport;

pub use multi_peer_router::{
    connect_multi_peer_router, select_peer_for_op, MultiPeerRouter, MultiPeerRouterError,
    MultiPeerRouterOptions, RoutedRemoteAdapter, SelectablePeer,
};
pub use remote_adapter::{
    connect_remote_adapter, reset_accepted_server_hellos_for_test, RemoteAdapter,
    RemoteAdapterError, RemoteAdapterOptions, RemoteAdapterState, RemoteIdentity, ToolHandler,
};
pub use responder::{
    connect_responder, ConnectResponder, ConnectResponderOptions, ConnectResponderState,
};
pub use serve_ports::{
    AdoptionAdmission, AdoptionPortService, HistoryAdmission, HistoryDedupLookup,
    HistoryDedupRecord, HistoryDedupStore, HistoryPortService, HydrationAdmission,
    HydrationPortService, InMemoryHistoryDedupStore, KnowledgeAdmission, MemoryAdmission,
    MemoryPortService, RemoteAdoptionService, RemoteExtractService, RemoteHistoryService,
    RemoteHydrationService, RemoteKnowledgeFace, RemoteMemoryService, RemoteScopedKnowledgeFace,
    RemoteServePorts, RemoteServePortsComposite, ScopedAdoptionAdmission, ScopedHistoryAdmission,
    ScopedKnowledgeAdmission, HISTORY_OP_DIFF, HISTORY_OP_GET, HISTORY_OP_LIST, HISTORY_OP_PRUNE,
    KNOWLEDGE_OP_ADOPT, KNOWLEDGE_OP_HYDRATE,
};
pub use transport::{
    loopback_transport_pair, LoopbackTransport, LoopbackTransportPair, Transport, TransportError,
};

/// Deepest JSON container nesting one inbound Connect frame may carry.
/// `serde_json`'s default parse limit (128) is too small for a history diff
/// response whose patch value sits at the shared 128-container cap plus the
/// envelope, so frames parse with the recursion limit disabled — but only
/// after this cheap byte-level pre-scan proves the nesting is bounded: a
/// hostile frame must never reach recursive `Value` construction.
pub(crate) const MAX_FRAME_NESTING: usize = 256;

/// Byte-level JSON nesting scan: counts `{`/`[` outside strings, so the
/// pre-scan needs no parse of its own.
fn frame_within_nesting_bound(bytes: &[u8]) -> bool {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for &byte in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > MAX_FRAME_NESTING {
                    return false;
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    true
}

/// Parse one inbound Connect frame under [`MAX_FRAME_NESTING`]. The error
/// form matches `serde_json::from_slice`, so callers keep their existing
/// transport-loss mapping.
pub(crate) fn parse_json_frame(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    if !frame_within_nesting_bound(bytes) {
        return Err(<serde_json::Error as serde::de::Error>::custom(
            "frame nesting exceeds the transport bound",
        ));
    }
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    deserializer.disable_recursion_limit();
    let value = Value::deserialize(&mut deserializer)?;
    // One complete document plus optional trailing whitespace only — the
    // recursion-disabled parse must not accept a valid prefix of a malformed
    // or batched frame (parity with `serde_json::from_slice`).
    deserializer.end()?;
    Ok(value)
}

// ── `port.*` capability map (D4 catalogue) ────────────────────────────────
//
// One product map, two readers: the responder's serve gate and the router's
// selection table. Core keeps its op-only table (`core::dispatch`, which
// answers `None` for `port.*` deliberately), so the product rows live here
// once instead of being re-declared per surface.

/// Optional family capability for the fork timeline query. The core
/// capability table has no `l5-fork` op row (the fork query is a remote
/// `port.*` op), so the product map that requires it owns the one canonical
/// spelling.
const CAPABILITY_L5_FORK: &str = "l5-fork";

/// Required capability for a `port.*` op of the D4 catalogue (frozen
/// contract §5.2), or `None` for an op outside it. Every baseline row
/// requires `spoke-baseline`; the three knowledge ops require
/// `spoke-knowledge` **explicitly** (the knowledge face is their only
/// server, so no flag implies it); the optional
/// families require their negotiated family capability (`l2-computable` /
/// `l5-fork`).
///
/// This is the requirement only — each surface keeps its own evaluation and
/// failure shape (serve-gate deny vs. selection reject), and neither surface
/// gains an op the other does not have.
pub(crate) fn port_op_requirement(op: &str) -> Option<&'static str> {
    match op {
        "port.knowledge.get" => Some(CAPABILITY_SPOKE_KNOWLEDGE),
        "port.knowledge.put" => Some(CAPABILITY_SPOKE_KNOWLEDGE),
        "port.relation.get" => Some(CAPABILITY_SPOKE_BASELINE),
        "port.relation.put" => Some(CAPABILITY_SPOKE_BASELINE),
        "port.scope.list_knowledge_entries" => Some(CAPABILITY_SPOKE_KNOWLEDGE),
        "port.scope.list_timeline_events" => Some(CAPABILITY_SPOKE_BASELINE),
        "port.finding.put" => Some(CAPABILITY_SPOKE_BASELINE),
        "port.rule.list" => Some(CAPABILITY_SPOKE_BASELINE),
        "port.host.list_peer_manifests" => Some(CAPABILITY_SPOKE_BASELINE),
        // Optional families (D4 catalogue): project / compute require the
        // `l2-computable` family capability; the fork timeline query
        // requires `l5-fork` — all evaluated against the negotiated
        // capabilities (both-hello intersection).
        "port.computable.project" => Some(CAPABILITY_L2_COMPUTABLE),
        "port.computable.compute" => Some(CAPABILITY_L2_COMPUTABLE),
        "port.fork.list_timeline_events" => Some(CAPABILITY_L5_FORK),
        _ => None,
    }
}

/// The responder's combined serve gate for one op: the core op table first
/// (which also covers the self-describing `tools.*` family), then the product
/// `port.*` map.
///
/// A core-reserved prefix name with no core-table row is terminal at the core
/// boundary (spoke-knowledge-adoption contract §Connect operation): unknown
/// `knowledge.*` names refuse `op_unsupported` here and are ineligible for the
/// product fallback — custom mappings apply only outside reserved families.
///
/// Named and pure so the serve decision is asserted directly from the shared
/// capability matrix instead of only through the per-table lookups.
pub(crate) fn port_dispatch_allowed(op: &str, negotiated: &[String]) -> bool {
    if reserved_prefix_op(op) {
        return false;
    }
    dispatch_allowed(op, negotiated)
        || port_op_requirement(op)
            .is_some_and(|required| capability_satisfies(negotiated, required))
}

// ── `ke-ownership` conditional requirement (frozen F2) ─────────────────────
//
// One conclusion, three differently shaped integration sites: the responder
// evaluates it as a supplementary gate before probing or calling a provider,
// and the router applies it as a hard manifest filter. Core keeps its
// op-only table (see `core::dispatch`), so the payload-dependent rule lives
// here at the remote product boundary.

/// The remote ops that may declare `payload.scope` — the location the
/// ownership predicate and the declared-Scope validation read. Only these
/// carry a Scope; `extract` and the `tools.*` family never are
/// ownership-gated.
///
/// The three list/query ops require the member; `port.knowledge.get` / `put`
/// accept it optionally (A2-D6). Every entry still takes the `ke-ownership`
/// and `spoke-cognition` conjuncts when it declares the corresponding Scope
/// members.
pub(crate) const SCOPE_BEARING_OPS: [&str; 5] = [
    "port.scope.list_knowledge_entries",
    "port.scope.list_timeline_events",
    "port.fork.list_timeline_events",
    "port.knowledge.get",
    "port.knowledge.put",
];

/// The subset of [`SCOPE_BEARING_OPS`] whose wire request requires `scope`;
/// the remainder accept it optionally (a present scope is still validated).
const REQUIRED_SCOPE_OPS: [&str; 3] = [
    "port.scope.list_knowledge_entries",
    "port.scope.list_timeline_events",
    "port.fork.list_timeline_events",
];

/// Whether `op` accepts an **optional** declared `Scope` (the A2 knowledge
/// ops). Such a present scope demands the negotiated
/// `spoke-knowledge-scoped` marker; the required-scope ops keep their
/// `0.18.1` behaviour untouched.
pub(crate) fn optional_scope_op(op: &str) -> bool {
    SCOPE_BEARING_OPS.contains(&op) && !REQUIRED_SCOPE_OPS.contains(&op)
}

/// Whether a request targets one of [`SCOPE_BEARING_OPS`] or the served
/// `assemble` op **and** declares a non-empty string viewpoint at
/// `payload.scope.viewpoint`.
///
/// `assemble` carries a required `Scope` too, but it is not an optional-scope
/// knowledge op: it is named here instead of joining the sets above so the
/// `spoke-knowledge-scoped` marker keeps its get/put-only semantics.
///
/// Declared-location predicate only — no trimming, normalization, holder
/// lookup, owner comparison or recursive search, and no audience expansion.
/// Whichever value it carries, `viewpoint` is a reader context, never a
/// credential.
pub(crate) fn requires_ownership_capability(op: &str, payload: &Value) -> bool {
    if !(SCOPE_BEARING_OPS.contains(&op) || op == "assemble") {
        return false;
    }
    matches!(
        payload
            .get("scope")
            .and_then(Value::as_object)
            .and_then(|scope| scope.get("viewpoint")),
        Some(Value::String(viewpoint)) if !viewpoint.is_empty()
    )
}

/// Validate a Scope-bearing request's declared Scope: it must be a
/// well-formed `Scope`, and a present `viewpoint` must be a non-empty
/// string. A present JSON `null` is malformed here even though the generated
/// `Scope` decodes it as an absent viewpoint — the "no viewpoint" reading
/// belongs to the key being absent.
///
/// The three list/query ops require the member; `port.knowledge.get` / `put`
/// accept an absent one (A2-D6). Runs at the responder before the provider
/// probe and any host call, so a malformed Scope is an input failure rather
/// than a silent baseline success. Non-Scope-bearing ops are untouched.
///
/// Returns the decoded `Scope` for the ops that carry one, so the dispatch
/// catalogue serves that value instead of decoding the same JSON a second
/// time.
pub(crate) fn validate_scope_declaration(
    op: &str,
    payload: &Value,
) -> Result<Option<Scope>, SpokeReject> {
    if !SCOPE_BEARING_OPS.contains(&op) {
        return Ok(None);
    }
    let invalid = |detail: String| SpokeReject {
        code: SpokeRejectCode::InvalidInput,
        message: format!("invalid {op} payload: {detail}"),
        details: None,
    };
    let Some(scope) = payload.get("scope") else {
        return if REQUIRED_SCOPE_OPS.contains(&op) {
            Err(invalid("missing scope".to_owned()))
        } else {
            Ok(None)
        };
    };
    if let Some(viewpoint) = scope.as_object().and_then(|scope| scope.get("viewpoint")) {
        if !matches!(viewpoint, Value::String(value) if !value.is_empty()) {
            return Err(invalid(
                "scope.viewpoint must be a non-empty string".to_owned(),
            ));
        }
    }
    // A present JSON `null` cognition subtree is malformed shape for the
    // optional-scope knowledge ops: the generated `Scope` decodes it as an
    // absent selection, which would let the marker/cognition gates answer
    // before the shape (A2-D3 shape-first). The required-scope query ops keep
    // their existing deferred §2.2 diagnosis.
    if optional_scope_op(op)
        && matches!(
            scope.as_object().and_then(|scope| scope.get("cognition")),
            Some(Value::Null)
        )
    {
        return Err(invalid("scope.cognition must be an object, not null".to_owned()));
    }
    Scope::deserialize(scope)
        .map(Some)
        .map_err(|error| invalid(error.to_string()))
}

/// The baseline shape verdict for a payload that also declares the optional
/// `Scope.cognition` selection: the same declared-`Scope` gate with that one
/// member removed.
///
/// Used only after the full decode already failed on such a payload, to decide
/// whether the failure belongs to the baseline Scope (which keeps its original
/// shape-first denial) or to the new optional subtree, whose raw §2.2
/// diagnosis then answers instead. Same generated `Scope` decode — no second
/// schema, no re-implemented member list.
pub(crate) fn baseline_scope_shape(op: &str, payload: &Value) -> Result<(), SpokeReject> {
    let Some(scope) = payload.get("scope").and_then(Value::as_object) else {
        return validate_scope_declaration(op, payload).map(|_| ());
    };
    if !scope.contains_key("cognition") {
        return validate_scope_declaration(op, payload).map(|_| ());
    }
    let mut baseline = scope.clone();
    baseline.remove("cognition");
    validate_scope_declaration(op, &serde_json::json!({ "scope": baseline })).map(|_| ())
}

/// Pre-decode presence check for a served `assemble` success (M3): the
/// generated `Option<T>` carriers erase an explicit JSON `null` into `None`,
/// but the schema forbids `null` for these optional members. A present `null`
/// is a transport fault in both stacks, so the dialer checks the authenticated
/// raw payload before the typed decode can discard the distinction. Legal
/// omission stays accepted; only a supplied `null` (or wrong kind) rejects.
pub(crate) fn assemble_success_optional_members_valid(payload: &Value) -> bool {
    let Some(response) = payload.as_object() else {
        return true;
    };
    if let Some(extensions) = response.get("extensions") {
        if !extensions.is_object() {
            return false;
        }
    }
    let Some(packet) = response.get("packet").and_then(Value::as_object) else {
        return true;
    };
    if let Some(cognition) = packet.get("cognition") {
        if !cognition.is_object() {
            return false;
        }
    }
    if let Some(entries) = packet.get("entries").and_then(Value::as_array) {
        for entry in entries {
            if let Some(snippet) = entry.get("snippet") {
                if !snippet.is_string() {
                    return false;
                }
            }
            if !knowledge_view_entry_raw_valid(entry) {
                return false;
            }
        }
    }
    true
}

/// Response-revision composition plus view projection validation for a
/// served `assemble` success (M3/M4): when either composing capability
/// (`spoke-assemble-exclusion` / `spoke-knowledge-view`) was negotiated,
/// every returned `AssembleEntry` must carry its injected revision in the
/// exact-integer domain; under neither capability no entry may carry one. A
/// request that declared a view additionally binds every entry to the
/// requested canonical layers, the outline exactly when L1 is carried, and
/// distinct pinned hydration handles (one per section id). A packet that
/// disagrees with the session's
/// negotiated set or the requested view is a provider fault, never a
/// servable success. Applied by the responder before signing and by the
/// dialer after its typed decode.
pub(crate) fn assemble_response_valid(
    response: &spoke_schemas::AssembleResponse,
    require_revisions: bool,
    view_layers: Option<&[spoke_schemas::KnowledgeViewEntryLayer]>,
) -> bool {
    if view_layers.is_some_and(|layers| layers.is_empty()) {
        return false;
    }
    match response {
        spoke_schemas::AssembleResponse::Variant0 { packet, .. } => {
            packet.entries.iter().all(|entry| {
                let revision_ok = if require_revisions {
                    entry
                        .revision
                        .is_some_and(|revision| revision <= crate::core::jcs::EXACT_INTEGER_BOUND)
                } else {
                    entry.revision.is_none()
                };
                if !revision_ok {
                    return false;
                }
                match view_layers {
                    Some(layers) => {
                        let layers_ok = entry
                            .layers
                            .as_ref()
                            .is_some_and(|got| same_assemble_layers(got, layers));
                        if !layers_ok {
                            return false;
                        }
                        match entry.outline.as_ref() {
                            Some(outline) if layers.len() == 2 => {
                                let mut section_ids =
                                    std::collections::HashSet::with_capacity(outline.len());
                                outline.iter().all(|handle| {
                                    assemble_handle_valid(
                                        handle,
                                        &entry.entry_id,
                                        entry.revision.unwrap_or(0),
                                    ) && section_ids.insert(handle.section_id.as_str())
                                })
                            }
                            None if layers.len() == 1 => true,
                            _ => false,
                        }
                    }
                    None => {
                        entry.layers.is_none() && entry.outline.is_none() && entry.summary.is_none()
                    }
                }
            })
        }
        spoke_schemas::AssembleResponse::Variant1 { .. } => false,
    }
}

fn view_layer_item(
    layer: spoke_schemas::KnowledgeViewEntryLayer,
) -> spoke_schemas::data::knowledge_view::KnowledgeViewEntryLayersItem {
    match layer {
        spoke_schemas::KnowledgeViewEntryLayer::L0 => {
            spoke_schemas::data::knowledge_view::KnowledgeViewEntryLayersItem::L0
        }
        spoke_schemas::KnowledgeViewEntryLayer::L1 => {
            spoke_schemas::data::knowledge_view::KnowledgeViewEntryLayersItem::L1
        }
    }
}

fn same_view_layers(
    got: &[spoke_schemas::data::knowledge_view::KnowledgeViewEntryLayersItem],
    expected: &[spoke_schemas::KnowledgeViewEntryLayer],
) -> bool {
    got.len() == expected.len()
        && got
            .iter()
            .zip(expected)
            .all(|(got, expected)| *got == view_layer_item(*expected))
}

fn same_assemble_layers(
    got: &[spoke_schemas::ops::assemble_response::Shared0LayersItem],
    expected: &[spoke_schemas::KnowledgeViewEntryLayer],
) -> bool {
    use spoke_schemas::ops::assemble_response::Shared0LayersItem;
    got.len() == expected.len()
        && got.iter().zip(expected).all(|(got, expected)| {
            matches!(
                (got, expected),
                (Shared0LayersItem::L0, spoke_schemas::KnowledgeViewEntryLayer::L0)
                    | (Shared0LayersItem::L1, spoke_schemas::KnowledgeViewEntryLayer::L1)
            )
        })
}

/// One served bare `KnowledgeViewEntry`, bound to the request's canonical
/// layers and, for a bare get, its entry selector: closed member set,
/// non-empty name, canonical layers, and a pinned outline exactly when L1 is
/// carried, with one handle per section id. Shared by the get/list client
/// validation and (through the outline/handle rules) assemble entry
/// validation.
pub(crate) fn knowledge_view_entry_valid(
    entry: &spoke_schemas::KnowledgeViewEntry,
    layers: &[spoke_schemas::KnowledgeViewEntryLayer],
    expected_entry_id: Option<&str>,
) -> bool {
    if layers.is_empty() || entry.canonical_name.is_empty() {
        return false;
    }
    if expected_entry_id.is_some_and(|id| entry.entry_id != id) {
        return false;
    }
    if !same_view_layers(&entry.layers, layers) {
        return false;
    }
    match entry.outline.as_ref() {
        Some(outline) if layers.len() == 2 => {
            let mut section_ids = std::collections::HashSet::with_capacity(outline.len());
            outline.iter().all(|handle| {
                hydration_handle_valid(handle, &entry.entry_id, entry.revision)
                    && section_ids.insert(handle.section_id.as_str())
            })
        }
        None if layers.len() == 1 => true,
        _ => false,
    }
}

/// Request-aware `knowledge.hydrate` success validation
/// (spoke-knowledge-view hydration contract §Request-aware success
/// validation): the session negotiated `spoke-knowledge-view`; the payload
/// is the closed `{spans}` object; each span is a closed `{handle, text}`
/// whose handle deep-equals one requested handle, at most once, in request
/// order (a subsequence); each text's UTF-8 length equals the handle's
/// `byte_size`; and a carried `digest` is recomputed over the text bytes.
///
/// Exact-integer members (`revision`, `byte_size`, `byte_range.start`,
/// `byte_range.end`) compare by value across integral int/float spellings;
/// a duplicate `(entry_id, revision, section_id)` identity on either side
/// is rejected even when labels differ or the response returns no span.
pub fn knowledge_hydrate_response_valid(
    payload: &Value,
    handles: &[HydrationHandle],
    negotiated: bool,
) -> bool {
    validated_knowledge_hydrate_response(payload, handles, negotiated).is_some()
}

/// [`knowledge_hydrate_response_valid`] plus the normalized payload: on
/// success every integral-float spelling of the four exact-integer handle
/// members is respelled as the equal integer, so the typed decode cannot
/// reject a handle the request already accepted.
pub fn validated_knowledge_hydrate_response(
    payload: &Value,
    handles: &[HydrationHandle],
    negotiated: bool,
) -> Option<Value> {
    if !negotiated {
        return None;
    }
    // A duplicate requested identity makes every success ambiguous, whether
    // or not the response carries any span.
    let mut requested_identities = HashSet::with_capacity(handles.len());
    for handle in handles {
        if !requested_identities.insert((
            handle.entry_id.as_str(),
            handle.revision,
            handle.section_id.as_str(),
        )) {
            return None;
        }
    }
    let payload = normalize_hydration_integers(payload)?;
    let spans = payload.get("spans")?.as_array()?;
    let requested: Vec<Value> = handles
        .iter()
        .map(|handle| serde_json::to_value(handle).ok())
        .collect::<Option<Vec<_>>>()?;
    let mut returned_identities = HashSet::with_capacity(spans.len());
    let mut cursor = 0usize;
    for span in spans {
        let span = span.as_object()?;
        let text = span.get("text")?.as_str()?;
        let returned = span.get("handle")?;
        let index = (cursor..requested.len()).find(|&i| &requested[i] == returned)?;
        cursor = index + 1;
        let requested_handle = &handles[index];
        if !returned_identities.insert((
            requested_handle.entry_id.as_str(),
            requested_handle.revision,
            requested_handle.section_id.as_str(),
        )) {
            return None;
        }
        let byte_size = u64::try_from(requested_handle.byte_size).ok()?;
        if byte_size != text.len() as u64 {
            return None;
        }
        if let Some(digest) = &requested_handle.digest {
            if sha256_hex(text.as_bytes()) != *digest.value {
                return None;
            }
        }
    }
    Some(payload)
}

/// The closed `{spans:[{handle,text}]}` shape with the four exact-integer
/// handle members normalized from integral-float spellings to integers.
fn normalize_hydration_integers(payload: &Value) -> Option<Value> {
    let object = payload.as_object()?;
    if object.len() != 1 || !object.contains_key("spans") {
        return None;
    }
    let spans = object.get("spans")?.as_array()?;
    let mut normalized = Vec::with_capacity(spans.len());
    for span in spans {
        let span = span.as_object()?;
        if span.len() != 2 || !span.contains_key("handle") || !span.contains_key("text") {
            return None;
        }
        let text = span.get("text")?;
        if !text.is_string() {
            return None;
        }
        let mut handle = span.get("handle")?.clone();
        normalize_handle_integer_members(&mut handle)?;
        let mut span_object = serde_json::Map::with_capacity(2);
        span_object.insert("handle".into(), handle);
        span_object.insert("text".into(), text.clone());
        normalized.push(Value::Object(span_object));
    }
    let mut out = serde_json::Map::with_capacity(1);
    out.insert("spans".into(), Value::Array(normalized));
    Some(Value::Object(out))
}

fn normalize_handle_integer_members(handle: &mut Value) -> Option<()> {
    let object = handle.as_object_mut()?;
    for member in ["revision", "byte_size"] {
        normalize_integral_member(object.get_mut(member)?)?;
    }
    if let Some(range) = object.get_mut("byte_range") {
        let range = range.as_object_mut()?;
        for member in ["start", "end"] {
            normalize_integral_member(range.get_mut(member)?)?;
        }
    }
    Some(())
}

fn normalize_integral_member(value: &mut Value) -> Option<()> {
    let number = value.as_number()?;
    if number.is_u64() || number.is_i64() {
        return Some(());
    }
    let float = number.as_f64()?;
    if !float.is_finite()
        || float.fract() != 0.0
        || float < 0.0
        || float > crate::core::jcs::EXACT_INTEGER_BOUND as f64
    {
        return None;
    }
    *value = Value::from(float as u64);
    Some(())
}

/// Lowercase hex SHA-256 over the text bytes.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// A pinned section handle: non-empty section/label, parent entry/revision
/// equality, and a complete bounded half-open byte range whose width equals
/// `byte_size` in the exact-integer `[0, 2^53]` domain. A digest, when
/// present, is a lowercase sha256 hex.
fn hydration_handle_valid(
    handle: &spoke_schemas::HydrationHandle,
    parent_entry_id: &str,
    parent_revision: u64,
) -> bool {
    handle_parts_valid(
        &handle.section_id,
        &handle.label,
        &handle.entry_id,
        parent_entry_id,
        handle.revision,
        parent_revision,
        handle.byte_size,
        handle
            .byte_range
            .as_ref()
            .map(|range| (range.start, range.end)),
        handle.digest.as_ref().map(|digest| {
            (
                matches!(
                    digest.algorithm,
                    spoke_schemas::data::knowledge_view::HydrationHandleDigestAlgorithm::Sha256
                ),
                digest.value.as_str(),
            )
        }),
    )
}

/// Assemble-entry handle validation: the assemble response re-declares its
/// own `HydrationHandle`/`Shared0` wire types, so the same field rules are
/// applied to those.
fn assemble_handle_valid(
    handle: &spoke_schemas::ops::assemble_response::HydrationHandle,
    parent_entry_id: &str,
    parent_revision: u64,
) -> bool {
    handle_parts_valid(
        &handle.section_id,
        &handle.label,
        &handle.entry_id,
        parent_entry_id,
        handle.revision,
        parent_revision,
        handle.byte_size,
        handle
            .byte_range
            .as_ref()
            .map(|range| (range.start, range.end)),
        handle.digest.as_ref().map(|digest| {
            (
                matches!(
                    digest.algorithm,
                    spoke_schemas::ops::assemble_response::HydrationHandleDigestAlgorithm::Sha256
                ),
                digest.value.as_str(),
            )
        }),
    )
}

#[allow(clippy::too_many_arguments)]
fn handle_parts_valid(
    section_id: &str,
    label: &str,
    entry_id: &str,
    parent_entry_id: &str,
    revision: u64,
    parent_revision: u64,
    byte_size: i64,
    byte_range: Option<(i64, i64)>,
    digest: Option<(bool, &str)>,
) -> bool {
    const BOUND: i64 = 1 << 53;
    if section_id.is_empty() || label.is_empty() {
        return false;
    }
    if entry_id != parent_entry_id || revision != parent_revision {
        return false;
    }
    if !(0..=BOUND).contains(&byte_size) {
        return false;
    }
    if let Some((start, end)) = byte_range {
        if !(0..=BOUND).contains(&start)
            || !(0..=BOUND).contains(&end)
            || start > end
            || end - start != byte_size
        {
            return false;
        }
    }
    if let Some((is_sha256, value)) = digest {
        if !is_sha256
            || value.len() != 64
            || !value
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod capability_matrix {
    use super::{port_dispatch_allowed, port_op_requirement, select_peer_for_op, SelectablePeer};
    use crate::core::{assemble_exclusion_requirement_present, capability_satisfies, required_capability};
    use serde_json::{json, Value};
    use spoke_operations::SpokeResult;

    /// A payload valid for the row's op (Scope-bearing rows declare a Scope,
    /// no `viewpoint` — the row's capability is the only gate under test).
    fn payload_for(op: &str) -> Value {
        match op {
            "port.scope.list_knowledge_entries" | "port.scope.list_timeline_events" => {
                json!({ "scope": { "scope_id": "s" } })
            }
            "port.knowledge.get" => json!({ "entry_id": "e" }),
            "port.knowledge.put" => json!({ "entry": {} }),
            _ => json!({}),
        }
    }

    /// One candidate whose manifest advertises exactly the row's negotiated
    /// capabilities, so selection's answer follows from that set alone.
    fn candidate(negotiated: &[String]) -> SelectablePeer {
        SelectablePeer {
            peer_id: "peer-matrix".to_string(),
            manifest: serde_json::from_value(json!({
                "schema_version": 1,
                "host_id": "h-matrix",
                "roles": ["data-store"],
                "capabilities": negotiated,
                "namespaces": ["ns"],
                "extensions": {},
            }))
            .expect("manifest shaped with the row's negotiated capabilities"),
        }
    }

    // The crate reads its own fixture; byte equality with the TS copy is
    // enforced outside the crate by `tooling/connect/golden-vector-sync.mjs`,
    // so a packaged crate never depends on a sibling package's path.
    const FIXTURE: &str = include_str!("../../tests/fixtures/capability-matrix.json");

    #[test]
    fn the_op_tables_match_the_shared_capability_matrix() {
        let matrix: serde_json::Value =
            serde_json::from_str(FIXTURE).expect("capability matrix is valid JSON");
        let cases = matrix["cases"]
            .as_array()
            .expect("cases is an array of matrix rows");
        assert!(!cases.is_empty(), "the matrix must carry at least one case");

        for case in cases {
            let op = case["op"].as_str().expect("op is a string");
            let table = case["table"].as_str().expect("table is a string");
            let negotiated: Vec<String> = case["negotiated"]
                .as_array()
                .expect("negotiated is an array")
                .iter()
                .map(|cap| {
                    cap.as_str()
                        .expect("negotiated capabilities are strings")
                        .to_owned()
                })
                .collect();
            let expected_required = case["required"].as_str().expect("required is a string");
            let expected_allowed = case["allowed"].as_bool().expect("allowed is a boolean");

            let required = match table {
                "core" => required_capability(op),
                "product" => port_op_requirement(op),
                other => panic!("{op}: unknown table {other}"),
            };
            assert_eq!(
                required,
                Some(expected_required),
                "{op}: {table} table requirement drifted from the shared matrix"
            );
            assert_eq!(
                capability_satisfies(&negotiated, expected_required),
                expected_allowed,
                "{op}: dispatch verdict drifted for negotiated {negotiated:?}"
            );

            // The responder's actual combined gate, not just the row's owning
            // table: a core-table entry for a `port.*` op would otherwise pass
            // both lookups above while admitting the wrong session.
            assert_eq!(
                port_dispatch_allowed(op, &negotiated),
                expected_allowed,
                "{op}: serve gate drifted for negotiated {negotiated:?}"
            );
            if op.starts_with("port.") {
                assert!(
                    required_capability(op).is_none(),
                    "{op}: the core table must not claim a `port.*` op"
                );
            }

            // The real selection path, not just the table lookup: one
            // candidate carrying exactly this row's negotiated set must be
            // selected for an allowed row and rejected for a denied one.
            match (
                expected_allowed,
                select_peer_for_op(&[candidate(&negotiated)], op, &payload_for(op)),
            ) {
                (true, SpokeResult::Ok(peer)) => assert_eq!(
                    peer.peer_id, "peer-matrix",
                    "{op}: router selected an unexpected peer"
                ),
                (true, SpokeResult::Reject(reject)) => panic!(
                    "{op}: router rejected an allowed row for negotiated {negotiated:?}: {reject:?}"
                ),
                (false, SpokeResult::Ok(peer)) => panic!(
                    "{op}: router selected {} for a denied row with negotiated {negotiated:?}",
                    peer.peer_id
                ),
                (false, SpokeResult::Reject(_)) => {}
            }
        }
    }

    /// The payload-dependent `assemble` exclusion matrix: the denied-carrier
    /// predicate, the router's selection verdict (static row + exclusion
    /// conjunct), and the invariant that the static serve gate keeps
    /// answering for the op row only.
    #[test]
    fn the_assemble_exclusion_cases_match_the_router_and_the_predicate() {
        let matrix: serde_json::Value =
            serde_json::from_str(FIXTURE).expect("capability matrix is valid JSON");
        let cases = matrix["assemble_exclusion_cases"]
            .as_array()
            .expect("assemble_exclusion_cases is an array");
        assert!(
            !cases.is_empty(),
            "the matrix must carry assemble exclusion cases"
        );

        for case in cases {
            let name = case["name"].as_str().expect("name is a string");
            let op = case["op"].as_str().expect("op is a string");
            let payload = case["payload"].clone();
            let negotiated: Vec<String> = case["negotiated"]
                .as_array()
                .expect("negotiated is an array")
                .iter()
                .map(|cap| cap.as_str().expect("capabilities are strings").to_owned())
                .collect();
            let expected = &case["expected"];

            assert_eq!(
                assemble_exclusion_requirement_present(op, &payload),
                expected["requirement_present"]
                    .as_bool()
                    .expect("requirement_present is a boolean"),
                "{name}: declared-carrier predicate"
            );

            let allowed = expected["allowed"]
                .as_bool()
                .expect("expected.allowed is a boolean");
            match (allowed, select_peer_for_op(&[candidate(&negotiated)], op, &payload)) {
                (true, SpokeResult::Ok(peer)) => assert_eq!(
                    peer.peer_id, "peer-matrix",
                    "{name}: router selected an unexpected peer"
                ),
                (true, SpokeResult::Reject(reject)) => panic!(
                    "{name}: router rejected an allowed case for negotiated {negotiated:?}: {reject:?}"
                ),
                (false, SpokeResult::Ok(peer)) => panic!(
                    "{name}: router selected {} for a denied case with negotiated {negotiated:?}",
                    peer.peer_id
                ),
                (false, SpokeResult::Reject(reject)) => {
                    assert_eq!(
                        reject.details.as_ref().and_then(|details| details.get("wire_code")),
                        Some(&serde_json::json!("no_capable_peer")),
                        "{name}: {reject:?}"
                    );
                    if let Some(required) = expected["required"].as_str() {
                        assert!(
                            reject.message.contains(required),
                            "{name}: the deny must name {required}: {}",
                            reject.message
                        );
                    }
                }
            }

            // The static serve gate answers for the op row only; the
            // payload-dependent conjunct never moves into it.
            assert_eq!(
                port_dispatch_allowed(op, &negotiated),
                capability_satisfies(&negotiated, "spoke-baseline"),
                "{name}: static gate must stay op-only"
            );
        }
    }

    /// Reserved `knowledge.*` unknowns refuse at the core boundary: the
    /// combined gate never reaches the product-map fallback for an
    /// unregistered reserved name (spoke-knowledge-adoption contract
    /// §Connect operation), even with every capability negotiated.
    #[test]
    fn reserved_knowledge_unknowns_never_reach_the_product_map() {
        let negotiated: Vec<String> = [
            "spoke-baseline",
            "spoke-knowledge",
            "spoke-knowledge-adoption",
            "spoke-history",
        ]
        .iter()
        .map(|cap| (*cap).to_owned())
        .collect();
        for op in [
            "knowledge.made_up",
            "knowledge.entries.delete",
            "knowledge.adopt.v2",
        ] {
            assert!(
                !port_dispatch_allowed(op, &negotiated),
                "{op}: a reserved unknown must refuse before any product map"
            );
            assert!(
                matches!(
                    select_peer_for_op(&[candidate(&negotiated)], op, &payload_for(op)),
                    SpokeResult::Reject(_)
                ),
                "{op}: router selection must refuse a reserved unknown"
            );
        }
        // The registered row still serves under both required capabilities.
        assert!(
            port_dispatch_allowed("knowledge.adopt", &negotiated),
            "knowledge.adopt: the registered op must serve"
        );
        // A name outside the reserved family still takes the fallback — the
        // refusal is reservation, not prefix-blindness: `memory.*` is
        // core-owned (denied without its capability is irrelevant here), so
        // prove the fallback lives for a `port.*` row instead.
        assert!(
            port_dispatch_allowed("port.relation.get", &negotiated),
            "port.relation.get: the product map still applies outside reserved families"
        );
    }

    /// The payload-dependent knowledge-view matrix: the declared-carrier
    /// predicate, the router's selection verdict (static row + view
    /// conjunct), and the invariant that the static serve gate keeps
    /// answering for the op row only.
    #[test]
    fn the_knowledge_view_cases_match_the_router_and_the_predicate() {
        use crate::core::knowledge_view_requirement_present;

        let matrix: serde_json::Value =
            serde_json::from_str(FIXTURE).expect("capability matrix is valid JSON");
        let cases = matrix["knowledge_view_cases"]
            .as_array()
            .expect("knowledge_view_cases is an array");
        assert!(
            !cases.is_empty(),
            "the matrix must carry knowledge view cases"
        );

        for case in cases {
            let name = case["name"].as_str().expect("name is a string");
            let op = case["op"].as_str().expect("op is a string");
            let payload = case["payload"].clone();
            let negotiated: Vec<String> = case["negotiated"]
                .as_array()
                .expect("negotiated is an array")
                .iter()
                .map(|cap| cap.as_str().expect("capabilities are strings").to_owned())
                .collect();
            let expected = &case["expected"];

            assert_eq!(
                knowledge_view_requirement_present(op, &payload),
                expected["requirement_present"]
                    .as_bool()
                    .expect("requirement_present is a boolean"),
                "{name}: declared-carrier predicate"
            );

            let allowed = expected["allowed"]
                .as_bool()
                .expect("expected.allowed is a boolean");
            match (allowed, select_peer_for_op(&[candidate(&negotiated)], op, &payload)) {
                (true, SpokeResult::Ok(peer)) => assert_eq!(
                    peer.peer_id, "peer-matrix",
                    "{name}: router selected an unexpected peer"
                ),
                (true, SpokeResult::Reject(reject)) => panic!(
                    "{name}: router rejected an allowed case for negotiated {negotiated:?}: {reject:?}"
                ),
                (false, SpokeResult::Ok(peer)) => panic!(
                    "{name}: router selected {} for a denied case with negotiated {negotiated:?}",
                    peer.peer_id
                ),
                (false, SpokeResult::Reject(reject)) => {
                    assert_eq!(
                        reject.details.as_ref().and_then(|details| details.get("wire_code")),
                        Some(&serde_json::json!("no_capable_peer")),
                        "{name}: {reject:?}"
                    );
                    if let Some(required) = expected["required"].as_str() {
                        assert!(
                            reject.message.contains(required),
                            "{name}: the deny must name {required}: {}",
                            reject.message
                        );
                    }
                }
            }

            // The static gate answers for the op row only: a payload-
            // dependent denial never moves into it.
            assert_eq!(
                port_dispatch_allowed(op, &negotiated),
                capability_satisfies(
                    &negotiated,
                    if op == "assemble" {
                        "spoke-baseline"
                    } else {
                        "spoke-knowledge"
                    }
                ),
                "{name}: static gate must stay op-only"
            );
        }
    }
}

#[cfg(test)]
mod scope_declaration {
    use super::{optional_scope_op, validate_scope_declaration};
    use serde_json::json;

    const REQUIRED_SCOPE_OPS: [&str; 3] = [
        "port.scope.list_knowledge_entries",
        "port.scope.list_timeline_events",
        "port.fork.list_timeline_events",
    ];

    #[test]
    fn get_and_put_accept_an_absent_scope_while_the_query_ops_require_one() {
        for op in REQUIRED_SCOPE_OPS {
            assert!(!optional_scope_op(op));
            assert!(
                validate_scope_declaration(op, &json!({})).is_err(),
                "{op}: a missing scope is an input failure"
            );
        }
        for op in ["port.knowledge.get", "port.knowledge.put"] {
            assert!(optional_scope_op(op));
            assert!(
                matches!(
                    validate_scope_declaration(op, &json!({ "entry_id": "e" })),
                    Ok(None)
                ),
                "{op}: an absent scope keeps 0.18.1 behaviour"
            );
            match validate_scope_declaration(op, &json!({ "scope": { "scope_id": "s" } })) {
                Ok(Some(scope)) => assert_eq!(scope.scope_id.as_str(), "s"),
                other => panic!("{op}: a well-formed scope must decode, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_present_null_scope_is_malformed_on_every_scope_bearing_op() {
        for op in REQUIRED_SCOPE_OPS
            .into_iter()
            .chain(["port.knowledge.get", "port.knowledge.put"])
        {
            assert!(
                validate_scope_declaration(op, &json!({ "scope": null })).is_err(),
                "{op}: a present null scope is never read as absent"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{frame_within_nesting_bound, parse_json_frame, MAX_FRAME_NESTING};

    fn nested_json(depth: usize) -> Vec<u8> {
        format!("{}{}", "[".repeat(depth), "]".repeat(depth)).into_bytes()
    }

    #[test]
    fn frame_nesting_cap_admits_the_bound_and_refuses_the_next_level() {
        let at_cap = nested_json(MAX_FRAME_NESTING);
        assert!(frame_within_nesting_bound(&at_cap));
        assert!(
            parse_json_frame(&at_cap).is_ok(),
            "a frame at the nesting bound parses"
        );

        let over_cap = nested_json(MAX_FRAME_NESTING + 1);
        assert!(!frame_within_nesting_bound(&over_cap));
        let error = parse_json_frame(&over_cap).expect_err("the next level refuses");
        assert!(
            error
                .to_string()
                .contains("frame nesting exceeds the transport bound"),
            "the pre-scan must refuse before the recursion-disabled parse: {error}"
        );
    }

    #[test]
    fn frame_scanner_ignores_brackets_and_escaped_quotes_inside_strings() {
        // More bracket characters than the cap, all inert inside one string
        // value: the scanner must count zero of them.
        let inert = "[{".repeat(MAX_FRAME_NESTING * 4);
        let document = format!(
            "{{\"text\":\"{inert}\",\"escaped\":\"\\\"{inert}\\\"\"}}"
        );
        assert!(frame_within_nesting_bound(document.as_bytes()));
        assert!(parse_json_frame(document.as_bytes()).is_ok());

        // An escaped quote does not close the string: the brackets that
        // follow it stay inert.
        let escaped = br#"{"text":"\"[[[[[","tail":1}"#;
        assert!(frame_within_nesting_bound(escaped));
        assert!(parse_json_frame(escaped).is_ok());
    }

    #[test]
    fn frame_parser_accepts_one_complete_document_only() {
        assert!(parse_json_frame(br#"{"a":1}"#).is_ok());
        assert!(
            parse_json_frame(b"{\"a\":1}\n\t ").is_ok(),
            "trailing whitespace is allowed"
        );
        assert!(
            parse_json_frame(br#"{"a":1} trailing"#).is_err(),
            "trailing non-whitespace is malformed"
        );
        assert!(
            parse_json_frame(br#"{"a":1}{"b":2}"#).is_err(),
            "a second document is malformed"
        );
    }
}

/// Raw pre-decode check for a bare/assemble view entry: a present `null`
/// on the optional members (`summary`, `layers`, `outline`) or on a nested
/// handle member (`byte_range`, `digest`, range/digest fields) is malformed,
/// even though the generated `Option<T>` decoders collapse it to absent.
/// Legal omission stays accepted.
pub(crate) fn knowledge_view_entry_raw_valid(value: &Value) -> bool {
    let Some(entry) = value.as_object() else {
        return false;
    };
    view_entry_raw_valid(entry)
}

fn view_entry_raw_valid(entry: &serde_json::Map<String, Value>) -> bool {
    for member in ["summary", "layers", "outline"] {
        if entry.get(member).is_some_and(Value::is_null) {
            return false;
        }
    }
    if let Some(outline) = entry.get("outline") {
        let Some(handles) = outline.as_array() else {
            return false;
        };
        if !handles.iter().all(handle_raw_valid) {
            return false;
        }
    }
    true
}

fn handle_raw_valid(handle: &Value) -> bool {
    let Some(handle) = handle.as_object() else {
        return false;
    };
    for member in ["byte_range", "digest", "byte_size", "section_id", "label", "entry_id", "revision"] {
        if handle.get(member).is_some_and(Value::is_null) {
            return false;
        }
    }
    if let Some(range) = handle.get("byte_range") {
        let Some(range) = range.as_object() else {
            return false;
        };
        if range
            .iter()
            .any(|(member, value)| matches!(member.as_str(), "start" | "end") && value.is_null())
        {
            return false;
        }
    }
    if let Some(digest) = handle.get("digest") {
        let Some(digest) = digest.as_object() else {
            return false;
        };
        if digest.iter().any(|(member, value)| {
            matches!(member.as_str(), "algorithm" | "value") && value.is_null()
        }) {
            return false;
        }
    }
    true
}

/// List counterpart: every element is a bare view entry.
pub(crate) fn knowledge_view_list_raw_valid(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|entries| entries.iter().all(knowledge_view_entry_raw_valid))
}

#[cfg(test)]
mod knowledge_view_response {
    use super::{assemble_response_valid, knowledge_view_entry_valid};
    use serde_json::json;
    use spoke_schemas::{KnowledgeViewEntry, KnowledgeViewEntryLayer};

    const L0: [KnowledgeViewEntryLayer; 1] = [KnowledgeViewEntryLayer::L0];
    const L01: [KnowledgeViewEntryLayer; 2] =
        [KnowledgeViewEntryLayer::L0, KnowledgeViewEntryLayer::L1];

    fn view_entry(overrides: serde_json::Value) -> KnowledgeViewEntry {
        let mut entry = json!({
            "entry_id": "ke-a",
            "entry_type": "note",
            "canonical_name": "A",
            "revision": 4,
            "layers": ["l0", "l1"],
            "summary": "alpha",
            "outline": [{
                "entry_id": "ke-a",
                "revision": 4,
                "section_id": "intro",
                "label": "Intro",
                "byte_size": 5,
                "byte_range": {"start": 0, "end": 5},
                "digest": {"algorithm": "sha256", "value":
                    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
            }],
        });
        if let (Some(entry), Some(patch)) = (entry.as_object_mut(), overrides.as_object()) {
            for (key, value) in patch {
                entry.insert(key.clone(), value.clone());
            }
        }
        serde_json::from_value(entry).expect("shaped view entry decodes")
    }

    #[test]
    fn bare_view_success_binds_layers_entry_selector_and_pinned_outline() {
        let entry = view_entry(json!({}));
        assert!(knowledge_view_entry_valid(&entry, &L01, Some("ke-a")));
        assert!(!knowledge_view_entry_valid(&entry, &L01, Some("ke-b")));
        assert!(!knowledge_view_entry_valid(&entry, &L0, None));

        // Outline is present exactly when l1 is carried.
        let mut l0 = view_entry(json!({"layers": ["l0"]}));
        l0.outline = None;
        assert!(knowledge_view_entry_valid(&l0, &L0, None));
        let l0_with_outline = view_entry(json!({"layers": ["l0"]}));
        assert!(!knowledge_view_entry_valid(&l0_with_outline, &L0, None));
        let mut l1_without_outline = view_entry(json!({}));
        l1_without_outline.outline = None;
        assert!(!knowledge_view_entry_valid(&l1_without_outline, &L01, None));

        // Handle width must equal byte_size and pin the parent.
        let bad_width = view_entry(json!({
            "outline": [{
                "entry_id": "ke-a", "revision": 4, "section_id": "intro",
                "label": "Intro", "byte_size": 6,
                "byte_range": {"start": 0, "end": 5},
            }],
        }));
        assert!(!knowledge_view_entry_valid(&bad_width, &L01, None));
        let bad_pin = view_entry(json!({
            "outline": [{
                "entry_id": "ke-a", "revision": 3, "section_id": "intro",
                "label": "Intro", "byte_size": 5,
            }],
        }));
        assert!(!knowledge_view_entry_valid(&bad_pin, &L01, None));

        // Repeated section handles conflict; distinct sections remain valid.
        let duplicate_handles = view_entry(json!({
            "outline": [{
                "entry_id": "ke-a", "revision": 4, "section_id": "intro",
                "label": "Intro", "byte_size": 5,
            }, {
                "entry_id": "ke-a", "revision": 4, "section_id": "intro",
                "label": "Intro", "byte_size": 5,
            }],
        }));
        assert!(!knowledge_view_entry_valid(&duplicate_handles, &L01, None));
        let distinct_handles = view_entry(json!({
            "outline": [{
                "entry_id": "ke-a", "revision": 4, "section_id": "intro",
                "label": "Intro", "byte_size": 5,
            }, {
                "entry_id": "ke-a", "revision": 4, "section_id": "body",
                "label": "Body", "byte_size": 5,
            }],
        }));
        assert!(knowledge_view_entry_valid(&distinct_handles, &L01, None));
    }

    #[test]
    fn assemble_success_binds_requested_view_layers() {
        let response: spoke_schemas::AssembleResponse = serde_json::from_value(json!({
            "packet": {
                "schema_version": 1,
                "packet_id": "assemble:scope-a",
                "entries": [{
                    "entry_id": "ke-a",
                    "entry_type": "note",
                    "canonical_name": "A",
                    "revision": 4,
                    "layers": ["l0", "l1"],
                    "summary": "alpha",
                    "outline": [{
                        "entry_id": "ke-a", "revision": 4, "section_id": "intro",
                        "label": "Intro", "byte_size": 0,
                    }],
                }],
                "extensions": {},
            },
        }))
        .expect("shaped assemble success decodes");
        assert!(assemble_response_valid(&response, true, Some(&L01)));
        assert!(!assemble_response_valid(&response, true, Some(&L0)));
        assert!(!assemble_response_valid(&response, true, Some(&[])));
        // A view request that was never negotiated can never be a success.
        assert!(!assemble_response_valid(&response, true, None));

        let duplicated: spoke_schemas::AssembleResponse = serde_json::from_value(json!({
            "packet": {
                "schema_version": 1,
                "packet_id": "assemble:scope-a",
                "entries": [{
                    "entry_id": "ke-a",
                    "entry_type": "note",
                    "canonical_name": "A",
                    "revision": 4,
                    "layers": ["l0", "l1"],
                    "summary": "alpha",
                    "outline": [{
                        "entry_id": "ke-a", "revision": 4, "section_id": "intro",
                        "label": "Intro", "byte_size": 0,
                    }, {
                        "entry_id": "ke-a", "revision": 4, "section_id": "intro",
                        "label": "Intro", "byte_size": 0,
                    }],
                }],
                "extensions": {},
            },
        }))
        .expect("shaped assemble success decodes");
        assert!(!assemble_response_valid(&duplicated, true, Some(&L01)));
    }
}

#[cfg(test)]
mod assemble_response_revisions {
    use super::assemble_response_valid;
    use serde_json::{json, Value};
    use spoke_schemas::AssembleResponse;

    fn response(entries: Vec<Value>) -> AssembleResponse {
        serde_json::from_value(json!({
            "packet": {
                "schema_version": 1,
                "packet_id": "assemble:scope-a",
                "entries": entries,
                "extensions": {},
            },
        }))
        .expect("a shaped assemble success decodes")
    }

    fn entry(entry_id: &str, revision: Option<u64>) -> Value {
        let mut entry = json!({
            "entry_id": entry_id,
            "entry_type": "note",
            "canonical_name": entry_id,
        });
        if let Some(revision) = revision {
            entry["revision"] = json!(revision);
        }
        entry
    }

    #[test]
    fn requires_the_injected_revision_exactly_when_a_composing_capability_is_negotiated() {
        assert!(assemble_response_valid(
            &response(vec![entry("ke-a", Some(1)), entry("ke-b", Some(0))]),
            true,
            None,
        ));
        // A missing capability-gated revision is a provider fault.
        assert!(!assemble_response_valid(
            &response(vec![entry("ke-a", None)]),
            true,
            None,
        ));
        // Under neither capability an injected revision is equally invalid.
        assert!(assemble_response_valid(
            &response(vec![entry("ke-a", None)]),
            false,
            None,
        ));
        assert!(!assemble_response_valid(
            &response(vec![entry("ke-a", Some(1))]),
            false,
            None,
        ));
        // The exact-integer domain is enforced on the composed value.
        assert!(assemble_response_valid(
            &response(vec![entry("ke-a", Some(1 << 53))]),
            true,
            None,
        ));
    }
}
