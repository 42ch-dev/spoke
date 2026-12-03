//! Capability-gated knowledge view projection (spoke-knowledge-view).
//!
//! Pure L0/L1 projection over an authorized `KnowledgeEntry`, a validated
//! `KnowledgeViewRequest`, and the provider-owned section catalog for the
//! entry's pinned revision. The provider owns section discovery, ids, labels,
//! text and outline order; this module only validates and packages those
//! facts into deterministic hydration handles.

use crate::result::{spoke_ok, spoke_reject, SpokeRejectCode, SpokeResult};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use spoke_schemas::data::knowledge_view::{
    HydrationHandleByteRange, HydrationHandleDigest, HydrationHandleDigestAlgorithm,
    HydrationHandleDigestValue, HydrationHandleLabel, HydrationHandleSectionId,
    KnowledgeViewEntryCanonicalName, KnowledgeViewEntryLayersItem,
};
use spoke_schemas::{
    HydrationHandle, KnowledgeEntry, KnowledgeViewEntry, KnowledgeViewEntryLayer,
    KnowledgeViewLayer, KnowledgeViewRequest,
};

/// Capability flag that gates the M4 view surface.
pub const KNOWLEDGE_VIEW_CAPABILITY: &str = "spoke-knowledge-view";

/// Largest exact revision/spans domain shared with TypeScript (`2^53`).
const MAX_REVISION: u64 = 1 << 53;

/// One provider-defined section of an entry's canonical representation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeViewSection {
    /// Opaque and stable only within one `(entry_id, revision)`.
    pub section_id: String,
    /// Required navigation text.
    pub label: String,
    /// Exact section text; its UTF-8 byte length becomes the handle `byte_size`.
    pub text: String,
    /// Optional half-open UTF-8 byte range within the canonical representation.
    pub byte_range: Option<KnowledgeViewSectionByteRange>,
    /// Optional digest over the exact UTF-8 section bytes.
    pub digest: Option<KnowledgeViewSectionDigest>,
}

/// Provider-declared half-open UTF-8 byte range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeViewSectionByteRange {
    pub start: i64,
    pub end: i64,
}

/// Provider-declared digest of the section bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeViewSectionDigest {
    pub algorithm: String,
    pub value: String,
}

/// Provider section catalog for exactly one `(entry_id, revision)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeViewSectionCatalog {
    pub entry_id: String,
    pub revision: u64,
    pub sections: Vec<KnowledgeViewSection>,
}

/// Shape-validated request: the layer set is now a canonical layer list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedKnowledgeViewRequest {
    pub layers: Vec<KnowledgeViewEntryLayer>,
}

fn invalid_input<T>(message: &str, details: Value) -> SpokeResult<T> {
    spoke_reject(
        SpokeRejectCode::InvalidInput,
        message,
        details.as_object().cloned(),
    )
}

fn invalid_packet_input<T>(message: &str, details: Value) -> SpokeResult<T> {
    spoke_reject(
        SpokeRejectCode::InvalidPacketInput,
        message,
        details.as_object().cloned(),
    )
}

fn section_reject<T>(
    entry_id: &str,
    field: &str,
    message: &str,
    section_id: Option<&str>,
) -> SpokeResult<T> {
    let mut details = Map::new();
    details.insert("entry_id".into(), Value::String(entry_id.to_string()));
    if let Some(section_id) = section_id {
        details.insert("section_id".into(), Value::String(section_id.to_string()));
    }
    details.insert("field".into(), Value::String(field.to_string()));
    spoke_reject(SpokeRejectCode::InvalidPacketInput, message, Some(details))
}

/// Shape-only layer validation: non-empty, unique, known layer strings.
///
/// `l2` is schema-valid here; whether the receiver can serve it is a separate
/// decision made only after shape validity (ADR: shape first, then gate).
pub fn validate_knowledge_view_layers(
    request: &KnowledgeViewRequest,
) -> SpokeResult<Vec<KnowledgeViewLayer>> {
    let layers = &request.layers;
    if layers.is_empty() {
        return invalid_input(
            "knowledge view layers must be a non-empty array",
            json!({ "field": "layers" }),
        );
    }
    let mut seen = [false; 3];
    for layer in layers {
        let index = match layer {
            KnowledgeViewLayer::L0 => 0,
            KnowledgeViewLayer::L1 => 1,
            KnowledgeViewLayer::L2 => 2,
        };
        if seen[index] {
            return invalid_input(
                "knowledge view layers must be unique",
                json!({ "field": "layers" }),
            );
        }
        seen[index] = true;
    }
    spoke_ok(layers.clone())
}

