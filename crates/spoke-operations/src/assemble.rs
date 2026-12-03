//! AssemblePacket builders.

use crate::cognition::{project_cognition_records, CurrentViewPolicy};
use crate::extensions::ExtensionMap;
use crate::knowledge_view::{
    project_knowledge_view_entry, KnowledgeViewSectionCatalog, ValidatedKnowledgeViewRequest,
};
use crate::result::{spoke_ok, spoke_ok_unit, spoke_reject, SpokeRejectCode, SpokeResult};
use crate::scope::{assert_supported_cognition_selection, cognition_records_of_authorized_entries};
use crate::util::{
    body_wire_from_entry_wire, extract_snippet_from_body_wire, knowledge_entry_body_to_json,
    validate_assemble_body_wire,
};
use serde_json::{Map, Value};
use spoke_schemas::generated::ops::assemble_request::AssembleExclusionPair;
use spoke_schemas::assemble_packet::{
    AssembleEntry, AssembleEntryCanonicalName, AssembleEntryLayersItem, AssemblePacket,
    CognitionProjection as PacketedCognitionProjection, ExtensionKey,
    HydrationHandle as AssembleHydrationHandle,
};
use spoke_schemas::data::cognition::{
    CognitionProjection as CognitionProjectionWire, CognitionSelection as CognitionSelectionWire,
};
use spoke_schemas::knowledge_entry::KnowledgeEntry;
use std::collections::HashMap;
use std::num::NonZeroU64;

fn default_schema_version() -> NonZeroU64 {
    NonZeroU64::new(1).expect("schema version 1 is non-zero")
}

/// Largest revision both stacks represent exactly (`2^53`).
const MAX_REVISION: u64 = 1 << 53;

/// KnowledgeEntry with preserved body wire JSON for dynamic field reads (e.g. `body.summary`).
///
/// Integrators deserializing from wire JSON should use [`KnowledgeEntryForAssemble::from_wire_json`]
/// so typify-stripped `body` additionalProperties remain available to assemble helpers.
#[derive(Debug, Clone)]
pub struct KnowledgeEntryForAssemble {
    pub entry: KnowledgeEntry,
    body_wire: Value,
}

impl KnowledgeEntryForAssemble {
    /// Deserialize from wire JSON via `spoke-schemas`, preserving body additionalProperties.
    pub fn from_wire_json(wire: Value) -> SpokeResult<Self> {
        let body_wire = body_wire_from_entry_wire(&wire);
        let entry_id = wire
            .get("entry_id")
            .and_then(|value| value.as_str())
            .unwrap_or("");

        if let SpokeResult::Reject(reject) = validate_assemble_body_wire(&body_wire, entry_id) {
            return SpokeResult::Reject(reject);
        }

        let entry: KnowledgeEntry = match serde_json::from_value(wire) {
            Ok(entry) => entry,
            Err(error) => {
                return spoke_reject(
                    SpokeRejectCode::InvalidPacketInput,
                    format!("Invalid KnowledgeEntry wire JSON: {error}"),
                    None,
                );
            }
        };

        spoke_ok(Self { entry, body_wire })
    }

    /// Wrap a programmatically constructed entry (typify-known body fields only).
    #[must_use]
    pub fn from_entry(entry: KnowledgeEntry) -> Self {
        let body_wire = knowledge_entry_body_to_json(&entry.body);
        Self { entry, body_wire }
    }

    /// Typed KnowledgeEntry view.
    #[must_use]
    pub fn entry(&self) -> &KnowledgeEntry {
        &self.entry
    }
}

/// Convert between the generated per-module re-declarations of one wire shape.
fn wire_convert<T, U>(value: &T) -> SpokeResult<U>
where
    T: serde::Serialize,
    U: serde::de::DeserializeOwned,
{
    let converted = serde_json::to_value(value)
        .ok()
        .and_then(|wire| serde_json::from_value(wire).ok());
    match converted {
        Some(converted) => spoke_ok(converted),
        None => spoke_reject(
            SpokeRejectCode::InvalidPacketInput,
            "cognition wire conversion failed",
            None,
        ),
    }
}

fn validate_assemble_knowledge_entry(
    knowledge_entry: &KnowledgeEntryForAssemble,
) -> SpokeResult<()> {
    if let SpokeResult::Reject(reject) =
        validate_assemble_body_wire(&knowledge_entry.body_wire, &knowledge_entry.entry.entry_id)
    {
        return SpokeResult::Reject(reject);
    }

    if knowledge_entry.entry.canonical_name.as_str().trim().is_empty() {
        let mut details = Map::new();
        details.insert(
            "entry_id".into(),
            Value::String(knowledge_entry.entry.entry_id.clone()),
        );
        details.insert("field".into(), Value::String("canonical_name".into()));
        return spoke_reject(
            SpokeRejectCode::InvalidPacketInput,
            "KnowledgeEntry canonical_name must be non-empty",
            Some(details),
        );
    }

    spoke_ok_unit()
}

fn map_to_assemble_entry(
    knowledge_entry: &KnowledgeEntry,
    body_wire: &Value,
) -> SpokeResult<AssembleEntry> {
    let canonical_name = match AssembleEntryCanonicalName::try_from(
        knowledge_entry.canonical_name.to_string(),
    ) {
        Ok(name) => name,
        Err(_) => {
            let mut details = Map::new();
            details.insert(
                "entry_id".into(),
                Value::String(knowledge_entry.entry_id.clone()),
            );
            details.insert("field".into(), Value::String("canonical_name".into()));
            return spoke_reject(
                SpokeRejectCode::InvalidPacketInput,
                "KnowledgeEntry canonical_name must be a string",
                Some(details),
            );
        }
    };

    let mut entry = AssembleEntry {
        canonical_name,
        entry_id: knowledge_entry.entry_id.clone(),
        entry_type: knowledge_entry.entry_type.clone(),
        layers: None,
        outline: None,
        revision: None,
        snippet: None,
        summary: None,
    };

    if let Some(snippet) = extract_snippet_from_body_wire(body_wire) {
        entry.snippet = Some(snippet);
    }

    spoke_ok(entry)
}

/// Map a KnowledgeEntry to a slim assemble entry per wire rules.
pub fn knowledge_entry_to_assemble_entry(
    knowledge_entry: &KnowledgeEntryForAssemble,
) -> SpokeResult<AssembleEntry> {
    if let SpokeResult::Reject(reject) = validate_assemble_knowledge_entry(knowledge_entry) {
        return SpokeResult::Reject(reject);
    }

    map_to_assemble_entry(&knowledge_entry.entry, &knowledge_entry.body_wire)
}

/// Negotiated capabilities supplied by the caller; the library never negotiates.
#[derive(Clone, Copy, Debug, Default)]
pub struct AssembleCapabilities {
    pub exclude_injected: bool,
    pub knowledge_view: bool,
}

