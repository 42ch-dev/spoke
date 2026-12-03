//! Regression pins for the generated narrative Pack wire roots.
//!
//! The three Pack schemas declare an open extension-slot space with
//! `additionalProperties: {}`, never the permissive `true`: typify 0.10.1
//! only emits `#[serde(flatten)] extra` for an explicit empty schema, while
//! `true` silently drops unknown keys on typed decode -> encode. Extension
//! slots such as `product.custom` are product data and must round-trip
//! verbatim; the raw `ModuleMap` preserve helpers remain the byte-identical
//! path for callers that skip typed projection.

use serde_json::{json, Value};
use spoke_schemas::{
    DyadicOpenLoop, DyadicSlotItem, HostCapabilityManifest, NarrativeDyadicPack,
    NarrativeParticipantPack, NarrativeSharedPack, OpenLoop, SlotItem, SlotItemProvenance,
};

fn round_trip<Root>(value: &Value) -> Value
where
    Root: serde::de::DeserializeOwned + serde::Serialize,
{
    let decoded: Root = serde_json::from_value(value.clone()).expect("value decodes");
    serde_json::to_value(&decoded).expect("value encodes")
}

fn rejects_null<Root>(value: Value)
where
    Root: serde::de::DeserializeOwned,
{
    assert!(
        serde_json::from_value::<Root>(value).is_err(),
        "explicit null must be rejected"
    );
}

#[test]
fn contract_definitions_are_exported_from_crate_root() {
    let item: DyadicSlotItem = serde_json::from_value(json!({
        "item_key": "item_1",
        "counterparty_entry_id": "entry_bob",
    }))
    .expect("DyadicSlotItem is exported and decodes");
    let provenance: SlotItemProvenance = serde_json::from_value(json!({
        "references": [{ "kind": "principal", "namespace": "core", "id": "principal_1" }],
    }))
    .expect("SlotItemProvenance is exported and decodes");

    assert!(serde_json::to_value(&item).expect("encodes").is_object());
    assert_eq!(provenance.references.len(), 1);
}

#[test]
fn slot_item_empty_extensions_survives_and_absent_stays_absent() {
    let present = json!({ "item_key": "item_1", "extensions": {} });
    assert_eq!(round_trip::<SlotItem>(&present), present);

    let absent = json!({ "item_key": "item_1" });
    assert_eq!(round_trip::<SlotItem>(&absent), absent);

    rejects_null::<SlotItem>(json!({ "item_key": "item_1", "extensions": null }));
}

#[test]
fn dyadic_position_empty_extensions_survives_and_absent_stays_absent() {
    let present = json!({
        "relationship.position": {
            "item_key": "item_1",
            "counterparty_entry_id": "entry_bob",
            "extensions": {},
        },
    });
    assert_eq!(round_trip::<NarrativeDyadicPack>(&present), present);

    let absent = json!({
        "relationship.position": {
            "item_key": "item_1",
            "counterparty_entry_id": "entry_bob",
        },
    });
    assert_eq!(round_trip::<NarrativeDyadicPack>(&absent), absent);

    rejects_null::<NarrativeDyadicPack>(json!({
        "relationship.position": {
            "item_key": "item_1",
            "counterparty_entry_id": "entry_bob",
            "extensions": null,
        },
    }));
}

#[test]
fn participant_slot_empty_extensions_survives_and_absent_stays_absent() {
    let present = json!({ "user.goal": { "item_key": "goal_1", "extensions": {} } });
    assert_eq!(round_trip::<NarrativeParticipantPack>(&present), present);

    let absent = json!({ "user.goal": { "item_key": "goal_1" } });
    assert_eq!(round_trip::<NarrativeParticipantPack>(&absent), absent);

    rejects_null::<NarrativeParticipantPack>(json!({
        "user.goal": { "item_key": "goal_1", "extensions": null },
    }));
}

#[test]
fn shared_slot_empty_extensions_survives_and_absent_stays_absent() {
    let present = json!({ "storyworld.state": { "item_key": "state_1", "extensions": {} } });
    assert_eq!(round_trip::<NarrativeSharedPack>(&present), present);

    let absent = json!({ "storyworld.state": { "item_key": "state_1" } });
    assert_eq!(round_trip::<NarrativeSharedPack>(&absent), absent);

    rejects_null::<NarrativeSharedPack>(json!({
        "storyworld.state": { "item_key": "state_1", "extensions": null },
    }));
}


