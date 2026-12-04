//! Executable parity harness for the frozen `knowledge.hydrate` corpus
//! (`fixtures/knowledge-ops/hydration-decision-vectors.json`).
//!
//! It loads the single corpus and runs every vector through the surface that
//! owns its decision: `hydrate_knowledge` for the library groups, the Connect
//! responder and `RemoteAdapter` for `hydrate-connect`, and the exported
//! dispatch rule for the two registration rows. Expected `error`, `spans` and
//! `provider_calls` are asserted verbatim, mirroring
//! `packages/spoke-connect-ts/tests/remote/knowledge-hydration-vectors.test.ts`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Value};

use spoke_operations::{
    hydrate_knowledge, KnowledgeHydrationPort, KnowledgeHydrationPorts, SpokeReject,
    SpokeRejectCode, SpokeResult,
};
use spoke_schemas::{
    HydrationHandle, KnowledgeHydrateResponse, KnowledgeHydrateSpan, Principal, Scope,
};

const FIXTURE: &str =
    include_str!("../../../fixtures/knowledge-ops/hydration-decision-vectors.json");

const OPERATIONS_GROUPS: [&str; 6] = [
    "hydrate-shape",
    "hydrate-capability",
    "hydrate-authorization",
    "hydrate-pinned",
    "hydrate-fault",
    "hydrate-traversal",
];

/// The capability gate is not part of the library: `hydrate_knowledge` never
/// observes an unnegotiated session. The refusal lives on the Connect
/// dispatch surface, so this id runs through the responder below.
const CAPABILITY_GATE_VECTOR: &str = "hydrate.capability.missing";

const STRUCTURE_ONLY_VECTOR: &str = "hydrate.connect.op-unsupported-preregistration";

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).expect("hydration fixture must parse")
}

fn vectors(fixture: &Value) -> &Vec<Value> {
    fixture["vectors"].as_array().expect("vectors array")
}