/// Fail closed on the full authorized set before cognition, exclusion and
/// truncation: a capability-gated candidate must carry an exact integer
/// revision in [0, 2^53] (never synthesized, never a wildcard, never silently
/// omitted). Exclusion takes attribution precedence when it is active.
///
/// Shared by the builder and by orchestration's pre-catalog-read gate so one
/// rule governs both.
pub fn validate_assemble_candidate_revisions(
    knowledge_entries: &[KnowledgeEntryForAssemble],
    capabilities: AssembleCapabilities,
) -> SpokeResult<()> {
    if !capabilities.exclude_injected && !capabilities.knowledge_view {
        return spoke_ok_unit();
    }
    let capability = if capabilities.exclude_injected {
        "spoke-assemble-exclusion"
    } else {
        "spoke-knowledge-view"
    };
    for knowledge_entry in knowledge_entries {
        let revision_in_domain = knowledge_entry
            .entry
            .revision
            .is_some_and(|revision| revision <= MAX_REVISION);
        if !revision_in_domain {
            let mut details = Map::new();
            details.insert(
                "entry_id".into(),
                Value::String(knowledge_entry.entry.entry_id.clone()),
            );
            details.insert("field".into(), Value::String("revision".into()));
            details.insert("capability".into(), Value::String(capability.into()));
            return spoke_reject(
                SpokeRejectCode::InvalidPacketInput,
                "Capability-gated assemble candidate must carry an exact integer revision in [0, 2^53]",
                Some(details),
            );
        }
    }
    spoke_ok_unit()
}

/// Select the candidates a packet may serve, in input order: exact-pair
/// exclusion under the negotiated capability, then `max_entries`.
///
/// Shared with orchestration so section catalogs are read only for survivors;
/// an invalid `max_entries` is not applied here and stays the builder's refusal.
pub fn select_assemble_survivors<'a>(
    knowledge_entries: &'a [KnowledgeEntryForAssemble],
    exclude_injected: Option<&[AssembleExclusionPair]>,
    max_entries: Option<usize>,
    capabilities: AssembleCapabilities,
) -> Vec<&'a KnowledgeEntryForAssemble> {
    let pairs: &[AssembleExclusionPair] = if capabilities.exclude_injected {
        exclude_injected.unwrap_or(&[])
    } else {
        &[]
    };
    let pair_index: std::collections::HashSet<(&str, u64)> = pairs
        .iter()
        .map(|pair| (pair.entry_id.as_str(), pair.revision))
        .collect();
    let mut survivors: Vec<&KnowledgeEntryForAssemble> = knowledge_entries
        .iter()
        .filter(|knowledge_entry| match knowledge_entry.entry.revision {
            Some(revision) => {
                !pair_index.contains(&(knowledge_entry.entry.entry_id.as_str(), revision))
            }
            None => true,
        })
        .collect();
    if let Some(max) = max_entries {
        if max >= 1 && max < survivors.len() {
            survivors.truncate(max);
        }
    }
    survivors
}

/// Input for `build_assemble_packet`.
pub struct BuildAssemblePacketInput<'a> {
    pub packet_id: &'a str,
    /// Already scope-authorized entries: disclosure filtering happens before cognition.
    pub knowledge_entries: &'a [KnowledgeEntryForAssemble],
    pub extensions: Option<&'a ExtensionMap>,
    pub max_entries: Option<usize>,
    /// Optional derivative cognitive selection applied to the authorized set.
    pub cognition_selection: Option<&'a spoke_schemas::CognitionSelection>,
    /// Required exactly for a current assessed projection; never a built-in policy.
    pub current_view_policy: Option<&'a dyn CurrentViewPolicy>,
    /// Exact pairs to exclude when the exclusion capability is active. The
    /// wire carrier is borrowed directly so the orchestrator never copies IDs.
    pub exclude_injected: Option<&'a [AssembleExclusionPair]>,
    /// Validated view request; view fields appear only when present and capable.
    pub knowledge_view: Option<&'a ValidatedKnowledgeViewRequest>,
    /// Authorized provider catalogs keyed by `(entry_id, revision)`.
    pub section_catalogs:
        Option<&'a HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>>>,
    /// Negotiated capabilities; revision composition and exclusion gate on these.
    pub capabilities: AssembleCapabilities,
}