fn extension_slot() -> Value {
    json!({
        "nested": {
            "tags": ["alpha", "beta"],
            "depth": { "count": 2, "flag": true },
        },
    })
}

fn participant_container() -> Value {
    json!({
        "pack_version": 1,
        "psychometric_profile": "big-five",
        "velocity_tier": "steady",
        "user.goal": "become a pilot",
        "avatar.identity": {
            "item_key": "item_avatar_identity",
            "origin": "authored",
        },
        "product.custom": extension_slot(),
    })
}

fn dyadic_container() -> Value {
    json!({
        "pack_version": 1,
        "relationship.stage": "friendship",
        "relationship.position": {
            "item_key": "item_relationship_position",
            "counterparty_entry_id": "entry_bob",
            "origin": "authored",
        },
        "product.custom": extension_slot(),
    })
}

fn shared_container() -> Value {
    json!({
        "pack_version": 1,
        "storyworld.state": "besieged city",
        "memory.emotional_event": {
            "item_key": "item_emotional_event",
            "origin": "recorded",
        },
        "product.custom": extension_slot(),
    })
}

#[test]
fn participant_pack_round_trips_extension_slot() {
    let value = participant_container();
    let decoded: NarrativeParticipantPack =
        serde_json::from_value(value.clone()).expect("participant pack decodes");
    let encoded = serde_json::to_value(&decoded).expect("participant pack encodes");

    assert_eq!(encoded, value);
    assert_eq!(encoded["product.custom"], extension_slot());
}

#[test]
fn dyadic_pack_round_trips_extension_slot() {
    let value = dyadic_container();
    let decoded: NarrativeDyadicPack =
        serde_json::from_value(value.clone()).expect("dyadic pack decodes");
    let encoded = serde_json::to_value(&decoded).expect("dyadic pack encodes");

    assert_eq!(encoded, value);
    assert_eq!(encoded["product.custom"], extension_slot());
}

#[test]
fn shared_pack_round_trips_extension_slot() {
    let value = shared_container();
    let decoded: NarrativeSharedPack =
        serde_json::from_value(value.clone()).expect("shared pack decodes");
    let encoded = serde_json::to_value(&decoded).expect("shared pack encodes");

    assert_eq!(encoded, value);
    assert_eq!(encoded["product.custom"], extension_slot());
}

// Plan 3 lineage and validity members: a present `null` is invalid on the
// typed path (the schema admits a string or the shared `Timestamp` string), and
// the validity bounds keep their validated wire spelling because the frozen
// typed path promises every value survives decode -> encode.
const NARRATIVE_WIRE_MEMBERS: [&str; 3] =
    ["supersedes_item_key", "valid_from", "valid_until"];

#[test]
fn slot_item_wire_members_reject_explicit_null_and_accept_absence() {
    round_trip::<SlotItem>(&json!({ "item_key": "item_1" }));

    for member in NARRATIVE_WIRE_MEMBERS {
        rejects_null::<SlotItem>(json!({ "item_key": "item_1", (member): null }));
    }
}

#[test]
fn dyadic_slot_item_wire_members_reject_explicit_null() {
    for member in NARRATIVE_WIRE_MEMBERS {
        rejects_null::<DyadicSlotItem>(json!({
            "item_key": "item_1",
            "counterparty_entry_id": "entry_bob",
            (member): null,
        }));
        rejects_null::<NarrativeDyadicPack>(json!({
            "relationship.position": {
                "item_key": "item_1",
                "counterparty_entry_id": "entry_bob",
                (member): null,
            },
        }));
    }
}

#[test]
fn pack_roots_reject_explicit_null_for_item_wire_members() {
    for member in NARRATIVE_WIRE_MEMBERS {
        rejects_null::<NarrativeParticipantPack>(json!({
            "user.goal": { "item_key": "goal_1", (member): null },
        }));
        rejects_null::<NarrativeSharedPack>(json!({
            "memory.emotional_event": { "item_key": "event_1", (member): null },
        }));
    }
}

fn wire_spelling_value(item_key: &str) -> Value {
    json!({
        "item_key": item_key,
        "supersedes_item_key": "item_0",
        "valid_from": "2026-01-01T00:30:00+02:00",
        "valid_until": "2026-01-02T00:00:00.0000000002Z",
    })
}

