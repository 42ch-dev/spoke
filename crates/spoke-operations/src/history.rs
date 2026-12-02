//! `spoke-history` family helpers: the port result type and the
//! canonical-JSON snapshot comparison (spoke-history contract: two providers
//! returning the same snapshot at the same revision MUST produce identical
//! bytes under RFC 8785 canonical JSON).

use crate::result::{spoke_ok, spoke_reject, SpokeRejectCode, SpokeResult};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use spoke_schemas::{RevisionSnapshot, Scope};

/// `history.revisions.prune` success value (spoke-history contract
/// §Checkpoints, pruning, and `floor_revision`): a plain object — the
/// schema carries no named `HistoryPruneResult` type.
///
/// `deleted` counts checkpoints deleted by this call; it excludes the live
/// row and does not count derived revisions. `floor_revision` is
/// `newest_deleted_checkpoint_revision + 1` when at least one checkpoint was
/// deleted; `None` (wire `null`) on a no-op, including `keep` >= the
/// available checkpoint count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPruneResult {
    /// Number of checkpoints deleted by this call.
    pub deleted: u64,
    /// Newest deleted checkpoint revision + 1, or `None` on a no-op. The
    /// current retained floor for subsequent replay.
    pub floor_revision: Option<u64>,
}

/// Whether two [`RevisionSnapshot`]s are byte-identical under RFC 8785
/// canonical JSON — the contract's provider-equality rule.
///
/// Rejects with `INVALID_INPUT` when either snapshot cannot be serialized
/// to canonical bytes.
pub fn revision_snapshots_equal_canonical(
    left: &RevisionSnapshot,
    right: &RevisionSnapshot,
) -> SpokeResult<bool> {
    let left = match serde_jcs::to_vec(left) {
        Ok(bytes) => bytes,
        Err(error) => {
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                format!("JCS canonicalization failed: {error}"),
                None,
            );
        }
    };
    let right = match serde_jcs::to_vec(right) {
        Ok(bytes) => bytes,
        Err(error) => {
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                format!("JCS canonicalization failed: {error}"),
                None,
            );
        }
    };
    spoke_ok(left == right)
}

/// One listed revision: its number and the stored entity's `created_at`, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryRevisionEntry {
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// `history.revisions.list` success value (spoke-history ADR §Proposal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryRevisionList {
    pub revisions: Vec<HistoryRevisionEntry>,
    pub floor_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// JSON Patch operation kind; the generator never emits `move`, `copy` or `test`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JsonPatchOp {
    Add,
    Remove,
    Replace,
}

/// One JSON Patch operation. `value` is `Some` iff `op` is not `remove`;
/// an explicit `null` stays `Some(Value::Null)` instead of collapsing to an
/// absent member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonPatchOperation {
    pub op: JsonPatchOp,
    pub path: String,
    #[serde(
        default,
        deserialize_with = "spoke_schemas::presence::deserialize_json_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<Value>,
}

/// `history.revisions.diff` success value (spoke-history ADR §Proposal).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryRevisionDiff {
    pub from_revision: u64,
    pub to_revision: u64,
    pub operations: Vec<JsonPatchOperation>,
}

/// `limit` used when a list request omits it.
pub const HISTORY_LIST_DEFAULT_LIMIT: u64 = 100;
/// Largest accepted list `limit`; a larger value refuses, never clamps.
pub const HISTORY_LIST_MAX_LIMIT: u64 = 1000;

/// Cursor schema version carried as the `v` member.
pub const HISTORY_CURSOR_VERSION: u64 = 1;
/// Maximum cursor length in UTF-8 bytes, `h1.` prefix included.
pub const HISTORY_CURSOR_MAX_BYTES: usize = 4096;

const HISTORY_CURSOR_PREFIX: &str = "h1.";
const HISTORY_CURSOR_KEYS: [&str; 6] =
    ["after", "entity_id", "entity_kind", "limit", "scope", "v"];
/// Largest revision both stacks represent exactly (`2^53`).
const MAX_REVISION: u64 = 1 << 53;