/// Validate the requested layer set.
///
/// Malformed sets (empty, duplicate, unknown value) are ordinary shape
/// failures: `INVALID_INPUT` with no `details.reason`. `l2` is schema-valid
/// but receiver-unsupported for get/list/assemble and is refused as
/// `unsupported_view_layer` after shape validity. No layer is silently dropped.
pub fn validate_knowledge_view_request(
    request: &KnowledgeViewRequest,
) -> SpokeResult<ValidatedKnowledgeViewRequest> {
    let layers = match validate_knowledge_view_layers(request) {
        SpokeResult::Ok(layers) => layers,
        SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
    };
    if layers.contains(&KnowledgeViewLayer::L2) {
        return invalid_input(
            "l2 is served only by knowledge.hydrate",
            json!({ "reason": "unsupported_view_layer", "layer": "l2" }),
        );
    }
    spoke_ok(ValidatedKnowledgeViewRequest {
        layers: if layers.contains(&KnowledgeViewLayer::L1) {
            vec![KnowledgeViewEntryLayer::L0, KnowledgeViewEntryLayer::L1]
        } else {
            vec![KnowledgeViewEntryLayer::L0]
        },
    })
}

fn is_lowercase_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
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

fn project_handle(
    entry_id: &str,
    revision: u64,
    section: &KnowledgeViewSection,
) -> SpokeResult<HydrationHandle> {
    if section.section_id.is_empty() {
        return section_reject(
            entry_id,
            "section_id",
            "provider section_id must be a non-empty string",
            None,
        );
    }
    if section.label.is_empty() {
        return section_reject(
            entry_id,
            "label",
            "provider section label must be a non-empty string",
            Some(&section.section_id),
        );
    }

    let byte_size = section.text.len() as i64;
    let byte_range = match &section.byte_range {
        None => None,
        Some(range) => {
            if range.start < 0
                || range.end > MAX_REVISION as i64
                || range.end < range.start
                || range.end - range.start != byte_size
            {
                return section_reject(
                    entry_id,
                    "byte_range",
                    "provider byte_range must be a consistent half-open UTF-8 range",
                    Some(&section.section_id),
                );
            }
            Some(HydrationHandleByteRange {
                start: range.start,
                end: range.end,
            })
        }
    };

    let digest = match &section.digest {
        None => None,
        Some(digest) => {
            if digest.algorithm != "sha256" || !is_lowercase_sha256_hex(&digest.value) {
                return section_reject(
                    entry_id,
                    "digest",
                    "provider digest must be a lowercase sha256 hex value",
                    Some(&section.section_id),
                );
            }
            if digest.value != sha256_hex(section.text.as_bytes()) {
                return section_reject(
                    entry_id,
                    "digest",
                    "provider digest does not match the section bytes",
                    Some(&section.section_id),
                );
            }
            let value = match HydrationHandleDigestValue::try_from(digest.value.clone()) {
                Ok(value) => value,
                Err(_) => {
                    return section_reject(
                        entry_id,
                        "digest",
                        "provider digest must be a lowercase sha256 hex value",
                        Some(&section.section_id),
                    )
                }
            };
            Some(HydrationHandleDigest {
                algorithm: HydrationHandleDigestAlgorithm::Sha256,
                value,
            })
        }
    };

    let section_id = match HydrationHandleSectionId::try_from(section.section_id.clone()) {
        Ok(value) => value,
        Err(_) => {
            return section_reject(
                entry_id,
                "section_id",
                "provider section_id must be a non-empty string",
                Some(&section.section_id),
            )
        }
    };
    let label = match HydrationHandleLabel::try_from(section.label.clone()) {
        Ok(value) => value,
        Err(_) => {
            return section_reject(
                entry_id,
                "label",
                "provider section label must be a non-empty string",
                Some(&section.section_id),
            )
        }
    };

    spoke_ok(HydrationHandle {
        entry_id: entry_id.to_string(),
        revision,
        section_id,
        label,
        byte_size,
        byte_range,
        digest,
    })
}

