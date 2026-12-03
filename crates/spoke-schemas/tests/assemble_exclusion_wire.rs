//! Boundary pins for the assemble exclusion wire members.
//!
//! `AssembleRequest.exclude_injected` is a closed array of exact
//! `(entry_id, revision)` pairs, and `AssembleEntry.revision` is optional but
//! not nullable: omission stays valid while an explicit `null` is refused.
//! These pins exercise the generated Rust carriers directly, so a decoder or
//! schema regression fails here rather than at an operation-level gate.

use serde_json::{json, Value};
use spoke_schemas::data::assemble_packet::AssemblePacket;
use spoke_schemas::ops::assemble_request::AssembleRequest;
use spoke_schemas::ops::assemble_response::AssembleResponse;

const REVISION_MAX: u64 = 9_007_199_254_740_992;

fn base_request() -> Value {
    json!({ "scope": { "scope_id": "scope_local" } })
}

fn request_with(pairs: Value) -> Result<AssembleRequest, serde_json::Error> {
    let mut request = base_request();
    request["exclude_injected"] = pairs;
    serde_json::from_value(request)
}

fn entry_without_revision() -> Value {
    json!({
        "entry_id": "ke_mira",
        "entry_type": "character",
        "canonical_name": "Mira",
    })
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
fn exact_pairs_decode_with_duplicates_and_repeated_entry_ids() {
    let decoded = request_with(json!([
        { "entry_id": "ke_dup", "revision": 1 },
        { "entry_id": "ke_dup", "revision": 1 },
        { "entry_id": "ke_dup", "revision": 2 },
        { "entry_id": "ke_zero", "revision": 0 },
        { "entry_id": "ke_max", "revision": REVISION_MAX },
    ]))
    .expect("valid pairs decode");

    let pairs = decoded.exclude_injected;
    assert_eq!(pairs.len(), 5);
    assert_eq!(&*pairs[0].entry_id, "ke_dup");
    assert_eq!(pairs[0].revision, 1);
    assert_eq!(pairs[1].revision, 1, "duplicate pair stays a second pair");
    assert_eq!(pairs[2].revision, 2, "repeated id keeps its own revision");
    assert_eq!(pairs[3].revision, 0, "revision 0 is a real revision");
    assert_eq!(pairs[4].revision, REVISION_MAX);
}

#[test]
fn absent_and_empty_exclusion_lists_are_equivalent() {
    let absent: AssembleRequest = serde_json::from_value(base_request()).expect("absent decodes");
    let empty = request_with(json!([])).expect("empty decodes");

    assert!(absent.exclude_injected.is_empty());
    assert!(empty.exclude_injected.is_empty());
    let encoded = serde_json::to_value(&empty).expect("empty request encodes");
    assert!(
        encoded.get("exclude_injected").is_none(),
        "an empty list serializes as absent: {encoded}"
    );
}

#[test]
fn invalid_pair_shapes_are_refused() {
    for (label, pairs) in [
        ("empty entry_id", json!([{ "entry_id": "", "revision": 1 }])),
        ("missing entry_id", json!([{ "revision": 1 }])),
        ("missing revision", json!([{ "entry_id": "ke_a" }])),
        ("extra pair member", json!([{ "entry_id": "ke_a", "revision": 1, "x": 1 }])),
        ("negative revision", json!([{ "entry_id": "ke_a", "revision": -1 }])),
        ("fractional revision", json!([{ "entry_id": "ke_a", "revision": 1.5 }])),
        (
            "revision above the ceiling",
            json!([{ "entry_id": "ke_a", "revision": REVISION_MAX + 1 }]),
        ),
        ("string revision", json!([{ "entry_id": "ke_a", "revision": "2" }])),
        ("null revision", json!([{ "entry_id": "ke_a", "revision": null }])),
        ("null list", json!(null)),
    ] {
        assert!(
            request_with(pairs).is_err(),
            "{label} must be refused by the generated request"
        );
    }
}

#[test]
fn packet_entry_revision_is_omitted_or_an_exact_integer() {
    let absent: AssemblePacket =
        serde_json::from_value(packet_with(entry_without_revision())).expect("omitted decodes");
    assert_eq!(absent.entries[0].revision, None);
    let encoded = serde_json::to_value(&absent).expect("packet encodes");
    assert!(
        encoded["entries"][0].get("revision").is_none(),
        "an omitted revision must not reappear: {encoded}"
    );

    for revision in [json!(0), json!(REVISION_MAX)] {
        let mut entry = entry_without_revision();
        entry["revision"] = revision.clone();
        let decoded: AssemblePacket =
            serde_json::from_value(packet_with(entry)).expect("exact revision decodes");
        assert_eq!(decoded.entries[0].revision, revision.as_u64());
    }

    for (label, revision) in [
        ("null", json!(null)),
        ("negative", json!(-1)),
        ("fractional", json!(1.5)),
        ("above the ceiling", json!(REVISION_MAX + 1)),
        ("string", json!("2")),
    ] {
        let mut entry = entry_without_revision();
        entry["revision"] = revision;
        assert!(
            serde_json::from_value::<AssemblePacket>(packet_with(entry)).is_err(),
            "{label} revision must be refused by the generated packet"
        );
    }
}

#[test]
fn response_entry_carrier_distinguishes_null_from_omission() {
    let omitted = json!({ "packet": packet_with(entry_without_revision()) });
    let decoded: AssembleResponse =
        serde_json::from_value(omitted.clone()).expect("omitted revision decodes");
    let encoded = serde_json::to_value(&decoded).expect("response encodes");
    assert_eq!(encoded, omitted, "omission round-trips byte-identically");

    let mut with_max = entry_without_revision();
    with_max["revision"] = json!(REVISION_MAX);
    let decoded: AssembleResponse =
        serde_json::from_value(json!({ "packet": packet_with(with_max) }))
            .expect("max revision decodes");
    let encoded = serde_json::to_value(&decoded).expect("response encodes");
    assert_eq!(encoded["packet"]["entries"][0]["revision"], json!(REVISION_MAX));

    let mut with_null = entry_without_revision();
    with_null["revision"] = json!(null);
    assert!(
        serde_json::from_value::<AssembleResponse>(json!({ "packet": packet_with(with_null) }))
            .is_err(),
        "an explicit null revision must be refused by the generated response"
    );
}
