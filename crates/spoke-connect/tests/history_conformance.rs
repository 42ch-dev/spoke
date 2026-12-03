//! History conformance over Connect — corpus interpreter for the
//! `spoke-history` serving face.
//!
//! Loads the wire vectors from `fixtures/history-conformance/` and drives
//! them against the SHIPPED serving path: `surface: "wire"` cases run over a
//! real `connect_responder` ↔ `RemoteAdapter` loopback (capability gate,
//! responder dispatch, serving decode/admission/scope/dedup and both
//! response-validation boundaries); `surface: "service"` cases run through
//! `HistoryPortService::invoke` directly (requests the typed client cannot
//! emit, like an absent `idempotency_key` or a non-integer revision).
//!
//! The scripted `HistoryPort` is deliberately dumb — it replays the seeded
//! snapshot re-stamped to the reconstructable revision and applies the
//! contract §Checkpoints pruning rule — so every gate, dedup and validation
//! assertion measures connect code, never fixture policy.
//!
//! Two responder-specific rows are appended after the corpus: a
//! wrong-target provider snapshot (transport decode error at the serving
//! boundary) and the serve-budget `OUTCOME_UNCERTAIN` row with recorded
//! recovery on same-key replay.
//!
//! Gated on the `remote-adapter` feature; `cargo test -p spoke-connect`
//! (default features) does not build it.

#![cfg(feature = "remote-adapter")]

#[path = "common/loopback_oracle.rs"]
mod loopback_oracle;
use loopback_oracle::{pubkey_client, pubkey_host, seed_client, seed_host};

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use spoke_connect::core::derive_peer_id_from_ed25519_pubkey;
use spoke_connect::remote::{
    connect_remote_adapter, connect_responder, loopback_transport_pair, ConnectResponder,
    ConnectResponderOptions, HistoryAdmission, HistoryDedupLookup, HistoryDedupRecord,
    HistoryDedupStore, HistoryPortService, InMemoryHistoryDedupStore,
    KnowledgeAdmission, RemoteAdapter, RemoteAdapterOptions, RemoteHistoryService,
    RemoteIdentity, RemoteKnowledgeFace, RemoteServePorts, RemoteServePortsComposite,
    HISTORY_OP_DIFF, HISTORY_OP_LIST,
};
use spoke_fixture_toy_world::ToyWorldAdapter;
use spoke_operations::{
    decode_history_cursor, diff_json_values, encode_history_cursor, jcs_sha256_hex, spoke_ok,
    spoke_reject, BaselinePorts, HistoryCursorBinding, HistoryPort, HistoryRevisionDiff,
    HistoryRevisionList, JsonPatchOp, JsonPatchOperation, KnowledgeEntryPort, ScopedKnowledgePort,
    SpokeReject, SpokeRejectCode, SpokeResult,
};
use spoke_operations::HistoryPruneResult;
use spoke_schemas::{HostCapabilityManifest, KnowledgeEntry, Principal, RevisionSnapshot, Scope};

const HOST_CAPABILITIES: [&str; 2] = ["spoke-baseline", "spoke-history"];
const CLIENT_CAPABILITIES: [&str; 2] = ["spoke-baseline", "spoke-history"];
const ADMITTED_SCOPE: &str = "spc_history";

fn corpus_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/history-conformance")
}

// ── Scripted provider ─────────────────────────────────────────────────────

/// One seeded entity: the retained checkpoint set plus the wire
/// `RevisionSnapshot` the provider replays. The stored snapshot carries the
/// entity at its oldest checkpoint revision; a reconstructable revision
/// re-stamps `revision` and the nested entity revision.
#[derive(Clone)]
struct SeededEntity {
    checkpoints: Vec<u64>,
    /// Retained floor accumulated by prior prunes (0 = nothing truncated).
    floor: u64,
    /// The entity's live head. A revision at or above it is a row, not a
    /// reconstructable historical revision.
    live_revision: Option<u64>,
    /// Revisions the provider explicitly declares unreconstructable even
    /// though a checkpoint above them exists.
    gaps: Vec<u64>,
    /// An existing entity the caller may not see; reads answer the same
    /// generic NOT_FOUND as an absent entity.
    hidden: bool,
    stored_snapshot: Value,
}

impl SeededEntity {
    /// A stored revision the provider can reconstruct: at or above the
    /// floor, below the live head, not a declared gap, and covered by a
    /// retained checkpoint.
    fn reconstructable(&self, revision: u64) -> bool {
        revision >= self.floor
            && self
                .live_revision
                .is_none_or(|live| revision < live)
            && !self.gaps.contains(&revision)
            && self.checkpoints.iter().any(|checkpoint| *checkpoint >= revision)
    }

    /// The declared why for a NOT_RETAINED refusal at `revision`.
    fn retention_reason(&self, revision: u64) -> &'static str {
        if self.gaps.contains(&revision) {
            "declared retention gap"
        } else {
            "retention gap above the newest checkpoint"
        }
    }
}

/// Scripted `HistoryPort`: checkpoint/floor semantics from the contract's
/// pruning rule, every refusal answered by the provider itself. Call counts
/// are the observable "did the port run" probe (`provider_calls`).
struct ScriptedHistoryPort {
    entities: Mutex<BTreeMap<(String, String), SeededEntity>>,
    calls: AtomicUsize,
    call_log: Mutex<Vec<String>>,
}

impl ScriptedHistoryPort {
    fn load(entities: &[Value]) -> Arc<Self> {
        let mut seeded = BTreeMap::new();
        for entity in entities {
            let kind = entity["entity_kind"].as_str().expect("entity_kind").to_string();
            let id = entity["entity_id"].as_str().expect("entity_id").to_string();
            let checkpoints = entity["checkpoints"]
                .as_array()
                .map(|cps| {
                    cps.iter()
                        .map(|cp| cp.as_u64().expect("checkpoint revision"))
                        .collect::<Vec<u64>>()
                })
                .unwrap_or_default();
            let stored_snapshot = entity["stored_snapshot"].clone();
            let live_revision = entity["live_revision"].as_u64();
            let gaps = entity["retention_gaps"]
                .as_array()
                .map(|gaps| {
                    gaps.iter()
                        .map(|gap| gap.as_u64().expect("retention gap revision"))
                        .collect::<Vec<u64>>()
                })
                .unwrap_or_default();
            let hidden = entity["hidden"].as_bool().unwrap_or(false);
            seeded.insert(
                (kind, id),
                SeededEntity {
                    checkpoints,
                    floor: 0,
                    live_revision,
                    gaps,
                    hidden,
                    stored_snapshot,
                },
            );
        }
        Arc::new(Self {
            entities: Mutex::new(seeded),
            calls: AtomicUsize::new(0),
            call_log: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

}

#[async_trait]
impl HistoryPort for ScriptedHistoryPort {
    async fn get_history_snapshot(
        &self,
        _principal: &Principal,
        _scope: &Scope,
        entity_kind: &str,
        entity_id: &str,
        revision: u64,
    ) -> SpokeResult<RevisionSnapshot> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.call_log
            .lock()
            .expect("call log")
            .push(format!("get:{entity_kind}:{entity_id}@{revision}"));
        let mut entities = self.entities.lock().expect("entities lock");
        let Some(entity) = entities.get_mut(&(entity_kind.to_string(), entity_id.to_string())) else {
            // The fixture serves the core kinds only; an unknown kind is
            // HISTORY_ENTITY_UNSUPPORTED even on an unseeded entity id.
            if entity_kind != "knowledge_entry" && entity_kind != "relation" {
                return spoke_reject(
                    SpokeRejectCode::HistoryEntityUnsupported,
                    format!("entity kind {entity_kind} is not served"),
                    Some(serde_json::Map::from_iter([(
                        "entity_kind".into(),
                        Value::String(entity_kind.into()),
                    )])),
                );
            }
            return spoke_reject(SpokeRejectCode::NotFound, "no such entity", None);
        };
        if entity_kind != "knowledge_entry" && entity_kind != "relation" {
            return spoke_reject(
                SpokeRejectCode::HistoryEntityUnsupported,
                format!("entity kind {entity_kind} is not served"),
                Some(serde_json::Map::from_iter([(
                    "entity_kind".into(),
                    Value::String(entity_kind.into()),
                )])),
            );
        }
        let floor = entity.floor_revision();
        // Non-disclosure collapses into the same generic absence as a
        // missing entity — no floor or retention detail leaks.
        if entity.hidden {
            return spoke_reject(SpokeRejectCode::NotFound, "no such entity", None);
        }
        if revision < floor {
            return spoke_reject(
                SpokeRejectCode::HistoryTruncated,
                "requested revision is below the retained floor",
                Some(serde_json::Map::from_iter([(
                    "floor_revision".into(),
                    json!(floor),
                )])),
            );
        }
        // Reconstructable from the nearest retained checkpoint at or above
        // the requested revision; a declared gap or a revision above the
        // newest checkpoint is HISTORY_NOT_RETAINED.
        if entity.reconstructable(revision) {
            let mut doc = entity.stored_snapshot.clone();
            doc["revision"] = json!(revision);
            doc["snapshot"]["revision"] = json!(revision);
            drop(entities);
            let snapshot = serde_json::from_value(doc).expect("seeded snapshot decodes");
            spoke_ok(snapshot)
        } else {
            spoke_reject(
                SpokeRejectCode::HistoryNotRetained,
                "revision cannot be reconstructed from retained checkpoints",
                Some(serde_json::Map::from_iter([(
                    "retention_reason".into(),
                    Value::String(entity.retention_reason(revision).into()),
                )])),
            )
        }
    }

    async fn prune_history(
        &self,
        _principal: &Principal,
        _scope: &Scope,
        entity_kind: &str,
        entity_id: &str,
        keep: u64,
    ) -> SpokeResult<HistoryPruneResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.call_log
            .lock()
            .expect("call log")
            .push(format!("prune:{entity_kind}:{entity_id}@{keep}"));
        let mut entities = self.entities.lock().expect("entities lock");
        let Some(entity) = entities.get_mut(&(entity_kind.to_string(), entity_id.to_string())) else {
            return spoke_reject(SpokeRejectCode::NotFound, "no such entity", None);
        };
        entity.prune(keep)
    }

    async fn list_history_revisions(
        &self,
        _principal: &Principal,
        scope: &Scope,
        entity_kind: &str,
        entity_id: &str,
        limit: u64,
        cursor: Option<&str>,
    ) -> SpokeResult<HistoryRevisionList> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.call_log
            .lock()
            .expect("call log")
            .push(format!("list:{entity_kind}:{entity_id}@{limit}"));
        let binding = HistoryCursorBinding {
            scope: scope.clone(),
            entity_kind: entity_kind.to_string(),
            entity_id: entity_id.to_string(),
            limit,
        };
        let after = match cursor {
            Some(cursor) => match decode_history_cursor(cursor, &binding) {
                SpokeResult::Ok(after) => after,
                SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
            },
            None => 0,
        };
        let entities = self.entities.lock().expect("entities lock");
        if entity_kind != "knowledge_entry" && entity_kind != "relation" {
            return spoke_reject(
                SpokeRejectCode::HistoryEntityUnsupported,
                format!("entity kind {entity_kind} is not served"),
                Some(serde_json::Map::from_iter([(
                    "entity_kind".into(),
                    Value::String(entity_kind.into()),
                )])),
            );
        }
        let Some(entity) = entities.get(&(entity_kind.to_string(), entity_id.to_string())) else {
            return spoke_reject(SpokeRejectCode::NotFound, "no such entity", None);
        };
        // Non-disclosure collapses into the same generic absence as a
        // missing entity.
        if entity.hidden {
            return spoke_reject(SpokeRejectCode::NotFound, "no such entity", None);
        }
        let floor = entity.floor_revision();
        // Every stored revision the provider can reconstruct, up to the
        // newest retained checkpoint; the live head and declared gaps are
        // never listed.
        let mut revisions: Vec<u64> = Vec::new();
        if let Some(newest) = entity.checkpoints.last().copied() {
            revisions = (floor.max(1)..=newest)
                .filter(|revision| entity.reconstructable(*revision) && *revision > after)
                .collect();
        }
        let take = usize::try_from(limit).unwrap_or(usize::MAX);
        let has_more = revisions.len() > take;
        revisions.truncate(take);
        let next_cursor = match (has_more, revisions.last()) {
            (true, Some(last)) => match encode_history_cursor(&binding, *last) {
                SpokeResult::Ok(cursor) => Some(cursor),
                SpokeResult::Reject(_) => None,
            },
            _ => None,
        };
        spoke_ok(HistoryRevisionList {
            revisions: revisions
                .into_iter()
                .map(|revision| spoke_operations::HistoryRevisionEntry {
                    revision,
                    created_at: None,
                })
                .collect(),
            floor_revision: floor,
            next_cursor,
        })
    }