/// The selectors and page size a cursor is bound to.
#[derive(Debug, Clone)]
pub struct HistoryCursorBinding {
    pub scope: Scope,
    pub entity_kind: String,
    pub entity_id: String,
    pub limit: u64,
}

fn invalid_input<T>(message: impl Into<String>) -> SpokeResult<T> {
    spoke_reject(SpokeRejectCode::InvalidInput, message, None)
}

/// Canonical value of a cursor's owning integer member. `serde_jcs` refuses
/// `2^53` as an integer token, so the inclusive endpoint is written as its
/// equal `f64` — the same treatment the signed envelope applies, and the
/// same bytes TypeScript's `canonicalize` emits.
fn cursor_revision_number(value: u64) -> Value {
    if value == MAX_REVISION {
        Value::from(value as f64)
    } else {
        Value::from(value)
    }
}

/// Re-spell only the cursor's owning integer members (`after`, `limit`) at
/// the inclusive endpoint before canonicalization; every other member keeps
/// its token, so a value past `2^53` still refuses.
fn cursor_canonical_body(parsed: &Value) -> Result<String, serde_json::Error> {
    let mut canonical = parsed.clone();
    if let Some(members) = canonical.as_object_mut() {
        for key in ["after", "limit"] {
            if members.get(key).and_then(Value::as_u64) == Some(MAX_REVISION) {
                members.insert(key.to_string(), Value::from(MAX_REVISION as f64));
            }
        }
    }
    serde_jcs::to_string(&canonical)
}

/// Encode a list cursor: `h1.` plus the RFC 8785 canonical JSON of the
/// binding and the last returned revision. Refuses `INVALID_INPUT` when the
/// result exceeds [`HISTORY_CURSOR_MAX_BYTES`] UTF-8 bytes.
pub fn encode_history_cursor(
    binding: &HistoryCursorBinding,
    after: u64,
) -> SpokeResult<String> {
    if after > MAX_REVISION || binding.limit > MAX_REVISION {
        return invalid_input("cursor position must be a revision integer");
    }
    let payload = serde_json::json!({
        "after": cursor_revision_number(after),
        "entity_id": binding.entity_id,
        "entity_kind": binding.entity_kind,
        "limit": cursor_revision_number(binding.limit),
        "scope": &binding.scope,
        "v": HISTORY_CURSOR_VERSION,
    });
    let body = match serde_jcs::to_string(&payload) {
        Ok(body) => body,
        Err(error) => {
            return invalid_input(format!(
                "cursor is not canonicalizable (RFC 8785): {error}"
            ));
        }
    };
    let cursor = format!("{HISTORY_CURSOR_PREFIX}{body}");
    if cursor.len() > HISTORY_CURSOR_MAX_BYTES {
        return invalid_input(format!(
            "cursor exceeds {HISTORY_CURSOR_MAX_BYTES} UTF-8 bytes"
        ));
    }
    spoke_ok(cursor)
}