#[test]
fn slot_item_validity_wire_spelling_survives_round_trip() {
    let value = wire_spelling_value("item_1");
    assert_eq!(round_trip::<SlotItem>(&value), value);
}

#[test]
fn pack_roots_preserve_validity_wire_spelling() {
    let participant = json!({ "user.goal": wire_spelling_value("goal_1") });
    assert_eq!(round_trip::<NarrativeParticipantPack>(&participant), participant);

    let shared = json!({ "memory.emotional_event": wire_spelling_value("event_1") });
    assert_eq!(round_trip::<NarrativeSharedPack>(&shared), shared);

    let mut dyadic_item = wire_spelling_value("position_1");
    dyadic_item["counterparty_entry_id"] = json!("entry_bob");
    let dyadic = json!({ "relationship.position": dyadic_item });
    assert_eq!(round_trip::<NarrativeDyadicPack>(&dyadic), dyadic);
}

fn open_loop_item(status: &str) -> Value {
    json!({
        "item_key": "loop_1",
        "provenance": {
            "references": [
                { "kind": "principal", "namespace": "core", "id": "principal_1" },
            ],
        },
        "status": status,
        "scope_kind": { "ns": "game", "id": "quest" },
        "statement": "Will the bridge hold?",
    })
}

fn resolved_open_loop_item() -> Value {
    let mut item = open_loop_item("resolved");
    item["resolution"] = json!({ "text": "The bridge held." });
    item["closed_at"] = json!("2026-12-03T00:00:00Z");
    item
}

#[test]
fn open_loop_contract_definitions_are_exported_from_crate_root() {
    let open = open_loop_item("open");
    let decoded: OpenLoop = serde_json::from_value(open.clone()).expect("OpenLoop decodes");
    assert_eq!(serde_json::to_value(&decoded).expect("OpenLoop encodes"), open);

    let resolved = resolved_open_loop_item();
    let decoded: OpenLoop = serde_json::from_value(resolved.clone()).expect("resolved decodes");
    assert_eq!(serde_json::to_value(&decoded).expect("encodes"), resolved);

    let mut dyadic = resolved.clone();
    dyadic["counterparty_entry_id"] = json!("entry_bob");
    let decoded: DyadicOpenLoop =
        serde_json::from_value(dyadic.clone()).expect("DyadicOpenLoop decodes");
    assert_eq!(serde_json::to_value(&decoded).expect("encodes"), dyadic);
}

#[test]
fn open_loop_resolution_round_trips_reference_and_inline_text() {
    let mut reference = open_loop_item("resolved");
    reference["resolution"] = json!({
        "kind": "knowledge_entry",
        "namespace": "core",
        "id": "knowledge_1",
    });
    reference["closed_at"] = json!("2026-12-03T00:00:00Z");
    assert_eq!(round_trip::<OpenLoop>(&reference), reference);

    let inline = resolved_open_loop_item();
    assert_eq!(round_trip::<OpenLoop>(&inline), inline);
}

#[test]
fn open_loop_slots_round_trip_legacy_v2_and_mixed_arrays() {
    let mut dyadic_v2 = resolved_open_loop_item();
    dyadic_v2["counterparty_entry_id"] = json!("entry_bob");
    let dyadic = json!({
        "pack_version": 2,
        "relationship.open_loop": [
            { "item_key": "legacy_1", "counterparty_entry_id": "entry_bob" },
            dyadic_v2,
        ],
    });
    assert_eq!(round_trip::<NarrativeDyadicPack>(&dyadic), dyadic);

    let shared = json!({
        "pack_version": 2,
        "storyworld.open_loop": [
            { "item_key": "legacy_1" },
            open_loop_item("open"),
        ],
    });
    assert_eq!(round_trip::<NarrativeSharedPack>(&shared), shared);

    let dyadic_v2_only = json!({
        "pack_version": 2,
        "relationship.open_loop": dyadic_v2,
    });
    assert_eq!(
        round_trip::<NarrativeDyadicPack>(&dyadic_v2_only),
        dyadic_v2_only
    );

    let shared_v2_only = json!({
        "pack_version": 2,
        "storyworld.open_loop": open_loop_item("open"),
    });
    assert_eq!(
        round_trip::<NarrativeSharedPack>(&shared_v2_only),
        shared_v2_only
    );
}

