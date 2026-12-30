//! MindState shape validator — no execution engines.
//!
//! Mirrors `validateMindState` (TypeScript): required fields, closed envelope,
//! snapshot / deltas types. Wire shape only — mental transition and ToM
//! inference stay product-owned.

use std::borrow::Cow;

use crate::narrative::{KnownSlotInventory, NARRATIVE_PACK_INVENTORY};
use crate::result::{spoke_ok_unit, spoke_reject, SpokeRejectCode, SpokeResult};
use crate::util::validate_source_anchor;
use serde_json::{json, Map, Value};
use spoke_schemas::integers::SCHEMA_VERSION_MAX;
use spoke_schemas::timestamp::parse_strict;

const MIND_STATE_KEYS: [&str; 13] = [
    "schema_version",
    "mind_state_id",
    "holder_entry_id",
    "canonical_name",
    "occurred_at",
    "sort_key",
    "snapshot",
    "deltas",
    "source_anchor",
    "cognition",
    "created_at",
    "updated_at",
    "extensions",
];

// Retained nine-field mental vocabulary (domain-profile-mental-state).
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

/// MindDelta path gate (common.schema.json MindDelta): RFC 6901 JSON Pointer
/// with one of these exact roots: `/modules/mental/<field>...` for any of the
/// nine mental fields; `/modules/cognition/records/...` for derivative
/// standard cognition; `/modules/cognition/world_facts/...` for narrated-world
/// facts. No dot-path and no path targeting the MindState itself as authority.
fn is_valid_mind_delta_path(value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    // RFC 6901 escape rule: every `~` must be followed by `0` or `1`. The
    // scan must cover all characters — a rooted path starts with `/`, so a
    // first-character loop would never inspect its escape sequences.
    for (index, ch) in value.char_indices() {
        if ch != '~' {
            continue;
        }
        match value[index + '~'.len_utf8()..].chars().next() {
            Some('0') | Some('1') => {}
            _ => return false,
        }
    }
    let segments: Vec<&str> = value.split('/').collect();
    if segments.first() != Some(&"") {
        return false;
    }
    if segments.get(1) != Some(&"modules") {
        return false;
    }
    let rest = &segments[2..];
    match segments.get(2) {
        Some(&"mental") => !rest[1..].is_empty() && MENTAL_FIELDS.contains(&rest[1]),
        // `/modules/cognition/{records,world_facts}/` must have a non-empty
        // post-root tail (schema pattern `/(records|world_facts)/.+`), but
        // the `.+` counts the separating slash itself: only a literally
        // empty tail is rejected, so `/records//` (two empty RFC 6901
        // reference tokens) is valid while `/records/` is not.
        Some(&"cognition") => {
            rest.len() > 2
                && (rest.len() > 3 || !rest[2].is_empty())
                && (rest[1] == "records" || rest[1] == "world_facts")
        }
        _ => false,
    }
}

fn is_non_empty_trimmed_string(value: &str) -> bool {
    !value.trim().is_empty()
}

fn is_plain_object(value: &Value) -> bool {
    value.is_object()
}

// One timestamp gate for the whole crate: the shared strict RFC 3339 parser
// (`spoke_schemas::timestamp`), never the relaxed chrono entry points.
fn is_parseable_date_time(value: &str) -> bool {
    parse_strict(value).is_ok()
}

fn reject(field: &str, code: SpokeRejectCode, message: &str) -> SpokeResult<()> {
    let mut details = Map::new();
    details.insert("field".into(), json!(field));
    spoke_reject(code, message, Some(details))
}

fn reject_delta(index: usize, code: SpokeRejectCode, message: &str) -> SpokeResult<()> {
    let mut details = Map::new();
    details.insert("field".into(), json!("deltas"));
    details.insert("index".into(), json!(index));
    spoke_reject(code, message, Some(details))
}

fn is_array_index(value: &str) -> bool {
    match value.as_bytes() {
        [b'0'] => true,
        [first, rest @ ..] => {
            first.is_ascii_digit() && *first != b'0' && rest.iter().all(u8::is_ascii_digit)
        }
        [] => false,
    }
}

