//! OpenLoop record validators.
//!
//! Mirrors `validateOpenLoop` / `validateOpenLoopItems` (TypeScript): the M1
//! envelope plus the required lifecycle members and the resolution rules.
//! Pure wire-shape validation only; product payload stays in `extensions`.

use crate::narrative::slot_item::{
    check_cognition_reference, check_slot_item_envelope, check_slot_item_interval,
    first_unknown_key, is_namespace, join_member, reject_item, render_member, ItemProblem,
    Problem, SlotItemScope,
};
use crate::result::{spoke_ok_unit, spoke_reject, SpokeRejectCode, SpokeResult};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// OpenLoop-only members admitted by the shared envelope seam.
const OPEN_LOOP_MEMBERS: [&str; 5] = [
    "status",
    "scope_kind",
    "statement",
    "resolution",
    "closed_at",
];

const OPEN_LOOP_STATUSES: [&str; 4] = ["open", "resolved", "cancelled", "invalidated"];

const SCOPE_KIND_KEYS: [&str; 2] = ["ns", "id"];

const INLINE_RESOLUTION_KEYS: [&str; 1] = ["text"];

/// Closed `{ ns, id }` scope: `ns` in extension-namespace form and a non-empty
/// opaque `id`. Returns the failing member path, if any.
fn check_scope_kind(value: Option<&Value>) -> Option<String> {
    let Some(kind) = value.and_then(Value::as_object) else {
        return Some("scope_kind".to_string());
    };
    if let Some(unknown) = first_unknown_key(kind, &SCOPE_KIND_KEYS) {
        return Some(join_member("scope_kind", Some(&render_member(unknown))));
    }
    if !kind.get("ns").and_then(Value::as_str).is_some_and(is_namespace) {
        return Some("scope_kind.ns".to_string());
    }
    if !kind
        .get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty())
    {
        return Some("scope_kind.id".to_string());
    }
    None
}

/// Whether an already-validated provenance carries `namespace` among its
/// references. Early-exit scan; no set is materialized for one membership test.
fn provenance_namespace_present(provenance: &Value, namespace: &str) -> bool {
    provenance
        .get("references")
        .and_then(Value::as_array)
        .is_some_and(|references| {
            references.iter().any(|reference| {
                reference.get("namespace").and_then(Value::as_str) == Some(namespace)
            })
        })
}

/// Resolution availability and variant: forbidden outside `resolved`, optional
/// on `resolved`. Provenance loops use a reference whose namespace belongs to
/// the provenance reference set; origin-only loops use closed inline text.
fn check_resolution(item: &Map<String, Value>, status: &str) -> Option<ItemProblem> {
    let resolution = item.get("resolution")?;
    if status != "resolved" {
        return Some(ItemProblem::invalid(Some("resolution".to_string())));
    }
    if let Some(provenance) = item.get("provenance") {
        if let Some(problem) = check_cognition_reference(resolution) {
            let field = match problem {
                Problem::Root => "resolution".to_string(),
                Problem::Member(member) => join_member("resolution", Some(&member)),
            };
            return Some(ItemProblem::invalid(Some(field)));
        }
        let Some(namespace) = resolution.get("namespace").and_then(Value::as_str) else {
            return Some(ItemProblem::invalid(Some("resolution".to_string())));
        };
        if !provenance_namespace_present(provenance, namespace) {
            return Some(ItemProblem::invalid(Some(
                "resolution.namespace".to_string(),
            )));
        }
        return None;
    }
    let Some(inline) = resolution.as_object() else {
        return Some(ItemProblem::invalid(Some("resolution".to_string())));
    };
    if let Some(unknown) = first_unknown_key(inline, &INLINE_RESOLUTION_KEYS) {
        return Some(ItemProblem::invalid(Some(join_member(
            "resolution",
            Some(&render_member(unknown)),
        ))));
    }
    if !inline.get("text").is_some_and(Value::is_string) {
        return Some(ItemProblem::invalid(Some("resolution.text".to_string())));
    }
    None
}

/// OpenLoop rules after the shared envelope: `status`, `scope_kind`,
/// `statement`, `closed_at` consistency, resolution, then the M1 interval.
fn check_open_loop<'a>(
    value: &'a Value,
    scope: &SlotItemScope,
) -> Result<&'a str, ItemProblem> {
    let item_key = check_slot_item_envelope(value, scope, &OPEN_LOOP_MEMBERS)?;
    let item = value.as_object().expect("validated OpenLoop record");

    let Some(status) = item
        .get("status")
        .and_then(Value::as_str)
        .filter(|status| OPEN_LOOP_STATUSES.contains(status))
    else {
        return Err(ItemProblem::invalid(Some("status".to_string())));
    };

    if let Some(field) = check_scope_kind(item.get("scope_kind")) {
        return Err(ItemProblem::invalid(Some(field)));
    }

    if !item.get("statement").is_some_and(Value::is_string) {
        return Err(ItemProblem::invalid(Some("statement".to_string())));
    }

    let closed_at = item.get("closed_at");
    let closed_at_ok = if status == "open" {
        closed_at.is_none()
    } else {
        closed_at
            .and_then(Value::as_str)
            .is_some_and(|value| spoke_schemas::timestamp::parse_strict(value).is_ok())
    };
    if !closed_at_ok {
        return Err(ItemProblem::invalid(Some("closed_at".to_string())));
    }

    if let Some(problem) = check_resolution(item, status) {
        return Err(problem);
    }

    if let Some(problem) = check_slot_item_interval(item) {
        return Err(problem);
    }

    Ok(item_key)
}

/// Validates one OpenLoop record on an owning Pack's open-loop slot: the M1
/// envelope plus the required lifecycle members and resolution rules. Pure
/// wire-shape validation only; product payload stays in `extensions`.
pub fn validate_open_loop(value: &Value, scope: &SlotItemScope) -> SpokeResult<()> {
    match check_open_loop(value, scope) {
        Ok(_) => spoke_ok_unit(),
        Err(problem) => reject_item(&problem, ""),
    }
}

/// Validates every element of one open-loop slot array: an empty array is
/// valid and a repeated `item_key` inside the array is refused at the later
/// element.
pub fn validate_open_loop_items(value: &Value, scope: &SlotItemScope) -> SpokeResult<()> {
    let Some(items) = value.as_array() else {
        return reject_item(&ItemProblem::invalid(None), "");
    };
    let mut seen: HashSet<&str> = HashSet::new();
    for (index, item) in items.iter().enumerate() {
        let item_key = match check_open_loop(item, scope) {
            Ok(item_key) => item_key,
            Err(problem) => return reject_item(&problem, &format!("[{index}]")),
        };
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
            .join("../../fixtures/narrative/open-loop-vectors.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
    }

    #[test]
    fn open_loop_shared_vectors_match_decisions_and_diagnostics() {
        let fixture = load_vectors();
        for vector in fixture["vectors"].as_array().expect("vectors") {
            let kind = vector["kind"].as_str().expect("vector kind");
            let id = vector["id"].as_str().expect("vector id");
            let scope: SlotItemScope = serde_json::from_value(vector["scope"].clone())
                .unwrap_or_else(|error| panic!("vector {id} scope: {error}"));
            let input = &vector["input"];
            let result = if kind == "items" {
                validate_open_loop_items(input, &scope)
            } else {
                validate_open_loop(input, &scope)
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
