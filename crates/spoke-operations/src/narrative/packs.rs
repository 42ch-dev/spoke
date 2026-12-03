//! Shipped Narrative Pack inventory.
//!
//! Mirrors `packages/spoke-operations/src/narrative/packs.ts`: Pack ids,
//! independently versioned wire versions, reserved container metadata and the
//! known-slot topology frozen by `.agents/specs/domain-profiles/narrative-pack-reference-bundle.md` § Runtime inventory.
//! Pure data — the Pack-aware validator consumes it later.

use crate::narrative::slot_item::{KnownMentalSlots, KnownSlotInventory, NarrativePackId};
use std::sync::LazyLock;

/// Pack ids in frozen order.
pub const NARRATIVE_PACK_IDS: [NarrativePackId; 3] = [
    NarrativePackId::Participant,
    NarrativePackId::Dyadic,
    NarrativePackId::Shared,
];

/// Independently versioned Pack wire versions.
pub const PARTICIPANT_PACK_VERSION: u64 = 1;
pub const DYADIC_PACK_VERSION: u64 = 2;
pub const SHARED_PACK_VERSION: u64 = 2;

/// Reserved container metadata keys, sorted in UTF-16 code-unit order.
pub const PARTICIPANT_RESERVED_METADATA: [&str; 3] =
    ["pack_version", "psychometric_profile", "velocity_tier"];

pub const DYADIC_RESERVED_METADATA: [&str; 1] = ["pack_version"];

pub const SHARED_RESERVED_METADATA: [&str; 1] = ["pack_version"];

