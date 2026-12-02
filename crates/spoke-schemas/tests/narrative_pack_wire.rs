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
    DyadicSlotItem, NarrativeDyadicPack, NarrativeParticipantPack, NarrativeSharedPack, SlotItem,
    SlotItemProvenance,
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
