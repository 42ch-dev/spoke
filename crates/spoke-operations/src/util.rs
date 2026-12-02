//! Typify ergonomics helpers — read dynamic `body` fields without parallel wire DTOs.

use crate::result::{spoke_reject, spoke_ok_unit, SpokeRejectCode, SpokeResult};
use serde_json::{Map, Value};
use spoke_schemas::integers::{REVISION_MAX, SCHEMA_VERSION_MAX};
use spoke_schemas::knowledge_entry::KnowledgeEntry;
use spoke_schemas::knowledge_entry::KnowledgeEntryBody;
use spoke_schemas::source_anchor::SourceAnchor;

/// Extract a trimmed non-empty string field from a JSON object value.
pub(crate) fn trimmed_string_field(value: &Value, field: &str) -> Option<String> {
    let text = value.get(field)?.as_str()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// Read `body.summary` per assemble rules from wire JSON (preserves typify-stripped keys).
pub(crate) fn extract_snippet_from_body_wire(body: &Value) -> Option<String> {
    trimmed_string_field(body, "summary")
}

/// Serialize a generated `KnowledgeEntryBody` to JSON for field reads (known fields only).
pub(crate) fn knowledge_entry_body_to_json(body: &KnowledgeEntryBody) -> Value {
    serde_json::to_value(body).unwrap_or(Value::Object(Map::new()))
}

/// Validate wire `body` is a JSON object (TS assemble `validateAssembleKnowledgeEntry`).
pub(crate) fn validate_assemble_body_wire(body_wire: &Value, entry_id: &str) -> SpokeResult<()> {
    if body_wire.is_object() {
        return spoke_ok_unit();
    }

    let mut details = Map::new();
    details.insert("entry_id".into(), Value::String(entry_id.to_owned()));
    details.insert("field".into(), Value::String("body".into()));
    spoke_reject(
        SpokeRejectCode::InvalidPacketInput,
        "KnowledgeEntry body must be an object",
        Some(details),
    )
}

/// Preserve `body` wire JSON from a KnowledgeEntry wire object before typify deserialize.
pub(crate) fn body_wire_from_entry_wire(entry_wire: &Value) -> Value {
    entry_wire
        .get("body")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()))
}

/// The nested provenance-anchor `schema_version`s obey the same
/// `[1, 2^53-1]` SchemaVersion domain as the entry's own member: the
/// generated `NonZeroU64` carriers have no ceiling, so the typed decode
/// alone cannot enforce it.
pub(crate) fn validate_anchor_schema_versions(entry: &KnowledgeEntry) -> SpokeResult<()> {
    let anchors = [
        (
            "source_anchor",
            entry.source_anchor.as_ref().map(|a| a.schema_version.0.get()),
        ),
        (
            "adoption_anchor",
            entry
                .adoption_anchor
                .as_ref()
                .map(|a| a.schema_version.0.get()),
        ),
    ];
    for (field, version) in anchors {
        let Some(version) = version else { continue };
        if version > SCHEMA_VERSION_MAX {
            let mut details = Map::new();
            details.insert("field".into(), Value::String(field.to_owned()));
            details.insert("schema_version".into(), Value::from(version));
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                format!("KnowledgeEntry {field} schema_version must be an integer in [1, 2^53-1]"),
                Some(details),
            );
        }
    }
    spoke_ok_unit()
}

/// Closed-shape gate for a wire `SourceAnchor` (TS `isValidSourceAnchor`).
///
/// The generated typed decode rejects unknown keys, the non-`sha256`
/// algorithm, a non-64-hex digest, empty snapshot strings and missing
/// members. The pin objects are checked for object shape before decode:
/// Serde also accepts a sequence by field order, which TypeScript refuses.
/// The ceiling is read from the decoded `schema_version`, so integral
/// spellings such as `1.0` / `1e0` are accepted like the TypeScript gate.
pub(crate) fn validate_source_anchor(anchor: &Value) -> SpokeResult<()> {
    let reject = |message: &str| {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("source_anchor".into()));
        spoke_reject(SpokeRejectCode::InvalidInput, message, Some(details))
    };

    if !anchor.is_object() {
        return reject("source_anchor must be an object");
    }

    for pin in ["span_digest", "source_snapshot"] {
        if anchor.get(pin).is_some_and(|value| !value.is_object()) {
            return reject(&format!("source_anchor.{pin} must be an object"));
        }
    }

    let decoded = match serde_json::from_value::<SourceAnchor>(anchor.clone()) {
        Ok(decoded) => decoded,
        Err(_) => return reject("source_anchor must match the closed SourceAnchor shape"),
    };
    if decoded.schema_version.get() > SCHEMA_VERSION_MAX {
        return reject("source_anchor schema_version must be an integer in [1, 2^53-1]");
    }

    spoke_ok_unit()
}

