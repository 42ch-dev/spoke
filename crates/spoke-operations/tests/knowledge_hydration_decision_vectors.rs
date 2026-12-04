//! Structural guard for the shared `knowledge.hydrate` decision-vector corpus.
//!
//! Mirrors `packages/spoke-operations/src/knowledge-hydration-decision-vectors.test.ts`:
//! it freezes the contract-table ids, fixture shape and decision outcomes, and
//! imports no production symbol because Plan 2 owns the executable harness.
//!
//! Presence is checked on the JSON itself (`error`, `handles`, `capabilities`,
//! `spans`), so an omitted member never passes as an empty or null one.
use serde::Deserialize;
use serde_json::{json, Map, Value};

const FIXTURE: &str =
    include_str!("../../../fixtures/knowledge-ops/hydration-decision-vectors.json");

const CALL_MEMBERS: [&str; 2] = ["byte_reads", "read"];

/// Largest exactly representable integral JSON number.
const MAX_EXACT_INTEGER: f64 = 9_007_199_254_740_992.0;

#[derive(Debug, PartialEq)]
struct ProviderCalls {
    read: u64,
    byte_reads: u64,
}

const ZERO_CALLS: ProviderCalls = ProviderCalls {
    read: 0,
    byte_reads: 0,
};

#[derive(Deserialize)]
struct HydrationHandle {
    entry_id: String,
    revision: u64,
    section_id: String,
}

#[derive(Deserialize)]
struct HydrationVector {
    id: String,
    group: String,
    input: Map<String, Value>,
    expected: Map<String, Value>,
}

#[derive(Deserialize)]
struct HydrationFixture {
    fixture: String,
    version: u32,
    groups: Map<String, Value>,
    vectors: Vec<HydrationVector>,
}

impl HydrationFixture {
    fn load() -> Self {
        serde_json::from_str(FIXTURE).expect("hydration fixture must parse")
    }

    fn vector(&self, id: &str) -> &HydrationVector {
        self.vectors
            .iter()
            .find(|vector| vector.id == id)
            .unwrap_or_else(|| panic!("missing vector: {id}"))
    }
}

/// Contract table (§Decision vectors) group rows; ids are frozen verbatim.
const CONTRACT_IDS: &[(&str, &[&str])] = &[
    (
        "hydrate-shape",
        &[
            "hydrate.shape.empty",
            "hydrate.shape.malformed-handle",
            "hydrate.shape.duplicate-handle",
            "hydrate.shape.range-inconsistent",
        ],
    ),
    (
        "hydrate-capability",
        &[
            "hydrate.capability.missing",
            "hydrate.capability.port-missing",
        ],
    ),
    (
        "hydrate-authorization",
        &[
            "hydrate.auth.out-of-scope",
            "hydrate.auth.disclosure-changed",
            "hydrate.auth.one-call-per-handle",
        ],
    ),
    (
        "hydrate-pinned",
        &[
            "hydrate.pinned.exact",
            "hydrate.pinned.write-between",
            "hydrate.pinned.pruned",
            "hydrate.pinned.not-retained",
            "hydrate.pinned.unknown-section",
            "hydrate.pinned.unknown-entry",
        ],
    ),
    (
        "hydrate-fault",
        &[
            "hydrate.fault.digest-mismatch",
            "hydrate.fault.digest-match",
            "hydrate.fault.size-mismatch",
            "hydrate.fault.provider-reject",
            "hydrate.fault.handle-echo",
        ],
    ),
    (
        "hydrate-traversal",
        &[
            "hydrate.traversal.single-section",
            "hydrate.mixed.servable-unservable",
        ],
    ),
    (
        "hydrate-connect",
        &[
            "hydrate.connect.op-unsupported-preregistration",
            "hydrate.connect.unknown-reserved-name",
            "hydrate.connect.service-missing",
            "hydrate.connect.shape-before-gate",
            "hydrate.connect.client.unnegotiated-success",
            "hydrate.connect.client.unknown-handle",
            "hydrate.connect.client.order",
            "hydrate.connect.client.digest-match",
            "hydrate.connect.client.digest-mismatch",
        ],
    ),
];

/// Catalog reference a requested handle expands to: `<entry>-r<revision>/<section>`.
fn handle_ref(handle: &HydrationHandle) -> String {
    format!(
        "{}-r{}/{}",
        handle.entry_id, handle.revision, handle.section_id
    )
}

