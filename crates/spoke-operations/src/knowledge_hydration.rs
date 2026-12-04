//! Pinned hydration for `knowledge.hydrate` (spoke-knowledge-view).
//!
//! Shape-validates a `KnowledgeHydrateRequest`, then asks the standalone
//! hydration port for exactly one span per handle in request order,
//! re-authorizing nothing on the provider's behalf. A provider absence
//! (`None`) omits the span; a provider reject passes through unchanged; a span
//! failing echo/length/digest verification rejects the whole request.

use crate::adapter::ports::KnowledgeHydrationPorts;
use crate::knowledge_view::KNOWLEDGE_VIEW_CAPABILITY;
use crate::result::{spoke_ok, spoke_reject, SpokeReject, SpokeRejectCode, SpokeResult};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use spoke_schemas::data::knowledge_view::{
    HydrationHandleByteRange, HydrationHandleDigest, HydrationHandleDigestAlgorithm,
    HydrationHandleDigestValue, HydrationHandleLabel, HydrationHandleSectionId,
};
use spoke_schemas::{
    HydrationHandle, KnowledgeHydrateResponse, KnowledgeHydrateSpan, Principal, Scope,
};
use std::collections::HashSet;

/// Bounded handle set accepted by `knowledge.hydrate` (`maxItems: 1000`).
pub const MAX_HYDRATION_HANDLES: usize = 1000;

/// Protocol-facing port method named by `CAPABILITY_PORT_MISSING` details.
const PORT_METHOD: &str = "readKnowledgeHydrationSpan";

/// Largest exactly representable integral JSON number (`2^53`).
const MAX_BYTE_OFFSET: f64 = 9_007_199_254_740_992.0;

fn shape_reject<T>(field: &str, message: &str) -> SpokeResult<T> {
    spoke_reject(
        SpokeRejectCode::InvalidInput,
        message,
        json!({ "field": field }).as_object().cloned(),
    )
}

/// Read one wire number as an exact integer in `[0, 2^53]`.
///
/// Integral float spellings are the same wire number JavaScript reads
/// (`1.0` ≡ `1`); an exact integer token keeps its own value, so `2^53 + 1`
/// is refused without an `f64` round-trip.
fn byte_offset(value: &Value) -> Option<u64> {
    if let Some(integer) = value.as_u64() {
        return (integer <= MAX_BYTE_OFFSET as u64).then_some(integer);
    }
    let float = value.as_f64()?;
    if float.fract() == 0.0 && (0.0..=MAX_BYTE_OFFSET).contains(&float) {
        Some(float as u64)
    } else {
        None
    }
}

fn is_non_empty_string(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}

fn is_handle_member(member: &str) -> bool {
    matches!(
        member,
        "entry_id" | "revision" | "section_id" | "label" | "byte_size" | "byte_range" | "digest"
    )
}

