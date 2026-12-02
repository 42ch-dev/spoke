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
use spoke_schemas::{NarrativeDyadicPack, NarrativeParticipantPack, NarrativeSharedPack};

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