/// Project one authorized entry into its bare `KnowledgeViewEntry`.
///
/// The whole projection fails closed on an absent revision or malformed
/// provider catalog data: no candidate is silently dropped, and no partial
/// view is returned.
pub fn project_knowledge_view_entry(
    entry: &KnowledgeEntry,
    request: &ValidatedKnowledgeViewRequest,
    catalog: &KnowledgeViewSectionCatalog,
) -> SpokeResult<KnowledgeViewEntry> {
    let revision = match entry.revision {
        Some(revision) if revision <= MAX_REVISION => revision,
        _ => {
            return invalid_packet_input(
                "knowledge view candidate requires a concrete revision",
                json!({
                    "entry_id": entry.entry_id,
                    "field": "revision",
                    "capability": KNOWLEDGE_VIEW_CAPABILITY,
                }),
            )
        }
    };
    if catalog.entry_id != entry.entry_id || catalog.revision != revision {
        return invalid_packet_input(
            "provider section catalog does not match the pinned entry revision",
            json!({ "entry_id": entry.entry_id, "field": "sections" }),
        );
    }

    let canonical_name =
        match KnowledgeViewEntryCanonicalName::try_from(String::from(entry.canonical_name.clone()))
        {
            Ok(value) => value,
            Err(_) => {
                return invalid_packet_input(
                    "knowledge view canonical_name must be a non-empty string",
                    json!({ "entry_id": entry.entry_id, "field": "canonical_name" }),
                )
            }
        };
    let mut view = KnowledgeViewEntry {
        entry_id: entry.entry_id.clone(),
        entry_type: entry.entry_type.clone(),
        canonical_name,
        revision,
        summary: entry.body.summary.clone(),
        layers: vec![KnowledgeViewEntryLayersItem::L0],
        outline: None,
    };

    let carries_l1 = request
        .layers
        .iter()
        .any(|layer| *layer == KnowledgeViewEntryLayer::L1);
    if !carries_l1 {
        return spoke_ok(view);
    }

    let mut outline = Vec::with_capacity(catalog.sections.len());
    // Borrow the catalog's ids: the set outlives no handle and needs no clone.
    let mut seen_section_ids = std::collections::HashSet::with_capacity(catalog.sections.len());
    for section in &catalog.sections {
        match project_handle(&entry.entry_id, revision, section) {
            SpokeResult::Ok(handle) => {
                if !seen_section_ids.insert(section.section_id.as_str()) {
                    return section_reject(
                        &entry.entry_id,
                        "section_id",
                        "provider section_id must be unique within one revision",
                        Some(&handle.section_id),
                    );
                }
                outline.push(handle);
            }
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        }
    }
    view.layers = vec![
        KnowledgeViewEntryLayersItem::L0,
        KnowledgeViewEntryLayersItem::L1,
    ];
    view.outline = Some(outline);
    spoke_ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result::SpokeResult;
    use serde_json::json;

    const HELLO_DIGEST: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn entry(revision: Option<u64>) -> KnowledgeEntry {
        let mut value = json!({
            "schema_version": 1,
            "entry_id": "ke_1",
            "entry_type": "character",
            "canonical_name": "Ada",
            "status": "confirmed",
            "body": { "summary": "One-line summary" },
            "extensions": {},
        });
        if let Some(revision) = revision {
            value["revision"] = json!(revision);
        }
        serde_json::from_value(value).expect("entry fixture")
    }

    fn section() -> KnowledgeViewSection {
        KnowledgeViewSection {
            section_id: "intro".into(),
            label: "Introduction".into(),
            text: "Hello".into(),
            byte_range: None,
            digest: None,
        }
    }

    fn catalog(sections: Vec<KnowledgeViewSection>) -> KnowledgeViewSectionCatalog {
        KnowledgeViewSectionCatalog {
            entry_id: "ke_1".into(),
            revision: 3,
            sections,
        }
    }

    fn validated(layers: Vec<KnowledgeViewLayer>) -> ValidatedKnowledgeViewRequest {
        match validate_knowledge_view_request(&KnowledgeViewRequest { layers }) {
            SpokeResult::Ok(value) => value,
            SpokeResult::Reject(reject) => panic!("expected a validated request: {reject:?}"),
        }
    }

    fn l1() -> ValidatedKnowledgeViewRequest {
        ValidatedKnowledgeViewRequest {
            layers: vec![KnowledgeViewEntryLayer::L0, KnowledgeViewEntryLayer::L1],
        }
    }

    fn details(reject: &crate::result::SpokeReject) -> Map<String, Value> {
        reject.details.clone().expect("details")
    }

    #[test]
    fn validates_and_canonicalizes_layer_sets() {
        assert_eq!(
            validated(vec![KnowledgeViewLayer::L0]).layers,
            vec![KnowledgeViewEntryLayer::L0]
        );
        assert_eq!(
            validated(vec![KnowledgeViewLayer::L1]).layers,
            vec![KnowledgeViewEntryLayer::L0, KnowledgeViewEntryLayer::L1]
        );
        assert_eq!(
            validated(vec![KnowledgeViewLayer::L1, KnowledgeViewLayer::L0]).layers,
            validated(vec![KnowledgeViewLayer::L0, KnowledgeViewLayer::L1]).layers
        );
    }

    #[test]
    fn rejects_malformed_layer_sets_without_a_reason() {
        for layers in [
            vec![],
            vec![KnowledgeViewLayer::L0, KnowledgeViewLayer::L0],
            vec![KnowledgeViewLayer::L2, KnowledgeViewLayer::L2],
        ] {
            match validate_knowledge_view_request(&KnowledgeViewRequest { layers }) {
                SpokeResult::Reject(reject) => {
                    assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
                    assert_eq!(details(&reject).get("reason"), None);
                }
                SpokeResult::Ok(_) => panic!("malformed set was accepted"),
            }
        }
    }

    #[test]
    fn refuses_l2_with_the_named_semantic_refusal() {
        match validate_knowledge_view_request(&KnowledgeViewRequest {
            layers: vec![KnowledgeViewLayer::L2],
        }) {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
                let details = details(&reject);
                assert_eq!(
                    details.get("reason").and_then(Value::as_str),
                    Some("unsupported_view_layer")
                );
                assert_eq!(details.get("layer").and_then(Value::as_str), Some("l2"));
            }
            SpokeResult::Ok(_) => panic!("l2 was accepted"),
        }
    }

    #[test]
    fn projects_an_l0_card_without_an_outline() {
        let projected = project_knowledge_view_entry(
            &entry(Some(3)),
            &validated(vec![KnowledgeViewLayer::L0]),
            &catalog(vec![section()]),
        );
        match projected {
            SpokeResult::Ok(view) => {
                assert_eq!(view.entry_id, "ke_1");
                assert_eq!(view.entry_type, "character");
                assert_eq!(String::from(view.canonical_name.clone()), "Ada");
                assert_eq!(view.revision, 3);
                assert_eq!(view.summary.as_deref(), Some("One-line summary"));
                assert_eq!(view.layers, vec![KnowledgeViewEntryLayersItem::L0]);
                assert!(view.outline.is_none());
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn projects_an_l1_outline_in_provider_order() {
        let mut second = section();
        second.text = "Second".into();
        second.section_id = "b".into();
        second.label = "Second".into();
        let mut first = section();
        first.section_id = "a".into();
        first.label = "First".into();
        let projected =
            project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![second, first]));
        match projected {
            SpokeResult::Ok(view) => {
                assert_eq!(
                    view.layers,
                    vec![
                        KnowledgeViewEntryLayersItem::L0,
                        KnowledgeViewEntryLayersItem::L1
                    ]
                );
                let outline = view.outline.expect("outline");
                assert_eq!(outline.len(), 2);
                assert_eq!(&*outline[0].section_id, "b");
                assert_eq!(&*outline[0].label, "Second");
                assert_eq!(&*outline[1].section_id, "a");
                assert_eq!(outline[0].byte_size, 6);
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn emits_an_explicitly_present_empty_outline_for_a_sectionless_entry() {
        match project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![])) {
            SpokeResult::Ok(view) => {
                assert_eq!(
                    view.layers,
                    vec![
                        KnowledgeViewEntryLayersItem::L0,
                        KnowledgeViewEntryLayersItem::L1
                    ]
                );
                assert!(view.outline.is_some_and(|outline| outline.is_empty()));
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn measures_exact_utf8_byte_sizes() {
        let mut multibyte = section();
        multibyte.text = "é中🙂".into();
        match project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![multibyte])) {
            SpokeResult::Ok(view) => {
                assert_eq!(view.outline.expect("outline")[0].byte_size, 2 + 3 + 4);
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn accepts_zero_length_sections_and_zero_length_ranges() {
        let mut empty = section();
        empty.text = String::new();
        empty.byte_range = Some(KnowledgeViewSectionByteRange { start: 4, end: 4 });
        match project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![empty])) {
            SpokeResult::Ok(view) => {
                let handle = &view.outline.expect("outline")[0];
                assert_eq!(handle.byte_size, 0);
                let range = handle.byte_range.clone().expect("range");
                assert_eq!((range.start, range.end), (4, 4));
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn keeps_a_consistent_range_and_omits_a_rangeless_claim() {
        let mut ranged = section();
        ranged.byte_range = Some(KnowledgeViewSectionByteRange { start: 10, end: 15 });
        let mut rangeless = section();
        rangeless.section_id = "plain".into();
        rangeless.label = "Plain".into();
        match project_knowledge_view_entry(
            &entry(Some(3)),
            &l1(),
            &catalog(vec![ranged, rangeless]),
        ) {
            SpokeResult::Ok(view) => {
                let outline = view.outline.expect("outline");
                let range = outline[0].byte_range.clone().expect("range");
                assert_eq!((range.start, range.end), (10, 15));
                assert!(outline[1].byte_range.is_none());
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn accepts_range_endpoints_at_the_exact_domain_boundary() {
        let mut bounded = section();
        bounded.text = "abc".into();
        bounded.byte_range = Some(KnowledgeViewSectionByteRange {
            start: MAX_REVISION as i64 - 3,
            end: MAX_REVISION as i64,
        });
        match project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![bounded])) {
            SpokeResult::Ok(view) => {
                let range = view.outline.expect("outline")[0]
                    .byte_range
                    .clone()
                    .expect("range");
                assert_eq!(
                    (range.start, range.end),
                    (MAX_REVISION as i64 - 3, MAX_REVISION as i64)
                );
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn carries_a_matching_sha256_digest() {
        let mut hello = section();
        hello.text = "hello".into();
        hello.digest = Some(KnowledgeViewSectionDigest {
            algorithm: "sha256".into(),
            value: HELLO_DIGEST.into(),
        });
        match project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![hello])) {
            SpokeResult::Ok(view) => {
                let digest = view.outline.expect("outline")[0]
                    .digest
                    .clone()
                    .expect("digest");
                assert_eq!(digest.algorithm, HydrationHandleDigestAlgorithm::Sha256);
                assert_eq!(&*digest.value, HELLO_DIGEST);
            }
            SpokeResult::Reject(reject) => panic!("unexpected reject: {reject:?}"),
        }
    }

    #[test]
    fn rejects_malformed_provider_digests() {
        for value in [
            "A".repeat(64),
            "a".repeat(63),
            "a".repeat(64),
            String::new(),
        ] {
            let mut malformed = section();
            malformed.text = "hello".into();
            malformed.digest = Some(KnowledgeViewSectionDigest {
                algorithm: "sha256".into(),
                value,
            });
            match project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![malformed])) {
                SpokeResult::Reject(reject) => {
                    assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
                    assert_eq!(
                        details(&reject).get("field").and_then(Value::as_str),
                        Some("digest")
                    );
                }
                SpokeResult::Ok(_) => panic!("malformed digest was accepted"),
            }
        }

        let mut wrong_algorithm = section();
        wrong_algorithm.digest = Some(KnowledgeViewSectionDigest {
            algorithm: "sha512".into(),
            value: HELLO_DIGEST.into(),
        });
        assert!(project_knowledge_view_entry(
            &entry(Some(3)),
            &l1(),
            &catalog(vec![wrong_algorithm])
        )
        .is_reject());
    }

    #[test]
    fn rejects_malformed_provider_sections() {
        let mut empty_id = section();
        empty_id.section_id = String::new();
        let mut empty_label = section();
        empty_label.label = String::new();
        let mut mismatched = section();
        mismatched.byte_range = Some(KnowledgeViewSectionByteRange { start: 0, end: 4 });
        let mut negative = section();
        negative.byte_range = Some(KnowledgeViewSectionByteRange { start: -1, end: 4 });

        for malformed in [empty_id, empty_label, mismatched, negative] {
            match project_knowledge_view_entry(&entry(Some(3)), &l1(), &catalog(vec![malformed])) {
                SpokeResult::Reject(reject) => {
                    assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
                    assert_eq!(
                        details(&reject).get("entry_id").and_then(Value::as_str),
                        Some("ke_1")
                    );
                }
                SpokeResult::Ok(_) => panic!("malformed section was accepted"),
            }
        }
    }

    #[test]
    fn rejects_the_whole_projection_when_a_later_section_is_malformed() {
        let mut broken = section();
        broken.section_id = "broken".into();
        broken.label = String::new();
        match project_knowledge_view_entry(
            &entry(Some(3)),
            &l1(),
            &catalog(vec![section(), broken]),
        ) {
            SpokeResult::Reject(reject) => {
                assert_eq!(
                    details(&reject).get("section_id").and_then(Value::as_str),
                    Some("broken")
                );
            }
            SpokeResult::Ok(_) => panic!("partial projection was returned"),
        }
    }

    #[test]
    fn rejects_duplicate_section_ids_even_when_label_and_text_differ() {
        let mut duplicate = section();
        duplicate.label = "Other label".into();
        duplicate.text = "Other text".into();
        match project_knowledge_view_entry(
            &entry(Some(3)),
            &l1(),
            &catalog(vec![section(), duplicate]),
        ) {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
                let details = details(&reject);
                assert_eq!(
                    details.get("section_id").and_then(Value::as_str),
                    Some("intro")
                );
                assert_eq!(
                    details.get("field").and_then(Value::as_str),
                    Some("section_id")
                );
            }
            SpokeResult::Ok(_) => panic!("duplicate section id produced a partial outline"),
        }
    }

    #[test]
    fn rejects_mismatched_catalog_identity() {
        let mut mismatched = catalog(vec![section()]);
        mismatched.revision = 4;
        match project_knowledge_view_entry(&entry(Some(3)), &l1(), &mismatched) {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
                let details = details(&reject);
                assert_eq!(
                    details.get("field").and_then(Value::as_str),
                    Some("sections")
                );
            }
            SpokeResult::Ok(_) => panic!("mismatched catalog was accepted"),
        }
    }

    #[test]
    fn fails_closed_on_an_absent_capability_gated_revision() {
        match project_knowledge_view_entry(
            &entry(None),
            &validated(vec![KnowledgeViewLayer::L0]),
            &catalog(vec![]),
        ) {
            SpokeResult::Reject(reject) => {
                assert_eq!(reject.code, SpokeRejectCode::InvalidPacketInput);
                let details = details(&reject);
                assert_eq!(
                    details.get("entry_id").and_then(Value::as_str),
                    Some("ke_1")
                );
                assert_eq!(
                    details.get("field").and_then(Value::as_str),
                    Some("revision")
                );
                assert_eq!(
                    details.get("capability").and_then(Value::as_str),
                    Some(KNOWLEDGE_VIEW_CAPABILITY)
                );
            }
            SpokeResult::Ok(_) => panic!("absent revision was accepted"),
        }
    }
}