/// JavaScript `Array.prototype.sort` string order: UTF-16 code units.
fn utf16_order(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn is_sha256_hex(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == 64
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn build_handle(object: &Map<String, Value>, field: &str) -> SpokeResult<HydrationHandle> {
    let Some(entry_id) = object.get("entry_id").and_then(Value::as_str) else {
        return shape_reject(
            &format!("{field}.entry_id"),
            "hydration handle entry_id must be a string",
        );
    };
    let Some(revision) = object.get("revision").and_then(byte_offset) else {
        return shape_reject(
            &format!("{field}.revision"),
            "hydration handle revision must be an exact integer in [0, 2^53]",
        );
    };
    let Some(section_id) = object
        .get("section_id")
        .filter(|value| is_non_empty_string(value))
    else {
        return shape_reject(
            &format!("{field}.section_id"),
            "hydration handle section_id must be a non-empty string",
        );
    };
    let Some(label) = object
        .get("label")
        .filter(|value| is_non_empty_string(value))
    else {
        return shape_reject(
            &format!("{field}.label"),
            "hydration handle label must be a non-empty string",
        );
    };
    let Some(byte_size) = object.get("byte_size").and_then(byte_offset) else {
        return shape_reject(
            &format!("{field}.byte_size"),
            "hydration handle byte_size must be an exact integer in [0, 2^53]",
        );
    };

    let byte_range = match object.get("byte_range") {
        None => None,
        Some(value) => {
            let Some(range) = value.as_object() else {
                return shape_reject(
                    &format!("{field}.byte_range"),
                    "hydration handle byte_range must be a consistent half-open UTF-8 range",
                );
            };
            let bounds = range
                .get("start")
                .and_then(byte_offset)
                .zip(range.get("end").and_then(byte_offset));
            let consistent = range.keys().all(|key| key == "start" || key == "end")
                && bounds.is_some_and(|(start, end)| start <= end && end - start == byte_size);
            if !consistent {
                return shape_reject(
                    &format!("{field}.byte_range"),
                    "hydration handle byte_range must be a consistent half-open UTF-8 range",
                );
            }
            let (start, end) = bounds.expect("consistent byte_range has bounds");
            Some(HydrationHandleByteRange {
                start: start as i64,
                end: end as i64,
            })
        }
    };

    let digest = match object.get("digest") {
        None => None,
        Some(value) => {
            let Some(digest) = value.as_object() else {
                return shape_reject(
                    &format!("{field}.digest"),
                    "hydration handle digest must be a lowercase sha256 hex value",
                );
            };
            let valid = digest
                .keys()
                .all(|key| key == "algorithm" || key == "value")
                && digest.get("algorithm").and_then(Value::as_str) == Some("sha256")
                && digest.get("value").is_some_and(is_sha256_hex);
            if !valid {
                return shape_reject(
                    &format!("{field}.digest"),
                    "hydration handle digest must be a lowercase sha256 hex value",
                );
            }
            let value = digest["value"]
                .as_str()
                .expect("validated digest value")
                .to_string()
                .try_into();
            let value: HydrationHandleDigestValue = match value {
                Ok(value) => value,
                Err(_) => {
                    return shape_reject(
                        &format!("{field}.digest"),
                        "hydration handle digest must be a lowercase sha256 hex value",
                    )
                }
            };
            Some(HydrationHandleDigest {
                algorithm: HydrationHandleDigestAlgorithm::Sha256,
                value,
            })
        }
    };

    let section_id: HydrationHandleSectionId = match section_id
        .as_str()
        .expect("validated section_id")
        .to_string()
        .try_into()
    {
        Ok(section_id) => section_id,
        Err(_) => {
            return shape_reject(
                &format!("{field}.section_id"),
                "hydration handle section_id must be a non-empty string",
            )
        }
    };
    let label: HydrationHandleLabel = match label
        .as_str()
        .expect("validated label")
        .to_string()
        .try_into()
    {
        Ok(label) => label,
        Err(_) => {
            return shape_reject(
                &format!("{field}.label"),
                "hydration handle label must be a non-empty string",
            )
        }
    };

    spoke_ok(HydrationHandle {
        entry_id: entry_id.to_string(),
        revision,
        section_id,
        label,
        byte_size: byte_size as i64,
        byte_range,
        digest,
    })
}

/// Validate the complete handle set before capability, admission or any port
/// call. A violation rejects the whole request with `INVALID_INPUT` and no
/// partial result; `details.field` names `handles` or `handles[i].<member>`.
pub fn validate_knowledge_hydration_request(request: &Value) -> SpokeResult<Vec<HydrationHandle>> {
    let Some(object) = request.as_object() else {
        return shape_reject("handles", "knowledge hydrate request must be an object");
    };
    let mut unknown_request_members: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|member| *member != "handles")
        .collect();
    if !unknown_request_members.is_empty() {
        unknown_request_members.sort_unstable_by(|left, right| utf16_order(left, right));
        return shape_reject(
            "handles",
            "knowledge hydrate request carries no such member",
        );
    }
    let Some(handles) = object.get("handles").and_then(Value::as_array) else {
        return shape_reject("handles", "knowledge hydrate handles must be an array");
    };
    if handles.is_empty() {
        return shape_reject("handles", "knowledge hydrate requires at least one handle");
    }
    if handles.len() > MAX_HYDRATION_HANDLES {
        return shape_reject("handles", "knowledge hydrate accepts at most 1000 handles");
    }

    let mut seen = HashSet::with_capacity(handles.len());
    let mut validated = Vec::with_capacity(handles.len());
    for (index, handle) in handles.iter().enumerate() {
        let field = format!("handles[{index}]");
        let Some(handle) = handle.as_object() else {
            return shape_reject("handles", "hydration handle must be an object");
        };
        let mut unknown_members: Vec<&str> = handle
            .keys()
            .map(String::as_str)
            .filter(|member| !is_handle_member(member))
            .collect();
        unknown_members.sort_unstable_by(|left, right| utf16_order(left, right));
        if let Some(member) = unknown_members.first() {
            return shape_reject(
                &format!("{field}.{member}"),
                "hydration handle carries no such member",
            );
        }
        let handle = match build_handle(handle, &field) {
            SpokeResult::Ok(handle) => handle,
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        };
        if !seen.insert((
            handle.entry_id.clone(),
            handle.revision,
            (*handle.section_id).clone(),
        )) {
            return shape_reject(
                "handles",
                "hydration handle set contains a duplicate (entry_id, revision, section_id)",
            );
        }
        validated.push(handle);
    }
    spoke_ok(validated)
}

/// Exact echo of the requested handle: same optional-member presence and
/// equal values at every level.
fn echoes_handle(requested: &HydrationHandle, echoed: &HydrationHandle) -> bool {
    if echoed.entry_id != requested.entry_id
        || echoed.revision != requested.revision
        || &*echoed.section_id != &*requested.section_id
        || &*echoed.label != &*requested.label
        || echoed.byte_size != requested.byte_size
    {
        return false;
    }
    match (&requested.byte_range, &echoed.byte_range) {
        (None, None) => {}
        (Some(requested), Some(echoed))
            if requested.start == echoed.start && requested.end == echoed.end => {}
        _ => return false,
    }
    match (&requested.digest, &echoed.digest) {
        (None, None) => {}
        (Some(requested), Some(echoed))
            if &*requested.value == &*echoed.value
                && requested.algorithm == HydrationHandleDigestAlgorithm::Sha256
                && echoed.algorithm == HydrationHandleDigestAlgorithm::Sha256 => {}
        _ => return false,
    }
    true
}

fn verification_fault(handle: &HydrationHandle, field: &str, message: &str) -> SpokeReject {
    let mut details = Map::new();
    details.insert("entry_id".into(), Value::String(handle.entry_id.clone()));
    details.insert(
        "section_id".into(),
        Value::String((*handle.section_id).clone()),
    );
    details.insert("field".into(), Value::String(field.to_string()));
    details.insert(
        "capability".into(),
        Value::String(KNOWLEDGE_VIEW_CAPABILITY.to_string()),
    );
    SpokeReject {
        code: SpokeRejectCode::InvalidPacketInput,
        message: message.to_string(),
        details: Some(details),
    }
}

fn verify_span(handle: &HydrationHandle, span: &KnowledgeHydrateSpan) -> Option<SpokeReject> {
    if !echoes_handle(handle, &span.handle) {
        return Some(verification_fault(
            handle,
            "handle",
            "hydrated span does not echo the requested handle",
        ));
    }
    if span.text.len() as i64 != handle.byte_size {
        return Some(verification_fault(
            handle,
            "byte_size",
            "hydrated span UTF-8 length does not match the handle byte_size",
        ));
    }
    if let Some(digest) = &handle.digest {
        if sha256_hex(span.text.as_bytes()) != *digest.value {
            return Some(verification_fault(
                handle,
                "digest",
                "hydrated span digest does not match the handle digest",
            ));
        }
    }
    None
}

/// Serve the requested pinned spans, in request order.
///
/// Exactly one port call per valid handle; a reject stops the walk and the
/// whole request carries the provider's code. `None` appends nothing, so a
/// mixed request succeeds with its servable spans as a subsequence of the
/// requested handles. The library never authorizes, batches or caches.
pub async fn hydrate_knowledge(
    ports: &dyn KnowledgeHydrationPorts,
    principal: &Principal,
    scope: &Scope,
    request: &Value,
) -> SpokeResult<KnowledgeHydrateResponse> {
    let handles = match validate_knowledge_hydration_request(request) {
        SpokeResult::Ok(handles) => handles,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    let Some(port) = ports.as_knowledge_hydration() else {
        return spoke_reject(
            SpokeRejectCode::CapabilityPortMissing,
            "spoke-knowledge-view hydration port is not attached",
            json!({ "method": PORT_METHOD }).as_object().cloned(),
        );
    };

    let mut spans = Vec::new();
    for handle in handles {
        let read = match port
            .read_knowledge_hydration_span(principal, scope, &handle)
            .await
        {
            SpokeResult::Ok(read) => read,
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        };
        let Some(span) = read else {
            continue;
        };
        if let Some(fault) = verify_span(&handle, &span) {
            return SpokeResult::Reject(fault);
        }
        spans.push(span);
    }
    spoke_ok(KnowledgeHydrateResponse { spans })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::ports::KnowledgeHydrationPort;
    use async_trait::async_trait;
    use spoke_schemas::Principal;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    const ENTRY: &str = "entry-a";

    /// Provider echo behavior chosen per test.
    #[derive(Clone, Copy, Default)]
    enum EchoMode {
        #[default]
        Exact,
        RevisionPlusOne,
        LabelChanged,
        ByteSizePlusOne,
        DropDigest,
        AddDigest,
    }

    struct FakeHydrationPort {
        texts: HashMap<(String, u64, String), String>,
        disclosable: HashSet<String>,
        admitted_principals: HashSet<String>,
        echo: EchoMode,
        reject_at: Option<usize>,
        calls: Mutex<Vec<(String, u64, String)>>,
        byte_reads: AtomicUsize,
    }

    impl FakeHydrationPort {
        fn new(texts: &[(&str, u64, &str, &str)], disclosable: &[&str]) -> Self {
            Self {
                texts: texts
                    .iter()
                    .map(|(entry, revision, section, text)| {
                        (
                            ((*entry).to_string(), *revision, (*section).to_string()),
                            (*text).to_string(),
                        )
                    })
                    .collect(),
                disclosable: disclosable
                    .iter()
                    .map(|entry| (*entry).to_string())
                    .collect(),
                admitted_principals: ["principal-a".to_string()].into_iter().collect(),
                echo: EchoMode::Exact,
                reject_at: None,
                calls: Mutex::new(Vec::new()),
                byte_reads: AtomicUsize::new(0),
            }
        }

        fn reads(&self) -> usize {
            self.calls.lock().expect("calls lock").len()
        }

        fn admit(&mut self, principal_id: &str) {
            self.admitted_principals.insert(principal_id.to_string());
        }

        fn called_sections(&self) -> Vec<String> {
            self.calls
                .lock()
                .expect("calls lock")
                .iter()
                .map(|(_, _, section)| section.clone())
                .collect()
        }

        fn byte_reads(&self) -> usize {
            self.byte_reads.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl KnowledgeHydrationPort for FakeHydrationPort {
        async fn read_knowledge_hydration_span(
            &self,
            principal: &Principal,
            scope: &Scope,
            handle: &HydrationHandle,
        ) -> SpokeResult<Option<KnowledgeHydrateSpan>> {
            let key = (
                handle.entry_id.clone(),
                handle.revision,
                (*handle.section_id).clone(),
            );
            let index = {
                let mut calls = self.calls.lock().expect("calls lock");
                calls.push(key.clone());
                calls.len()
            };
            if self.reject_at == Some(index) {
                return spoke_reject(
                    SpokeRejectCode::InternalError,
                    "fixture provider rejected the span",
                    json!({ "reason": "fixture-provider-reject" })
                        .as_object()
                        .cloned(),
                );
            }
            let admitted = self
                .admitted_principals
                .contains(principal.principal_id.as_str());
            let in_scope = scope
                .entry_ids
                .as_ref()
                .map_or(true, |ids| ids.contains(&handle.entry_id));
            if !admitted || !in_scope || !self.disclosable.contains(&handle.entry_id) {
                return spoke_ok(None);
            }
            let Some(text) = self.texts.get(&key) else {
                return spoke_ok(None);
            };
            self.byte_reads.fetch_add(1, Ordering::SeqCst);
            let mut echoed = handle.clone();
            match self.echo {
                EchoMode::Exact => {}
                EchoMode::RevisionPlusOne => echoed.revision += 1,
                EchoMode::LabelChanged => {
                    echoed.label = "changed".to_string().try_into().expect("label");
                }
                EchoMode::ByteSizePlusOne => echoed.byte_size += 1,
                EchoMode::DropDigest => echoed.digest = None,
                EchoMode::AddDigest => {
                    echoed.digest = Some(digest_of(text));
                }
            }
            spoke_ok(Some(KnowledgeHydrateSpan {
                handle: echoed,
                text: text.clone(),
            }))
        }
    }

    struct NoHydrationPort;

    impl KnowledgeHydrationPorts for NoHydrationPort {}

    fn digest_of(text: &str) -> HydrationHandleDigest {
        HydrationHandleDigest {
            algorithm: HydrationHandleDigestAlgorithm::Sha256,
            value: sha256_hex(text.as_bytes())
                .try_into()
                .expect("sha256 hex is a digest value"),
        }
    }

    fn principal(principal_id: &str) -> Principal {
        Principal {
            display_name: None,
            extensions: HashMap::new(),
            principal_id: principal_id.try_into().expect("principal id"),
        }
    }

    fn scope(entry_ids: Option<&[&str]>) -> Scope {
        Scope {
            cognition: None,
            entry_ids: entry_ids.map(|ids| ids.iter().map(|id| (*id).to_string()).collect()),
            entry_types: None,
            extensions: None,
            fork_id: None,
            scope_id: "scope-1".into(),
            source_id: None,
            timeline_event_ids: None,
            timeline_scale: None,
            viewpoint: None,
        }
    }

    fn handle(entry: &str, revision: u64, section: &str, text: &str) -> Value {
        json!({
            "entry_id": entry,
            "revision": revision,
            "section_id": section,
            "label": format!("label-{section}"),
            "byte_size": text.len(),
        })
    }

    fn labeled_handle(
        entry: &str,
        revision: u64,
        section: &str,
        label: &str,
        text: &str,
    ) -> Value {
        let mut value = handle(entry, revision, section, text);
        value["label"] = json!(label);
        value
    }

    fn request(handles: Vec<Value>) -> Value {
        json!({ "handles": handles })
    }

    fn hydrate(
        port: &dyn KnowledgeHydrationPorts,
        scope: &Scope,
        request: &Value,
    ) -> SpokeResult<KnowledgeHydrateResponse> {
        hydrate_as(port, "principal-a", scope, request)
    }

    fn hydrate_as(
        port: &dyn KnowledgeHydrationPorts,
        principal_id: &str,
        scope: &Scope,
        request: &Value,
    ) -> SpokeResult<KnowledgeHydrateResponse> {
        pollster::block_on(hydrate_knowledge(
            port,
            &principal(principal_id),
            scope,
            request,
        ))
    }

    fn expect_reject(result: SpokeResult<KnowledgeHydrateResponse>) -> SpokeReject {
        match result {
            SpokeResult::Reject(reject) => reject,
            SpokeResult::Ok(response) => panic!("expected a rejection, got {response:?}"),
        }
    }

    fn expect_ok(result: SpokeResult<KnowledgeHydrateResponse>) -> KnowledgeHydrateResponse {
        match result {
            SpokeResult::Ok(response) => response,
            SpokeResult::Reject(reject) => panic!("expected success, got {reject:?}"),
        }
    }

    fn field(reject: &SpokeReject) -> &str {
        reject
            .details
            .as_ref()
            .and_then(|details| details.get("field"))
            .and_then(Value::as_str)
            .expect("reject details carry field")
    }

    fn fault_details(entry: &str, section: &str, field: &str) -> Map<String, Value> {
        json!({
            "entry_id": entry,
            "section_id": section,
            "field": field,
            "capability": KNOWLEDGE_VIEW_CAPABILITY,
        })
        .as_object()
        .cloned()
        .expect("fault details object")
    }

    #[test]
    fn hydrate_shape_empty_rejects_with_zero_port_calls() {
        let port = FakeHydrationPort::new(&[], &[]);
        let reject = expect_reject(hydrate(&port, &scope(None), &request(vec![])));
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        assert_eq!(field(&reject), "handles");
        assert_eq!(port.reads(), 0);
    }

    #[test]
    fn hydrate_shape_malformed_handle_names_the_member() {
        let port = FakeHydrationPort::new(&[], &[]);
        let malformed = json!({
            "entry_id": ENTRY,
            "revision": 1,
            "section_id": "s",
            "byte_size": 0,
        });
        let reject = expect_reject(hydrate(&port, &scope(None), &request(vec![malformed])));
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        assert_eq!(field(&reject), "handles[0].label");
        assert_eq!(port.reads(), 0);
    }

    #[test]
    fn hydrate_shape_duplicate_handle_rejects_the_set() {
        let port = FakeHydrationPort::new(&[], &[]);
        let reject = expect_reject(hydrate(
            &port,
            &scope(None),
            &request(vec![handle(ENTRY, 1, "s", ""), handle(ENTRY, 1, "s", "")]),
        ));
        assert_eq!(field(&reject), "handles");
        assert_eq!(port.reads(), 0);
    }

    #[test]
    fn hydrate_shape_range_inconsistent_rejects() {
        let port = FakeHydrationPort::new(&[], &[]);
        let mut inconsistent = handle(ENTRY, 1, "s", "ab");
        inconsistent["byte_range"] = json!({ "start": 0, "end": 3 });
        let reject = expect_reject(hydrate(&port, &scope(None), &request(vec![inconsistent])));
        assert_eq!(field(&reject), "handles[0].byte_range");
        assert_eq!(port.reads(), 0);
    }

    #[test]
    fn hydrate_shape_bounds_accept_one_thousand_and_refuse_more() {
        let over_bound: Vec<Value> = (0..=MAX_HYDRATION_HANDLES)
            .map(|index| handle(ENTRY, 1, &format!("s{index}"), ""))
            .collect();
        let at_bound = over_bound[..MAX_HYDRATION_HANDLES].to_vec();
        assert!(validate_knowledge_hydration_request(&request(at_bound)).is_ok());

        let reject = validate_knowledge_hydration_request(&request(over_bound)).expect_reject_only();
        assert_eq!(field(&reject), "handles");
    }

    #[test]
    fn hydrate_shape_closed_request_controls() {
        let port = FakeHydrationPort::new(&[], &[]);
        for (label, payload, expected) in [
            ("non-object request", json!([]), "handles"),
            (
                "unknown request member",
                json!({ "handles": [], "extra": true }),
                "handles",
            ),
            ("non-object handle", json!({ "handles": [7] }), "handles"),
        ] {
            let reject = expect_reject(hydrate(&port, &scope(None), &payload));
            assert_eq!(field(&reject), expected, "{label}");
        }
        assert_eq!(port.reads(), 0);

        let mut unknown_member = handle(ENTRY, 1, "s", "");
        unknown_member["color"] = json!("red");
        let reject = expect_reject(hydrate(&port, &scope(None), &request(vec![unknown_member])));
        assert_eq!(field(&reject), "handles[0].color");

        let mut unordered = handle(ENTRY, 1, "s", "");
        unordered["2"] = json!(true);
        unordered["10"] = json!(true);
        let reject = expect_reject(hydrate(&port, &scope(None), &request(vec![unordered])));
        assert_eq!(field(&reject), "handles[0].10");

        // UTF-16 code units put the surrogate pair (U+1F600) before U+FFE0,
        // while Unicode code-point order would pick U+FFE0.
        let mut supplementary = handle(ENTRY, 1, "s", "");
        supplementary["\u{FFE0}"] = json!(true);
        supplementary["\u{1F600}"] = json!(true);
        let reject = expect_reject(hydrate(&port, &scope(None), &request(vec![supplementary])));
        assert_eq!(field(&reject), "handles[0].\u{1F600}");
    }

    #[test]
    fn hydrate_shape_integer_and_digest_controls() {
        let mut fractional = handle(ENTRY, 1, "s", "");
        fractional["revision"] = json!(1.5);
        let reject =
            validate_knowledge_hydration_request(&request(vec![fractional])).expect_reject_only();
        assert_eq!(field(&reject), "handles[0].revision");

        let mut oversized = handle(ENTRY, 1, "s", "");
        oversized["revision"] = json!(9_007_199_254_740_993u64);
        let reject =
            validate_knowledge_hydration_request(&request(vec![oversized])).expect_reject_only();
        assert_eq!(field(&reject), "handles[0].revision");

        let mut endpoint = handle(ENTRY, 1, "s", "");
        endpoint["revision"] = json!(9_007_199_254_740_992.0);
        assert!(validate_knowledge_hydration_request(&request(vec![endpoint])).is_ok());

        let mut uppercase = handle(ENTRY, 1, "s", "");
        uppercase["digest"] = json!({ "algorithm": "sha256", "value": "A".repeat(64) });
        let reject =
            validate_knowledge_hydration_request(&request(vec![uppercase])).expect_reject_only();
        assert_eq!(field(&reject), "handles[0].digest");

        let mut empty_entry = handle("", 1, "s", "");
        empty_entry["entry_id"] = json!("");
        assert!(validate_knowledge_hydration_request(&request(vec![empty_entry])).is_ok());
    }

    #[test]
    fn hydrate_capability_port_missing() {
        let reject = expect_reject(hydrate(
            &NoHydrationPort,
            &scope(None),
            &request(vec![handle(ENTRY, 1, "s", "hello")]),
        ));
        assert_eq!(reject.code, SpokeRejectCode::CapabilityPortMissing);
        assert_eq!(
            reject.details,
            json!({ "method": "readKnowledgeHydrationSpan" })
                .as_object()
                .cloned()
        );
    }

    #[test]
    fn hydrate_auth_out_of_scope_omits_span_without_byte_read() {
        let port = FakeHydrationPort::new(&[(ENTRY, 1, "s", "hello")], &[ENTRY]);
        let response = expect_ok(hydrate(
            &port,
            &scope(Some(&["entry-b"])),
            &request(vec![handle(ENTRY, 1, "s", "hello")]),
        ));
        assert!(response.spans.is_empty());
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 0);
    }

    #[test]
    fn hydrate_auth_disclosure_changed_omits_span_without_byte_read() {
        let port = FakeHydrationPort::new(&[(ENTRY, 1, "s", "hello")], &[]);
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![handle(ENTRY, 1, "s", "hello")]),
        ));
        assert!(response.spans.is_empty());
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 0);
    }

    #[test]
    fn hydrate_auth_admitted_non_default_principal_reads_bytes() {
        let mut port = FakeHydrationPort::new(&[(ENTRY, 4, "intro", "Alpha intro.")], &[ENTRY]);
        port.admit("principal-b");
        let response = expect_ok(hydrate_as(
            &port,
            "principal-b",
            &scope(None),
            &request(vec![handle(ENTRY, 4, "intro", "Alpha intro.")]),
        ));
        assert_eq!(response.spans.len(), 1);
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 1);
    }

    #[test]
    fn hydrate_auth_non_admitted_principal_omits_span_without_byte_read() {
        let port = FakeHydrationPort::new(&[(ENTRY, 4, "intro", "Alpha intro.")], &[ENTRY]);
        let response = expect_ok(hydrate_as(
            &port,
            "principal-c",
            &scope(None),
            &request(vec![handle(ENTRY, 4, "intro", "Alpha intro.")]),
        ));
        assert!(response.spans.is_empty());
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 0);
    }

    #[test]
    fn hydrate_auth_one_call_per_handle_in_request_order() {
        let port = FakeHydrationPort::new(
            &[
                (ENTRY, 2, "s1", "one"),
                (ENTRY, 2, "s2", "two"),
                (ENTRY, 2, "s3", "three"),
            ],
            &[ENTRY],
        );
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![
                handle(ENTRY, 2, "s1", "one"),
                handle(ENTRY, 2, "s2", "two"),
                handle(ENTRY, 2, "s3", "three"),
            ]),
        ));
        assert_eq!(port.called_sections(), vec!["s1", "s2", "s3"]);
        assert_eq!(port.reads(), 3);
        assert_eq!(port.byte_reads(), 3);
        let texts: Vec<&str> = response
            .spans
            .iter()
            .map(|span| span.text.as_str())
            .collect();
        assert_eq!(texts, vec!["one", "two", "three"]);
    }

    #[test]
    fn hydrate_pinned_exact_returns_the_pinned_span() {
        let port = FakeHydrationPort::new(&[(ENTRY, 4, "s", "hello")], &[ENTRY]);
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![handle(ENTRY, 4, "s", "hello")]),
        ));
        assert_eq!(response.spans.len(), 1);
        assert_eq!(response.spans[0].text, "hello");
        assert_eq!(response.spans[0].handle.revision, 4);
        assert_eq!(port.byte_reads(), 1);
    }

    #[test]
    fn hydrate_pinned_write_between_returns_the_requested_revision() {
        let port = FakeHydrationPort::new(
            &[
                ("entry-b", 5, "summary", "Béta summary 🙂"),
                ("entry-b", 6, "summary", "Béta summary v6"),
            ],
            &["entry-b"],
        );
        let mut pinned = handle("entry-b", 5, "summary", "Béta summary 🙂");
        pinned["label"] = json!("Summary");
        pinned["byte_range"] = json!({ "start": 0, "end": 18 });
        pinned["digest"] = json!({
            "algorithm": "sha256",
            "value": "47b4f58c06d8397c44f0dd672a4efb6977d108e0284f4c9824d84b3b9c1a9aca",
        });
        let response = expect_ok(hydrate(&port, &scope(None), &request(vec![pinned])));
        assert_eq!(response.spans.len(), 1);
        assert_eq!(response.spans[0].text, "Béta summary 🙂");
        assert_eq!(response.spans[0].handle.revision, 5);
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 1);
    }

    #[test]
    fn hydrate_pinned_pruned_omits_span_without_byte_read() {
        let port = FakeHydrationPort::new(&[], &[ENTRY]);
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![handle(ENTRY, 2, "s", "")]),
        ));
        assert!(response.spans.is_empty());
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 0);
    }

    #[test]
    fn hydrate_pinned_not_retained_omits_span_without_byte_read() {
        let port = FakeHydrationPort::new(&[], &[ENTRY]);
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![handle(ENTRY, 2, "s", "")]),
        ));
        assert!(response.spans.is_empty());
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 0);
    }

    #[test]
    fn hydrate_pinned_unknown_section_omits_span_without_byte_read() {
        let port = FakeHydrationPort::new(&[(ENTRY, 2, "other", "text")], &[ENTRY]);
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![handle(ENTRY, 2, "s", "text")]),
        ));
        assert!(response.spans.is_empty());
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 0);
    }

    #[test]
    fn hydrate_pinned_unknown_entry_omits_span_without_byte_read() {
        let port = FakeHydrationPort::new(&[("entry-ghost", 2, "s", "text")], &[]);
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![handle("entry-ghost", 2, "s", "text")]),
        ));
        assert!(response.spans.is_empty());
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 0);
    }

    #[test]
    fn hydrate_fault_size_mismatch_stops_the_walk() {
        let port = FakeHydrationPort::new(
            &[(ENTRY, 1, "s", "hello"), (ENTRY, 1, "s2", "later")],
            &[ENTRY],
        );
        let mut mismatched = handle(ENTRY, 1, "s", "hello");
        mismatched["byte_size"] = json!(6);
        let reject = expect_reject(hydrate(
            &port,
            &scope(None),
            &request(vec![mismatched, handle(ENTRY, 1, "s2", "later")]),
        ));
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        assert_eq!(reject.details, Some(fault_details(ENTRY, "s", "byte_size")));
        assert_eq!(port.reads(), 1);
    }

    #[test]
    fn hydrate_fault_digest_mismatch_rejects_the_request() {
        let port = FakeHydrationPort::new(&[(ENTRY, 4, "intro", "Alpha intro.")], &[ENTRY]);
        let mut mismatched = handle(ENTRY, 4, "intro", "Alpha intro.");
        mismatched["label"] = json!("Intro");
        mismatched["byte_range"] = json!({ "start": 0, "end": 12 });
        mismatched["digest"] = json!({
            "algorithm": "sha256",
            "value": "47b4f58c06d8397c44f0dd672a4efb6977d108e0284f4c9824d84b3b9c1a9aca",
        });
        let reject = expect_reject(hydrate(&port, &scope(None), &request(vec![mismatched])));
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        assert_eq!(reject.details, Some(fault_details(ENTRY, "intro", "digest")));
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 1);
    }

    #[test]
    fn hydrate_fault_digest_match_succeeds() {
        let port = FakeHydrationPort::new(&[(ENTRY, 4, "intro", "Alpha intro.")], &[ENTRY]);
        let mut matched = handle(ENTRY, 4, "intro", "Alpha intro.");
        matched["label"] = json!("Intro");
        matched["byte_range"] = json!({ "start": 0, "end": 12 });
        matched["digest"] = json!({
            "algorithm": "sha256",
            "value": "2efe078510137aaa0b401926791f5f4d9760c0da34b950ec46198fc9c7f13a2a",
        });
        let response = expect_ok(hydrate(&port, &scope(None), &request(vec![matched])));
        assert_eq!(response.spans.len(), 1);
        assert_eq!(response.spans[0].text, "Alpha intro.");
        assert_eq!(port.reads(), 1);
        assert_eq!(port.byte_reads(), 1);
    }

    #[test]
    fn hydrate_fault_provider_reject_passes_through_and_stops() {
        let port = FakeHydrationPort::new(
            &[
                (ENTRY, 4, "intro", "Alpha intro."),
                (ENTRY, 4, "body", "Alpha body."),
            ],
            &[ENTRY],
        );
        let mut rejecting = port;
        rejecting.reject_at = Some(2);
        let reject = expect_reject(hydrate(
            &rejecting,
            &scope(None),
            &request(vec![
                labeled_handle(ENTRY, 4, "intro", "Intro", "Alpha intro."),
                labeled_handle(ENTRY, 4, "body", "Body", "Alpha body."),
                labeled_handle(ENTRY, 4, "details", "Details", "Alpha details."),
            ]),
        ));
        assert_eq!(reject.code, SpokeRejectCode::InternalError);
        assert_eq!(reject.message, "fixture provider rejected the span");
        assert_eq!(
            reject.details,
            json!({ "reason": "fixture-provider-reject" })
                .as_object()
                .cloned()
        );
        assert_eq!(rejecting.called_sections(), vec!["intro", "body"]);
        assert_eq!(rejecting.reads(), 2);
        assert_eq!(rejecting.byte_reads(), 1);
    }

    #[test]
    fn hydrate_fault_handle_echo_rejects_before_other_checks() {
        let mut port = FakeHydrationPort::new(&[(ENTRY, 1, "s", "hello")], &[ENTRY]);
        port.echo = EchoMode::RevisionPlusOne;
        let reject = expect_reject(hydrate(
            &port,
            &scope(None),
            &request(vec![handle(ENTRY, 1, "s", "hello")]),
        ));
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        assert_eq!(reject.details, Some(fault_details(ENTRY, "s", "handle")));
    }

    #[test]
    fn hydrate_echo_optional_member_presence_is_exact() {
        let mut added = FakeHydrationPort::new(&[(ENTRY, 1, "s", "hello")], &[ENTRY]);
        added.echo = EchoMode::AddDigest;
        let reject = expect_reject(hydrate(
            &added,
            &scope(None),
            &request(vec![handle(ENTRY, 1, "s", "hello")]),
        ));
        assert_eq!(reject.details, Some(fault_details(ENTRY, "s", "handle")));

        let mut dropped = FakeHydrationPort::new(&[(ENTRY, 1, "s", "hello")], &[ENTRY]);
        dropped.echo = EchoMode::DropDigest;
        let mut with_digest = handle(ENTRY, 1, "s", "hello");
        with_digest["digest"] = json!({
            "algorithm": "sha256",
            "value": sha256_hex(b"hello"),
        });
        let reject = expect_reject(hydrate(&dropped, &scope(None), &request(vec![with_digest])));
        assert_eq!(reject.details, Some(fault_details(ENTRY, "s", "handle")));

        let mut relabelled = FakeHydrationPort::new(&[(ENTRY, 1, "s", "hello")], &[ENTRY]);
        relabelled.echo = EchoMode::LabelChanged;
        let reject = expect_reject(hydrate(
            &relabelled,
            &scope(None),
            &request(vec![handle(ENTRY, 1, "s", "hello")]),
        ));
        assert_eq!(reject.details, Some(fault_details(ENTRY, "s", "handle")));

        let mut resized = FakeHydrationPort::new(&[(ENTRY, 1, "s", "hello")], &[ENTRY]);
        resized.echo = EchoMode::ByteSizePlusOne;
        let reject = expect_reject(hydrate(
            &resized,
            &scope(None),
            &request(vec![handle(ENTRY, 1, "s", "hello")]),
        ));
        assert_eq!(reject.details, Some(fault_details(ENTRY, "s", "handle")));
    }

    #[test]
    fn hydrate_traversal_returns_only_requested_spans() {
        let port = FakeHydrationPort::new(
            &[
                (ENTRY, 4, "details", "Alpha details."),
                (ENTRY, 4, "intro", "Alpha intro."),
            ],
            &[ENTRY],
        );
        let mut requested = handle(ENTRY, 4, "details", "Alpha details.");
        requested["label"] = json!("Details");
        requested["byte_range"] = json!({ "start": 25, "end": 39 });
        requested["digest"] = json!({
            "algorithm": "sha256",
            "value": "d8bb8bc8c617e2cb7a7d3e3aeb52de796f4fe7f784f2265b9538dc10bdf2c8d5",
        });
        let response = expect_ok(hydrate(&port, &scope(None), &request(vec![requested])));
        assert_eq!(response.spans.len(), 1);
        assert_eq!(response.spans[0].text, "Alpha details.");
        assert_eq!(port.called_sections(), vec!["details"]);
        assert_eq!(port.byte_reads(), 1);
    }

    #[test]
    fn hydrate_mixed_servable_unservable_is_an_ordered_subsequence() {
        let port = FakeHydrationPort::new(
            &[
                (ENTRY, 4, "intro", "Alpha intro."),
                ("entry-b", 5, "summary", "Béta summary 🙂"),
                ("entry-private", 2, "notes", "Private notes."),
            ],
            &[ENTRY, "entry-b"],
        );
        let response = expect_ok(hydrate(
            &port,
            &scope(None),
            &request(vec![
                labeled_handle(ENTRY, 4, "intro", "Intro", "Alpha intro."),
                labeled_handle(ENTRY, 4, "missing", "Missing", "miss"),
                labeled_handle("entry-b", 5, "summary", "Summary", "Béta summary 🙂"),
                labeled_handle("entry-private", 2, "notes", "Notes", "Private notes."),
            ]),
        ));
        let sections: Vec<String> = response
            .spans
            .iter()
            .map(|span| (*span.handle.section_id).clone())
            .collect();
        assert_eq!(sections, vec!["intro", "summary"]);
        assert_eq!(port.reads(), 4);
        assert_eq!(port.byte_reads(), 2);
    }

    trait RejectOnly<T> {
        fn expect_reject_only(self) -> SpokeReject;
    }

    impl<T> RejectOnly<T> for SpokeResult<T> {
        fn expect_reject_only(self) -> SpokeReject {
            match self {
                SpokeResult::Reject(reject) => reject,
                SpokeResult::Ok(_) => panic!("expected a rejection"),
            }
        }
    }
}