fn vector<'a>(fixture: &'a Value, id: &str) -> &'a Value {
    vectors(fixture)
        .iter()
        .find(|entry| entry["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("missing vector: {id}"))
}

fn ref_of(handle: &HydrationHandle) -> String {
    format!(
        "{}-r{}/{}",
        handle.entry_id,
        handle.revision,
        handle.section_id.as_str()
    )
}

fn string_array(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().expect("string member").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn section_text(
    fixture: &Value,
    entry_id: &str,
    revision: u64,
    section_id: &str,
) -> Option<String> {
    fixture["section_catalogs"]
        .as_array()?
        .iter()
        .find(|catalog| {
            catalog["entry_id"].as_str() == Some(entry_id)
                && catalog["revision"].as_u64() == Some(revision)
        })?
        .get("sections")?
        .as_array()?
        .iter()
        .find(|section| section["section_id"].as_str() == Some(section_id))?
        .get("text")?
        .as_str()
        .map(str::to_owned)
}

#[derive(Debug, PartialEq)]
struct Observation {
    success: bool,
    code: Option<String>,
    details: Option<Value>,
    spans: Vec<String>,
    read: usize,
    byte_reads: usize,
}

fn expected_observation(entry: &Value) -> Observation {
    let expected = &entry["expected"];
    let calls = &expected["provider_calls"];
    Observation {
        success: expected["success"].as_bool().expect("boolean success"),
        code: expected["error"]["code"].as_str().map(str::to_owned),
        details: expected["error"].get("details").cloned(),
        spans: string_array(&expected["spans"]),
        read: calls["read"].as_u64().expect("read count") as usize,
        byte_reads: calls["byte_reads"].as_u64().expect("byte_reads count") as usize,
    }
}

fn reject_code(code: &str) -> SpokeRejectCode {
    match code {
        "INTERNAL_ERROR" => SpokeRejectCode::InternalError,
        other => panic!("unsupported fixture reject code: {other}"),
    }
}

/// Provider-neutral fake: re-authorizes each handle, then answers the pinned
/// span exactly as the frozen corpus describes.
struct FixturePort {
    fixture: Arc<Value>,
    disclosable: Vec<String>,
    overrides: Option<Vec<Value>>,
    reject: Option<Value>,
    read: AtomicUsize,
    byte_reads: AtomicUsize,
    called: Mutex<Vec<String>>,
}

impl FixturePort {
    fn new(fixture: Arc<Value>, entry: &Value) -> Self {
        let input = &entry["input"];
        Self {
            disclosable: input
                .get("disclosable_entry_ids")
                .map(string_array)
                .unwrap_or_else(|| string_array(&fixture["disclosable_entry_ids"])),
            overrides: input.get("provider_spans").map(|spans| {
                spans
                    .as_array()
                    .expect("provider_spans array")
                    .clone()
            }),
            reject: input.get("provider_reject").cloned(),
            fixture,
            read: AtomicUsize::new(0),
            byte_reads: AtomicUsize::new(0),
            called: Mutex::new(Vec::new()),
        }
    }

    fn counts(&self) -> (usize, usize) {
        (
            self.read.load(Ordering::SeqCst),
            self.byte_reads.load(Ordering::SeqCst),
        )
    }
}

#[async_trait]
impl KnowledgeHydrationPort for FixturePort {
    async fn read_knowledge_hydration_span(
        &self,
        _principal: &Principal,
        scope: &Scope,
        handle: &HydrationHandle,
    ) -> SpokeResult<Option<KnowledgeHydrateSpan>> {
        self.read.fetch_add(1, Ordering::SeqCst);
        let ref_ = ref_of(handle);
        self.called
            .lock()
            .expect("calls lock")
            .push(ref_.clone());

        if let Some(reject) = &self.reject {
            if reject["ref"].as_str() == Some(ref_.as_str()) {
                let error = &reject["error"];
                return SpokeResult::Reject(SpokeReject {
                    code: reject_code(error["code"].as_str().expect("reject code")),
                    message: "fixture provider reject".to_owned(),
                    details: error.get("details").and_then(Value::as_object).cloned(),
                });
            }
        }

        let subject = &self.fixture["subjects"][&handle.entry_id];
        let in_scope = scope
            .entry_ids
            .as_ref()
            .is_none_or(|ids| ids.contains(&handle.entry_id));
        let retained = subject.get("pruned_revisions").is_some()
            && !array_contains(&subject["pruned_revisions"], handle.revision)
            && !array_contains(&subject["not_retained_revisions"], handle.revision);
        if !subject.is_object()
            || !in_scope
            || !self.disclosable.contains(&handle.entry_id)
            || !retained
        {
            return SpokeResult::Ok(None);
        }

        let catalog_text = section_text(
            &self.fixture,
            &handle.entry_id,
            handle.revision,
            &handle.section_id,
        );

        if let Some(overrides) = &self.overrides {
            // The override set is complete: an unlisted reference is absence.
            let Some(entry) = overrides
                .iter()
                .find(|candidate| candidate["ref"].as_str() == Some(ref_.as_str()))
            else {
                return SpokeResult::Ok(None);
            };
            let Some(text) = entry
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or(catalog_text)
            else {
                return SpokeResult::Ok(None);
            };
            let echoed = match entry.get("handle") {
                Some(handle) => {
                    serde_json::from_value(handle.clone()).expect("override handle")
                }
                None => handle.clone(),
            };
            self.byte_reads.fetch_add(1, Ordering::SeqCst);
            return SpokeResult::Ok(Some(KnowledgeHydrateSpan {
                handle: echoed,
                text,
            }));
        }

        let Some(text) = catalog_text else {
            return SpokeResult::Ok(None);
        };
        self.byte_reads.fetch_add(1, Ordering::SeqCst);
        SpokeResult::Ok(Some(KnowledgeHydrateSpan {
            handle: handle.clone(),
            text,
        }))
    }
}

fn array_contains(values: &Value, needle: u64) -> bool {
    values
        .as_array()
        .is_some_and(|items| items.iter().any(|item| item.as_u64() == Some(needle)))
}

struct NoPort;

impl KnowledgeHydrationPorts for NoPort {}

fn fixture_principal() -> Principal {
    serde_json::from_value(json!({
        "principal_id": "principal-fixture",
        "extensions": {},
    }))
    .expect("valid Principal")
}

fn fixture_scope(entry_ids: Option<Vec<String>>) -> Scope {
    let mut scope: Scope =
        serde_json::from_value(json!({ "scope_id": "scope-fixture" })).expect("valid Scope");
    scope.entry_ids = entry_ids;
    scope
}

fn observation_of(
    result: &SpokeResult<KnowledgeHydrateResponse>,
    counts: (usize, usize),
) -> Observation {
    let (read, byte_reads) = counts;
    match result {
        SpokeResult::Ok(response) => Observation {
            success: true,
            code: None,
            details: None,
            spans: response.spans.iter().map(|span| ref_of(&span.handle)).collect(),
            read,
            byte_reads,
        },
        SpokeResult::Reject(reject) => Observation {
            success: false,
            code: Some(reject.code.as_str().to_owned()),
            details: reject.details.clone().map(Value::Object),
            spans: Vec::new(),
            read,
            byte_reads,
        },
    }
}

#[tokio::test]
async fn operations_vectors_match_the_frozen_corpus() {
    let fixture = Arc::new(fixture());
    let operations_ids: Vec<String> = vectors(&fixture)
        .iter()
        .filter(|entry| OPERATIONS_GROUPS.contains(&entry["group"].as_str().unwrap_or("")))
        .map(|entry| entry["id"].as_str().expect("vector id").to_owned())
        .collect();
    let executable: Vec<&Value> = vectors(&fixture)
        .iter()
        .filter(|entry| {
            OPERATIONS_GROUPS.contains(&entry["group"].as_str().unwrap_or(""))
                && entry["id"].as_str() != Some(CAPABILITY_GATE_VECTOR)
        })
        .collect();

    assert!(operations_ids.contains(&CAPABILITY_GATE_VECTOR.to_owned()));
    assert_eq!(
        executable.len(),
        operations_ids.len() - 1,
        "every operations id except the Connect-owned gate must execute"
    );
    for entry in executable.iter().copied() {
        let id = entry["id"].as_str().expect("vector id");
        let capabilities = entry["input"]
            .get("capabilities")
            .map(string_array)
            .unwrap_or_default();
        assert!(
            capabilities.iter().any(|cap| cap == "spoke-knowledge-view"),
            "{id}: every executed operations vector is negotiated"
        );

        let scope = fixture_scope(entry["input"].get("scope_entry_ids").map(string_array));
        let result = if entry["input"]["port"].as_str() == Some("absent") {
            hydrate_knowledge(
                &NoPort,
                &fixture_principal(),
                &scope,
                &entry["input"]["request"],
            )
            .await
        } else {
            let port = FixturePort::new(Arc::clone(&fixture), entry);
            let result =
                hydrate_knowledge(&port, &fixture_principal(), &scope, &entry["input"]["request"])
                    .await;
            assert_eq!(
                observation_of(&result, port.counts()),
                expected_observation(entry),
                "{id}"
            );
            continue;
        };
        assert_eq!(
            observation_of(&result, (0, 0)),
            expected_observation(entry),
            "{id}"
        );
    }
}

#[tokio::test]
async fn operations_preserve_request_order_generic_absence_and_stop_on_reject() {
    let fixture = Arc::new(fixture());

    let mixed = vector(&fixture, "hydrate.mixed.servable-unservable");
    let port = FixturePort::new(Arc::clone(&fixture), mixed);
    let result =
        hydrate_knowledge(&port, &fixture_principal(), &fixture_scope(None), &mixed["input"]["request"])
            .await;
    assert_eq!(
        *port.called.lock().expect("calls lock"),
        vec![
            "entry-a-r4/intro".to_owned(),
            "entry-a-r4/missing".to_owned(),
            "entry-b-r5/summary".to_owned(),
            "entry-private-r2/notes".to_owned(),
        ]
    );
    let observation = observation_of(&result, port.counts());
    assert_eq!(
        observation.spans,
        vec![
            "entry-a-r4/intro".to_owned(),
            "entry-b-r5/summary".to_owned()
        ]
    );
    assert_eq!(port.counts(), (4, 2));

    let rejected = vector(&fixture, "hydrate.fault.provider-reject");
    let port = FixturePort::new(Arc::clone(&fixture), rejected);
    let _ = hydrate_knowledge(
        &port,
        &fixture_principal(),
        &fixture_scope(None),
        &rejected["input"]["request"],
    )
    .await;
    assert_eq!(
        *port.called.lock().expect("calls lock"),
        vec!["entry-a-r4/intro".to_owned(), "entry-a-r4/body".to_owned()]
    );
    assert_eq!(port.counts(), (2, 1));
}

// ── Connect surfaces ─────────────────────────────────────────────────────

#[cfg(feature = "remote-adapter")]
#[path = "common/loopback_oracle.rs"]
mod loopback_oracle;

#[cfg(feature = "remote-adapter")]
mod connect {
    use super::*;

    use std::collections::HashMap;

    use spoke_connect::core::{
        required_capability, reserved_prefix_op, CAPABILITY_SPOKE_KNOWLEDGE_VIEW,
    };
    use spoke_connect::remote::{
        connect_remote_adapter, connect_responder, loopback_transport_pair, ConnectResponder,
        ConnectResponderOptions, HydrationAdmission, HydrationPortService, RemoteAdapter,
        RemoteAdapterOptions, RemoteIdentity, RemoteServePorts, RemoteServePortsComposite,
        Transport, TransportError,
    };
    use spoke_fixture_toy_world::ToyWorldAdapter;
    use spoke_operations::spoke_ok;
    use spoke_schemas::connect::connect_invoke_request::ConnectInvokeRequest;
    use spoke_schemas::KnowledgeHydrateRequest;

    use crate::loopback_oracle;

    const VIEW: &str = CAPABILITY_SPOKE_KNOWLEDGE_VIEW;
    const HYDRATE: &str = "knowledge.hydrate";

    struct StubPort {
        calls: Mutex<Vec<String>>,
    }

    impl StubPort {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                calls: Mutex::new(Vec::new()),
            })
        }

        fn call_count(&self) -> usize {
            self.calls.lock().expect("calls lock").len()
        }
    }

    #[async_trait]
    impl KnowledgeHydrationPort for StubPort {
        async fn read_knowledge_hydration_span(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            handle: &HydrationHandle,
        ) -> SpokeResult<Option<KnowledgeHydrateSpan>> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(ref_of(handle));
            SpokeResult::Ok(Some(KnowledgeHydrateSpan {
                handle: handle.clone(),
                text: "fixture bytes".to_owned(),
            }))
        }
    }

    /// A vector's `capabilities` is the agreed session set; `[]` means the
    /// hydration capability is unnegotiated. A session cannot open on an
    /// empty intersection, so an empty set negotiates `spoke-baseline` only.
    fn session_capabilities<'a>(capabilities: &'a [&'a str]) -> Vec<&'a str> {
        if capabilities.is_empty() {
            vec!["spoke-baseline"]
        } else {
            capabilities.to_vec()
        }
    }

    fn admission() -> HydrationAdmission {
        Arc::new(|_| spoke_ok((fixture_principal(), fixture_scope(None))))
    }

    async fn dial_responder(
        capabilities: &[&str],
        port: Option<Arc<StubPort>>,
    ) -> (Arc<ConnectResponder>, Arc<RemoteAdapter>) {
        let capabilities = session_capabilities(capabilities);
        let pair = loopback_transport_pair();
        let client_peer_id = spoke_connect::core::derive_peer_id_from_ed25519_pubkey(
            &loopback_oracle::pubkey_client(),
        );
        let responder_peer_id = spoke_connect::core::derive_peer_id_from_ed25519_pubkey(
            &loopback_oracle::pubkey_host(),
        );
        let composite = RemoteServePortsComposite::new(
            Arc::new(ToyWorldAdapter::with_committed_fixtures()),
            None,
            None,
        );
        let composite = match port {
            Some(port) => composite.with_hydration(Arc::new(HydrationPortService::new(
                Arc::clone(&port) as Arc<dyn KnowledgeHydrationPort + Send + Sync>,
                admission(),
            ))),
            None => composite,
        };
        let ports: Arc<dyn RemoteServePorts + Send + Sync> = Arc::new(composite);
        let responder = connect_responder(ConnectResponderOptions {
            transport: Arc::new(pair.server.clone()),
            identity: RemoteIdentity {
                seed: loopback_oracle::seed_host(),
            },
            manifest: loopback_oracle::manifest("vectors-responder", &capabilities),
            allowlist: vec![client_peer_id.clone()],
            peer_keys: HashMap::from([(
                client_peer_id,
                loopback_oracle::pubkey_client(),
            )]),
            ports: Some(ports),
            assemble_view_policy: None,
            invoke_timeout_ms: None,
        })
        .await;
        let client = connect_remote_adapter(RemoteAdapterOptions {
            transport: Arc::new(pair.client.clone()),
            local_identity: RemoteIdentity {
                seed: loopback_oracle::seed_client(),
            },
            local_manifest: loopback_oracle::manifest("vectors-client", &capabilities),
            remote_pubkey: loopback_oracle::pubkey_host(),
            allowlist: vec![responder_peer_id],
            invoke_timeout_ms: None,
            capability_token: None,
        })
        .await
        .expect("dial");
        (responder, client)
    }

    fn hydrate_request(entry: &Value) -> KnowledgeHydrateRequest {
        serde_json::from_value(entry["input"]["request"].clone())
            .expect("fixture request decodes as KnowledgeHydrateRequest")
    }

    /// Connect-visible refusal: the adapter's D7 deny branch maps a dispatch
    /// refusal (`op_unsupported` / `capability_missing`) to the platform
    /// `CAPABILITY_PORT_MISSING` code and carries the wire spelling in
    /// `details.wire_code`, so the fixture's wire vocabulary is compared
    /// through that mapping instead of replacing the observed code.
    fn expected_connect_observation(entry: &Value) -> Observation {
        let mut expected = expected_observation(entry);
        let Some(wire) = expected.code.as_deref().map(str::to_owned) else {
            return expected;
        };
        if wire != "op_unsupported" && wire != "capability_missing" {
            return expected;
        }
        let mut details = expected
            .details
            .take()
            .and_then(|details| details.as_object().cloned())
            .unwrap_or_default();
        details.insert("wire_code".into(), Value::String(wire));
        expected.code = Some(SpokeRejectCode::CapabilityPortMissing.as_str().to_owned());
        expected.details = Some(Value::Object(details));
        expected
    }

    fn transport_spans(fixture: &Value, entry: &Value) -> Value {
        let requested: Vec<HydrationHandle> = entry["input"]["request"]["handles"]
            .as_array()
            .expect("handles array")
            .iter()
            .map(|handle| serde_json::from_value(handle.clone()).expect("requested handle"))
            .collect();
        let spans: Vec<Value> = entry["input"]["transport_spans"]
            .as_array()
            .expect("transport_spans array")
            .iter()
            .map(|span| {
                let ref_ = span["ref"].as_str().expect("span ref");
                let handle = match span.get("handle") {
                    Some(handle) => handle.clone(),
                    None => requested
                        .iter()
                        .find(|handle| ref_of(handle) == ref_)
                        .map(|handle| serde_json::to_value(handle).expect("handle serializes"))
                        .unwrap_or_else(|| catalog_handle(fixture, ref_)),
                };
                let text = span
                    .get("text")
                    .cloned()
                    .or_else(|| catalog_text(fixture, ref_).map(Value::String))
                    .unwrap_or_else(|| panic!("no fixture text for {ref_}"));
                json!({ "handle": handle, "text": text })
            })
            .collect();
        Value::Array(spans)
    }

    fn catalog_text(fixture: &Value, ref_: &str) -> Option<String> {
        let (entry_revision, section_id) = ref_.split_once('/')?;
        let (entry_id, revision) = entry_revision.rsplit_once("-r")?;
        fixture["section_catalogs"]
            .as_array()?
            .iter()
            .find(|catalog| {
                catalog["entry_id"].as_str() == Some(entry_id)
                    && catalog["revision"].as_u64() == revision.parse().ok()
            })?
            .get("sections")?
            .as_array()?
            .iter()
            .find(|section| section["section_id"].as_str() == Some(section_id))?
            .get("text")?
            .as_str()
            .map(str::to_owned)
    }

    fn catalog_handle(fixture: &Value, ref_: &str) -> Value {
        let (entry_revision, section_id) = ref_.split_once('/').expect("ref shape");
        let (entry_id, revision) = entry_revision.rsplit_once("-r").expect("revision");
        let revision: u64 = revision.parse().expect("revision number");
        let section = fixture["section_catalogs"]
            .as_array()
            .expect("catalogs")
            .iter()
            .find(|catalog| {
                catalog["entry_id"].as_str() == Some(entry_id)
                    && catalog["revision"].as_u64() == Some(revision)
            })
            .and_then(|catalog| catalog["sections"].as_array())
            .and_then(|sections| {
                sections
                    .iter()
                    .find(|section| section["section_id"].as_str() == Some(section_id))
            })
            .expect("catalog section");
        let mut handle = json!({
            "entry_id": entry_id,
            "revision": revision,
            "section_id": section["section_id"],
            "label": section["label"],
            "byte_size": section["byte_size"],
        });
        for member in ["byte_range", "digest"] {
            if let Some(value) = section.get(member) {
                handle[member] = value.clone();
            }
        }
        handle
    }

    /// Forged response transport: rewrites every invoke response into the
    /// vector's success payload, re-signed with the host seed, so the client's
    /// request-aware success validation is the surface under test.
    struct ForgeTransport {
        inner: Arc<dyn Transport>,
        spans: Value,
        forged: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl Transport for ForgeTransport {
        async fn send(&self, envelope: &[u8]) -> Result<(), TransportError> {
            self.inner.send(envelope).await
        }

        async fn recv(&self) -> Result<Vec<u8>, TransportError> {
            let bytes = self.inner.recv().await?;
            let Ok(doc) = serde_json::from_slice::<Value>(&bytes) else {
                return Ok(bytes);
            };
            let is_response = doc.get("request_id").is_some()
                && (doc.get("payload").is_some() || doc.get("error").is_some());
            if !is_response {
                return Ok(bytes);
            }
            self.forged.fetch_add(1, Ordering::SeqCst);
            let signed = json!({
                "session_id": doc["session_id"],
                "sequence": doc["sequence"],
                "request_id": doc["request_id"],
                "payload": { "spans": self.spans },
            });
            let signature =
                loopback_oracle::sign_envelope(&loopback_oracle::seed_host(), &signed);
            let mut wire = signed.as_object().cloned().expect("signed object");
            wire.insert("extensions".into(), json!({}));
            wire.insert("signature".into(), json!(signature));
            Ok(serde_json::to_vec(&Value::Object(wire)).expect("forged response encodes"))
        }

        async fn close(&self) -> Result<(), TransportError> {
            self.inner.close().await
        }
    }

    #[tokio::test]
    async fn capability_gate_refuses_with_zero_calls() {
        let fixture = fixture();
        let entry = vector(&fixture, CAPABILITY_GATE_VECTOR);
        let port = StubPort::new();
        let (responder, client) = dial_responder(&[], Some(Arc::clone(&port))).await;
        let result = client.hydrate_knowledge(&hydrate_request(entry)).await;
        assert_eq!(
            observation_of(&result, (port.call_count(), 0)),
            expected_connect_observation(entry),
            "{CAPABILITY_GATE_VECTOR}"
        );
        client.close();
        responder.close();
    }

    #[tokio::test]
    async fn service_missing_answers_platform_port_missing() {
        let fixture = fixture();
        let entry = vector(&fixture, "hydrate.connect.service-missing");
        let (responder, client) = dial_responder(&[VIEW], None).await;
        let result = client.hydrate_knowledge(&hydrate_request(entry)).await;
        assert_eq!(
            observation_of(&result, (0, 0)),
            expected_connect_observation(entry),
            "hydrate.connect.service-missing"
        );
        client.close();
        responder.close();
    }

    #[tokio::test]
    async fn shape_before_gate_rejects_before_the_capability_gate() {
        let fixture = fixture();
        let entry = vector(&fixture, "hydrate.connect.shape-before-gate");
        let port = StubPort::new();
        let (responder, client) = dial_responder(&[], Some(Arc::clone(&port))).await;
        let result = client.hydrate_knowledge(&hydrate_request(entry)).await;
        assert_eq!(
            observation_of(&result, (port.call_count(), 0)),
            expected_connect_observation(entry),
            "hydrate.connect.shape-before-gate"
        );
        client.close();
        responder.close();
    }

    #[tokio::test]
    async fn client_vectors_validate_the_success_payload() {
        let fixture = Arc::new(fixture());
        for entry in vectors(&fixture)
            .iter()
            .filter(|entry| entry["input"]["client"].as_bool() == Some(true))
        {
            let id = entry["id"].as_str().expect("vector id");
            let capabilities = entry["input"]
                .get("capabilities")
                .map(string_array)
                .unwrap_or_default();
            let negotiated = capabilities.iter().any(|cap| cap == VIEW);
            let manifest_caps = if negotiated {
                vec!["spoke-baseline", VIEW]
            } else {
                vec!["spoke-baseline"]
            };
            let spans = transport_spans(&fixture, entry);
            let forged = Arc::new(AtomicUsize::new(0));
            let forge_counter = Arc::clone(&forged);
            let mut options = loopback_oracle::DialOptions {
                client_manifest: Some(loopback_oracle::manifest(
                    "vectors-client",
                    &manifest_caps,
                )),
                host_manifest: Some(loopback_oracle::manifest("vectors-host", &manifest_caps)),
                ..loopback_oracle::DialOptions::default()
            };
            let forged_spans = spans.clone();
            options.client_transport = Some(Box::new(move |inner| {
                Arc::new(ForgeTransport {
                    inner,
                    spans: forged_spans.clone(),
                    forged: Arc::clone(&forge_counter),
                }) as Arc<dyn Transport>
            }));
            let (client, host) =
                loopback_oracle::dial(ToyWorldAdapter::with_committed_fixtures(), options).await;
            let result = client.hydrate_knowledge(&hydrate_request(entry)).await;
            assert_eq!(
                observation_of(&result, (0, 0)),
                expected_connect_observation(entry),
                "{id}"
            );
            assert_eq!(
                forged.load(Ordering::SeqCst),
                1,
                "{id}: the forged success payload was not consumed"
            );
            if entry["expected"]["success"].as_bool() == Some(false) {
                // The forged payload is served on every vector, so a
                // rejection must be the client's request-aware response
                // validation — not an unrelated invoke/transport failure.
                match &result {
                    SpokeResult::Reject(reject) => {
                        assert_eq!(reject.code, SpokeRejectCode::InternalError, "{id}");
                        let kind = reject
                            .details
                            .as_ref()
                            .and_then(|details| details.get("kind"))
                            .and_then(Value::as_str);
                        assert_eq!(kind, Some("transport"), "{id}");
                        assert!(
                            reject
                                .message
                                .contains("does not match the requested handles"),
                            "{id}: unexpected failure message: {}",
                            reject.message
                        );
                    }
                    SpokeResult::Ok(_) => panic!("{id}: expected a rejection"),
                }
            }
            client.close();
            host.close();
        }
    }

    #[tokio::test]
    async fn unknown_reserved_name_answers_op_unsupported_at_the_responder() {
        use spoke_schemas::connect::{ConnectHello, ConnectSession};

        let fixture = fixture();
        let entry = vector(&fixture, "hydrate.connect.unknown-reserved-name");
        let op = entry["input"]["op"].as_str().expect("vector op");
        let port = StubPort::new();
        // Negotiate the fixture's view capability: the refusal must come from
        // the reserved/unknown op, not from an absent capability.
        let capabilities = ["spoke-baseline", VIEW];
        let pair = loopback_transport_pair();
        let client_peer_id = spoke_connect::core::derive_peer_id_from_ed25519_pubkey(
            &loopback_oracle::pubkey_client(),
        );
        let composite = RemoteServePortsComposite::new(
            Arc::new(ToyWorldAdapter::with_committed_fixtures()),
            None,
            None,
        )
        .with_hydration(Arc::new(HydrationPortService::new(
            Arc::clone(&port) as Arc<dyn KnowledgeHydrationPort + Send + Sync>,
            admission(),
        )));
        let ports: Arc<dyn RemoteServePorts + Send + Sync> = Arc::new(composite);
        let responder = connect_responder(ConnectResponderOptions {
            transport: Arc::new(pair.server.clone()),
            identity: RemoteIdentity {
                seed: loopback_oracle::seed_host(),
            },
            manifest: loopback_oracle::manifest("vectors-responder", &capabilities),
            allowlist: vec![client_peer_id.clone()],
            peer_keys: HashMap::from([(client_peer_id, loopback_oracle::pubkey_client())]),
            ports: Some(ports),
            assemble_view_policy: None,
            invoke_timeout_ms: None,
        })
        .await;

        let nonce = "vectors-unknown-reserved";
        let hello = spoke_connect::core::sign_hello_ed25519(
            &loopback_oracle::seed_client(),
            nonce,
            &loopback_oracle::connect_manifest(&loopback_oracle::manifest(
                "vectors-client",
                &capabilities,
            )),
            None,
        )
        .expect("client hello");
        pair.client
            .send(&serde_json::to_vec(&hello).expect("hello bytes"))
            .await
            .expect("hello send");
        let _responder_hello: ConnectHello = serde_json::from_slice(
            &pair.client.recv().await.expect("responder hello"),
        )
        .expect("responder hello decode");
        let session: ConnectSession =
            serde_json::from_slice(&pair.client.recv().await.expect("session snapshot"))
                .expect("session decode");
        let session_id = session.session_id.to_string();

        let signed = json!({
            "session_id": session_id,
            "sequence": 0,
            "request_id": "hydrate-unknown-reserved",
            "op": op,
            "payload": entry["input"]["request"],
        });
        let signature =
            loopback_oracle::sign_envelope(&loopback_oracle::seed_client(), &signed);
        let mut wire = signed.as_object().cloned().expect("signed object");
        wire.insert("extensions".into(), json!({}));
        wire.insert("signature".into(), json!(signature));
        pair.client
            .send(&serde_json::to_vec(&Value::Object(wire)).expect("invoke bytes"))
            .await
            .expect("invoke send");
        let response: Value =
            serde_json::from_slice(&pair.client.recv().await.expect("invoke response"))
                .expect("invoke response decode");

        assert!(response.get("payload").is_none(), "{response}");
        assert_eq!(
            response["error"]["code"], "op_unsupported",
            "{response}"
        );
        assert!(response["error"].get("details").is_none(), "{response}");
        assert_eq!(port.call_count(), 0, "{response}");
        responder.close();
    }

    #[test]
    fn preregistration_is_structure_only_after_registration() {
        let fixture = fixture();
        let entry = vector(&fixture, STRUCTURE_ONLY_VECTOR);
        assert_eq!(entry["structure_only"].as_bool(), Some(true));
        assert_eq!(entry["input"]["registration"], "absent");
        // Registered on the view capability and no longer reserved: the
        // pre-registration `op_unsupported` state has no executable form.
        assert_eq!(required_capability(HYDRATE), Some(VIEW));
        assert!(!reserved_prefix_op(HYDRATE));
        assert_eq!(entry["expected"]["error"]["code"], "op_unsupported");
    }

    #[test]
    fn hydrate_connect_partition_is_explicit() {
        let fixture = fixture();
        let ids: Vec<String> = vectors(&fixture)
            .iter()
            .filter(|entry| entry["group"].as_str() == Some("hydrate-connect"))
            .map(|entry| entry["id"].as_str().expect("id").to_owned())
            .collect();
        let expected = vec![
            STRUCTURE_ONLY_VECTOR.to_owned(),
            "hydrate.connect.unknown-reserved-name".to_owned(),
            "hydrate.connect.service-missing".to_owned(),
            "hydrate.connect.shape-before-gate".to_owned(),
            "hydrate.connect.client.unnegotiated-success".to_owned(),
            "hydrate.connect.client.unknown-handle".to_owned(),
            "hydrate.connect.client.order".to_owned(),
            "hydrate.connect.client.digest-match".to_owned(),
            "hydrate.connect.client.digest-mismatch".to_owned(),
        ];
        let mut expected_sorted = expected;
        expected_sorted.sort();
        let mut sorted = ids;
        sorted.sort();
        assert_eq!(sorted, expected_sorted);
        let structure_only: Vec<String> = vectors(&fixture)
            .iter()
            .filter(|entry| entry["structure_only"].as_bool() == Some(true))
            .map(|entry| entry["id"].as_str().expect("id").to_owned())
            .collect();
        assert_eq!(structure_only, vec![STRUCTURE_ONLY_VECTOR.to_owned()]);
    }
}