fn id_syntax_ok(id: &str) -> bool {
    let segments: Vec<&str> = id.split(['.', '-']).collect();
    segments.len() > 1
        && segments.iter().all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

/// A member that must be present and, when present, an array of strings.
fn strings(value: Option<&Value>, context: &str) -> Vec<String> {
    let array = value
        .unwrap_or_else(|| panic!("{context} is missing"))
        .as_array()
        .unwrap_or_else(|| panic!("{context} is not an array"));
    array
        .iter()
        .map(|item| {
            item.as_str()
                .unwrap_or_else(|| panic!("{context} holds a non-string"))
                .to_string()
        })
        .collect()
}

fn success(vector: &HydrationVector) -> bool {
    vector
        .expected
        .get("success")
        .unwrap_or_else(|| panic!("{}: expected.success is missing", vector.id))
        .as_bool()
        .unwrap_or_else(|| panic!("{}: expected.success is not a boolean", vector.id))
}

/// `None` only when the member is omitted; an explicit `null` is `Some(Null)`.
fn error(vector: &HydrationVector) -> Option<&Value> {
    vector.expected.get("error")
}

fn spans(vector: &HydrationVector) -> Vec<String> {
    strings(
        vector.expected.get("spans"),
        &format!("{}: expected.spans", vector.id),
    )
}

fn capabilities(vector: &HydrationVector) -> Vec<String> {
    strings(
        vector.input.get("capabilities"),
        &format!("{}: input.capabilities", vector.id),
    )
}

fn optional_strings(vector: &HydrationVector, member: &str) -> Option<Vec<String>> {
    vector
        .input
        .get(member)
        .map(|value| strings(Some(value), &format!("{}: input.{member}", vector.id)))
}

fn request_handles(vector: &HydrationVector) -> Vec<HydrationHandle> {
    let request = vector
        .input
        .get("request")
        .unwrap_or_else(|| panic!("{}: input.request is missing", vector.id))
        .as_object()
        .unwrap_or_else(|| panic!("{}: input.request is not an object", vector.id));
    let handles = request
        .get("handles")
        .unwrap_or_else(|| panic!("{}: input.request.handles is missing", vector.id))
        .as_array()
        .unwrap_or_else(|| panic!("{}: input.request.handles is not an array", vector.id));
    handles
        .iter()
        .map(|value| {
            HydrationHandle::deserialize(value)
                .unwrap_or_else(|error| panic!("{}: malformed handle: {error}", vector.id))
        })
        .collect()
}

/// One nonnegative integer JSON number; integral spellings such as `0.0` count.
fn call_count(vector: &HydrationVector, value: &Value) -> u64 {
    let count = value.as_u64().or_else(|| {
        let number = value
            .as_f64()
            .unwrap_or_else(|| panic!("{}: provider_calls member is not a number", vector.id));
        (number >= 0.0 && number.fract() == 0.0).then_some(number as u64)
    });
    let count = count.unwrap_or_else(|| {
        panic!(
            "{}: provider_calls member is not a nonnegative exact integer",
            vector.id
        )
    });
    assert!(
        count <= MAX_EXACT_INTEGER as u64,
        "{}: provider_calls member exceeds the exact integer bound",
        vector.id
    );
    count
}

/// The whole call object: extra keys fail, each member must be an exact count.
fn provider_calls(vector: &HydrationVector) -> ProviderCalls {
    let calls = vector
        .expected
        .get("provider_calls")
        .unwrap_or_else(|| panic!("{}: expected.provider_calls is missing", vector.id))
        .as_object()
        .unwrap_or_else(|| panic!("{}: expected.provider_calls is not an object", vector.id));
    let mut keys: Vec<&str> = calls.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        CALL_MEMBERS.to_vec(),
        "{}: unexpected provider_calls keys",
        vector.id
    );
    ProviderCalls {
        read: call_count(vector, calls.get("read").unwrap()),
        byte_reads: call_count(vector, calls.get("byte_reads").unwrap()),
    }
}

fn assert_authorization_partition(vector: &HydrationVector, allowed: &[String]) {
    let handles = request_handles(vector);
    let served: Vec<&HydrationHandle> = handles
        .iter()
        .filter(|handle| allowed.contains(&handle.entry_id))
        .collect();
    let refused: Vec<&HydrationHandle> = handles
        .iter()
        .filter(|handle| !allowed.contains(&handle.entry_id))
        .collect();

    assert!(success(vector), "{}: expected success", vector.id);
    assert!(!served.is_empty(), "{}: nothing served", vector.id);
    assert!(!refused.is_empty(), "{}: nothing refused", vector.id);
    let spans = spans(vector);
    let served_refs: Vec<String> = served.iter().map(|handle| handle_ref(handle)).collect();
    assert_eq!(spans, served_refs, "{}", vector.id);
    for handle in refused {
        assert!(
            !spans.contains(&handle_ref(handle)),
            "{}: refused handle leaked",
            vector.id
        );
    }
    assert_eq!(
        provider_calls(vector),
        ProviderCalls {
            read: handles.len() as u64,
            byte_reads: served.len() as u64,
        },
        "{}",
        vector.id
    );
}

