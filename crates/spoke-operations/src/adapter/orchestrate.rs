//! Injection orchestration entrypoints — compose pure helpers with port I/O.

use crate::adapter::ports::{
    BaselinePorts, ComputablePorts, ExtractRunInput, ExtractionPort, ExtractionResult, ForkPorts,
    KnowledgeEntryPort, KnowledgeViewPort, RelationPort,
};
use crate::adoption::assert_adoption_anchor_preserved;
use crate::assemble::{
    build_assemble_packet, select_assemble_survivors, validate_assemble_candidate_revisions,
    AssembleCapabilities, BuildAssemblePacketInput, KnowledgeEntryForAssemble,
};
use crate::cognition::CurrentViewPolicy;
use crate::computable::{validate_compute_request, validate_project_request};
use crate::extensions::ExtensionMap;
use crate::knowledge_entry::{
    assert_unique_active_knowledge_entry, is_valid_knowledge_entry_status_transition,
    AssertUniqueActiveKnowledgeEntryInput,
};
use crate::knowledge_view::{
    validate_knowledge_view_layers, validate_knowledge_view_request, KnowledgeViewSectionCatalog,
    ValidatedKnowledgeViewRequest,
};
use crate::occ::assert_revision_match;
use crate::promote::{apply_promote_acceptance, validate_promote_request};
use crate::relate::{validate_relate_request, RelateMode, ValidateRelateRequestContext};
use crate::result::{spoke_ok, spoke_ok_unit, spoke_reject, SpokeRejectCode, SpokeResult};
use crate::scope::{
    assert_supported_cognition_selection, authorize_knowledge_entries_by_scope,
    filter_knowledge_entries_by_scope, filter_timeline_events_by_scope,
};
use crate::upsert::{validate_upsert_knowledge_entry, ValidateUpsertKnowledgeEntryContext};

const TERMINAL_KNOWLEDGE_ENTRY_STATUSES: &[&str] = &["merged", "deleted"];
use serde_json::{json, Map, Value};
use spoke_schemas::{
    AssembleRequest, AssembleResponse, CheckRequest, CheckResponse, ComputeRequest, ComputeResponse,
    ExtractRequest, ExtractResponse, Finding, KnowledgeEntry, KnowledgeViewEntryLayer,
    ProjectRequest, ProjectResponse, PromoteRequest, PromoteResponse, RelateRequest, RelateResponse,
    Relation, Rule, Scope, TimelineEvent, UpsertRequest, UpsertResponse,
};
use std::collections::HashMap;
use std::future::Future;

/// Checker callback input after ports load scoped data and rules.
#[derive(Debug, Clone)]
pub struct CheckRunInput {
    pub request: CheckRequest,
    pub entries: Vec<KnowledgeEntry>,
    pub events: Vec<TimelineEvent>,
    pub rules: Vec<Rule>,
}

fn wire_convert<T, U>(value: &T) -> SpokeResult<U>
where
    T: serde::Serialize,
    U: serde::de::DeserializeOwned,
{
    let wire = match serde_json::to_value(value) {
        Ok(wire) => wire,
        Err(error) => {
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                format!("Failed to serialize wire value: {error}"),
                None,
            );
        }
    };
    match serde_json::from_value(wire) {
        Ok(value) => spoke_ok(value),
        Err(error) => spoke_reject(
            SpokeRejectCode::InvalidInput,
            format!("Failed to deserialize wire value: {error}"),
            None,
        ),
    }
}

fn success_response<R>(body: Value) -> SpokeResult<R>
where
    R: serde::de::DeserializeOwned,
{
    match serde_json::from_value(body) {
        Ok(value) => spoke_ok(value),
        Err(error) => spoke_reject(
            SpokeRejectCode::InvalidInput,
            format!("Failed to build success response: {error}"),
            None,
        ),
    }
}

fn scope_from_check_request(scope: &spoke_schemas::check_request::CheckRequestScope) -> SpokeResult<Scope> {
    wire_convert(scope)
}

fn scope_from_assemble_request(
    scope: &spoke_schemas::assemble_request::AssembleRequestScope,
) -> SpokeResult<Scope> {
    wire_convert(scope)
}

fn data_knowledge_entry_from_upsert(
    entry: &spoke_schemas::upsert_request::KnowledgeEntry,
) -> SpokeResult<KnowledgeEntry> {
    wire_convert(entry)
}

fn data_rule_from_check(rule: &spoke_schemas::check_request::Rule) -> SpokeResult<Rule> {
    wire_convert(rule)
}

fn require_port_method(available: bool, method: &str) -> SpokeResult<()> {
    if available {
        return spoke_ok_unit();
    }

    let mut details = Map::new();
    details.insert("method".into(), Value::String(method.to_owned()));
    spoke_reject(
        SpokeRejectCode::CapabilityPortMissing,
        format!("Optional port method missing: {method}"),
        Some(details),
    )
}

async fn load_stored_knowledge_entry(
    ports: &impl KnowledgeEntryPort,
    entry_id: &str,
) -> SpokeResult<Option<KnowledgeEntry>> {
    match ports.get_knowledge_entry(entry_id).await {
        SpokeResult::Ok(entry) => spoke_ok(Some(entry)),
        SpokeResult::Reject(reject)
            if reject.code == SpokeRejectCode::KnowledgeEntryNotFound =>
        {
            spoke_ok(None)
        }
        SpokeResult::Reject(reject) => SpokeResult::Reject(reject),
    }
}

async fn load_stored_relation(
    ports: &impl RelationPort,
    relation_id: &str,
) -> SpokeResult<Option<Relation>> {
    match ports.get_relation(relation_id).await {
        SpokeResult::Ok(relation) => spoke_ok(Some(relation)),
        SpokeResult::Reject(reject) if reject.code == SpokeRejectCode::RelationNotFound => {
            spoke_ok(None)
        }
        SpokeResult::Reject(reject) => SpokeResult::Reject(reject),
    }
}

fn assert_status_transition_when_applicable(
    candidate: &KnowledgeEntry,
    stored: Option<&KnowledgeEntry>,
) -> SpokeResult<()> {
    let Some(stored) = stored else {
        return spoke_ok_unit();
    };
    if stored.status == candidate.status {
        return spoke_ok_unit();
    }

    if !is_valid_knowledge_entry_status_transition(&stored.status, &candidate.status) {
        let mut details = Map::new();
        details.insert("from".into(), Value::String(stored.status.clone()));
        details.insert("to".into(), Value::String(candidate.status.clone()));
        return spoke_reject(
            SpokeRejectCode::InvalidKnowledgeEntryStatusTransition,
            format!(
                "Disallowed knowledge entry status transition: {} -> {}",
                stored.status, candidate.status
            ),
            Some(details),
        );
    }

    spoke_ok_unit()
}

fn assert_uniqueness_when_applicable(
    candidate: &KnowledgeEntry,
    existing: &[KnowledgeEntry],
) -> SpokeResult<()> {
    assert_unique_active_knowledge_entry(AssertUniqueActiveKnowledgeEntryInput {
        scope_key: "upsert",
        entry_type: &candidate.entry_type,
        canonical_name: candidate.canonical_name.as_str(),
        candidate,
        existing,
    })
}

/// Upsert KnowledgeEntries: load context, validate, optional status/uniqueness, put.
pub async fn orchestrate_upsert(
    ports: &impl BaselinePorts,
    request: UpsertRequest,
) -> SpokeResult<UpsertResponse> {
    let mut persisted: Vec<KnowledgeEntry> = Vec::new();
    let mut batch_peers: Vec<KnowledgeEntry> = Vec::new();

    for candidate_wire in &request.knowledge_entries {
        let candidate = match data_knowledge_entry_from_upsert(candidate_wire) {
            SpokeResult::Ok(entry) => entry,
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        };

        let stored = match load_stored_knowledge_entry(ports, &candidate.entry_id).await {
            SpokeResult::Ok(stored) => stored,
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        };

        let validation = validate_upsert_knowledge_entry(
            &candidate,
            ValidateUpsertKnowledgeEntryContext {
                stored: stored.as_ref(),
                mode: None,
            },
        );
        if let SpokeResult::Reject(reject) = validation {
            return SpokeResult::Reject(reject);
        }

        if let SpokeResult::Reject(reject) =
            assert_status_transition_when_applicable(&candidate, stored.as_ref())
        {
            return SpokeResult::Reject(reject);
        }

        if let SpokeResult::Reject(reject) =
            assert_adoption_anchor_preserved(&candidate, stored.as_ref())
        {
            return SpokeResult::Reject(reject);
        }
        let expected_base_revision = stored
            .as_ref()
            .map(|stored| stored.revision.unwrap_or(0));

        let mut uniqueness_existing = batch_peers.clone();
        if let Some(stored_entry) = stored {
            uniqueness_existing.push(stored_entry);
        }
        if let SpokeResult::Reject(reject) =
            assert_uniqueness_when_applicable(&candidate, &uniqueness_existing)
        {
            return SpokeResult::Reject(reject);
        }

        let put = match ports.put_knowledge_entry(candidate, expected_base_revision).await {
            SpokeResult::Ok(entry) => entry,
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        };

        persisted.push(put.clone());
        batch_peers.push(put);
    }

    success_response(json!({ "knowledge_entries": persisted }))
}