/// Decode a list cursor, refusing `INVALID_INPUT` unless it is the exact
/// canonical encoding of this binding and a revision position.
pub fn decode_history_cursor(
    cursor: &str,
    binding: &HistoryCursorBinding,
) -> SpokeResult<u64> {
    let Some(body) = cursor.strip_prefix(HISTORY_CURSOR_PREFIX) else {
        return invalid_input("cursor prefix is not h1.");
    };
    if cursor.len() > HISTORY_CURSOR_MAX_BYTES {
        return invalid_input(format!(
            "cursor exceeds {HISTORY_CURSOR_MAX_BYTES} UTF-8 bytes"
        ));
    }
    let parsed: Value = match serde_json::from_str(body) {
        Ok(parsed) => parsed,
        Err(_) => return invalid_input("cursor body is not JSON"),
    };
    let Some(object) = parsed.as_object() else {
        return invalid_input("cursor body is not an object");
    };
    if object.len() != HISTORY_CURSOR_KEYS.len()
        || HISTORY_CURSOR_KEYS
            .iter()
            .any(|key| !object.contains_key(*key))
    {
        return invalid_input("cursor carries an unexpected member");
    }
    match cursor_canonical_body(&parsed) {
        Ok(canonical) if canonical == body => {}
        Ok(_) => return invalid_input("cursor body is not canonical (RFC 8785)"),
        Err(error) => {
            return invalid_input(format!(
                "cursor is not canonicalizable (RFC 8785): {error}"
            ));
        }
    }
    if object.get("v").and_then(Value::as_u64) != Some(HISTORY_CURSOR_VERSION) {
        return invalid_input("cursor version is not 1");
    }
    let (Some(after), Some(limit)) = (
        object.get("after").and_then(Value::as_u64),
        object.get("limit").and_then(Value::as_u64),
    ) else {
        return invalid_input("cursor position must be a revision integer");
    };
    if after > MAX_REVISION || limit > MAX_REVISION {
        return invalid_input("cursor position must be a revision integer");
    }
    if object.get("entity_kind").and_then(Value::as_str)
        != Some(binding.entity_kind.as_str())
        || object.get("entity_id").and_then(Value::as_str)
            != Some(binding.entity_id.as_str())
        || limit != binding.limit
    {
        return invalid_input("cursor is bound to another selector or limit");
    }
    let scope_matches = match (object.get("scope"), serde_jcs::to_vec(&binding.scope)) {
        (Some(scope), Ok(bound)) => serde_jcs::to_vec(scope)
            .map(|bytes| bytes == bound)
            .unwrap_or(false),
        _ => false,
    };
    if !scope_matches {
        return invalid_input("cursor is bound to another scope");
    }
    spoke_ok(after)
}

/// Stack-safe deep copy of a decoded JSON value. `Value::clone` recurses, so
/// an emitted patch payload nested arbitrarily deep would exhaust the call
/// stack; containers are rebuilt from an explicit task stack instead.
fn clone_json_value(value: &Value) -> Value {
    enum CopyTask<'a> {
        Descend(&'a Value),
        BuildArray(usize),
        BuildObject(Vec<String>),
    }

    let mut tasks = vec![CopyTask::Descend(value)];
    let mut values: Vec<Value> = Vec::new();
    while let Some(task) = tasks.pop() {
        match task {
            CopyTask::Descend(node) => match node {
                Value::Array(items) => {
                    tasks.push(CopyTask::BuildArray(items.len()));
                    for item in items.iter().rev() {
                        tasks.push(CopyTask::Descend(item));
                    }
                }
                Value::Object(map) => {
                    let entries: Vec<&Value> = map.values().collect();
                    tasks.push(CopyTask::BuildObject(map.keys().cloned().collect()));
                    for item in entries.into_iter().rev() {
                        tasks.push(CopyTask::Descend(item));
                    }
                }
                scalar => values.push(scalar.clone()),
            },
            CopyTask::BuildArray(len) => {
                let items = values.split_off(values.len() - len);
                values.push(Value::Array(items));
            }
            CopyTask::BuildObject(keys) => {
                let items = values.split_off(values.len() - keys.len());
                let mut map = Map::new();
                for (key, item) in keys.into_iter().zip(items) {
                    map.insert(key, item);
                }
                values.push(Value::Object(map));
            }
        }
    }
    values.pop().expect("one cloned root")
}

enum DiffTask<'a> {
    Compare {
        path: String,
        from: &'a Value,
        to: &'a Value,
    },
    Emit(JsonPatchOperation),
}

