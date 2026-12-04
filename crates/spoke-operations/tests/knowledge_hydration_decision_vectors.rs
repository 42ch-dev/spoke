//! Structural guard for the shared `knowledge.hydrate` decision-vector corpus.
//!
//! Mirrors `packages/spoke-operations/src/knowledge-hydration-decision-vectors.test.ts`:
//! it freezes the contract-table ids, fixture shape and decision outcomes, and
//! imports no production symbol because Plan 2 owns the executable harness.
use serde::Deserialize;
use serde_json::{json, Map, Value};

const FIXTURE: &str =
    include_str!("../../../fixtures/knowledge-ops/hydration-decision-vectors.json");

#[derive(Deserialize, Debug, PartialEq)]
struct ProviderCalls {
    read: i64,
    byte_reads: i64,
}

#[derive(Deserialize)]
struct HydrationHandle {
    entry_id: String,
    revision: u32,
    section_id: String,
}

#[derive(Deserialize, Default)]
struct HydrationRequest {
    #[serde(default)]
    handles: Vec<HydrationHandle>,
}

#[derive(Deserialize)]
struct ProviderReject {
    #[serde(rename = "ref")]
    reference: String,
    error: Value,
}

#[derive(Deserialize, Default)]
struct HydrationInput {
    #[serde(default)]
    capabilities: Vec<String>,
    scope_entry_ids: Option<Vec<String>>,
    disclosable_entry_ids: Option<Vec<String>>,
    #[serde(default)]
    client: bool,
    #[serde(default)]
    request: HydrationRequest,
    provider_reject: Option<ProviderReject>,
}

#[derive(Deserialize)]
struct HydrationExpected {
    success: bool,
    error: Option<Value>,
    #[serde(default)]
    spans: Vec<String>,
    provider_calls: ProviderCalls,
}

