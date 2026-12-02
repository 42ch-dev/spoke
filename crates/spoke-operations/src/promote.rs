//! Promote acceptance validation and apply.

use crate::result::{spoke_ok, spoke_ok_unit, spoke_reject, SpokeRejectCode, SpokeResult};
use crate::util::{validate_anchor_schema_versions, validate_revision_wire, validate_source_anchor};
use serde_json::{json, Map, Value};
use spoke_schemas::integers::{REVISION_MAX, SCHEMA_VERSION_MAX};
use spoke_schemas::knowledge_entry::KnowledgeEntry;
use spoke_schemas::promote_request::PromoteRequest;

const TERMINAL_KNOWLEDGE_ENTRY_STATUSES: &[&str] = &["merged", "deleted"];

fn validate_revision(candidate_wire: &Value) -> SpokeResult<()> {
    validate_revision_wire(candidate_wire.get("revision"))
}

fn validate_knowledge_entry_shape(candidate: &KnowledgeEntry) -> SpokeResult<()> {
    let schema_version = candidate.schema_version.get();
    if schema_version < 1 || schema_version > SCHEMA_VERSION_MAX {
        let mut details = Map::new();
        details.insert("schema_version".into(), json!(schema_version));
        return spoke_reject(
            SpokeRejectCode::InvalidInput,
            "KnowledgeEntry schema_version must be an integer in [1, 2^53-1]",
            Some(details),
        );
    }

    let anchors = validate_anchor_schema_versions(candidate);
    if anchors.is_reject() {
        return anchors;
    }

    if candidate.entry_id.is_empty() {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("entry_id".into()));
        return spoke_reject(
            SpokeRejectCode::MissingRequiredField,
            "KnowledgeEntry entry_id must be a non-empty string",
            Some(details),
        );
    }

    if candidate.entry_type.is_empty() {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("entry_type".into()));
        return spoke_reject(
            SpokeRejectCode::MissingRequiredField,
            "KnowledgeEntry entry_type must be a non-empty string",
            Some(details),
        );
    }

    if candidate.canonical_name.as_str().trim().is_empty() {
        return spoke_reject(
            SpokeRejectCode::EmptyCanonicalName,
            "KnowledgeEntry canonical_name must be non-empty",
            None,
        );
    }

    if TERMINAL_KNOWLEDGE_ENTRY_STATUSES.contains(&candidate.status.as_str()) {
        let mut details = Map::new();
        details.insert("status".into(), Value::String(candidate.status.clone()));
        return spoke_reject(
            SpokeRejectCode::CandidateTerminalStatus,
            format!("Candidate KnowledgeEntry has terminal status: {}", candidate.status),
            Some(details),
        );
    }

    if candidate.status != "provisional" {
        let mut details = Map::new();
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

    spoke_ok_unit()
}

fn request_target_equals_candidate(
    candidate: &KnowledgeEntry,
    target_id: Option<&str>,
) -> bool {
    target_id.is_some_and(|target| target == candidate.entry_id)
}

fn validate_promote_lifecycle(request: &PromoteRequest) -> SpokeResult<()> {
    let candidate_wire = match serde_json::to_value(&request.candidate) {
        Ok(wire) => wire,
        Err(_) => {
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                "PromoteRequest candidate is not serializable",
                None,
            );
        }
    };

    if let SpokeResult::Reject(reject) = validate_revision(&candidate_wire) {
        return SpokeResult::Reject(reject);
    }

    let candidate = match promote_candidate_as_data(&request.candidate) {
        SpokeResult::Ok(candidate) => candidate,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };

    let shape_result = validate_knowledge_entry_shape(&candidate);
    if shape_result.is_reject() {
        return shape_result;
    }

    if request_target_equals_candidate(&candidate, request.target_entry_id.as_deref()) {
        let mut details = Map::new();
        details.insert("entry_id".into(), Value::String(candidate.entry_id.clone()));
        if let Some(target) = &request.target_entry_id {
            details.insert("target_entry_id".into(), Value::String(target.clone()));
        }
        return spoke_reject(
            SpokeRejectCode::MergeTargetSelf,
            "target_entry_id must not equal candidate.entry_id",
            Some(details),
        );
    }

    spoke_ok_unit()
}

