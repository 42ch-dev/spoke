//! OpenLoop record validators and one-way status transition helpers.
//!
//! Mirrors `validateOpenLoop` / `validateOpenLoopItems` and
//! `isOpenLoopStatusTransition` / `transitionOpenLoopStatus` (TypeScript):
//! the M1 envelope plus the required lifecycle members and the resolution
//! rules, then the one-way transition table and non-mutating helper. Pure
//! wire-shape validation only; product payload stays in `extensions`.

use crate::narrative::slot_item::{
    check_cognition_reference, check_slot_item_envelope, check_slot_item_interval,
    first_unknown_key, is_namespace, join_member, reject_item, render_member, ItemProblem,
    Problem, SlotItemScope,
};
use crate::result::{spoke_ok, spoke_ok_unit, spoke_reject, SpokeRejectCode, SpokeResult};
use chrono::{Datelike, SecondsFormat};
use serde_json::{json, Map, Value};
use spoke_schemas::generated::data::narrative_dyadic_pack::{
    OpenLoopStatus as DyadicOpenLoopStatus, WireTimestamp as DyadicWireTimestamp,
};
use spoke_schemas::generated::data::narrative_slot_item::WireTimestamp;
use spoke_schemas::{DyadicOpenLoop, OpenLoop, OpenLoopStatus, Timestamp};
use std::collections::HashSet;
use std::str::FromStr;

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

/// One-way lifecycle table: only `open` reaches a terminal status; no
/// terminal status transitions further or reopens.
fn allowed_open_loop_targets(status: &str) -> &'static [&'static str] {
    match status {
        "open" => &["resolved", "cancelled", "invalidated"],
        _ => &[],
    }
}

fn is_open_loop_status_value(status: &str) -> bool {
    OPEN_LOOP_STATUSES.contains(&status)
}

/// Returns whether an OpenLoop status transition is allowed by the one-way
/// lifecycle table; false for any string outside the four statuses.
#[must_use]
pub fn is_open_loop_status_transition(from: &str, to: &str) -> bool {
    is_open_loop_status_value(from)
        && is_open_loop_status_value(to)
        && allowed_open_loop_targets(from).contains(&to)
}

/// Variant-preserving access to the OpenLoop lifecycle members, implemented
/// for both generated record structs so the transition helper returns the
/// concrete `T` instead of an erased enum.
pub trait OpenLoopRecord: Clone {
    /// The record's current lifecycle status.
    fn status(&self) -> OpenLoopStatus;

    /// Sets `status` and `closed_at`, and clears an existing `resolution` for
    /// every non-resolved target because the wire contract forbids it there;
    /// all other members are preserved. Applies only an allowed
    /// `open -> terminal` transition — every disallowed pair (including
    /// `open -> open` and `terminal -> open`) rejects with
    /// `InvalidStatusTransition` — and rejects a `closed_at` whose UTC year
    /// the four-digit wire grammar cannot render.
    /// `transition_open_loop_status` is the primary mutation path.
    fn set_closed(&mut self, status: OpenLoopStatus, closed_at: &Timestamp) -> SpokeResult<()>;
}