    async fn diff_history_revisions(
        &self,
        _principal: &Principal,
        _scope: &Scope,
        entity_kind: &str,
        entity_id: &str,
        from_revision: u64,
        to_revision: u64,
    ) -> SpokeResult<HistoryRevisionDiff> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.call_log
            .lock()
            .expect("call log")
            .push(format!(
                "diff:{entity_kind}:{entity_id}@{from_revision}..{to_revision}"
            ));
        let entities = self.entities.lock().expect("entities lock");
        if entity_kind != "knowledge_entry" && entity_kind != "relation" {
            return spoke_reject(
                SpokeRejectCode::HistoryEntityUnsupported,
                format!("entity kind {entity_kind} is not served"),
                Some(serde_json::Map::from_iter([(
                    "entity_kind".into(),
                    Value::String(entity_kind.into()),
                )])),
            );
        }
        let Some(entity) = entities.get(&(entity_kind.to_string(), entity_id.to_string())) else {
            return spoke_reject(SpokeRejectCode::NotFound, "no such entity", None);
        };
        // Non-disclosure collapses into the same generic absence as a
        // missing entity.
        if entity.hidden {
            return spoke_reject(SpokeRejectCode::NotFound, "no such entity", None);
        }
        let floor = entity.floor_revision();
        for revision in [from_revision, to_revision] {
            if revision < floor {
                return spoke_reject(
                    SpokeRejectCode::HistoryTruncated,
                    "requested revision is below the retained floor",
                    Some(serde_json::Map::from_iter([(
                        "floor_revision".into(),
                        json!(floor),
                    )])),
                );
            }
            if !entity.reconstructable(revision) {
                return spoke_reject(
                    SpokeRejectCode::HistoryNotRetained,
                    "revision cannot be reconstructed from retained checkpoints",
                    Some(serde_json::Map::from_iter([(
                        "retention_reason".into(),
                        Value::String(entity.retention_reason(revision).into()),
                    )])),
                );
            }
        }
        // The patch describes the STORED ENTITY, not the `RevisionSnapshot`
        // envelope: paths are rooted at the entity itself (e.g.
        // `/body/...`, `/revision`), matching a provider's diff.
        let mut from = entity.stored_snapshot["snapshot"].clone();
        from["revision"] = json!(from_revision);
        let mut to = entity.stored_snapshot["snapshot"].clone();
        to["revision"] = json!(to_revision);
        spoke_ok(HistoryRevisionDiff {
            from_revision,
            to_revision,
            operations: diff_json_values(&from, &to),
        })
    }
}

impl SeededEntity {
    /// The retained floor after prior prunes. The fixture tracks the floor
    /// inside the checkpoint set itself: prunes remove the oldest members,
    /// so the floor is `oldest_survivor - gap` — computed as the highest
    /// revision below the oldest retained checkpoint + 1, i.e. simply the
    /// smallest retained checkpoint when the set started at contiguous
    /// history. For the {1,3,5} vectors the contract's floor is
    /// `newest_deleted + 1`; the fixture records it explicitly.
    fn floor_revision(&self) -> u64 {
        self.floor
    }

    fn prune(&mut self, keep: u64) -> SpokeResult<HistoryPruneResult> {
        let count = self.checkpoints.len() as u64;
        if keep >= count {
            return spoke_ok(HistoryPruneResult {
                deleted: 0,
                floor_revision: None,
            });
        }
        let delete_count = (count - keep) as usize;
        let deleted: Vec<u64> = self.checkpoints.drain(..delete_count).collect();
        let newest_deleted = *deleted.last().expect("non-empty delete set");
        self.floor = newest_deleted + 1;
        spoke_ok(HistoryPruneResult {
            deleted: deleted.len() as u64,
            floor_revision: Some(self.floor),
        })
    }
}

// ── Shared fixtures ───────────────────────────────────────────────────────

fn expect_ok<T>(result: SpokeResult<T>) -> T {
    match result {
        SpokeResult::Ok(value) => value,
        SpokeResult::Reject(reject) => panic!("expected success, got {reject:?}"),
    }
}

fn manifest(host_id: &str, capabilities: &[&str]) -> HostCapabilityManifest {
    serde_json::from_value(json!({
        "schema_version": 1,
        "host_id": host_id,
        "roles": ["data-store"],
        "capabilities": capabilities,
        "namespaces": [],
        "extensions": {},
    }))
    .expect("valid manifest")
}

fn principal(peer_id: &str) -> Principal {
    serde_json::from_value(json!({
        "principal_id": format!("prn_{peer_id}"),
        "extensions": {},
    }))
    .expect("valid Principal")
}

fn scope(id: &str) -> Scope {
    serde_json::from_value(json!({ "scope_id": id, "extensions": {} })).expect("valid Scope")
}

fn admission() -> HistoryAdmission {
    Arc::new(|peer_id: &str| {
        spoke_ok((principal(peer_id), scope(ADMITTED_SCOPE)))
    })
}

/// `HistoryPortService` over the scripted port (+ optional bounded dedup).
fn history_service(
    port: Arc<ScriptedHistoryPort>,
    dedup_capacity: Option<usize>,
) -> Arc<HistoryPortService> {
    let service = HistoryPortService::new(port, admission());
    match dedup_capacity {
        Some(capacity) => Arc::new(
            service.with_dedup_store(Arc::new(InMemoryHistoryDedupStore::with_capacity(capacity))),
        ),
        None => Arc::new(service),
    }
}

/// Single-scope fixture baseline adapted to the scoped knowledge face —
/// the same `ScopedBaselineStore` wiring as `memory_loopback`: the
/// fixture store keeps one scope, so each scoped call delegates to the
/// matching unscoped baseline method.
struct ScopedBaselineStore {
    baseline: Arc<dyn BaselinePorts + Send + Sync>,
}

#[async_trait]
impl ScopedKnowledgePort for ScopedBaselineStore {
    async fn get_scoped_knowledge_entry(
        &self,
        _scope: &Scope,
        entry_id: &str,
    ) -> SpokeResult<KnowledgeEntry> {
        self.baseline.get_knowledge_entry(entry_id).await
    }

    async fn put_scoped_knowledge_entry(
        &self,
        _scope: &Scope,
        entry: KnowledgeEntry,
        expected_base_revision: Option<u64>,
    ) -> SpokeResult<KnowledgeEntry> {
        self.baseline
            .put_knowledge_entry(entry, expected_base_revision)
            .await
    }

    async fn list_scoped_knowledge_entries(
        &self,
        scope: &Scope,
    ) -> SpokeResult<Vec<KnowledgeEntry>> {
        self.baseline.list_knowledge_entries(scope).await
    }
}

/// Knowledge face over the fixture store admitting `ADMITTED_SCOPE` for
/// every authenticated peer — the write path exercised by the
/// conditional-put conformance steps.
fn knowledge_face(baseline: Arc<dyn BaselinePorts + Send + Sync>) -> Arc<RemoteKnowledgeFace> {
    let admission: KnowledgeAdmission =
        Arc::new(|_peer| spoke_ok(scope(ADMITTED_SCOPE)));
    Arc::new(RemoteKnowledgeFace {
        store: Arc::new(ScopedBaselineStore { baseline }),
        admission,
    })
}

struct HistoryHost {
    responder: Arc<ConnectResponder>,
    client: Arc<RemoteAdapter>,
}

/// Start a responder serving `history` (or no history face) and dial it.
/// `seed_entries` are KnowledgeEntry wire objects loaded into the host's
/// write store before dial — the conditional-put steps exercise the
/// unchanged write path over the same responder.
async fn dial_host(
    service: Option<Arc<dyn RemoteHistoryService>>,
    host_capabilities: &[&str],
    client_capabilities: &[&str],
    serve_budget_ms: Option<u64>,
    client_timeout_ms: Option<u64>,
    seed_entries: &[Value],
) -> HistoryHost {
    let pair = loopback_transport_pair();
    let peer_id_client = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let adapter = ToyWorldAdapter::with_committed_fixtures();
    for entry in seed_entries {
        let entry: KnowledgeEntry =
            serde_json::from_value(entry.clone()).expect("seed entry decodes");
        adapter.with_store_mut(|store| {
            store.entries.insert(entry.entry_id.clone(), entry);
        });
    }
    let baseline: Arc<dyn BaselinePorts + Send + Sync> = Arc::new(adapter);
    let mut ports = RemoteServePortsComposite::new(Arc::clone(&baseline), None, None)
        .with_knowledge(knowledge_face(baseline));
    if let Some(service) = service {
        ports = ports.with_history(service);
    }
    let ports: Arc<dyn RemoteServePorts + Send + Sync> = Arc::new(ports);
    let responder = connect_responder(ConnectResponderOptions {
        transport: Arc::new(pair.server.clone()),
        identity: RemoteIdentity { seed: seed_host() },
        manifest: manifest("history-conformance-host", host_capabilities),
        allowlist: vec![peer_id_client.clone()],
        peer_keys: HashMap::from([(peer_id_client, pubkey_client())]),
        ports: Some(ports),
        assemble_view_policy: None,
        invoke_timeout_ms: serve_budget_ms,
    })
    .await;
    let peer_id_host = derive_peer_id_from_ed25519_pubkey(&pubkey_host());
    let client = connect_remote_adapter(RemoteAdapterOptions {
        transport: Arc::new(pair.client),
        local_identity: RemoteIdentity {
            seed: seed_client(),
        },
        local_manifest: manifest("history-conformance-client", client_capabilities),
        remote_pubkey: pubkey_host(),
        allowlist: vec![peer_id_host],
        invoke_timeout_ms: client_timeout_ms,
        capability_token: None,
    })
    .await
    .expect("dial");
    HistoryHost { responder, client }
}

impl HistoryHost {
    fn close(&self) {
        self.client.close();
        self.responder.close();
    }
}

// ── Step execution ────────────────────────────────────────────────────────

/// The observed step outcome in the corpus's normalized shape: get as
/// `{ "snapshot": .. }`, prune as `{ "deleted": .., "floor_revision": .. }`.
enum StepOutcome {
    Value(Value),
    Reject(SpokeReject),
}

/// One step's request fields, normalized.
struct StepRequest {
    op: String,
    entity_kind: String,
    entity_id: String,
    revision: Option<u64>,
    keep: Option<u64>,
    limit: Option<u64>,
    cursor: Option<String>,
    from_revision: Option<u64>,
    to_revision: Option<u64>,
    idempotency_key: Option<String>,
    request: Value,
}

fn parse_step(step: &Value, default_op: Option<&str>) -> StepRequest {
    let op = step
        .get("op")
        .and_then(Value::as_str)
        .or(default_op)
        .expect("step op")
        .to_string();
    let request = step["request"].clone();
    StepRequest {
        // Non-history ops (the conditional `port.knowledge.put` steps)
        // carry no selectors — absent members normalize to empty.
        entity_kind: request["entity_kind"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        entity_id: request["entity_id"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        revision: request["revision"].as_u64(),
        keep: request["keep"].as_u64(),
        limit: request["limit"].as_u64(),
        cursor: request["cursor"].as_str().map(str::to_string),
        from_revision: request["from_revision"].as_u64(),
        to_revision: request["to_revision"].as_u64(),
        idempotency_key: request["idempotency_key"].as_str().map(str::to_string),
        request,
        op,
    }
}

/// Dispatch a step. For `wire` the typed client is the boundary (get and
/// prune with a caller-supplied or request-carried key); for `service` the
/// raw request value goes through `HistoryPortService::invoke` verbatim.
async fn run_step(
    surface: &str,
    host: Option<&HistoryHost>,
    service: &Arc<dyn RemoteHistoryService>,
    client_peer: &str,
    step: &StepRequest,
) -> StepOutcome {
    if surface == "service" {
        assert!(
            step.op.starts_with("history."),
            "service surface serves history ops only, got {}",
            step.op
        );
        return match service
            .invoke(client_peer, &step.op, step.request.clone())
            .await
        {
            SpokeResult::Ok(value) => StepOutcome::Value(value),
            SpokeResult::Reject(reject) => StepOutcome::Reject(reject),
        };
    }
    let host = host.expect("wire step needs a dialed host");
    let client_principal = principal(client_peer);
    let client_scope = scope(ADMITTED_SCOPE);
    match step.op.as_str() {
        "history.revisions.get" => {
            match HistoryPort::get_history_snapshot(
                host.client.as_ref(),
                &client_principal,
                &client_scope,
                &step.entity_kind,
                &step.entity_id,
                step.revision.expect("get revision"),
            )
            .await
            {
                SpokeResult::Ok(snapshot) => StepOutcome::Value(json!({ "snapshot": snapshot })),
                SpokeResult::Reject(reject) => StepOutcome::Reject(reject),
            }
        }
        "history.revisions.prune" => {
            match host
                .client
                .prune_history(
                    &client_scope,
                    &step.entity_kind,
                    &step.entity_id,
                    step.keep.expect("prune keep"),
                    step.idempotency_key.as_deref(),
                )
                .await
            {
                SpokeResult::Ok(result) => StepOutcome::Value(serde_json::to_value(result).expect("prune result serializes")),
                SpokeResult::Reject(reject) => StepOutcome::Reject(reject),
            }
        }
        "history.revisions.list" => {
            match HistoryPort::list_history_revisions(
                host.client.as_ref(),
                &client_principal,
                &client_scope,
                &step.entity_kind,
                &step.entity_id,
                step.limit.expect("list limit"),
                step.cursor.as_deref(),
            )
            .await
            {
                SpokeResult::Ok(list) => {
                    StepOutcome::Value(serde_json::to_value(list).expect("list serializes"))
                }
                SpokeResult::Reject(reject) => StepOutcome::Reject(reject),
            }
        }
        "history.revisions.diff" => {
            match HistoryPort::diff_history_revisions(
                host.client.as_ref(),
                &client_principal,
                &client_scope,
                &step.entity_kind,
                &step.entity_id,
                step.from_revision.expect("diff from_revision"),
                step.to_revision.expect("diff to_revision"),
            )
            .await
            {
                SpokeResult::Ok(diff) => {
                    StepOutcome::Value(serde_json::to_value(diff).expect("diff serializes"))
                }
                SpokeResult::Reject(reject) => StepOutcome::Reject(reject),
            }
        }
        // Conditional entity write (contract §Checkpoints: a below-floor
        // conditional put keeps the entity's existing OCC outcome — the
        // write path never consults the history floor).
        "port.knowledge.put" => {
            let entry: KnowledgeEntry = serde_json::from_value(
                step.request["entry"].clone(),
            )
            .expect("put step entry decodes");
            match host
                .client
                .put_knowledge_entry(
                    entry,
                    step.request["expected_base_revision"].as_u64(),
                )
                .await
            {
                SpokeResult::Ok(entry) => {
                    StepOutcome::Value(serde_json::to_value(entry).expect("entry serializes"))
                }
                SpokeResult::Reject(reject) => StepOutcome::Reject(reject),
            }
        }
        other => panic!("unknown history op {other}"),
    }
}

// ── Expect vocabulary ─────────────────────────────────────────────────────

/// `dotted.path[0]` lookup into a `Value`.
fn path_get<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for segment in path.split('.') {
        if let Some((name, index)) = segment.split_once('[') {
            let index: usize = index.trim_end_matches(']').parse().expect("array index");
            current = current.get(name)?.get(index)?;
        } else {
            current = current.get(segment)?;
        }
    }
    Some(current)
}

/// Containment: every (nested) member of `expected` equals the
/// corresponding member of `actual`.
fn details_contain(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Object(actual), Value::Object(expected)) => expected
            .iter()
            .all(|(key, want)| actual.get(key).is_some_and(|have| details_contain(have, want))),
        _ => actual == expected,
    }
}