/// Promote a provisional candidate, then persist via KnowledgeEntryPort.
pub async fn orchestrate_promote(
    ports: &impl BaselinePorts,
    request: PromoteRequest,
) -> SpokeResult<PromoteResponse> {
    let stored = match load_stored_knowledge_entry(ports, &request.candidate.entry_id).await {
        SpokeResult::Ok(stored) => stored,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    if let Some(stored) = stored.as_ref() {
        if TERMINAL_KNOWLEDGE_ENTRY_STATUSES.contains(&stored.status.as_str()) {
            let mut details = Map::new();
            details.insert("status".into(), Value::String(stored.status.clone()));
            return spoke_reject(
                SpokeRejectCode::KnowledgeEntryTerminalStatus,
                format!("Stored KnowledgeEntry has terminal status: {}", stored.status),
                Some(details),
            );
        }

        if let SpokeResult::Reject(reject) = assert_revision_match(
            request.candidate.revision.unwrap_or(0),
            stored.revision.unwrap_or(0),
        ) {
            return SpokeResult::Reject(reject);
        }
    }

    if let SpokeResult::Reject(reject) = validate_promote_request(&request) {
        return SpokeResult::Reject(reject);
    }

    let mut accepted = match apply_promote_acceptance(&request) {
        SpokeResult::Ok(entry) => entry,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    // When stored exists, base the persisted revision on stored — do not trust
    // candidate-only bump if it could diverge from the loaded OCC base.
    if let Some(stored) = stored.as_ref() {
        accepted.revision = Some(stored.revision.unwrap_or(0) + 1);
    }

    // The promote write is a normal knowledge write orchestration: an
    // anchored stored entry must keep its `adoption_anchor` byte-identical
    // or refuse `ADOPTION_ANCHOR_IMMUTABLE` with `details.entry_id` before
    // the write (spoke-knowledge-adoption contract §Anchor immutability).
    if let SpokeResult::Reject(reject) =
        assert_adoption_anchor_preserved(&accepted, stored.as_ref())
    {
        return SpokeResult::Reject(reject);
    }
    let expected_base_revision = stored.as_ref().map(|stored| stored.revision.unwrap_or(0));

    let put = match ports.put_knowledge_entry(accepted, expected_base_revision).await {
        SpokeResult::Ok(entry) => entry,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let mut body = json!({ "knowledge_entry": put });
    if let Some(target_entry_id) = &request.target_entry_id {
        body["superseded_id"] = json!(target_entry_id);
    }
    success_response(body)
}

/// Validate and persist a Relation: load stored, validate (create vs update),
/// run OCC-aware put. Mirrors orchestrate_upsert.
pub async fn orchestrate_relate(
    ports: &impl BaselinePorts,
    request: RelateRequest,
) -> SpokeResult<RelateResponse> {
    let relation: Relation = match wire_convert(&request.relation) {
        SpokeResult::Ok(relation) => relation,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let stored = match load_stored_relation(ports, &relation.relation_id).await {
        SpokeResult::Ok(stored) => stored,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let validation = validate_relate_request(
        &relation,
        ValidateRelateRequestContext {
            stored: stored.as_ref(),
            mode: match stored.as_ref() {
                None => Some(RelateMode::Create),
                Some(_) => Some(RelateMode::Update),
            },
        },
    );
    if let SpokeResult::Reject(reject) = validation {
        return SpokeResult::Reject(reject);
    }

    let expected_base_revision = stored.as_ref().map(|stored| stored.revision.unwrap_or(0));

    let put = match ports.put_relation(relation, expected_base_revision).await {
        SpokeResult::Ok(relation) => relation,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    success_response(json!({ "relation": put }))
}

async fn resolve_check_rules(
    ports: &impl BaselinePorts,
    request: &CheckRequest,
) -> SpokeResult<Vec<Rule>> {
    let mut embedded = Vec::with_capacity(request.rules.len());
    for rule in &request.rules {
        match data_rule_from_check(rule) {
            SpokeResult::Ok(rule) => embedded.push(rule),
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        }
    }

    if request.rule_refs.is_empty() {
        return spoke_ok(embedded);
    }

    let resolved = match ports.list_rules(&request.rule_refs).await {
        SpokeResult::Ok(rules) => rules,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    // Start from resolved refs; embedded rules win by rule_id (replace or append).
    let mut merged = resolved;
    for rule in embedded {
        if let Some(index) = merged.iter().position(|item| item.rule_id == rule.rule_id) {
            merged[index] = rule;
        } else {
            merged.push(rule);
        }
    }
    spoke_ok(merged)
}

/// Load scoped data and rules, invoke product checker callback, persist findings.
pub async fn orchestrate_check<F>(
    ports: &impl BaselinePorts,
    request: CheckRequest,
    run_checker: F,
) -> SpokeResult<CheckResponse>
where
    F: FnOnce(CheckRunInput) -> SpokeResult<Vec<Finding>>,
{
    let scope = match scope_from_check_request(&request.scope) {
        SpokeResult::Ok(scope) => scope,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    // Unavailable or unsupported cognition requirements reject the whole request
    // before any port read or checker/finding side effect.
    if let SpokeResult::Reject(reject) =
        assert_supported_cognition_selection(scope.cognition.as_ref(), "scope.cognition")
    {
        return SpokeResult::Reject(reject);
    }

    let rules = match resolve_check_rules(ports, &request).await {
        SpokeResult::Ok(rules) => rules,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    // The port sees baseline Scope fields only; cognition is applied locally
    // after disclosure, so a broader provider result can never reach the checker.
    let baseline_scope = baseline_only_scope(&scope);

    let entries_result = match ports.list_knowledge_entries(&baseline_scope).await {
        SpokeResult::Ok(entries) => entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let events_result = match ports.list_timeline_events(&baseline_scope).await {
        SpokeResult::Ok(events) => events,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let authorized_entries = match filter_knowledge_entries_by_scope(&entries_result, &scope) {
        SpokeResult::Ok(entries) => entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    let entries: Vec<KnowledgeEntry> =
        authorized_entries.into_iter().cloned().collect();
    let events: Vec<TimelineEvent> =
        filter_timeline_events_by_scope(&events_result, &baseline_scope)
            .into_iter()
            .cloned()
            .collect();

    let check_result = run_checker(CheckRunInput {
        request,
        entries,
        events,
        rules,
    });
    let findings = match check_result {
        SpokeResult::Ok(findings) => findings,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let put = match ports.put_findings(findings).await {
        SpokeResult::Ok(findings) => findings,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    success_response(json!({ "findings": put }))
}

fn assemble_extensions(request: &AssembleRequest) -> SpokeResult<Option<ExtensionMap>> {
    if request.extensions.is_empty() {
        return spoke_ok(None);
    }
    match wire_convert::<_, ExtensionMap>(&request.extensions) {
        SpokeResult::Ok(map) => spoke_ok(Some(map)),
        SpokeResult::Reject(reject) => SpokeResult::Reject(reject),
    }
}

/// The KE port is queried with baseline Scope fields only. Cognition is a
/// derivative selection applied locally after disclosure, so an unauthorized
/// record can never influence the query, count or projection.
fn baseline_only_scope(scope: &Scope) -> Scope {
    let mut baseline = scope.clone();
    baseline.cognition = None;
    baseline
}

/// Authorized view request plus the catalogs already read for its candidates.
struct AssembleViewInput {
    request: ValidatedKnowledgeViewRequest,
    catalogs: HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>>,
}

/// Generated Rust re-declares the view family per wire module; convert at the
/// established boundary once per request.
fn convert_assemble_view(
    request: &AssembleRequest,
) -> SpokeResult<Option<spoke_schemas::KnowledgeViewRequest>> {
    let Some(view) = request.knowledge_view.as_ref() else {
        return spoke_ok(None);
    };
    match wire_convert(view) {
        SpokeResult::Ok(view) => spoke_ok(Some(view)),
        SpokeResult::Reject(reject) => SpokeResult::Reject(reject),
    }
}

/// Entry gate: a malformed layer set is `INVALID_INPUT` before every
/// capability verdict (cognition, exclusion and view). A schema-valid set,
/// including L2, passes here; receiver support is a later decision.
fn validate_assemble_view_shape(
    view: Option<&spoke_schemas::KnowledgeViewRequest>,
) -> SpokeResult<()> {
    match view {
        None => spoke_ok_unit(),
        Some(view) => match validate_knowledge_view_layers(view) {
            SpokeResult::Ok(_) => spoke_ok_unit(),
            SpokeResult::Reject(reject) => SpokeResult::Reject(reject),
        },
    }
}

/// Payload-dependent gate: a requested `knowledge_view` requires the
/// negotiated view capability; only an L1 request also requires a section
/// source. Its shape was validated at entry.
fn resolve_assemble_view(
    capabilities: AssembleCapabilities,
    view_port: Option<&dyn KnowledgeViewPort>,
    view: Option<&spoke_schemas::KnowledgeViewRequest>,
) -> SpokeResult<Option<ValidatedKnowledgeViewRequest>> {
    let Some(view) = view else {
        return spoke_ok(None);
    };
    if !capabilities.knowledge_view {
        let mut details = Map::new();
        details.insert("reason".into(), Value::String("capability_missing".into()));
        details.insert("field".into(), Value::String("knowledge_view".into()));
        details.insert(
            "capability".into(),
            Value::String("spoke-knowledge-view".into()),
        );
        return spoke_reject(
            SpokeRejectCode::CapabilityMissing,
            "knowledge_view requires the negotiated spoke-knowledge-view capability",
            Some(details),
        );
    }
    let validated = match validate_knowledge_view_request(view) {
        SpokeResult::Ok(validated) => validated,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    // Section catalogs are provider work only for L1; L0 is served without one.
    let serves_l1 = validated
        .layers
        .iter()
        .any(|layer| *layer == KnowledgeViewEntryLayer::L1);
    if serves_l1 && view_port.is_none() {
        let mut details = Map::new();
        details.insert(
            "method".into(),
            Value::String("getKnowledgeViewSectionCatalog".into()),
        );
        return spoke_reject(
            SpokeRejectCode::CapabilityPortMissing,
            "Optional port method missing: getKnowledgeViewSectionCatalog",
            Some(details),
        );
    }
    spoke_ok(Some(validated))
}

/// Read provider section catalogs for the already authorized, revision-checked
/// candidates, keyed by `(entry_id, revision)`.
async fn load_assemble_section_catalogs(
    view_port: &dyn KnowledgeViewPort,
    entries: &[&KnowledgeEntryForAssemble],
) -> SpokeResult<HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>>> {
    let mut catalogs: HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>> =
        HashMap::with_capacity(entries.len());
    for knowledge_entry in entries {
        let entry = &knowledge_entry.entry;
        let Some(revision) = entry.revision else {
            continue; // unreachable after validate_assemble_candidate_revisions
        };
        match view_port
            .get_knowledge_view_section_catalog(&entry.entry_id, revision)
            .await
        {
            SpokeResult::Ok(catalog) => {
                catalogs
                    .entry(entry.entry_id.clone())
                    .or_default()
                    .insert(revision, catalog);
            }
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        }
    }
    spoke_ok(catalogs)
}

/// L0 projection returns before reading sections, so a pinned empty catalog
/// serves it without a provider.
fn empty_assemble_section_catalogs(
    entries: &[&KnowledgeEntryForAssemble],
) -> HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>> {
    let mut catalogs: HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>> =
        HashMap::with_capacity(entries.len());
    for knowledge_entry in entries {
        let entry = &knowledge_entry.entry;
        let Some(revision) = entry.revision else {
            continue; // unreachable after validate_assemble_candidate_revisions
        };
        catalogs
            .entry(entry.entry_id.clone())
            .or_default()
            .insert(
                revision,
                KnowledgeViewSectionCatalog {
                    entry_id: entry.entry_id.clone(),
                    revision,
                    sections: Vec::new(),
                },
            );
    }
    catalogs
}

/// Parse the wire `max_entries` hint before any port read or catalog fetch.
/// The wire hint is a JSON-safe integer >= 1; the u64 domain is checked
/// before narrowing so a 32-bit `usize` cannot wrap or truncate a larger
/// value, and a value that still exceeds `usize` is clamped.
fn assemble_max_entries(request: &AssembleRequest) -> SpokeResult<Option<usize>> {
    match request.max_entries {
        None => spoke_ok(None),
        Some(value) => {
            let raw = value.get();
            if raw > (1u64 << 53) - 1 {
                let mut details = Map::new();
                details.insert("maxEntries".into(), Value::from(raw));
                return spoke_reject(
                    SpokeRejectCode::InvalidPacketInput,
                    "maxEntries must be a safe integer >= 1",
                    Some(details),
                );
            }
            spoke_ok(Some(usize::try_from(raw).unwrap_or(usize::MAX)))
        }
    }
}

fn assemble_packet_response(
    scope: &Scope,
    for_assemble: &[KnowledgeEntryForAssemble],
    request: &AssembleRequest,
    capabilities: AssembleCapabilities,
    current_view_policy: Option<&dyn CurrentViewPolicy>,
    view: Option<&AssembleViewInput>,
    max_entries: Option<usize>,
) -> SpokeResult<AssembleResponse> {
    let extensions = match assemble_extensions(request) {
        SpokeResult::Ok(extensions) => extensions,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let packet_id = format!("assemble:{}", scope.scope_id);
    let packet = match build_assemble_packet(BuildAssemblePacketInput {
        packet_id: &packet_id,
        knowledge_entries: &for_assemble,
        extensions: extensions.as_ref(),
        max_entries,
        cognition_selection: scope.cognition.as_ref(),
        current_view_policy,
        exclude_injected: Some(&request.exclude_injected),
        knowledge_view: view.map(|view| &view.request),
        section_catalogs: view.map(|view| &view.catalogs),
        capabilities,
    }) {
        SpokeResult::Ok(packet) => packet,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    success_response(json!({ "packet": packet }))
}

/// Payload-dependent gate: a non-empty `exclude_injected` requires the
/// caller-supplied exclusion capability; absent or empty lists are baseline.
fn assert_assemble_exclusion_capability(
    request: &AssembleRequest,
    capabilities: AssembleCapabilities,
) -> SpokeResult<()> {
    if !capabilities.exclude_injected && !request.exclude_injected.is_empty() {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("exclude_injected".into()));
        details.insert(
            "capability".into(),
            Value::String("spoke-assemble-exclusion".into()),
        );
        return spoke_reject(
            SpokeRejectCode::InvalidInput,
            "exclude_injected requires the negotiated spoke-assemble-exclusion capability",
            Some(details),
        );
    }
    spoke_ok_unit()
}

/// Query scoped KnowledgeEntries/events, apply scope helpers, build AssemblePacket.
/// A current cognition selection requires the injected product policy; it is
/// called only after authorization and its identity is traced in the packet.
/// Capabilities are caller-supplied negotiated flags; the library never
/// negotiates. A non-empty `exclude_injected` without the exclusion capability
/// rejects before any port I/O.
pub async fn orchestrate_assemble(
    ports: &(impl BaselinePorts + ?Sized),
    request: AssembleRequest,
    capabilities: AssembleCapabilities,
    // Spawned connect dispatch futures require a Send policy reference; the
    // fork orchestrator keeps the bare `dyn` because its future is not spawned.
    current_view_policy: Option<&(dyn CurrentViewPolicy + Send + Sync)>,
) -> SpokeResult<AssembleResponse> {
    orchestrate_assemble_inner(ports, None, request, capabilities, current_view_policy).await
}

/// Capability-aware assemble that reads provider section catalogs for a
/// requested view after authorization, disclosure and scope filtering.
pub async fn orchestrate_assemble_with_view(
    ports: &(impl BaselinePorts + ?Sized),
    view_port: &dyn KnowledgeViewPort,
    request: AssembleRequest,
    capabilities: AssembleCapabilities,
    current_view_policy: Option<&(dyn CurrentViewPolicy + Send + Sync)>,
) -> SpokeResult<AssembleResponse> {
    orchestrate_assemble_inner(
        ports,
        Some(view_port),
        request,
        capabilities,
        current_view_policy,
    )
    .await
}

async fn orchestrate_assemble_inner(
    ports: &(impl BaselinePorts + ?Sized),
    view_port: Option<&dyn KnowledgeViewPort>,
    request: AssembleRequest,
    capabilities: AssembleCapabilities,
    current_view_policy: Option<&(dyn CurrentViewPolicy + Send + Sync)>,
) -> SpokeResult<AssembleResponse> {
    // Shape before every capability verdict (cognition, exclusion, view).
    let canonical_view = match convert_assemble_view(&request) {
        SpokeResult::Ok(view) => view,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    if let SpokeResult::Reject(reject) = validate_assemble_view_shape(canonical_view.as_ref()) {
        return SpokeResult::Reject(reject);
    }

    let scope = match scope_from_assemble_request(&request.scope) {
        SpokeResult::Ok(scope) => scope,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    if let SpokeResult::Reject(reject) =
        assert_supported_cognition_selection(scope.cognition.as_ref(), "scope.cognition")
    {
        return SpokeResult::Reject(reject);
    }
    if let SpokeResult::Reject(reject) =
        assert_assemble_exclusion_capability(&request, capabilities)
    {
        return SpokeResult::Reject(reject);
    }
    let validated_view =
        match resolve_assemble_view(capabilities, view_port, canonical_view.as_ref()) {
        SpokeResult::Ok(view) => view,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    // Refuse an invalid hint before any port read or catalog fetch.
    let max_entries = match assemble_max_entries(&request) {
        SpokeResult::Ok(max_entries) => max_entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    let baseline_scope = baseline_only_scope(&scope);

    let entries_result = match ports.list_knowledge_entries(&baseline_scope).await {
        SpokeResult::Ok(entries) => entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let events_result = match ports.list_timeline_events(&baseline_scope).await {
        SpokeResult::Ok(events) => events,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    // Events are loaded/filtered for sequence parity; packet builders use entries only.
    let _events = filter_timeline_events_by_scope(&events_result, &baseline_scope);

    let entries: Vec<KnowledgeEntryForAssemble> =
        authorize_knowledge_entries_by_scope(&entries_result, &baseline_scope)
            .into_iter()
            .cloned()
            .map(KnowledgeEntryForAssemble::from_entry)
            .collect();

    // Validate every authorized candidate revision before any catalog read so
    // a provider error can never mask the frozen missing-revision refusal.
    if validated_view.is_some() {
        if let SpokeResult::Reject(reject) =
            validate_assemble_candidate_revisions(&entries, capabilities)
        {
            return SpokeResult::Reject(reject);
        }
    }

    let view = match validated_view {
        Some(view_request) => {
            // Exclusion first, then `max_entries`: a dropped candidate never
            // needs a catalog and cannot fail the request through one.
            let survivors = select_assemble_survivors(
                &entries,
                Some(&request.exclude_injected),
                max_entries,
                capabilities,
            );
            let serves_l1 = view_request
                .layers
                .iter()
                .any(|layer| *layer == KnowledgeViewEntryLayer::L1);
            let catalogs = match (serves_l1, view_port) {
                (true, Some(view_port)) => {
                    match load_assemble_section_catalogs(view_port, &survivors).await {
                        SpokeResult::Ok(catalogs) => catalogs,
                        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
                    }
                }
                _ => empty_assemble_section_catalogs(&survivors),
            };
            Some(AssembleViewInput {
                request: view_request,
                catalogs,
            })
        }
        None => None,
    };

    assemble_packet_response(
        &scope,
        &entries,
        &request,
        capabilities,
        current_view_policy.map(|policy| {
            let policy: &dyn CurrentViewPolicy = policy;
            policy
        }),
        view.as_ref(),
        max_entries,
    )
}

/// Project Session computable view via ComputablePort after request validation.
pub async fn orchestrate_project(
    ports: &impl ComputablePorts,
    request: ProjectRequest,
) -> SpokeResult<ProjectResponse> {
    if let SpokeResult::Reject(reject) =
        require_port_method(ports.as_computable().is_some(), "project")
    {
        return SpokeResult::Reject(reject);
    }

    if let SpokeResult::Reject(reject) = validate_project_request(&request) {
        return SpokeResult::Reject(reject);
    }

    let computable = ports
        .as_computable()
        .expect("require_port_method gated availability");
    computable.project(request).await
}

/// Compute Session updates via ComputablePort after request validation.
/// Settled-state persistence remains an explicit adapter step.
pub async fn orchestrate_compute(
    ports: &impl ComputablePorts,
    request: ComputeRequest,
) -> SpokeResult<ComputeResponse> {
    if let SpokeResult::Reject(reject) =
        require_port_method(ports.as_computable().is_some(), "compute")
    {
        return SpokeResult::Reject(reject);
    }

    if let SpokeResult::Reject(reject) = validate_compute_request(&request) {
        return SpokeResult::Reject(reject);
    }

    let computable = ports
        .as_computable()
        .expect("require_port_method gated availability");
    computable.compute(request).await
}

fn require_fork_scope(scope: &Scope) -> SpokeResult<Scope> {
    match &scope.fork_id {
        Some(fork_id) if !fork_id.as_str().trim().is_empty() => spoke_ok(scope.clone()),
        _ => {
            let mut details = Map::new();
            details.insert("field".into(), Value::String("scope.fork_id".into()));
            spoke_reject(
                SpokeRejectCode::MissingRequiredField,
                "Fork orchestration requires scope.fork_id",
                Some(details),
            )
        }
    }
}

/// Fork-aware check: KE via ScopeQueryPort; timeline via ForkTimelineQueryPort.
pub async fn orchestrate_fork_check<F>(
    ports: &impl ForkPorts,
    request: CheckRequest,
    run_checker: F,
) -> SpokeResult<CheckResponse>
where
    F: FnOnce(CheckRunInput) -> SpokeResult<Vec<Finding>>,
{
    if let SpokeResult::Reject(reject) =
        require_port_method(ports.as_fork_timeline().is_some(), "listForkTimelineEvents")
    {
        return SpokeResult::Reject(reject);
    }

    let scope = match scope_from_check_request(&request.scope) {
        SpokeResult::Ok(scope) => scope,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    if let SpokeResult::Reject(reject) =
        assert_supported_cognition_selection(scope.cognition.as_ref(), "scope.cognition")
    {
        return SpokeResult::Reject(reject);
    }

    let fork_scope = match require_fork_scope(&scope) {
        SpokeResult::Ok(scope) => scope,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let rules = match resolve_check_rules(ports, &request).await {
        SpokeResult::Ok(rules) => rules,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    // Baseline scope only: cognition is enforced locally after disclosure.
    let baseline_scope = baseline_only_scope(&scope);
    let baseline_fork_scope = baseline_only_scope(&fork_scope);

    let entries_result = match ports.list_knowledge_entries(&baseline_scope).await {
        SpokeResult::Ok(entries) => entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let fork_timeline = ports
        .as_fork_timeline()
        .expect("require_port_method gated availability");
    let events_result = match fork_timeline
        .list_fork_timeline_events(&baseline_fork_scope)
        .await
    {
        SpokeResult::Ok(events) => events,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let authorized_entries = match filter_knowledge_entries_by_scope(&entries_result, &scope) {
        SpokeResult::Ok(entries) => entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    let entries: Vec<KnowledgeEntry> =
        authorized_entries.into_iter().cloned().collect();
    let events: Vec<TimelineEvent> =
        filter_timeline_events_by_scope(&events_result, &baseline_scope)
            .into_iter()
            .cloned()
            .collect();

    let check_result = run_checker(CheckRunInput {
        request,
        entries,
        events,
        rules,
    });
    let findings = match check_result {
        SpokeResult::Ok(findings) => findings,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let put = match ports.put_findings(findings).await {
        SpokeResult::Ok(findings) => findings,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    success_response(json!({ "findings": put }))
}

/// Fork-aware assemble: KE via ScopeQueryPort; timeline via ForkTimelineQueryPort.
/// Capabilities are caller-supplied negotiated flags; the library never
/// negotiates. A non-empty `exclude_injected` without the exclusion capability
/// rejects before any port I/O.
pub async fn orchestrate_fork_assemble(
    ports: &(impl ForkPorts + ?Sized),
    request: AssembleRequest,
    capabilities: AssembleCapabilities,
    current_view_policy: Option<&dyn CurrentViewPolicy>,
) -> SpokeResult<AssembleResponse> {
    orchestrate_fork_assemble_inner(ports, None, request, capabilities, current_view_policy).await
}

/// Fork-aware assemble that reads provider section catalogs for a requested
/// view after authorization, disclosure and scope filtering.
pub async fn orchestrate_fork_assemble_with_view(
    ports: &(impl ForkPorts + ?Sized),
    view_port: &dyn KnowledgeViewPort,
    request: AssembleRequest,
    capabilities: AssembleCapabilities,
    current_view_policy: Option<&dyn CurrentViewPolicy>,
) -> SpokeResult<AssembleResponse> {
    orchestrate_fork_assemble_inner(
        ports,
        Some(view_port),
        request,
        capabilities,
        current_view_policy,
    )
    .await
}

async fn orchestrate_fork_assemble_inner(
    ports: &(impl ForkPorts + ?Sized),
    view_port: Option<&dyn KnowledgeViewPort>,
    request: AssembleRequest,
    capabilities: AssembleCapabilities,
    current_view_policy: Option<&dyn CurrentViewPolicy>,
) -> SpokeResult<AssembleResponse> {
    // Shape before every capability verdict (cognition, exclusion, view).
    let canonical_view = match convert_assemble_view(&request) {
        SpokeResult::Ok(view) => view,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    if let SpokeResult::Reject(reject) = validate_assemble_view_shape(canonical_view.as_ref()) {
        return SpokeResult::Reject(reject);
    }

    if let SpokeResult::Reject(reject) =
        require_port_method(ports.as_fork_timeline().is_some(), "listForkTimelineEvents")
    {
        return SpokeResult::Reject(reject);
    }

    let scope = match scope_from_assemble_request(&request.scope) {
        SpokeResult::Ok(scope) => scope,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let fork_scope = match require_fork_scope(&scope) {
        SpokeResult::Ok(scope) => scope,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    if let SpokeResult::Reject(reject) =
        assert_supported_cognition_selection(scope.cognition.as_ref(), "scope.cognition")
    {
        return SpokeResult::Reject(reject);
    }
    if let SpokeResult::Reject(reject) =
        assert_assemble_exclusion_capability(&request, capabilities)
    {
        return SpokeResult::Reject(reject);
    }
    let validated_view =
        match resolve_assemble_view(capabilities, view_port, canonical_view.as_ref()) {
        SpokeResult::Ok(view) => view,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    // Refuse an invalid hint before any port read or catalog fetch.
    let max_entries = match assemble_max_entries(&request) {
        SpokeResult::Ok(max_entries) => max_entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    let baseline_scope = baseline_only_scope(&scope);
    let baseline_fork_scope = baseline_only_scope(&fork_scope);

    let entries_result = match ports.list_knowledge_entries(&baseline_scope).await {
        SpokeResult::Ok(entries) => entries,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let fork_timeline = ports
        .as_fork_timeline()
        .expect("require_port_method gated availability");
    let events_result = match fork_timeline
        .list_fork_timeline_events(&baseline_fork_scope)
        .await
    {
        SpokeResult::Ok(events) => events,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    // Events are loaded/filtered for sequence parity; packet builders use entries only.
    let _events = filter_timeline_events_by_scope(&events_result, &baseline_scope);

    let entries: Vec<KnowledgeEntryForAssemble> =
        authorize_knowledge_entries_by_scope(&entries_result, &baseline_scope)
            .into_iter()
            .cloned()
            .map(KnowledgeEntryForAssemble::from_entry)
            .collect();

    // Validate every authorized candidate revision before any catalog read so
    // a provider error can never mask the frozen missing-revision refusal.
    if validated_view.is_some() {
        if let SpokeResult::Reject(reject) =
            validate_assemble_candidate_revisions(&entries, capabilities)
        {
            return SpokeResult::Reject(reject);
        }
    }

    let view = match validated_view {
        Some(view_request) => {
            // Exclusion first, then `max_entries`: a dropped candidate never
            // needs a catalog and cannot fail the request through one.
            let survivors = select_assemble_survivors(
                &entries,
                Some(&request.exclude_injected),
                max_entries,
                capabilities,
            );
            let serves_l1 = view_request
                .layers
                .iter()
                .any(|layer| *layer == KnowledgeViewEntryLayer::L1);
            let catalogs = match (serves_l1, view_port) {
                (true, Some(view_port)) => {
                    match load_assemble_section_catalogs(view_port, &survivors).await {
                        SpokeResult::Ok(catalogs) => catalogs,
                        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
                    }
                }
                _ => empty_assemble_section_catalogs(&survivors),
            };
            Some(AssembleViewInput {
                request: view_request,
                catalogs,
            })
        }
        None => None,
    };

    assemble_packet_response(
        &scope,
        &entries,
        &request,
        capabilities,
        current_view_policy,
        view.as_ref(),
        max_entries,
    )
}

/// Library-boundary gate: non-empty correlation id and non-empty source list.
///
/// Only the source list is checkable here — the generated
/// `ExtractRequestRunId` already rejects an empty `run_id` at every entry
/// point (`FromStr` / `Deserialize`), so no runtime re-check can fail. Both
/// invariants reject with `INVALID_INPUT` before any port or callback call.
fn assert_extract_request_boundaries(request: &ExtractRequest) -> SpokeResult<()> {
    if request.sources.is_empty() {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("sources".into()));
        return spoke_reject(
            SpokeRejectCode::InvalidInput,
            "ExtractRequest sources must be a non-empty SourceAnchor list",
            Some(details),
        );
    }

    spoke_ok_unit()
}

/// Operation invariant: every returned candidate is an ordinary provisional
/// entry. No partial success, no status rewriting, no dropped candidates.
fn assert_extraction_candidates_provisional(candidates: &[KnowledgeEntry]) -> SpokeResult<()> {
    for candidate in candidates {
        if TERMINAL_KNOWLEDGE_ENTRY_STATUSES.contains(&candidate.status.as_str()) {
            let mut details = Map::new();
            details.insert("entry_id".into(), Value::String(candidate.entry_id.clone()));
            details.insert("status".into(), Value::String(candidate.status.clone()));
            return spoke_reject(
                SpokeRejectCode::CandidateTerminalStatus,
                format!(
                    "Candidate KnowledgeEntry has terminal status: {}",
                    candidate.status
                ),
                Some(details),
            );
        }

        if candidate.status != "provisional" {
            let mut details = Map::new();
            details.insert("entry_id".into(), Value::String(candidate.entry_id.clone()));
            details.insert("status".into(), Value::String(candidate.status.clone()));
            return spoke_reject(
                SpokeRejectCode::CandidateNotProvisional,
                format!(
                    "Candidate KnowledgeEntry status must be provisional (got {})",
                    candidate.status
                ),
                Some(details),
            );
        }
    }

    spoke_ok_unit()
}

/// Extraction: gate request boundaries, load product-defined input through the
/// injected port, await the injected extraction callback exactly once, gate
/// candidate statuses, then assemble the success response with the caller's
/// exact run id and the supplied advisory metadata. No manifest lookup,
/// persistence, status upgrade, or promote.
pub async fn orchestrate_extract<F, Fut>(
    ports: &dyn ExtractionPort,
    request: ExtractRequest,
    run_extractor: F,
) -> SpokeResult<ExtractResponse>
where
    F: FnOnce(ExtractRunInput) -> Fut,
    Fut: Future<Output = SpokeResult<ExtractionResult>> + Send,
{
    if let SpokeResult::Reject(reject) = assert_extract_request_boundaries(&request) {
        return SpokeResult::Reject(reject);
    }

    // Read before `request` moves into the extractor input; the response echoes
    // the request run id exactly.
    let run_id = request.run_id.as_str().to_owned();

    let input = match ports.load_extraction_input(&request).await {
        SpokeResult::Ok(input) => input,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let extracted = match run_extractor(ExtractRunInput { request, input }).await {
        SpokeResult::Ok(extracted) => extracted,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    if let SpokeResult::Reject(reject) =
        assert_extraction_candidates_provisional(&extracted.candidates)
    {
        return SpokeResult::Reject(reject);
    }

    let mut run = Map::new();
    run.insert("run_id".into(), Value::String(run_id));
    // ExtractionRunMetadata requires a non-empty `method` (minLength 1); an
    // empty string is treated as absent instead of producing a schema-invalid
    // response. Mirrors the TS orchestrator.
    if let Some(method) = extracted.method {
        if !method.is_empty() {
            run.insert("method".into(), Value::String(method));
        }
    }
    // An omitted hint and a JSON null hint are the same "no hint"; any other
    // JSON value is retained verbatim.
    if let Some(coverage_hint) = extracted.coverage_hint {
        if !coverage_hint.is_null() {
            run.insert("coverage_hint".into(), coverage_hint);
        }
    }

    success_response(json!({
        "candidates": extracted.candidates,
        "run": Value::Object(run),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use crate::adapter::ports::{
        ComputablePort, FindingPort, ForkTimelineQueryPort, HostManifestPort, KnowledgeEntryPort,
        KnowledgeQueryPort, RelationPort, RuleQueryPort, ScopeQueryPort,
    };
    use crate::result::SpokeResult;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex;

    fn put_knowledge_entry_with_occ(
        entries: &mut HashMap<String, KnowledgeEntry>,
        entry: KnowledgeEntry,
        expected_base_revision: Option<u64>,
    ) -> SpokeResult<KnowledgeEntry> {
        let existing = entries.get(&entry.entry_id);
        if expected_base_revision.is_none() {
            if existing.is_some() {
                let mut details = Map::new();
                details.insert("entry_id".into(), json!(entry.entry_id));
                return spoke_reject(
                    SpokeRejectCode::RevisionConflict,
                    format!("Entry already exists: {}", entry.entry_id),
                    Some(details),
                );
            }
        } else {
            let expected = expected_base_revision.unwrap_or(0);
            match existing {
                None => {
                    let mut details = Map::new();
                    details.insert("entry_id".into(), json!(entry.entry_id));
                    details.insert("expectedBaseRevision".into(), json!(expected));
                    return spoke_reject(
                        SpokeRejectCode::StoredRevisionStale,
                        format!("KnowledgeEntry not found for update: {}", entry.entry_id),
                        Some(details),
                    );
                }
                Some(stored) => {
                    let current = stored.revision.unwrap_or(0);
                    if current != expected {
                        let mut details = Map::new();
                        details.insert("expectedBaseRevision".into(), json!(expected));
                        details.insert("storeRevision".into(), json!(current));
                        return spoke_reject(
                            SpokeRejectCode::StoredRevisionStale,
                            format!(
                                "Store revision {current} does not match expected base {expected}"
                            ),
                            Some(details),
                        );
                    }
                }
            }
        }
        entries.insert(entry.entry_id.clone(), entry.clone());
        spoke_ok(entry)
    }

    fn put_relation_with_occ(
        relations: &mut HashMap<String, Relation>,
        mut relation: Relation,
        expected_base_revision: Option<u64>,
    ) -> SpokeResult<Relation> {
        let existing = relations.get(&relation.relation_id);
        match expected_base_revision {
            None => {
                if existing.is_some() {
                    let mut details = Map::new();
                    details.insert("relation_id".into(), json!(relation.relation_id));
                    return spoke_reject(
                        SpokeRejectCode::RelationAlreadyExists,
                        format!("Relation already exists: {}", relation.relation_id),
                        Some(details),
                    );
                }
                relation.revision = Some(1);
            }
            Some(expected) => match existing {
                None => {
                    let mut details = Map::new();
                    details.insert("relation_id".into(), json!(relation.relation_id));
                    details.insert("expectedBaseRevision".into(), json!(expected));
                    return spoke_reject(
                        SpokeRejectCode::StoredRevisionStale,
                        format!("Relation not found for update: {}", relation.relation_id),
                        Some(details),
                    );
                }
                Some(stored) => {
                    let current = stored.revision.unwrap_or(0);
                    if current != expected {
                        let mut details = Map::new();
                        details.insert("expectedBaseRevision".into(), json!(expected));
                        details.insert("storeRevision".into(), json!(current));
                        return spoke_reject(
                            SpokeRejectCode::StoredRevisionStale,
                            format!(
                                "Store revision {current} does not match expected base {expected}"
                            ),
                            Some(details),
                        );
                    }
                    relation.revision = Some(current + 1);
                }
            },
        }
        relations.insert(relation.relation_id.clone(), relation.clone());
        spoke_ok(relation)
    }

    #[derive(Default)]
    struct MemoryStore {
        entries: HashMap<String, KnowledgeEntry>,
        relations: HashMap<String, Relation>,
        events: Vec<TimelineEvent>,
        rules: HashMap<String, Rule>,
        findings: Vec<Finding>,
        knowledge_entry_list_calls: usize,
        timeline_list_calls: usize,
        rule_list_calls: usize,
        findings_put_calls: usize,
    }

    struct MemoryBaselinePorts {
        store: Mutex<MemoryStore>,
    }

    impl MemoryBaselinePorts {
        fn new(seed: MemoryStore) -> Self {
            Self {
                store: Mutex::new(seed),
            }
        }

        fn with_entry(entry: KnowledgeEntry) -> Self {
            let mut store = MemoryStore::default();
            store.entries.insert(entry.entry_id.clone(), entry);
            Self::new(store)
        }

        fn with_entries(entries: Vec<KnowledgeEntry>) -> Self {
            let mut store = MemoryStore::default();
            for entry in entries {
                store.entries.insert(entry.entry_id.clone(), entry);
            }
            Self::new(store)
        }
    }

    #[async_trait]
    impl KnowledgeEntryPort for MemoryBaselinePorts {
        async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
            let store = self.store.lock().expect("store lock");
            match store.entries.get(entry_id) {
                Some(entry) => spoke_ok(entry.clone()),
                None => {
                    let mut details = Map::new();
                    details.insert("entry_id".into(), json!(entry_id));
                    spoke_reject(
                        SpokeRejectCode::KnowledgeEntryNotFound,
                        format!("KnowledgeEntry not found: {entry_id}"),
                        Some(details),
                    )
                }
            }
        }

        async fn put_knowledge_entry(
            &self,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            let mut store = self.store.lock().expect("store lock");
            put_knowledge_entry_with_occ(&mut store.entries, entry, expected_base_revision)
        }
    }

    #[async_trait]
    impl RelationPort for MemoryBaselinePorts {
        async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
            let store = self.store.lock().expect("store lock");
            match store.relations.get(relation_id) {
                Some(relation) => spoke_ok(relation.clone()),
                None => {
                    let mut details = Map::new();
                    details.insert("relation_id".into(), json!(relation_id));
                    spoke_reject(
                        SpokeRejectCode::RelationNotFound,
                        format!("Relation not found: {relation_id}"),
                        Some(details),
                    )
                }
            }
        }

        async fn put_relation(
            &self,
            relation: Relation,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<Relation> {
            let mut store = self.store.lock().expect("store lock");
            put_relation_with_occ(&mut store.relations, relation, expected_base_revision)
        }
    }

    #[async_trait]
    impl KnowledgeQueryPort for MemoryBaselinePorts {
        async fn list_knowledge_entries(&self, _scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
            let mut store = self.store.lock().expect("store lock");
            store.knowledge_entry_list_calls += 1;
            let mut entries: Vec<KnowledgeEntry> = store.entries.values().cloned().collect();
            // HashMap iteration order is arbitrary; deterministic listing keeps
            // limit/source-set assertions independent of hash order.
            entries.sort_by(|left, right| left.entry_id.cmp(&right.entry_id));
            spoke_ok(entries)
        }
    }

    #[async_trait]
    impl ScopeQueryPort for MemoryBaselinePorts {
        async fn list_timeline_events(&self, _scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            let mut store = self.store.lock().expect("store lock");
            store.timeline_list_calls += 1;
            spoke_ok(store.events.clone())
        }
    }

    #[async_trait]
    impl FindingPort for MemoryBaselinePorts {
        async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
            let mut store = self.store.lock().expect("store lock");
            store.findings_put_calls += 1;
            store.findings.extend(findings.iter().cloned());
            spoke_ok(findings)
        }
    }

    #[async_trait]
    impl RuleQueryPort for MemoryBaselinePorts {
        async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
            let mut store = self.store.lock().expect("store lock");
            store.rule_list_calls += 1;
            let mut resolved = Vec::new();
            for rule_ref in rule_refs {
                match store.rules.get(rule_ref) {
                    Some(rule) => resolved.push(rule.clone()),
                    None => {
                        let mut details = Map::new();
                        details.insert("rule_ref".into(), json!(rule_ref));
                        return spoke_reject(
                            SpokeRejectCode::InvalidInput,
                            format!("Rule not found: {rule_ref}"),
                            Some(details),
                        );
                    }
                }
            }
            spoke_ok(resolved)
        }
    }

    fn memory_baseline_host_manifest() -> spoke_schemas::HostCapabilityManifest {
        serde_json::from_value(json!({
            "schema_version": 1,
            "host_id": "memory-baseline",
            "roles": ["data-store"],
            "capabilities": ["spoke-baseline"],
            "namespaces": ["default"],
            "extensions": {}
        }))
        .expect("valid HostCapabilityManifest")
    }

    #[async_trait]
    impl HostManifestPort for MemoryBaselinePorts {
        async fn get_host_capability_manifest(&self) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
            spoke_ok(memory_baseline_host_manifest())
        }

        async fn list_peer_host_capability_manifests(
            &self,
        ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
            spoke_ok(Vec::new())
        }
    }

    struct MemoryComputablePorts {
        baseline: MemoryBaselinePorts,
        projected: Mutex<Vec<ProjectRequest>>,
        computed: Mutex<Vec<ComputeRequest>>,
    }

    impl MemoryComputablePorts {
        fn new(baseline: MemoryBaselinePorts) -> Self {
            Self {
                baseline,
                projected: Mutex::new(Vec::new()),
                computed: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl KnowledgeEntryPort for MemoryComputablePorts {
        async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
            self.baseline.get_knowledge_entry(entry_id).await
        }
        async fn put_knowledge_entry(
            &self,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            self.baseline
                .put_knowledge_entry(entry, expected_base_revision).await
        }
    }
    #[async_trait]
    impl RelationPort for MemoryComputablePorts {
        async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
            self.baseline.get_relation(relation_id).await
        }
        async fn put_relation(
            &self,
            relation: Relation,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<Relation> {
            self.baseline.put_relation(relation, expected_base_revision).await
        }
    }
    #[async_trait]
    impl KnowledgeQueryPort for MemoryComputablePorts {
        async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
            self.baseline.list_knowledge_entries(scope).await
        }
    }
    #[async_trait]
    impl ScopeQueryPort for MemoryComputablePorts {
        async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            self.baseline.list_timeline_events(scope).await
        }
    }
    #[async_trait]
    impl FindingPort for MemoryComputablePorts {
        async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
            self.baseline.put_findings(findings).await
        }
    }
    #[async_trait]
    impl RuleQueryPort for MemoryComputablePorts {
        async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
            self.baseline.list_rules(rule_refs).await
        }
    }
    #[async_trait]
    impl HostManifestPort for MemoryComputablePorts {
        async fn get_host_capability_manifest(&self) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
            self.baseline.get_host_capability_manifest().await
        }

        async fn list_peer_host_capability_manifests(
            &self,
        ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
            self.baseline.list_peer_host_capability_manifests().await
        }
    }
    #[async_trait]
    impl ComputablePort for MemoryComputablePorts {
        async fn project(&self, request: ProjectRequest) -> SpokeResult<ProjectResponse> {
            self.projected.lock().expect("projected lock").push(request.clone());
            let mut computable = request.state.clone();
            computable.insert("projected".into(), json!(true));
            success_response(json!({
                "session_id": request.session_id,
                "entry_id": request.entry_id,
                "computable": computable,
            }))
        }

        async fn compute(&self, request: ComputeRequest) -> SpokeResult<ComputeResponse> {
            self.computed.lock().expect("computed lock").push(request.clone());
            let mut body = json!({
                "session_id": request.session_id,
                "entry_id": request.entry_id,
                "computable": request.computable,
            });
            if request.settle == Some(true) {
                body["state"] = json!(request.computable);
            }
            success_response(body)
        }
    }

    struct MemoryForkPorts {
        baseline: MemoryBaselinePorts,
        fork_list_calls: Mutex<Vec<Scope>>,
    }

    impl MemoryForkPorts {
        fn new(baseline: MemoryBaselinePorts) -> Self {
            Self {
                baseline,
                fork_list_calls: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl KnowledgeEntryPort for MemoryForkPorts {
        async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
            self.baseline.get_knowledge_entry(entry_id).await
        }
        async fn put_knowledge_entry(
            &self,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            self.baseline
                .put_knowledge_entry(entry, expected_base_revision).await
        }
    }
    #[async_trait]
    impl RelationPort for MemoryForkPorts {
        async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
            self.baseline.get_relation(relation_id).await
        }
        async fn put_relation(
            &self,
            relation: Relation,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<Relation> {
            self.baseline.put_relation(relation, expected_base_revision).await
        }
    }
    #[async_trait]
    impl KnowledgeQueryPort for MemoryForkPorts {
        async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
            self.baseline.list_knowledge_entries(scope).await
        }
    }
    #[async_trait]
    impl ScopeQueryPort for MemoryForkPorts {
        async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            self.baseline.list_timeline_events(scope).await
        }
    }
    #[async_trait]
    impl FindingPort for MemoryForkPorts {
        async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
            self.baseline.put_findings(findings).await
        }
    }
    #[async_trait]
    impl RuleQueryPort for MemoryForkPorts {
        async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
            self.baseline.list_rules(rule_refs).await
        }
    }
    #[async_trait]
    impl HostManifestPort for MemoryForkPorts {
        async fn get_host_capability_manifest(&self) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
            self.baseline.get_host_capability_manifest().await
        }

        async fn list_peer_host_capability_manifests(
            &self,
        ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
            self.baseline.list_peer_host_capability_manifests().await
        }
    }
    #[async_trait]
    impl ForkTimelineQueryPort for MemoryForkPorts {
        async fn list_fork_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            self.fork_list_calls.lock().expect("fork list lock").push(scope.clone());
            let store = self.baseline.store.lock().expect("store lock");
            let fork_id = scope.fork_id.as_ref().map(|value| value.as_str());
            let events = store
                .events
                .iter()
                .filter(|event| {
                    event
                        .fork_id
                        .as_ref()
                        .map(|value| value.as_str())
                        == fork_id
                })
                .cloned()
                .collect();
            spoke_ok(events)
        }
    }

    /// Baseline-only adapter that claims ComputablePorts dynamically without the port.
    struct MissingComputablePorts {
        baseline: MemoryBaselinePorts,
    }

    #[async_trait]
    impl KnowledgeEntryPort for MissingComputablePorts {
        async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
            self.baseline.get_knowledge_entry(entry_id).await
        }
        async fn put_knowledge_entry(
            &self,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            self.baseline
                .put_knowledge_entry(entry, expected_base_revision).await
        }
    }
    #[async_trait]
    impl RelationPort for MissingComputablePorts {
        async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
            self.baseline.get_relation(relation_id).await
        }
        async fn put_relation(
            &self,
            relation: Relation,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<Relation> {
            self.baseline.put_relation(relation, expected_base_revision).await
        }
    }
    #[async_trait]
    impl KnowledgeQueryPort for MissingComputablePorts {
        async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
            self.baseline.list_knowledge_entries(scope).await
        }
    }
    #[async_trait]
    impl ScopeQueryPort for MissingComputablePorts {
        async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            self.baseline.list_timeline_events(scope).await
        }
    }
    #[async_trait]
    impl FindingPort for MissingComputablePorts {
        async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
            self.baseline.put_findings(findings).await
        }
    }
    #[async_trait]
    impl RuleQueryPort for MissingComputablePorts {
        async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
            self.baseline.list_rules(rule_refs).await
        }
    }
    #[async_trait]
    impl HostManifestPort for MissingComputablePorts {
        async fn get_host_capability_manifest(&self) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
            self.baseline.get_host_capability_manifest().await
        }

        async fn list_peer_host_capability_manifests(
            &self,
        ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
            self.baseline.list_peer_host_capability_manifests().await
        }
    }
    impl ComputablePorts for MissingComputablePorts {
        fn as_computable(&self) -> Option<&dyn ComputablePort> {
            None
        }
    }

    struct MissingForkPorts {
        baseline: MemoryBaselinePorts,
    }

    #[async_trait]
    impl KnowledgeEntryPort for MissingForkPorts {
        async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
            self.baseline.get_knowledge_entry(entry_id).await
        }
        async fn put_knowledge_entry(
            &self,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            self.baseline
                .put_knowledge_entry(entry, expected_base_revision).await
        }
    }
    #[async_trait]
    impl RelationPort for MissingForkPorts {
        async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
            self.baseline.get_relation(relation_id).await
        }
        async fn put_relation(
            &self,
            relation: Relation,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<Relation> {
            self.baseline.put_relation(relation, expected_base_revision).await
        }
    }
    #[async_trait]
    impl KnowledgeQueryPort for MissingForkPorts {
        async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
            self.baseline.list_knowledge_entries(scope).await
        }
    }
    #[async_trait]
    impl ScopeQueryPort for MissingForkPorts {
        async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            self.baseline.list_timeline_events(scope).await
        }
    }
    #[async_trait]
    impl FindingPort for MissingForkPorts {
        async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
            self.baseline.put_findings(findings).await
        }
    }
    #[async_trait]
    impl RuleQueryPort for MissingForkPorts {
        async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
            self.baseline.list_rules(rule_refs).await
        }
    }
    #[async_trait]
    impl HostManifestPort for MissingForkPorts {
        async fn get_host_capability_manifest(&self) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
            self.baseline.get_host_capability_manifest().await
        }

        async fn list_peer_host_capability_manifests(
            &self,
        ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
            self.baseline.list_peer_host_capability_manifests().await
        }
    }
    impl ForkPorts for MissingForkPorts {
        fn as_fork_timeline(&self) -> Option<&dyn ForkTimelineQueryPort> {
            None
        }
    }

    fn ke(wire: Value) -> KnowledgeEntry {
        serde_json::from_value(wire).expect("valid KnowledgeEntry")
    }

    fn relation(wire: Value) -> Relation {
        serde_json::from_value(wire).expect("valid Relation")
    }

    fn finding(wire: Value) -> Finding {
        serde_json::from_value(wire).expect("valid Finding")
    }

    fn rule(wire: Value) -> Rule {
        serde_json::from_value(wire).expect("valid Rule")
    }

    fn timeline_event(wire: Value) -> TimelineEvent {
        serde_json::from_value(wire).expect("valid TimelineEvent")
    }

    fn upsert_request(entries: Vec<Value>) -> UpsertRequest {
        serde_json::from_value(json!({ "knowledge_entries": entries })).expect("UpsertRequest")
    }

    fn promote_request(candidate: Value) -> PromoteRequest {
        serde_json::from_value(json!({ "candidate": candidate })).expect("PromoteRequest")
    }

    fn relate_request(relation: Value) -> RelateRequest {
        serde_json::from_value(json!({ "relation": relation })).expect("RelateRequest")
    }

    fn check_request(wire: Value) -> CheckRequest {
        serde_json::from_value(wire).expect("CheckRequest")
    }

    fn assemble_request(wire: Value) -> AssembleRequest {
        serde_json::from_value(wire).expect("AssembleRequest")
    }

    fn project_request(wire: Value) -> ProjectRequest {
        serde_json::from_value(wire).expect("ProjectRequest")
    }

    fn compute_request(wire: Value) -> ComputeRequest {
        serde_json::from_value(wire).expect("ComputeRequest")
    }

    #[test]
    fn orchestrate_upsert_creates_knowledge_entry_through_ports() {
        let ports = MemoryBaselinePorts::new(MemoryStore::default());
        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_new",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_upsert(&ports, upsert_request(vec![candidate.clone()])));
        assert!(result.is_ok());
        if let SpokeResult::Ok(UpsertResponse::Variant0 { knowledge_entries, .. }) = result {
            assert_eq!(knowledge_entries.len(), 1);
            assert_eq!(knowledge_entries[0].entry_id, "kb_new");
        } else {
            panic!("expected upsert success");
        }

        let stored = pollster::block_on(ports
            .get_knowledge_entry("kb_new"))
            .expect_ok_entry("stored after upsert");
        assert_eq!(stored.entry_id, "kb_new");
    }

    #[test]
    fn orchestrate_promote_persists_confirmed_knowledge_entry() {
        let ports = MemoryBaselinePorts::new(MemoryStore::default());
        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_promote",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 0,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_promote(&ports, promote_request(candidate)));
        assert!(result.is_ok());
        if let SpokeResult::Ok(PromoteResponse::Variant0 { knowledge_entry, .. }) = result {
            assert_eq!(knowledge_entry.status, "confirmed");
            assert_eq!(knowledge_entry.revision, Some(1));
        } else {
            panic!("expected promote success");
        }
    }

    #[test]
    fn orchestrate_promote_rejects_when_stored_status_is_terminal() {
        let stored = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_promote_terminal",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "merged",
            "revision": 1,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.entries.insert(stored.entry_id.clone(), stored);
        let ports = MemoryBaselinePorts::new(store);

        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_promote_terminal",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 1,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_promote(&ports, promote_request(candidate)));
        assert!(!result.is_ok());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(
                reject.code,
                SpokeRejectCode::KnowledgeEntryTerminalStatus
            );
        } else {
            panic!("expected terminal status reject");
        }
    }

    #[test]
    fn orchestrate_promote_rejects_on_stored_revision_mismatch() {
        let stored = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_promote_rev",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 3,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.entries.insert(stored.entry_id.clone(), stored);
        let ports = MemoryBaselinePorts::new(store);

        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_promote_rev",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 1,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_promote(&ports, promote_request(candidate)));
        assert!(!result.is_ok());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::StoredRevisionStale);
        } else {
            panic!("expected revision mismatch reject");
        }
    }

    #[test]
    fn orchestrate_promote_succeeds_when_stored_provisional_matches_revision() {
        let stored = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_promote_match",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 2,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.entries.insert(stored.entry_id.clone(), stored);
        let ports = MemoryBaselinePorts::new(store);

        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_promote_match",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 2,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_promote(&ports, promote_request(candidate)));
        assert!(result.is_ok());
        if let SpokeResult::Ok(PromoteResponse::Variant0 { knowledge_entry, .. }) = result {
            assert_eq!(knowledge_entry.status, "confirmed");
            assert_eq!(knowledge_entry.revision, Some(3));
        } else {
            panic!("expected promote success");
        }
    }

    /// OCC-aware adapter: put rejects when store revision does not match `expected_base_revision`.
    /// `advance_on_get` simulates a concurrent writer racing between get and put.
    struct OccBaselinePorts {
        baseline: MemoryBaselinePorts,
        store_revision: Mutex<u64>,
        advance_on_get: Mutex<bool>,
        puts: Mutex<Vec<(KnowledgeEntry, Option<u64>)>>,
    }

    impl OccBaselinePorts {
        fn new(entry: KnowledgeEntry, advance_on_get: bool) -> Self {
            let store_revision = entry.revision.unwrap_or(0);
            Self {
                baseline: MemoryBaselinePorts::with_entry(entry),
                store_revision: Mutex::new(store_revision),
                advance_on_get: Mutex::new(advance_on_get),
                puts: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl KnowledgeEntryPort for OccBaselinePorts {
        async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
            let result = self.baseline.get_knowledge_entry(entry_id).await;
            if result.is_ok() {
                let mut advance = self.advance_on_get.lock().expect("advance lock");
                if *advance {
                    *self.store_revision.lock().expect("rev lock") += 1;
                    *advance = false;
                }
            }
            result
        }

        async fn put_knowledge_entry(
            &self,
            entry: KnowledgeEntry,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<KnowledgeEntry> {
            let store_revision = *self.store_revision.lock().expect("rev lock");
            if let Some(expected_base) = expected_base_revision {
                if store_revision != expected_base {
                    let mut details = Map::new();
                    details.insert("expectedBaseRevision".into(), json!(expected_base));
                    details.insert("storeRevision".into(), json!(store_revision));
                    return spoke_reject(
                        SpokeRejectCode::StoredRevisionStale,
                        format!(
                            "Store revision {store_revision} is ahead of expected base {expected_base}"
                        ),
                        Some(details),
                    );
                }
            }
            *self.store_revision.lock().expect("rev lock") = entry.revision.unwrap_or(0);
            self.puts
                .lock()
                .expect("puts lock")
                .push((entry.clone(), expected_base_revision));
            self.baseline
                .put_knowledge_entry(entry, expected_base_revision).await
        }
    }

    #[async_trait]
    impl RelationPort for OccBaselinePorts {
        async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
            self.baseline.get_relation(relation_id).await
        }
        async fn put_relation(
            &self,
            relation: Relation,
            expected_base_revision: Option<u64>,
        ) -> SpokeResult<Relation> {
            self.baseline.put_relation(relation, expected_base_revision).await
        }
    }
    #[async_trait]
    impl KnowledgeQueryPort for OccBaselinePorts {
        async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
            self.baseline.list_knowledge_entries(scope).await
        }
    }
    #[async_trait]
    impl ScopeQueryPort for OccBaselinePorts {
        async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
            self.baseline.list_timeline_events(scope).await
        }
    }
    #[async_trait]
    impl FindingPort for OccBaselinePorts {
        async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
            self.baseline.put_findings(findings).await
        }
    }
    #[async_trait]
    impl RuleQueryPort for OccBaselinePorts {
        async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
            self.baseline.list_rules(rule_refs).await
        }
    }
    #[async_trait]
    impl HostManifestPort for OccBaselinePorts {
        async fn get_host_capability_manifest(&self) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
            self.baseline.get_host_capability_manifest().await
        }

        async fn list_peer_host_capability_manifests(
            &self,
        ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
            self.baseline.list_peer_host_capability_manifests().await
        }
    }

    #[test]
    fn orchestrate_promote_forces_persisted_revision_to_stored_plus_one() {
        let stored = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_promote_force_rev",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 7,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let ports = OccBaselinePorts::new(stored, false);

        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_promote_force_rev",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 7,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_promote(&ports, promote_request(candidate)));
        assert!(result.is_ok());
        let puts = ports.puts.lock().expect("puts lock");
        assert_eq!(puts.len(), 1);
        assert_eq!(puts[0].1, Some(7));
        assert_eq!(puts[0].0.revision, Some(8));
        if let SpokeResult::Ok(PromoteResponse::Variant0 { knowledge_entry, .. }) = result {
            assert_eq!(knowledge_entry.revision, Some(8));
        } else {
            panic!("expected promote success");
        }
    }

    #[test]
    fn orchestrate_promote_propagates_adapter_occ_reject_on_concurrent_advance() {
        let stored = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_promote_occ",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 2,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let ports = OccBaselinePorts::new(stored, true);

        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_promote_occ",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 2,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_promote(&ports, promote_request(candidate)));
        assert!(!result.is_ok());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::StoredRevisionStale);
        } else {
            panic!("expected OCC reject");
        }
    }

    #[test]
    fn orchestrate_upsert_passes_none_expected_base_revision_on_create() {
        let ports = MemoryBaselinePorts::new(MemoryStore::default());
        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_create_occ",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_upsert(&ports, upsert_request(vec![candidate])));
        assert!(result.is_ok());
    }

    #[test]
    fn orchestrate_upsert_rejects_concurrent_update_when_expected_base_is_stale() {
        let stored = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_upsert_occ",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "revision": 1,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let baseline = MemoryBaselinePorts::with_entry(stored);
        let store_revision = Mutex::new(1_u64);
        let advance_on_get = Mutex::new(true);

        struct UpsertOccPorts {
            baseline: MemoryBaselinePorts,
            store_revision: Mutex<u64>,
            advance_on_get: Mutex<bool>,
        }

        #[async_trait]
        impl KnowledgeEntryPort for UpsertOccPorts {
            async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
                let result = self.baseline.get_knowledge_entry(entry_id).await;
                if result.is_ok() {
                    let mut advance = self.advance_on_get.lock().expect("advance lock");
                    if *advance {
                        *self.store_revision.lock().expect("rev lock") = 2;
                        *advance = false;
                    }
                }
                result
            }

            async fn put_knowledge_entry(
                &self,
                entry: KnowledgeEntry,
                expected_base_revision: Option<u64>,
            ) -> SpokeResult<KnowledgeEntry> {
                let store_revision = *self.store_revision.lock().expect("rev lock");
                if let Some(expected) = expected_base_revision {
                    if store_revision != expected {
                        return spoke_reject(
                            SpokeRejectCode::StoredRevisionStale,
                            format!(
                                "Store revision {store_revision} does not match expected base {expected}"
                            ),
                            None,
                        );
                    }
                }
                self.baseline
                    .put_knowledge_entry(entry, expected_base_revision).await
            }
        }

        #[async_trait]
        impl RelationPort for UpsertOccPorts {
            async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
                self.baseline.get_relation(relation_id).await
            }
            async fn put_relation(
                &self,
                relation: Relation,
                expected_base_revision: Option<u64>,
            ) -> SpokeResult<Relation> {
                self.baseline.put_relation(relation, expected_base_revision).await
            }
        }
        #[async_trait]
        impl KnowledgeQueryPort for UpsertOccPorts {
            async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
                self.baseline.list_knowledge_entries(scope).await
            }
        }
        #[async_trait]
        impl ScopeQueryPort for UpsertOccPorts {
            async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
                self.baseline.list_timeline_events(scope).await
            }
        }
        #[async_trait]
        impl FindingPort for UpsertOccPorts {
            async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
                self.baseline.put_findings(findings).await
            }
        }
        #[async_trait]
        impl RuleQueryPort for UpsertOccPorts {
            async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
                self.baseline.list_rules(rule_refs).await
            }
        }
        #[async_trait]
        impl HostManifestPort for UpsertOccPorts {
            async fn get_host_capability_manifest(
                &self,
            ) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
                self.baseline.get_host_capability_manifest().await
            }

            async fn list_peer_host_capability_manifests(
                &self,
            ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
                self.baseline.list_peer_host_capability_manifests().await
            }
        }

        let ports = UpsertOccPorts {
            baseline,
            store_revision,
            advance_on_get,
        };

        let candidate = json!({
            "schema_version": 1,
            "entry_id": "kb_upsert_occ",
            "entry_type": "character",
            "canonical_name": "Raced",
            "status": "provisional",
            "revision": 1,
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_upsert(&ports, upsert_request(vec![candidate])));
        assert!(!result.is_ok());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::StoredRevisionStale);
        } else {
            panic!("expected OCC reject");
        }
    }

    #[test]
    fn orchestrate_relate_persists_relation() {
        let ports = MemoryBaselinePorts::new(MemoryStore::default());
        let rel = json!({
            "schema_version": 1,
            "relation_id": "rel_1",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_relate(&ports, relate_request(rel.clone())));
        assert!(result.is_ok());
        if let SpokeResult::Ok(RelateResponse::Variant0 { relation: got, .. }) = result {
            assert_eq!(got.relation_id, "rel_1");
            // Create path seeds revision 1 (adapter owns revision assignment).
            assert_eq!(got.revision, Some(1));
        } else {
            panic!("expected relate success");
        }
        let _ = relation(rel);
    }

    #[test]
    fn orchestrate_relate_passes_none_expected_base_revision_on_create() {
        let ports = MemoryBaselinePorts::new(MemoryStore::default());
        let rel = json!({
            "schema_version": 1,
            "relation_id": "rel_create_occ",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_relate(&ports, relate_request(rel)));
        assert!(result.is_ok());
    }

    #[test]
    fn orchestrate_relate_passes_stored_revision_as_expected_base_on_update() {
        let stored = relation(json!({
            "schema_version": 1,
            "relation_id": "rel_update_occ",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "revision": 4,
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.relations.insert(stored.relation_id.clone(), stored);
        let ports = MemoryBaselinePorts::new(store);

        let candidate = json!({
            "schema_version": 1,
            "relation_id": "rel_update_occ",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "revision": 4,
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_relate(&ports, relate_request(candidate)));
        assert!(result.is_ok());
        if let SpokeResult::Ok(RelateResponse::Variant0 { relation: got, .. }) = result {
            // Update bumps stored revision 4 -> 5.
            assert_eq!(got.revision, Some(5));
        } else {
            panic!("expected relate success");
        }
    }

    #[test]
    fn orchestrate_relate_rejects_update_when_candidate_revision_conflicts() {
        let stored = relation(json!({
            "schema_version": 1,
            "relation_id": "rel_conflict",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "revision": 2,
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.relations.insert(stored.relation_id.clone(), stored);
        let ports = MemoryBaselinePorts::new(store);

        // Candidate claims revision 7 while store holds 2 -> validator returns
        // REVISION_CONFLICT (candidate ahead of stored) before the put.
        let candidate = json!({
            "schema_version": 1,
            "relation_id": "rel_conflict",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "revision": 7,
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_relate(&ports, relate_request(candidate)));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::RevisionConflict);
        }
    }

    #[test]
    fn orchestrate_relate_rejects_concurrent_update_when_store_revision_advances() {
        let stored = relation(json!({
            "schema_version": 1,
            "relation_id": "rel_stale",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "revision": 5,
            "extensions": {}
        }));
        let baseline = MemoryBaselinePorts::with_entry(serde_json::from_value(json!({
            "schema_version": 1,
            "entry_id": "kb_placeholder",
            "entry_type": "character",
            "canonical_name": "Placeholder",
            "status": "provisional",
            "body": { "summary": "placeholder" },
            "extensions": {}
        })).expect("placeholder KE"));
        // Seed the relation into the baseline store directly.
        {
            let mut store = baseline.store.lock().expect("store lock");
            store.relations.insert(stored.relation_id.clone(), stored);
        }
        let store_revision = Mutex::new(5_u64);
        let advance_on_get = Mutex::new(true);

        struct RelateOccPorts {
            baseline: MemoryBaselinePorts,
            store_revision: Mutex<u64>,
            advance_on_get: Mutex<bool>,
        }

        #[async_trait]
        impl KnowledgeEntryPort for RelateOccPorts {
            async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
                self.baseline.get_knowledge_entry(entry_id).await
            }
            async fn put_knowledge_entry(
                &self,
                entry: KnowledgeEntry,
                expected_base_revision: Option<u64>,
            ) -> SpokeResult<KnowledgeEntry> {
                self.baseline
                    .put_knowledge_entry(entry, expected_base_revision).await
            }
        }
        #[async_trait]
        impl RelationPort for RelateOccPorts {
            async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
                let result = self.baseline.get_relation(relation_id).await;
                if result.is_ok() {
                    let mut advance = self.advance_on_get.lock().expect("advance lock");
                    if *advance {
                        *self.store_revision.lock().expect("rev lock") = 6;
                        *advance = false;
                    }
                }
                result
            }
            async fn put_relation(
                &self,
                relation: Relation,
                expected_base_revision: Option<u64>,
            ) -> SpokeResult<Relation> {
                let store_revision = *self.store_revision.lock().expect("rev lock");
                if let Some(expected) = expected_base_revision {
                    if store_revision != expected {
                        return spoke_reject(
                            SpokeRejectCode::StoredRevisionStale,
                            format!(
                                "Store revision {store_revision} does not match expected base {expected}"
                            ),
                            None,
                        );
                    }
                }
                self.baseline.put_relation(relation, expected_base_revision).await
            }
        }
        #[async_trait]
        impl KnowledgeQueryPort for RelateOccPorts {
            async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
                self.baseline.list_knowledge_entries(scope).await
            }
        }
        #[async_trait]
        impl ScopeQueryPort for RelateOccPorts {
            async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
                self.baseline.list_timeline_events(scope).await
            }
        }
        #[async_trait]
        impl FindingPort for RelateOccPorts {
            async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
                self.baseline.put_findings(findings).await
            }
        }
        #[async_trait]
        impl RuleQueryPort for RelateOccPorts {
            async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
                self.baseline.list_rules(rule_refs).await
            }
        }
        #[async_trait]
        impl HostManifestPort for RelateOccPorts {
            async fn get_host_capability_manifest(
                &self,
            ) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
                self.baseline.get_host_capability_manifest().await
            }
            async fn list_peer_host_capability_manifests(
                &self,
            ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
                self.baseline.list_peer_host_capability_manifests().await
            }
        }

        let ports = RelateOccPorts {
            baseline,
            store_revision,
            advance_on_get,
        };

        let candidate = json!({
            "schema_version": 1,
            "relation_id": "rel_stale",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "revision": 5,
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_relate(&ports, relate_request(candidate)));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::StoredRevisionStale);
        }
    }

    #[test]
    fn orchestrate_relate_propagates_relation_already_exists_when_create_races_existing_id() {
        // The create-path RelationAlreadyExists can only surface through a
        // read-then-put CAS race: the orchestrator's get_relation snapshot
        // missed a concurrently-inserted row, so validate routes to create and
        // the adapter rejects put_relation(existing, None). The orchestrator
        // must propagate it.
        let stored = relation(json!({
            "schema_version": 1,
            "relation_id": "rel_race",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "revision": 1,
            "extensions": {}
        }));
        let baseline = MemoryBaselinePorts::with_entry(serde_json::from_value(json!({
            "schema_version": 1,
            "entry_id": "kb_placeholder",
            "entry_type": "character",
            "canonical_name": "Placeholder",
            "status": "provisional",
            "body": { "summary": "placeholder" },
            "extensions": {}
        })).expect("placeholder KE"));
        {
            let mut store = baseline.store.lock().expect("store lock");
            store.relations.insert(stored.relation_id.clone(), stored);
        }

        struct RelateCreateRacePorts {
            baseline: MemoryBaselinePorts,
        }
        #[async_trait]
        impl KnowledgeEntryPort for RelateCreateRacePorts {
            async fn get_knowledge_entry(&self, entry_id: &str) -> SpokeResult<KnowledgeEntry> {
                self.baseline.get_knowledge_entry(entry_id).await
            }
            async fn put_knowledge_entry(
                &self,
                entry: KnowledgeEntry,
                expected_base_revision: Option<u64>,
            ) -> SpokeResult<KnowledgeEntry> {
                self.baseline
                    .put_knowledge_entry(entry, expected_base_revision).await
            }
        }
        #[async_trait]
        impl RelationPort for RelateCreateRacePorts {
            async fn get_relation(&self, relation_id: &str) -> SpokeResult<Relation> {
                // Stale snapshot: pretend the row is absent so validate routes to
                // create and the orchestrator passes expected_base_revision None.
                let mut details = Map::new();
                details.insert("relation_id".into(), json!(relation_id));
                spoke_reject(
                    SpokeRejectCode::RelationNotFound,
                    format!("Stale snapshot missed: {relation_id}"),
                    Some(details),
                )
            }
            async fn put_relation(
                &self,
                relation: Relation,
                expected_base_revision: Option<u64>,
            ) -> SpokeResult<Relation> {
                // Delegate to the real baseline OCC store, which still holds the
                // seeded relation and rejects create-when-exists.
                self.baseline.put_relation(relation, expected_base_revision).await
            }
        }
        #[async_trait]
        impl KnowledgeQueryPort for RelateCreateRacePorts {
            async fn list_knowledge_entries(&self, scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
                self.baseline.list_knowledge_entries(scope).await
            }
        }
        #[async_trait]
        impl ScopeQueryPort for RelateCreateRacePorts {
            async fn list_timeline_events(&self, scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
                self.baseline.list_timeline_events(scope).await
            }
        }
        #[async_trait]
        impl FindingPort for RelateCreateRacePorts {
            async fn put_findings(&self, findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
                self.baseline.put_findings(findings).await
            }
        }
        #[async_trait]
        impl RuleQueryPort for RelateCreateRacePorts {
            async fn list_rules(&self, rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
                self.baseline.list_rules(rule_refs).await
            }
        }
        #[async_trait]
        impl HostManifestPort for RelateCreateRacePorts {
            async fn get_host_capability_manifest(
                &self,
            ) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
                self.baseline.get_host_capability_manifest().await
            }
            async fn list_peer_host_capability_manifests(
                &self,
            ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
                self.baseline.list_peer_host_capability_manifests().await
            }
        }

        let ports = RelateCreateRacePorts { baseline };

        // Create candidate carries no revision so validate chooses create.
        let candidate = json!({
            "schema_version": 1,
            "relation_id": "rel_race",
            "relation_type": "related_to",
            "from_id": "kb_a",
            "to_id": "kb_b",
            "extensions": {}
        });

        let result = pollster::block_on(orchestrate_relate(&ports, relate_request(candidate)));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::RelationAlreadyExists);
        }
    }

    #[test]
    fn orchestrate_check_loads_scope_runs_checker_and_puts_findings() {
        let entry = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_check",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let event = timeline_event(json!({
            "schema_version": 1,
            "timeline_event_id": "te_1",
            "canonical_name": "Arrival",
            "extensions": {}
        }));
        let rule = rule(json!({
            "schema_version": 1,
            "rule_id": "rule_1",
            "canonical_name": "No orphans",
            "kind": "rule",
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.entries.insert(entry.entry_id.clone(), entry.clone());
        store.events.push(event.clone());
        store.rules.insert(rule.rule_id.clone(), rule.clone());
        let ports = MemoryBaselinePorts::new(store);

        let request = check_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_check"] },
            "rule_refs": ["rule_1"]
        }));
        let finding = finding(json!({
            "schema_version": 1,
            "finding_id": "f_1",
            "severity": "warning",
            "status": "open",
            "title": "Issue",
            "description": "Detected by mock checker",
            "target_entry_id": "kb_check",
            "extensions": {}
        }));

        let result = pollster::block_on(orchestrate_check(&ports, request.clone(), |input| {
            assert_eq!(input.entries.len(), 1);
            assert_eq!(input.entries[0].entry_id, "kb_check");
            assert_eq!(input.events.len(), 1);
            assert_eq!(input.rules.len(), 1);
            assert_eq!(input.rules[0].rule_id, "rule_1");
            spoke_ok(vec![finding.clone()])
        }));

        assert!(result.is_ok());
        if let SpokeResult::Ok(CheckResponse::Variant0 { findings, .. }) = result {
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0].finding_id, "f_1");
        } else {
            panic!("expected check success");
        }
        let _ = (entry, event, rule, request);
    }

    /// Served check keeps an explicitly present `[]` as a refinement that
    /// matches nothing: the request decode, the wire conversion into the typed
    /// Scope and the served filters must not widen it to an omitted wildcard.
    /// Covers all three Scope lists plus their non-empty form.
    #[test]
    fn orchestrate_check_preserves_explicit_empty_scope_refinements() {
        let entry = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_check_empty",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let event = timeline_event(json!({
            "schema_version": 1,
            "timeline_event_id": "te_empty",
            "canonical_name": "Arrival",
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.entries.insert(entry.entry_id.clone(), entry);
        store.events.push(event);
        let ports = MemoryBaselinePorts::new(store);

        let supplied = |scope: Value| -> (usize, usize) {
            let request = check_request(json!({ "scope": scope }));
            let mut seen = (0usize, 0usize);
            let result = pollster::block_on(orchestrate_check(&ports, request, |input| {
                seen = (input.entries.len(), input.events.len());
                spoke_ok(Vec::new())
            }));
            assert!(result.is_ok());
            seen
        };

        // Omitted lists are wildcards; present-empty matches nothing; a
        // non-empty list is the AND refinement.
        assert_eq!(supplied(json!({ "scope_id": "world_1" })), (1, 1));
        assert_eq!(
            supplied(json!({ "scope_id": "world_1", "entry_ids": [] })),
            (0, 1)
        );
        assert_eq!(
            supplied(json!({ "scope_id": "world_1", "entry_ids": ["kb_check_empty"] })),
            (1, 1)
        );
        assert_eq!(
            supplied(json!({ "scope_id": "world_1", "entry_types": [] })),
            (0, 1)
        );
        assert_eq!(
            supplied(json!({ "scope_id": "world_1", "entry_types": ["character"] })),
            (1, 1)
        );
        assert_eq!(
            supplied(json!({ "scope_id": "world_1", "timeline_event_ids": [] })),
            (1, 0)
        );
        assert_eq!(
            supplied(json!({ "scope_id": "world_1", "timeline_event_ids": ["te_empty"] })),
            (1, 1)
        );
    }

    /// An explicit `[]` never widens the authorization boundary: it blocks
    /// entries the viewpoint admits, and a non-empty refinement still cannot
    /// pull in an entry the disclosure predicate withholds.
    #[test]
    fn orchestrate_check_explicit_scope_refinements_keep_disclosure_precedence() {
        let ports = MemoryBaselinePorts::new(store_with_entries(viewpoint_entries()));

        let supplied = |scope: Value| -> Vec<String> {
            let request = check_request(json!({ "scope": scope }));
            let mut supplied = Vec::new();
            let result = pollster::block_on(orchestrate_check(&ports, request, |input| {
                supplied = sorted_entry_ids(&input.entries);
                spoke_ok(Vec::new())
            }));
            assert!(result.is_ok());
            supplied
        };

        // The viewpoint admits kb_mine; the explicit empty refinement matches nothing.
        assert!(supplied(json!({
            "scope_id": "world_1",
            "viewpoint": "kb_mira",
            "entry_ids": [],
        }))
        .is_empty());
        // The refinement names an owner-private holder, but the foreign
        // viewpoint withholds it.
        assert!(supplied(json!({
            "scope_id": "world_1",
            "viewpoint": "kb_rival",
            "entry_ids": ["kb_mine"],
        }))
        .is_empty());
        // A non-empty refinement intersects the authorized set.
        assert_eq!(
            supplied(json!({
                "scope_id": "world_1",
                "viewpoint": "kb_mira",
                "entry_ids": ["kb_mine", "kb_theirs"],
            })),
            ["kb_mine"]
        );
    }

    /// The assemble request carries its own generated Scope copy; the served
    /// packet builder must observe the same present-empty semantics.
    #[test]
    fn orchestrate_assemble_preserves_explicit_empty_entry_refinement() {
        let entry = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_assemble_empty",
            "entry_type": "character",
            "canonical_name": "Assemble Hero",
            "status": "provisional",
            "body": { "summary": "Context snippet" },
            "extensions": {}
        }));
        let ports = MemoryBaselinePorts::with_entry(entry);

        let packet_ids = |scope: Value| -> Vec<String> {
            let request = assemble_request(json!({ "scope": scope }));
            match pollster::block_on(orchestrate_assemble(
                &ports,
                request,
                AssembleCapabilities::default(),
                None,
            )) {
                SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) => packet
                    .entries
                    .iter()
                    .map(|entry| entry.entry_id.clone())
                    .collect(),
                SpokeResult::Ok(_) | SpokeResult::Reject(_) => {
                    panic!("expected assemble success")
                }
            }
        };

        assert_eq!(
            packet_ids(json!({ "scope_id": "world_1" })),
            ["kb_assemble_empty"]
        );
        assert!(packet_ids(json!({ "scope_id": "world_1", "entry_ids": [] })).is_empty());
        assert_eq!(
            packet_ids(json!({ "scope_id": "world_1", "entry_ids": ["kb_assemble_empty"] })),
            ["kb_assemble_empty"]
        );
    }

    #[test]
    fn orchestrate_check_lets_embedded_rules_win_by_rule_id_over_refs() {
        let entry = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_check_merge",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let stored_rule = rule(json!({
            "schema_version": 1,
            "rule_id": "rule_shared",
            "canonical_name": "Stored rule",
            "kind": "rule",
            "statement": "from-store",
            "extensions": {}
        }));
        let other_stored = rule(json!({
            "schema_version": 1,
            "rule_id": "rule_other",
            "canonical_name": "Other stored",
            "kind": "rule",
            "statement": "keep-me",
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.entries.insert(entry.entry_id.clone(), entry);
        store.rules.insert(stored_rule.rule_id.clone(), stored_rule);
        store
            .rules
            .insert(other_stored.rule_id.clone(), other_stored.clone());
        let ports = MemoryBaselinePorts::new(store);

        let embedded_override = json!({
            "schema_version": 1,
            "rule_id": "rule_shared",
            "canonical_name": "Embedded wins",
            "kind": "rule",
            "statement": "from-embed",
            "extensions": {}
        });
        let embedded_new = json!({
            "schema_version": 1,
            "rule_id": "rule_new",
            "canonical_name": "New embed",
            "kind": "rule",
            "statement": "append-me",
            "extensions": {}
        });

        let request = check_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_check_merge"] },
            "rule_refs": ["rule_shared", "rule_other"],
            "rules": [embedded_override, embedded_new]
        }));

        let result = pollster::block_on(orchestrate_check(&ports, request, |input| {
            assert_eq!(input.rules.len(), 3);
            assert_eq!(input.rules[0].rule_id, "rule_shared");
            assert_eq!(input.rules[0].canonical_name.as_str(), "Embedded wins");
            assert_eq!(
                input.rules[0].statement.as_deref(),
                Some("from-embed")
            );
            assert_eq!(input.rules[1].rule_id, "rule_other");
            assert_eq!(input.rules[1].statement.as_deref(), Some("keep-me"));
            assert_eq!(input.rules[2].rule_id, "rule_new");
            assert_eq!(input.rules[2].statement.as_deref(), Some("append-me"));
            spoke_ok(vec![])
        }));

        assert!(result.is_ok());
        let _ = other_stored;
    }

    #[test]
    fn orchestrate_assemble_builds_packet_from_scoped_knowledge_entries() {
        let entry = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_assemble",
            "entry_type": "character",
            "canonical_name": "Assemble Hero",
            "status": "provisional",
            "body": { "summary": "Context snippet" },
            "extensions": {}
        }));
        let ports = MemoryBaselinePorts::with_entry(entry);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_assemble"] },
            "max_entries": 10
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));
        assert!(result.is_ok());
        if let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result {
            assert_eq!(packet.packet_id, "assemble:world_1");
            assert_eq!(packet.entries.len(), 1);
            assert_eq!(packet.entries[0].canonical_name.as_str(), "Assemble Hero");
            assert_eq!(packet.entries[0].snippet.as_deref(), Some("Context snippet"));
        } else {
            panic!("expected assemble success");
        }
    }

    #[test]
    fn orchestrate_project_validates_then_calls_computable_port() {
        let ports = MemoryComputablePorts::new(MemoryBaselinePorts::new(MemoryStore::default()));
        let request = project_request(json!({
            "session_id": "sess_1",
            "entry_id": "kb_1",
            "state": { "tide_level": 2.4 }
        }));

        let result = pollster::block_on(orchestrate_project(&ports, request));
        assert!(result.is_ok());
        if let SpokeResult::Ok(ProjectResponse::Variant0 {
            session_id,
            entry_id,
            computable,
            ..
        }) = result
        {
            assert_eq!(session_id, "sess_1");
            assert_eq!(entry_id, "kb_1");
            assert_eq!(computable.get("tide_level"), Some(&json!(2.4)));
            assert_eq!(computable.get("projected"), Some(&json!(true)));
        } else {
            panic!("expected project success");
        }
        assert_eq!(ports.projected.lock().expect("projected lock").len(), 1);
    }

    #[test]
    fn orchestrate_compute_validates_then_calls_computable_port() {
        let ports = MemoryComputablePorts::new(MemoryBaselinePorts::new(MemoryStore::default()));
        let request = compute_request(json!({
            "session_id": "sess_1",
            "entry_id": "kb_1",
            "computable": { "tide_level": 3.1 },
            "settle": true
        }));

        let result = pollster::block_on(orchestrate_compute(&ports, request));
        assert!(result.is_ok());
        if let SpokeResult::Ok(ComputeResponse::Variant0 {
            session_id,
            entry_id,
            computable,
            state,
            ..
        }) = result
        {
            assert_eq!(session_id, "sess_1");
            assert_eq!(entry_id, "kb_1");
            assert_eq!(computable.get("tide_level"), Some(&json!(3.1)));
            assert_eq!(state.get("tide_level"), Some(&json!(3.1)));
        } else {
            panic!("expected compute success");
        }
        assert_eq!(ports.computed.lock().expect("computed lock").len(), 1);
    }

    #[test]
    fn orchestrate_fork_check_uses_fork_timeline_port() {
        let entry = ke(json!({
            "schema_version": 1,
            "entry_id": "kb_fork",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "provisional",
            "body": { "summary": "Protagonist" },
            "extensions": {}
        }));
        let on_fork = timeline_event(json!({
            "schema_version": 1,
            "timeline_event_id": "te_fork",
            "canonical_name": "On branch",
            "fork_id": "fork_a",
            "extensions": {}
        }));
        let other_fork = timeline_event(json!({
            "schema_version": 1,
            "timeline_event_id": "te_other",
            "canonical_name": "Other branch",
            "fork_id": "fork_b",
            "extensions": {}
        }));
        let mut store = MemoryStore::default();
        store.entries.insert(entry.entry_id.clone(), entry);
        store.events.push(on_fork.clone());
        store.events.push(other_fork);
        let ports = MemoryForkPorts::new(MemoryBaselinePorts::new(store));

        let request = check_request(json!({
            "scope": {
                "scope_id": "world_1",
                "entry_ids": ["kb_fork"],
                "fork_id": "fork_a"
            }
        }));
        let finding = finding(json!({
            "schema_version": 1,
            "finding_id": "f_fork",
            "severity": "warning",
            "status": "open",
            "title": "Issue",
            "description": "Detected by mock checker",
            "extensions": {}
        }));

        let result = pollster::block_on(orchestrate_fork_check(&ports, request, |input| {
            assert_eq!(input.entries.len(), 1);
            assert_eq!(input.events.len(), 1);
            assert_eq!(input.events[0].timeline_event_id, "te_fork");
            spoke_ok(vec![finding.clone()])
        }));

        assert!(result.is_ok());
        assert_eq!(ports.fork_list_calls.lock().expect("fork list lock").len(), 1);
        let _ = on_fork;
    }

    #[test]
    fn returns_capability_port_missing_when_project_absent() {
        let ports = MissingComputablePorts {
            baseline: MemoryBaselinePorts::new(MemoryStore::default()),
        };
        let request = project_request(json!({
            "session_id": "sess_1",
            "entry_id": "kb_1",
            "state": {}
        }));

        let result = pollster::block_on(orchestrate_project(&ports, request));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::CapabilityPortMissing);
        }
    }

    #[test]
    fn returns_capability_port_missing_when_fork_timeline_absent() {
        let ports = MissingForkPorts {
            baseline: MemoryBaselinePorts::new(MemoryStore::default()),
        };
        let request = check_request(json!({
            "scope": { "scope_id": "world_1", "fork_id": "fork_a" }
        }));

        let result = pollster::block_on(orchestrate_fork_check(&ports, request, |_| spoke_ok(Vec::new())));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::CapabilityPortMissing);
        }
    }

    /// Shared entry plus one holder-private entry per holder.
    fn viewpoint_entries() -> Vec<KnowledgeEntry> {
        vec![
            ke(json!({
                "schema_version": 1,
                "entry_id": "kb_shared",
                "entry_type": "character",
                "canonical_name": "Shared Note",
                "status": "confirmed",
                "body": { "summary": "Shared" },
                "extensions": {}
            })),
            ke(json!({
                "schema_version": 1,
                "entry_id": "kb_mine",
                "entry_type": "character",
                "canonical_name": "Mira Note",
                "status": "confirmed",
                "body": { "summary": "Mira private" },
                "owner": "kb_mira",
                "disclosure": "owner-private",
                "extensions": {}
            })),
            ke(json!({
                "schema_version": 1,
                "entry_id": "kb_theirs",
                "entry_type": "character",
                "canonical_name": "Rival Note",
                "status": "confirmed",
                "body": { "summary": "Rival private" },
                "owner": "kb_rival",
                "disclosure": "owner-private",
                "extensions": {}
            })),
        ]
    }

    fn store_with_entries(entries: Vec<KnowledgeEntry>) -> MemoryStore {
        let mut store = MemoryStore::default();
        for entry in entries {
            store.entries.insert(entry.entry_id.clone(), entry);
        }
        store
    }

    /// Port reads return an unordered map; sort so assertions observe the visibility
    /// boundary rather than HashMap iteration order.
    fn sorted_entry_ids(entries: &[KnowledgeEntry]) -> Vec<String> {
        let mut entry_ids: Vec<String> =
            entries.iter().map(|entry| entry.entry_id.clone()).collect();
        entry_ids.sort();
        entry_ids
    }

    #[test]
    fn ownership_viewpoint_check_supplies_shared_and_own_private_entries() {
        let ports = MemoryBaselinePorts::new(store_with_entries(viewpoint_entries()));
        let request = check_request(json!({
            "scope": { "scope_id": "world_1", "viewpoint": "kb_mira" }
        }));
        let mut supplied: Vec<String> = Vec::new();

        let result = pollster::block_on(orchestrate_check(&ports, request, |input| {
            supplied = sorted_entry_ids(&input.entries);
            spoke_ok(Vec::new())
        }));

        assert!(result.is_ok());
        assert_eq!(supplied, ["kb_mine", "kb_shared"]);
    }

    #[test]
    fn ownership_viewpoint_check_withholds_owner_private_entries_without_viewpoint() {
        let ports = MemoryBaselinePorts::new(store_with_entries(viewpoint_entries()));
        let request = check_request(json!({
            "scope": { "scope_id": "world_1" }
        }));
        let mut supplied: Vec<String> = Vec::new();

        let result = pollster::block_on(orchestrate_check(&ports, request, |input| {
            supplied = sorted_entry_ids(&input.entries);
            spoke_ok(Vec::new())
        }));

        assert!(result.is_ok());
        assert_eq!(supplied, ["kb_shared"]);
    }

    #[test]
    fn ownership_viewpoint_assemble_packs_only_entries_visible_to_scope_viewpoint() {
        let ports = MemoryBaselinePorts::new(store_with_entries(viewpoint_entries()));
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "viewpoint": "kb_mira" }
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));
        assert!(result.is_ok());
        if let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result {
            let mut entry_ids: Vec<String> = packet
                .entries
                .iter()
                .map(|entry| entry.entry_id.clone())
                .collect();
            entry_ids.sort();
            assert_eq!(entry_ids, ["kb_mine", "kb_shared"]);
        } else {
            panic!("expected assemble success");
        }
    }

    #[test]
    fn ownership_viewpoint_assemble_swaps_private_entry_for_foreign_viewpoint() {
        let ports = MemoryBaselinePorts::new(store_with_entries(viewpoint_entries()));
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "viewpoint": "kb_rival" }
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));
        assert!(result.is_ok());
        if let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result {
            let mut entry_ids: Vec<String> = packet
                .entries
                .iter()
                .map(|entry| entry.entry_id.clone())
                .collect();
            entry_ids.sort();
            assert_eq!(entry_ids, ["kb_shared", "kb_theirs"]);
        } else {
            panic!("expected assemble success");
        }
    }

    #[test]
    fn ownership_viewpoint_fork_check_filters_scoped_entries() {
        let ports = MemoryForkPorts::new(MemoryBaselinePorts::new(store_with_entries(
            viewpoint_entries(),
        )));
        let request = check_request(json!({
            "scope": { "scope_id": "world_1", "viewpoint": "kb_mira", "fork_id": "fork_a" }
        }));
        let mut supplied: Vec<String> = Vec::new();

        let result = pollster::block_on(orchestrate_fork_check(&ports, request, |input| {
            supplied = sorted_entry_ids(&input.entries);
            spoke_ok(Vec::new())
        }));

        assert!(result.is_ok());
        assert_eq!(supplied, ["kb_mine", "kb_shared"]);
        assert_eq!(ports.fork_list_calls.lock().expect("fork list lock").len(), 1);
    }

    #[test]
    fn ownership_viewpoint_fork_assemble_packs_only_visible_entries() {
        let ports = MemoryForkPorts::new(MemoryBaselinePorts::new(store_with_entries(
            viewpoint_entries(),
        )));
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "viewpoint": "kb_mira", "fork_id": "fork_a" }
        }));

        let result = pollster::block_on(orchestrate_fork_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));
        assert!(result.is_ok());
        if let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result {
            let mut entry_ids: Vec<String> = packet
                .entries
                .iter()
                .map(|entry| entry.entry_id.clone())
                .collect();
            entry_ids.sort();
            assert_eq!(entry_ids, ["kb_mine", "kb_shared"]);
        } else {
            panic!("expected assemble success");
        }
        assert_eq!(ports.fork_list_calls.lock().expect("fork list lock").len(), 1);
    }

    trait ExpectOkEntry {
        fn expect_ok_entry(self, context: &str) -> KnowledgeEntry;
    }

    impl ExpectOkEntry for SpokeResult<KnowledgeEntry> {
        fn expect_ok_entry(self, context: &str) -> KnowledgeEntry {
            match self {
                SpokeResult::Ok(entry) => entry,
                SpokeResult::Reject(reject) => panic!("{context}: {reject:?}"),
            }
        }
    }


    struct FirstInputPolicy;

    impl crate::CurrentViewPolicy for FirstInputPolicy {
        fn select(&self, assessments: &[&spoke_schemas::data::cognition::LineageCognitionRecord]) -> Option<String> {
            assessments.first().map(|record| match record {
                spoke_schemas::data::cognition::LineageCognitionRecord::BeliefRecordWithLineage(record) => {
                    record.record_id.as_str().to_owned()
                }
                spoke_schemas::data::cognition::LineageCognitionRecord::EpistemicAssessmentWithLineage(record) => {
                    record.record_id.as_str().to_owned()
                }
                spoke_schemas::data::cognition::LineageCognitionRecord::PerceptionRecordWithLineage(record) => {
                    record.record_id.as_str().to_owned()
                }
            })
        }
    }

    fn cognition_assembly_entry() -> KnowledgeEntry {
        ke(json!({
            "schema_version": 1,
            "entry_id": "kb_mira",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "confirmed",
            "owner": "kb_mira",
            "disclosure": "owner-private",
            "body": { "summary": "Protagonist" },
            "extensions": {},
            "modules": {
                "cognition": {
                    "records": [{
                        "kind": "belief",
                        "record_id": "rec_assemble",
                        "holder": {
                            "kind": "knowledge_entry",
                            "namespace": "world_a",
                            "id": "kb_mira"
                        },
                        "target": {
                            "carrier": {
                                "kind": "knowledge_entry",
                                "namespace": "world_a",
                                "id": "kb_box"
                            },
                            "target_id": "t_marble",
                            "kind": "proposition",
                            "text": "Mira hides the marble"
                        },
                        "assessor": {
                            "kind": "principal",
                            "namespace": "world_a",
                            "id": "assessor_self"
                        },
                        "assessor_role": "holder_self_report",
                        "basis": {
                            "kind": "evidence",
                            "evidence": [{
                                "kind": "knowledge_entry",
                                "namespace": "world_a",
                                "id": "kb_box"
                            }]
                        },
                        "assessment_context": {
                            "context_id": "ctx_main",
                            "fork_id": "fork_alpha"
                        },
                        "effective_at": "2026-07-23T09:00:00Z",
                        "assessed_at": "2026-07-23T09:05:00Z",
                        "view": "current",
                        "order": 1,
                        "q": {
                            "value": 0.9,
                            "assertion": "belief_attribution",
                            "method": "direct_report",
                            "calibration": "uncalibrated"
                        },
                        "extensions": {}
                    }],
                    "world_facts": [],
                    "extensions": {}
                }
            }
        }))
    }

    fn cognition_assembly_request(viewpoint: &str, fork_id: Option<&str>) -> AssembleRequest {
        let mut scope = json!({
            "scope_id": "world_1",
            "viewpoint": viewpoint,
            "cognition": {
                "view": "current",
                "filter": {
                    "holder": {
                        "kind": "knowledge_entry",
                        "namespace": "world_a",
                        "id": "kb_mira"
                    }
                },
                "selection_policy": {
                    "policy_id": "pol_t2_first_input",
                    "policy_version": "v1"
                }
            }
        });
        if let Some(fork_id) = fork_id {
            if let Some(object) = scope.as_object_mut() {
                object.insert("fork_id".into(), json!(fork_id));
            }
        }
        assemble_request(json!({ "scope": scope }))
    }

    #[test]
    fn cognition_assemble_withholds_private_records_from_foreign_viewpoint() {
        let ports = MemoryBaselinePorts::with_entry(cognition_assembly_entry());
        let request = cognition_assembly_request("kb_rival", None);

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            Some(&FirstInputPolicy),
        ));

        match result {
            SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) => {
                let projection = packet.cognition.expect("selection produces a projection");
                assert!(projection.items.is_empty());
            }
            _ => panic!("expected assemble success"),
        }
    }

    #[test]
    fn cognition_assemble_projects_authorized_current_records_with_trace() {
        let ports = MemoryBaselinePorts::with_entry(cognition_assembly_entry());
        let request = cognition_assembly_request("kb_mira", None);

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            Some(&FirstInputPolicy),
        ));

        match result {
            SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) => {
                let projection = packet.cognition.expect("authorized projection");
                assert_eq!(projection.items.len(), 1);
                let item = &projection.items[0];
                assert_eq!(item.holder.id.as_str(), "kb_mira");
                assert_eq!(item.target.carrier.id.as_str(), "kb_box");
                assert_eq!(item.assessment_context.context_id.as_str(), "ctx_main");
                let selection = item.selection.as_ref().expect("current view trace");
                assert_eq!(selection.selected_record_id.as_str(), "rec_assemble");
                assert_eq!(selection.policy.policy_id.as_str(), "pol_t2_first_input");
                assert_eq!(
                    selection
                        .input_record_ids
                        .iter()
                        .map(|record_id| record_id.as_str())
                        .collect::<Vec<_>>(),
                    ["rec_assemble"]
                );
                // Slim packet entries are unchanged by the derivative projection.
                assert_eq!(packet.entries.len(), 1);
                assert_eq!(packet.entries[0].entry_id, "kb_mira");
                assert_eq!(packet.entries[0].snippet.as_deref(), Some("Protagonist"));
            }
            _ => panic!("expected assemble success"),
        }
    }

    #[test]
    fn cognition_fork_assemble_uses_authorized_records_and_baseline_scope() {
        let ports = MemoryForkPorts::new(MemoryBaselinePorts::with_entry(
            cognition_assembly_entry(),
        ));
        let request = cognition_assembly_request("kb_mira", Some("fork_a"));

        let result = pollster::block_on(orchestrate_fork_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            Some(&FirstInputPolicy),
        ));

        match result {
            SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) => {
                let projection = packet.cognition.expect("authorized projection");
                assert_eq!(projection.items.len(), 1);
            }
            _ => panic!("expected fork assemble success"),
        }
        let fork_calls = ports.fork_list_calls.lock().expect("fork calls");
        assert_eq!(fork_calls.len(), 1);
        assert!(fork_calls[0].cognition.is_none());
    }

    #[test]
    fn cognition_assemble_requires_policy_for_current_view() {
        let ports = MemoryBaselinePorts::with_entry(cognition_assembly_entry());
        let request = cognition_assembly_request("kb_mira", None);

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
            }
            _ => panic!("expected policy-required reject"),
        }
    }

    #[test]
    fn cognition_assemble_baseline_packet_has_no_projection() {
        let ports = MemoryBaselinePorts::with_entry(cognition_assembly_entry());
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "viewpoint": "kb_mira" }
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        match result {
            SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) => {
                assert!(packet.cognition.is_none());
            }
            _ => panic!("expected assemble success"),
        }
    }

    #[test]
    fn closed_request_decode_rejects_unknown_cognition_predicate() {
        let unknown = json!({
            "scope": {
                "scope_id": "world_1",
                "viewpoint": "kb_mira",
                "cognition": {
                    "view": "current",
                    "filter": { "q_min": 0.5 },
                    "selection_policy": { "policy_id": "pol_t2", "policy_version": "v1" }
                }
            }
        });

        assert!(
            serde_json::from_value::<AssembleRequest>(unknown.clone()).is_err(),
            "unknown cognition predicate must fail request decode, not be stripped"
        );
        assert!(
            serde_json::from_value::<CheckRequest>(unknown).is_err(),
            "unknown cognition predicate must fail request decode, not be stripped"
        );

        let valid: CheckRequest = serde_json::from_value(json!({
            "scope": {
                "scope_id": "world_1",
                "viewpoint": "kb_mira",
                "cognition": {
                    "view": "current",
                    "filter": { "q": { "min": 0.2, "max": 0.8 } },
                    "selection_policy": { "policy_id": "pol_t2", "policy_version": "v1" }
                }
            }
        }))
        .expect("known cognition predicate decodes");

        match valid.scope.cognition.expect("selection retained") {
            spoke_schemas::check_request::CognitionSelection::Current { filter, .. } => {
                let q = filter.q.expect("q range retained");
                assert_eq!(q.min, Some(0.2));
                assert_eq!(q.max, Some(0.8));
            }
            other => panic!("unexpected selection variant: {other:?}"),
        }
    }

    fn cognition_check_entry(entry_id: &str, record_id: &str) -> KnowledgeEntry {
        ke(json!({
            "schema_version": 1,
            "entry_id": entry_id,
            "entry_type": "character",
            "canonical_name": entry_id,
            "status": "confirmed",
            "body": {},
            "extensions": {},
            "modules": {
                "cognition": {
                    "records": [{
                        "kind": "belief",
                        "record_id": record_id,
                        "holder": { "kind": "knowledge_entry", "namespace": "world_a", "id": entry_id },
                        "target": {
                            "carrier": { "kind": "knowledge_entry", "namespace": "world_a", "id": "kb_box" },
                            "target_id": "t_marble",
                            "kind": "proposition",
                            "text": "Mira hides the marble"
                        },
                        "assessor": { "kind": "principal", "namespace": "world_a", "id": "assessor_self" },
                        "assessor_role": "holder_self_report",
                        "basis": {
                            "kind": "evidence",
                            "evidence": [{ "kind": "knowledge_entry", "namespace": "world_a", "id": "kb_box" }]
                        },
                        "assessment_context": { "context_id": "ctx_main", "fork_id": "fork_alpha" },
                        "effective_at": "2026-07-23T09:00:00Z",
                        "assessed_at": "2026-07-23T09:05:00Z",
                        "view": "current",
                        "order": 1,
                        "q": {
                            "value": 0.9,
                            "assertion": "belief_attribution",
                            "method": "direct_report",
                            "calibration": "uncalibrated"
                        },
                        "extensions": {}
                    }],
                    "world_facts": [],
                    "extensions": {}
                }
            }
        }))
    }

    #[test]
    fn cognition_check_filters_overbroad_entries_before_checker() {
        let ports = MemoryBaselinePorts::with_entries(vec![
            cognition_check_entry("kb_mira", "rec_mira"),
            cognition_check_entry("kb_theo", "rec_theo"),
        ]);
        let request = check_request(json!({
            "scope": {
                "scope_id": "world_1",
                "cognition": {
                    "view": "current",
                    "filter": {
                        "holder": { "kind": "knowledge_entry", "namespace": "world_a", "id": "kb_theo" }
                    },
                    "selection_policy": { "policy_id": "pol_t2", "policy_version": "v1" }
                }
            }
        }));
        let mut checker_entry_ids: Vec<String> = Vec::new();
        let result = pollster::block_on(orchestrate_check(&ports, request, |input| {
            checker_entry_ids = input
                .entries
                .iter()
                .map(|entry| entry.entry_id.as_str().to_owned())
                .collect();
            spoke_ok(Vec::<Finding>::new())
        }));

        assert!(result.is_ok(), "scoped check must succeed: {result:?}");
        assert_eq!(checker_entry_ids, vec!["kb_theo".to_owned()]);
        let store = ports.store.lock().expect("store lock");
        assert_eq!(store.findings_put_calls, 1);
        assert!(store.findings.is_empty());
    }

    #[test]
    fn cognition_fork_check_rejects_unavailable_view_before_ports() {
        let ports = MemoryForkPorts::new(MemoryBaselinePorts::with_entry(cognition_assembly_entry()));
        let request = check_request(json!({
            "scope": {
                "scope_id": "world_1",
                "fork_id": "fork_a",
                "cognition": { "view": "recorded_at", "filter": {} }
            }
        }));

        let result = pollster::block_on(orchestrate_fork_check(&ports, request, |_input| {
            spoke_ok(Vec::<Finding>::new())
        }));

        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
                let details = reject.details.expect("unsupported requirement details");
                assert_eq!(
                    details.get("reason").and_then(Value::as_str),
                    Some("unsupported_cognition_requirement")
                );
                assert_eq!(
                    details.get("field").and_then(Value::as_str),
                    Some("scope.cognition.view")
                );
            }
            SpokeResult::Ok(_) => panic!("unavailable recorded_at view must reject"),
        }
        assert!(ports.fork_list_calls.lock().expect("fork calls").is_empty());
        let store = ports.baseline.store.lock().expect("store lock");
        assert_eq!(store.knowledge_entry_list_calls, 0);
        assert_eq!(store.timeline_list_calls, 0);
        assert_eq!(store.findings_put_calls, 0);
    }


    use crate::cognition::CurrentViewPolicy;
    use crate::result::SpokeReject;
    use spoke_schemas::data::cognition::LineageCognitionRecord as VectorRecord;
    use std::path::Path;

    fn load_assembly_vectors() -> Vec<Value> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/cognition/assembly-vectors.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let document: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()));
        document
            .get("vectors")
            .and_then(Value::as_array)
            .expect("assembly-vectors.json must carry a vectors array")
            .clone()
    }

    struct VectorPolicy {
        selects_first: bool,
        fixed: Option<String>,
    }

    impl CurrentViewPolicy for VectorPolicy {
        fn select(&self, assessments: &[&VectorRecord]) -> Option<String> {
            if !self.selects_first {
                return self.fixed.clone();
            }
            assessments.first().map(|record| match record {
                VectorRecord::BeliefRecordWithLineage(record) => record.record_id.to_string(),
                VectorRecord::EpistemicAssessmentWithLineage(record) => record.record_id.to_string(),
                VectorRecord::PerceptionRecordWithLineage(record) => record.record_id.to_string(),
            })
        }
    }

    fn vector_policy(vector: &Value) -> Option<VectorPolicy> {
        match vector.get("policy_selects") {
            Some(Value::String(value)) if value == "first_input" => Some(VectorPolicy {
                selects_first: true,
                fixed: None,
            }),
            Some(Value::String(value)) => Some(VectorPolicy {
                selects_first: false,
                fixed: Some(value.clone()),
            }),
            _ => None,
        }
    }

    fn vector_calls(store: &MemoryStore, checker_calls: usize) -> Value {
        json!({
            "listKnowledgeEntries": store.knowledge_entry_list_calls,
            "listTimelineEvents": store.timeline_list_calls,
            "listRules": store.rule_list_calls,
            "putFindings": store.findings_put_calls,
            "checker": checker_calls,
        })
    }

    fn reference_tuple(reference: &Value) -> Value {
        json!([
            reference["kind"],
            reference["namespace"],
            reference["id"],
        ])
    }

    /// Wire-level summary so the assertion is independent of generated
    /// per-module Rust re-declarations of the cognition family.
    fn cognition_summary(cognition: &Value) -> Value {
        let items: Vec<Value> = cognition
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|item| {
                let holder = &item["holder"];
                let target = &item["target"];
                let carrier = &target["carrier"];
                let context = &item["assessment_context"];
                let selection = item.get("selection");
                json!({
                    "presence": item["presence"],
                    "holder": reference_tuple(holder),
                    "target": [
                        reference_tuple(carrier),
                        target["kind"],
                        target["target_id"],
                    ],
                    "context": [
                        context["context_id"],
                        context.get("fork_id").cloned().unwrap_or(Value::Null),
                    ],
                    "assessments": item["assessments"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|record| record["record_id"].clone())
                        .collect::<Vec<_>>(),
                    "selected": selection
                        .map(|selection| selection["selected_record_id"].clone())
                        .unwrap_or(Value::Null),
                    "policy": selection
                        .map(|selection| json!([
                            selection["policy"]["policy_id"],
                            selection["policy"]["policy_version"],
                        ]))
                        .unwrap_or(Value::Null),
                    "input_record_ids": selection
                        .map(|selection| selection["input_record_ids"].clone())
                        .unwrap_or(Value::Null),
                })
            })
            .collect();
        json!({ "view": cognition["view"], "items": items })
    }

    fn vector_carrier_records(entries: &[KnowledgeEntry]) -> Vec<Value> {
        entries
            .iter()
            .flat_map(|entry| {
                entry
                    .modules
                    .iter()
                    .filter(|(key, _)| key.as_str() == "cognition")
                    .filter_map(|(_, value)| match value {
                        spoke_schemas::knowledge_entry::KnowledgeEntryModulesValue::Object(map) => {
                            map.get("records").and_then(Value::as_array).cloned()
                        }
                        spoke_schemas::knowledge_entry::KnowledgeEntryModulesValue::Array(_) => None,
                    })
                    .flatten()
            })
            .collect()
    }

    fn assert_vector_error(reject: &SpokeReject, expected: &Value, id: &str) {
        assert_eq!(
            reject.code.as_str(),
            expected["code"].as_str().expect("expected error code"),
            "vector {id} reject code"
        );
        let details = reject.details.clone().unwrap_or_default();
        if let Some(reason) = expected.get("reason").and_then(Value::as_str) {
            assert_eq!(
                details.get("reason").and_then(Value::as_str),
                Some(reason),
                "vector {id} reject reason"
            );
        }
        if let Some(field) = expected.get("field").and_then(Value::as_str) {
            assert_eq!(
                details.get("field").and_then(Value::as_str),
                Some(field),
                "vector {id} reject field"
            );
        }
    }

    fn vector_entries(vector: &Value) -> Vec<KnowledgeEntry> {
        vector
            .get("entries")
            .and_then(Value::as_array)
            .expect("vector entries")
            .iter()
            .map(|entry| {
                serde_json::from_value::<KnowledgeEntry>(entry.clone())
                    .expect("vector entry deserializes")
            })
            .collect()
    }

    fn run_assembly_vector(vector: &Value) {
        let id = vector.get("id").and_then(Value::as_str).expect("vector id");
        let expected = vector.get("expected").expect("vector expected");
        let expected_calls = vector.get("expected_calls").expect("vector calls");
        let entries = vector_entries(vector);
        let scope = vector.get("scope").cloned().expect("vector scope");
        let ports = MemoryBaselinePorts::with_entries(entries.clone());
        let operation = vector
            .get("operation")
            .and_then(Value::as_str)
            .expect("vector operation");

        if operation == "check" {
            let request = check_request(json!({ "scope": scope }));
            let mut checker_calls = 0_usize;
            let mut checker_entry_ids: Vec<String> = Vec::new();
            let result = pollster::block_on(orchestrate_check(&ports, request, |input| {
                checker_calls += 1;
                checker_entry_ids.extend(
                    input
                        .entries
                        .iter()
                        .map(|entry| entry.entry_id.as_str().to_owned()),
                );
                spoke_ok(Vec::new())
            }));

            let calls = {
                let store = ports.store.lock().expect("store lock");
                vector_calls(&store, checker_calls)
            };
            assert_eq!(calls, *expected_calls, "vector {id} call boundary");

            if let Some(error) = expected.get("error") {
                match result {
                    SpokeResult::Reject(reject) => assert_vector_error(&reject, error, id),
                    SpokeResult::Ok(_) => panic!("vector {id} must reject"),
                }
                return;
            }

            let response = match result {
                SpokeResult::Ok(response) => response,
                SpokeResult::Reject(reject) => panic!("vector {id} rejected: {reject:?}"),
            };
            let wire = serde_json::to_value(&response).expect("check response serializes");
            let expected_entry_ids: Vec<&str> = expected["checker_entry_ids"]
                .as_array()
                .expect("checker entry ids")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            assert_eq!(
                checker_entry_ids,
                expected_entry_ids
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect::<Vec<_>>(),
                "vector {id} checker entry ids"
            );
            let persisted = expected["findings_persisted"].as_u64().unwrap_or(0) as usize;
            assert_eq!(
                wire["findings"].as_array().map_or(0, Vec::len),
                persisted,
                "vector {id} persisted findings"
            );
            return;
        }

        let mut request_wire = json!({ "scope": scope });
        if let Some(max_entries) = vector.get("max_entries") {
            request_wire["max_entries"] = max_entries.clone();
        }
        let request = assemble_request(request_wire);
        let policy = vector_policy(vector);
        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            policy
                .as_ref()
                .map(|policy| policy as &(dyn CurrentViewPolicy + Send + Sync)),
        ));

        let calls = {
            let store = ports.store.lock().expect("store lock");
            vector_calls(&store, 0)
        };
        assert_eq!(calls, *expected_calls, "vector {id} call boundary");

        if let Some(error) = expected.get("error") {
            match result {
                SpokeResult::Reject(reject) => assert_vector_error(&reject, error, id),
                SpokeResult::Ok(_) => panic!("vector {id} must reject"),
            }
            return;
        }

        let response = match result {
            SpokeResult::Ok(response) => response,
            SpokeResult::Reject(reject) => panic!("vector {id} rejected: {reject:?}"),
        };
        let wire = serde_json::to_value(&response).expect("assemble response serializes");
        let packet = &wire["packet"];
        let entry_ids: Vec<&str> = packet["entries"]
            .as_array()
            .expect("packet entries")
            .iter()
            .filter_map(|entry| entry["entry_id"].as_str())
            .collect();
        let expected_entry_ids: Vec<&str> = expected["entry_ids"]
            .as_array()
            .expect("expected entry ids")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(entry_ids, expected_entry_ids, "vector {id} slim entry ids");

        if expected
            .get("cognition_absent")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            assert!(
                packet.get("cognition").is_none(),
                "vector {id} cognition must be absent"
            );
            return;
        }

        let cognition = packet
            .get("cognition")
            .unwrap_or_else(|| panic!("vector {id} must carry a cognition projection"));
        let expected_summary = json!({
            "view": expected["view"],
            "items": expected["items"],
        });
        assert_eq!(
            cognition_summary(cognition),
            expected_summary,
            "vector {id} projection summary mismatch"
        );

        // Every retained assessment is the complete input record: holder,
        // target, assessor, basis, context and probability references survive.
        let input_records = vector_carrier_records(&entries);
        for item in cognition["items"].as_array().into_iter().flatten() {
            for assessment in item["assessments"].as_array().into_iter().flatten() {
                let record_id = assessment["record_id"].as_str().expect("record id");
                let input = input_records
                    .iter()
                    .find(|record| record["record_id"].as_str() == Some(record_id))
                    .unwrap_or_else(|| panic!("vector {id} retains unknown record {record_id}"));
                assert_eq!(
                    assessment, input,
                    "vector {id} must retain complete record {record_id}"
                );
            }
        }
    }

    #[test]
    fn cognition_assembly_shared_vectors_execute_every_id() {
        let vectors = load_assembly_vectors();
        let mut executed = std::collections::HashSet::new();
        for vector in &vectors {
            run_assembly_vector(vector);
            let id = vector.get("id").and_then(Value::as_str).expect("vector id");
            assert!(executed.insert(id.to_owned()), "duplicate vector id {id}");
        }
        assert_eq!(
            executed.len(),
            vectors.len(),
            "every shared assembly vector id must be executed exactly once"
        );
    }

    // Frozen vectors: connect.exclusion.capability-missing / absent-baseline /
    // empty-baseline (local pre-I/O half), revision.absent.exclusion,
    // exclusion.exact; contract §Q4 and the absent-revision fail-closed mapping.
    fn versioned_entry(entry_id: &str, revision: u64) -> KnowledgeEntry {
        ke(json!({
            "schema_version": 1,
            "entry_id": entry_id,
            "entry_type": "character",
            "canonical_name": entry_id,
            "status": "confirmed",
            "body": {},
            "extensions": {},
            "revision": revision,
        }))
    }

    fn exclusion_capabilities() -> AssembleCapabilities {
        AssembleCapabilities {
            exclude_injected: true,
            knowledge_view: false,
        }
    }

    #[test]
    fn assemble_exclusion_without_capability_rejects_before_port_io() {
        let ports = MemoryBaselinePorts::with_entry(versioned_entry("kb_a", 4));
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 4 }]
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("non-empty exclusion without capability must reject: {result:?}");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("capability gate details");
        assert_eq!(
            details.get("field").and_then(Value::as_str),
            Some("exclude_injected")
        );
        assert_eq!(
            details.get("capability").and_then(Value::as_str),
            Some("spoke-assemble-exclusion")
        );
        let store = ports.store.lock().expect("store lock");
        assert_eq!(store.knowledge_entry_list_calls, 0);
        assert_eq!(store.timeline_list_calls, 0);
    }

    #[test]
    fn assemble_direct_call_rejects_max_entries_past_the_safe_integer_ceiling() {
        let ports = MemoryBaselinePorts::with_entry(versioned_entry("kb_a", 4));
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "max_entries": 9007199254740992u64
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        // The direct library call shares the builder's INVALID_PACKET_INPUT
        // attribution; only the Connect request gate answers INVALID_INPUT.
        let SpokeResult::Reject(reject) = result else {
            panic!("max_entries past the ceiling must reject: {result:?}");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        let details = reject.details.expect("max_entries details");
        assert_eq!(
            details.get("maxEntries").and_then(Value::as_u64),
            Some(9007199254740992)
        );
        // Refused before any port read or catalog fetch.
        let store = ports.store.lock().expect("store lock");
        assert_eq!(store.knowledge_entry_list_calls, 0);
        assert_eq!(store.timeline_list_calls, 0);
    }

    #[test]
    fn fork_assemble_exclusion_without_capability_rejects_before_port_io() {
        let baseline = MemoryBaselinePorts::with_entry(versioned_entry("kb_a", 4));
        let ports = MemoryForkPorts::new(baseline);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "fork_id": "fork_a" },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 4 }]
        }));

        let result = pollster::block_on(orchestrate_fork_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        assert!(result.is_reject());
        assert!(ports
            .fork_list_calls
            .lock()
            .expect("fork list lock")
            .is_empty());
        let store = ports.baseline.store.lock().expect("store lock");
        assert_eq!(store.knowledge_entry_list_calls, 0);
        assert_eq!(store.timeline_list_calls, 0);
    }

    #[test]
    fn assemble_absent_and_empty_exclusion_lists_stay_baseline() {
        let ports = MemoryBaselinePorts::with_entry(versioned_entry("kb_a", 4));

        for request in [
            assemble_request(json!({
                "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] }
            })),
            assemble_request(json!({
                "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
                "exclude_injected": []
            })),
        ] {
            let result = pollster::block_on(orchestrate_assemble(
                &ports,
                request,
                AssembleCapabilities::default(),
                None,
            ));
            let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
                panic!("baseline assemble must succeed: {result:?}");
            };
            assert_eq!(packet.entries.len(), 1);
            assert_eq!(packet.entries[0].revision, None);
        }
    }

    #[test]
    fn assemble_applies_exact_pairs_end_to_end() {
        let ports = MemoryBaselinePorts::with_entries(vec![
            versioned_entry("kb_a", 4),
            versioned_entry("kb_b", 5),
        ]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a", "kb_b"] },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 4 }]
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            exclusion_capabilities(),
            None,
        ));

        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
            panic!("exclusion assemble must succeed: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].entry_id, "kb_b");
        assert_eq!(packet.entries[0].revision, Some(5));
    }

    #[test]
    fn assemble_fails_closed_on_absent_candidate_revision() {
        let ports = MemoryBaselinePorts::with_entries(vec![
            versioned_entry("kb_a", 4),
            ke(json!({
                "schema_version": 1,
                "entry_id": "kb_no_rev",
                "entry_type": "character",
                "canonical_name": "No revision",
                "status": "confirmed",
                "body": {},
                "extensions": {}
            })),
        ]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a", "kb_no_rev"] }
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            exclusion_capabilities(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("absent candidate revision must reject: {result:?}");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        let details = reject.details.expect("absent revision details");
        assert_eq!(
            details.get("entry_id").and_then(Value::as_str),
            Some("kb_no_rev")
        );
        assert_eq!(
            details.get("field").and_then(Value::as_str),
            Some("revision")
        );
        assert_eq!(
            details.get("capability").and_then(Value::as_str),
            Some("spoke-assemble-exclusion")
        );
    }

    #[test]
    fn assemble_authorizes_before_the_revision_gate_and_exclusion() {
        // Vector ordering.authorization-before-exclusion: a provider candidate
        // the request scope cannot see is removed by authorization before the
        // builder's full-set revision gate; a stale pair keeps the visible
        // candidate.
        let ports = MemoryBaselinePorts::with_entries(vec![
            versioned_entry("kb_a", 4),
            ke(json!({
                "schema_version": 1,
                "entry_id": "kb_hidden",
                "entry_type": "character",
                "canonical_name": "Hidden",
                "status": "confirmed",
                "body": {},
                "extensions": {}
            })),
        ]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 3 }]
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            exclusion_capabilities(),
            None,
        ));

        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
            panic!("hidden candidate must not reach the revision gate: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].entry_id, "kb_a");
        assert_eq!(packet.entries[0].revision, Some(4));
    }

    fn scoped_cognition_entry(
        entry_id: &str,
        record_id: &str,
        revision: Option<u64>,
        owner: Option<&str>,
    ) -> KnowledgeEntry {
        let mut wire = json!({
            "schema_version": 1,
            "entry_id": entry_id,
            "entry_type": "character",
            "canonical_name": entry_id,
            "status": "confirmed",
            "body": {},
            "extensions": {},
            "modules": {
                "cognition": {
                    "records": [{
                        "kind": "belief",
                        "record_id": record_id,
                        "holder": {
                            "kind": "knowledge_entry",
                            "namespace": "world_a",
                            "id": entry_id
                        },
                        "target": {
                            "carrier": {
                                "kind": "knowledge_entry",
                                "namespace": "world_a",
                                "id": "kb_box"
                            },
                            "target_id": "t_marble",
                            "kind": "proposition",
                            "text": "Mira hides the marble"
                        },
                        "assessor": {
                            "kind": "principal",
                            "namespace": "world_a",
                            "id": "assessor_self"
                        },
                        "assessor_role": "holder_self_report",
                        "basis": {
                            "kind": "evidence",
                            "evidence": [{
                                "kind": "knowledge_entry",
                                "namespace": "world_a",
                                "id": "kb_box"
                            }]
                        },
                        "assessment_context": {
                            "context_id": "ctx_main",
                            "fork_id": "fork_alpha"
                        },
                        "effective_at": "2026-07-23T09:00:00Z",
                        "assessed_at": "2026-07-23T09:05:00Z",
                        "view": "current",
                        "order": 1,
                        "q": {
                            "value": 0.9,
                            "assertion": "belief_attribution",
                            "method": "direct_report",
                            "calibration": "uncalibrated"
                        },
                        "extensions": {}
                    }],
                    "world_facts": [],
                    "extensions": {}
                }
            }
        });
        if let Some(revision) = revision {
            wire["revision"] = json!(revision);
        }
        if let Some(owner) = owner {
            wire["owner"] = json!(owner);
            wire["disclosure"] = json!("owner-private");
        }
        ke(wire)
    }

    #[test]
    fn assemble_keeps_cognition_on_the_authorized_set_when_pair_names_unauthorized_candidate() {
        // Vector ordering.authorization-before-exclusion: the exact pair is a
        // no-op and the projection covers the authorized set, never the hidden
        // candidate.
        let ports = MemoryBaselinePorts::with_entries(vec![
            scoped_cognition_entry("kb_a", "rec_a", Some(4), None),
            scoped_cognition_entry("kb_private", "rec_private", Some(7), None),
        ]);
        let request = assemble_request(json!({
            "scope": {
                "scope_id": "world_1",
                "entry_ids": ["kb_a"],
                "cognition": {
                    "view": "current",
                    "filter": {},
                    "selection_policy": { "policy_id": "pol_first", "policy_version": "v1" }
                }
            },
            "exclude_injected": [{ "entry_id": "kb_private", "revision": 7 }]
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            exclusion_capabilities(),
            Some(&FirstInputPolicy),
        ));

        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
            panic!("unauthorized pair must be a no-op: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].entry_id, "kb_a");
        let projection = packet
            .cognition
            .expect("projection over the authorized set");
        assert_eq!(projection.items.len(), 1);
        assert_eq!(
            projection.items[0]
                .selection
                .as_ref()
                .map(|selection| selection.selected_record_id.as_str()),
            Some("rec_a")
        );
    }

    #[test]
    fn assemble_applies_disclosure_before_the_revision_gate_and_exclusion() {
        // Vector ordering.authorization-before-exclusion at the disclosure
        // boundary: an owner-private candidate inside `scope.entry_ids` but
        // invisible to the request viewpoint carries no revision — disclosure
        // removes it before the builder's full-set revision gate and before
        // exclusion, and cognition never sees it.
        let ports = MemoryBaselinePorts::with_entries(vec![
            scoped_cognition_entry("kb_visible", "rec_visible", Some(4), None),
            scoped_cognition_entry("kb_private", "rec_private", None, Some("kb_other")),
        ]);
        let request = assemble_request(json!({
            "scope": {
                "scope_id": "world_1",
                "viewpoint": "kb_viewer",
                "entry_ids": ["kb_visible", "kb_private"],
                "cognition": {
                    "view": "current",
                    "filter": {},
                    "selection_policy": { "policy_id": "pol_first", "policy_version": "v1" }
                }
            },
            "exclude_injected": [{ "entry_id": "kb_visible", "revision": 3 }]
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            exclusion_capabilities(),
            Some(&FirstInputPolicy),
        ));

        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
            panic!("disclosure must precede the revision gate: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].entry_id, "kb_visible");
        assert_eq!(packet.entries[0].revision, Some(4));
        let projection = packet
            .cognition
            .expect("projection over the authorized set");
        assert_eq!(projection.items.len(), 1);
        assert_eq!(
            projection.items[0]
                .selection
                .as_ref()
                .map(|selection| selection.selected_record_id.as_str()),
            Some("rec_visible")
        );
    }

    /// Shared parity harness: every executable `assemble`-surface vector in
    /// fixtures/knowledge-ops/assemble-exclusion-vectors.json runs through
    /// `orchestrate_assemble` and asserts the frozen expected outcome, so the
    /// Rust and TypeScript stacks sign the same canonical result per vector id.
    mod assemble_exclusion_vectors {
        use super::*;
        use crate::scope::knowledge_entry_passes_scope_authorization;
        use std::path::Path;

        /// Rows whose surface is the M4 knowledge-view delivery. The
        /// `knowledge_view_vectors_match_shared_expectations` test below
        /// executes them; the assemble-orchestrator run keeps them out so each
        /// fixture row has one owning surface.
        const VIEW_SURFACE_IDS: &[&str] = &[
            "revision.present.view",
            "revision.absent.view",
            "view.get.l0",
            "view.get.l1",
            "view.get.singleton-l1",
            "view.list.l1",
            "view.sectionless.l1",
            "view.l2.get",
            "view.l2.list",
            "view.l2.assemble",
            "view.invalid.empty",
            "view.invalid.duplicate",
            "view.invalid.unknown",
            "sections.utf8.consistency",
            "sections.utf8.zero-length",
            "sections.rangeless",
            "composition.both-view-request",
        ];

        const CONNECT_SURFACES: &[&str] = &["connect", "connect.responder", "remote-adapter"];

        fn load_fixture() -> Value {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/knowledge-ops/assemble-exclusion-vectors.json");
            let raw = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
            serde_json::from_str(&raw)
                .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
        }

        /// Baseline ports serving the vector candidates in fixture order.
        struct VectorAssemblePorts {
            entries: Vec<KnowledgeEntry>,
            lists: std::sync::atomic::AtomicUsize,
            timelines: std::sync::atomic::AtomicUsize,
        }

        impl VectorAssemblePorts {
            fn new(entries: Vec<KnowledgeEntry>) -> Self {
                Self {
                    entries,
                    lists: std::sync::atomic::AtomicUsize::new(0),
                    timelines: std::sync::atomic::AtomicUsize::new(0),
                }
            }
        }

        #[async_trait]
        impl KnowledgeEntryPort for VectorAssemblePorts {
            async fn get_knowledge_entry(&self, _entry_id: &str) -> SpokeResult<KnowledgeEntry> {
                panic!("assemble vector must not call get_knowledge_entry");
            }

            async fn put_knowledge_entry(
                &self,
                _entry: KnowledgeEntry,
                _expected_base_revision: Option<u64>,
            ) -> SpokeResult<KnowledgeEntry> {
                panic!("assemble vector must not call put_knowledge_entry");
            }
        }

        #[async_trait]
        impl KnowledgeQueryPort for VectorAssemblePorts {
            async fn list_knowledge_entries(&self, _scope: &Scope) -> SpokeResult<Vec<KnowledgeEntry>> {
                self.lists
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                spoke_ok(self.entries.clone())
            }
        }

        #[async_trait]
        impl RelationPort for VectorAssemblePorts {
            async fn get_relation(&self, _relation_id: &str) -> SpokeResult<Relation> {
                panic!("assemble vector must not call get_relation");
            }

            async fn put_relation(
                &self,
                _relation: Relation,
                _expected_base_revision: Option<u64>,
            ) -> SpokeResult<Relation> {
                panic!("assemble vector must not call put_relation");
            }
        }

        #[async_trait]
        impl ScopeQueryPort for VectorAssemblePorts {
            async fn list_timeline_events(&self, _scope: &Scope) -> SpokeResult<Vec<TimelineEvent>> {
                self.timelines
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                spoke_ok(Vec::new())
            }
        }

        #[async_trait]
        impl FindingPort for VectorAssemblePorts {
            async fn put_findings(&self, _findings: Vec<Finding>) -> SpokeResult<Vec<Finding>> {
                panic!("assemble vector must not call put_findings");
            }
        }

        #[async_trait]
        impl RuleQueryPort for VectorAssemblePorts {
            async fn list_rules(&self, _rule_refs: &[String]) -> SpokeResult<Vec<Rule>> {
                panic!("assemble vector must not call list_rules");
            }
        }

        #[async_trait]
        impl HostManifestPort for VectorAssemblePorts {
            async fn get_host_capability_manifest(&self) -> SpokeResult<spoke_schemas::HostCapabilityManifest> {
                panic!("assemble vector must not call get_host_capability_manifest");
            }

            async fn list_peer_host_capability_manifests(
                &self,
            ) -> SpokeResult<Vec<spoke_schemas::HostCapabilityManifest>> {
                panic!("assemble vector must not call list_peer_host_capability_manifests");
            }
        }

        fn seed_entry(fixture: &Value, vector: &Value, entry_id: &str) -> KnowledgeEntry {
            let subject = &fixture["subjects"][entry_id];
            assert!(!subject.is_null(), "{}: unknown subject {entry_id}", vector["id"]);
            // Authorization seeding: a candidate outside authorized_entry_ids
            // is owner-private to a foreign holder, so the scope disclosure
            // predicate refuses it while the request carries no viewpoint.
            let authorized = vector["input"]["authorized_entry_ids"]
                .as_array()
                .map(|ids| ids.iter().any(|id| id.as_str() == Some(entry_id)))
                .unwrap_or(true);
            let mut wire = json!({
                "schema_version": 1,
                "entry_id": subject["entry_id"],
                "entry_type": subject["entry_type"],
                "canonical_name": subject["canonical_name"],
                "status": "confirmed",
                "body": subject["body"],
                "extensions": {},
            });
            if let Some(revision) = subject.get("revision") {
                wire["revision"] = revision.clone();
            }
            if !authorized {
                wire["owner"] = json!("fixture-foreign-owner");
                wire["disclosure"] = json!("owner-private");
            }
            ke(wire)
        }

        fn with_cognition_carrier(entry: &KnowledgeEntry, record_id: &str) -> KnowledgeEntry {
            let mut wire = serde_json::to_value(entry).expect("entry wire");
            wire["modules"] = json!({
                "cognition": {
                    "records": [{
                        "kind": "belief",
                        "record_id": record_id,
                        "holder": { "kind": "knowledge_entry", "namespace": "world_a", "id": entry.entry_id },
                        "target": {
                            "carrier": { "kind": "knowledge_entry", "namespace": "world_a", "id": "kb_box" },
                            "target_id": "t_marble",
                            "kind": "proposition",
                            "text": "Mira hides the marble"
                        },
                        "assessor": { "kind": "principal", "namespace": "world_a", "id": "assessor_self" },
                        "assessor_role": "holder_self_report",
                        "basis": {
                            "kind": "evidence",
                            "evidence": [{ "kind": "knowledge_entry", "namespace": "world_a", "id": "kb_box" }]
                        },
                        "assessment_context": { "context_id": "ctx_main", "fork_id": "fork_alpha" },
                        "effective_at": "2026-07-23T09:00:00Z",
                        "assessed_at": "2026-07-23T09:05:00Z",
                        "view": "current",
                        "order": 1,
                        "q": {
                            "value": 0.9,
                            "assertion": "belief_attribution",
                            "method": "direct_report",
                            "calibration": "uncalibrated"
                        },
                        "extensions": {}
                    }],
                    "world_facts": [],
                    "extensions": {}
                }
            });
            ke(wire)
        }

        fn executable_vectors(fixture: &Value) -> Vec<Value> {
            fixture["vectors"]
                .as_array()
                .expect("vectors array")
                .iter()
                .filter(|vector| {
                    vector["surface"].as_str() == Some("assemble")
                        && !VIEW_SURFACE_IDS.contains(&vector["id"].as_str().unwrap_or_default())
                })
                .cloned()
                .collect()
        }

        fn expected_view_surface(id: &str) -> Option<&'static str> {
            match id {
                "view.l2.assemble" | "composition.both-view-request" => Some("assemble"),
                "view.list.l1" | "view.l2.list" => Some("knowledge.list"),
                id if VIEW_SURFACE_IDS.contains(&id) => Some("knowledge.get"),
                _ => None,
            }
        }

        /// Every fixture row must have exactly one owner by its expected surface.
        fn accounting_problems(vectors: &[Value]) -> Vec<String> {
            let mut problems = Vec::new();
            let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for vector in vectors {
                let id = vector["id"].as_str().unwrap_or_default();
                let surface = vector["surface"].as_str().unwrap_or_default();
                if !seen.insert(id) {
                    problems.push(format!("{id}: duplicate id"));
                }
                match expected_view_surface(id) {
                    Some(expected) if surface != expected => problems.push(format!(
                        "{id}: view row has surface {surface}, expected {expected}"
                    )),
                    Some(_) => {}
                    None if surface == "assemble" || CONNECT_SURFACES.contains(&surface) => {}
                    None => problems.push(format!("{id}: unowned surface {surface}")),
                }
            }
            for id in VIEW_SURFACE_IDS {
                if !seen.contains(id) {
                    problems.push(format!("{id}: missing view vector"));
                }
            }
            problems
        }

        #[test]
        fn accounts_for_every_fixture_vector_exactly_once_by_expected_surface() {
            let fixture = load_fixture();
            let vectors: Vec<Value> = fixture["vectors"]
                .as_array()
                .expect("vectors array")
                .clone();
            let mut ids = std::collections::HashSet::new();
            for vector in &vectors {
                assert!(
                    ids.insert(vector["id"].as_str().expect("vector id")),
                    "duplicate fixture id"
                );
            }
            assert_eq!(VIEW_SURFACE_IDS.len(), 17);
            assert!(
                accounting_problems(&vectors).is_empty(),
                "{:?}",
                accounting_problems(&vectors)
            );
            assert_eq!(executable_vectors(&fixture).len(), 24);

            let mut reassigned = vectors.clone();
            for vector in &mut reassigned {
                if vector["id"] == "view.get.l0" {
                    vector["surface"] = json!("connect");
                }
            }
            assert!(!accounting_problems(&reassigned).is_empty());

            let mut duplicated = vectors.clone();
            duplicated.push(vectors[0].clone());
            assert!(!accounting_problems(&duplicated).is_empty());

            let missing: Vec<Value> = vectors
                .iter()
                .filter(|vector| vector["id"] != "view.get.l1")
                .cloned()
                .collect();
            assert!(!accounting_problems(&missing).is_empty());
        }

        #[test]
        fn accounts_for_every_fixture_vector_exactly_once() {
            let fixture = load_fixture();
            let vectors = fixture["vectors"].as_array().expect("vectors array");
            let executable = executable_vectors(&fixture);
            let accounted = vectors
                .iter()
                .filter(|vector| {
                    let id = vector["id"].as_str().unwrap_or_default();
                    let surface = vector["surface"].as_str().unwrap_or_default();
                    executable.iter().any(|row| row["id"] == id)
                        || VIEW_SURFACE_IDS.contains(&id)
                        || CONNECT_SURFACES.contains(&surface)
                })
                .count();
            assert_eq!(accounted, vectors.len(), "every vector has an owning harness");
            assert_eq!(executable.len(), 24, "M3 executable assemble-surface vectors");
        }

        #[test]
        fn assemble_exclusion_vectors_match_shared_expectations() {
            let fixture = load_fixture();
            let mut cognition_projections: HashMap<String, Value> = HashMap::new();

            for vector in executable_vectors(&fixture) {
                let id = vector["id"].as_str().expect("vector id").to_owned();
                let input = &vector["input"];
                let expected = &vector["expected"];
                let cognition_ids: Vec<&str> = input["cognition_projection"]["entry_ids"]
                    .as_array()
                    .map(|ids| ids.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();

                let entries: Vec<KnowledgeEntry> = input["candidate_ids"]
                    .as_array()
                    .expect("candidate_ids")
                    .iter()
                    .map(|candidate| {
                        let entry_id = candidate.as_str().expect("candidate id");
                        let seeded = seed_entry(&fixture, &vector, entry_id);
                        if cognition_ids.contains(&entry_id) {
                            with_cognition_carrier(&seeded, &format!("rec-{entry_id}"))
                        } else {
                            seeded
                        }
                    })
                    .collect();

                let mut scope = json!({ "scope_id": "fixture-scope" });
                if let Some(entry_ids) = input.get("scope_entry_ids") {
                    scope["entry_ids"] = entry_ids.clone();
                }
                if input.get("cognition_projection").is_some() {
                    scope["cognition"] = json!({
                        "view": "current",
                        "filter": {},
                        "selection_policy": { "policy_id": "pol_vector", "policy_version": "v1" },
                    });
                }
                let scope: Scope =
                    serde_json::from_value(scope.clone()).expect("valid Scope");
                let mut request = json!({ "scope": scope });
                if let Some(pairs) = input.get("exclude_injected") {
                    request["exclude_injected"] = pairs.clone();
                }
                if let Some(max_entries) = input.get("max_entries") {
                    request["max_entries"] = max_entries.clone();
                }
                let request: AssembleRequest =
                    serde_json::from_value(request).expect("valid AssembleRequest");

                let negotiated: Vec<&str> = input["capabilities"]
                    .as_array()
                    .expect("capabilities")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let capabilities = AssembleCapabilities {
                    exclude_injected: negotiated.contains(&"spoke-assemble-exclusion"),
                    knowledge_view: negotiated.contains(&"spoke-knowledge-view"),
                };
                let policy = VectorPolicy {
                    selects_first: true,
                    fixed: None,
                };
                let ports = VectorAssemblePorts::new(entries.clone());
                let result = pollster::block_on(orchestrate_assemble(
                    &ports,
                    request,
                    capabilities,
                    input
                        .get("cognition_projection")
                        .map(|_| &policy as &(dyn CurrentViewPolicy + Send + Sync)),
                ));

                if !expected["success"].as_bool().expect("success flag") {
                    let SpokeResult::Reject(reject) = result else {
                        panic!("{id}: expected a reject, got {result:?}");
                    };
                    assert_eq!(
                        reject.code.as_str(),
                        expected["error"]["code"].as_str().expect("error code"),
                        "{id}: {}",
                        reject.message
                    );
                    if let Some(details) = expected["error"].get("details") {
                        assert_eq!(
                            serde_json::to_value(reject.details.as_ref().expect("details"))
                                .expect("details wire"),
                            *details,
                            "{id}: error details"
                        );
                    }
                    continue;
                }

                let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
                    panic!("{id}: expected a packet success, got {result:?}");
                };

                if let Some(expected_entries) = expected.get("entries") {
                    let expected_entries = expected_entries.as_array().expect("entries");
                    assert_eq!(
                        packet.entries.len(),
                        expected_entries.len(),
                        "{id}: entry count"
                    );
                    for (actual, expected_entry) in packet.entries.iter().zip(expected_entries) {
                        assert_eq!(
                            actual.entry_id,
                            expected_entry["entry_id"].as_str().expect("entry_id"),
                            "{id}: entry order"
                        );
                        match expected_entry.get("revision") {
                            Some(revision) => assert_eq!(
                                actual.revision,
                                revision.as_u64(),
                                "{id}: {} revision",
                                actual.entry_id
                            ),
                            None => assert_eq!(
                                actual.revision, None,
                                "{id}: {} must not carry revision",
                                actual.entry_id
                            ),
                        }
                    }
                }
                if let Some(snippet) = expected.get("snippet") {
                    assert_eq!(
                        packet.entries[0].snippet.as_deref(),
                        snippet.as_str(),
                        "{id}: snippet"
                    );
                }
                if let Some(revision_count) = expected.get("revision_count") {
                    assert_eq!(
                        packet
                            .entries
                            .iter()
                            .filter(|entry| entry.revision.is_some())
                            .count(),
                        revision_count.as_u64().expect("revision_count") as usize,
                        "{id}: revision_count"
                    );
                }
                if expected.get("view_fields_present") == Some(&Value::Bool(false)) {
                    for entry in &packet.entries {
                        let wire = serde_json::to_value(entry).expect("entry wire");
                        for member in ["summary", "layers", "outline"] {
                            assert!(
                                wire.get(member).is_none(),
                                "{id}: baseline entry must not carry {member}"
                            );
                        }
                    }
                }
                if let Some(entry_members) = expected.get("entry_members") {
                    let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
                    let mut keys: Vec<&str> = wire
                        .as_object()
                        .expect("entry object")
                        .keys()
                        .map(String::as_str)
                        .collect();
                    keys.sort_unstable();
                    let mut expected_keys: Vec<&str> = entry_members
                        .as_array()
                        .expect("entry_members")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    expected_keys.sort_unstable();
                    assert_eq!(keys, expected_keys, "{id}: entry members");
                }
                if let Some(disclosed) = expected.get("disclosed_entry_ids") {
                    let actual: Vec<&str> =
                        packet.entries.iter().map(|entry| entry.entry_id.as_str()).collect();
                    let expected_ids: Vec<&str> = disclosed
                        .as_array()
                        .expect("disclosed_entry_ids")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    assert_eq!(actual, expected_ids, "{id}: disclosed entries");
                }
                if let Some(observations) = expected.get("authorization_observations") {
                    // Predicate assertion: observations cover every in-scope
                    // candidate before exclusion, computed through the
                    // implementation's own authorization predicate. The
                    // behavioral control test proves the same filtering end
                    // to end.
                    let in_scope: Vec<&str> = input["scope_entry_ids"]
                        .as_array()
                        .expect("scope_entry_ids")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    let disclosed: Vec<&str> = packet
                        .entries
                        .iter()
                        .map(|entry| entry.entry_id.as_str())
                        .collect();
                    let actual: Vec<Value> = entries
                        .iter()
                        .filter(|entry| in_scope.contains(&entry.entry_id.as_str()))
                        .map(|entry| {
                            json!({
                                "entry_id": entry.entry_id,
                                "authorized": knowledge_entry_passes_scope_authorization(entry, &scope),
                                "disclosed": disclosed.contains(&entry.entry_id.as_str()),
                            })
                        })
                        .collect();
                    assert_eq!(&Value::Array(actual), observations, "{id}: observations");
                }
                if let Some(projection) = expected.get("cognition_projection") {
                    let selected: Vec<&str> = packet
                        .cognition
                        .as_ref()
                        .expect("cognition projection")
                        .items
                        .iter()
                        .filter_map(|item| {
                            item.selection
                                .as_ref()
                                .map(|selection| selection.selected_record_id.as_str())
                        })
                        .collect();
                    let expected_selected: Vec<String> = projection["entry_ids"]
                        .as_array()
                        .expect("cognition entry_ids")
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|entry_id| format!("rec-{entry_id}"))
                        .collect();
                    assert_eq!(selected, expected_selected, "{id}: cognition projection");
                    cognition_projections.insert(
                        id.clone(),
                        serde_json::to_value(packet.cognition.as_ref().expect("projection"))
                            .expect("projection wire"),
                    );
                }
            }

            // ordering.cognition-with-exclusion: cognition is invariant under
            // exclusion; both runs share the frozen expected projection.
            let baseline = cognition_projections
                .get("ordering.cognition-baseline")
                .expect("baseline cognition run");
            let excluded = cognition_projections
                .get("ordering.cognition-with-exclusion")
                .expect("exclusion cognition run");
            assert_eq!(excluded, baseline, "cognition invariance under exclusion");
        }

        /// Behavioral control for the exclusion.unauthorized-noop /
        /// ordering.authorization-before-exclusion seeding: the same private
        /// candidate carries a cognition record and no exact pair names it,
        /// so its absence from the packet and from the projection is
        /// observable authorization behavior, not a predicate re-read. The
        /// frozen vector expectations stay untouched.
        #[test]
        fn authorization_control_unauthorized_cognition_candidate_is_neither_served_nor_projected()
        {
            let fixture = load_fixture();
            let control: Value = json!({
                "id": "control.authorization-observability",
                "input": {
                    "capabilities": ["spoke-assemble-exclusion"],
                    "candidate_ids": ["entry-a", "entry-private"],
                    "authorized_entry_ids": ["entry-a"],
                    "scope_entry_ids": ["entry-a", "entry-private"],
                    "cognition_projection": { "entry_ids": ["entry-a", "entry-private"] },
                },
            });
            let input = &control["input"];
            let entries: Vec<KnowledgeEntry> = input["candidate_ids"]
                .as_array()
                .expect("candidate_ids")
                .iter()
                .map(|candidate| {
                    let entry_id = candidate.as_str().expect("candidate id");
                    let seeded = seed_entry(&fixture, &control, entry_id);
                    with_cognition_carrier(&seeded, &format!("rec-{entry_id}"))
                })
                .collect();
            let request: AssembleRequest = serde_json::from_value(json!({
                "scope": {
                    "scope_id": "fixture-scope",
                    "entry_ids": ["entry-a", "entry-private"],
                    "cognition": {
                        "view": "current",
                        "filter": {},
                        "selection_policy": { "policy_id": "pol_vector", "policy_version": "v1" },
                    },
                },
            }))
            .expect("valid AssembleRequest");
            let policy = VectorPolicy {
                selects_first: true,
                fixed: None,
            };
            let ports = VectorAssemblePorts::new(entries);
            let result = pollster::block_on(orchestrate_assemble(
                &ports,
                request,
                AssembleCapabilities {
                    exclude_injected: true,
                    knowledge_view: false,
                },
                Some(&policy),
            ));

            let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
                panic!("the control run must succeed: {result:?}");
            };
            assert_eq!(packet.entries.len(), 1);
            assert_eq!(packet.entries[0].entry_id, "entry-a");
            let projection = packet.cognition.expect("projection over the authorized set");
            let selected: Vec<&str> = projection
                .items
                .iter()
                .filter_map(|item| {
                    item.selection
                        .as_ref()
                        .map(|selection| selection.selected_record_id.as_str())
                })
                .collect();
            assert_eq!(selected, ["rec-entry-a"]);
        }

        // ── M4 knowledge-view vectors ────────────────────────────────────
        use crate::knowledge_view::project_knowledge_view_entry;
        use spoke_schemas::KnowledgeViewRequest;

        fn fixture_catalog<'a>(fixture: &'a Value, catalog_id: &str) -> &'a Value {
            fixture["section_catalogs"]
                .as_array()
                .expect("section_catalogs")
                .iter()
                .find(|catalog| catalog["id"].as_str() == Some(catalog_id))
                .unwrap_or_else(|| panic!("unknown section catalog {catalog_id}"))
        }

        fn catalog_wire(catalog: &Value) -> KnowledgeViewSectionCatalog {
            let sections = catalog["sections"]
                .as_array()
                .expect("catalog sections")
                .iter()
                .map(|section| crate::knowledge_view::KnowledgeViewSection {
                    section_id: section["section_id"].as_str().expect("section_id").into(),
                    label: section["label"].as_str().expect("label").into(),
                    text: section["text"].as_str().expect("text").into(),
                    byte_range: section.get("byte_range").map(|range| {
                        crate::knowledge_view::KnowledgeViewSectionByteRange {
                            start: range["start"].as_i64().expect("range start"),
                            end: range["end"].as_i64().expect("range end"),
                        }
                    }),
                    digest: section.get("digest").map(|digest| {
                        crate::knowledge_view::KnowledgeViewSectionDigest {
                            algorithm: digest["algorithm"].as_str().expect("algorithm").into(),
                            value: digest["value"].as_str().expect("value").into(),
                        }
                    }),
                })
                .collect();
            KnowledgeViewSectionCatalog {
                entry_id: catalog["entry_id"].as_str().expect("entry_id").into(),
                revision: catalog["revision"].as_u64().expect("revision"),
                sections,
            }
        }

        fn view_request_layers(vector: &Value) -> Value {
            if let Some(layers) = vector["input"]["request"]["layers"].as_array() {
                return Value::Array(layers.clone());
            }
            // Section-only vectors name a catalog and observe its handles: L1 includes L0.
            if vector["input"]["catalog_id"].is_string() {
                return json!(["l0", "l1"]);
            }
            json!([])
        }

        fn validate_view_request(layers: Value) -> SpokeResult<ValidatedKnowledgeViewRequest> {
            match serde_json::from_value::<KnowledgeViewRequest>(json!({ "layers": layers })) {
                Ok(request) => validate_knowledge_view_request(&request),
                // The Rust schema enforces the layer enum at decode; an
                // unknown layer is the same shape-level INVALID_INPUT.
                Err(_) => spoke_reject(
                    SpokeRejectCode::InvalidInput,
                    "knowledge view layer is outside l0/l1/l2",
                    None,
                ),
            }
        }

        fn view_catalog_for(
            fixture: &Value,
            vector: &Value,
            entry_id: &str,
        ) -> KnowledgeViewSectionCatalog {
            if let Some(catalog_id) = vector["expected"]["outline_from_catalog"]
                .as_str()
                .or_else(|| vector["input"]["catalog_id"].as_str())
            {
                return catalog_wire(fixture_catalog(fixture, catalog_id));
            }
            // A capability-gated candidate without a revision rejects before
            // the catalog identity is compared, so this placeholder is unused.
            let revision = fixture["subjects"][entry_id]["revision"].as_u64().unwrap_or(0);
            KnowledgeViewSectionCatalog {
                entry_id: entry_id.into(),
                revision,
                sections: Vec::new(),
            }
        }

        fn assert_view_reject<T: std::fmt::Debug>(
            id: &str,
            result: &SpokeResult<T>,
            expected: &Value,
        ) {
            let SpokeResult::Reject(reject) = result else {
                panic!("{id}: expected a reject, got {result:?}");
            };
            let expected_code = expected["error"]["code"].as_str().expect("error code");
            // Vector codes are wire-lowercase for the M4 refusal; reject codes are uppercase.
            assert_eq!(
                reject.code.as_str(),
                expected_code.to_ascii_uppercase(),
                "{id}: error code"
            );
            if let Some(details) = expected["error"].get("details") {
                assert_eq!(
                    serde_json::to_value(reject.details.as_ref().expect("details"))
                        .expect("details wire"),
                    *details,
                    "{id}: error details"
                );
            } else {
                assert!(
                    reject
                        .details
                        .as_ref()
                        .and_then(|details| details.get("reason"))
                        .is_none(),
                    "{id}: unexpected reason detail"
                );
            }
        }

        #[test]
        fn knowledge_view_vectors_match_shared_expectations() {
            let fixture = load_fixture();
            let vectors = fixture["vectors"].as_array().expect("vectors array");
            let mut executed = 0;
            for vector in vectors {
                let id = vector["id"].as_str().expect("vector id");
                if !VIEW_SURFACE_IDS.contains(&id) {
                    continue;
                }
                executed += 1;
                let input = &vector["input"];
                let expected = &vector["expected"];

                if id == "view.l2.assemble" {
                    struct PanicViewPort;
                    #[async_trait]
                    impl KnowledgeViewPort for PanicViewPort {
                        async fn get_knowledge_view_section_catalog(
                            &self,
                            _entry_id: &str,
                            _revision: u64,
                        ) -> SpokeResult<KnowledgeViewSectionCatalog> {
                            panic!("an L2 assemble must not read a provider catalog");
                        }
                    }
                    let request: AssembleRequest = serde_json::from_value(json!({
                        "scope": { "scope_id": "fixture-scope" },
                        "knowledge_view": {
                            "layers": input["request"]["knowledge_view"]["layers"],
                        },
                    }))
                    .expect("valid AssembleRequest");
                    let ports = VectorAssemblePorts::new(Vec::new());
                    let result = pollster::block_on(orchestrate_assemble_with_view(
                        &ports,
                        &PanicViewPort,
                        request,
                        AssembleCapabilities {
                            exclude_injected: false,
                            knowledge_view: true,
                        },
                        None,
                    ));
                    assert_view_reject(id, &result, expected);
                    assert_eq!(
                        ports.lists.load(std::sync::atomic::Ordering::SeqCst),
                        0,
                        "{id}: zero list reads"
                    );
                    assert_eq!(
                        ports.timelines.load(std::sync::atomic::Ordering::SeqCst),
                        0,
                        "{id}: zero timeline reads"
                    );
                    continue;
                }

                if id == "composition.both-view-request" {
                    let view = match validate_view_request(input["view_layers"].clone()) {
                        SpokeResult::Ok(view) => view,
                        SpokeResult::Reject(reject) => {
                            panic!("{id}: view must validate: {reject:?}")
                        }
                    };
                    let entry = seed_entry(&fixture, vector, "entry-a");
                    let revision = entry.revision.expect("entry-a revision");
                    let assembled = KnowledgeEntryForAssemble::from_entry(entry);
                    let mut by_revision = HashMap::new();
                    by_revision.insert(
                        revision,
                        KnowledgeViewSectionCatalog {
                            entry_id: "entry-a".into(),
                            revision,
                            sections: Vec::new(),
                        },
                    );
                    let mut catalogs = HashMap::new();
                    catalogs.insert("entry-a".to_string(), by_revision);
                    let built = build_assemble_packet(BuildAssemblePacketInput {
                        packet_id: "vector",
                        knowledge_entries: std::slice::from_ref(&assembled),
                        extensions: None,
                        max_entries: None,
                        cognition_selection: None,
                        current_view_policy: None,
                        exclude_injected: None,
                        knowledge_view: Some(&view),
                        section_catalogs: Some(&catalogs),
                        capabilities: AssembleCapabilities {
                            exclude_injected: true,
                            knowledge_view: true,
                        },
                    });
                    let SpokeResult::Ok(packet) = built else {
                        panic!("{id}: build must succeed: {built:?}");
                    };
                    let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
                    assert_eq!(wire["snippet"], expected["snippet"], "{id}: snippet");
                    assert_eq!(wire["revision"], json!(revision), "{id}: revision");
                    assert_eq!(wire["layers"], expected["layers"], "{id}: layers");
                    let mut keys: Vec<&str> = wire
                        .as_object()
                        .expect("entry object")
                        .keys()
                        .map(String::as_str)
                        .collect();
                    keys.sort_unstable();
                    let mut expected_keys: Vec<&str> = expected["entry_members"]
                        .as_array()
                        .expect("entry_members")
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    expected_keys.sort_unstable();
                    assert_eq!(keys, expected_keys, "{id}: entry members");
                    continue;
                }

                let result = validate_view_request(view_request_layers(vector));
                if expected["success"] != Value::Bool(true) {
                    match &result {
                        SpokeResult::Reject(_) => assert_view_reject(id, &result, expected),
                        SpokeResult::Ok(view) => {
                            let entry_id = input["candidate_ids"][0]
                                .as_str()
                                .expect("candidate id");
                            let entry = seed_entry(&fixture, vector, entry_id);
                            let catalog = view_catalog_for(&fixture, vector, entry_id);
                            let projected =
                                project_knowledge_view_entry(&entry, view, &catalog);
                            assert_view_reject(id, &projected, expected);
                        }
                    }
                    continue;
                }
                let view = match result {
                    SpokeResult::Ok(view) => view,
                    SpokeResult::Reject(reject) => {
                        panic!("{id}: view request must validate: {reject:?}")
                    }
                };

                if let Some(catalog_id) = input["catalog_id"].as_str() {
                    let catalog_json = fixture_catalog(&fixture, catalog_id);
                    let catalog = catalog_wire(catalog_json);
                    let entry = seed_entry(&fixture, vector, &catalog.entry_id);
                    let projected = match project_knowledge_view_entry(&entry, &view, &catalog)
                    {
                        SpokeResult::Ok(projected) => projected,
                        SpokeResult::Reject(reject) => {
                            panic!("{id}: section projection failed: {reject:?}")
                        }
                    };
                    let outline = projected.outline.clone().unwrap_or_default();
                    // Exact ordered equality pins section_id, parent
                    // entry/revision, label, byte_size, range and digest.
                    let handles_wire: Vec<Value> = outline
                        .iter()
                        .map(|handle| serde_json::to_value(handle).expect("handle wire"))
                        .collect();
                    let expected_handles: Vec<Value> = catalog_json["sections"]
                        .as_array()
                        .expect("sections")
                        .iter()
                        .map(|section| {
                            let mut handle = json!({
                                "entry_id": catalog_json["entry_id"],
                                "revision": catalog_json["revision"],
                                "section_id": section["section_id"],
                                "label": section["label"],
                                "byte_size": section["byte_size"],
                            });
                            if let Some(range) = section.get("byte_range") {
                                handle["byte_range"] = range.clone();
                            }
                            if let Some(digest) = section.get("digest") {
                                handle["digest"] = digest.clone();
                            }
                            handle
                        })
                        .collect();
                    assert_eq!(handles_wire, expected_handles, "{id}: ordered handles");
                    if let Some(count) = expected["handle_count"].as_u64() {
                        assert_eq!(outline.len() as u64, count, "{id}: handle count");
                    }
                    if let Some(length) = expected["canonical_utf8_byte_length"].as_u64() {
                        let bytes = catalog_json["canonical_utf8"]
                            .as_str()
                            .expect("canonical_utf8")
                            .as_bytes()
                            .len() as u64;
                        assert_eq!(bytes, length, "{id}: canonical byte length");
                    }
                    if let Some(section_id) = input["section_id"].as_str() {
                        let expected_section = catalog_json["sections"]
                            .as_array()
                            .expect("sections")
                            .iter()
                            .find(|section| section["section_id"].as_str() == Some(section_id))
                            .expect("fixture section");
                        let wanted = Value::String(section_id.to_string());
                        let handle = outline
                            .iter()
                            .find(|handle| {
                                serde_json::to_value(handle).expect("handle wire")["section_id"]
                                    == wanted
                            })
                            .expect("projected handle");
                        let wire = serde_json::to_value(handle).expect("handle wire");
                        assert_eq!(wire["byte_size"], expected["byte_size"], "{id}: byte_size");
                        assert_eq!(
                            wire["byte_size"], expected_section["byte_size"],
                            "{id}: fixture byte_size"
                        );
                        if expected["byte_range_present"] == Value::Bool(false) {
                            assert!(wire.get("byte_range").is_none(), "{id}: rangeless handle");
                        } else {
                            assert_eq!(
                                wire.get("byte_range"),
                                expected.get("byte_range"),
                                "{id}: byte_range"
                            );
                        }
                        assert_eq!(wire.get("digest"), expected.get("digest"), "{id}: digest");
                    }
                    continue;
                }

                let candidate_ids: Vec<&str> = input["candidate_ids"]
                    .as_array()
                    .expect("candidate_ids")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let mut views = Vec::new();
                for entry_id in candidate_ids {
                    let entry = seed_entry(&fixture, vector, entry_id);
                    let catalog = view_catalog_for(&fixture, vector, entry_id);
                    match project_knowledge_view_entry(&entry, &view, &catalog) {
                        SpokeResult::Ok(projected) => views.push(projected),
                        SpokeResult::Reject(reject) => {
                            panic!("{id}: projection failed: {reject:?}")
                        }
                    }
                }

                if vector["surface"].as_str() == Some("knowledge.list") {
                    assert_eq!(
                        serde_json::to_value(&views).expect("views wire"),
                        expected["response"],
                        "{id}: list response"
                    );
                    continue;
                }

                let wire = serde_json::to_value(&views[0]).expect("view wire");
                let mut expected_view = expected["response"]
                    .as_object()
                    .expect("response object")
                    .clone();
                if expected["outline_present"] == Value::Bool(false) {
                    assert!(wire.get("outline").is_none(), "{id}: outline must be absent");
                } else if let Some(catalog_id) = expected["outline_from_catalog"].as_str() {
                    let catalog_json = fixture_catalog(&fixture, catalog_id);
                    let sections = catalog_json["sections"].as_array().expect("sections");
                    let handles: Vec<Value> = sections
                        .iter()
                        .map(|section| {
                            let mut handle = json!({
                                "entry_id": catalog_json["entry_id"],
                                "revision": catalog_json["revision"],
                                "section_id": section["section_id"],
                                "label": section["label"],
                                "byte_size": section["byte_size"],
                            });
                            if let Some(range) = section.get("byte_range") {
                                handle["byte_range"] = range.clone();
                            }
                            if let Some(digest) = section.get("digest") {
                                handle["digest"] = digest.clone();
                            }
                            handle
                        })
                        .collect();
                    expected_view.insert("outline".to_string(), Value::Array(handles));
                }
                // Exact deep equality rejects extra members such as body/status
                // and pins the explicit `outline: []` case.
                assert_eq!(wire, Value::Object(expected_view), "{id}: exact response");
            }
            assert_eq!(executed, VIEW_SURFACE_IDS.len(), "every view vector executed");
        }
    }

    use crate::knowledge_view::{KnowledgeViewSection, KnowledgeViewSectionCatalog};

    /// Provider probe: records every catalog read and answers from a fixture map.
    struct RecordingViewPort {
        catalogs: HashMap<String, KnowledgeViewSectionCatalog>,
        reads: Mutex<Vec<String>>,
    }

    impl RecordingViewPort {
        fn new(catalogs: Vec<KnowledgeViewSectionCatalog>) -> Self {
            Self {
                catalogs: catalogs
                    .into_iter()
                    .map(|catalog| (catalog.entry_id.clone(), catalog))
                    .collect(),
                reads: Mutex::new(Vec::new()),
            }
        }

        fn catalog(entry_id: &str, revision: u64, summary: &str) -> KnowledgeViewSectionCatalog {
            KnowledgeViewSectionCatalog {
                entry_id: entry_id.into(),
                revision,
                sections: vec![KnowledgeViewSection {
                    section_id: "body".into(),
                    label: "Body".into(),
                    text: summary.into(),
                    byte_range: None,
                    digest: None,
                }],
            }
        }

        fn reads(&self) -> Vec<String> {
            self.reads.lock().expect("view reads").clone()
        }
    }

    #[async_trait]
    impl KnowledgeViewPort for RecordingViewPort {
        async fn get_knowledge_view_section_catalog(
            &self,
            entry_id: &str,
            revision: u64,
        ) -> SpokeResult<KnowledgeViewSectionCatalog> {
            self.reads
                .lock()
                .expect("view reads")
                .push(format!("{entry_id}@{revision}"));
            match self.catalogs.get(entry_id) {
                Some(catalog) => spoke_ok(catalog.clone()),
                None => spoke_reject(
                    SpokeRejectCode::NotFound,
                    format!("no catalog: {entry_id}"),
                    None,
                ),
            }
        }
    }

    fn view_entry(entry_id: &str, revision: Option<u64>) -> KnowledgeEntry {
        let mut value = json!({
            "schema_version": 1,
            "entry_id": entry_id,
            "entry_type": "character",
            "canonical_name": "View Entry",
            "status": "provisional",
            "body": { "summary": "Protagonist" },
            "extensions": {}
        });
        if let Some(revision) = revision {
            value["revision"] = json!(revision);
        }
        ke(value)
    }

    fn view_capabilities() -> AssembleCapabilities {
        AssembleCapabilities {
            exclude_injected: false,
            knowledge_view: true,
        }
    }

    #[test]
    fn view_assemble_reads_catalogs_only_for_authorized_candidates() {
        let ports =
            MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4)), view_entry("kb_outside", Some(2))]);
        let view_port = RecordingViewPort::new(vec![
            RecordingViewPort::catalog("kb_a", 4, "Protagonist"),
            RecordingViewPort::catalog("kb_outside", 2, "Outside"),
        ]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "knowledge_view": { "layers": ["l0", "l1"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            view_capabilities(),
            None,
        ));

        assert_eq!(view_port.reads(), vec!["kb_a@4".to_string()]);
        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
            panic!("view assemble must succeed: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
        assert_eq!(wire["revision"], 4);
        assert_eq!(wire["summary"], "Protagonist");
        assert_eq!(wire["layers"], json!(["l0", "l1"]));
        assert_eq!(wire["outline"].as_array().expect("outline").len(), 1);
    }

    #[test]
    fn view_assemble_rejects_unnegotiated_request_before_provider_read() {
        let ports = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let view_port = RecordingViewPort::new(vec![RecordingViewPort::catalog(
            "kb_a", 4, "Protagonist",
        )]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "knowledge_view": { "layers": ["l0"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("unnegotiated view must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::CapabilityMissing);
        let details = reject.details.expect("details");
        assert_eq!(details["reason"], "capability_missing");
        assert_eq!(details["field"], "knowledge_view");
        assert_eq!(details["capability"], "spoke-knowledge-view");
        assert!(view_port.reads().is_empty());
    }

    #[test]
    fn view_assemble_validates_shape_before_the_capability_gate() {
        let ports = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let view_port = RecordingViewPort::new(vec![RecordingViewPort::catalog(
            "kb_a", 4, "Protagonist",
        )]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "knowledge_view": { "layers": [] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("malformed layers must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("details");
        assert_eq!(details["field"], "layers");
        assert_eq!(details.get("reason"), None);
        assert!(view_port.reads().is_empty());
    }

    #[test]
    fn view_assemble_keeps_l2_behind_the_capability_gate() {
        let ports = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let view_port = RecordingViewPort::new(vec![RecordingViewPort::catalog(
            "kb_a", 4, "Protagonist",
        )]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "knowledge_view": { "layers": ["l2"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("unnegotiated l2 must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::CapabilityMissing);
        assert!(view_port.reads().is_empty());
    }

    #[test]
    fn view_assemble_refuses_l2_before_provider_read() {
        let ports = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let view_port = RecordingViewPort::new(vec![RecordingViewPort::catalog(
            "kb_a", 4, "Protagonist",
        )]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "knowledge_view": { "layers": ["l2"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            view_capabilities(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("l2 must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("details");
        assert_eq!(details["reason"], "unsupported_view_layer");
        assert_eq!(details["layer"], "l2");
        assert!(view_port.reads().is_empty());
    }

    #[test]
    fn view_assemble_applies_exclusion_and_max_entries_to_survivors() {
        let ports = MemoryBaselinePorts::with_entries(vec![
            view_entry("kb_a", Some(4)),
            view_entry("kb_b", Some(5)),
            view_entry("kb_c", Some(6)),
        ]);
        let view_port = RecordingViewPort::new(vec![
            RecordingViewPort::catalog("kb_a", 4, "A"),
            RecordingViewPort::catalog("kb_b", 5, "B"),
            RecordingViewPort::catalog("kb_c", 6, "C"),
        ]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1" },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 4 }],
            "max_entries": 1,
            "knowledge_view": { "layers": ["l0"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            AssembleCapabilities {
                exclude_injected: true,
                knowledge_view: true,
            },
            None,
        ));

        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
            panic!("view assemble must succeed: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].entry_id, "kb_b");
        assert_eq!(
            serde_json::to_value(&packet.entries[0]).expect("entry wire")["layers"],
            json!(["l0"])
        );
    }

    #[test]
    fn view_assemble_reads_catalogs_only_for_survivors() {
        let ports = MemoryBaselinePorts::with_entries(vec![
            view_entry("kb_a", Some(4)),
            view_entry("kb_b", Some(5)),
            view_entry("kb_c", Some(6)),
            view_entry("kb_d", Some(7)),
        ]);
        // Only the survivors have catalogs: reading an excluded or truncated
        // candidate would surface NOT_FOUND and fail the whole request.
        let view_port = RecordingViewPort::new(vec![
            RecordingViewPort::catalog("kb_b", 5, "B"),
            RecordingViewPort::catalog("kb_c", 6, "C"),
        ]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1" },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 4 }],
            "max_entries": 2,
            "knowledge_view": { "layers": ["l0", "l1"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            AssembleCapabilities {
                exclude_injected: true,
                knowledge_view: true,
            },
            None,
        ));

        assert_eq!(
            view_port.reads(),
            vec!["kb_b@5".to_string(), "kb_c@6".to_string()]
        );
        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = result else {
            panic!("survivor catalogs must serve the view: {result:?}");
        };
        let ids: Vec<&str> = packet
            .entries
            .iter()
            .map(|entry| entry.entry_id.as_str())
            .collect();
        assert_eq!(ids, vec!["kb_b", "kb_c"]);
    }

    #[test]
    fn view_assemble_serves_l0_without_a_view_port() {
        let ports = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let l0 = pollster::block_on(orchestrate_assemble(
            &ports,
            assemble_request(json!({
                "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
                "knowledge_view": { "layers": ["l0"] }
            })),
            view_capabilities(),
            None,
        ));
        let SpokeResult::Ok(AssembleResponse::Variant0 { packet, .. }) = l0 else {
            panic!("L0 must serve without a view provider: {l0:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(
            serde_json::to_value(&packet.entries[0]).expect("entry wire")["layers"],
            json!(["l0"])
        );

        let l1 = pollster::block_on(orchestrate_assemble(
            &ports,
            assemble_request(json!({
                "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
                "knowledge_view": { "layers": ["l0", "l1"] }
            })),
            view_capabilities(),
            None,
        ));
        let SpokeResult::Reject(reject) = l1 else {
            panic!("L1 must require the view provider: {l1:?}");
        };
        assert_eq!(reject.code, SpokeRejectCode::CapabilityPortMissing);
        let details = reject.details.expect("details");
        assert_eq!(details["method"], "getKnowledgeViewSectionCatalog");
    }

    #[test]
    fn view_assemble_keeps_exclusion_attribution_for_absent_revision() {
        let ports = MemoryBaselinePorts::with_entries(vec![
            view_entry("kb_a", Some(4)),
            view_entry("kb_missing", None),
        ]);
        let view_port = RecordingViewPort::new(vec![RecordingViewPort::catalog(
            "kb_a", 4, "A",
        )]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1" },
            "knowledge_view": { "layers": ["l0"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            AssembleCapabilities {
                exclude_injected: true,
                knowledge_view: true,
            },
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("absent revision must reject");
        };
        let details = reject.details.expect("details");
        assert_eq!(details["entry_id"], "kb_missing");
        assert_eq!(details["capability"], "spoke-assemble-exclusion");
    }

    #[test]
    fn view_assemble_prevalidates_revisions_before_any_catalog_read() {
        let ports = MemoryBaselinePorts::with_entries(vec![
            view_entry("kb_missing", None),
            view_entry("kb_b", Some(5)),
        ]);
        // kb_b has no catalog: a loader that read first would surface NOT_FOUND.
        let view_port = RecordingViewPort::new(Vec::new());
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_missing", "kb_b"] },
            "knowledge_view": { "layers": ["l1"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            view_capabilities(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("absent revision must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        let details = reject.details.expect("details");
        assert_eq!(details["entry_id"], "kb_missing");
        assert_eq!(details["field"], "revision");
        assert_eq!(details["capability"], "spoke-knowledge-view");
        assert!(view_port.reads().is_empty());
    }

    #[test]
    fn view_assemble_leaves_cognition_unchanged() {
        let mut entry = cognition_assembly_entry();
        entry.revision = Some(1);
        let ports = MemoryBaselinePorts::with_entry(entry);
        let view_port = RecordingViewPort::new(vec![RecordingViewPort::catalog(
            "kb_mira", 1, "Protagonist",
        )]);
        let policy = VectorPolicy {
            selects_first: true,
            fixed: None,
        };
        let base_scope = json!({
            "scope_id": "world_1",
            "viewpoint": "kb_mira",
            "cognition": {
                "view": "current",
                "filter": {
                    "holder": { "kind": "knowledge_entry", "namespace": "world_a", "id": "kb_mira" }
                },
                "selection_policy": { "policy_id": "pol_t2", "policy_version": "v1" }
            }
        });
        let without_view = pollster::block_on(orchestrate_assemble(
            &ports,
            assemble_request(json!({ "scope": base_scope.clone() })),
            view_capabilities(),
            Some(&policy),
        ));
        let mut with_view_request = json!({ "scope": base_scope });
        with_view_request["knowledge_view"] = json!({ "layers": ["l0"] });
        let with_view = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            assemble_request(with_view_request),
            view_capabilities(),
            Some(&policy),
        ));

        let SpokeResult::Ok(AssembleResponse::Variant0 { packet: baseline, .. }) = without_view else {
            panic!("baseline assemble must succeed: {without_view:?}");
        };
        let SpokeResult::Ok(AssembleResponse::Variant0 { packet: viewed, .. }) = with_view else {
            panic!("view assemble must succeed: {with_view:?}");
        };
        assert_eq!(
            serde_json::to_value(&baseline.cognition).expect("baseline cognition"),
            serde_json::to_value(&viewed.cognition).expect("viewed cognition"),
        );
    }

    #[test]
    fn view_assemble_validates_shape_before_the_exclusion_verdict() {
        let ports = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 4 }],
            "knowledge_view": { "layers": [] }
        }));

        let result = pollster::block_on(orchestrate_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("malformed layers must reject before exclusion");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("details");
        assert_eq!(details["field"], "layers");
        let store = ports.store.lock().expect("store lock");
        assert_eq!(store.knowledge_entry_list_calls, 0);
        assert_eq!(store.timeline_list_calls, 0);
    }

    #[test]
    fn view_assemble_validates_shape_before_combined_verdicts() {
        let ports = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let view_port = RecordingViewPort::new(vec![RecordingViewPort::catalog(
            "kb_a", 4, "Protagonist",
        )]);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "entry_ids": ["kb_a"] },
            "exclude_injected": [{ "entry_id": "kb_a", "revision": 4 }],
            "knowledge_view": { "layers": ["l0", "l0"] }
        }));

        let result = pollster::block_on(orchestrate_assemble_with_view(
            &ports,
            &view_port,
            request,
            AssembleCapabilities {
                exclude_injected: true,
                knowledge_view: true,
            },
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("duplicate layers must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("details");
        assert_eq!(details["field"], "layers");
        assert_eq!(details.get("reason"), None);
        assert!(view_port.reads().is_empty());
        let store = ports.store.lock().expect("store lock");
        assert_eq!(store.knowledge_entry_list_calls, 0);
        assert_eq!(store.timeline_list_calls, 0);
    }

    #[test]
    fn fork_view_assemble_validates_shape_before_entry_verdicts() {
        let baseline = MemoryBaselinePorts::with_entries(vec![view_entry("kb_a", Some(4))]);
        let ports = MemoryForkPorts::new(baseline);
        let request = assemble_request(json!({
            "scope": { "scope_id": "world_1", "fork_id": "fork_a" },
            "knowledge_view": { "layers": [] }
        }));

        let result = pollster::block_on(orchestrate_fork_assemble(
            &ports,
            request,
            AssembleCapabilities::default(),
            None,
        ));

        let SpokeResult::Reject(reject) = result else {
            panic!("malformed fork layers must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("details");
        assert_eq!(details["field"], "layers");
        assert!(ports.fork_list_calls.lock().expect("fork calls").is_empty());
        let store = ports.baseline.store.lock().expect("store lock");
        assert_eq!(store.knowledge_entry_list_calls, 0);
        assert_eq!(store.timeline_list_calls, 0);
    }
}