/// RFC 3339 rendering of an already-validated protocol `Timestamp`. Callers
/// range-check the UTC year first, so the generated strict gate accepts this
/// rendering and the wire-newtype conversion in `set_closed` cannot fail.
fn render_timestamp(value: &Timestamp) -> String {
    value.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

/// `Timestamp` is a public newtype, so a caller can construct one whose UTC
/// year the four-digit wire grammar cannot render (bypassing `parse_strict`);
/// refuse it instead of panicking in the wire-newtype conversion.
fn check_closed_at(closed_at: &Timestamp) -> SpokeResult<()> {
    if (0..=9999).contains(&closed_at.0.year()) {
        return spoke_ok_unit();
    }
    let mut details = Map::new();
    details.insert("field".into(), json!("closed_at"));
    details.insert("reason".into(), json!("out_of_range"));
    spoke_reject(
        SpokeRejectCode::InvalidInput,
        "closed_at is outside the four-digit wire year",
        Some(details),
    )
}

/// The one-way lifecycle table also binds direct `set_closed` callers, so a
/// direct call can apply only an allowed `open -> terminal` status pair and
/// refuses every disallowed pair with `InvalidStatusTransition` (`{ from, to }`).
/// This checks only that pair — the `closed_at` four-digit UTC-year range
/// lives in `check_closed_at`, called separately from each `set_closed` — and
/// not full-record validity either: `set_closed` only normalizes
/// `resolution` for non-resolved targets, so e.g. a `resolution` namespace
/// absent from `provenance` stays unchecked.
fn check_status_transition(from: OpenLoopStatus, to: OpenLoopStatus) -> SpokeResult<()> {
    if is_open_loop_status_transition(&from.to_string(), &to.to_string()) {
        return spoke_ok_unit();
    }
    let mut details = Map::new();
    details.insert("from".into(), Value::String(from.to_string()));
    details.insert("to".into(), Value::String(to.to_string()));
    spoke_reject(
        SpokeRejectCode::InvalidStatusTransition,
        format!("Disallowed open loop status transition: {from} -> {to}"),
        Some(details),
    )
}

impl OpenLoopRecord for OpenLoop {
    fn status(&self) -> OpenLoopStatus {
        self.status
    }

    fn set_closed(&mut self, status: OpenLoopStatus, closed_at: &Timestamp) -> SpokeResult<()> {
        if let SpokeResult::Reject(reject) = check_status_transition(self.status(), status) {
            return SpokeResult::Reject(reject);
        }
        if let SpokeResult::Reject(reject) = check_closed_at(closed_at) {
            return SpokeResult::Reject(reject);
        }
        self.status = status;
        if !matches!(status, OpenLoopStatus::Resolved) {
            // The wire contract forbids `resolution` outside `resolved`.
            self.resolution = None;
        }
        self.closed_at = Some(
            WireTimestamp::try_from(render_timestamp(closed_at))
                .expect("an in-range typed Timestamp renders valid RFC 3339"),
        );
        spoke_ok_unit()
    }
}

impl OpenLoopRecord for DyadicOpenLoop {
    fn status(&self) -> OpenLoopStatus {
        // Each generated Pack module emits its own copy of the shared status
        // enum; map the dyadic copy onto the canonical crate-root type.
        match self.status {
            DyadicOpenLoopStatus::Open => OpenLoopStatus::Open,
            DyadicOpenLoopStatus::Resolved => OpenLoopStatus::Resolved,
            DyadicOpenLoopStatus::Cancelled => OpenLoopStatus::Cancelled,
            DyadicOpenLoopStatus::Invalidated => OpenLoopStatus::Invalidated,
        }
    }

    fn set_closed(&mut self, status: OpenLoopStatus, closed_at: &Timestamp) -> SpokeResult<()> {
        if let SpokeResult::Reject(reject) = check_status_transition(self.status(), status) {
            return SpokeResult::Reject(reject);
        }
        if let SpokeResult::Reject(reject) = check_closed_at(closed_at) {
            return SpokeResult::Reject(reject);
        }
        self.status = match status {
            OpenLoopStatus::Open => DyadicOpenLoopStatus::Open,
            OpenLoopStatus::Resolved => DyadicOpenLoopStatus::Resolved,
            OpenLoopStatus::Cancelled => DyadicOpenLoopStatus::Cancelled,
            OpenLoopStatus::Invalidated => DyadicOpenLoopStatus::Invalidated,
        };
        if !matches!(status, OpenLoopStatus::Resolved) {
            // The wire contract forbids `resolution` outside `resolved`.
            self.resolution = None;
        }
        self.closed_at = Some(
            DyadicWireTimestamp::try_from(render_timestamp(closed_at))
                .expect("an in-range typed Timestamp renders valid RFC 3339"),
        );
        spoke_ok_unit()
    }
}

/// Applies an OpenLoop status transition to either concrete record variant,
/// returning a new record with only `status` and `closed_at` changed. The
/// input is never mutated and `closed_at` is an already-typed `Timestamp`;
/// the helper does not decide that a loop should close. A caller-constructed
/// `closed_at` outside the four-digit wire year rejects with `InvalidInput`.
pub fn transition_open_loop_status<T: OpenLoopRecord>(
    record: &T,
    to: &str,
    closed_at: &Timestamp,
) -> SpokeResult<T> {
    let Ok(to_status) = OpenLoopStatus::from_str(to) else {
        let mut details = Map::new();
        details.insert("status".into(), Value::String(to.to_owned()));
        return spoke_reject(
            SpokeRejectCode::InvalidStatus,
            format!("Invalid open loop status: {to}"),
            Some(details),
        );
    };

    let from = record.status();
    if !is_open_loop_status_transition(&from.to_string(), to) {
        let mut details = Map::new();
        details.insert("from".into(), Value::String(from.to_string()));
        details.insert("to".into(), Value::String(to.to_owned()));
        return spoke_reject(
            SpokeRejectCode::InvalidStatusTransition,
            format!("Disallowed open loop status transition: {from} -> {to}"),
            Some(details),
        );
    }

    let mut updated = record.clone();
    // SpokeResult has no Try impl, so propagate the reject explicitly.
    if let SpokeResult::Reject(reject) = updated.set_closed(to_status, closed_at) {
        return SpokeResult::Reject(reject);
    }
    spoke_ok(updated)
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

    fn load_transition_vectors() -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/narrative/open-loop-transition-vectors.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
    }

    /// Typed `Timestamp` from a fixture spelling: the helper consumes this
    /// instead of re-validating the wire grammar.
    fn transition_timestamp(value: &str) -> Timestamp {
        Timestamp(
            spoke_schemas::timestamp::parse_strict(value)
                .unwrap_or_else(|error| panic!("fixture timestamp {value}: {error}")),
        )
    }

    fn open_loop_json(status: &str) -> Value {
        json!({
            "item_key": "loop_open",
            "origin": "product:world",
            "extensions": { "product": { "note": "kept" } },
            "supersedes_item_key": "loop_prev",
            "valid_from": "2026-01-01T00:00:00Z",
            "valid_until": "2027-01-01T00:00:00Z",
            "status": status,
            "scope_kind": { "ns": "memory", "id": "subject_1" },
            "statement": "Will the bridge hold?",
        })
    }

    fn dyadic_open_loop_json(status: &str) -> Value {
        json!({
            "item_key": "loop_dyadic",
            "counterparty_entry_id": "entry_bob",
            "origin": "product:relationship",
            "valid_from": "2026-02-01T00:00:00Z",
            "status": status,
            "scope_kind": { "ns": "relationship", "id": "pair_1" },
            "statement": "Will they reconcile?",
        })
    }

    fn open_loop_record(status: &str) -> OpenLoop {
        serde_json::from_value(open_loop_json(status))
            .unwrap_or_else(|error| panic!("OpenLoop fixture {status}: {error}"))
    }

    fn dyadic_open_loop_record(status: &str) -> DyadicOpenLoop {
        serde_json::from_value(dyadic_open_loop_json(status))
            .unwrap_or_else(|error| panic!("DyadicOpenLoop fixture {status}: {error}"))
    }

    #[test]
    fn predicate_matches_every_matrix_row() {
        let fixture = load_transition_vectors();
        for row in fixture["matrix"].as_array().expect("matrix") {
            let from = row["from"].as_str().expect("from");
            let to = row["to"].as_str().expect("to");
            assert_eq!(
                is_open_loop_status_transition(from, to),
                row["predicate"].as_bool().expect("predicate"),
                "{from}->{to}"
            );
        }
    }

    #[test]
    fn predicate_returns_false_for_invalid_status_strings() {
        let fixture = load_transition_vectors();
        for row in fixture["invalid_status"].as_array().expect("invalid_status") {
            let from = row["from"].as_str().expect("from");
            let to = row["to"].as_str().expect("to");
            assert!(!is_open_loop_status_transition(from, to), "{from}->{to}");
        }
    }

    fn assert_invalid_target<T: OpenLoopRecord>(
        make: fn(&str) -> T,
        variant: &str,
        to: &str,
        expected: &Map<String, Value>,
        closed_at: &Timestamp,
    ) {
        let result = transition_open_loop_status(&make("open"), to, closed_at);
        let SpokeResult::Reject(reject) = result else {
            panic!("{variant} target {to} must reject");
        };
        assert_eq!(
            reject.code,
            SpokeRejectCode::InvalidStatus,
            "{variant} target {to}"
        );
        assert_eq!(
            reject.details.as_ref(),
            Some(expected),
            "{variant} target {to}"
        );
    }

    #[test]
    fn transition_returns_invalid_status_for_invalid_targets() {
        let fixture = load_transition_vectors();
        let closed_at = transition_timestamp("2026-12-03T00:00:00Z");
        for row in fixture["invalid_status"].as_array().expect("invalid_status") {
            let from = row["from"].as_str().expect("from");
            let to = row["to"].as_str().expect("to");
            let expected = row["details"].as_object().expect("details").clone();
            if OpenLoopStatus::from_str(to).is_err() {
                assert_invalid_target(open_loop_record, "OpenLoop", to, &expected, &closed_at);
                assert_invalid_target(
                    dyadic_open_loop_record,
                    "DyadicOpenLoop",
                    to,
                    &expected,
                    &closed_at,
                );
                continue;
            }
            // A row whose current status is invalid is unrepresentable in the
            // typed API: `status` is the generated enum, so the TS-only
            // invalid-current-status refusal has no Rust counterpart here.
            assert!(
                serde_json::from_value::<OpenLoop>(open_loop_json(from)).is_err(),
                "OpenLoop must refuse an invalid current status {from}"
            );
            assert!(
                serde_json::from_value::<DyadicOpenLoop>(dyadic_open_loop_json(from)).is_err(),
                "DyadicOpenLoop must refuse an invalid current status {from}"
            );
        }
    }

    fn assert_allowed_edge<T>(
        make: fn(&str) -> T,
        variant: &str,
        from: &str,
        to: &str,
        expected: &Map<String, Value>,
    ) where
        T: OpenLoopRecord + serde::Serialize,
    {
        let label = format!("{variant} {from}->{to}");
        let closed_at = transition_timestamp(expected["closed_at"].as_str().expect("closed_at"));
        let input = make(from);
        let before = serde_json::to_value(&input).expect("serialize input");
        let result = transition_open_loop_status(&input, to, &closed_at);

        assert_eq!(
            serde_json::to_value(&input).expect("serialize input"),
            before,
            "{label} input unchanged"
        );

        let SpokeResult::Ok(value) = result else {
            panic!("{label} must succeed");
        };
        let after = serde_json::to_value(&value).expect("serialize result");
        assert_eq!(after["status"], expected["status"].clone(), "{label} status");
        assert_eq!(
            after["closed_at"],
            expected["closed_at"].clone(),
            "{label} closed_at"
        );

        // Every member other than the two transition members is preserved
        // verbatim, and the result gains no member beyond `closed_at`.
        let mut before_rest = before.as_object().expect("object").clone();
        let mut after_rest = after.as_object().expect("object").clone();
        before_rest.remove("status");
        before_rest.remove("closed_at");
        after_rest.remove("status");
        after_rest.remove("closed_at");
        assert_eq!(after_rest, before_rest, "{label} members preserved");
    }

    #[test]
    fn allowed_edges_apply_without_mutating_the_input() {
        let fixture = load_transition_vectors();
        for row in fixture["matrix"].as_array().expect("matrix") {
            if !row["predicate"].as_bool().expect("predicate") {
                continue;
            }
            let from = row["from"].as_str().expect("from");
            let to = row["to"].as_str().expect("to");
            let expected = row["result"].as_object().expect("result");
            assert_allowed_edge(open_loop_record, "OpenLoop", from, to, expected);
            assert_allowed_edge(
                dyadic_open_loop_record,
                "DyadicOpenLoop",
                from,
                to,
                expected,
            );
        }
    }

    fn assert_refused_edge<T: OpenLoopRecord>(
        make: fn(&str) -> T,
        variant: &str,
        from: &str,
        to: &str,
        closed_at: &Timestamp,
    ) {
        let result = transition_open_loop_status(&make(from), to, closed_at);
        let SpokeResult::Reject(reject) = result else {
            panic!("{variant} {from}->{to} must refuse");
        };
        assert_eq!(
            reject.code,
            SpokeRejectCode::InvalidStatusTransition,
            "{variant} {from}->{to}"
        );
        assert_eq!(
            reject.details,
            Some(Map::from_iter([
                ("from".to_owned(), json!(from)),
                ("to".to_owned(), json!(to)),
            ])),
            "{variant} {from}->{to}"
        );
    }

    #[test]
    fn refused_edges_return_invalid_status_transition() {
        let fixture = load_transition_vectors();
        let closed_at = transition_timestamp("2026-12-03T00:00:00Z");
        for row in fixture["matrix"].as_array().expect("matrix") {
            if row["predicate"].as_bool().expect("predicate") {
                continue;
            }
            let from = row["from"].as_str().expect("from");
            let to = row["to"].as_str().expect("to");
            assert_refused_edge(open_loop_record, "OpenLoop", from, to, &closed_at);
            assert_refused_edge(
                dyadic_open_loop_record,
                "DyadicOpenLoop",
                from,
                to,
                &closed_at,
            );
        }
    }

    #[test]
    fn transition_preserves_the_concrete_dyadic_variant() {
        let result = transition_open_loop_status(
            &dyadic_open_loop_record("open"),
            "resolved",
            &transition_timestamp("2026-12-03T00:00:00Z"),
        );
        let SpokeResult::Ok(value) = result else {
            panic!("dyadic allowed edge must succeed");
        };
        let wire = serde_json::to_value(&value).expect("serialize dyadic result");
        assert_eq!(wire["counterparty_entry_id"], json!("entry_bob"));
    }

    #[test]
    fn transition_accepts_an_already_typed_timestamp_without_a_validation_branch() {
        // Sub-second precision survives verbatim: the helper applies no
        // second timestamp grammar, only the wire-year range check.
        let closed_at = transition_timestamp("2026-12-03T00:00:00.123456789Z");
        let result = transition_open_loop_status(
            &open_loop_record("open"),
            "resolved",
            &closed_at,
        );
        let SpokeResult::Ok(value) = result else {
            panic!("typed Timestamp must be accepted");
        };
        let wire = serde_json::to_value(&value).expect("serialize result");
        assert_eq!(wire["closed_at"], json!("2026-12-03T00:00:00.123456789Z"));
    }

    fn assert_out_of_range_closed_at<T>(make: fn(&str) -> T, variant: &str)
    where
        T: OpenLoopRecord + serde::Serialize,
    {
        use chrono::{TimeZone, Utc};

        // `Timestamp(pub DateTime<Utc>)` is publicly constructible, so a
        // caller can bypass `parse_strict` with a UTC year the four-digit
        // wire grammar cannot render; an allowed transition must reject it
        // with `InvalidInput`, never panic.
        let closed_at = Timestamp(Utc.with_ymd_and_hms(10000, 1, 1, 0, 30, 0).unwrap());
        let input = make("open");
        let before = serde_json::to_value(&input).expect("serialize input");
        let result = transition_open_loop_status(&input, "resolved", &closed_at);

        let SpokeResult::Reject(reject) = result else {
            panic!("{variant} out-of-range closed_at must reject");
        };
        assert_eq!(
            reject.code,
            SpokeRejectCode::InvalidInput,
            "{variant} out-of-range closed_at"
        );
        assert_eq!(
            reject.details,
            Some(Map::from_iter([
                ("field".to_owned(), json!("closed_at")),
                ("reason".to_owned(), json!("out_of_range")),
            ])),
            "{variant} out-of-range closed_at details"
        );
        assert_eq!(
            serde_json::to_value(&input).expect("serialize input"),
            before,
            "{variant} input unchanged"
        );
    }

    #[test]
    fn transition_refuses_a_caller_constructed_timestamp_outside_the_wire_year() {
        assert_out_of_range_closed_at(open_loop_record, "OpenLoop");
        assert_out_of_range_closed_at(dyadic_open_loop_record, "DyadicOpenLoop");
    }

    fn assert_direct_set_closed_refusal<T>(make: fn(&str) -> T, variant: &str)
    where
        T: OpenLoopRecord + serde::Serialize,
    {
        let closed_at = transition_timestamp("2026-12-03T00:00:00Z");

        // Every disallowed pair refuses with the same structured transition
        // error and leaves the record untouched — including `open -> open`
        // (which would set `closed_at` on an open record) and
        // `terminal -> open` (a reopen).
        for (from, to) in [
            ("open", OpenLoopStatus::Open),
            ("resolved", OpenLoopStatus::Open),
            ("resolved", OpenLoopStatus::Cancelled),
        ] {
            let mut record = make(from);
            let before = serde_json::to_value(&record).expect("serialize input");
            let SpokeResult::Reject(reject) = record.set_closed(to, &closed_at) else {
                panic!("{variant} {from} -> {to} must refuse");
            };
            assert_eq!(
                reject.code,
                SpokeRejectCode::InvalidStatusTransition,
                "{variant} {from} -> {to}"
            );
            assert_eq!(
                reject.details,
                Some(Map::from_iter([
                    ("from".to_owned(), json!(from)),
                    ("to".to_owned(), json!(to.to_string())),
                ])),
                "{variant} {from} -> {to} details"
            );
            assert_eq!(
                serde_json::to_value(&record).expect("serialize input"),
                before,
                "{variant} {from} -> {to} input unchanged"
            );
        }
    }

    #[test]
    fn set_closed_refuses_every_disallowed_status_pair() {
        assert_direct_set_closed_refusal(open_loop_record, "OpenLoop");
        assert_direct_set_closed_refusal(dyadic_open_loop_record, "DyadicOpenLoop");
    }

    fn assert_set_closed_clears_resolution<T>(mut json_input: Value, variant: &str)
    where
        T: OpenLoopRecord + serde::Serialize + serde::de::DeserializeOwned,
    {
        let closed_at = transition_timestamp("2026-12-03T00:00:00Z");
        json_input["resolution"] = json!({ "text": "Paid in full." });
        let mut record: T = serde_json::from_value(json_input).expect("record with resolution");

        let result = record.set_closed(OpenLoopStatus::Cancelled, &closed_at);
        assert!(
            matches!(result, SpokeResult::Ok(())),
            "{variant} open -> cancelled must succeed"
        );

        // The wire contract forbids `resolution` outside `resolved`, so a
        // stale one must not survive the status change.
        let wire = serde_json::to_value(&record).expect("serialize result");
        assert_eq!(wire["status"], json!("cancelled"), "{variant} status");
        assert_eq!(
            wire["closed_at"],
            json!("2026-12-03T00:00:00Z"),
            "{variant} closed_at"
        );
        assert!(
            wire.get("resolution").is_none(),
            "{variant} stale resolution must be cleared"
        );
    }

    #[test]
    fn set_closed_clears_resolution_for_a_non_resolved_target() {
        assert_set_closed_clears_resolution::<OpenLoop>(open_loop_json("open"), "OpenLoop");
        assert_set_closed_clears_resolution::<DyadicOpenLoop>(
            dyadic_open_loop_json("open"),
            "DyadicOpenLoop",
        );
    }
}