#[test]
fn declares_the_fixture_header_unique_ids_and_the_contract_group_set() {
    let fixture = HydrationFixture::load();
    assert_eq!(fixture.fixture, "hydration-decision");
    assert_eq!(fixture.version, 1);

    let ids: Vec<&str> = fixture
        .vectors
        .iter()
        .map(|vector| vector.id.as_str())
        .collect();
    let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "duplicate vector id");
    for id in &ids {
        assert!(id_syntax_ok(id), "bad vector id: {id}");
    }

    let mut groups: Vec<&str> = fixture
        .vectors
        .iter()
        .map(|vector| vector.group.as_str())
        .collect();
    groups.sort_unstable();
    groups.dedup();
    let mut declared: Vec<&str> = fixture.groups.keys().map(String::as_str).collect();
    declared.sort_unstable();
    assert_eq!(declared, groups);
}

#[test]
fn covers_every_id_of_the_contract_table_in_its_declared_group() {
    let fixture = HydrationFixture::load();
    for (group, required_ids) in CONTRACT_IDS {
        assert!(
            fixture.groups.contains_key(*group),
            "missing group: {group}"
        );
        for id in *required_ids {
            assert_eq!(fixture.vector(id).group, *group, "{id}");
        }
    }
}

#[test]
fn keeps_success_and_error_exclusive_with_nonnegative_integer_provider_calls() {
    let fixture = HydrationFixture::load();
    for vector in &fixture.vectors {
        // Every vector carries the promised array; an omitted `spans` is drift.
        spans(vector);
        if success(vector) {
            assert!(
                error(vector).is_none(),
                "{}: success carries an error",
                vector.id
            );
        } else {
            let code = error(vector)
                .and_then(|error| error.get("code"))
                .and_then(|code| code.as_str())
                .unwrap_or_default();
            assert!(!code.is_empty(), "{}: error has no code", vector.id);
        }
        // The accessor asserts integral, nonnegative counts and the exact key set.
        provider_calls(vector);
    }
}

#[test]
fn freezes_generic_absence_as_success_with_the_handle_omitted() {
    let fixture = HydrationFixture::load();
    for id in [
        "hydrate.pinned.pruned",
        "hydrate.pinned.not-retained",
        "hydrate.pinned.unknown-section",
        "hydrate.pinned.unknown-entry",
    ] {
        let vector = fixture.vector(id);
        assert!(success(vector), "{id}");
        assert!(spans(vector).is_empty(), "{id}");
        assert_eq!(
            provider_calls(vector),
            ProviderCalls {
                read: request_handles(vector).len() as u64,
                byte_reads: 0,
            },
            "{id}"
        );
    }
}

#[test]
fn freezes_port_refusal_as_capability_port_missing_with_no_port_call() {
    let fixture = HydrationFixture::load();
    for id in [
        "hydrate.capability.port-missing",
        "hydrate.connect.service-missing",
    ] {
        let vector = fixture.vector(id);
        assert!(!success(vector), "{id}");
        assert_eq!(
            error(vector),
            Some(&json!({
                "code": "CAPABILITY_PORT_MISSING",
                "details": { "method": "readKnowledgeHydrationSpan" },
            })),
            "{id}"
        );
        assert_eq!(provider_calls(vector), ZERO_CALLS, "{id}");
    }
}

#[test]
fn freezes_shape_rejection_before_any_dispatch_gate_or_port_call() {
    let fixture = HydrationFixture::load();
    for id in ["hydrate.shape.empty", "hydrate.connect.shape-before-gate"] {
        let vector = fixture.vector(id);
        assert!(!success(vector), "{id}");
        assert_eq!(
            error(vector),
            Some(&json!({
                "code": "INVALID_INPUT",
                "details": { "field": "handles" },
            })),
            "{id}"
        );
        assert!(request_handles(vector).is_empty(), "{id}");
        assert_eq!(provider_calls(vector), ZERO_CALLS, "{id}");
    }
    // Shape runs before the dispatch gate, so it rejects unnegotiated sessions too.
    assert!(capabilities(fixture.vector("hydrate.connect.shape-before-gate")).is_empty());
}