/// Build a wire-valid `AssemblePacket` from KnowledgeEntries (order-preserving truncate only).
pub fn build_assemble_packet(
    input: BuildAssemblePacketInput<'_>,
) -> SpokeResult<AssemblePacket> {
    if input.packet_id.trim().is_empty() {
        let mut details = Map::new();
        details.insert("packetId".into(), Value::String(input.packet_id.into()));
        return spoke_reject(
            SpokeRejectCode::InvalidPacketInput,
            "packetId must be a non-empty string",
            Some(details),
        );
    }

    // The wire hint is a JSON-safe integer >= 1: zero and values past 2^53-1
    // are rejected here exactly as the Connect request gates reject them.
    if let Some(max) = input.max_entries {
        if max == 0 || (max as u64) > ((1u64 << 53) - 1) {
            let mut details = Map::new();
            details.insert("maxEntries".into(), Value::from(max as u64));
            return spoke_reject(
                SpokeRejectCode::InvalidPacketInput,
                "maxEntries must be a safe integer >= 1",
                Some(details),
            );
        }
    }

    for knowledge_entry in input.knowledge_entries {
        if let SpokeResult::Reject(reject) = validate_assemble_knowledge_entry(knowledge_entry) {
            return SpokeResult::Reject(reject);
        }
    }

    // Fail closed: a non-empty exclusion list without the negotiated
    // capability is never silently dropped (the orchestrator rejects the same
    // input).
    if !input.capabilities.exclude_injected
        && input
            .exclude_injected
            .is_some_and(|pairs| !pairs.is_empty())
    {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("exclude_injected".into()));
        details.insert(
            "capability".into(),
            Value::String("spoke-assemble-exclusion".into()),
        );
        return spoke_reject(
            SpokeRejectCode::InvalidPacketInput,
            "exclude_injected requires the negotiated spoke-assemble-exclusion capability",
            Some(details),
        );
    }

    // A requested view without the negotiated capability is never silently
    // served as a baseline entry (no requested layer is dropped).
    if input.knowledge_view.is_some() && !input.capabilities.knowledge_view {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("knowledge_view".into()));
        details.insert(
            "capability".into(),
            Value::String("spoke-knowledge-view".into()),
        );
        return spoke_reject(
            SpokeRejectCode::InvalidPacketInput,
            "knowledge_view requires the negotiated spoke-knowledge-view capability",
            Some(details),
        );
    }

    let compose_revision = input.capabilities.exclude_injected || input.capabilities.knowledge_view;
    if let SpokeResult::Reject(reject) = validate_assemble_candidate_revisions(
        input.knowledge_entries,
        input.capabilities,
    ) {
        return SpokeResult::Reject(reject);
    }

    // Survivors first: a dropped candidate must never need a catalog.
    let survivors = select_assemble_survivors(
        input.knowledge_entries,
        input.exclude_injected,
        input.max_entries,
        input.capabilities,
    );

    let mut entries = Vec::with_capacity(survivors.len());
    for knowledge_entry in survivors {
        match map_to_assemble_entry(&knowledge_entry.entry, &knowledge_entry.body_wire) {
            SpokeResult::Ok(mut entry) => {
                if compose_revision {
                    entry.revision = knowledge_entry.entry.revision;
                }
                if let Some(view) = input.knowledge_view {
                    // The revision gate above guarantees a concrete revision;
                    // an unversioned candidate never matches an authorized
                    // catalog. L0 reads no sections, so an L0-only view ignores
                    // caller catalogs and uses the pinned empty one.
                    let revision = knowledge_entry.entry.revision;
                    let l0_catalog = if view.layers.len() == 1 {
                        revision.map(|revision| KnowledgeViewSectionCatalog {
                            entry_id: knowledge_entry.entry.entry_id.clone(),
                            revision,
                            sections: Vec::new(),
                        })
                    } else {
                        None
                    };
                    let catalog = if view.layers.len() == 1 {
                        l0_catalog.as_ref()
                    } else {
                        input.section_catalogs.and_then(|catalogs| {
                            let revision = revision?;
                            catalogs
                                .get(&knowledge_entry.entry.entry_id)?
                                .get(&revision)
                        })
                    };
                    let Some(catalog) = catalog else {
                        let mut details = Map::new();
                        details.insert(
                            "entry_id".into(),
                            Value::String(knowledge_entry.entry.entry_id.clone()),
                        );
                        details.insert("field".into(), Value::String("sections".into()));
                        return spoke_reject(
                            SpokeRejectCode::InvalidPacketInput,
                            "provider section catalog missing for the pinned entry revision",
                            Some(details),
                        );
                    };
                    let projected =
                        match project_knowledge_view_entry(&knowledge_entry.entry, view, catalog) {
                            SpokeResult::Ok(projected) => projected,
                            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
                        };
                    entry.summary = projected.summary;
                    entry.layers = match wire_convert::<_, Vec<AssembleEntryLayersItem>>(
                        &projected.layers,
                    ) {
                        SpokeResult::Ok(layers) => Some(layers),
                        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
                    };
                    entry.outline = match projected.outline {
                        None => None,
                        Some(handles) => {
                            match wire_convert::<_, Vec<AssembleHydrationHandle>>(&handles) {
                                SpokeResult::Ok(outline) => Some(outline),
                                SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
                            }
                        }
                    };
                }
                entries.push(entry);
            }
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        }
    }

    // Optional derivative cognitive projection over the authorized source set.
    // Computed before exclusion and `max_entries` truncation: neither narrows
    // which authorized cognition was requested.
    let cognition: Option<PacketedCognitionProjection> = match input.cognition_selection {
        None => None,
        Some(selection) => {
            // This carrier supplies current cognition only; an unavailable view
            // rejects the whole build instead of returning a false empty result.
            if let SpokeResult::Reject(reject) =
                assert_supported_cognition_selection(Some(selection), "cognition_selection")
            {
                return SpokeResult::Reject(reject);
            }

            // Generated Rust re-declares the cognition family per wire module;
            // the established canonical-import rule converts at this boundary.
            let selection: CognitionSelectionWire = match wire_convert(selection) {
                SpokeResult::Ok(selection) => selection,
                SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
            };
            let authorized_entries: Vec<&KnowledgeEntry> = input
                .knowledge_entries
                .iter()
                .map(KnowledgeEntryForAssemble::entry)
                .collect();
            let records = match cognition_records_of_authorized_entries(&authorized_entries) {
                SpokeResult::Ok(records) => records,
                SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
            };
            let projection: CognitionProjectionWire =
                match project_cognition_records(&records, &selection, input.current_view_policy) {
                    SpokeResult::Ok(projection) => projection,
                    SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
                };
            match wire_convert(&projection) {
                SpokeResult::Ok(projection) => Some(projection),
                SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
            }
        }
    };

    // Exact-pair exclusion and `max_entries` ran before composition; stale,
    // duplicate, unauthorized, nonexistent and out-of-scope pairs were no-ops.
    let extensions = match extension_map_to_packet(input.extensions.unwrap_or(&HashMap::new())) {
        SpokeResult::Ok(extensions) => extensions,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    spoke_ok(AssemblePacket {
        cognition,
        entries,
        extensions,
        modules: HashMap::new(),
        packet_id: input.packet_id.into(),
        schema_version: default_schema_version(),
    })
}