/// A delta addresses a structured item when its path ends in a known slot key
/// with an object item value, or in an array index directly under a known slot
/// key. Only insert/remove deltas on such paths require `item_key`.
fn requires_item_key(delta: &Map<String, Value>, known_slots: &KnownSlotInventory) -> bool {
    let is_insert = delta.contains_key("next") && !delta.contains_key("previous");
    let is_remove = delta.contains_key("previous") && !delta.contains_key("next");
    if !is_insert && !is_remove {
        return false;
    }
    let path = delta.get("path").and_then(Value::as_str).unwrap_or("");
    let segments: Vec<&str> = path.split('/').collect();
    // Only `/modules/mental/<field>` paths can address slots; a cognition
    // delta stays keyless even when the inventory carries a same-named key.
    if segments.get(2) != Some(&"mental") {
        return false;
    }
    let Some(field) = segments.get(3) else {
        return false;
    };
    let rest = &segments[4..];
    let Some(slot) = rest.first() else {
        return false;
    };
    // RFC 6901 reference token: `~1` → `/` then `~0` → `~`, in that order, so
    // `user~1goal` and `user~0goal` look up `user/goal` and `user~goal`.
    let slot = if slot.contains('~') {
        Cow::Owned(slot.replace("~1", "/").replace("~0", "~"))
    } else {
        Cow::Borrowed(*slot)
    };
    let known = known_slots
        .mental
        .slots(field)
        .is_some_and(|slots| slots.iter().any(|known| known.as_str() == slot));
    if !known {
        return false;
    }
    if rest.len() == 2 {
        return is_array_index(rest[1]);
    }
    rest.len() == 1
        && delta
            .get(if is_insert { "next" } else { "previous" })
            .is_some_and(Value::is_object)
}

/// Wire-shape gate for MindState (optional capability spoke-cognition).
///
/// Checks required fields (`schema_version`, `mind_state_id`,
/// `holder_entry_id`, `extensions`), the closed envelope (no unknown
/// properties), `snapshot` / `deltas` types when present, RFC 6901 delta
/// paths rooted at `/modules/mental/<field>` or
/// `/modules/cognition/{records,world_facts}`, and the `item_key` rule for
/// insert/remove deltas on structured items against `known_slots`, defaulting
/// to the shipped Participant inventory. The optional derivative `cognition`
/// CognitionProjection is validated when present.
///
/// One-argument form for published callers: validates against the shipped
/// `NARRATIVE_PACK_INVENTORY`.
pub fn validate_mind_state(value: &Value) -> SpokeResult<()> {
    validate_mind_state_with_inventory(value, None)
}

