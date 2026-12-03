//! Narrative Pack slot identity validators.
//!
//! Mirrors `validateSlotItem` / `validateSlotItems` (TypeScript): closed
//! `SlotItem` envelope, non-empty opaque `item_key`, provenance-or-origin, the
//! product `extensions` bag shape, same-slot lineage members and the validity
//! interval. Payload content is never read. Pure wire-shape validation only —
//! no reference resolution, storage or I/O.

use crate::result::{spoke_ok_unit, spoke_reject, SpokeRejectCode, SpokeResult};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::HashSet;

/// Narrative Pack identity. The shipped ids, versions and inventory live in
/// [`crate::narrative::packs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NarrativePackId {
    Participant,
    Dyadic,
    Shared,
}

/// Narrative module namespace a slot item lives under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NarrativeModule {
    Mental,
    Relational,
    Shared,
}

/// Caller-supplied known slots: one sorted slot-name array per mental field.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct KnownMentalSlots {
    pub identity: Vec<String>,
    pub beliefs: Vec<String>,
    pub attention: Vec<String>,
    pub goals: Vec<String>,
    pub intentions: Vec<String>,
    pub emotions: Vec<String>,
    pub dispositions: Vec<String>,
    pub norms: Vec<String>,
    pub constraints: Vec<String>,
}

impl KnownMentalSlots {
    pub(crate) fn slots(&self, field: &str) -> Option<&[String]> {
        Some(match field {
            "identity" => &self.identity,
            "beliefs" => &self.beliefs,
            "attention" => &self.attention,
            "goals" => &self.goals,
            "intentions" => &self.intentions,
            "emotions" => &self.emotions,
            "dispositions" => &self.dispositions,
            "norms" => &self.norms,
            "constraints" => &self.constraints,
            _ => return None,
        })
    }
}

/// Caller-supplied known slots: the per-field mental arrays plus the sorted
/// dyadic and shared slot-name arrays.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct KnownSlotInventory {
    pub mental: KnownMentalSlots,
    pub dyadic: Vec<String>,
    pub shared: Vec<String>,
}

/// Identity scope of one validated slot: holder, module namespace and slot.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SlotItemScope {
    pub holder_entry_id: String,
    pub module: NarrativeModule,
    pub slot: String,
}

const SLOT_ITEM_KEYS: [&str; 7] = [
    "item_key",
    "provenance",
    "origin",
    "extensions",
    "supersedes_item_key",
    "valid_from",
    "valid_until",
];

/// The relational envelope adds the carrier counterpart member.
const RELATIONAL_SLOT_ITEM_KEYS: [&str; 8] = [
    "item_key",
    "provenance",
    "origin",
    "extensions",
    "supersedes_item_key",
    "valid_from",
    "valid_until",
    "counterparty_entry_id",
];

const PROVENANCE_KEYS: [&str; 2] = ["references", "acquisition"];

const REFERENCE_KEYS: [&str; 3] = ["kind", "id", "namespace"];

const REFERENCE_KINDS: [&str; 7] = [
    "knowledge_entry",
    "timeline_event",
    "memory_record",
    "memory_subject",
    "principal",
    "world",
    "external",
];

const ACQUISITION_PATHS: [&str; 7] = [
    "Narration",
    "Perception",
    "Memory",
    "Testimony",
    "Inference",
    "Imagination",
    "Unknown",
];

/// A named member below the sub-value is malformed.
pub(crate) enum Problem {
    /// The sub-value itself is malformed; the enclosing member path is the field.
    Root,
    Member(String),
}

pub(crate) struct ItemProblem {
    pub(crate) reason: &'static str,
    pub(crate) field: Option<String>,
}

impl ItemProblem {
    fn new(reason: &'static str, field: Option<String>) -> Self {
        Self { reason, field }
    }

    pub(crate) fn invalid(field: Option<String>) -> Self {
        Self::new("invalid_slot_item", field)
    }
}

pub(crate) fn is_namespace(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_lowercase())
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

fn is_member_name(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

pub(crate) fn render_member(name: &str) -> String {
    if is_member_name(name) {
        name.to_string()
    } else {
        format!("[{}]", json!(name))
    }
}

pub(crate) fn join_member(prefix: &str, problem: Option<&str>) -> String {
    let Some(problem) = problem else {
        return prefix.to_string();
    };
    if prefix.is_empty() {
        return problem.to_string();
    }
    if problem.starts_with('[') {
        format!("{prefix}{problem}")
    } else {
        format!("{prefix}.{problem}")
    }
}

// Member names order by UTF-16 code units, matching `Object.keys().sort()`.
fn sorted_keys(map: &Map<String, Value>) -> Vec<&String> {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
    keys
}

pub(crate) fn first_unknown_key<'a>(
    value: &'a Map<String, Value>,
    keys: &[&str],
) -> Option<&'a String> {
    sorted_keys(value)
        .into_iter()
        .find(|key| !keys.contains(&key.as_str()))
}