#[derive(Deserialize)]
struct HydrationVector {
    id: String,
    group: String,
    #[serde(default)]
    input: HydrationInput,
    expected: HydrationExpected,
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
        // Provider call counts deserialize as `i64`, so a fractional count fails here.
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

const ZERO_CALLS: ProviderCalls = ProviderCalls {
    read: 0,
    byte_reads: 0,
};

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

fn assert_authorization_partition(vector: &HydrationVector, allowed: &[String]) {
    let handles = &vector.input.request.handles;
    let served: Vec<&HydrationHandle> = handles
        .iter()
        .filter(|handle| allowed.contains(&handle.entry_id))
        .collect();
    let refused: Vec<&HydrationHandle> = handles
        .iter()
        .filter(|handle| !allowed.contains(&handle.entry_id))
        .collect();

    assert!(vector.expected.success, "{}: expected success", vector.id);
    assert!(!served.is_empty(), "{}: nothing served", vector.id);
    assert!(!refused.is_empty(), "{}: nothing refused", vector.id);
    let served_refs: Vec<String> = served.iter().map(|handle| handle_ref(handle)).collect();
    assert_eq!(vector.expected.spans, served_refs, "{}", vector.id);
    for handle in refused {
        assert!(
            !vector.expected.spans.contains(&handle_ref(handle)),
            "{}: refused handle leaked",
            vector.id
        );
    }
    assert_eq!(
        vector.expected.provider_calls,
        ProviderCalls {
            read: handles.len() as i64,
            byte_reads: served.len() as i64,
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
        if vector.expected.success {
            assert!(
                vector.expected.error.is_none(),
                "{}: success carries an error",
                vector.id
            );
        } else {
            let code = vector
                .expected
                .error
                .as_ref()
                .and_then(|error| error["code"].as_str())
                .unwrap_or_default();
            assert!(!code.is_empty(), "{}: error has no code", vector.id);
        }
        assert!(
            vector.expected.provider_calls.read >= 0,
            "{}: read",
            vector.id
        );
        assert!(
            vector.expected.provider_calls.byte_reads >= 0,
            "{}: byte_reads",
            vector.id
        );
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
        assert!(vector.expected.success, "{id}");
        assert!(vector.expected.spans.is_empty(), "{id}");
        assert_eq!(
            vector.expected.provider_calls,
            ProviderCalls {
                read: vector.input.request.handles.len() as i64,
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
        assert!(!vector.expected.success, "{id}");
        assert_eq!(
            vector.expected.error.as_ref(),
            Some(&json!({
                "code": "CAPABILITY_PORT_MISSING",
                "details": { "method": "readKnowledgeHydrationSpan" },
            })),
            "{id}"
        );
        assert_eq!(vector.expected.provider_calls, ZERO_CALLS, "{id}");
    }
}

#[test]
fn freezes_shape_rejection_before_any_dispatch_gate_or_port_call() {
    let fixture = HydrationFixture::load();
    for id in ["hydrate.shape.empty", "hydrate.connect.shape-before-gate"] {
        let vector = fixture.vector(id);
        assert!(!vector.expected.success, "{id}");
        assert_eq!(
            vector.expected.error.as_ref(),
            Some(&json!({
                "code": "INVALID_INPUT",
                "details": { "field": "handles" },
            })),
            "{id}"
        );
        assert!(vector.input.request.handles.is_empty(), "{id}");
        assert_eq!(vector.expected.provider_calls, ZERO_CALLS, "{id}");
    }
    // Shape runs before the dispatch gate, so it rejects unnegotiated sessions too.
    assert!(fixture
        .vector("hydrate.connect.shape-before-gate")
        .input
        .capabilities
        .is_empty());
}

#[test]
fn freezes_authorization_per_handle_against_the_scenario_scope_and_disclosure() {
    let fixture = HydrationFixture::load();

    let out_of_scope = fixture.vector("hydrate.auth.out-of-scope");
    let allowed = out_of_scope
        .input
        .scope_entry_ids
        .as_ref()
        .unwrap_or_else(|| panic!("{}: no authorization input", out_of_scope.id));
    assert_authorization_partition(out_of_scope, allowed);

    let disclosure = fixture.vector("hydrate.auth.disclosure-changed");
    let allowed = disclosure
        .input
        .disclosable_entry_ids
        .as_ref()
        .unwrap_or_else(|| panic!("{}: no authorization input", disclosure.id));
    assert_authorization_partition(disclosure, allowed);

    let per_handle = fixture.vector("hydrate.auth.one-call-per-handle");
    let handles = &per_handle.input.request.handles;
    let entry_ids: std::collections::HashSet<&str> = handles
        .iter()
        .map(|handle| handle.entry_id.as_str())
        .collect();
    assert!(per_handle.expected.success);
    assert!(handles.len() > 1);
    assert_eq!(entry_ids.len(), 1);
    assert_eq!(
        per_handle.expected.provider_calls,
        ProviderCalls {
            read: handles.len() as i64,
            byte_reads: handles.len() as i64,
        }
    );
}

#[test]
fn freezes_the_whole_request_fault_at_the_rejecting_call_bound() {
    let fixture = HydrationFixture::load();
    let vector = fixture.vector("hydrate.fault.provider-reject");
    let reject = vector
        .input
        .provider_reject
        .as_ref()
        .expect("provider-reject vector has no reject");
    let handles = &vector.input.request.handles;
    let rejected_index = handles
        .iter()
        .position(|handle| handle_ref(handle) == reject.reference)
        .expect("reject ref is not a requested handle");

    // First handle served, second rejected, third present but never called.
    assert_eq!(handles.len(), 3);
    assert_eq!(rejected_index, 1);
    assert!(!vector.expected.success);
    assert_eq!(vector.expected.error.as_ref(), Some(&reject.error));
    assert!(vector.expected.spans.is_empty());
    assert_eq!(
        vector.expected.provider_calls,
        ProviderCalls {
            read: rejected_index as i64 + 1,
            byte_reads: rejected_index as i64,
        }
    );
}

#[test]
fn freezes_client_digest_verification_on_both_outcomes() {
    let fixture = HydrationFixture::load();

    let matched = fixture.vector("hydrate.connect.client.digest-match");
    assert!(matched.input.client);
    assert!(matched.expected.success);
    assert_eq!(matched.expected.provider_calls, ZERO_CALLS);

    let mismatched = fixture.vector("hydrate.connect.client.digest-mismatch");
    assert!(!mismatched.expected.success);
    assert_eq!(
        mismatched.expected.error.as_ref(),
        Some(&json!({
            "code": "INTERNAL_ERROR",
            "details": { "kind": "transport" },
        }))
    );
    assert_eq!(mismatched.expected.provider_calls, ZERO_CALLS);
}