fn reject_code_str(reject: &SpokeReject) -> &str {
    reject.code.as_str()
}

/// Assert one expect object against an observed outcome. `provider_calls`
/// is the cumulative scripted-port call count at this point.
fn check_expect(
    case_id: &str,
    expect: &Value,
    outcome: &StepOutcome,
    provider_calls: usize,
    stored_snapshot: Option<&Value>,
) {
    if let Some(code) = expect.get("error_code").and_then(Value::as_str) {
        let StepOutcome::Reject(reject) = outcome else {
            panic!("case {case_id}: expected reject {code}, got success {outcome:?}");
        };
        match code {
            // Dispatch-layer wire codes arrive client-side mapped to
            // CAPABILITY_PORT_MISSING with details.wire_code preserved.
            "capability_missing" | "op_unsupported" => {
                assert_eq!(
                    reject.code,
                    SpokeRejectCode::CapabilityPortMissing,
                    "case {case_id}: expected CAPABILITY_PORT_MISSING for wire {code}, got {reject:?}"
                );
                let wire_code = reject
                    .details
                    .as_ref()
                    .and_then(|d| d.get("wire_code"))
                    .and_then(Value::as_str);
                assert_eq!(
                    wire_code,
                    Some(code),
                    "case {case_id}: details.wire_code"
                );
            }
            known => {
                assert_eq!(
                    reject_code_str(reject),
                    known,
                    "case {case_id}: reject code"
                );
            }
        }
        if let Some(want) = expect.get("details") {
            let have = reject.details.as_ref().map(|d| Value::Object(d.clone()));
            assert!(
                have.as_ref().is_some_and(|h| details_contain(h, want)),
                "case {case_id}: details {want} not contained in {have:?}"
            );
        }
        if expect.get("no_details").and_then(Value::as_bool) == Some(true) {
            assert!(
                reject.details.as_ref().is_none_or(serde_json::Map::is_empty),
                "case {case_id}: refusal must carry no distinguishing details, got {:?}",
                reject.details
            );
        }
    } else {
        assert!(
            expect.get("success").and_then(Value::as_bool) == Some(true),
            "case {case_id}: expect must carry error_code or success"
        );
        let StepOutcome::Value(value) = outcome else {
            panic!("case {case_id}: expected success, got {outcome:?}");
        };
        if let Some(state) = expect.get("state").and_then(Value::as_array) {
            for assertion in state {
                let path = assertion["path"].as_str().expect("state path");
                let want = &assertion["equals"];
                let have = path_get(value, path);
                assert_eq!(
                    have,
                    Some(want),
                    "case {case_id}: state.{path} expected {want}, got {have:?}"
                );
            }
        }
        if let Some(present) = expect.get("present").and_then(Value::as_array) {
            for path in present {
                let path = path.as_str().expect("present path");
                assert!(
                    path_get(value, path).is_some(),
                    "case {case_id}: member {path} must be present (explicit-empty survives)"
                );
            }
        }
        if let Some(absent) = expect.get("absent").and_then(Value::as_array) {
            for path in absent {
                let path = path.as_str().expect("absent path");
                assert!(
                    path_get(value, path).is_none(),
                    "case {case_id}: member {path} must be absent"
                );
            }
        }
        if let Some(equal) = expect.get("canonical_equal") {
            let path = equal["path"].as_str().expect("canonical_equal path");
            let member = path_get(value, path)
                .unwrap_or_else(|| panic!("case {case_id}: canonical_equal path {path}"));
            let stored = stored_snapshot.expect("canonical_equal needs a stored_snapshot");
            let left = expect_ok(jcs_sha256_hex(member));
            let right = expect_ok(jcs_sha256_hex(stored));
            assert_eq!(
                left, right,
                "case {case_id}: canonical bytes at {path} must equal the seeded snapshot's"
            );
        }
    }
    if let Some(want) = expect.get("provider_calls").and_then(Value::as_u64) {
        assert_eq!(
            provider_calls, want as usize,
            "case {case_id}: provider call count"
        );
    }
}

impl std::fmt::Debug for StepOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StepOutcome::Value(value) => write!(f, "Value({value})"),
            StepOutcome::Reject(reject) => write!(f, "Reject({reject:?})"),
        }
    }
}

// ── Corpus integrity ──────────────────────────────────────────────────────

struct Scenario {
    id: String,
    cases: Vec<Value>,
}

fn load_scenarios() -> Vec<Scenario> {
    let mut files: Vec<PathBuf> = fs::read_dir(corpus_root())
        .expect("corpus directory")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()?.to_str()? == "json").then_some(path)
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let value: Value =
                serde_json::from_str(&fs::read_to_string(&path).expect("read vector"))
                    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            // Pure-helper vector files (`vectors`, e.g. revision-list/-diff)
            // are not scenario files; only a file declaring `cases` joins the
            // corpus.
            let cases = value.get("cases")?;
            let cases = cases.as_array().cloned().unwrap_or_else(|| {
                panic!("{}: cases must be an array", path.display())
            });
            let id = value["id"]
                .as_str()
                .unwrap_or_else(|| panic!("{}: scenario id must be a string", path.display()))
                .to_string();
            Some(Scenario { id, cases })
        })
        .collect()
}

const REQUIRED_SCENARIOS: [&str; 6] = [
    "canonical-snapshot",
    "dedup-replay",
    "prune-floor",
    "refusals",
    "revision-diff",
    "revision-list",
];

const EXPECT_KEYS: [&str; 9] = [
    "error_code",
    "details",
    "no_details",
    "success",
    "state",
    "present",
    "absent",
    "canonical_equal",
    "provider_calls",
];

#[test]
fn corpus_integrity() {
    let scenarios = load_scenarios();
    for required in REQUIRED_SCENARIOS {
        let scenario = scenarios
            .iter()
            .find(|scenario| scenario.id == required)
            .unwrap_or_else(|| panic!("scenario {required} missing"));
        assert!(
            !scenario.cases.is_empty(),
            "scenario {required} carries no cases"
        );
    }
    let mut seen_ids = std::collections::BTreeSet::new();
    for scenario in &scenarios {
        for case in &scenario.cases {
            let id = case["id"].as_str().expect("case id");
            assert!(seen_ids.insert(id), "duplicate case id {id}");
            let surface = case["surface"].as_str().expect("surface");
            assert!(matches!(surface, "wire" | "service"), "case {id} surface");
            let outcome = case["outcome"].as_str().expect("outcome");
            assert_eq!(outcome, "identical", "case {id} outcome");
            assert!(case["invariant"].is_string(), "case {id} invariant");
            assert!(case["what"].is_string(), "case {id} what");
            assert!(case["request"].is_object(), "case {id} request");
            let op = case["op"].as_str().expect("case op");
            assert!(
                matches!(
                    op,
                    "history.revisions.get"
                        | "history.revisions.prune"
                        | "history.revisions.list"
                        | "history.revisions.diff"
                        | "port.knowledge.put"
                ),
                "case {id} op {op}"
            );
            let expect = &case["expect"];
            assert!(expect.is_object() && !expect.as_object().unwrap().is_empty());
            for key in expect.as_object().unwrap().keys() {
                assert!(
                    EXPECT_KEYS.contains(&key.as_str()),
                    "case {id}: unknown expect key {key}"
                );
            }
            assert!(
                expect.get("error_code").is_some() || expect.get("success").is_some(),
                "case {id}: expect needs error_code or success"
            );
            for step_list in ["setup", "then"] {
                for step in case[step_list].as_array().into_iter().flatten() {
                    let op = step["op"].as_str().expect("step op");
                    assert!(
                        matches!(
                            op,
                            "history.revisions.get"
                                | "history.revisions.prune"
                                | "history.revisions.list"
                                | "history.revisions.diff"
                                | "port.knowledge.put"
                        ),
                        "case {id} step op {op}"
                    );
                    assert!(step["request"].is_object(), "case {id} step request");
                    if let Some(step_expect) = step.get("expect") {
                        for key in step_expect.as_object().unwrap().keys() {
                            assert!(
                                EXPECT_KEYS.contains(&key.as_str()),
                                "case {id}: unknown step expect key {key}"
                            );
                        }
                    }
                }
            }
            for entity in case["input"]["entities"].as_array().into_iter().flatten() {
                assert!(entity["entity_kind"].is_string(), "case {id} entity_kind");
                assert!(entity["entity_id"].is_string(), "case {id} entity_id");
                assert!(entity["checkpoints"].is_array(), "case {id} checkpoints");
                let stored = &entity["stored_snapshot"];
                assert_eq!(
                    stored["entity_kind"], entity["entity_kind"],
                    "case {id}: stored snapshot entity_kind must match"
                );
                assert_eq!(
                    stored["entity_id"], entity["entity_id"],
                    "case {id}: stored snapshot entity_id must match"
                );
            }
        }
    }
    // No corpus-case count pin: adding a case must not break an aggregate
    // assertion — per-case id uniqueness and the per-case semantic checks
    // above carry the corpus contract.
}

// ── Corpus execution ──────────────────────────────────────────────────────

fn stored_snapshot_for(case: &Value, request: &StepRequest) -> Option<Value> {
    case["input"]["entities"]
        .as_array()?
        .iter()
        .find(|e| {
            e["entity_kind"].as_str() == Some(request.entity_kind.as_str())
                && e["entity_id"].as_str() == Some(request.entity_id.as_str())
        })
        .map(|e| e["stored_snapshot"].clone())
}

#[tokio::test]
async fn history_wire_conformance() {
    let scenarios = load_scenarios();
    let mut failures: Vec<String> = Vec::new();
    for scenario in &scenarios {
        for case in &scenario.cases {
            let case_id = format!("{}/{}", scenario.id, case["id"].as_str().unwrap());
            if let Err(error) = run_case(case).await {
                failures.push(format!("{case_id}: {error}"));
            }
        }
    }
    assert!(failures.is_empty(), "conformance failures:\n{}", failures.join("\n"));
}

/// Run one case; a step panic is captured as the case's failure line so one
/// broken vector cannot mask the rest of the corpus.
async fn run_case(case: &Value) -> Result<(), String> {
    use futures::FutureExt;
    let case_id = case["id"].as_str().unwrap_or("?").to_string();
    let surface = case["surface"].as_str().unwrap_or("wire");
    let input = &case["input"];
    let entities = input["entities"].as_array().cloned().unwrap_or_default();
    let port = ScriptedHistoryPort::load(&entities);
    let dedup_capacity = input
        .get("dedup_capacity")
        .and_then(Value::as_u64)
        .map(|c| c as usize);
    let service: Arc<dyn RemoteHistoryService> =
        history_service(Arc::clone(&port), dedup_capacity);
    let history_face = input
        .get("history_face")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let client_caps: Vec<String> = input
        .get("client_capabilities")
        .and_then(Value::as_array)
        .map(|caps| {
            caps.iter()
                .map(|c| c.as_str().expect("capability").to_string())
                .collect()
        })
        .unwrap_or_else(|| CLIENT_CAPABILITIES.iter().map(|c| c.to_string()).collect());
    let host_caps: Vec<String> = input
        .get("host_capabilities")
        .and_then(Value::as_array)
        .map(|caps| {
            caps.iter()
                .map(|c| c.as_str().expect("capability").to_string())
                .collect()
        })
        .unwrap_or_else(|| HOST_CAPABILITIES.iter().map(|c| c.to_string()).collect());
    let seed_entries: Vec<Value> = input
        .get("seed_entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());

    let body = std::panic::AssertUnwindSafe(async {
        // Wire surface: dial a responder whose composite carries the
        // service (or not); service surface talks to the service directly.
        let host = if surface == "wire" {
            let caps: Vec<&str> = client_caps.iter().map(String::as_str).collect();
            let host_caps: Vec<&str> = host_caps.iter().map(String::as_str).collect();
            Some(
                dial_host(
                    history_face.then(|| Arc::clone(&service)),
                    &host_caps,
                    &caps,
                    None,
                    None,
                    &seed_entries,
                )
                .await,
            )
        } else {
            None
        };

        let execute = async |step: &StepRequest| -> StepOutcome {
            run_step(surface, host.as_ref(), &service, &client_peer, step).await
        };

        // setup steps: execute, honoring an optional per-step expect.
        if let Some(setup) = case["setup"].as_array() {
            for step in setup {
                let parsed = parse_step(step, None);
                let outcome = execute(&parsed).await;
                if let Some(expect) = step.get("expect") {
                    check_expect(&case_id, expect, &outcome, port.calls(), None);
                } else if let StepOutcome::Reject(reject) = &outcome {
                    panic!("setup step rejected: {reject:?}");
                }
            }
        }

        // The op under test.
        let parsed_op = parse_step(case, None);
        let stored = stored_snapshot_for(case, &parsed_op);
        let outcome = execute(&parsed_op).await;
        check_expect(
            &case_id,
            &case["expect"],
            &outcome,
            port.calls(),
            stored.as_ref(),
        );

        // then steps.
        if let Some(then) = case["then"].as_array() {
            for step in then {
                let parsed = parse_step(step, None);
                let outcome = execute(&parsed).await;
                if let Some(expect) = step.get("expect") {
                    let stored = stored_snapshot_for(case, &parsed);
                    check_expect(&case_id, expect, &outcome, port.calls(), stored.as_ref());
                }
            }
        }

        if let Some(host) = host {
            host.close();
        }
    })
    .catch_unwind()
    .await;
    body.map_err(|panic| {
        panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "panic".to_string())
    })
}