/// Total, deterministic JSON Patch generator over two decoded JSON values
/// (spoke-history ADR §Diff). Emits only `add`, `remove` and `replace`, with
/// absolute RFC 6901 paths; scalars compare by canonical bytes and object
/// keys visit in RFC 8785 UTF-16 order. Traversal uses an explicit stack, so
/// deeply nested values never exhaust the call stack.
pub fn diff_json_values(from: &Value, to: &Value) -> Vec<JsonPatchOperation> {
    let mut operations = Vec::new();
    let mut stack = vec![DiffTask::Compare {
        path: String::new(),
        from,
        to,
    }];
    while let Some(task) = stack.pop() {
        let (path, from, to) = match task {
            DiffTask::Emit(operation) => {
                operations.push(operation);
                continue;
            }
            DiffTask::Compare { path, from, to } => (path, from, to),
        };
        match (from, to) {
            (Value::Object(left), Value::Object(right)) => {
                let mut keys: Vec<&String> = left.keys().chain(right.keys()).collect();
                // RFC 8785 sorts keys by UTF-16 code units, not UTF-8 bytes.
                keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
                keys.dedup_by(|next, prior| next.as_str() == prior.as_str());
                // Push in reverse so the stack pops keys in ascending order.
                for key in keys.into_iter().rev() {
                    let child = format!(
                        "{path}/{}",
                        key.replace('~', "~0").replace('/', "~1")
                    );
                    match (left.get(key), right.get(key)) {
                        (Some(_), None) => stack.push(DiffTask::Emit(JsonPatchOperation {
                            op: JsonPatchOp::Remove,
                            path: child,
                            value: None,
                        })),
                        (None, Some(value)) => stack.push(DiffTask::Emit(JsonPatchOperation {
                            op: JsonPatchOp::Add,
                            path: child,
                            value: Some(clone_json_value(value)),
                        })),
                        (Some(left_value), Some(right_value)) => {
                            stack.push(DiffTask::Compare {
                                path: child,
                                from: left_value,
                                to: right_value,
                            });
                        }
                        (None, None) => {}
                    }
                }
            }
            (Value::Array(left), Value::Array(right)) => {
                let common = left.len().min(right.len());
                // Push additions, then removals, then compares, each reversed,
                // so the stack pops compares ascending, removals descending,
                // additions ascending.
                for index in (left.len()..right.len()).rev() {
                    stack.push(DiffTask::Emit(JsonPatchOperation {
                        op: JsonPatchOp::Add,
                        path: format!("{path}/{index}"),
                        value: Some(clone_json_value(&right[index])),
                    }));
                }
                for index in right.len()..left.len() {
                    stack.push(DiffTask::Emit(JsonPatchOperation {
                        op: JsonPatchOp::Remove,
                        path: format!("{path}/{index}"),
                        value: None,
                    }));
                }
                for index in (0..common).rev() {
                    stack.push(DiffTask::Compare {
                        path: format!("{path}/{index}"),
                        from: &left[index],
                        to: &right[index],
                    });
                }
            }
            (Value::Null, Value::Null)
            | (Value::Bool(_), Value::Bool(_))
            | (Value::Number(_), Value::Number(_))
            | (Value::String(_), Value::String(_)) => {
                let equal = matches!(
                    (serde_jcs::to_vec(from), serde_jcs::to_vec(to)),
                    (Ok(left), Ok(right)) if left == right
                );
                if !equal {
                    operations.push(JsonPatchOperation {
                        op: JsonPatchOp::Replace,
                        path,
                        value: Some(clone_json_value(to)),
                    });
                }
            }
            _ => operations.push(JsonPatchOperation {
                op: JsonPatchOp::Replace,
                path,
                value: Some(clone_json_value(to)),
            }),
        }
    }
    operations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> RevisionSnapshot {
        serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_mira_harbor",
            "revision": 3,
            "snapshot": {
                "schema_version": 1,
                "entry_id": "ke_mira_harbor",
                "entry_type": "character",
                "canonical_name": "Mira",
                "status": "confirmed",
                "body": {},
                "extensions": {}
            },
            "extensions": {}
        }))
        .expect("snapshot fixture decodes")
    }

    #[test]
    fn identical_snapshots_compare_equal() {
        match revision_snapshots_equal_canonical(&snapshot(), &snapshot()) {
            SpokeResult::Ok(equal) => assert!(equal),
            SpokeResult::Reject(reject) => panic!("fixture must canonicalize: {reject:?}"),
        }
    }

    #[test]
    fn different_revisions_compare_unequal() {
        let mut other = snapshot();
        other.revision = 4;
        match revision_snapshots_equal_canonical(&snapshot(), &other) {
            SpokeResult::Ok(equal) => assert!(!equal),
            SpokeResult::Reject(reject) => panic!("fixture must canonicalize: {reject:?}"),
        }
    }

    #[test]
    fn member_order_does_not_change_the_canonical_bytes() {
        // The same document written with members in a different order has
        // the same RFC 8785 bytes — this is the property the helper exists
        // to assert.
        let reordered: RevisionSnapshot = serde_json::from_value(serde_json::json!({
            "extensions": {},
            "snapshot": {
                "extensions": {},
                "body": {},
                "status": "confirmed",
                "canonical_name": "Mira",
                "entry_type": "character",
                "entry_id": "ke_mira_harbor",
                "schema_version": 1
            },
            "revision": 3,
            "entity_id": "ke_mira_harbor",
            "entity_kind": "knowledge_entry",
            "schema_version": 1
        }))
        .expect("reordered fixture decodes");
        match revision_snapshots_equal_canonical(&snapshot(), &reordered) {
            SpokeResult::Ok(equal) => assert!(equal),
            SpokeResult::Reject(reject) => panic!("fixture must canonicalize: {reject:?}"),
        }
    }

    #[test]
    fn prune_result_wire_shape() {
        let value = serde_json::to_value(HistoryPruneResult {
            deleted: 1,
            floor_revision: Some(2),
        })
        .expect("serialize");
        assert_eq!(value, serde_json::json!({"deleted": 1, "floor_revision": 2}));
        let value = serde_json::to_value(HistoryPruneResult {
            deleted: 0,
            floor_revision: None,
        })
        .expect("serialize");
        assert_eq!(value, serde_json::json!({"deleted": 0, "floor_revision": null}));
    }

    fn fixture(name: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/history-conformance")
            .join(name);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("fixture {name} reads: {error}"));
        serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("fixture {name} parses: {error}"))
    }

    fn cursor_binding(value: &Value) -> HistoryCursorBinding {
        HistoryCursorBinding {
            scope: serde_json::from_value(value["scope"].clone()).expect("scope"),
            entity_kind: value["entity_kind"]
                .as_str()
                .expect("entity_kind")
                .to_owned(),
            entity_id: value["entity_id"].as_str().expect("entity_id").to_owned(),
            limit: value["limit"].as_u64().expect("limit"),
        }
    }

    #[test]
    fn cursor_vectors_match_shared_fixture() {
        let fixture = fixture("revision-list.json");
        for vector in fixture["vectors"].as_array().expect("vectors") {
            let id = vector["id"].as_str().expect("id");
            let binding = cursor_binding(&vector["binding"]);
            let after = vector["after"].as_u64().expect("after");
            match vector["encode"].as_str() {
                Some("accept") => {
                    let cursor = match encode_history_cursor(&binding, after) {
                        SpokeResult::Ok(cursor) => cursor,
                        SpokeResult::Reject(reject) => {
                            panic!("{id}: encode refused: {reject:?}");
                        }
                    };
                    assert_eq!(
                        cursor,
                        vector["cursor"].as_str().expect("cursor"),
                        "{id}"
                    );
                }
                Some("reject") => assert!(
                    matches!(
                        encode_history_cursor(&binding, after),
                        SpokeResult::Reject(reject)
                            if reject.code == SpokeRejectCode::InvalidInput
                    ),
                    "{id}: encode must refuse"
                ),
                _ => {}
            }
            let replay = match vector.get("replay_binding") {
                Some(value) => cursor_binding(value),
                None => binding,
            };
            let cursor = vector["cursor"].as_str().expect("cursor");
            match vector["decode"].as_str() {
                Some("accept") => {
                    match decode_history_cursor(cursor, &replay) {
                        SpokeResult::Ok(position) => assert_eq!(position, after, "{id}"),
                        SpokeResult::Reject(reject) => {
                            panic!("{id}: decode refused: {reject:?}");
                        }
                    }
                }
                Some("reject") => assert!(
                    matches!(
                        decode_history_cursor(cursor, &replay),
                        SpokeResult::Reject(reject)
                            if reject.code == SpokeRejectCode::InvalidInput
                    ),
                    "{id}: decode must refuse"
                ),
                _ => panic!("{id}: vector must state a decode outcome"),
            }
        }
    }

    #[test]
    fn cursor_byte_cap_counts_the_whole_cursor() {
        let fixture = fixture("revision-list.json");
        let vectors = fixture["vectors"].as_array().expect("vectors");
        for (id, expected) in [
            ("byte-cap-exact", HISTORY_CURSOR_MAX_BYTES),
            ("byte-cap-exceeded-non-bmp", HISTORY_CURSOR_MAX_BYTES + 1),
        ] {
            let vector = vectors
                .iter()
                .find(|vector| vector["id"] == id)
                .unwrap_or_else(|| panic!("{id} vector"));
            assert_eq!(vector["cursor"].as_str().expect("cursor").len(), expected, "{id}");
        }
    }

    #[test]
    fn diff_vectors_match_shared_fixture() {
        let fixture = fixture("revision-diff.json");
        for vector in fixture["vectors"].as_array().expect("vectors") {
            let id = vector["id"].as_str().expect("id");
            let operations = diff_json_values(&vector["from"], &vector["to"]);
            let canonical = serde_jcs::to_string(&operations).expect("operations canonicalize");
            assert_eq!(
                canonical,
                vector["operations"].as_str().expect("operations"),
                "{id}"
            );
            for operation in &operations {
                assert!(
                    matches!(
                        operation.op,
                        JsonPatchOp::Add | JsonPatchOp::Remove | JsonPatchOp::Replace
                    ),
                    "{id}"
                );
                assert_eq!(
                    operation.op == JsonPatchOp::Remove,
                    operation.value.is_none(),
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn json_patch_value_presence_round_trips() {
        let add: JsonPatchOperation = serde_json::from_value(
            serde_json::json!({"op": "add", "path": "/v", "value": null}),
        )
        .expect("add decodes");
        assert_eq!(add.value, Some(Value::Null));
        assert_eq!(
            serde_json::to_value(&add).expect("add encodes"),
            serde_json::json!({"op": "add", "path": "/v", "value": null})
        );

        let replace: JsonPatchOperation = serde_json::from_value(
            serde_json::json!({"op": "replace", "path": "/v", "value": null}),
        )
        .expect("replace decodes");
        assert_eq!(replace.value, Some(Value::Null));
        assert_eq!(
            serde_json::to_value(&replace).expect("replace encodes"),
            serde_json::json!({"op": "replace", "path": "/v", "value": null})
        );

        let remove: JsonPatchOperation =
            serde_json::from_value(serde_json::json!({"op": "remove", "path": "/v"}))
                .expect("remove decodes");
        assert_eq!(remove.value, None);
        assert_eq!(
            serde_json::to_value(&remove).expect("remove encodes"),
            serde_json::json!({"op": "remove", "path": "/v"})
        );

        let generated = diff_json_values(
            &serde_json::json!({"v": 1}),
            &serde_json::json!({"v": null}),
        );
        assert_eq!(generated.len(), 1);
        assert_eq!(generated[0].op, JsonPatchOp::Replace);
        assert_eq!(generated[0].value, Some(Value::Null));
        assert_eq!(
            serde_json::to_value(&generated[0]).expect("operation encodes"),
            serde_json::json!({"op": "replace", "path": "/v", "value": null})
        );
    }

    #[test]
    fn deep_equal_arrays_do_not_overflow_the_stack() {
        let mut from = Value::from(0);
        let mut to = Value::from(0);
        for _ in 0..20_000 {
            from = Value::Array(vec![from]);
            to = Value::Array(vec![to]);
        }
        assert!(diff_json_values(&from, &to).is_empty());
        // Deep values drop recursively; leak them so only traversal depth is measured.
        std::mem::forget(from);
        std::mem::forget(to);
    }

    #[test]
    fn deep_add_payload_copy_is_stack_safe() {
        let mut nested = Value::from(0);
        for _ in 0..20_000 {
            nested = Value::Array(vec![nested]);
        }
        let from = serde_json::json!({});
        let mut to = Map::new();
        to.insert("deep".to_owned(), nested);
        let to = Value::Object(to);

        let operations = diff_json_values(&from, &to);
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].op, JsonPatchOp::Add);
        assert_eq!(operations[0].path, "/deep");
        assert!(operations[0].value.is_some());

        // Inputs and the emitted payload are deep; Drop recurses, so leak them
        // and leave only the payload copy on this thread's stack.
        std::mem::forget(operations);
        std::mem::forget(to);
        std::mem::forget(from);
    }
}