/// Inventory-aware form of [`validate_mind_state`]; `known_slots = None`
/// defaults to the shipped `NARRATIVE_PACK_INVENTORY`.
pub fn validate_mind_state_with_inventory(
    value: &Value,
    known_slots: Option<&KnownSlotInventory>,
) -> SpokeResult<()> {
    let known_slots = known_slots.unwrap_or(&NARRATIVE_PACK_INVENTORY);
    let Some(state) = value.as_object() else {
        return spoke_reject(
            SpokeRejectCode::InvalidInput,
            "MindState must be a non-null plain object",
            None,
        );
    };

    for key in state.keys() {
        if !MIND_STATE_KEYS.contains(&key.as_str()) {
            return reject(
                key,
                SpokeRejectCode::InvalidInput,
                "MindState has unknown property",
            );
        }
    }

    let schema_version = state.get("schema_version").unwrap_or(&Value::Null);
    let version_ok = match schema_version.as_f64() {
        Some(version) => {
            version >= 1.0
                && version.fract() == 0.0
                && version <= SCHEMA_VERSION_MAX as f64
        }
        None => false,
    };
    if !version_ok {
        return reject(
            "schema_version",
            SpokeRejectCode::InvalidInput,
            "MindState schema_version must be an integer in [1, 2^53-1]",
        );
    }

    let mind_state_id = state
        .get("mind_state_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_non_empty_trimmed_string(mind_state_id) {
        return reject(
            "mind_state_id",
            SpokeRejectCode::MissingRequiredField,
            "MindState mind_state_id must be a non-empty string",
        );
    }

    let holder_entry_id = state
        .get("holder_entry_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_non_empty_trimmed_string(holder_entry_id) {
        return reject(
            "holder_entry_id",
            SpokeRejectCode::MissingRequiredField,
            "MindState holder_entry_id must be a non-empty string",
        );
    }

    if let Some(extensions) = state.get("extensions") {
        if !is_plain_object(extensions) {
            return reject(
                "extensions",
                SpokeRejectCode::InvalidInput,
                "MindState extensions must be an object",
            );
        }
    } else {
        return reject(
            "extensions",
            SpokeRejectCode::MissingRequiredField,
            "MindState extensions is required",
        );
    }

    if let Some(canonical_name) = state.get("canonical_name") {
        let canonical_name = canonical_name.as_str().unwrap_or("");
        if !is_non_empty_trimmed_string(canonical_name) {
            return reject(
                "canonical_name",
                SpokeRejectCode::InvalidInput,
                "MindState canonical_name must be a non-empty string when present",
            );
        }
    }

    if let Some(sort_key) = state.get("sort_key") {
        if !sort_key.is_string() {
            return reject(
                "sort_key",
                SpokeRejectCode::InvalidInput,
                "MindState sort_key must be a string when present",
            );
        }
    }

    for field in ["occurred_at", "created_at", "updated_at"] {
        if let Some(value) = state.get(field) {
            if !value.is_string() || !is_parseable_date_time(value.as_str().unwrap_or("")) {
                return reject(
                    field,
                    SpokeRejectCode::InvalidInput,
                    "MindState timestamp fields must be valid date-time strings when present",
                );
            }
        }
    }

    if let Some(snapshot) = state.get("snapshot") {
        if !is_plain_object(snapshot) {
            return reject(
                "snapshot",
                SpokeRejectCode::InvalidInput,
                "MindState snapshot must be an object when present",
            );
        }
    }

    if let Some(source_anchor) = state.get("source_anchor") {
        let anchor = validate_source_anchor(source_anchor);
        if anchor.is_reject() {
            return anchor;
        }
    }

    if let Some(deltas) = state.get("deltas") {
        let Some(items) = deltas.as_array() else {
            return reject(
                "deltas",
                SpokeRejectCode::InvalidInput,
                "MindState deltas must be an array when present",
            );
        };
        for (index, delta) in items.iter().enumerate() {
            let Some(delta) = delta.as_object() else {
                return reject(
                    "deltas",
                    SpokeRejectCode::InvalidInput,
                    "MindDelta must be a non-null plain object",
                );
            };
            let path = delta.get("path").and_then(Value::as_str).unwrap_or("");
            if !is_valid_mind_delta_path(path) {
                return reject_delta(
                    index,
                    SpokeRejectCode::MissingRequiredField,
                    "MindDelta path must be an RFC 6901 pointer under /modules/mental/<field> or /modules/cognition/{records,world_facts}",
                );
            }
            match delta.get("item_key") {
                Some(item_key) => {
                    if !item_key.as_str().is_some_and(|key| !key.is_empty()) {
                        return reject_delta(
                            index,
                            SpokeRejectCode::InvalidInput,
                            "MindDelta item_key must be a non-empty string when present",
                        );
                    }
                }
                None => {
                    if requires_item_key(delta, known_slots) {
                        return reject_delta(
                            index,
                            SpokeRejectCode::MissingRequiredField,
                            "MindDelta item_key is required for insert/remove deltas on structured narrative slots",
                        );
                    }
                }
            }
        }
    }

    if let Some(cognition) = state.get("cognition") {
        if crate::cognition::validate_cognition_projection(cognition).is_reject() {
            return reject(
                "cognition",
                SpokeRejectCode::InvalidInput,
                "MindState cognition must be a valid CognitionProjection when present",
            );
        }
    }

    spoke_ok_unit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result::SpokeResult;
    use std::path::Path;

    fn valid_mind_state() -> Value {
        json!({
            "schema_version": 1,
            "mind_state_id": "mind_tw_bo_pre_transfer",
            "holder_entry_id": "kb_tw_bo",
            "canonical_name": "Bo before the hidden transfer",
            "occurred_at": "2026-07-23T09:00:00Z",
            "sort_key": "fb-001",
            "snapshot": {
                "beliefs": { "ref": "kb_tw_bo", "count": 2 },
                "attention": { "target": "kb_tw_room", "modality": "visual" },
                "emotions": [{ "emotion": "calm", "intensity": 0.4 }]
            },
            "deltas": [],
            "created_at": "2026-07-23T09:00:00Z",
            "updated_at": "2026-07-23T09:00:00Z",
            "extensions": {
                "toy": {
                    "story": "false-belief-box-basket",
                    "phase": "pre-transfer"
                }
            }
        })
    }

    #[test]
    fn validate_mind_state_accepts_valid_record() {
        assert!(validate_mind_state(&valid_mind_state()).is_ok());
    }

    #[test]
    fn validate_mind_state_accepts_minimal_required_only_record() {
        let state = json!({
            "schema_version": 1,
            "mind_state_id": "mind_tw_min",
            "holder_entry_id": "kb_tw_bo",
            "extensions": {}
        });

        assert!(validate_mind_state(&state).is_ok());
    }

    #[test]
    fn validate_mind_state_rejects_missing_holder_entry_id() {
        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().remove("holder_entry_id");

        let result = validate_mind_state(&state);

        assert!(result.is_reject());
        if let SpokeResult::Reject(reject) = result {
            assert_eq!(reject.code, SpokeRejectCode::MissingRequiredField);
        }
    }

    #[test]
    fn validate_mind_state_rejects_missing_mind_state_id() {
        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().remove("mind_state_id");

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_rejects_empty_holder_entry_id() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("holder_entry_id".into(), json!("  "));

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_rejects_extra_property() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("mind_engine".into(), json!({}));

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_rejects_delta_without_path() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("deltas".into(), json!([{ "previous": 1, "next": 2 }]));

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_accepts_delta_with_path_only() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("deltas".into(), json!([{ "path": "/modules/mental/beliefs" }]));

        assert!(validate_mind_state(&state).is_ok());
    }

    #[test]
    fn validate_mind_state_rejects_non_array_deltas() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("deltas".into(), json!({ "path": "beliefs" }));

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_rejects_non_object_snapshot() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("snapshot".into(), json!([]));

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_validates_source_anchor_shape() {
        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "source_anchor".into(),
            json!({
                "schema_version": 1,
                "source_id": "src_1",
                "extensions": {},
                "span_digest": { "algorithm": "sha256", "value": "a".repeat(64) },
                "source_snapshot": { "system": "git", "revision": "4f3c1a0" },
            }),
        );
        assert!(validate_mind_state(&state).is_ok());

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "source_anchor".into(),
            json!({
                "schema_version": 1,
                "source_id": "src_1",
                "extensions": {},
                "span_digest": { "algorithm": "sha256", "value": "A".repeat(64) },
            }),
        );
        assert!(validate_mind_state(&state).is_reject());

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "source_anchor".into(),
            json!({
                "schema_version": 1,
                "source_id": "src_1",
                "extensions": {},
                "content_digest": "x",
            }),
        );
        assert!(validate_mind_state(&state).is_reject());

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "source_anchor".into(),
            json!({
                "schema_version": 1,
                "source_id": "src_1",
                "extensions": {},
                "source_snapshot": ["4f3c1a0", "git"],
            }),
        );
        assert!(validate_mind_state(&state).is_reject());

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "source_anchor".into(),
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
        );
        assert!(validate_mind_state(&state).is_reject());

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "source_anchor".into(),
            json!({
                "schema_version": 1,
                "source_id": "src_1",
                "extensions": {},
                "source_snapshot": { "revision": "v1", "system": null },
            }),
        );
        assert!(validate_mind_state(&state).is_reject());

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "source_anchor".into(),
            json!({
                "schema_version": 1,
                "source_id": "src_1",
                "extensions": {},
                "span": [1.0, 2.0],
            }),
        );
        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_rejects_non_object_extensions() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("extensions".into(), json!([]));

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_rejects_invalid_occurred_at() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("occurred_at".into(), json!("not-a-timestamp"));

        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_timestamp_parity_with_typescript() {
        // Shared cross-language parity contract (TS validateMindState ↔ this
        // validator): the same fixture is asserted by both suites, so the
        // timestamp accept set can never drift between languages again.
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/timestamp-parity-cases.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let cases: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()));

        for value in cases["accept"].as_array().expect("accept list") {
            let mut state = valid_mind_state();
            state
                .as_object_mut()
                .unwrap()
                .insert("occurred_at".into(), value.clone());
            assert!(
                validate_mind_state(&state).is_ok(),
                "expected {} to be accepted",
                value
            );
        }
        for value in cases["reject"].as_array().expect("reject list") {
            let mut state = valid_mind_state();
            state
                .as_object_mut()
                .unwrap()
                .insert("occurred_at".into(), value.clone());
            assert!(
                validate_mind_state(&state).is_reject(),
                "expected {} to be rejected",
                value
            );
        }
    }

    #[test]
    fn validate_mind_state_mental_field_parity_with_shared_fixture() {
        // Shared cross-language mental-field contract (schema MindDelta
        // pattern ↔ TS validateMindState ↔ this validator): the same fixture
        // is asserted by all three layers, so the mental field vocabulary can
        // never drift between layers again.
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/mental-field-cases.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let cases: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()));

        for value in cases["accept"].as_array().expect("accept list") {
            let mut state = valid_mind_state();
            state
                .as_object_mut()
                .unwrap()
                .insert("deltas".into(), json!([{ "path": value }]));
            assert!(
                validate_mind_state(&state).is_ok(),
                "expected {} to be accepted",
                value
            );
        }
        for value in cases["reject"].as_array().expect("reject list") {
            let mut state = valid_mind_state();
            state
                .as_object_mut()
                .unwrap()
                .insert("deltas".into(), json!([{ "path": value }]));
            assert!(
                validate_mind_state(&state).is_reject(),
                "expected {} to be rejected",
                value
            );
        }
    }

    #[test]
    fn validate_mind_state_narrative_item_key_parity_with_shared_vectors() {
        // Shared cross-language contract: TypeScript `validateMindState` and
        // this validator read the same delta vectors and inventory from the
        // narrative fixture, so the decision set can never drift.
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/narrative/slot-item-vectors.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let fixture: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()));
        // Omitted `inventory` means the shipped default; `"inventory": "empty"`
        // is the explicit opt-out; an object is a caller-supplied inventory.
        let empty_inventory = KnownSlotInventory::default();

        for vector in fixture["vectors"].as_array().expect("vectors") {
            if vector["kind"].as_str() != Some("delta") {
                continue;
            }
            let id = vector["id"].as_str().expect("vector id");
            let custom_inventory = vector["inventory"].as_object().map(|_| {
                serde_json::from_value::<KnownSlotInventory>(vector["inventory"].clone())
                    .unwrap_or_else(|error| panic!("vector {id} inventory: {error}"))
            });
            let known_slots = if vector["inventory"] == "empty" {
                Some(&empty_inventory)
            } else {
                custom_inventory.as_ref()
            };
            let mut state = valid_mind_state();
            state
                .as_object_mut()
                .unwrap()
                .insert("deltas".into(), Value::Array(vec![vector["delta"].clone()]));
            let expected_accept = vector["expect"]["accept"]
                .as_bool()
                .unwrap_or_else(|| panic!("vector {id} expect.accept"));
            assert_eq!(
                validate_mind_state_with_inventory(&state, known_slots).is_ok(),
                expected_accept,
                "vector {id}"
            );
        }
    }

    #[test]
    fn validate_mind_state_defaults_to_the_shipped_inventory() {
        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "deltas".into(),
            json!([{
                "path": "/modules/mental/goals/user.goal",
                "next": { "item_key": "goal_1", "origin": "o" }
            }]),
        );

        assert!(validate_mind_state(&state).is_reject());
        let empty = KnownSlotInventory::default();
        assert!(validate_mind_state_with_inventory(&state, Some(&empty)).is_ok());
    }

    #[test]
    fn validate_mind_state_narrative_item_key_rejections_keep_delta_details() {
        let inventory = KnownSlotInventory {
            mental: crate::narrative::KnownMentalSlots {
                goals: vec!["user.goal".to_string()],
                ..crate::narrative::KnownMentalSlots::default()
            },
            ..KnownSlotInventory::default()
        };

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "deltas".into(),
            json!([{
                "path": "/modules/mental/goals/user.goal",
                "next": { "item_key": "goal_1", "origin": "o" }
            }]),
        );
        let SpokeResult::Reject(reject) =
            validate_mind_state_with_inventory(&state, Some(&inventory))
        else {
            panic!("a structured insert without item_key must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::MissingRequiredField);
        let details = reject.details.expect("delta details");
        assert_eq!(details.get("field"), Some(&json!("deltas")));
        assert_eq!(details.get("index"), Some(&json!(0)));

        state.as_object_mut().unwrap().insert(
            "deltas".into(),
            json!([{
                "path": "/modules/mental/goals/user.goal",
                "item_key": "",
                "next": { "item_key": "goal_1", "origin": "o" }
            }]),
        );
        let SpokeResult::Reject(reject) =
            validate_mind_state_with_inventory(&state, Some(&inventory))
        else {
            panic!("an empty item_key must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("delta details");
        assert_eq!(details.get("field"), Some(&json!("deltas")));
        assert_eq!(details.get("index"), Some(&json!(0)));
    }

    #[test]
    fn validate_mind_state_cognition_delta_ignores_extra_inventory_key() {
        // An inventory JSON may carry an unknown mental key (`records`); the
        // decoder ignores it, and a cognition path must stay keyless.
        let inventory: KnownSlotInventory = serde_json::from_value(json!({
            "mental": {
                "identity": [],
                "beliefs": [],
                "attention": [],
                "goals": [],
                "intentions": [],
                "emotions": [],
                "dispositions": [],
                "norms": [],
                "constraints": [],
                "records": ["rec_1"]
            },
            "dyadic": [],
            "shared": []
        }))
        .expect("inventory with an extra mental key");

        let mut state = valid_mind_state();
        state.as_object_mut().unwrap().insert(
            "deltas".into(),
            json!([{
                "path": "/modules/cognition/records/rec_1",
                "next": { "record_id": "rec_1" }
            }]),
        );
        assert!(validate_mind_state_with_inventory(&state, Some(&inventory)).is_ok());
    }

    #[test]
    fn validate_mind_state_rejects_invalid_schema_version() {
        let mut state = valid_mind_state();
        state
            .as_object_mut()
            .unwrap()
            .insert("schema_version".into(), json!(0));

        assert!(validate_mind_state(&state).is_reject());

        // SchemaVersion is [1, 2^53-1]: the top endpoint is accepted and
        // the first value above it is refused.
        state
            .as_object_mut()
            .unwrap()
            .insert("schema_version".into(), json!((1u64 << 53) - 1));
        assert!(validate_mind_state(&state).is_ok());

        state
            .as_object_mut()
            .unwrap()
            .insert("schema_version".into(), json!(1u64 << 53));
        assert!(validate_mind_state(&state).is_reject());
    }

    #[test]
    fn validate_mind_state_one_argument_call_uses_default_inventory() {
        assert!(validate_mind_state(&valid_mind_state()).is_ok());
        assert!(validate_mind_state(&json!({})).is_reject());
    }

    #[test]
    fn validate_mind_state_rejects_null_and_non_object_state() {
        assert!(validate_mind_state(&Value::Null).is_reject());
        assert!(validate_mind_state(&json!([])).is_reject());
        assert!(validate_mind_state(&json!("mind")).is_reject());
    }
}