#[test]
fn open_loop_closed_at_is_presence_sensitive() {
    let absent = open_loop_item("open");
    assert_eq!(round_trip::<OpenLoop>(&absent), absent);

    let mut null = open_loop_item("resolved");
    null["closed_at"] = Value::Null;
    rejects_null::<OpenLoop>(null);

    let resolved = resolved_open_loop_item();
    assert_eq!(round_trip::<OpenLoop>(&resolved), resolved);
}

#[test]
fn open_loop_resolution_rejects_explicit_null() {
    let mut open = resolved_open_loop_item();
    open["resolution"] = Value::Null;
    rejects_null::<OpenLoop>(open);

    let mut dyadic_open = resolved_open_loop_item();
    dyadic_open["counterparty_entry_id"] = json!("entry_bob");
    dyadic_open["resolution"] = Value::Null;
    rejects_null::<DyadicOpenLoop>(dyadic_open);

    let mut dyadic_pack = resolved_open_loop_item();
    dyadic_pack["counterparty_entry_id"] = json!("entry_bob");
    dyadic_pack["resolution"] = Value::Null;
    rejects_null::<NarrativeDyadicPack>(json!({ "relationship.open_loop": dyadic_pack }));

    let mut shared_pack = resolved_open_loop_item();
    shared_pack["resolution"] = Value::Null;
    rejects_null::<NarrativeSharedPack>(json!({ "storyworld.open_loop": shared_pack }));

    let reference = json!({
        "kind": "principal",
        "namespace": "core",
        "id": "principal_1",
    });
    let mut open = resolved_open_loop_item();
    open["resolution"] = reference;
    assert_eq!(round_trip::<OpenLoop>(&open), open);

    let inline = resolved_open_loop_item();
    assert_eq!(round_trip::<OpenLoop>(&inline), inline);
}

#[test]
fn participant_slot_variants_keep_their_public_names() {
    use spoke_schemas::data::narrative_participant_pack::{
        NarrativeParticipantPackAvatarCapability, NarrativeParticipantPackAvatarIdentity, Shared0,
        Shared2,
    };

    let capability: NarrativeParticipantPackAvatarCapability =
        serde_json::from_value(json!({ "item_key": "item_1" })).expect("capability decodes");
    match capability {
        NarrativeParticipantPackAvatarCapability::Shared2(Shared2 { .. }) => {}
        other => panic!("unexpected avatar.capability variant: {other:?}"),
    }

    let capability_array: NarrativeParticipantPackAvatarCapability =
        serde_json::from_value(json!([{ "item_key": "item_1" }])).expect("array decodes");
    match capability_array {
        NarrativeParticipantPackAvatarCapability::Array(items) => {
            assert!(matches!(items.as_slice(), [Shared2 { .. }]));
        }
        other => panic!("unexpected avatar.capability array variant: {other:?}"),
    }

    let identity: NarrativeParticipantPackAvatarIdentity =
        serde_json::from_value(json!({ "item_key": "item_1" })).expect("identity decodes");
    match identity {
        NarrativeParticipantPackAvatarIdentity::Shared0(Shared0 { .. }) => {}
        other => panic!("unexpected avatar.identity variant: {other:?}"),
    }
}

#[test]
fn legacy_provenance_references_and_shared_history_variant_are_unchanged() {
    use spoke_schemas::data::narrative_shared_pack::{
        NarrativeSharedPackStoryworldHistory, Shared2,
    };
    use spoke_schemas::data::narrative_slot_item::CognitionReference;

    fn references_of(provenance: &SlotItemProvenance) -> &Vec<CognitionReference> {
        &provenance.references
    }

    let provenance: SlotItemProvenance = serde_json::from_value(json!({
        "references": [
            { "kind": "principal", "namespace": "core", "id": "principal_1" },
        ],
    }))
    .expect("SlotItemProvenance decodes");
    assert_eq!(references_of(&provenance).len(), 1);

    let single: NarrativeSharedPack = serde_json::from_value(json!({
        "storyworld.history": { "item_key": "history_1" },
    }))
    .expect("shared pack decodes");
    match single.storyworld_history {
        Some(NarrativeSharedPackStoryworldHistory::Shared2(Shared2 { .. })) => {}
        other => panic!("unexpected storyworld.history variant: {other:?}"),
    }

    let array: NarrativeSharedPack = serde_json::from_value(json!({
        "storyworld.history": [{ "item_key": "history_1" }],
    }))
    .expect("shared pack array decodes");
    match array.storyworld_history {
        Some(NarrativeSharedPackStoryworldHistory::Array(items)) => {
            assert!(matches!(items.as_slice(), [Shared2 { .. }]));
        }
        other => panic!("unexpected storyworld.history array variant: {other:?}"),
    }
}