/// Validate wire `revision` per promote rules (TS `validateRevision`):
/// omitted or `null` is fine, otherwise a non-negative integer in the
/// inclusive `[0, 2^53]` revision domain. An exact integer token is
/// compared as itself (an exact `2^53 + 1` refuses); only an integral float
/// spelling falls back to its parsed value.
pub(crate) fn validate_revision_wire(revision: Option<&Value>) -> SpokeResult<()> {
    let Some(value) = revision else {
        return spoke_ok_unit();
    };

    if value.is_null() {
        return spoke_ok_unit();
    }

    let in_domain = match value.as_u64() {
        Some(revision) => revision <= REVISION_MAX,
        None => value.as_f64().is_some_and(|revision| {
            revision.fract() == 0.0 && (0.0..=REVISION_MAX as f64).contains(&revision)
        }),
    };

    if in_domain {
        return spoke_ok_unit();
    }

    let mut details = Map::new();
    details.insert("revision".into(), value.clone());
    spoke_reject(
        SpokeRejectCode::InvalidInput,
        "KnowledgeEntry revision must be an integer in [0, 2^53] or omitted",
        Some(details),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn digest(value: &str) -> Value {
        json!({ "algorithm": "sha256", "value": value })
    }

    fn anchor(extra: Value) -> Value {
        let mut anchor = json!({
            "schema_version": 1,
            "source_id": "src_1",
            "extensions": {},
        });
        anchor
            .as_object_mut()
            .expect("anchor object")
            .extend(extra.as_object().expect("extra object").clone());
        anchor
    }

    #[test]
    fn source_anchor_accepts_valid_digest_and_snapshot_shapes() {
        let hex = "a".repeat(64);
        for value in [
            anchor(json!({})),
            anchor(json!({ "span_digest": digest(&hex) })),
            anchor(json!({ "source_snapshot": { "system": "git", "revision": "4f3c1a0" } })),
            anchor(json!({ "source_snapshot": { "revision": "v1.2.3" } })),
            anchor(json!({
                "span_digest": digest(&hex),
                "source_snapshot": { "system": "git", "revision": "4f3c1a0" },
            })),
            anchor(json!({
                "span": { "start": 0, "end": 12 },
                "label": "Act I",
                "mime_type": "text/plain",
                "span_digest": digest(&hex),
                "source_snapshot": { "system": "git", "revision": "4f3c1a0" },
            })),
        ] {
            assert!(validate_source_anchor(&value).is_ok(), "{value}");
        }
    }

    #[test]
    fn source_anchor_accepts_integral_schema_version_spellings() {
        for value in [
            anchor(json!({ "schema_version": 1.0 })),
            serde_json::from_str::<Value>(
                r#"{"schema_version":1e0,"source_id":"src_1","extensions":{}}"#,
            )
            .expect("1e0 spelling"),
        ] {
            assert!(validate_source_anchor(&value).is_ok(), "{value}");
        }

        let above = serde_json::from_str::<Value>(
            r#"{"schema_version":9007199254740992,"source_id":"src_1","extensions":{}}"#,
        )
        .expect("2^53 spelling");
        assert!(validate_source_anchor(&above).is_reject());
    }

    #[test]
    fn source_anchor_rejects_malformed_closed_shapes() {
        let hex = "a".repeat(64);
        for value in [
            anchor(json!({ "span_digest": digest(&"A".repeat(64)) })),
            anchor(json!({ "span_digest": digest(&"a".repeat(63)) })),
            anchor(json!({ "span_digest": digest(&"a".repeat(65)) })),
            anchor(json!({ "span_digest": { "value": hex.clone() } })),
            anchor(json!({ "span_digest": { "algorithm": "sha256" } })),
            anchor(json!({ "span_digest": { "algorithm": "sha256", "value": hex.clone(), "salt": "x" } })),
            anchor(json!({ "source_snapshot": { "system": "git" } })),
            anchor(json!({ "source_snapshot": { "revision": "" } })),
            anchor(json!({ "source_snapshot": { "system": "", "revision": "abc" } })),
            anchor(json!({ "source_snapshot": { "system": "git", "revision": "abc", "ref": "main" } })),
            anchor(json!({ "span_digest": ["sha256", hex.clone()] })),
            anchor(json!({ "source_snapshot": ["4f3c1a0", "git"] })),
            anchor(json!({ "span": { "start": 0, "end": 1, "unit": "char" } })),
            anchor(json!({ "content_digest": "x" })),
            anchor(json!({ "source_id": 7 })),
            anchor(json!({ "schema_version": 0 })),
            anchor(json!({ "schema_version": 9_007_199_254_740_992u64 })),
            anchor(json!({ "extensions": null })),
            anchor(json!({ "extensions": { "Product": {} } })),
            anchor(json!({ "extensions": { "product": "x" } })),
            json!({ "schema_version": 1, "source_id": "src_1" }),
            Value::Null,
            json!([]),
            anchor(json!({ "span_digest": { "algorithm": "md5", "value": hex } })),
        ] {
            assert!(validate_source_anchor(&value).is_reject(), "{value}");
        }
    }
}