// ── Responder-specific rows (beyond the corpus) ───────────────────────────

/// The serving boundary rejects a provider snapshot targeting different
/// selectors — the client sees the transport decode error, never a
/// wrong-target `Ok`.
#[tokio::test]
async fn wrong_target_snapshot_is_transport_decode_error() {
    struct WrongTargetPort;
    #[async_trait]
    impl HistoryPort for WrongTargetPort {
        async fn get_history_snapshot(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _kind: &str,
            _id: &str,
            revision: u64,
        ) -> SpokeResult<RevisionSnapshot> {
            serde_json::from_value(json!({
                "schema_version": 1,
                "entity_kind": "knowledge_entry",
                "entity_id": "ke_OTHER",
                "revision": revision,
                "snapshot": {
                    "schema_version": 1,
                    "entry_id": "ke_OTHER",
                    "entry_type": "note",
                    "canonical_name": "wrong-target",
                    "status": "confirmed",
                    "revision": revision,
                    "body": {},
                    "extensions": {}
                },
                "extensions": {}
            }))
            .map(SpokeResult::Ok)
            .unwrap_or_else(|e| spoke_reject(SpokeRejectCode::InternalError, e.to_string(), None))
        }

        async fn prune_history(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _kind: &str,
            _id: &str,
            _keep: u64,
        ) -> SpokeResult<HistoryPruneResult> {
            spoke_ok(HistoryPruneResult {
                deleted: 0,
                floor_revision: None,
            })
        }

        async fn list_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _kind: &str,
            _id: &str,
            _limit: u64,
            _cursor: Option<&str>,
        ) -> SpokeResult<HistoryRevisionList> {
            unreachable!("snapshot-only fixture")
        }

        async fn diff_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _kind: &str,
            _id: &str,
            _from_revision: u64,
            _to_revision: u64,
        ) -> SpokeResult<HistoryRevisionDiff> {
            unreachable!("snapshot-only fixture")
        }
    }

    let port: Arc<dyn HistoryPort + Send + Sync> = Arc::new(WrongTargetPort);
    let service: Arc<dyn RemoteHistoryService> =
        Arc::new(HistoryPortService::new(port, admission()));
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let result = HistoryPort::get_history_snapshot(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_requested",
        3,
    )
    .await;
    match result {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError);
            let kind = reject
                .details
                .as_ref()
                .and_then(|d| d.get("kind"))
                .and_then(Value::as_str);
            assert_eq!(kind, Some("transport"), "wrong-target is a transport decode error");
        }
        SpokeResult::Ok(_) => panic!("wrong-target snapshot must never decode to Ok"),
    }
    host.close();
}

/// qc2 Critical 2 / qc3-01 — the `2^53` revision endpoint crosses a signed
/// Rust Connect session end to end: request signing, responder
/// verification, service admission, provider dispatch, and both response
/// validation boundaries all carry the endpoint's equal number spelling.
#[tokio::test]
async fn signed_prune_carries_the_exact_integer_endpoint() {
    const ENDPOINT: u64 = 9_007_199_254_740_992;

    struct EndpointPort {
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl HistoryPort for EndpointPort {
        async fn get_history_snapshot(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _revision: u64,
        ) -> SpokeResult<RevisionSnapshot> {
            unreachable!("prune-only fixture")
        }

        async fn prune_history(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            keep: u64,
        ) -> SpokeResult<HistoryPruneResult> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            // Echoing `keep` proves the provider observed the endpoint.
            spoke_ok(HistoryPruneResult {
                deleted: keep,
                floor_revision: Some(ENDPOINT),
            })
        }

        async fn list_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _limit: u64,
            _cursor: Option<&str>,
        ) -> SpokeResult<HistoryRevisionList> {
            unreachable!("prune-only fixture")
        }

        async fn diff_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _from_revision: u64,
            _to_revision: u64,
        ) -> SpokeResult<HistoryRevisionDiff> {
            unreachable!("prune-only fixture")
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let service: Arc<dyn RemoteHistoryService> = Arc::new(HistoryPortService::new(
        Arc::new(EndpointPort {
            calls: Arc::clone(&calls),
        }),
        admission(),
    ));
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let result = host
        .client
        .prune_history(
            &scope(ADMITTED_SCOPE),
            "knowledge_entry",
            "ke_endpoint",
            ENDPOINT,
            Some("k-endpoint"),
        )
        .await;
    let SpokeResult::Ok(result) = result else {
        panic!("a signed prune at the 2^53 endpoint must succeed: {result:?}")
    };
    assert_eq!(result.deleted, ENDPOINT, "the provider saw keep = 2^53");
    assert_eq!(result.floor_revision, Some(ENDPOINT));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    host.close();
}

/// The first integer past the endpoint has no canonical signed identity, so
/// the call refuses before the port ever runs (qc3-01).
#[tokio::test]
async fn signed_prune_refuses_the_first_integer_past_the_endpoint() {
    let port = ScriptedHistoryPort::load(&[json!({
        "entity_kind": "knowledge_entry",
        "entity_id": "ke_endpoint",
        "checkpoints": [1, 3, 5],
        "stored_snapshot": {
            "schema_version": 1,
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_endpoint",
            "revision": 1,
            "snapshot": {
                "schema_version": 1,
                "entry_id": "ke_endpoint",
                "entry_type": "note",
                "canonical_name": "endpoint",
                "status": "confirmed",
                "revision": 1,
                "body": {},
                "extensions": {}
            },
            "extensions": {}
        }
    })]);
    let service = history_service(Arc::clone(&port), None);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let result = host
        .client
        .prune_history(
            &scope(ADMITTED_SCOPE),
            "knowledge_entry",
            "ke_endpoint",
            9_007_199_254_740_993,
            Some("k-past-endpoint"),
        )
        .await;
    match result {
        SpokeResult::Reject(reject) => assert_eq!(reject.code, SpokeRejectCode::InternalError),
        SpokeResult::Ok(value) => panic!("2^53 + 1 must refuse, served {value:?}"),
    }
    assert_eq!(port.calls(), 0, "the port never runs");
    host.close();
}

/// §14.2/§14.3: a serve budget that expires AFTER the history service was
/// invoked answers `OUTCOME_UNCERTAIN`/`uncertain` — the detached prune
/// still settles and records, so a same-key replay recovers the outcome.
#[tokio::test]
async fn expired_serve_budget_is_outcome_uncertain_then_replay_recovers() {
    let port = ScriptedHistoryPort::load(&[json!({
        "entity_kind": "knowledge_entry",
        "entity_id": "ke_slow",
        "checkpoints": [1, 3, 5],
        "stored_snapshot": {
            "schema_version": 1,
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_slow",
            "revision": 1,
            "snapshot": {
                "schema_version": 1,
                "entry_id": "ke_slow",
                "entry_type": "note",
                "canonical_name": "slow-fixture",
                "status": "confirmed",
                "revision": 1,
                "body": {},
                "extensions": {}
            },
            "extensions": {}
        }
    })]);

    /// Prune takes longer than the responder's serve budget.
    struct SlowPrunePort {
        inner: Arc<ScriptedHistoryPort>,
    }
    #[async_trait]
    impl HistoryPort for SlowPrunePort {
        async fn get_history_snapshot(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            revision: u64,
        ) -> SpokeResult<RevisionSnapshot> {
            self.inner
                .get_history_snapshot(principal, scope, kind, id, revision)
                .await
        }
        async fn prune_history(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            keep: u64,
        ) -> SpokeResult<HistoryPruneResult> {
            tokio::time::sleep(Duration::from_millis(200)).await;
            self.inner
                .prune_history(principal, scope, kind, id, keep)
                .await
        }

        async fn list_history_revisions(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            limit: u64,
            cursor: Option<&str>,
        ) -> SpokeResult<HistoryRevisionList> {
            self.inner
                .list_history_revisions(principal, scope, kind, id, limit, cursor)
                .await
        }

        async fn diff_history_revisions(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            from_revision: u64,
            to_revision: u64,
        ) -> SpokeResult<HistoryRevisionDiff> {
            self.inner
                .diff_history_revisions(principal, scope, kind, id, from_revision, to_revision)
                .await
        }
    }

    let slow: Arc<dyn HistoryPort + Send + Sync> = Arc::new(SlowPrunePort {
        inner: Arc::clone(&port),
    });
    let service: Arc<dyn RemoteHistoryService> =
        Arc::new(HistoryPortService::new(slow, admission()));
    // Responder serve budget 60ms < the 200ms port call < client budget.
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        Some(60),
        Some(5000),
        &[],
    )
    .await;
    let first = host
        .client
        .prune_history(
            &scope(ADMITTED_SCOPE),
            "knowledge_entry",
            "ke_slow",
            2,
            Some("uncertain-key"),
        )
        .await;
    match first {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::OutcomeUncertain);
            let retry_class = reject
                .details
                .as_ref()
                .and_then(|d| d.get("retry_class"))
                .and_then(Value::as_str);
            assert_eq!(retry_class, Some("uncertain"));
        }
        SpokeResult::Ok(_) => panic!("expired serve budget must answer OUTCOME_UNCERTAIN"),
    }
    // The detached invoke keeps running: let it settle and record, then a
    // same-key replay returns the recorded outcome without re-executing.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let replay = host
        .client
        .prune_history(
            &scope(ADMITTED_SCOPE),
            "knowledge_entry",
            "ke_slow",
            2,
            Some("uncertain-key"),
        )
        .await;
    let result = expect_ok(replay);
    assert_eq!(result.deleted, 1);
    assert_eq!(result.floor_revision, Some(2));
    assert_eq!(port.calls(), 1, "replay must not re-execute the port");
    host.close();
}

// §9.1: tombstones are permanent for the store's lifetime — capacity
// eviction applies to records only, so a key whose recorded outcome was
// evicted answers `Evicted` (→ `RECEIPT_EXPIRED`) no matter how many
// later keys evict their own records; it never falls back to `Unseen`.
#[tokio::test]
async fn tombstones_survive_record_capacity() {
    let store = InMemoryHistoryDedupStore::with_capacity(1);
    let record = HistoryDedupRecord {
        payload_digest: "d".to_string(),
        outcome: spoke_ok(json!({ "deleted": 0, "floor_revision": null })),
    };
    // Three keys at capacity 1: k-1 and k-2 are both evicted; a bounded
    // tombstone ring would already have forgotten k-1.
    for key in ["k-1", "k-2", "k-3"] {
        store.record(key, record.clone()).await;
    }
    assert_eq!(store.lookup("k-1").await, HistoryDedupLookup::Evicted);
    assert_eq!(store.lookup("k-2").await, HistoryDedupLookup::Evicted);
    assert!(
        matches!(store.lookup("k-3").await, HistoryDedupLookup::Recorded(_)),
        "the live record survives"
    );
    assert_eq!(
        store.lookup("never-seen").await,
        HistoryDedupLookup::Unseen,
        "a never-recorded key still answers Unseen"
    );
}

// ── `history.revisions.list` / `history.revisions.diff` ──────────────────

/// One scripted entity at checkpoints `{1, 3, 5}` with revision-stable
/// content, so list pages and diffs are fully determined by the revision
/// stamps alone.
fn seeded_entity(id: &str) -> Value {
    json!({
        "entity_kind": "knowledge_entry",
        "entity_id": id,
        "checkpoints": [1, 3, 5],
        "live_revision": 6,
        "stored_snapshot": {
            "schema_version": 1,
            "entity_kind": "knowledge_entry",
            "entity_id": id,
            "revision": 1,
            "snapshot": {
                "schema_version": 1,
                "entry_id": id,
                "entry_type": "note",
                "canonical_name": "list-diff",
                "status": "confirmed",
                "revision": 1,
                "body": {},
                "extensions": {}
            },
            "extensions": {}
        }
    })
}

fn invalid_input_op(reject: &SpokeReject, op: &str) -> bool {
    reject.code == SpokeRejectCode::InvalidInput
        && reject
            .details
            .as_ref()
            .and_then(|details| details.get("op"))
            .and_then(Value::as_str)
            == Some(op)
}

#[tokio::test]
async fn list_decodes_the_default_limit_and_rejects_out_of_range_limits() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    let base = json!({"entity_kind": "knowledge_entry", "entity_id": "ke_1"});

    let page = match service.invoke("peer-a", HISTORY_OP_LIST, base.clone()).await {
        SpokeResult::Ok(value) => value,
        SpokeResult::Reject(reject) => panic!("default list refuses: {reject:?}"),
    };
    assert_eq!(
        page["revisions"],
        json!([
            {"revision": 1},
            {"revision": 2},
            {"revision": 3},
            {"revision": 4},
            {"revision": 5}
        ]),
        "the provider enumerates every reconstructable revision, not only checkpoints"
    );
    assert_eq!(page["floor_revision"], json!(0));
    assert_eq!(page.get("next_cursor"), None);
    assert_eq!(
        port.call_log.lock().expect("call log").last().map(String::as_str),
        Some("list:knowledge_entry:ke_1@100"),
        "an absent limit resolves to 100 before the port call"
    );

    for limit in [
        json!(0),
        json!(-1),
        json!(1001),
        json!(1.5),
        Value::Null,
        json!("3"),
        json!(9_007_199_254_740_992_u64),
    ] {
        let mut request = base.clone();
        request["limit"] = limit.clone();
        match service.invoke("peer-a", HISTORY_OP_LIST, request).await {
            SpokeResult::Reject(reject) => {
                assert!(invalid_input_op(&reject, HISTORY_OP_LIST), "limit {limit}: {reject:?}")
            }
            SpokeResult::Ok(value) => panic!("limit {limit} must refuse, served {value}"),
        }
    }
    let mut empty_cursor = base.clone();
    empty_cursor["cursor"] = json!("");
    match service.invoke("peer-a", HISTORY_OP_LIST, empty_cursor).await {
        SpokeResult::Reject(reject) => {
            assert!(invalid_input_op(&reject, HISTORY_OP_LIST), "{reject:?}")
        }
        SpokeResult::Ok(value) => panic!("an empty cursor must refuse, served {value}"),
    }
    assert_eq!(port.calls(), 1, "refusals never reach the port");
}