fn next_revision(candidate: &KnowledgeEntry) -> SpokeResult<u64> {
    match candidate.revision {
        None => spoke_ok(1),
        Some(revision) if revision >= REVISION_MAX => {
            let mut details = Map::new();
            details.insert("revision".into(), json!(revision));
            spoke_reject(
                SpokeRejectCode::InvalidInput,
                "KnowledgeEntry revision cannot be incremented past 2^53",
                Some(details),
            )
        }
        Some(revision) => spoke_ok(revision + 1),
    }
}

fn promote_candidate_as_data(
    candidate: &spoke_schemas::promote_request::KnowledgeEntry,
) -> SpokeResult<KnowledgeEntry> {
    let wire = match serde_json::to_value(candidate) {
        Ok(wire) => wire,
        Err(_) => {
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                "PromoteRequest candidate is not serializable",
                None,
            );
        }
    };

    if let SpokeResult::Reject(reject) = validate_revision(&wire) {
        return SpokeResult::Reject(reject);
    }

    match serde_json::from_value::<KnowledgeEntry>(wire) {
        Ok(entry) => spoke_ok(entry),
        Err(error) => spoke_reject(
            SpokeRejectCode::InvalidInput,
            format!("Invalid promote candidate KnowledgeEntry: {error}"),
            None,
        ),
    }
}

/// Validate promote request wire JSON before typed deserialize (maps revision/shape errors to rejects).
pub fn validate_promote_request_wire(wire: &Value) -> SpokeResult<()> {
    let candidate_wire = match wire.get("candidate") {
        Some(candidate) => candidate,
        None => {
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                "PromoteRequest candidate is required",
                None,
            );
        }
    };

    if !candidate_wire.is_object() {
        // The declared candidate is an object; the derived struct decoder
        // would also accept a positional sequence, skipping the raw gates.
        return spoke_reject(
            SpokeRejectCode::InvalidInput,
            "PromoteRequest candidate must be an object",
            None,
        );
    }

    if let SpokeResult::Reject(reject) = validate_revision(candidate_wire) {
        return SpokeResult::Reject(reject);
    }

    if let Some(source_anchor) = candidate_wire.get("source_anchor") {
        let validated = validate_source_anchor(source_anchor);
        if validated.is_reject() {
            return validated;
        }
    }

    let request: PromoteRequest = match serde_json::from_value(wire.clone()) {
        Ok(request) => request,
        Err(error) => {
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                format!("Invalid PromoteRequest wire JSON: {error}"),
                None,
            );
        }
    };

    validate_promote_lifecycle(&request)
}

/// Validate promote request shape and lifecycle rules.
pub fn validate_promote_request(request: &PromoteRequest) -> SpokeResult<()> {
    validate_promote_lifecycle(request)
}