#[test]
fn freezes_authorization_per_handle_against_the_scenario_scope_and_disclosure() {
    let fixture = HydrationFixture::load();

    let out_of_scope = fixture.vector("hydrate.auth.out-of-scope");
    let allowed = optional_strings(out_of_scope, "scope_entry_ids")
        .unwrap_or_else(|| panic!("{}: no authorization input", out_of_scope.id));
    assert_authorization_partition(out_of_scope, &allowed);

    let disclosure = fixture.vector("hydrate.auth.disclosure-changed");
    let allowed = optional_strings(disclosure, "disclosable_entry_ids")
        .unwrap_or_else(|| panic!("{}: no authorization input", disclosure.id));
    assert_authorization_partition(disclosure, &allowed);

    let per_handle = fixture.vector("hydrate.auth.one-call-per-handle");
    let handles = request_handles(per_handle);
    let entry_ids: std::collections::HashSet<&str> = handles
        .iter()
        .map(|handle| handle.entry_id.as_str())
        .collect();
    assert!(success(per_handle));
    assert!(handles.len() > 1);
    assert_eq!(entry_ids.len(), 1);
    assert_eq!(
        provider_calls(per_handle),
        ProviderCalls {
            read: handles.len() as u64,
            byte_reads: handles.len() as u64,
        }
    );
}

#[test]
fn freezes_the_whole_request_fault_at_the_rejecting_call_bound() {
    let fixture = HydrationFixture::load();
    let vector = fixture.vector("hydrate.fault.provider-reject");
    let reject = vector
        .input
        .get("provider_reject")
        .expect("provider-reject vector has no reject");
    let reference = reject["ref"].as_str().expect("provider-reject has no ref");
    let reject_error = reject
        .get("error")
        .expect("provider-reject has no error object");
    let handles = request_handles(vector);
    let rejected_index = handles
        .iter()
        .position(|handle| handle_ref(handle) == reference)
        .expect("reject ref is not a requested handle");

    // First handle served, second rejected, third present but never called.
    assert_eq!(handles.len(), 3);
    assert_eq!(rejected_index, 1);
    assert!(!success(vector));
    assert_eq!(error(vector), Some(reject_error));
    assert!(spans(vector).is_empty());
    assert_eq!(
        provider_calls(vector),
        ProviderCalls {
            read: rejected_index as u64 + 1,
            byte_reads: rejected_index as u64,
        }
    );
}

#[test]
fn freezes_the_verification_fault_at_the_failing_call_bound() {
    let fixture = HydrationFixture::load();
    let vector = fixture.vector("hydrate.fault.digest-mismatch");
    let handles = request_handles(vector);
    let provider_spans = vector
        .input
        .get("provider_spans")
        .and_then(Value::as_array)
        .expect("digest-mismatch has no provider_spans");
    let served: Vec<String> = provider_spans
        .iter()
        .map(|span| {
            span["ref"]
                .as_str()
                .expect("provider span has no ref")
                .to_string()
        })
        .collect();

    // The second handle is servable: a walk that continued would consume a call.
    assert_eq!(handles.len(), 2);
    assert_eq!(handle_ref(&handles[0]), "entry-a-r4/intro");
    assert_eq!(served, ["entry-a-r4/intro", "entry-b-r5/summary"]);
    assert!(!success(vector));
    assert!(spans(vector).is_empty());
    assert_eq!(
        error(vector)
            .and_then(|error| error.get("details"))
            .and_then(|details| details.get("field"))
            .and_then(Value::as_str),
        Some("digest")
    );
    assert_eq!(
        provider_calls(vector),
        ProviderCalls {
            read: 1,
            byte_reads: 1,
        }
    );
}

#[test]
fn freezes_client_digest_verification_on_both_outcomes() {
    let fixture = HydrationFixture::load();

    let matched = fixture.vector("hydrate.connect.client.digest-match");
    assert_eq!(matched.input.get("client"), Some(&Value::Bool(true)));
    assert!(success(matched));
    assert_eq!(provider_calls(matched), ZERO_CALLS);

    let mismatched = fixture.vector("hydrate.connect.client.digest-mismatch");
    assert!(!success(mismatched));
    assert_eq!(
        error(mismatched),
        Some(&json!({
            "code": "INTERNAL_ERROR",
            "details": { "kind": "transport" },
        }))
    );
    assert_eq!(provider_calls(mismatched), ZERO_CALLS);
}