#[tokio::test]
async fn list_pages_with_a_cursor_bound_to_the_request() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    let first = match service
        .invoke(
            "peer-a",
            HISTORY_OP_LIST,
            json!({"entity_kind": "knowledge_entry", "entity_id": "ke_1", "limit": 3}),
        )
        .await
    {
        SpokeResult::Ok(value) => value,
        SpokeResult::Reject(reject) => panic!("first page refuses: {reject:?}"),
    };
    assert_eq!(
        first["revisions"],
        json!([
            {"revision": 1},
            {"revision": 2},
            {"revision": 3}
        ])
    );
    let cursor = first["next_cursor"]
        .as_str()
        .expect("a non-final page carries a cursor")
        .to_string();

    let second = match service
        .invoke(
            "peer-a",
            HISTORY_OP_LIST,
            json!({
                "entity_kind": "knowledge_entry",
                "entity_id": "ke_1",
                "limit": 3,
                "cursor": cursor,
            }),
        )
        .await
    {
        SpokeResult::Ok(value) => value,
        SpokeResult::Reject(reject) => panic!("second page refuses: {reject:?}"),
    };
    assert_eq!(
        second["revisions"],
        json!([{"revision": 4}, {"revision": 5}])
    );
    assert_eq!(second.get("next_cursor"), None);
    assert_eq!(port.calls(), 2);

    // The cursor binds the resolved limit and the entity.
    for request in [
        json!({
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_1",
            "limit": 4,
            "cursor": cursor,
        }),
        json!({
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_2",
            "limit": 3,
            "cursor": cursor,
        }),
    ] {
        match service.invoke("peer-a", HISTORY_OP_LIST, request).await {
            SpokeResult::Reject(reject) => {
                assert!(invalid_input_op(&reject, HISTORY_OP_LIST), "{reject:?}")
            }
            SpokeResult::Ok(value) => panic!("a misbound cursor must refuse, served {value}"),
        }
    }
    assert_eq!(port.calls(), 2, "cursor refusals run before the port");
}

/// ADR worked pagination on one dialed harness: the first page's actual
/// `next_cursor` drives the second request with the same limit.
#[tokio::test]
async fn worked_pagination_continues_with_the_issued_cursor() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_page")]);
    let service: Arc<dyn RemoteHistoryService> = history_service(Arc::clone(&port), None);
    let host = dial_host(
        Some(Arc::clone(&service)),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);

    expect_ok(
        host.client
            .prune_history(
                &scope,
                "knowledge_entry",
                "ke_page",
                2,
                Some("prune-worked-page"),
            )
            .await,
    );

    let first = expect_ok(
        HistoryPort::list_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_page",
            2,
            None,
        )
        .await,
    );
    assert_eq!(
        first
            .revisions
            .iter()
            .map(|entry| entry.revision)
            .collect::<Vec<_>>(),
        vec![2, 3]
    );
    assert_eq!(first.floor_revision, 2);
    let cursor = first.next_cursor.expect("the first page carries a cursor");

    let second = expect_ok(
        HistoryPort::list_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_page",
            2,
            Some(&cursor),
        )
        .await,
    );
    assert_eq!(
        second
            .revisions
            .iter()
            .map(|entry| entry.revision)
            .collect::<Vec<_>>(),
        vec![4, 5]
    );
    assert_eq!(second.floor_revision, 2);
    assert!(
        second.next_cursor.is_none(),
        "the last page carries no cursor"
    );
    host.close();
}

#[tokio::test]
async fn diff_rejects_reversed_ranges_and_passes_ordered_operations() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    let base = json!({
        "entity_kind": "knowledge_entry",
        "entity_id": "ke_1",
        "from_revision": 2,
        "to_revision": 5,
    });
    let diff = match service.invoke("peer-a", HISTORY_OP_DIFF, base.clone()).await {
        SpokeResult::Ok(value) => value,
        SpokeResult::Reject(reject) => panic!("diff refuses: {reject:?}"),
    };
    assert_eq!(diff["from_revision"], json!(2));
    assert_eq!(diff["to_revision"], json!(5));
    assert_eq!(
        diff["operations"],
        json!([{"op": "replace", "path": "/revision", "value": 5}]),
        "the provider patch passes through unchanged"
    );

    let mut reversed = base.clone();
    reversed["from_revision"] = json!(5);
    reversed["to_revision"] = json!(2);
    match service.invoke("peer-a", HISTORY_OP_DIFF, reversed).await {
        SpokeResult::Reject(reject) => {
            assert!(invalid_input_op(&reject, HISTORY_OP_DIFF), "{reject:?}")
        }
        SpokeResult::Ok(value) => panic!("a reversed range must refuse, served {value}"),
    }
    assert_eq!(port.calls(), 1, "the reversed range never reaches the port");
}

#[tokio::test]
async fn diff_equal_endpoints_answer_an_empty_patch() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    let diff = match service
        .invoke(
            "peer-a",
            HISTORY_OP_DIFF,
            json!({
                "entity_kind": "knowledge_entry",
                "entity_id": "ke_1",
                "from_revision": 3,
                "to_revision": 3,
            }),
        )
        .await
    {
        SpokeResult::Ok(value) => value,
        SpokeResult::Reject(reject) => panic!("equal endpoints refuse: {reject:?}"),
    };
    assert_eq!(diff["operations"], json!([]));
}

/// Load one fixture file's pure-helper `vectors` (the list/diff corpora
/// also carry loopback `cases`; the helper checks read `vectors` only).
fn load_vector_file(name: &str) -> Value {
    let path = corpus_root().join(name);
    serde_json::from_str(&fs::read_to_string(&path).expect("read vector file"))
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn cursor_binding_from(value: &Value) -> HistoryCursorBinding {
    HistoryCursorBinding {
        scope: serde_json::from_value(value["scope"].clone()).expect("binding scope"),
        entity_kind: value["entity_kind"]
            .as_str()
            .expect("binding entity_kind")
            .to_string(),
        entity_id: value["entity_id"]
            .as_str()
            .expect("binding entity_id")
            .to_string(),
        limit: value["limit"].as_u64().expect("binding limit"),
    }
}

#[test]
fn history_cursor_vectors_encode_and_decode_canonically() {
    let corpus = load_vector_file("revision-list.json");
    let vectors = corpus["vectors"].as_array().expect("revision-list vectors");
    assert!(!vectors.is_empty(), "revision-list carries vectors");
    for vector in vectors {
        let id = vector["id"].as_str().expect("vector id");
        let binding = cursor_binding_from(&vector["binding"]);
        let after = vector["after"].as_u64().expect("vector after");
        let cursor = vector["cursor"].as_str().expect("vector cursor");
        // Decode-only vectors (e.g. entity-mismatch) omit `encode`; a
        // present non-string value is a broken vector, not an omission.
        match vector.get("encode") {
            None => {}
            Some(Value::String(encode)) => match encode.as_str() {
                "accept" => assert_eq!(
                    expect_ok(encode_history_cursor(&binding, after)),
                    cursor,
                    "vector {id}: encoded cursor"
                ),
                "reject" => match encode_history_cursor(&binding, after) {
                    SpokeResult::Reject(reject) => assert_eq!(
                        reject.code,
                        SpokeRejectCode::InvalidInput,
                        "vector {id}: encode refusal code"
                    ),
                    SpokeResult::Ok(encoded) => {
                        panic!("vector {id}: encode must refuse, got {encoded}")
                    }
                },
                other => panic!("vector {id}: unknown encode {other}"),
            },
            Some(other) => panic!("vector {id}: encode must be a string, got {other}"),
        }
        let replay = vector
            .get("replay_binding")
            .map(cursor_binding_from)
            .unwrap_or_else(|| cursor_binding_from(&vector["binding"]));
        match vector["decode"].as_str().expect("vector decode") {
            "accept" => assert_eq!(
                expect_ok(decode_history_cursor(cursor, &replay)),
                after,
                "vector {id}: decoded position"
            ),
            "reject" => match decode_history_cursor(cursor, &replay) {
                SpokeResult::Reject(reject) => assert_eq!(
                    reject.code,
                    SpokeRejectCode::InvalidInput,
                    "vector {id}: decode refusal code"
                ),
                SpokeResult::Ok(position) => {
                    panic!("vector {id}: decode must refuse, got {position}")
                }
            },
            other => panic!("vector {id}: unknown decode {other}"),
        }
    }
}

#[test]
fn history_diff_vectors_are_byte_identical_under_rfc8785() {
    let corpus = load_vector_file("revision-diff.json");
    let vectors = corpus["vectors"].as_array().expect("revision-diff vectors");
    assert!(!vectors.is_empty(), "revision-diff carries vectors");
    for vector in vectors {
        let id = vector["id"].as_str().expect("vector id");
        let operations = diff_json_values(&vector["from"], &vector["to"]);
        let value = serde_json::to_value(&operations).expect("operations serialize");
        assert_eq!(
            serde_jcs::to_string(&value).expect("operations canonicalize"),
            vector["operations"].as_str().expect("vector operations"),
            "vector {id}: RFC 8785 operations bytes"
        );
    }
}

/// A provider whose success value must be refused at the serving boundary.
struct MalformedHistoryPort {
    list: Option<HistoryRevisionList>,
    diff: Option<HistoryRevisionDiff>,
}

#[async_trait]
impl HistoryPort for MalformedHistoryPort {
    async fn get_history_snapshot(
        &self,
        _principal: &Principal,
        _scope: &Scope,
        _kind: &str,
        _id: &str,
        _revision: u64,
    ) -> SpokeResult<RevisionSnapshot> {
        unreachable!("list/diff-only fixture")
    }

    async fn prune_history(
        &self,
        _principal: &Principal,
        _scope: &Scope,
        _kind: &str,
        _id: &str,
        _keep: u64,
    ) -> SpokeResult<HistoryPruneResult> {
        unreachable!("list/diff-only fixture")
    }

    async fn list_history_revisions(
        &self,
        _principal: &Principal,
        _scope: &Scope,
        _kind: &str,
        _id: &str,
        _limit: u64,
        _cursor: Option<&str>,
    ) -> SpokeResult<HistoryRevisionList> {
        match &self.list {
            Some(list) => spoke_ok(list.clone()),
            None => spoke_reject(SpokeRejectCode::NotFound, "no such entity", None),
        }
    }

    async fn diff_history_revisions(
        &self,
        _principal: &Principal,
        _scope: &Scope,
        _kind: &str,
        _id: &str,
        _from_revision: u64,
        _to_revision: u64,
    ) -> SpokeResult<HistoryRevisionDiff> {
        match &self.diff {
            Some(diff) => spoke_ok(diff.clone()),
            None => spoke_reject(SpokeRejectCode::NotFound, "no such entity", None),
        }
    }
}

#[tokio::test]
async fn malformed_provider_page_and_patch_are_transport_errors() {
    let is_transport = |result: SpokeResult<Value>| match result {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            reject
                .details
                .as_ref()
                .and_then(|details| details.get("kind"))
                .and_then(Value::as_str)
                == Some("transport")
        }
        SpokeResult::Ok(value) => panic!("a malformed provider success must refuse, served {value}"),
    };

    let descending = MalformedHistoryPort {
        list: Some(HistoryRevisionList {
            revisions: vec![
                spoke_operations::HistoryRevisionEntry {
                    revision: 5,
                    created_at: None,
                },
                spoke_operations::HistoryRevisionEntry {
                    revision: 2,
                    created_at: None,
                },
            ],
            floor_revision: 0,
            next_cursor: None,
        }),
        diff: None,
    };
    let service = Arc::new(HistoryPortService::new(
        Arc::new(descending),
        admission(),
    ));
    let served = service
        .invoke(
            "peer-a",
            HISTORY_OP_LIST,
            json!({"entity_kind": "knowledge_entry", "entity_id": "ke_1", "limit": 2}),
        )
        .await;
    assert!(is_transport(served), "descending revisions");

    for operations in [
        vec![JsonPatchOperation {
            op: JsonPatchOp::Remove,
            path: "/a".to_string(),
            value: Some(json!(1)),
        }],
        vec![JsonPatchOperation {
            op: JsonPatchOp::Add,
            path: "/a".to_string(),
            value: Some(json!(9_007_199_254_740_992_u64)),
        }],
        // An integral float above `2^53 - 1` carries an integer identity at
        // any depth; the strict patch domain refuses it (TS parity).
        vec![JsonPatchOperation {
            op: JsonPatchOp::Add,
            path: "/a".to_string(),
            value: Some(json!({"nested": [1e20]})),
        }],
    ] {
        let malformed = MalformedHistoryPort {
            list: None,
            diff: Some(HistoryRevisionDiff {
                from_revision: 2,
                to_revision: 5,
                operations,
            }),
        };
        let service = Arc::new(HistoryPortService::new(Arc::new(malformed), admission()));
        let served = service
            .invoke(
                "peer-a",
                HISTORY_OP_DIFF,
                json!({
                    "entity_kind": "knowledge_entry",
                    "entity_id": "ke_1",
                    "from_revision": 2,
                    "to_revision": 5,
                }),
            )
            .await;
        assert!(is_transport(served));
    }
}

