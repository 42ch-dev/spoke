//! Regression pins for the history list/diff generated wire types:
//!
//! - a diff operation's `value` keeps an explicitly present `null`
//!   (`Some(Value::Null)`) distinct from an absent member, so an `add` or
//!   `replace` carrying `null` survives a typed round-trip and `remove`
//!   stays value-less;
//! - `limit` accepts an integral float spelling (`2.0` ≡ `2`), rejects an
//!   explicit `null`, and keeps omission (`None`).

use std::num::NonZeroU64;

use serde_json::{json, Value};
use spoke_schemas::{HistoryRevisionsDiffResponse, HistoryRevisionsListRequest};

fn decode_diff(input: Value) -> HistoryRevisionsDiffResponse {
    serde_json::from_value(input).expect("diff response decodes")
}

fn list_request(limit: Option<Value>) -> Value {
    let mut value = json!({
        "entity_kind": "knowledge_entry",
        "entity_id": "ke_mira_harbor",
    });
    if let Some(limit) = limit {
        value["limit"] = limit;
    }
    value
}

#[test]
fn diff_value_preserves_explicit_null_and_omission() {
    let decoded = decode_diff(json!({
        "from_revision": 1,
        "to_revision": 3,
        "operations": [
            { "op": "add", "path": "/a", "value": null },
            { "op": "remove", "path": "/b" },
            { "op": "replace", "path": "/c", "value": 2 }
        ]
    }));

    let HistoryRevisionsDiffResponse::Variant0 { operations, .. } = decoded else {
        panic!("expected the success branch");
    };
    assert_eq!(operations[0].value, Some(Value::Null));
    assert_eq!(operations[1].value, None);
    assert_eq!(operations[2].value, Some(json!(2)));

    let encoded = serde_json::to_value(HistoryRevisionsDiffResponse::Variant0 {
        from_revision: 1,
        to_revision: 3,
        operations,
        extensions: None,
    })
    .expect("diff response encodes");
    assert_eq!(encoded["operations"][0]["value"], Value::Null);
    assert!(encoded["operations"][1].get("value").is_none());
}

#[test]
fn list_limit_accepts_integral_float_and_keeps_omission() {
    let decoded: HistoryRevisionsListRequest =
        serde_json::from_value(list_request(Some(json!(2.0)))).expect("2.0 decodes");
    assert_eq!(decoded.limit, NonZeroU64::new(2));

    let omitted: HistoryRevisionsListRequest =
        serde_json::from_value(list_request(None)).expect("omitted limit decodes");
    assert_eq!(omitted.limit, None);
    let encoded = serde_json::to_value(omitted).expect("request encodes");
    assert!(encoded.get("limit").is_none());
}

#[test]
fn list_limit_rejects_explicit_null() {
    assert!(serde_json::from_value::<HistoryRevisionsListRequest>(list_request(Some(Value::Null))).is_err());
}
