//! Boundary pins for the knowledge view wire members (spoke-knowledge-view).
//!
//! The L1 `outline` is present iff a view response carries `l1`, and an entry
//! with no sections carries an explicitly present `[]`. These pins exercise the
//! generated Rust carriers directly, so a decoder or schema regression fails
//! here rather than at an operation-level gate.

use serde_json::{json, Value};
use spoke_schemas::data::assemble_packet::AssemblePacket;
use spoke_schemas::data::knowledge_view::{KnowledgeViewEntry, KnowledgeViewRequest};
use spoke_schemas::ops::assemble_request::AssembleRequest;
use spoke_schemas::ops::assemble_response::AssembleResponse;

const REVISION_MAX: u64 = 9_007_199_254_740_992;

fn handle_with(overrides: Value) -> Value {
    let mut handle = json!({
        "entry_id": "ke_mira",
        "revision": 3,
        "section_id": "sec_backstory",
        "label": "Backstory",
        "byte_size": 0,
    });
    for (key, value) in overrides.as_object().expect("overrides object") {
        handle[key] = value.clone();
    }
    handle
}

fn view_entry(overrides: Value) -> Value {
    let mut entry = json!({
        "entry_id": "ke_mira",
        "entry_type": "character",
        "canonical_name": "Mira",
        "revision": 3,
        "layers": ["l0"],
    });
    for (key, value) in overrides.as_object().expect("overrides object") {
        entry[key] = value.clone();
    }
    entry
}

fn packet_with(entry: Value) -> Value {
    json!({
        "schema_version": 1,
        "packet_id": "pkt_1",
        "entries": [entry],
        "extensions": {},
    })
}

#[test]
fn view_request_accepts_canonical_layer_sets_and_refuses_unknown_layers() {
    for layers in [
        json!(["l0"]),
        json!(["l1"]),
        json!(["l0", "l1"]),
        json!(["l1", "l0"]),
        json!(["l2"]),
    ] {
        let request: KnowledgeViewRequest =
            serde_json::from_value(json!({ "layers": layers })).expect("valid layer set decodes");
        assert!(!request.layers.is_empty());
    }

    // minItems/uniqueItems and canonical order are wire-schema facts; the
    // typed carrier keeps a plain `Vec` and only the closed layer vocabulary
    // is its duty.
    for layers in [json!(["l3"]), json!(["L0"])] {
        assert!(
            serde_json::from_value::<KnowledgeViewRequest>(json!({ "layers": layers })).is_err(),
            "an unknown layer is refused by the closed layer enum"
        );
    }
}

#[test]
fn sectionless_outline_round_trips_as_a_present_empty_array() {
    let decoded: KnowledgeViewEntry = serde_json::from_value(view_entry(json!({
        "layers": ["l0", "l1"],
        "outline": [],
    })))
    .expect("section-less L1 entry decodes");

    assert_eq!(
        decoded.outline.as_ref().map(|outline| outline.len()),
        Some(0),
        "an explicitly present empty outline stays present"
    );
    let encoded = serde_json::to_value(&decoded).expect("entry encodes");
    assert_eq!(
        encoded["outline"],
        json!([]),
        "an empty outline serializes as [], not as absence: {encoded}"
    );
}

#[test]
fn absent_outline_stays_absent_and_explicit_null_is_refused() {
    let decoded: KnowledgeViewEntry =
        serde_json::from_value(view_entry(json!({ "layers": ["l0"] })))
            .expect("L0 entry decodes");
    assert!(decoded.outline.is_none());
    let encoded = serde_json::to_value(&decoded).expect("entry encodes");
    assert!(
        encoded.get("outline").is_none(),
        "an absent outline is not serialized: {encoded}"
    );

    assert!(
        serde_json::from_value::<KnowledgeViewEntry>(view_entry(json!({
            "layers": ["l0", "l1"],
            "outline": null,
        })))
        .is_err(),
        "an explicit null outline is outside the schema"
    );
}

#[test]
fn view_handle_round_trips_its_byte_facts() {
    let entry: KnowledgeViewEntry = serde_json::from_value(view_entry(json!({
        "layers": ["l0", "l1"],
        "outline": [{
            "entry_id": "ke_mira",
            "revision": 3,
            "section_id": "sec_backstory",
            "label": "Backstory",
            "byte_size": 0,
            "byte_range": { "start": 7, "end": 7 },
            "digest": { "algorithm": "sha256", "value": "a".repeat(64) },
        }],
    })))
    .expect("pinned handle decodes");

    let encoded = serde_json::to_value(&entry).expect("entry encodes");
    let handle = &encoded["outline"][0];
    assert_eq!(handle["byte_size"], json!(0));
    assert_eq!(handle["byte_range"], json!({ "start": 7, "end": 7 }));
    assert_eq!(handle["digest"]["algorithm"], json!("sha256"));
}