/// Shipped known-slot inventory: 25 Participant slots across the nine mental
/// fields plus 10 Dyadic and 5 Shared slots. Arrays are sorted in UTF-16
/// code-unit order.
pub static NARRATIVE_PACK_INVENTORY: LazyLock<KnownSlotInventory> =
    LazyLock::new(|| KnownSlotInventory {
        mental: KnownMentalSlots {
            identity: strings(&["avatar.identity", "role.identity", "user.self.view"]),
            beliefs: strings(&[
                "user.history.significant",
                "user.psychology.pattern",
                "user.reality.context",
            ]),
            attention: strings(&["role.life_pattern", "user.preference.experience_focus"]),
            goals: strings(&["avatar.goal", "role.goal", "user.goal"]),
            intentions: strings(&[
                "role.affection_style",
                "role.expression_style",
                "user.preference.interaction",
                "user.support.pattern",
            ]),
            emotions: strings(&["role.inner_landscape", "user.preference.tension"]),
            dispositions: strings(&[
                "role.competence",
                "user.preference.life",
                "user.preference.relationship",
                "user.preference.story",
            ]),
            norms: strings(&["role.values_principles"]),
            constraints: strings(&["avatar.capability", "role.background", "role.social_network"]),
        },
        dyadic: strings(&[
            "relationship.emotional_residue",
            "relationship.framework",
            "relationship.gift",
            "relationship.milestone",
            "relationship.open_loop",
            "relationship.position",
            "relationship.significant_contribution",
            "relationship.stage",
            "relationship.state",
            "relationship.turning_point",
        ]),
        shared: strings(&[
            "collective.relationship",
            "memory.emotional_event",
            "storyworld.history",
            "storyworld.open_loop",
            "storyworld.state",
        ]),
    });

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};

    const MENTAL_FIELDS: [&str; 9] = [
        "identity",
        "beliefs",
        "attention",
        "goals",
        "intentions",
        "emotions",
        "dispositions",
        "norms",
        "constraints",
    ];

    fn repo_path(relative: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(relative)
    }

    fn read_json(path: &Path) -> Value {
        let raw = std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
    }

    fn fixture() -> Value {
        read_json(&repo_path("fixtures/narrative/pack-inventory-cases.json"))
    }

    fn schema(fixture: &Value, name: &str) -> Value {
        let dir = fixture["schema_dir"].as_str().expect("schema_dir");
        read_json(&repo_path(&format!("{dir}/{name}")))
    }

    fn sorted_utf16<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
        let mut values: Vec<&str> = values.into_iter().collect();
        values.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
        values
    }

    fn slot_keys(pack: &Value, reserved: &[String]) -> Vec<String> {
        let properties = pack["properties"].as_object().expect("properties");
        sorted_utf16(
            properties
                .keys()
                .map(String::as_str)
                .filter(|key| !reserved.iter().any(|name| name == key)),
        )
        .into_iter()
        .map(str::to_string)
        .collect()
    }

    fn json_strings(values: &[String]) -> Value {
        serde_json::to_value(values).expect("slots serialize")
    }

    fn fixture_strings(value: &Value) -> Vec<String> {
        value
            .as_array()
            .expect("fixture slot array")
            .iter()
            .map(|slot| slot.as_str().expect("fixture slot").to_string())
            .collect()
    }

    /// The wire alternatives every known slot must offer, in order.
    fn expected_slot_any_of(envelope_ref: &str) -> Value {
        json!([
            { "type": "string" },
            { "$ref": envelope_ref },
            { "type": "array", "items": { "$ref": envelope_ref } }
        ])
    }

    /// An open-loop slot adds the v2 record and one mixed legacy/v2 array branch.
    fn expected_open_loop_any_of(legacy_ref: &str, v2_ref: &str) -> Value {
        json!([
            { "type": "string" },
            { "$ref": legacy_ref },
            { "$ref": v2_ref },
            {
                "type": "array",
                "items": { "anyOf": [{ "$ref": legacy_ref }, { "$ref": v2_ref }] }
            }
        ])
    }

    fn assert_slot_envelopes(pack: &Value, slots: &[String], envelope_ref: &str) {
        let expected = expected_slot_any_of(envelope_ref);
        for slot in slots {
            assert_eq!(&pack["properties"][slot]["anyOf"], &expected, "slot {slot}");
        }
    }

    fn assert_open_loop_envelopes(
        pack: &Value,
        slots: &[String],
        open_loop_slot: &str,
        legacy_ref: &str,
        v2_ref: &str,
    ) {
        let plain = expected_slot_any_of(legacy_ref);
        let open_loop = expected_open_loop_any_of(legacy_ref, v2_ref);
        for slot in slots {
            let expected = if slot == open_loop_slot {
                &open_loop
            } else {
                &plain
            };
            assert_eq!(&pack["properties"][slot]["anyOf"], expected, "slot {slot}");
        }
    }

    /// Resolve a fixture declaration to a wire `$ref`, relative to its owning schema.
    fn open_loop_ref(slot_item_ref: &str, slot_item_schema: &str, definition: &Value) -> String {
        let schema = definition["definition_schema"].as_str().expect("definition schema");
        let path = definition["definition_path"]
            .as_array()
            .expect("definition path")
            .iter()
            .map(|segment| segment.as_str().expect("path segment"))
            .collect::<Vec<_>>()
            .join("/");
        if schema == slot_item_schema {
            format!("{slot_item_ref}#/{path}")
        } else {
            format!("#/{path}")
        }
    }

    #[test]
    fn pack_constants_match_the_frozen_inventory() {
        let fixture = fixture();
        let packs = &fixture["packs"];

        assert_eq!(
            NARRATIVE_PACK_IDS,
            [
                NarrativePackId::Participant,
                NarrativePackId::Dyadic,
                NarrativePackId::Shared
            ]
        );
        assert_eq!(PARTICIPANT_PACK_VERSION, packs["participant"]["version"].as_u64().unwrap());
        assert_eq!(DYADIC_PACK_VERSION, packs["dyadic"]["version"].as_u64().unwrap());
        assert_eq!(SHARED_PACK_VERSION, packs["shared"]["version"].as_u64().unwrap());

        for (actual, expected) in [
            (&PARTICIPANT_RESERVED_METADATA[..], &packs["participant"]["reserved_metadata"]),
            (&DYADIC_RESERVED_METADATA[..], &packs["dyadic"]["reserved_metadata"]),
            (&SHARED_RESERVED_METADATA[..], &packs["shared"]["reserved_metadata"]),
        ] {
            assert_eq!(fixture_strings(expected), actual);
        }

        let inventory = &*NARRATIVE_PACK_INVENTORY;
        let mental_slots = packs["participant"]["mental_slots"]
            .as_object()
            .expect("mental slots");
        for field in MENTAL_FIELDS {
            assert_eq!(
                inventory.mental.slots(field).expect("mental field"),
                fixture_strings(&mental_slots[field]),
                "mental field {field}"
            );
        }
        assert_eq!(inventory.dyadic, fixture_strings(&packs["dyadic"]["slots"]));
        assert_eq!(inventory.shared, fixture_strings(&packs["shared"]["slots"]));

        let participant: usize = MENTAL_FIELDS
            .iter()
            .map(|field| inventory.mental.slots(field).expect("mental field").len())
            .sum();
        assert_eq!(participant, packs["participant"]["slot_count"].as_u64().unwrap() as usize);
        assert_eq!(participant, 25);
        assert_eq!(inventory.dyadic.len(), 10);
        assert_eq!(inventory.shared.len(), 5);
    }

    #[test]
    fn every_inventory_array_is_sorted_and_unique() {
        let inventory = &*NARRATIVE_PACK_INVENTORY;
        let mut arrays: Vec<Vec<String>> = MENTAL_FIELDS
            .iter()
            .map(|field| inventory.mental.slots(field).expect("mental field").to_vec())
            .collect();
        arrays.push(inventory.dyadic.clone());
        arrays.push(inventory.shared.clone());

        let mut all: Vec<String> = Vec::new();
        for values in arrays {
            assert_eq!(
                sorted_utf16(values.iter().map(String::as_str)),
                values,
                "array is not in UTF-16 order"
            );
            all.extend(values);
        }
        let mut deduped = all.clone();
        deduped.sort();
        deduped.dedup();
        assert_eq!(deduped.len(), all.len(), "duplicate inventory slot");
    }

    #[test]
    fn schema_slot_sets_match_the_inventory() {
        let fixture = fixture();
        let packs = &fixture["packs"];
        let inventory = &*NARRATIVE_PACK_INVENTORY;

        let participant_reserved = fixture_strings(&packs["participant"]["reserved_metadata"]);
        let participant_schema = schema(&fixture, packs["participant"]["schema"].as_str().unwrap());
        let mut expected: Vec<String> = MENTAL_FIELDS
            .iter()
            .flat_map(|field| inventory.mental.slots(field).expect("mental field").iter().cloned())
            .collect();
        expected.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
        assert_eq!(
            slot_keys(&participant_schema, &participant_reserved),
            expected
        );
        assert_eq!(
            expected.len(),
            packs["participant"]["slot_count"].as_u64().unwrap() as usize
        );

        for pack in ["dyadic", "shared"] {
            let reserved = fixture_strings(&packs[pack]["reserved_metadata"]);
            let pack_schema = schema(&fixture, packs[pack]["schema"].as_str().unwrap());
            assert_eq!(
                slot_keys(&pack_schema, &reserved),
                fixture_strings(&packs[pack]["slots"]),
                "{pack} slots"
            );
        }
    }

    #[test]
    fn every_known_slot_references_its_pack_envelope() {
        let fixture = fixture();
        let packs = &fixture["packs"];
        let slot_item = schema(
            &fixture,
            fixture["envelope"]["slot_item_schema"].as_str().unwrap(),
        );
        let slot_item_ref = slot_item["$id"].as_str().expect("slot item $id");
        let definition = fixture["packs"]["dyadic"]["item_definition"]
            .as_array()
            .expect("item_definition");
        let dyadic_ref = format!(
            "#/{}/{}",
            definition[0].as_str().expect("definition section"),
            definition[1].as_str().expect("definition name")
        );

        let participant = schema(&fixture, packs["participant"]["schema"].as_str().unwrap());
        let participant_slots: Vec<String> = packs["participant"]["mental_slots"]
            .as_object()
            .expect("mental slots")
            .values()
            .flat_map(fixture_strings)
            .collect();
        assert_slot_envelopes(&participant, &participant_slots, slot_item_ref);

        let slot_item_schema = fixture["envelope"]["slot_item_schema"].as_str().unwrap();
        let dyadic_open_loop =
            open_loop_ref(slot_item_ref, slot_item_schema, &packs["dyadic"]["open_loop"]);
        assert_open_loop_envelopes(
            &schema(&fixture, packs["dyadic"]["schema"].as_str().unwrap()),
            &fixture_strings(&packs["dyadic"]["slots"]),
            packs["dyadic"]["open_loop"]["slot"].as_str().unwrap(),
            &dyadic_ref,
            &dyadic_open_loop,
        );

        let shared_open_loop =
            open_loop_ref(slot_item_ref, slot_item_schema, &packs["shared"]["open_loop"]);
        assert_open_loop_envelopes(
            &schema(&fixture, packs["shared"]["schema"].as_str().unwrap()),
            &fixture_strings(&packs["shared"]["slots"]),
            packs["shared"]["open_loop"]["slot"].as_str().unwrap(),
            slot_item_ref,
            &shared_open_loop,
        );
    }

    #[test]
    fn dyadic_slot_item_envelope_matches_slot_item() {
        let fixture = fixture();
        let envelope = &fixture["envelope"];
        let slot_item = schema(&fixture, envelope["slot_item_schema"].as_str().unwrap());
        let dyadic = schema(
            &fixture,
            fixture["packs"]["dyadic"]["schema"].as_str().unwrap(),
        );
        let definition = fixture["packs"]["dyadic"]["item_definition"]
            .as_array()
            .expect("item_definition");
        let dyadic_item = &dyadic[definition[0].as_str().expect("definition section")]
            [definition[1].as_str().expect("definition name")];
        let extra = envelope["extra_member"].as_str().unwrap();

        let slot_properties = slot_item["properties"].as_object().expect("properties");
        let dyadic_properties = dyadic_item["properties"].as_object().expect("properties");

        let mut expected: Vec<&str> = slot_properties.keys().map(String::as_str).collect();
        expected.push(extra);
        assert_eq!(
            sorted_utf16(dyadic_properties.keys().map(String::as_str)),
            sorted_utf16(expected)
        );

        for (member, subschema) in slot_properties {
            assert_eq!(
                dyadic_properties.get(member).unwrap_or_else(|| panic!("missing {member}")),
                subschema,
                "member {member}"
            );
        }

        let slot_required: Vec<&str> = slot_item["required"]
            .as_array()
            .expect("required")
            .iter()
            .map(|member| member.as_str().unwrap())
            .collect();
        let dyadic_required: Vec<&str> = dyadic_item["required"]
            .as_array()
            .expect("required")
            .iter()
            .map(|member| member.as_str().unwrap())
            .collect();
        let extra_required: Vec<&str> = dyadic_required
            .iter()
            .copied()
            .filter(|member| !slot_required.contains(member))
            .collect();
        assert_eq!(extra_required, [extra]);
        assert_eq!(dyadic_required, [slot_required.as_slice(), &[extra]].concat());

        assert_eq!(slot_item["additionalProperties"], Value::Bool(false));
        assert_eq!(dyadic_item["additionalProperties"], Value::Bool(false));

        let counterparty = dyadic_properties
            .get(extra)
            .unwrap_or_else(|| panic!("missing {extra}"));
        assert_eq!(counterparty["type"], json!("string"));
        assert_eq!(counterparty["minLength"], json!(1));
    }
    #[test]
    fn open_loop_schema_copies_the_slot_item_envelope() {
        let fixture = fixture();
        let slot_item = schema(
            &fixture,
            fixture["envelope"]["slot_item_schema"].as_str().unwrap(),
        );
        let open_loop = &slot_item["definitions"]["OpenLoop"];

        let slot_properties = slot_item["properties"].as_object().expect("properties");
        let open_properties = open_loop["properties"].as_object().expect("open properties");

        let mut expected: Vec<&str> = slot_properties.keys().map(String::as_str).collect();
        expected.extend([
            "status",
            "scope_kind",
            "statement",
            "resolution",
            "closed_at",
        ]);
        assert_eq!(
            sorted_utf16(open_properties.keys().map(String::as_str)),
            sorted_utf16(expected)
        );

        for (member, subschema) in slot_properties {
            assert_eq!(
                open_properties.get(member).unwrap_or_else(|| panic!("missing {member}")),
                subschema,
                "member {member}"
            );
        }

        assert_eq!(open_loop["additionalProperties"], Value::Bool(false));
        assert!(open_loop.get("allOf").is_none());
        assert_eq!(
            sorted_utf16(
                open_loop["required"]
                    .as_array()
                    .expect("required")
                    .iter()
                    .map(|member| member.as_str().unwrap())
            ),
            sorted_utf16(["item_key", "status", "scope_kind", "statement"])
        );
    }

    #[test]
    fn dyadic_open_loop_adds_only_the_counterparty_member() {
        let fixture = fixture();
        let slot_item = schema(
            &fixture,
            fixture["envelope"]["slot_item_schema"].as_str().unwrap(),
        );
        let dyadic = schema(
            &fixture,
            fixture["packs"]["dyadic"]["schema"].as_str().unwrap(),
        );
        let open_loop = &slot_item["definitions"]["OpenLoop"];
        let dyadic_open_loop = &dyadic["definitions"]["DyadicOpenLoop"];
        let extra = fixture["envelope"]["extra_member"].as_str().unwrap();

        let open_properties = open_loop["properties"].as_object().expect("open properties");
        let dyadic_properties = dyadic_open_loop["properties"]
            .as_object()
            .expect("dyadic open properties");

        let mut expected: Vec<&str> = open_properties.keys().map(String::as_str).collect();
        expected.push(extra);
        assert_eq!(
            sorted_utf16(dyadic_properties.keys().map(String::as_str)),
            sorted_utf16(expected)
        );
        for (member, subschema) in open_properties {
            assert_eq!(
                dyadic_properties
                    .get(member)
                    .unwrap_or_else(|| panic!("missing {member}")),
                subschema,
                "member {member}"
            );
        }
        assert!(open_properties.get(extra).is_none());
        assert_eq!(
            dyadic_properties[extra],
            dyadic["definitions"]["DyadicSlotItem"]["properties"][extra]
        );

        assert_eq!(
            sorted_utf16(
                dyadic_open_loop["required"]
                    .as_array()
                    .expect("required")
                    .iter()
                    .map(|member| member.as_str().unwrap())
            ),
            sorted_utf16(["item_key", extra, "status", "scope_kind", "statement"])
        );
        assert_eq!(
            dyadic_open_loop["additionalProperties"],
            Value::Bool(false)
        );
        assert!(dyadic_open_loop.get("allOf").is_none());
    }

    #[test]
    fn open_loop_scope_kind_copies_the_memory_subject_kind() {
        let fixture = fixture();
        let slot_item = schema(
            &fixture,
            fixture["envelope"]["slot_item_schema"].as_str().unwrap(),
        );
        let subject = schema(&fixture, "subject.schema.json");
        let subject_kind = &subject["properties"]["kind"];
        let scope_kind = &slot_item["definitions"]["OpenLoopScopeKind"];

        assert_eq!(scope_kind["type"], subject_kind["type"]);
        assert_eq!(
            scope_kind["additionalProperties"],
            subject_kind["additionalProperties"]
        );
        assert_eq!(
            sorted_utf16(
                scope_kind["required"]
                    .as_array()
                    .expect("required")
                    .iter()
                    .map(|member| member.as_str().unwrap())
            ),
            sorted_utf16(
                subject_kind["required"]
                    .as_array()
                    .expect("required")
                    .iter()
                    .map(|member| member.as_str().unwrap())
            )
        );
        let scope_properties = scope_kind["properties"].as_object().expect("properties");
        let subject_properties = subject_kind["properties"].as_object().expect("properties");
        assert_eq!(
            sorted_utf16(scope_properties.keys().map(String::as_str)),
            sorted_utf16(subject_properties.keys().map(String::as_str))
        );
        for member in ["ns", "id"] {
            assert_eq!(
                scope_properties[member],
                subject_properties[member],
                "member {member}"
            );
        }
    }

    #[test]
    fn open_loop_resolution_union_is_reference_or_inline_text() {
        let fixture = fixture();
        let slot_item = schema(
            &fixture,
            fixture["envelope"]["slot_item_schema"].as_str().unwrap(),
        );
        let resolution = &slot_item["definitions"]["OpenLoopResolution"];
        let any_of = resolution["anyOf"].as_array().expect("resolution anyOf");
        let slot_item_ref = slot_item["$id"].as_str().expect("slot item $id");
        let cognition_ref =
            slot_item_ref.replace("narrative-slot-item.schema.json", "cognition.schema.json");

        assert_eq!(any_of.len(), 2);
        assert_eq!(
            any_of[0],
            json!({ "$ref": format!("{cognition_ref}#/definitions/CognitionReference") })
        );
        assert_eq!(any_of[1]["type"], json!("object"));
        assert_eq!(any_of[1]["additionalProperties"], Value::Bool(false));
        assert_eq!(
            sorted_utf16(
                any_of[1]["required"]
                    .as_array()
                    .expect("required")
                    .iter()
                    .map(|member| member.as_str().unwrap())
            ),
            sorted_utf16(["text"])
        );
        let inline_properties = any_of[1]["properties"].as_object().expect("properties");
        assert_eq!(
            sorted_utf16(inline_properties.keys().map(String::as_str)),
            sorted_utf16(["text"])
        );
        assert_eq!(inline_properties["text"]["type"], json!("string"));
        assert_eq!(
            slot_item["definitions"]["OpenLoop"]["properties"]["resolution"],
            json!({ "$ref": format!("{slot_item_ref}#/definitions/OpenLoopResolution") })
        );
    }

}