#[tokio::test]
async fn wire_list_and_diff_round_trip_and_capability_gate() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service: Arc<dyn RemoteHistoryService> = history_service(Arc::clone(&port), None);
    let host = dial_host(
        Some(Arc::clone(&service)),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);

    let page = expect_ok(
        HistoryPort::list_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            3,
            None,
        )
        .await,
    );
    assert_eq!(
        page.revisions
            .iter()
            .map(|entry| entry.revision)
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    let cursor = page.next_cursor.expect("the first page carries a cursor");
    let second = expect_ok(
        HistoryPort::list_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            3,
            Some(&cursor),
        )
        .await,
    );
    assert_eq!(
        second
            .revisions
            .iter()
            .map(|entry| entry.revision)
            .collect::<Vec<_>>(),
        vec![4, 5]
    );

    let diff = expect_ok(
        HistoryPort::diff_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            2,
            5,
        )
        .await,
    );
    assert_eq!(
        serde_json::to_value(&diff.operations).expect("operations serialize"),
        json!([{"op": "replace", "path": "/revision", "value": 5}])
    );
    host.close();

    // Unnegotiated `spoke-history`: the capability gate answers before the
    // port, mapped client-side to CAPABILITY_PORT_MISSING.
    let denied = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &["spoke-baseline"],
        None,
        None,
        &[],
    )
    .await;
    match HistoryPort::list_history_revisions(
        denied.client.as_ref(),
        &principal,
        &scope,
        "knowledge_entry",
        "ke_1",
        2,
        None,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::CapabilityPortMissing);
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("wire_code"))
                    .and_then(Value::as_str),
                Some("capability_missing")
            );
        }
        SpokeResult::Ok(value) => panic!("an unnegotiated read must refuse, served {value:?}"),
    }
    denied.close();
}

#[tokio::test]
async fn list_and_diff_serve_budget_is_a_plain_read_timeout() {
    /// A read provider slower than the responder's serve budget.
    struct SlowReadPort {
        inner: Arc<ScriptedHistoryPort>,
    }
    #[async_trait]
    impl HistoryPort for SlowReadPort {
        async fn get_history_snapshot(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            revision: u64,
        ) -> SpokeResult<RevisionSnapshot> {
            self.inner
                .get_history_snapshot(principal, scope, kind, id, revision)
                .await
        }
        async fn prune_history(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            keep: u64,
        ) -> SpokeResult<HistoryPruneResult> {
            self.inner
                .prune_history(principal, scope, kind, id, keep)
                .await
        }
        async fn list_history_revisions(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            limit: u64,
            cursor: Option<&str>,
        ) -> SpokeResult<HistoryRevisionList> {
            tokio::time::sleep(Duration::from_millis(200)).await;
            self.inner
                .list_history_revisions(principal, scope, kind, id, limit, cursor)
                .await
        }
        async fn diff_history_revisions(
            &self,
            principal: &Principal,
            scope: &Scope,
            kind: &str,
            id: &str,
            from_revision: u64,
            to_revision: u64,
        ) -> SpokeResult<HistoryRevisionDiff> {
            tokio::time::sleep(Duration::from_millis(200)).await;
            self.inner
                .diff_history_revisions(principal, scope, kind, id, from_revision, to_revision)
                .await
        }
    }

    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let slow: Arc<dyn HistoryPort + Send + Sync> = Arc::new(SlowReadPort {
        inner: Arc::clone(&port),
    });
    let service: Arc<dyn RemoteHistoryService> =
        Arc::new(HistoryPortService::new(slow, admission()));
    // Responder serve budget 60ms < the 200ms port call.
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        Some(60),
        Some(5000),
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);
    fn assert_read_timeout<T>(result: SpokeResult<T>) {
        match result {
            SpokeResult::Reject(reject) => {
                // A read cannot have committed: plain internal timeout, never
                // the mutating OUTCOME_UNCERTAIN path.
                assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
                assert_eq!(
                    reject
                        .details
                        .as_ref()
                        .and_then(|details| details.get("kind"))
                        .and_then(Value::as_str),
                    Some("timeout")
                );
            }
            SpokeResult::Ok(_) => panic!("an expired read budget must refuse"),
        }
    }
    assert_read_timeout(
        HistoryPort::list_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            2,
            None,
        )
        .await,
    );
    assert_read_timeout(
        HistoryPort::diff_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            1,
            2,
        )
        .await,
    );
    host.close();
}

// ── Task 4 review regressions ────────────────────────────────────────────

/// A present malformed `cursor` and a positional sequence payload refuse at
/// the service boundary without invoking the provider (TS parity).
#[tokio::test]
async fn malformed_list_boundaries_never_reach_the_provider() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    let base = json!({"entity_kind": "knowledge_entry", "entity_id": "ke_1"});

    for cursor in [Value::Null, json!(7), json!("")] {
        let mut request = base.clone();
        request["cursor"] = cursor.clone();
        match service.invoke("peer-a", HISTORY_OP_LIST, request).await {
            SpokeResult::Reject(reject) => {
                assert!(invalid_input_op(&reject, HISTORY_OP_LIST), "cursor {cursor}: {reject:?}")
            }
            SpokeResult::Ok(value) => panic!("cursor {cursor} must refuse, served {value}"),
        }
    }
    // Serde's positional sequence input is not a JSON object payload; TS
    // rejects it, so the service must too.
    for (op, payload) in [
        (
            HISTORY_OP_LIST,
            // Every generated slot is a legal value; only the non-object
            // payload shape can refuse.
            json!([null, "ke_1", "knowledge_entry", {}, 2, null]),
        ),
        (
            HISTORY_OP_DIFF,
            json!(["ke_1", "knowledge_entry", {}, 2, null, 5]),
        ),
    ] {
        match service.invoke("peer-a", op, payload.clone()).await {
            SpokeResult::Reject(reject) => {
                assert!(invalid_input_op(&reject, op), "{payload}: {reject:?}")
            }
            SpokeResult::Ok(value) => panic!("{payload} must refuse, served {value}"),
        }
    }
    assert_eq!(port.calls(), 0, "no malformed request reaches the provider");
}

/// A present request scope outside the admission answers the read rule
/// (`NOT_FOUND`) for both reads before any port call.
#[tokio::test]
async fn list_and_diff_scope_mismatch_is_not_found_without_a_port_call() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    let other_scope = json!({"scope_id": "spc_other", "extensions": {}});
    for (op, request) in [
        (
            HISTORY_OP_LIST,
            json!({
                "entity_kind": "knowledge_entry",
                "entity_id": "ke_1",
                "limit": 2,
                "scope": other_scope,
            }),
        ),
        (
            HISTORY_OP_DIFF,
            json!({
                "entity_kind": "knowledge_entry",
                "entity_id": "ke_1",
                "from_revision": 2,
                "to_revision": 5,
                "scope": other_scope,
            }),
        ),
    ] {
        match service.invoke("peer-a", op, request).await {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::NotFound, "{op}: {reject:?}")
            }
            SpokeResult::Ok(value) => panic!("{op} scope mismatch must refuse, served {value}"),
        }
    }
    assert_eq!(port.calls(), 0);
}

/// A cursor issued against `limit = 2` replayed with the limit omitted binds
/// the default limit instead, so it refuses before the port.
#[tokio::test]
async fn cursor_issued_at_limit_two_refuses_when_the_limit_is_omitted() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    let binding = HistoryCursorBinding {
        scope: scope(ADMITTED_SCOPE),
        entity_kind: "knowledge_entry".to_string(),
        entity_id: "ke_1".to_string(),
        limit: 2,
    };
    let cursor = match encode_history_cursor(&binding, 3) {
        SpokeResult::Ok(cursor) => cursor,
        SpokeResult::Reject(reject) => panic!("cursor encodes: {reject:?}"),
    };
    match service
        .invoke(
            "peer-a",
            HISTORY_OP_LIST,
            json!({"entity_kind": "knowledge_entry", "entity_id": "ke_1", "cursor": cursor}),
        )
        .await
    {
        SpokeResult::Reject(reject) => {
            assert!(invalid_input_op(&reject, HISTORY_OP_LIST), "{reject:?}")
        }
        SpokeResult::Ok(value) => panic!("a misbound cursor must refuse, served {value}"),
    }
    assert_eq!(port.calls(), 0);
}

/// Diff endpoints outside the shared revision domain refuse before the port.
#[tokio::test]
async fn diff_out_of_domain_endpoints_are_invalid_input() {
    let port = ScriptedHistoryPort::load(&[seeded_entity("ke_1")]);
    let service = history_service(Arc::clone(&port), None);
    for (from, to) in [
        (json!(9_007_199_254_740_994_u64), json!(9_007_199_254_740_994_u64)),
        (json!(1.5), json!(2)),
        (json!(-1), json!(2)),
        (json!("2"), json!(5)),
    ] {
        let request = json!({
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_1",
            "from_revision": from,
            "to_revision": to,
        });
        match service.invoke("peer-a", HISTORY_OP_DIFF, request).await {
            SpokeResult::Reject(reject) => {
                assert!(invalid_input_op(&reject, HISTORY_OP_DIFF), "{reject:?}")
            }
            SpokeResult::Ok(value) => panic!("endpoints {from}..{to} must refuse, served {value}"),
        }
    }
    assert_eq!(port.calls(), 0);
}

/// A provider `HISTORY_TRUNCATED` floor at the legal `2^53` endpoint crosses
/// the signed envelope and arrives at the adapter with code and floor intact.
#[tokio::test]
async fn wire_truncated_refusal_carries_the_exact_floor_endpoint() {
    struct TruncatingFace;
    #[async_trait]
    impl RemoteHistoryService for TruncatingFace {
        async fn invoke(&self, _peer: &str, _op: &str, _payload: Value) -> SpokeResult<Value> {
            spoke_reject(
                SpokeRejectCode::HistoryTruncated,
                "requested revision is below the retained floor",
                Some(serde_json::Map::from_iter([(
                    "floor_revision".into(),
                    json!(9_007_199_254_740_992_u64),
                )])),
            )
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(TruncatingFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);
    fn refusal<T>(result: SpokeResult<T>) -> Option<SpokeReject> {
        match result {
            SpokeResult::Reject(reject) => Some(reject),
            SpokeResult::Ok(_) => None,
        }
    }
    let refusals = [
        refusal(
            HistoryPort::list_history_revisions(
                host.client.as_ref(),
                &principal,
                &scope,
                "knowledge_entry",
                "ke_1",
                2,
                None,
            )
            .await,
        ),
        refusal(
            HistoryPort::diff_history_revisions(
                host.client.as_ref(),
                &principal,
                &scope,
                "knowledge_entry",
                "ke_1",
                2,
                5,
            )
            .await,
        ),
    ];
    for reject in refusals {
        let reject = reject.expect("a truncated provider must refuse");
        assert_eq!(reject.code, SpokeRejectCode::HistoryTruncated, "{reject:?}");
        let floor = reject
            .details
            .as_ref()
            .and_then(|details| details.get("floor_revision"))
            .and_then(Value::as_f64);
        assert_eq!(
            floor,
            Some(9_007_199_254_740_992.0),
            "the 2^53 floor crosses the envelope exactly"
        );
    }
    host.close();
}

/// The adapter decodes legal integral-float revision spellings that the
/// shared validator already accepted, including the `2^53` endpoint.
#[tokio::test]
async fn wire_adapter_accepts_integral_float_revision_spellings() {
    struct FloatRevisionFace;
    #[async_trait]
    impl RemoteHistoryService for FloatRevisionFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            match op {
                HISTORY_OP_LIST => spoke_ok(json!({
                    "revisions": [
                        {"revision": 2.0},
                        {"revision": 9_007_199_254_740_992.0_f64},
                    ],
                    "floor_revision": 2.0,
                })),
                HISTORY_OP_DIFF => spoke_ok(json!({
                    "from_revision": 2.0,
                    "to_revision": 5.0,
                    "operations": [],
                })),
                other => panic!("unexpected op {other}"),
            }
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(FloatRevisionFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);

    let page = expect_ok(
        HistoryPort::list_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            2,
            None,
        )
        .await,
    );
    assert_eq!(page.floor_revision, 2);
    assert_eq!(
        page.revisions
            .iter()
            .map(|entry| entry.revision)
            .collect::<Vec<_>>(),
        vec![2, 9_007_199_254_740_992]
    );
    let diff = expect_ok(
        HistoryPort::diff_history_revisions(
            host.client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            2,
            5,
        )
        .await,
    );
    assert_eq!((diff.from_revision, diff.to_revision), (2, 5));
    host.close();
}

/// Malformed success from a raw service face must be refused by the adapter
/// itself — the serving face is not in the path.
#[tokio::test]
async fn wire_adapter_refuses_malformed_success_from_a_raw_face() {
    struct MalformedFace;
    #[async_trait]
    impl RemoteHistoryService for MalformedFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            match op {
                HISTORY_OP_LIST => spoke_ok(json!({
                    "revisions": [{"revision": 5}, {"revision": 2}],
                    "floor_revision": 0,
                })),
                HISTORY_OP_DIFF => spoke_ok(json!({
                    "from_revision": 2,
                    "to_revision": 5,
                    "operations": [{"op": "remove", "path": "/a", "value": 1}],
                })),
                other => panic!("unexpected op {other}"),
            }
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(MalformedFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);
    let is_transport = |code: SpokeRejectCode, details: Option<&serde_json::Map<String, Value>>| {
        code == SpokeRejectCode::InternalError
            && details
                .and_then(|details| details.get("kind"))
                .and_then(Value::as_str)
                == Some("transport")
    };
    match HistoryPort::list_history_revisions(
        host.client.as_ref(),
        &principal,
        &scope,
        "knowledge_entry",
        "ke_1",
        2,
        None,
    )
    .await
    {
        SpokeResult::Reject(reject) => assert!(
            is_transport(reject.code, reject.details.as_ref()),
            "list: {reject:?}"
        ),
        SpokeResult::Ok(value) => panic!("descending page must refuse, served {value:?}"),
    }
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal,
        &scope,
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await
    {
        SpokeResult::Reject(reject) => assert!(
            is_transport(reject.code, reject.details.as_ref()),
            "diff: {reject:?}"
        ),
        SpokeResult::Ok(value) => panic!("remove-with-value must refuse, served {value:?}"),
    }
    host.close();
}

/// An integral float above `2^53 - 1` inside a nested patch value is a
/// provider defect the adapter itself refuses (TS `isValidPatchValue`).
#[tokio::test]
async fn wire_adapter_refuses_out_of_domain_patch_numbers() {
    struct DomainFace;
    #[async_trait]
    impl RemoteHistoryService for DomainFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            spoke_ok(json!({
                "from_revision": 2,
                "to_revision": 5,
                "operations": [{"op": "add", "path": "/a", "value": {"nested": [1e20]}}],
            }))
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(DomainFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("transport")
            );
        }
        SpokeResult::Ok(value) => panic!("1e20 in a patch must refuse, served {value:?}"),
    }
    host.close();
}