fn check_extensions(value: &Value) -> Option<String> {
    let Some(bag) = value.as_object() else {
        return Some("extensions".to_string());
    };
    for namespace in sorted_keys(bag) {
        if !is_namespace(namespace) || !bag.get(namespace).is_some_and(Value::is_object) {
            return Some(join_member("extensions", Some(&render_member(namespace))));
        }
    }
    None
}

pub(crate) fn check_cognition_reference(value: &Value) -> Option<Problem> {
    let Some(reference) = value.as_object() else {
        return Some(Problem::Root);
    };
    if let Some(unknown) = first_unknown_key(reference, &REFERENCE_KEYS) {
        return Some(Problem::Member(render_member(unknown)));
    }
    if !reference
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|kind| REFERENCE_KINDS.contains(&kind))
    {
        return Some(Problem::Member("kind".to_string()));
    }
    if !reference
        .get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty())
    {
        return Some(Problem::Member("id".to_string()));
    }
    if !reference
        .get("namespace")
        .and_then(Value::as_str)
        .is_some_and(is_namespace)
    {
        return Some(Problem::Member("namespace".to_string()));
    }
    None
}

fn check_provenance(value: &Value) -> Option<String> {
    let Some(provenance) = value.as_object() else {
        return Some("provenance".to_string());
    };
    if let Some(unknown) = first_unknown_key(provenance, &PROVENANCE_KEYS) {
        return Some(join_member("provenance", Some(&render_member(unknown))));
    }
    let Some(references) = provenance.get("references").and_then(Value::as_array) else {
        return Some("provenance.references".to_string());
    };
    if references.is_empty() {
        return Some("provenance.references".to_string());
    }
    for (index, reference) in references.iter().enumerate() {
        match check_cognition_reference(reference) {
            None => {}
            Some(Problem::Root) => return Some(format!("provenance.references[{index}]")),
            Some(Problem::Member(member)) => {
                return Some(join_member(
                    &format!("provenance.references[{index}]"),
                    Some(&member),
                ));
            }
        }
    }
    if let Some(acquisition) = provenance.get("acquisition") {
        if !acquisition
            .as_str()
            .is_some_and(|acquisition| ACQUISITION_PATHS.contains(&acquisition))
        {
            return Some("provenance.acquisition".to_string());
        }
    }
    None
}

/// Gregorian day count for an RFC 3339 calendar date (Howard Hinnant's
/// `days_from_civil`), so interval comparison uses integer arithmetic instead
/// of a platform date-time value.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146097 + day_of_era - 719468
}

/// Whole seconds, leap-second flag and fractional digit string of a timestamp
/// that already cleared the strict grammar gate. A leap second counts as
/// second 59 with its own flag, so `23:59:60.5` sorts after `23:59:59.999…`
/// and before the next minute.
fn timestamp_parts(value: &str) -> (i64, bool, &str) {
    let bytes = value.as_bytes();
    let number = |start: usize, end: usize| -> i64 {
        value[start..end]
            .parse()
            .expect("validated timestamp digits")
    };
    let mut index = 19;
    let fraction = if bytes.get(index) == Some(&b'.') {
        let start = index + 1;
        index = start;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        &value[start..index]
    } else {
        ""
    };
    let offset_seconds = match bytes[index] {
        b'Z' | b'z' => 0,
        sign => {
            let magnitude = number(index + 1, index + 3) * 3600 + number(index + 4, index + 6) * 60;
            if sign == b'-' {
                -magnitude
            } else {
                magnitude
            }
        }
    };
    let second = number(17, 19);
    let leap = second == 60;
    let seconds = days_from_civil(number(0, 4), number(5, 7), number(8, 10)) * 86400
        + number(11, 13) * 3600
        + number(14, 16) * 60
        + second.min(59)
        - offset_seconds;
    (seconds, leap, fraction)
}