/// A closed manifest carrying `module_packs`; the member is spliced raw so the
/// test controls its JSON number spelling.
fn manifest_with_packs(module_packs: &str) -> String {
    format!(
        r#"{{"schema_version":1,"host_id":"host_a","roles":["data-store"],"capabilities":["spoke-baseline"],"namespaces":["core"],"extensions":{{}},"module_packs":{module_packs}}}"#
    )
}

#[test]
fn module_packs_arrays_decode_integral_float_spellings() {
    let decoded: HostCapabilityManifest = serde_json::from_str(&manifest_with_packs(
        r#"{"participant":[1.0],"dyadic":[2e0],"shared":[0,9007199254740991]}"#,
    ))
    .expect("integral float spellings decode to the same Pack versions");
    let packs = decoded.module_packs.expect("present member stays present");
    assert_eq!(packs.participant.as_deref(), Some(&[1][..]));
    assert_eq!(packs.dyadic.as_deref(), Some(&[2][..]));
    assert_eq!(
        packs.shared.as_deref(),
        Some(&[0, 9_007_199_254_740_991][..])
    );

    let absent: HostCapabilityManifest = serde_json::from_str(
        r#"{"schema_version":1,"host_id":"host_a","roles":["data-store"],"capabilities":["spoke-baseline"],"namespaces":["core"],"extensions":{}}"#,
    )
    .expect("absent member decodes");
    assert!(
        absent.module_packs.is_none(),
        "absence is not an empty declaration"
    );

    let empty: HostCapabilityManifest =
        serde_json::from_str(&manifest_with_packs(r#"{"participant":[]}"#))
            .expect("explicit empty array decodes");
    assert_eq!(
        empty
            .module_packs
            .expect("present member")
            .participant
            .as_deref(),
        Some(&[][..]),
        "an explicit [] stays distinct from absence"
    );
}

#[test]
fn module_packs_member_is_strict_optional_in_both_generated_copies() {
    use spoke_schemas::connect::connect_hello::HostCapabilityManifest as HelloManifest;

    let null = manifest_with_packs("null");
    assert!(
        serde_json::from_str::<HostCapabilityManifest>(&null).is_err(),
        "standalone manifest: a present null is not absence"
    );
    assert!(
        serde_json::from_str::<HelloManifest>(&null).is_err(),
        "hello-inlined manifest: a present null is not absence"
    );

    let absent = r#"{"schema_version":1,"host_id":"host_a","roles":["data-store"],"capabilities":["spoke-baseline"],"namespaces":["core"],"extensions":{}}"#;
    assert!(
        serde_json::from_str::<HostCapabilityManifest>(absent)
            .expect("standalone manifest: absence decodes")
            .module_packs
            .is_none()
    );
    assert!(
        serde_json::from_str::<HelloManifest>(absent)
            .expect("hello-inlined manifest: absence decodes")
            .module_packs
            .is_none()
    );

    let empty = manifest_with_packs("{}");
    assert!(
        serde_json::from_str::<HostCapabilityManifest>(&empty)
            .expect("standalone manifest: an empty object is a present member")
            .module_packs
            .is_some()
    );
    assert!(
        serde_json::from_str::<HelloManifest>(&empty)
            .expect("hello-inlined manifest: an empty object is a present member")
            .module_packs
            .is_some()
    );
}

#[test]
fn module_packs_arrays_refuse_members_outside_the_integer_domain() {
    for member in ["1.5", "-1", "9007199254740992", "\"1\"", "true", "null"] {
        let raw = manifest_with_packs(&format!(r#"{{"participant":[{member}]}}"#));
        assert!(
            serde_json::from_str::<HostCapabilityManifest>(&raw).is_err(),
            "Pack member {member} must be refused"
        );
    }
    assert!(
        serde_json::from_str::<HostCapabilityManifest>(&manifest_with_packs(
            r#"{"participant":null}"#
        ))
        .is_err(),
        "an explicit null array is not an absent member"
    );
}