/// Provider patch values are capped at 128 containers at the serving
/// boundary: the cap is served, the next level is a transport refusal, and a
/// rejected deep value is dropped iteratively.
#[tokio::test]
async fn deep_patch_values_are_capped_before_the_signing_walk() {
    fn nested_value(depth: usize) -> Value {
        let mut nested = Value::from(0);
        for _ in 0..depth {
            nested = Value::Array(vec![nested]);
        }
        nested
    }

    struct DeepDiffPort {
        op: JsonPatchOp,
        value: Mutex<Option<Value>>,
    }
    #[async_trait]
    impl HistoryPort for DeepDiffPort {
        async fn get_history_snapshot(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _revision: u64,
        ) -> SpokeResult<RevisionSnapshot> {
            unreachable!("diff-only fixture")
        }
        async fn prune_history(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _keep: u64,
        ) -> SpokeResult<HistoryPruneResult> {
            unreachable!("diff-only fixture")
        }
        async fn list_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _limit: u64,
            _cursor: Option<&str>,
        ) -> SpokeResult<HistoryRevisionList> {
            unreachable!("diff-only fixture")
        }
        async fn diff_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            from_revision: u64,
            to_revision: u64,
        ) -> SpokeResult<HistoryRevisionDiff> {
            let value = self.value.lock().expect("deep value").take();
            spoke_ok(HistoryRevisionDiff {
                from_revision,
                to_revision,
                operations: vec![JsonPatchOperation {
                    op: self.op,
                    path: "/deep".to_string(),
                    value,
                }],
            })
        }
    }

    let request = json!({
        "entity_kind": "knowledge_entry",
        "entity_id": "ke_1",
        "from_revision": 1,
        "to_revision": 2,
    });

    // At the cap: 128 containers serve.
    let at_cap = Arc::new(DeepDiffPort {
        op: JsonPatchOp::Add,
        value: Mutex::new(Some(nested_value(128))),
    });
    let service = Arc::new(HistoryPortService::new(at_cap, admission()));
    match service.invoke("peer-a", HISTORY_OP_DIFF, request.clone()).await {
        SpokeResult::Ok(value) => {
            assert_eq!(value["operations"][0]["op"], json!("add"));
            assert!(value["operations"][0]["value"].is_array());
        }
        SpokeResult::Reject(reject) => panic!("128-level patch must serve: {reject:?}"),
    }

    // Over the cap, even a well-formed operation refuses as transport.
    let over_cap = Arc::new(DeepDiffPort {
        op: JsonPatchOp::Add,
        value: Mutex::new(Some(nested_value(129))),
    });
    let service = Arc::new(HistoryPortService::new(over_cap, admission()));
    match service.invoke("peer-a", HISTORY_OP_DIFF, request.clone()).await {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("transport")
            );
        }
        SpokeResult::Ok(value) => panic!("129-level patch must refuse, served {value:?}"),
    }

    // A malformed operation carrying a deep value must be dropped
    // iteratively after the transport refusal, never by recursive Drop.
    let rejected = Arc::new(DeepDiffPort {
        op: JsonPatchOp::Remove,
        value: Mutex::new(Some(nested_value(20_000))),
    });
    let service = Arc::new(HistoryPortService::new(rejected, admission()));
    match service.invoke("peer-a", HISTORY_OP_DIFF, request).await {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("transport")
            );
        }
        SpokeResult::Ok(_) => panic!("remove-with-value must refuse"),
    }
}

/// The signed responder path accepts a patch at the transport depth cap and
/// the client adapter refuses the next level as a transport error.
#[tokio::test]
async fn wire_patch_depth_cap_is_enforced_across_the_signed_boundary() {
    fn nested_value(depth: usize) -> Value {
        let mut nested = Value::from(0);
        for _ in 0..depth {
            nested = Value::Array(vec![nested]);
        }
        nested
    }

    struct DepthFace {
        depth: usize,
    }

    #[async_trait]
    impl RemoteHistoryService for DepthFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            spoke_ok(json!({
                "from_revision": 2,
                "to_revision": 5,
                "operations": [{"op": "add", "path": "/deep", "value": nested_value(self.depth)}],
            }))
        }
    }

    for (depth, accepted) in [(128usize, true), (129usize, false)] {
        let service: Arc<dyn RemoteHistoryService> = Arc::new(DepthFace { depth });
        let host = dial_host(
            Some(service),
            &HOST_CAPABILITIES,
            &CLIENT_CAPABILITIES,
            None,
            None,
            &[],
        )
        .await;
        let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let result = HistoryPort::diff_history_revisions(
            host.client.as_ref(),
            &principal(&client_peer),
            &scope(ADMITTED_SCOPE),
            "knowledge_entry",
            "ke_1",
            2,
            5,
        )
        .await;
        match (accepted, result) {
            (true, SpokeResult::Ok(_)) => {}
            (false, SpokeResult::Reject(reject)) => {
                assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
                assert_eq!(
                    reject
                        .details
                        .as_ref()
                        .and_then(|details| details.get("kind"))
                        .and_then(Value::as_str),
                    Some("transport")
                );
            }
            (_, other) => panic!("patch depth {depth}: unexpected {other:?}"),
        }
        host.close();
    }
}

/// A raw `RemoteHistoryService` face can bypass `HistoryPortService`; the
/// responder must still refuse an over-cap diff before the recursive signer
/// sees it, dropping the rejected 20 000-level tree iteratively.
#[tokio::test]
async fn wire_responder_refuses_a_raw_over_cap_diff_without_recursing() {
    struct DeepFace;

    #[async_trait]
    impl RemoteHistoryService for DeepFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            let mut nested = Value::from(0);
            for _ in 0..20_000 {
                nested = Value::Array(vec![nested]);
            }
            // Build the payload by hand: `json!` would serialize the deep
            // value through `to_value`, which recurses.
            let mut operation = serde_json::Map::new();
            operation.insert("op".into(), Value::from("add"));
            operation.insert("path".into(), Value::from("/deep"));
            operation.insert("value".into(), nested);
            let mut payload = serde_json::Map::new();
            payload.insert("from_revision".into(), Value::from(2u64));
            payload.insert("to_revision".into(), Value::from(5u64));
            payload.insert("operations".into(), Value::Array(vec![Value::Object(operation)]));
            spoke_ok(Value::Object(payload))
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(DeepFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("transport"),
                "the responder answers a signed transport refusal"
            );
        }
        SpokeResult::Ok(value) => panic!("over-cap raw diff must refuse, served {value:?}"),
    }
    host.close();
}

/// The responder bounds the ENTIRE raw history success, not only patch
/// values: a deep non-patch member, an absent `operations`, or a non-array
/// `operations` is refused before signing.
#[tokio::test]
async fn wire_responder_refuses_raw_history_success_over_the_overall_depth_cap() {
    fn nested_arrays(depth: usize) -> Value {
        let mut nested = Value::from(0);
        for _ in 0..depth {
            nested = Value::Array(vec![nested]);
        }
        nested
    }

    struct DeepShapeFace {
        shape: usize,
    }

    #[async_trait]
    impl RemoteHistoryService for DeepShapeFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            let deep = nested_arrays(257);
            let mut payload = serde_json::Map::new();
            payload.insert("from_revision".into(), Value::from(2u64));
            payload.insert("to_revision".into(), Value::from(5u64));
            match self.shape {
                0 => {
                    // Deep member beside a well-formed operation value.
                    let mut operation = serde_json::Map::new();
                    operation.insert("op".into(), Value::from("add"));
                    operation.insert("path".into(), Value::from("/a"));
                    operation.insert("value".into(), Value::from(1u64));
                    operation.insert("extra".into(), deep);
                    payload.insert(
                        "operations".into(),
                        Value::Array(vec![Value::Object(operation)]),
                    );
                }
                1 => {
                    // No `operations` member at all.
                    payload.insert("padding".into(), deep);
                }
                _ => {
                    // `operations` is not an array.
                    payload.insert("operations".into(), deep);
                }
            }
            spoke_ok(Value::Object(payload))
        }
    }

    for shape in 0..3 {
        let service: Arc<dyn RemoteHistoryService> = Arc::new(DeepShapeFace { shape });
        let host = dial_host(
            Some(service),
            &HOST_CAPABILITIES,
            &CLIENT_CAPABILITIES,
            None,
            None,
            &[],
        )
        .await;
        let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
        let result = HistoryPort::diff_history_revisions(
            host.client.as_ref(),
            &principal(&client_peer),
            &scope(ADMITTED_SCOPE),
            "knowledge_entry",
            "ke_1",
            2,
            5,
        )
        .await;
        host.close();
        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(
                    reject.code,
                    SpokeRejectCode::InternalError,
                    "shape {shape}: {reject:?}"
                );
                assert_eq!(
                    reject
                        .details
                        .as_ref()
                        .and_then(|details| details.get("kind"))
                        .and_then(Value::as_str),
                    Some("transport"),
                    "shape {shape}: the responder answers a signed transport refusal"
                );
            }
            SpokeResult::Ok(value) => {
                panic!("shape {shape}: over-depth raw history success must refuse, served {value:?}")
            }
        }
    }
}

/// A late over-cap raw result is bounded and disposed of inside the detached
/// provider task: the serve timeout drops the receiver, so the task's failed
/// send must own only the shallow transport rejection.
#[tokio::test]
async fn late_over_cap_raw_history_result_is_disposed_before_the_oneshot_send() {
    struct LateDeepFace;

    #[async_trait]
    impl RemoteHistoryService for LateDeepFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            tokio::time::sleep(Duration::from_millis(200)).await;
            let mut nested = Value::from(0);
            for _ in 0..20_000 {
                nested = Value::Array(vec![nested]);
            }
            // Build by hand: `json!` would serialize the deep value.
            let mut payload = serde_json::Map::new();
            payload.insert("from_revision".into(), Value::from(2u64));
            payload.insert("to_revision".into(), Value::from(5u64));
            payload.insert("padding".into(), nested);
            spoke_ok(Value::Object(payload))
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(LateDeepFace);
    // Responder budget 60ms < the 200ms provider sleep: the receiver is
    // dropped on timeout and the detached task settles afterwards.
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        Some(60),
        Some(5000),
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("timeout")
            );
        }
        SpokeResult::Ok(value) => panic!("an expired read budget must refuse, served {value:?}"),
    }
    // Let the detached task settle and attempt its send into the dropped
    // receiver: an unchecked deep result would be dropped recursively here.
    tokio::time::sleep(Duration::from_millis(400)).await;
    host.close();
}

/// A 20 000-level reject `details` map for the depth regressions. Built by
/// hand because `json!` would serialize the deep value recursively.
fn deep_reject_details() -> serde_json::Map<String, Value> {
    let mut nested = Value::from(0);
    for _ in 0..20_000 {
        nested = Value::Array(vec![nested]);
    }
    let mut details = serde_json::Map::new();
    details.insert("deep".into(), nested);
    details
}

/// An ordinary raw reject carrying over-deep diagnostics is replaced with the
/// shallow transport refusal before it crosses the oneshot.
#[tokio::test]
async fn raw_history_reject_over_deep_details_is_bound_and_disposed() {
    struct DeepRejectFace;

    #[async_trait]
    impl RemoteHistoryService for DeepRejectFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            spoke_reject(
                SpokeRejectCode::HistoryNotRetained,
                "retention gap",
                Some(deep_reject_details()),
            )
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(DeepRejectFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("transport")
            );
        }
        SpokeResult::Ok(value) => panic!("over-deep reject details must refuse, served {value:?}"),
    }
    host.close();
}

/// In-bound reject details pass through unchanged (no over-broad rewrite).
#[tokio::test]
async fn raw_history_reject_normal_details_pass_through() {
    struct NormalRejectFace;

    #[async_trait]
    impl RemoteHistoryService for NormalRejectFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            spoke_reject(
                SpokeRejectCode::HistoryNotRetained,
                "retention gap",
                Some(serde_json::Map::from_iter([(
                    "retention_reason".into(),
                    Value::from("gap"),
                )])),
            )
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(NormalRejectFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::HistoryNotRetained, "{reject:?}");
            assert_eq!(
                reject.details,
                Some(serde_json::Map::from_iter([(
                    "retention_reason".into(),
                    Value::from("gap")
                )]))
            );
        }
        SpokeResult::Ok(value) => panic!("the reject must pass through, served {value:?}"),
    }
    host.close();
}

/// A late over-deep reject settles after the serve timeout; the detached task
/// must dispose of its details before the failed oneshot send.
#[tokio::test]
async fn late_over_deep_reject_details_are_disposed_after_a_timeout() {
    struct LateDeepRejectFace {
        calls: Arc<AtomicUsize>,
        started: Arc<tokio::sync::Notify>,
        settled: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl RemoteHistoryService for LateDeepRejectFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            self.started.notify_one();
            tokio::time::sleep(Duration::from_millis(200)).await;
            let details = deep_reject_details();
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.settled.notify_one();
            spoke_reject(
                SpokeRejectCode::HistoryNotRetained,
                "retention gap",
                Some(details),
            )
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let settled = Arc::new(tokio::sync::Notify::new());
    let service: Arc<dyn RemoteHistoryService> = Arc::new(LateDeepRejectFace {
        calls: Arc::clone(&calls),
        started: Arc::clone(&started),
        settled: Arc::clone(&settled),
    });
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        Some(60),
        Some(5000),
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("timeout")
            );
        }
        SpokeResult::Ok(value) => panic!("an expired read budget must refuse, served {value:?}"),
    }
    tokio::time::timeout(Duration::from_secs(5), settled.notified())
        .await
        .expect("the provider ran and settled");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // Let the settled result cross the failed send: unchecked deep details
    // would be dropped recursively here.
    tokio::time::sleep(Duration::from_millis(100)).await;
    host.close();
}

