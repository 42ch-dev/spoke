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

const SOURCE_ANCHOR_MEMBERS: [&str; 8] = [
    "schema_version",
    "source_id",
    "span",
    "label",
    "mime_type",
    "span_digest",
    "source_snapshot",
    "extensions",
];
const SOURCE_SPAN_MEMBERS: [&str; 2] = ["start", "end"];
const BYTE_DIGEST_MEMBERS: [&str; 2] = ["algorithm", "value"];
const SOURCE_SNAPSHOT_MEMBERS: [&str; 2] = ["system", "revision"];

fn unknown_member<'a>(value: &'a Map<String, Value>, allowed: &[&str], path: &str) -> Option<String> {
    value
        .keys()
        .find(|key| !allowed.contains(&key.as_str()))
        .map(|key| format!("{path}.{key} is not a declared member"))
}

fn is_lower_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_extension_namespace(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

/// Why `anchor` is not a closed wire `SourceAnchor`; `None` when it is.
///
/// Raw checks run before Serde so a positional array or an explicit `null`
/// cannot decode as an omitted member or an object. Only a reason string is
/// returned: caller-supplied values never enter the rejection details.
fn source_anchor_shape_error(anchor: &Value) -> Option<String> {
    let Some(anchor) = anchor.as_object() else {
        return Some("source_anchor must be an object".into());
    };
    if let Some(reason) = unknown_member(anchor, &SOURCE_ANCHOR_MEMBERS, "source_anchor") {
        return Some(reason);
    }
    for required in ["schema_version", "source_id", "extensions"] {
        if !anchor.contains_key(required) {
            return Some(format!("source_anchor.{required} is required"));
        }
    }
    for member in ["label", "mime_type", "span", "span_digest", "source_snapshot"] {
        if anchor.get(member).is_some_and(Value::is_null) {
            return Some(format!("source_anchor.{member} must not be null"));
        }
    }
    if !anchor.get("schema_version").is_some_and(Value::is_number) {
        return Some("source_anchor.schema_version must be a number".into());
    }
    if !anchor.get("source_id").is_some_and(Value::is_string) {
        return Some("source_anchor.source_id must be a string".into());
    }
    for member in ["label", "mime_type"] {
        if anchor.get(member).is_some_and(|value| !value.is_string()) {
            return Some(format!("source_anchor.{member} must be a string"));
        }
    }
    if let Some(span) = anchor.get("span") {
        let Some(span) = span.as_object() else {
            return Some("source_anchor.span must be an object".into());
        };
        if let Some(reason) = unknown_member(span, &SOURCE_SPAN_MEMBERS, "source_anchor.span") {
            return Some(reason);
        }
        for member in SOURCE_SPAN_MEMBERS {
            if !span.get(member).is_some_and(Value::is_number) {
                return Some(format!("source_anchor.span.{member} must be a number"));
            }
        }
    }
    if let Some(digest) = anchor.get("span_digest") {
        let Some(digest) = digest.as_object() else {
            return Some("source_anchor.span_digest must be an object".into());
        };
        if let Some(reason) =
            unknown_member(digest, &BYTE_DIGEST_MEMBERS, "source_anchor.span_digest")
        {
            return Some(reason);
        }
        match digest.get("algorithm") {
            Some(Value::String(algorithm)) if algorithm == "sha256" => {}
            _ => {
                return Some(
                    "source_anchor.span_digest.algorithm must be the string \"sha256\"".into(),
                )
            }
        }
        match digest.get("value") {
            Some(Value::String(value)) if is_lower_hex_64(value) => {}
            _ => {
                return Some(
                    "source_anchor.span_digest.value must be 64 lowercase hex characters".into(),
                )
            }
        }
    }
    if let Some(snapshot) = anchor.get("source_snapshot") {
        let Some(snapshot) = snapshot.as_object() else {
            return Some("source_anchor.source_snapshot must be an object".into());
        };
        if let Some(reason) =
            unknown_member(snapshot, &SOURCE_SNAPSHOT_MEMBERS, "source_anchor.source_snapshot")
        {
            return Some(reason);
        }
        for member in SOURCE_SNAPSHOT_MEMBERS {
            if snapshot.get(member).is_some_and(Value::is_null) {
                return Some(format!(
                    "source_anchor.source_snapshot.{member} must not be null"
                ));
            }
        }
        match snapshot.get("revision") {
            Some(Value::String(revision)) if !revision.is_empty() => {}
            _ => {
                return Some(
                    "source_anchor.source_snapshot.revision must be a non-empty string".into(),
                )
            }
        }
        if let Some(system) = snapshot.get("system") {
            if !system.as_str().is_some_and(|system| !system.is_empty()) {
                return Some(
                    "source_anchor.source_snapshot.system must be a non-empty string".into(),
                );
            }
        }
    }
    match anchor.get("extensions") {
        Some(Value::Object(extensions)) => {
            for (namespace, bag) in extensions {
                if !is_extension_namespace(namespace) {
                    return Some(format!(
                        "source_anchor.extensions.{namespace} is not a valid namespace"
                    ));
                }
                if !bag.is_object() {
                    return Some(format!(
                        "source_anchor.extensions.{namespace} must be an object"
                    ));
                }
            }
        }
        _ => return Some("source_anchor.extensions must be an object".into()),
    }
    None
}

/// Closed-shape gate for a wire `SourceAnchor` (TS `isValidSourceAnchor`).
///
/// Raw shape checks run first so Serde cannot normalize an explicitly null
/// optional member or a positional array into a valid anchor. The generated
/// decode then enforces the remaining typed rules; the ceiling is read from
/// the decoded `schema_version`, so integral spellings such as `1.0` / `1e0`
/// are accepted like the TypeScript gate.
pub fn validate_source_anchor(anchor: &Value) -> SpokeResult<()> {
    let reject = |reason: String| {
        let mut details = Map::new();
        details.insert("field".into(), Value::String("source_anchor".into()));
        details.insert("reason".into(), Value::String(reason.clone()));
        spoke_reject(SpokeRejectCode::InvalidInput, reason, Some(details))
    };

    if let Some(reason) = source_anchor_shape_error(anchor) {
        return reject(reason);
    }

    let decoded = match serde_json::from_value::<SourceAnchor>(anchor.clone()) {
        Ok(decoded) => decoded,
        Err(error) => {
            return reject(format!(
                "source_anchor failed closed-shape decode ({:?})",
                error.classify()
            ))
        }
    };
    if decoded.schema_version.get() > SCHEMA_VERSION_MAX {
        return reject("source_anchor schema_version must be an integer in [1, 2^53-1]".into());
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
    fn source_anchor_rejection_preserves_reason_and_field() {
        let value = anchor(json!({
            "source_snapshot": { "revision": "v1", "system": null },
        }));
        let SpokeResult::Reject(reject) = validate_source_anchor(&value) else {
            panic!("must reject");
        };
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        let details = reject.details.expect("details");
        assert_eq!(
            details.get("field").and_then(Value::as_str),
            Some("source_anchor")
        );
        assert!(
            details
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .contains("source_snapshot.system"),
            "reason must name the member: {details:?}"
        );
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
            anchor(json!({ "span_digest": { "algorithm": { "sha256": null }, "value": hex.clone() } })),
            anchor(json!({ "source_snapshot": { "revision": "4f3c1a0", "system": null } })),
            anchor(json!({ "span": [1.0, 2.0] })),
            anchor(json!({ "label": null })),
            anchor(json!({ "mime_type": null })),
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