#[test]
fn assemble_request_and_packet_carry_the_view_surface() {
    let request: AssembleRequest = serde_json::from_value(json!({
        "scope": { "scope_id": "scope_local" },
        "knowledge_view": { "layers": ["l0", "l1"] },
    }))
    .expect("assemble view request decodes");
    assert_eq!(
        request
            .knowledge_view
            .as_ref()
            .map(|view| view.layers.len()),
        Some(2)
    );

    let packet: AssemblePacket = serde_json::from_value(packet_with(json!({
        "entry_id": "ke_mira",
        "entry_type": "character",
        "canonical_name": "Mira",
        "revision": 3,
        "summary": "A cartographer.",
        "layers": ["l0", "l1"],
        "outline": [],
    })))
    .expect("assemble entry with an empty outline decodes");

    let encoded = serde_json::to_value(&packet).expect("packet encodes");
    assert_eq!(
        encoded["entries"][0]["outline"],
        json!([]),
        "assemble keeps a present empty outline: {encoded}"
    );
    assert_eq!(encoded["entries"][0]["summary"], json!("A cartographer."));
}

#[test]
fn handle_byte_domain_is_enforced_by_the_generated_carrier() {
    for byte_size in [json!(0), json!(REVISION_MAX)] {
        serde_json::from_value::<KnowledgeViewEntry>(view_entry(json!({
            "layers": ["l0", "l1"],
            "outline": [handle_with(json!({ "byte_size": byte_size }))],
        })))
        .expect("an in-domain byte size decodes");
    }

    for (label, byte_size) in [
        ("negative byte_size", json!(-1)),
        ("above-ceiling byte_size", json!(REVISION_MAX + 1)),
        ("fractional byte_size", json!(1.5)),
        ("string byte_size", json!("0")),
        ("null byte_size", json!(null)),
    ] {
        assert!(
            serde_json::from_value::<KnowledgeViewEntry>(view_entry(json!({
                "layers": ["l0", "l1"],
                "outline": [handle_with(json!({ "byte_size": byte_size }))],
            })))
            .is_err(),
            "{label} must be refused"
        );
    }

    for (label, byte_range) in [
        ("negative start", json!({ "start": -1, "end": 0 })),
        ("above-ceiling end", json!({ "start": 0, "end": REVISION_MAX + 1 })),
        ("fractional start", json!({ "start": 0.5, "end": 1 })),
    ] {
        assert!(
            serde_json::from_value::<KnowledgeViewEntry>(view_entry(json!({
                "layers": ["l0", "l1"],
                "outline": [handle_with(json!({ "byte_range": byte_range }))],
            })))
            .is_err(),
            "{label} must be refused"
        );
    }
}

#[test]
fn assemble_response_envelope_keeps_outline_presence_distinct() {
    let view_entry = json!({
        "entry_id": "ke_mira",
        "entry_type": "character",
        "canonical_name": "Mira",
        "revision": 3,
        "layers": ["l0", "l1"],
        "outline": [],
    });
    let decoded: AssembleResponse =
        serde_json::from_value(json!({ "packet": packet_with(view_entry) }))
            .expect("view envelope decodes");
    let encoded = serde_json::to_value(&decoded).expect("envelope encodes");
    assert_eq!(
        encoded["packet"]["entries"][0]["outline"],
        json!([]),
        "a present empty outline survives the response envelope: {encoded}"
    );

    let baseline_entry = json!({
        "entry_id": "ke_mira",
        "entry_type": "character",
        "canonical_name": "Mira",
    });
    let decoded: AssembleResponse =
        serde_json::from_value(json!({ "packet": packet_with(baseline_entry) }))
            .expect("baseline envelope decodes");
    let encoded = serde_json::to_value(&decoded).expect("envelope encodes");
    assert!(
        encoded["packet"]["entries"][0].get("outline").is_none(),
        "an absent outline stays absent through the response envelope: {encoded}"
    );

    let bad_handle = json!({
        "entry_id": "ke_mira",
        "entry_type": "character",
        "canonical_name": "Mira",
        "revision": 3,
        "layers": ["l0", "l1"],
        "outline": [handle_with(json!({ "byte_size": -1 }))],
    });
    assert!(
        serde_json::from_value::<AssembleResponse>(json!({ "packet": packet_with(bad_handle) }))
            .is_err(),
        "the response copy enforces the byte domain too"
    );
}