/// The same disposal covers a closed receiver with late over-deep reject
/// details; the settle signal proves the provider ran before the assertions.
#[tokio::test]
async fn closed_receiver_disposes_the_late_over_deep_reject() {
    struct LateDeepRejectFace {
        calls: Arc<AtomicUsize>,
        started: Arc<tokio::sync::Notify>,
        settled: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl RemoteHistoryService for LateDeepRejectFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            self.started.notify_one();
            tokio::time::sleep(Duration::from_millis(200)).await;
            let details = deep_reject_details();
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.settled.notify_one();
            spoke_reject(
                SpokeRejectCode::HistoryNotRetained,
                "retention gap",
                Some(details),
            )
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let settled = Arc::new(tokio::sync::Notify::new());
    let service: Arc<dyn RemoteHistoryService> = Arc::new(LateDeepRejectFace {
        calls: Arc::clone(&calls),
        started: Arc::clone(&started),
        settled: Arc::clone(&settled),
    });
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        Some(5000),
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);
    let client = Arc::clone(&host.client);
    let caller = tokio::spawn(async move {
        HistoryPort::diff_history_revisions(
            client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            2,
            5,
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .expect("the provider started before shutdown");
    host.responder.close();
    let _ = caller.await;
    tokio::time::timeout(Duration::from_secs(5), settled.notified())
        .await
        .expect("the provider ran and settled");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    host.client.close();
}

/// The same detached-task normalization covers a closed receiver: shutdown
/// drops the pending dispatch (and its oneshot receiver) while the provider is
/// still running; the late over-cap result is disposed of inside the task.
/// The settle signal and call counter prove the provider really ran.
#[tokio::test]
async fn closed_receiver_disposes_the_late_over_cap_result() {
    struct LateDeepFace {
        calls: Arc<AtomicUsize>,
        started: Arc<tokio::sync::Notify>,
        settled: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl RemoteHistoryService for LateDeepFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            self.started.notify_one();
            tokio::time::sleep(Duration::from_millis(200)).await;
            let mut nested = Value::from(0);
            for _ in 0..20_000 {
                nested = Value::Array(vec![nested]);
            }
            let mut payload = serde_json::Map::new();
            payload.insert("from_revision".into(), Value::from(2u64));
            payload.insert("to_revision".into(), Value::from(5u64));
            payload.insert("padding".into(), nested);
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.settled.notify_one();
            spoke_ok(Value::Object(payload))
        }
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let settled = Arc::new(tokio::sync::Notify::new());
    let service: Arc<dyn RemoteHistoryService> = Arc::new(LateDeepFace {
        calls: Arc::clone(&calls),
        started: Arc::clone(&started),
        settled: Arc::clone(&settled),
    });
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        Some(5000),
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let principal = principal(&client_peer);
    let scope = scope(ADMITTED_SCOPE);
    let client = Arc::clone(&host.client);
    let caller = tokio::spawn(async move {
        HistoryPort::diff_history_revisions(
            client.as_ref(),
            &principal,
            &scope,
            "knowledge_entry",
            "ke_1",
            2,
            5,
        )
        .await
    });
    // Close while the provider is still sleeping, then let it settle: its
    // send must fail owning only the shallow transport rejection. The
    // started/settled signals make a scheduler delay a failure rather than a
    // vacuous pass.
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .expect("the provider started before shutdown");
    host.responder.close();
    let _ = caller.await;
    tokio::time::timeout(Duration::from_secs(5), settled.notified())
        .await
        .expect("the provider ran and settled");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    host.client.close();
}

/// An integral-float spelling of the `2^53` target is the same D17 endpoint:
/// the responder signs it and the client verifies and decodes it.
#[tokio::test]
async fn wire_diff_float_spelled_revision_endpoint_signs_and_verifies() {
    const ENDPOINT: u64 = 9_007_199_254_740_992;
    const ENDPOINT_FLOAT: f64 = 9_007_199_254_740_992.0;

    struct FloatEndpointFace;

    #[async_trait]
    impl RemoteHistoryService for FloatEndpointFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            spoke_ok(json!({
                "from_revision": ENDPOINT - 1,
                "to_revision": ENDPOINT_FLOAT,
                "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT_FLOAT}],
            }))
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(FloatEndpointFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let diff = expect_ok(
        HistoryPort::diff_history_revisions(
            host.client.as_ref(),
            &principal(&client_peer),
            &scope(ADMITTED_SCOPE),
            "knowledge_entry",
            "ke_1",
            ENDPOINT - 1,
            ENDPOINT,
        )
        .await,
    );
    assert_eq!(diff.from_revision, ENDPOINT - 1);
    assert_eq!(diff.to_revision, ENDPOINT);
    assert_eq!(
        diff.operations[0].value.as_ref().and_then(Value::as_f64),
        Some(ENDPOINT_FLOAT)
    );
    host.close();
}

/// An exact integer token above the endpoint stays out of the D17 exception:
/// the responder cannot sign it, so the invoke is refused, never served.
#[tokio::test]
async fn wire_diff_above_endpoint_patch_token_is_refused() {
    const ENDPOINT: u64 = 9_007_199_254_740_992;

    struct AboveEndpointFace;

    #[async_trait]
    impl RemoteHistoryService for AboveEndpointFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_DIFF);
            spoke_ok(json!({
                "from_revision": ENDPOINT - 1,
                "to_revision": ENDPOINT,
                "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT + 1}],
            }))
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(AboveEndpointFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    match HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        ENDPOINT - 1,
        ENDPOINT,
    )
    .await
    {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
        }
        SpokeResult::Ok(value) => panic!("above-endpoint token must refuse, served {value:?}"),
    }
    host.close();
}

/// The serving gate refuses a continuation that repeats its input position.
#[tokio::test]
async fn serving_gate_refuses_a_page_that_does_not_advance() {
    struct RepeatingPort {
        cursor: String,
        calls: AtomicUsize,
    }

    #[async_trait]
    impl HistoryPort for RepeatingPort {
        async fn get_history_snapshot(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _revision: u64,
        ) -> SpokeResult<RevisionSnapshot> {
            unreachable!("list-only fixture")
        }
        async fn prune_history(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _keep: u64,
        ) -> SpokeResult<HistoryPruneResult> {
            unreachable!("list-only fixture")
        }
        async fn list_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _limit: u64,
            _cursor: Option<&str>,
        ) -> SpokeResult<HistoryRevisionList> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            spoke_ok(HistoryRevisionList {
                revisions: vec![spoke_operations::HistoryRevisionEntry {
                    revision: 2,
                    created_at: None,
                }],
                floor_revision: 0,
                next_cursor: Some(self.cursor.clone()),
            })
        }
        async fn diff_history_revisions(
            &self,
            _principal: &Principal,
            _scope: &Scope,
            _entity_kind: &str,
            _entity_id: &str,
            _from_revision: u64,
            _to_revision: u64,
        ) -> SpokeResult<HistoryRevisionDiff> {
            unreachable!("list-only fixture")
        }
    }

    let binding = HistoryCursorBinding {
        scope: scope(ADMITTED_SCOPE),
        entity_kind: "knowledge_entry".to_string(),
        entity_id: "ke_1".to_string(),
        limit: 2,
    };
    let SpokeResult::Ok(cursor) = encode_history_cursor(&binding, 2) else {
        panic!("cursor encodes")
    };
    let port = Arc::new(RepeatingPort {
        cursor: cursor.clone(),
        calls: AtomicUsize::new(0),
    });
    let service = Arc::new(HistoryPortService::new(port.clone(), admission()));
    let result = service
        .invoke(
            "peer-a",
            HISTORY_OP_LIST,
            json!({
                "entity_kind": "knowledge_entry",
                "entity_id": "ke_1",
                "limit": 2,
                "cursor": cursor,
            }),
        )
        .await;
    match result {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
            assert_eq!(
                reject
                    .details
                    .as_ref()
                    .and_then(|details| details.get("kind"))
                    .and_then(Value::as_str),
                Some("transport")
            );
        }
        SpokeResult::Ok(value) => panic!("repeated page must refuse, served {value:?}"),
    }
    assert_eq!(port.calls.load(Ordering::SeqCst), 1);
}

/// A faulty peer that repeats a page must not slip past the client because
/// the caller's cursor was silently dropped: a cursor bound to another
/// selector is refused `INVALID_INPUT` before the repeated page is accepted.
#[tokio::test]
async fn wire_adapter_refuses_a_rebound_cursor_instead_of_dropping_the_replay_guard() {
    struct RepeatingFace {
        next_cursor: String,
    }

    #[async_trait]
    impl RemoteHistoryService for RepeatingFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            assert_eq!(op, HISTORY_OP_LIST);
            spoke_ok(json!({
                "revisions": [{"revision": 2}],
                "floor_revision": 0,
                "next_cursor": self.next_cursor,
            }))
        }
    }

    let binding = HistoryCursorBinding {
        scope: scope(ADMITTED_SCOPE),
        entity_kind: "knowledge_entry".to_string(),
        entity_id: "ke_1".to_string(),
        limit: 2,
    };
    let SpokeResult::Ok(next_cursor) = encode_history_cursor(&binding, 2) else {
        panic!("cursor encodes")
    };
    // The caller's continuation cursor is bound to a different limit; the
    // peer answers with a page that repeats the requested position.
    let rebound_binding = HistoryCursorBinding {
        limit: 3,
        ..binding
    };
    let SpokeResult::Ok(rebound) = encode_history_cursor(&rebound_binding, 2) else {
        panic!("cursor encodes")
    };
    let service: Arc<dyn RemoteHistoryService> = Arc::new(RepeatingFace { next_cursor });
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let result = HistoryPort::list_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        Some(&rebound),
    )
    .await;
    host.close();
    match result {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InvalidInput, "{reject:?}");
        }
        SpokeResult::Ok(value) => panic!("rebound cursor must refuse, served {value:?}"),
    }
}

/// A rebound caller cursor is the caller's own `INVALID_INPUT`: the adapter
/// decodes it before the peer is consulted, so a peer failure or timeout can
/// never mask the local refusal.
#[tokio::test]
async fn wire_adapter_refuses_a_rebound_cursor_without_consulting_the_peer() {
    struct FailingFace {
        calls: AtomicUsize,
    }

    #[async_trait]
    impl RemoteHistoryService for FailingFace {
        async fn invoke(&self, _peer: &str, _op: &str, _payload: Value) -> SpokeResult<Value> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            spoke_reject(SpokeRejectCode::InternalError, "peer failed", None)
        }
    }

    let binding = HistoryCursorBinding {
        scope: scope(ADMITTED_SCOPE),
        entity_kind: "knowledge_entry".to_string(),
        entity_id: "ke_1".to_string(),
        limit: 2,
    };
    let SpokeResult::Ok(rebound) = encode_history_cursor(
        &HistoryCursorBinding {
            limit: 3,
            ..binding
        },
        2,
    ) else {
        panic!("cursor encodes")
    };
    let face = Arc::new(FailingFace {
        calls: AtomicUsize::new(0),
    });
    let service: Arc<dyn RemoteHistoryService> = face.clone();
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let result = HistoryPort::list_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        Some(&rebound),
    )
    .await;
    host.close();
    match result {
        SpokeResult::Reject(reject) => {
            assert_eq!(reject.code, SpokeRejectCode::InvalidInput, "{reject:?}");
        }
        SpokeResult::Ok(value) => panic!("rebound cursor must refuse, served {value:?}"),
    }
    assert_eq!(
        face.calls.load(Ordering::SeqCst),
        0,
        "the peer must not be consulted for a local cursor refusal"
    );
}

/// The closed success schemas carry no response metadata: `extensions` on a
/// served success is a transport decode error at the adapter.
#[tokio::test]
async fn wire_adapter_refuses_history_response_metadata() {
    struct MetadataFace;

    #[async_trait]
    impl RemoteHistoryService for MetadataFace {
        async fn invoke(&self, _peer: &str, op: &str, _payload: Value) -> SpokeResult<Value> {
            match op {
                HISTORY_OP_LIST => spoke_ok(json!({
                    "revisions": [],
                    "floor_revision": 0,
                    "extensions": {},
                })),
                HISTORY_OP_DIFF => spoke_ok(json!({
                    "from_revision": 2,
                    "to_revision": 5,
                    "operations": [],
                    "extensions": {},
                })),
                other => panic!("unexpected op {other}"),
            }
        }
    }

    let service: Arc<dyn RemoteHistoryService> = Arc::new(MetadataFace);
    let host = dial_host(
        Some(service),
        &HOST_CAPABILITIES,
        &CLIENT_CAPABILITIES,
        None,
        None,
        &[],
    )
    .await;
    let client_peer = derive_peer_id_from_ed25519_pubkey(&pubkey_client());
    let list = HistoryPort::list_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        None,
    )
    .await;
    let diff = HistoryPort::diff_history_revisions(
        host.client.as_ref(),
        &principal(&client_peer),
        &scope(ADMITTED_SCOPE),
        "knowledge_entry",
        "ke_1",
        2,
        5,
    )
    .await;
    fn assert_transport<T: std::fmt::Debug>(result: SpokeResult<T>) {
        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InternalError, "{reject:?}");
                assert_eq!(
                    reject
                        .details
                        .as_ref()
                        .and_then(|details| details.get("kind"))
                        .and_then(Value::as_str),
                    Some("transport")
                );
            }
            SpokeResult::Ok(value) => panic!("response metadata must refuse, served {value:?}"),
        }
    }
    assert_transport(list);
    assert_transport(diff);
    host.close();
}