/// Orders two strict RFC 3339 timestamps: whole seconds by integer arithmetic,
/// then the leap-second flag, then fractional digits as zero-padded decimal
/// strings. Mirrors `compareTimestamps` (TypeScript) exactly; callers pass
/// values that already cleared the strict timestamp gate.
fn compare_timestamps(left: &str, right: &str) -> Ordering {
    let (seconds_left, leap_left, fraction_left) = timestamp_parts(left);
    let (seconds_right, leap_right, fraction_right) = timestamp_parts(right);
    match seconds_left.cmp(&seconds_right) {
        Ordering::Equal => match leap_left.cmp(&leap_right) {
            Ordering::Equal => {
                let width = fraction_left.len().max(fraction_right.len());
                let a = fraction_left.as_bytes();
                let b = fraction_right.as_bytes();
                for index in 0..width {
                    let left_digit = a.get(index).copied().unwrap_or(b'0');
                    let right_digit = b.get(index).copied().unwrap_or(b'0');
                    match left_digit.cmp(&right_digit) {
                        Ordering::Equal => {}
                        other => return other,
                    }
                }
                Ordering::Equal
            }
            other => other,
        },
        other => other,
    }
}

/// Shared M1 envelope checks, without the validity interval.
///
/// Frozen rule order (compass D31): object, item_key, known-member shapes in
/// member-name UTF-16 order, first unknown direct member in UTF-16 order,
/// provenance-or-origin, then the relational counterparty rule. Additional
/// known names are admitted to the unknown-member check but their shapes are
/// not inspected.
pub(crate) fn check_slot_item_envelope<'a>(
    value: &'a Value,
    scope: &SlotItemScope,
    additional_keys: &[&str],
) -> Result<&'a str, ItemProblem> {
    let Some(item) = value.as_object() else {
        return Err(ItemProblem::invalid(None));
    };
    let Some(item_key) = item.get("item_key") else {
        return Err(ItemProblem::new(
            "missing_item_key",
            Some("item_key".to_string()),
        ));
    };
    let Some(item_key) = item_key.as_str() else {
        return Err(ItemProblem::invalid(Some("item_key".to_string())));
    };
    if item_key.is_empty() {
        return Err(ItemProblem::invalid(Some("item_key".to_string())));
    }
    if let Some(extensions) = item.get("extensions") {
        if let Some(field) = check_extensions(extensions) {
            return Err(ItemProblem::invalid(Some(field)));
        }
    }
    if let Some(origin) = item.get("origin") {
        if !origin.as_str().is_some_and(|origin| !origin.is_empty()) {
            return Err(ItemProblem::invalid(Some("origin".to_string())));
        }
    }
    if let Some(provenance) = item.get("provenance") {
        if let Some(field) = check_provenance(provenance) {
            return Err(ItemProblem::invalid(Some(field)));
        }
    }
    if let Some(supersedes) = item.get("supersedes_item_key") {
        if !supersedes.as_str().is_some_and(|key| !key.is_empty()) {
            return Err(ItemProblem::invalid(Some(
                "supersedes_item_key".to_string(),
            )));
        }
    }
    if let Some(valid_from) = item.get("valid_from") {
        if !valid_from
            .as_str()
            .is_some_and(|value| spoke_schemas::timestamp::parse_strict(value).is_ok())
        {
            return Err(ItemProblem::invalid(Some("valid_from".to_string())));
        }
    }
    if let Some(valid_until) = item.get("valid_until") {
        if !valid_until
            .as_str()
            .is_some_and(|value| spoke_schemas::timestamp::parse_strict(value).is_ok())
        {
            return Err(ItemProblem::invalid(Some("valid_until".to_string())));
        }
    }
    let known_keys: &[&str] = if scope.module == NarrativeModule::Relational {
        &RELATIONAL_SLOT_ITEM_KEYS
    } else {
        &SLOT_ITEM_KEYS
    };
    if let Some(unknown) = sorted_keys(item).into_iter().find(|key| {
        !known_keys.contains(&key.as_str()) && !additional_keys.contains(&key.as_str())
    }) {
        return Err(ItemProblem::invalid(Some(render_member(unknown))));
    }
    if !item.contains_key("provenance") && !item.contains_key("origin") {
        return Err(ItemProblem::new("missing_provenance_or_origin", None));
    }
    if scope.module == NarrativeModule::Relational {
        let counterparty_ok = item
            .get("counterparty_entry_id")
            .and_then(Value::as_str)
            .is_some_and(|counterparty| {
                !counterparty.is_empty() && counterparty != scope.holder_entry_id
            });
        if !counterparty_ok {
            return Err(ItemProblem::invalid(Some("counterparty_entry_id".to_string())));
        }
    }
    Ok(item_key)
}