fn extension_map_to_packet(
    extensions: &ExtensionMap,
) -> SpokeResult<HashMap<ExtensionKey, Map<String, Value>>> {
    let mut packet_extensions = HashMap::new();

    for (key, value) in extensions {
        let typed_key = match ExtensionKey::try_from(key.as_str()) {
            Ok(typed_key) => typed_key,
            Err(_) => {
                let mut details = Map::new();
                details.insert("field".into(), Value::String("extensions".into()));
                details.insert("namespace".into(), Value::String(key.clone()));
                return spoke_reject(
                    SpokeRejectCode::InvalidPacketInput,
                    format!("AssemblePacket extensions namespace must match ^[a-z][a-z0-9_-]*$"),
                    Some(details),
                );
            }
        };
        packet_extensions.insert(typed_key, value.clone());
    }

    spoke_ok(packet_extensions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use spoke_schemas::knowledge_entry::{KnowledgeEntryBody, KnowledgeEntryCanonicalName};

    fn make_knowledge_entry(overrides: impl FnOnce(&mut KnowledgeEntry)) -> KnowledgeEntry {
        let mut entry = KnowledgeEntry {
            adoption_anchor: None,
            body: KnowledgeEntryBody::default(),
            canonical_name: KnowledgeEntryCanonicalName::try_from("Mira Vale".to_owned()).unwrap(),
            created_at: None,
            disclosure: None,
            entry_id: "kb_1".into(),
            entry_type: "character".into(),
            extensions: HashMap::new(),
            modules: HashMap::new(),
            owner: None,
            revision: None,
            schema_version: NonZeroU64::new(1).unwrap(),
            source_anchor: None,
            status: "confirmed".into(),
            updated_at: None,
        };
        overrides(&mut entry);
        entry
    }

    fn entry_from_wire(wire: Value) -> KnowledgeEntryForAssemble {
        match KnowledgeEntryForAssemble::from_wire_json(wire) {
            SpokeResult::Ok(entry) => entry,
            SpokeResult::Reject(reject) => panic!("valid KnowledgeEntry wire JSON: {reject:?}"),
        }
    }

    fn unwrap_assemble_entry(entry: &KnowledgeEntryForAssemble) -> AssembleEntry {
        match knowledge_entry_to_assemble_entry(entry) {
            SpokeResult::Ok(mapped) => mapped,
            SpokeResult::Reject(reject) => panic!("assemble entry: {reject:?}"),
        }
    }

    #[test]
    fn maps_core_fields_with_snippet_from_wire_deserialize() {
        let entry = entry_from_wire(json!({
            "schema_version": 1,
            "entry_id": "kb_1",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "confirmed",
            "body": { "summary": "  Hero  " },
            "extensions": {}
        }));

        let mapped = unwrap_assemble_entry(&entry);

        assert_eq!(mapped.entry_id, "kb_1");
        assert_eq!(mapped.entry_type, "character");
        assert_eq!(mapped.canonical_name.as_str(), "Mira Vale");
        assert_eq!(mapped.snippet.as_deref(), Some("Hero"));
    }

    #[test]
    fn build_packet_snippet_from_wire_deserialize() {
        let entry = entry_from_wire(json!({
            "schema_version": 1,
            "entry_id": "kb_1",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "confirmed",
            "body": { "summary": "Hero" },
            "extensions": {}
        }));

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_snippet",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        assert!(result.is_ok());
        if let SpokeResult::Ok(packet) = result {
            assert_eq!(packet.entries.len(), 1);
            assert_eq!(packet.entries[0].snippet.as_deref(), Some("Hero"));
        }
    }

    #[test]
    fn rejects_null_body_in_build_packet_f002() {
        let entry = KnowledgeEntryForAssemble {
            entry: make_knowledge_entry(|_| {}),
            body_wire: Value::Null,
        };

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_5",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
            assert_eq!(reject.message, "KnowledgeEntry body must be an object");
        }
    }

    #[test]
    fn rejects_null_body_from_wire_json_f002() {
        let result = KnowledgeEntryForAssemble::from_wire_json(json!({
            "schema_version": 1,
            "entry_id": "kb_1",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "confirmed",
            "body": null,
            "extensions": {}
        }));

        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
            assert_eq!(reject.message, "KnowledgeEntry body must be an object");
        }
    }

    #[test]
    fn rejects_wire_json_with_non_string_summary() {
        let result = KnowledgeEntryForAssemble::from_wire_json(json!({
            "schema_version": 1,
            "entry_id": "kb_1",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "confirmed",
            "body": { "summary": 42 },
            "extensions": {}
        }));

        match result {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
            }
            SpokeResult::Ok(_) => panic!("expected reject for invalid summary type"),
        }
    }

    #[test]
    fn omits_snippet_for_whitespace_only_summary() {
        let entry = entry_from_wire(json!({
            "schema_version": 1,
            "entry_id": "kb_1",
            "entry_type": "character",
            "canonical_name": "Mira Vale",
            "status": "confirmed",
            "body": { "summary": "   " },
            "extensions": {}
        }));

        let mapped = unwrap_assemble_entry(&entry);
        assert!(mapped.snippet.is_none());
    }

    #[test]
    fn builds_packet_with_empty_list() {
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_1",
            knowledge_entries: &[],
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        assert!(result.is_ok());
        if let SpokeResult::Ok(packet) = result {
            assert_eq!(packet.packet_id, "pkt_1");
            assert_eq!(packet.schema_version.get(), 1);
            assert!(packet.entries.is_empty());
            assert!(packet.extensions.is_empty());
        }
    }

    #[test]
    fn truncates_entries_in_input_order() {
        let entries = vec![
            KnowledgeEntryForAssemble::from_entry(make_knowledge_entry(|entry| {
                entry.entry_id = "kb_a".into();
                entry.canonical_name =
                    KnowledgeEntryCanonicalName::try_from("A".to_owned()).unwrap();
            })),
            KnowledgeEntryForAssemble::from_entry(make_knowledge_entry(|entry| {
                entry.entry_id = "kb_b".into();
                entry.canonical_name =
                    KnowledgeEntryCanonicalName::try_from("B".to_owned()).unwrap();
            })),
            KnowledgeEntryForAssemble::from_entry(make_knowledge_entry(|entry| {
                entry.entry_id = "kb_c".into();
                entry.canonical_name =
                    KnowledgeEntryCanonicalName::try_from("C".to_owned()).unwrap();
            })),
        ];

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_2",
            knowledge_entries: &entries,
            extensions: None,
            max_entries: Some(2),
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        assert!(result.is_ok());
        if let SpokeResult::Ok(packet) = result {
            let ids: Vec<_> = packet.entries.iter().map(|entry| entry.entry_id.as_str()).collect();
            assert_eq!(ids, vec!["kb_a", "kb_b"]);
        }
    }

    #[test]
    fn max_entries_must_be_a_safe_integer_at_least_one() {
        let entries = vec![KnowledgeEntryForAssemble::from_entry(make_knowledge_entry(
            |entry| {
                entry.entry_id = "kb_a".into();
                entry.canonical_name =
                    KnowledgeEntryCanonicalName::try_from("A".to_owned()).unwrap();
            },
        ))];
        // Bounds are constructed in the u64 domain; a 32-bit `usize` cannot
        // represent the ceiling, so such a case is skipped rather than
        // subtracting on `usize`.
        let max_safe = (1u64 << 53) - 1;
        let too_large = 1u64 << 53;
        for (raw, should_reject) in [
            (0u64, true),
            (1, false),
            (max_safe, false),
            (too_large, true),
        ] {
            let Some(max_entries) = usize::try_from(raw).ok() else {
                continue;
            };
            let result = build_assemble_packet(BuildAssemblePacketInput {
                packet_id: "pkt_bound",
                knowledge_entries: &entries,
                extensions: None,
                max_entries: Some(max_entries),
                cognition_selection: None,
                current_view_policy: None,
                exclude_injected: None,
                knowledge_view: None,
                section_catalogs: None,
                capabilities: AssembleCapabilities::default(),
            });
            if should_reject {
                assert!(
                    result.is_reject(),
                    "max_entries {raw} must reject: {result:?}"
                );
            } else {
                assert!(
                    result.is_ok(),
                    "max_entries {raw} must succeed: {result:?}"
                );
            }
        }
    }

    #[test]
    fn passes_extensions_through() {
        let mut extensions = ExtensionMap::new();
        extensions.insert(
            "nexus".into(),
            Map::from_iter([("profile".into(), json!("chat"))]),
        );

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_3",
            knowledge_entries: &[],
            extensions: Some(&extensions),
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        assert!(result.is_ok());
        if let SpokeResult::Ok(packet) = result {
            let key = ExtensionKey::try_from("nexus").unwrap();
            assert_eq!(
                packet.extensions.get(&key).and_then(|m| m.get("profile")),
                Some(&json!("chat"))
            );
        }
    }

    #[test]
    fn rejects_invalid_extension_namespace_key() {
        let mut extensions = ExtensionMap::new();
        extensions.insert(
            "InvalidNamespace".into(),
            Map::from_iter([("profile".into(), json!("chat"))]),
        );

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_ext",
            knowledge_entries: &[],
            extensions: Some(&extensions),
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        }
    }

    #[test]
    fn rejects_empty_packet_id() {
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "  ",
            knowledge_entries: &[],
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        }
    }

    use crate::cognition::CurrentViewPolicy;
    use spoke_schemas::data::cognition::LineageCognitionRecord as SchemaRecord;

    struct FirstInputPolicy;

    impl CurrentViewPolicy for FirstInputPolicy {
        fn select(&self, assessments: &[&SchemaRecord]) -> Option<String> {
            assessments.first().map(|record| match record {
                SchemaRecord::BeliefRecordWithLineage(record) => record.record_id.to_string(),
                SchemaRecord::EpistemicAssessmentWithLineage(record) => record.record_id.to_string(),
                SchemaRecord::PerceptionRecordWithLineage(record) => record.record_id.to_string(),
            })
        }
    }

    fn cognition_record_json(entry_id: &str, record_id: &str) -> Value {
        json!({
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
        })
    }

    fn cognition_entry(entry_id: &str, record_id: &str) -> KnowledgeEntryForAssemble {
        entry_from_wire(json!({
            "schema_version": 1,
            "entry_id": entry_id,
            "entry_type": "character",
            "canonical_name": entry_id,
            "status": "confirmed",
            "body": {},
            "extensions": {},
            "modules": {
                "cognition": {
                    "records": [cognition_record_json(entry_id, record_id)],
                    "world_facts": [],
                    "extensions": {}
                }
            }
        }))
    }

    fn cognition_selection(view: &str) -> spoke_schemas::CognitionSelection {
        let wire = if view == "current" {
            json!({
                "view": view,
                "filter": {},
                "selection_policy": { "policy_id": "pol_first", "policy_version": "v1" }
            })
        } else {
            json!({ "view": view, "filter": {} })
        };
        serde_json::from_value(wire).expect("cognition selection deserializes")
    }

    #[test]
    fn packet_keeps_lineage_bound_spelling_across_the_year_boundary() {
        // QC2-001: a four-digit bound that crosses UTC year 10000 is valid
        // input. Normalizing it renders a five-digit year, so the packet must
        // carry the supplied spelling through projection and conversion.
        const BOUND: &str = "9999-12-31T23:30:00-01:00";
        let mut record = cognition_record_json("kb_lineage", "rec_lineage");
        record["valid_from"] = json!(BOUND);
        let entry = entry_from_wire(json!({
            "schema_version": 1,
            "entry_id": "kb_lineage",
            "entry_type": "character",
            "canonical_name": "kb_lineage",
            "status": "confirmed",
            "body": {},
            "extensions": {},
            "modules": {
                "cognition": {
                    "records": [record],
                    "world_facts": [],
                    "extensions": {}
                }
            }
        }));
        let selection = cognition_selection("current");

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_lineage",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: Some(&selection),
            current_view_policy: Some(&FirstInputPolicy),
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        let packet = match result {
            SpokeResult::Ok(packet) => packet,
            SpokeResult::Reject(reject) => {
                panic!("valid lineage bound must survive assemble: {reject:?}")
            }
        };
        let wire = serde_json::to_value(&packet).expect("packet serializes");
        assert_eq!(
            wire["cognition"]["items"][0]["assessments"][0]["valid_from"],
            json!(BOUND)
        );
    }

    #[test]
    fn recorded_at_view_rejects_instead_of_empty_projection() {
        let entry = cognition_entry("kb_a", "rec_a");
        let selection = cognition_selection("recorded_at");

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_recorded",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: Some(&selection),
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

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
                    Some("cognition_selection.view")
                );
            }
            SpokeResult::Ok(_) => panic!("unavailable recorded_at view must reject"),
        }
    }

    #[test]
    fn projection_covers_authorized_source_set_before_limit() {
        let entries = vec![
            cognition_entry("kb_a", "rec_a"),
            cognition_entry("kb_b", "rec_b"),
        ];
        let selection = cognition_selection("current");
        let policy = FirstInputPolicy;

        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_limit",
            knowledge_entries: &entries,
            extensions: None,
            max_entries: Some(1),
            cognition_selection: Some(&selection),
            current_view_policy: Some(&policy),
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: AssembleCapabilities::default(),
        });

        let SpokeResult::Ok(packet) = result else {
            panic!("limited packet must succeed");
        };
        assert_eq!(packet.entries.len(), 1);
        let projection = packet.cognition.expect("projection over the source set");
        assert_eq!(projection.items.len(), 2);
        assert_eq!(
            projection.items[0]
                .selection
                .as_ref()
                .map(|selection| selection.selected_record_id.as_str()),
            Some("rec_a")
        );
        assert_eq!(
            projection.items[1]
                .selection
                .as_ref()
                .map(|selection| selection.selected_record_id.as_str()),
            Some("rec_b")
        );
    }

    // Frozen vectors (fixtures/knowledge-ops/assemble-exclusion-vectors.json):
    // subjects entry-a rev 4, entry-b rev 5, entry-c rev 6, entry-zero rev 0,
    // entry-missing-revision (absent).
    fn vector_entry(
        entry_id: &str,
        name: &str,
        revision: Option<u64>,
    ) -> KnowledgeEntryForAssemble {
        KnowledgeEntryForAssemble::from_entry(make_knowledge_entry(|entry| {
            entry.entry_id = entry_id.into();
            entry.canonical_name = KnowledgeEntryCanonicalName::try_from(name.to_owned()).unwrap();
            entry.revision = revision;
        }))
    }

    fn exclusion_capabilities() -> AssembleCapabilities {
        AssembleCapabilities {
            exclude_injected: true,
            knowledge_view: false,
        }
    }

    fn build_with(
        entries: &[KnowledgeEntryForAssemble],
        capabilities: AssembleCapabilities,
        exclude_injected: Option<&[AssembleExclusionPair]>,
        max_entries: Option<usize>,
    ) -> SpokeResult<AssemblePacket> {
        build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_vector",
            knowledge_entries: entries,
            extensions: None,
            max_entries,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected,
            knowledge_view: None,
            section_catalogs: None,
            capabilities,
        })
    }

    fn pair(entry_id: &str, revision: u64) -> AssembleExclusionPair {
        AssembleExclusionPair {
            entry_id: entry_id.try_into().expect("non-empty entry id"),
            revision,
        }
    }

    #[test]
    fn composition_neither_emits_no_revision_member() {
        let entries = [vector_entry("entry-a", "A", Some(4))];
        let result = build_with(&entries, AssembleCapabilities::default(), None, None);

        let SpokeResult::Ok(packet) = result else {
            panic!("baseline build must succeed: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].revision, None);
        let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
        assert!(wire.get("revision").is_none());
    }

    #[test]
    fn composition_either_capability_emits_revision_exactly_once() {
        for capabilities in [
            exclusion_capabilities(),
            AssembleCapabilities {
                exclude_injected: false,
                knowledge_view: true,
            },
            AssembleCapabilities {
                exclude_injected: true,
                knowledge_view: true,
            },
        ] {
            let entries = [vector_entry("entry-a", "A", Some(4))];
            let result = build_with(&entries, capabilities, None, None);

            let SpokeResult::Ok(packet) = result else {
                panic!("capability build must succeed: {result:?}");
            };
            assert_eq!(packet.entries[0].revision, Some(4));
            let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
            assert_eq!(wire.get("revision"), Some(&json!(4)));
        }
    }

    #[test]
    fn absent_revision_baseline_keeps_unversioned_candidate() {
        let entries = [vector_entry(
            "entry-missing-revision",
            "Missing revision",
            None,
        )];
        let result = build_with(&entries, AssembleCapabilities::default(), None, None);

        let SpokeResult::Ok(packet) = result else {
            panic!("baseline build must succeed: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].revision, None);
    }

    #[test]
    fn absent_revision_fails_closed_with_fixed_capability_attribution() {
        for (capabilities, capability) in [
            (exclusion_capabilities(), "spoke-assemble-exclusion"),
            (
                AssembleCapabilities {
                    exclude_injected: false,
                    knowledge_view: true,
                },
                "spoke-knowledge-view",
            ),
            (
                AssembleCapabilities {
                    exclude_injected: true,
                    knowledge_view: true,
                },
                "spoke-assemble-exclusion",
            ),
        ] {
            let entries = [
                vector_entry("entry-a", "A", Some(4)),
                vector_entry("entry-missing-revision", "Missing revision", None),
            ];
            let result = build_with(&entries, capabilities, None, None);

            let SpokeResult::Reject(reject) = result else {
                panic!("absent revision must reject: {result:?}");
            };
            assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
            let details = reject.details.expect("absent revision details");
            assert_eq!(
                details.get("entry_id").and_then(Value::as_str),
                Some("entry-missing-revision")
            );
            assert_eq!(
                details.get("field").and_then(Value::as_str),
                Some("revision")
            );
            assert_eq!(
                details.get("capability").and_then(Value::as_str),
                Some(capability)
            );
        }
    }

    #[test]
    fn absent_revision_rejects_before_max_entries_truncation() {
        let entries = [
            vector_entry("entry-a", "A", Some(4)),
            vector_entry("entry-missing-revision", "Missing revision", None),
        ];
        let result = build_with(&entries, exclusion_capabilities(), None, Some(1));

        assert!(result.is_reject());
    }

    #[test]
    fn out_of_domain_revision_fails_closed() {
        // 2^53 + 1: past the exact-integer wire ceiling (negative and
        // fractional values are unrepresentable in `u64` and refused at decode).
        let entries = [vector_entry(
            "entry-bad",
            "Bad",
            Some(9_007_199_254_740_993),
        )];
        let result = build_with(&entries, exclusion_capabilities(), None, None);

        let SpokeResult::Reject(reject) = result else {
            panic!("out-of-domain revision must reject: {result:?}");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        let details = reject.details.expect("revision domain details");
        assert_eq!(
            details.get("entry_id").and_then(Value::as_str),
            Some("entry-bad")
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
    fn exclusion_pairs_without_capability_fail_closed() {
        let entries = [vector_entry("entry-a", "A", Some(4))];
        let pairs = [pair("entry-a", 4)];
        let result = build_with(
            &entries,
            AssembleCapabilities::default(),
            Some(&pairs),
            None,
        );

        let SpokeResult::Reject(reject) = result else {
            panic!("non-empty exclusion without capability must reject: {result:?}");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        let details = reject.details.expect("exclusion capability details");
        assert_eq!(
            details.get("field").and_then(Value::as_str),
            Some("exclude_injected")
        );
        assert_eq!(
            details.get("capability").and_then(Value::as_str),
            Some("spoke-assemble-exclusion")
        );
    }

    #[test]
    fn revision_zero_and_exact_ceiling_are_accepted() {
        let entries = [
            vector_entry("entry-zero", "Zero", Some(0)),
            vector_entry("entry-max", "Max", Some(1 << 53)),
        ];
        let result = build_with(&entries, exclusion_capabilities(), None, None);

        let SpokeResult::Ok(packet) = result else {
            panic!("boundary revisions must succeed: {result:?}");
        };
        assert_eq!(packet.entries[0].revision, Some(0));
        assert_eq!(packet.entries[1].revision, Some(1 << 53));
    }

    #[test]
    fn exact_pair_excludes_and_revision_zero_matches_only_zero() {
        let entries = [vector_entry("entry-a", "A", Some(4))];
        let pairs = [pair("entry-a", 4)];
        let result = build_with(&entries, exclusion_capabilities(), Some(&pairs), None);
        let SpokeResult::Ok(packet) = result else {
            panic!("exact exclusion must succeed: {result:?}");
        };
        assert!(packet.entries.is_empty());

        let zero = [vector_entry("entry-zero", "Zero", Some(0))];
        let zero_pairs = [pair("entry-zero", 0)];
        let result = build_with(&zero, exclusion_capabilities(), Some(&zero_pairs), None);
        let SpokeResult::Ok(packet) = result else {
            panic!("revision zero exclusion must succeed: {result:?}");
        };
        assert!(packet.entries.is_empty());
    }

    #[test]
    fn stale_pairs_are_no_ops() {
        for (entry_id, name, actual, stale) in [("entry-b", "B", 5, 4), ("entry-a", "A", 4, 5)] {
            let entries = [vector_entry(entry_id, name, Some(actual))];
            let pairs = [pair(entry_id, stale)];
            let result = build_with(&entries, exclusion_capabilities(), Some(&pairs), None);
            let SpokeResult::Ok(packet) = result else {
                panic!("stale pair must succeed: {result:?}");
            };
            assert_eq!(packet.entries.len(), 1);
            assert_eq!(packet.entries[0].entry_id, entry_id);
            assert_eq!(packet.entries[0].revision, Some(actual));
        }
    }

    #[test]
    fn duplicate_and_mixed_pairs_follow_exact_matching() {
        let entries = [vector_entry("entry-a", "A", Some(4))];
        let duplicates = [pair("entry-a", 4), pair("entry-a", 4)];
        let result = build_with(&entries, exclusion_capabilities(), Some(&duplicates), None);
        let SpokeResult::Ok(packet) = result else {
            panic!("duplicate pairs must succeed: {result:?}");
        };
        assert!(packet.entries.is_empty());

        let mixed = [pair("entry-a", 3), pair("entry-a", 4)];
        let result = build_with(&entries, exclusion_capabilities(), Some(&mixed), None);
        let SpokeResult::Ok(packet) = result else {
            panic!("mixed pairs must succeed: {result:?}");
        };
        assert!(packet.entries.is_empty());

        let entries_b = [vector_entry("entry-b", "B", Some(5))];
        let all_stale = [pair("entry-b", 3), pair("entry-b", 4)];
        let result = build_with(&entries_b, exclusion_capabilities(), Some(&all_stale), None);
        let SpokeResult::Ok(packet) = result else {
            panic!("all-stale pairs must succeed: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
    }

    #[test]
    fn unauthorized_nonexistent_and_out_of_scope_pairs_are_no_ops() {
        let entries = [vector_entry("entry-a", "A", Some(4))];
        for (entry_id, revision) in [
            ("entry-private", 7),
            ("entry-ghost", 1),
            ("entry-outside", 8),
        ] {
            let pairs = [pair(entry_id, revision)];
            let result = build_with(&entries, exclusion_capabilities(), Some(&pairs), None);
            let SpokeResult::Ok(packet) = result else {
                panic!("out-of-set pair must succeed: {result:?}");
            };
            assert_eq!(packet.entries.len(), 1);
            assert_eq!(packet.entries[0].entry_id, "entry-a");
        }
    }

    #[test]
    fn exclusion_runs_before_max_entries_and_keeps_cognition_on_source_set() {
        let entries = [
            vector_entry("entry-a", "A", Some(4)),
            vector_entry("entry-b", "B", Some(5)),
            vector_entry("entry-c", "C", Some(6)),
        ];
        let pairs = [pair("entry-a", 4)];
        let result = build_with(&entries, exclusion_capabilities(), Some(&pairs), Some(2));
        let SpokeResult::Ok(packet) = result else {
            panic!("ordered build must succeed: {result:?}");
        };
        let ids: Vec<_> = packet
            .entries
            .iter()
            .map(|entry| entry.entry_id.as_str())
            .collect();
        assert_eq!(ids, vec!["entry-b", "entry-c"]);

        let selection = cognition_selection("current");
        let policy = FirstInputPolicy;
        let cognition_entries = [
            cognition_entry("entry-a", "rec_a"),
            cognition_entry("entry-b", "rec_b"),
        ];
        let with_revisions: Vec<KnowledgeEntryForAssemble> = cognition_entries
            .into_iter()
            .map(|mut entry| {
                entry.entry.revision = Some(4);
                entry
            })
            .collect();
        let baseline = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_cog_baseline",
            knowledge_entries: &with_revisions,
            extensions: None,
            max_entries: None,
            cognition_selection: Some(&selection),
            current_view_policy: Some(&policy),
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: exclusion_capabilities(),
        });
        let excluded = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_cog_excluded",
            knowledge_entries: &with_revisions,
            extensions: None,
            max_entries: None,
            cognition_selection: Some(&selection),
            current_view_policy: Some(&policy),
            exclude_injected: Some(&pairs[..1]),
            knowledge_view: None,
            section_catalogs: None,
            capabilities: exclusion_capabilities(),
        });

        let (SpokeResult::Ok(baseline), SpokeResult::Ok(excluded)) = (baseline, excluded) else {
            panic!("cognition builds must succeed");
        };
        assert_eq!(
            serde_json::to_value(&baseline.cognition).expect("baseline cognition wire"),
            serde_json::to_value(&excluded.cognition).expect("excluded cognition wire"),
        );
        let excluded_ids: Vec<_> = excluded
            .entries
            .iter()
            .map(|entry| entry.entry_id.as_str())
            .collect();
        assert_eq!(excluded_ids, vec!["entry-b"]);
    }

    // Composition with `spoke-knowledge-view`: view fields appear only for a
    // requested view under the negotiated capability; `snippet` stays baseline.
    fn view_validated(
        layers: Vec<spoke_schemas::KnowledgeViewLayer>,
    ) -> ValidatedKnowledgeViewRequest {
        match crate::knowledge_view::validate_knowledge_view_request(
            &spoke_schemas::KnowledgeViewRequest { layers },
        ) {
            SpokeResult::Ok(view) => view,
            SpokeResult::Reject(reject) => panic!("view request must validate: {reject:?}"),
        }
    }

    fn view_section(section_id: &str, label: &str, text: &str) -> crate::knowledge_view::KnowledgeViewSection {
        crate::knowledge_view::KnowledgeViewSection {
            section_id: section_id.into(),
            label: label.into(),
            text: text.into(),
            byte_range: None,
            digest: None,
        }
    }

    fn view_catalog(
        entry_id: &str,
        revision: u64,
        sections: Vec<crate::knowledge_view::KnowledgeViewSection>,
    ) -> KnowledgeViewSectionCatalog {
        KnowledgeViewSectionCatalog {
            entry_id: entry_id.into(),
            revision,
            sections,
        }
    }

    fn view_catalogs(
        catalogs: Vec<KnowledgeViewSectionCatalog>,
    ) -> HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>> {
        let mut by_entry: HashMap<String, HashMap<u64, KnowledgeViewSectionCatalog>> =
            HashMap::new();
        for catalog in catalogs {
            by_entry
                .entry(catalog.entry_id.clone())
                .or_default()
                .insert(catalog.revision, catalog);
        }
        by_entry
    }

    fn view_entry() -> KnowledgeEntryForAssemble {
        let mut entry = make_knowledge_entry(|entry| {
            entry.entry_id = "entry-view".into();
            entry.canonical_name = KnowledgeEntryCanonicalName::try_from("View".to_owned()).unwrap();
            entry.revision = Some(4);
        });
        entry.body.summary = Some("  Hero  ".into());
        KnowledgeEntryForAssemble::from_entry(entry)
    }

    fn view_capabilities() -> AssembleCapabilities {
        AssembleCapabilities {
            exclude_injected: false,
            knowledge_view: true,
        }
    }

    #[test]
    fn view_l0_composes_verbatim_summary_without_a_caller_catalog() {
        let entry = view_entry();
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L0]);
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_l0",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: Some(&view),
            section_catalogs: None,
            capabilities: view_capabilities(),
        });

        let SpokeResult::Ok(packet) = result else {
            panic!("view build must succeed: {result:?}");
        };
        let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
        assert_eq!(wire["summary"], "  Hero  ");
        assert_eq!(wire["snippet"], "Hero");
        assert_eq!(wire["revision"], 4);
        assert_eq!(wire["layers"], json!(["l0"]));
        assert!(wire.get("outline").is_none());
    }

    #[test]
    fn view_l1_composes_provider_ordered_outline_handles() {
        let entry = view_entry();
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L1]);
        let catalogs = view_catalogs(vec![view_catalog(
            "entry-view",
            4,
            vec![
                view_section("first", "First", "Hello"),
                view_section("second", "Second", "World!"),
            ],
        )]);
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_l1",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: Some(&view),
            section_catalogs: Some(&catalogs),
            capabilities: view_capabilities(),
        });

        let SpokeResult::Ok(packet) = result else {
            panic!("view build must succeed: {result:?}");
        };
        let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
        assert_eq!(wire["layers"], json!(["l0", "l1"]));
        let outline = wire["outline"].as_array().expect("outline array");
        assert_eq!(outline.len(), 2);
        assert_eq!(outline[0]["section_id"], "first");
        assert_eq!(outline[0]["byte_size"], 5);
        assert_eq!(outline[1]["section_id"], "second");
        assert_eq!(outline[1]["byte_size"], 6);
    }

    #[test]
    fn view_capability_without_request_emits_only_revision() {
        let entries = [vector_entry("entry-a", "A", Some(4))];
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_unrequested",
            knowledge_entries: &entries,
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: None,
            section_catalogs: None,
            capabilities: view_capabilities(),
        });

        let SpokeResult::Ok(packet) = result else {
            panic!("view-capable build must succeed: {result:?}");
        };
        let wire = serde_json::to_value(&packet.entries[0]).expect("entry wire");
        assert_eq!(wire["revision"], 4);
        assert!(wire.get("summary").is_none());
        assert!(wire.get("layers").is_none());
        assert!(wire.get("outline").is_none());
    }

    #[test]
    fn requested_view_without_capability_rejects() {
        let entry = view_entry();
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L0]);
        let catalogs = view_catalogs(vec![view_catalog("entry-view", 4, Vec::new())]);
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_unnegotiated",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: Some(&view),
            section_catalogs: Some(&catalogs),
            capabilities: AssembleCapabilities::default(),
        });

        let SpokeResult::Reject(reject) = result else {
            panic!("unnegotiated view must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        let details = reject.details.expect("details");
        assert_eq!(details["field"], "knowledge_view");
        assert_eq!(details["capability"], "spoke-knowledge-view");
    }

    #[test]
    fn requested_l1_view_without_a_catalog_rejects() {
        let entry = view_entry();
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L1]);
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_no_catalog",
            knowledge_entries: std::slice::from_ref(&entry),
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: Some(&view),
            section_catalogs: None,
            capabilities: view_capabilities(),
        });

        let SpokeResult::Reject(reject) = result else {
            panic!("missing catalog must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
        let details = reject.details.expect("details");
        assert_eq!(details["entry_id"], "entry-view");
        assert_eq!(details["field"], "sections");
    }

    #[test]
    fn view_skips_the_catalog_of_an_excluded_candidate() {
        let entries = [
            vector_entry("entry-a", "A", Some(4)),
            vector_entry("entry-b", "B", Some(5)),
        ];
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L1]);
        let catalogs = view_catalogs(vec![view_catalog(
            "entry-b",
            5,
            vec![view_section("body", "Body", "b")],
        )]);
        let pairs = [pair("entry-a", 4)];
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_excluded_catalog",
            knowledge_entries: &entries,
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: Some(&pairs),
            knowledge_view: Some(&view),
            section_catalogs: Some(&catalogs),
            capabilities: AssembleCapabilities {
                exclude_injected: true,
                knowledge_view: true,
            },
        });

        let SpokeResult::Ok(packet) = result else {
            panic!("an excluded candidate must not fail through its catalog: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].entry_id, "entry-b");
    }

    #[test]
    fn view_skips_the_catalog_of_a_max_entries_dropped_candidate() {
        let entries = [
            vector_entry("entry-a", "A", Some(4)),
            vector_entry("entry-b", "B", Some(5)),
        ];
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L1]);
        let catalogs = view_catalogs(vec![view_catalog(
            "entry-a",
            4,
            vec![view_section("body", "Body", "a")],
        )]);
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_truncated_catalog",
            knowledge_entries: &entries,
            extensions: None,
            max_entries: Some(1),
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: Some(&view),
            section_catalogs: Some(&catalogs),
            capabilities: view_capabilities(),
        });

        let SpokeResult::Ok(packet) = result else {
            panic!("a truncated candidate must not fail through its catalog: {result:?}");
        };
        assert_eq!(packet.entries.len(), 1);
        assert_eq!(packet.entries[0].entry_id, "entry-a");
    }

    #[test]
    fn view_request_preserves_exclusion_attribution_for_absent_revision() {
        let entries = [
            vector_entry("entry-a", "A", Some(4)),
            vector_entry("entry-missing-revision", "Missing revision", None),
        ];
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L0]);
        let catalogs = view_catalogs(vec![view_catalog("entry-a", 4, Vec::new())]);
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_absent",
            knowledge_entries: &entries,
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

        let SpokeResult::Reject(reject) = result else {
            panic!("absent revision must reject");
        };
        let details = reject.details.expect("details");
        assert_eq!(details["entry_id"], "entry-missing-revision");
        assert_eq!(details["field"], "revision");
        assert_eq!(details["capability"], "spoke-assemble-exclusion");
    }

    #[test]
    fn catalog_identity_keeps_entry_and_revision() {
        let make = |revision: u64, summary: &str| {
            let mut entry = make_knowledge_entry(|entry| {
                entry.entry_id = "entry-dup".into();
                entry.canonical_name =
                    KnowledgeEntryCanonicalName::try_from("Dup".to_owned()).unwrap();
                entry.revision = Some(revision);
            });
            entry.body.summary = Some(summary.into());
            KnowledgeEntryForAssemble::from_entry(entry)
        };
        let rev4 = make(4, "v4");
        let rev5 = make(5, "v5");
        let entries = [rev4, rev5];
        let view = view_validated(vec![spoke_schemas::KnowledgeViewLayer::L1]);
        let catalogs = view_catalogs(vec![
            view_catalog(
                "entry-dup",
                4,
                vec![view_section("four", "Four", "a")],
            ),
            view_catalog(
                "entry-dup",
                5,
                vec![view_section("five", "Five", "bb")],
            ),
        ]);
        let result = build_assemble_packet(BuildAssemblePacketInput {
            packet_id: "pkt_view_pinned",
            knowledge_entries: &entries,
            extensions: None,
            max_entries: None,
            cognition_selection: None,
            current_view_policy: None,
            exclude_injected: None,
            knowledge_view: Some(&view),
            section_catalogs: Some(&catalogs),
            capabilities: view_capabilities(),
        });

        let SpokeResult::Ok(packet) = result else {
            panic!("pinned build must succeed: {result:?}");
        };
        let revisions: Vec<_> = packet.entries.iter().map(|entry| entry.revision).collect();
        assert_eq!(revisions, vec![Some(4), Some(5)]);
        let section_ids: Vec<_> = packet
            .entries
            .iter()
            .map(|entry| {
                serde_json::to_value(entry).expect("entry wire")["outline"][0]["section_id"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(section_ids, vec!["four", "five"]);
    }
}