/// Return promoted KnowledgeEntry view (`status: confirmed`, revision bumped); does not persist.
pub fn apply_promote_acceptance(request: &PromoteRequest) -> SpokeResult<KnowledgeEntry> {
    if let SpokeResult::Reject(reject) = validate_promote_lifecycle(request) {
        return SpokeResult::Reject(reject);
    }

    let mut promoted = match promote_candidate_as_data(&request.candidate) {
        SpokeResult::Ok(candidate) => candidate,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    promoted.status = "confirmed".into();
    let next = match next_revision(&promoted) {
        SpokeResult::Ok(revision) => revision,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    promoted.revision = Some(next);
    spoke_ok(promoted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spoke_schemas::knowledge_entry::{KnowledgeEntryBody, KnowledgeEntryCanonicalName};
    use std::collections::HashMap;
    use std::num::NonZeroU64;

    fn make_candidate(overrides: impl FnOnce(&mut KnowledgeEntry)) -> KnowledgeEntry {
        let mut candidate = KnowledgeEntry {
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
            status: "provisional".into(),
            updated_at: None,
        };
        overrides(&mut candidate);
        candidate
    }

    fn make_request(overrides: impl FnOnce(&mut PromoteRequest)) -> PromoteRequest {
        let candidate = make_candidate(|_| {});
        let candidate = serde_json::from_value(serde_json::to_value(candidate).unwrap()).unwrap();
        let mut request = PromoteRequest {
            candidate,
            extensions: Some(spoke_schemas::promote_request::Shared2(HashMap::new())),
            target_entry_id: None,
        };
        overrides(&mut request);
        request
    }

    fn candidate_wire(overrides: impl FnOnce(&mut Map<String, Value>)) -> Value {
        let mut candidate = Map::from_iter([
            ("schema_version".into(), json!(1)),
            ("entry_id".into(), json!("kb_1")),
            ("entry_type".into(), json!("character")),
            ("canonical_name".into(), json!("Mira Vale")),
            ("status".into(), json!("provisional")),
            ("body".into(), json!({})),
            ("extensions".into(), json!({})),
        ]);
        overrides(&mut candidate);
        json!({
            "candidate": Value::Object(candidate),
            "extensions": {},
        })
    }

    #[test]
    fn accepts_valid_provisional_candidate() {
        assert!(validate_promote_request(&make_request(|_| {})).is_ok());
    }

    #[test]
    fn rejects_deleted_candidate() {
        let result = validate_promote_request(&make_request(|request| {
            request.candidate.status = "deleted".into();
        }));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::CandidateTerminalStatus);
        }
    }

    #[test]
    fn rejects_merged_candidate() {
        let result = validate_promote_request(&make_request(|request| {
            request.candidate.status = "merged".into();
        }));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::CandidateTerminalStatus);
        }
    }

    #[test]
    fn rejects_empty_canonical_name() {
        let result = validate_promote_request(&make_request(|request| {
            request.candidate.canonical_name =
                spoke_schemas::promote_request::KnowledgeEntryCanonicalName::try_from(
                    "   ".to_owned(),
                )
                .unwrap();
        }));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::EmptyCanonicalName);
        }
    }

    #[test]
    fn rejects_merge_target_equal_to_candidate() {
        let result = validate_promote_request(&make_request(|request| {
            request.target_entry_id = Some("kb_1".into());
        }));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::MergeTargetSelf);
        }
    }

    #[test]
    fn rejects_non_provisional_candidate() {
        let result = validate_promote_request(&make_request(|request| {
            request.candidate.status = "confirmed".into();
        }));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::CandidateNotProvisional);
        }
    }

    #[test]
    fn rejects_empty_entry_type() {
        let result = validate_promote_request(&make_request(|request| {
            request.candidate.entry_type.clear();
        }));
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::MissingRequiredField);
        }
    }

    #[test]
    fn rejects_string_revision_f001() {
        let wire = candidate_wire(|candidate| {
            candidate.insert("revision".into(), json!("2"));
        });
        let result = validate_promote_request_wire(&wire);
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        }
    }

    #[test]
    fn rejects_negative_revision_f003() {
        let wire = candidate_wire(|candidate| {
            candidate.insert("revision".into(), json!(-1));
        });
        let result = validate_promote_request_wire(&wire);
        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        }
    }

    /// The revision domain is asserted on the parsed value: an integral-float
    /// spelling is admitted, while an exact integer past `2^53` refuses
    /// instead of rounding back into the domain (qc3-05).
    #[test]
    fn revision_gate_accepts_integral_floats_and_refuses_exact_overflow() {
        for accepted in [json!(3.0), json!(9_007_199_254_740_992.0)] {
            let wire = candidate_wire(|candidate| {
                candidate.insert("revision".into(), accepted.clone());
            });
            assert!(validate_promote_request_wire(&wire).is_ok(), "{accepted}");
        }
        for refused in [json!(9007199254740993_u64), json!(1.5)] {
            let wire = candidate_wire(|candidate| {
                candidate.insert("revision".into(), refused.clone());
            });
            assert!(validate_promote_request_wire(&wire).is_reject(), "{refused}");
        }
    }

    #[test]
    fn promotes_provisional_candidate_to_confirmed() {
        let result = apply_promote_acceptance(&make_request(|_| {}));
        assert!(result.is_ok());
        if let SpokeResult::Ok(value) = result {
            assert_eq!(value.status, "confirmed");
            assert_eq!(value.canonical_name.as_str(), "Mira Vale");
        }
    }

    #[test]
    fn bumps_revision_from_none_to_one() {
        let result = apply_promote_acceptance(&make_request(|request| {
            request.candidate.revision = None;
        }));
        assert!(result.is_ok());
        if let SpokeResult::Ok(value) = result {
            assert_eq!(value.revision, Some(1));
        }
    }

    #[test]
    fn bumps_revision_from_two_to_three() {
        let result = apply_promote_acceptance(&make_request(|request| {
            request.candidate.revision = Some(2);
        }));
        assert!(result.is_ok());
        if let SpokeResult::Ok(value) = result {
            assert_eq!(value.revision, Some(3));
        }
    }

    #[test]
    fn enforces_schema_version_and_revision_ceilings() {
        let wire = candidate_wire(|candidate| {
            candidate.insert("schema_version".into(), json!(SCHEMA_VERSION_MAX));
        });
        assert!(validate_promote_request_wire(&wire).is_ok());
        let wire = candidate_wire(|candidate| {
            candidate.insert("schema_version".into(), json!(SCHEMA_VERSION_MAX + 1));
        });
        assert!(validate_promote_request_wire(&wire).is_reject());

        // The revision member itself is in [0, 2^53].
        let wire = candidate_wire(|candidate| {
            candidate.insert("revision".into(), json!(REVISION_MAX));
        });
        assert!(validate_promote_request_wire(&wire).is_ok());
        let wire = candidate_wire(|candidate| {
            candidate.insert("revision".into(), json!(REVISION_MAX + 1));
        });
        assert!(validate_promote_request_wire(&wire).is_reject());

        // Bumping must not leave the domain: 2^53-1 promotes to 2^53, a
        // candidate already at 2^53 cannot be promoted.
        let result = apply_promote_acceptance(&make_request(|request| {
            request.candidate.revision = Some(REVISION_MAX - 1);
        }));
        if let SpokeResult::Ok(value) = result {
            assert_eq!(value.revision, Some(REVISION_MAX));
        } else {
            panic!("expected 2^53-1 to promote to 2^53");
        }
        let result = apply_promote_acceptance(&make_request(|request| {
            request.candidate.revision = Some(REVISION_MAX);
        }));
        assert!(result.is_reject());
    }

    /// The promote request decode is the SourceAnchor validator on this
    /// path: closed object, `sha256` enum, 64-hex digest and non-empty
    /// snapshot strings (TS `isValidSourceAnchor`).
    #[test]
    fn source_anchor_vectors_match_closed_shape() {
        let hex = "a".repeat(64);
        let anchor = |extra: Value| {
            let mut anchor = json!({
                "schema_version": 1,
                "source_id": "src_1",
                "extensions": {},
            });
            anchor
                .as_object_mut()
                .expect("anchor object")
                .extend(extra.as_object().expect("extra object").clone());
            anchor
        };
        let digest = |value: &str| json!({ "algorithm": "sha256", "value": value });
        let check = |anchor: Value| {
            let wire = candidate_wire(|candidate| {
                candidate.insert("source_anchor".into(), anchor);
            });
            validate_promote_request_wire(&wire)
        };

        for accepted in [
            anchor(json!({})),
            anchor(json!({ "span_digest": digest(&hex) })),
            anchor(json!({ "source_snapshot": { "system": "git", "revision": "4f3c1a0" } })),
            anchor(json!({ "source_snapshot": { "revision": "v1.2.3" } })),
            anchor(json!({
                "span": { "start": 0, "end": 12 },
                "label": "Act I",
                "mime_type": "text/plain",
                "span_digest": digest(&hex),
                "source_snapshot": { "system": "git", "revision": "4f3c1a0" },
            })),
        ] {
            assert!(check(accepted).is_ok());
        }

        for refused in [
            anchor(json!({ "span_digest": digest(&"A".repeat(64)) })),
            anchor(json!({ "span_digest": digest(&"a".repeat(63)) })),
            anchor(json!({ "span_digest": digest(&"a".repeat(65)) })),
            anchor(json!({ "span_digest": { "value": hex.clone() } })),
            anchor(json!({ "span_digest": { "algorithm": "md5", "value": hex.clone() } })),
            anchor(json!({ "span_digest": { "algorithm": "sha256" } })),
            anchor(json!({ "span_digest": { "algorithm": "sha256", "value": hex.clone(), "salt": "x" } })),
            anchor(json!({ "source_snapshot": { "system": "git" } })),
            anchor(json!({ "source_snapshot": { "revision": "" } })),
            anchor(json!({ "source_snapshot": { "system": "", "revision": "abc" } })),
            anchor(json!({ "source_snapshot": { "system": "git", "revision": "abc", "ref": "main" } })),
            anchor(json!({ "span": { "start": 0, "end": 1, "unit": "char" } })),
            anchor(json!({ "content_digest": "x" })),
            anchor(json!({ "source_id": 7 })),
            anchor(json!({ "span_digest": ["sha256", hex.clone()] })),
            anchor(json!({ "source_snapshot": ["4f3c1a0", "git"] })),
            anchor(json!({ "span_digest": null })),
            anchor(json!({ "span": [1.0, 2.0] })),
            anchor(json!({ "source_snapshot": { "revision": "v1", "system": null } })),
            anchor(json!({ "span_digest": { "algorithm": { "sha256": null }, "value": hex.clone() } })),
            anchor(json!({ "schema_version": 0 })),
            anchor(json!({ "extensions": null })),
            anchor(json!({ "extensions": { "Product": {} } })),
            anchor(json!({ "extensions": { "product": "x" } })),
            json!({ "schema_version": 1, "source_id": "src_1" }),
            json!([]),
        ] {
            assert!(check(refused.clone()).is_reject(), "accepted: {refused}");
        }
    }

    /// A positional `candidate` sequence skips the named revision and anchor
    /// lookups; the enclosing shape is required before them.
    #[test]
    fn refuses_positional_candidate_with_malformed_anchor() {
        const CANDIDATE_MEMBERS: [&str; 15] = [
            "adoption_anchor",
            "body",
            "canonical_name",
            "created_at",
            "disclosure",
            "entry_id",
            "entry_type",
            "extensions",
            "modules",
            "owner",
            "revision",
            "schema_version",
            "source_anchor",
            "status",
            "updated_at",
        ];
        let wire = |candidate: Value| json!({ "candidate": candidate, "extensions": {} });
        let positional = |anchor: Value| {
            let mut candidate = candidate_wire(|_| {});
            candidate["candidate"]
                .as_object_mut()
                .expect("candidate object")
                .extend([
                    ("modules".into(), json!({})),
                    ("source_anchor".into(), anchor),
                ]);
            let candidate = candidate["candidate"].clone();
            Value::Array(
                CANDIDATE_MEMBERS
                    .map(|member| candidate.get(member).cloned().unwrap_or(Value::Null))
                    .into(),
            )
        };

        for anchor in [
            Value::Null,
            json!([
                {},
                Value::Null,
                Value::Null,
                1,
                "src_1",
                Value::Null,
                Value::Null,
                Value::Null
            ]),
        ] {
            let candidate = positional(anchor);
            let decoded = serde_json::from_value::<PromoteRequest>(wire(candidate.clone()));
            assert!(
                decoded.is_ok(),
                "the positional wire form must decode, or this vector proves nothing: {decoded:?}"
            );
            assert!(
                validate_promote_request_wire(&wire(candidate)).is_reject(),
                "a positional candidate must refuse before the typed decode"
            );
        }

        // Preservation control: the declared object envelope still passes.
        assert!(validate_promote_request_wire(&candidate_wire(|_| {})).is_ok());
    }

    /// The provenance anchors carry their own `schema_version` members;
    /// the entry's SchemaVersion ceiling binds them through the real
    /// request gate — `2^53` refuses, `2^53-1` is accepted.
    #[test]
    fn enforces_nested_anchor_schema_version_ceiling() {
        for field in ["source_anchor", "adoption_anchor"] {
            let anchor = |version: u64| match field {
                "source_anchor" => json!({
                    "schema_version": version,
                    "source_id": "src",
                    "extensions": {},
                }),
                _ => json!({
                    "schema_version": version,
                    "source_entry_id": "src",
                    "source_revision": 1,
                    "source_scope_id": "s",
                    "extensions": {},
                }),
            };
            let wire = candidate_wire(|candidate| {
                candidate.insert(field.into(), anchor(SCHEMA_VERSION_MAX));
            });
            assert!(
                validate_promote_request_wire(&wire).is_ok(),
                "{field} schema_version 2^53-1 must be accepted"
            );
            let wire = candidate_wire(|candidate| {
                candidate.insert(field.into(), anchor(SCHEMA_VERSION_MAX + 1));
            });
            assert!(
                validate_promote_request_wire(&wire).is_reject(),
                "{field} schema_version 2^53 must be refused"
            );
        }
    }

    #[test]
    fn rejects_promote_when_revision_is_max() {
        let result = apply_promote_acceptance(&make_request(|request| {
            request.candidate.revision = Some(u64::MAX);
        }));

        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        }
    }

    #[test]
    fn does_not_set_updated_at() {
        let result = apply_promote_acceptance(&make_request(|_| {}));
        assert!(result.is_ok());
        if let SpokeResult::Ok(value) = result {
            assert!(value.updated_at.is_none());
        }
    }
}