/// M1 validity interval rule, applied after the envelope and any type-specific
/// member checks.
pub(crate) fn check_slot_item_interval(item: &Map<String, Value>) -> Option<ItemProblem> {
    let (Some(valid_from), Some(valid_until)) = (
        item.get("valid_from").and_then(Value::as_str),
        item.get("valid_until").and_then(Value::as_str),
    ) else {
        return None;
    };
    (compare_timestamps(valid_from, valid_until) == Ordering::Greater)
        .then(|| ItemProblem::new("invalid_validity_interval", Some("valid_until".to_string())))
}

pub(crate) fn reject_item(problem: &ItemProblem, prefix: &str) -> SpokeResult<()> {
    let field = match &problem.field {
        Some(field) => Some(join_member(prefix, Some(field))),
        None => (!prefix.is_empty()).then(|| prefix.to_string()),
    };
    let mut details = Map::new();
    details.insert("reason".into(), json!(problem.reason));
    if let Some(field) = field {
        details.insert("field".into(), json!(field));
    }
    spoke_reject(
        SpokeRejectCode::InvalidInput,
        format!("slot item rejected: {}", problem.reason),
        Some(details),
    )
}

/// Validates one structured slot item: closed envelope, non-empty `item_key`,
/// provenance-or-origin, the product `extensions` bag shape and, for a
/// `relational` scope, the required non-self `counterparty_entry_id`. Payload
/// content is never read.
pub fn validate_slot_item(value: &Value, scope: &SlotItemScope) -> SpokeResult<()> {
    if let Err(problem) = check_slot_item_envelope(value, scope, &[]) {
        return reject_item(&problem, "");
    }
    let item = value.as_object().expect("validated slot item");
    match check_slot_item_interval(item) {
        Some(problem) => reject_item(&problem, ""),
        None => spoke_ok_unit(),
    }
}

/// Validates every element of one slot array: an empty array is valid and a
/// repeated `item_key` inside the array is refused at the later element.
pub fn validate_slot_items(value: &Value, scope: &SlotItemScope) -> SpokeResult<()> {
    let Some(items) = value.as_array() else {
        return reject_item(&ItemProblem::invalid(None), "");
    };
    let mut seen: HashSet<&str> = HashSet::new();
    for (index, item) in items.iter().enumerate() {
        let item_key = match check_slot_item_envelope(item, scope, &[]) {
            Ok(item_key) => item_key,
            Err(problem) => return reject_item(&problem, &format!("[{index}]")),
        };
        if let Some(problem) =
            check_slot_item_interval(item.as_object().expect("validated slot item"))
        {
            return reject_item(&problem, &format!("[{index}]"));
        }
        if !seen.insert(item_key) {
            let mut details = Map::new();
            details.insert("reason".into(), json!("duplicate_item_key"));
            details.insert("field".into(), json!(format!("[{index}]")));
            details.insert("item_key".into(), json!(item_key));
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                "slot item rejected: duplicate_item_key",
                Some(details),
            );
        }
    }
    spoke_ok_unit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn load_vectors() -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/narrative/slot-item-vectors.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
    }

    #[test]
    fn slot_item_shared_vectors_match_decisions_and_diagnostics() {
        let fixture = load_vectors();
        for vector in fixture["vectors"].as_array().expect("vectors") {
            let kind = vector["kind"].as_str().expect("vector kind");
            if kind == "delta" {
                continue;
            }
            let id = vector["id"].as_str().expect("vector id");
            let scope: SlotItemScope = serde_json::from_value(vector["scope"].clone())
                .unwrap_or_else(|error| panic!("vector {id} scope: {error}"));
            let input = &vector["input"];
            let result = if kind == "items" {
                validate_slot_items(input, &scope)
            } else {
                validate_slot_item(input, &scope)
            };

            if vector["expect"].get("accept").is_some() {
                assert!(result.is_ok(), "vector {id} must accept");
                continue;
            }

            let expected = &vector["expect"]["reject"];
            let SpokeResult::Reject(reject) = result else {
                panic!("vector {id} must reject");
            };
            assert_eq!(
                reject.code,
                SpokeRejectCode::InvalidInput,
                "vector {id} reject code"
            );
            let mut expected_details = Map::new();
            expected_details.insert("reason".to_owned(), expected["reason"].clone());
            if let Some(field) = expected.get("field").filter(|field| !field.is_null()) {
                expected_details.insert("field".to_owned(), field.clone());
            }
            if let Some(item_key) = expected.get("item_key") {
                expected_details.insert("item_key".to_owned(), item_key.clone());
            }
            assert_eq!(
                reject.details.expect("reject details"),
                expected_details,
                "vector {id} reject details"
            );
        }
    }
}
