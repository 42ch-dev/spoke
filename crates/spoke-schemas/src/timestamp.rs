//! Strict RFC 3339 `date-time` parsing shared by every generated `Timestamp`
//! newtype and `StoredTimestamp` (spoke-data-model §Shared wire scalars).
//!
//! The ASCII grammar gate supplies the accepted spelling; `chrono` supplies
//! calendar validity, leap seconds and the offset ceiling. `chrono` alone is
//! too permissive: `DateTime::parse_from_rfc3339` admits a space in place of
//! `T` (`chrono`'s parser accepts `full-date " " full-time` for readability).

use chrono::{DateTime, ParseError, Utc};
use serde::de::{Deserializer, Error as DeError, Visitor};
use std::cmp::Ordering;
use std::fmt;

/// Parse one RFC 3339 `date-time` with an explicit offset (`Z` or `±hh:mm`).
pub fn parse_strict(value: &str) -> Result<DateTime<Utc>, ParseError> {
    if !grammar_ok(value.as_bytes()) {
        // shortcut: reuse chrono's error type so every caller keeps its
        // `ParseError` signature; the failure message is not part of the
        // contract. Upgrade if a distinguishable grammar error becomes
        // observable.
        return Err(DateTime::parse_from_rfc3339("").unwrap_err());
    }
    DateTime::parse_from_rfc3339(value).map(|parsed| parsed.with_timezone(&Utc))
}

/// Order two strict timestamps by the shared D12 instant model.
pub fn compare_strict(a: &str, b: &str) -> Result<Ordering, ParseError> {
    Ok(parse_strict(a)?.cmp(&parse_strict(b)?))
}

/// A strict timestamp that keeps the caller's spelling.
///
/// `effective_at.max` is both a comparison bound and part of two identities:
/// the Memory cursor binding and the typed ReflectionBasis / pinned-filter
/// identity. D12 defines the comparison over the instant, while D8 forbids
/// normalizing the spelling those identities carry. This type parses once
/// (the same strict gate as every generated `Timestamp`) and serializes the
/// original text, so an offset spelling survives typed decode → encode.
///
/// The codegen's scoped rewrite points the generated filter cutoff
/// (`CognitionFilterEffectiveAt.max`) and the record lineage bounds
/// (`valid_from` / `valid_until`) at this type; the shared `Timestamp`
/// newtype and every other record timestamp keep their generated shape.
///
/// Identity is the spelling, so equality and hashing see the original text.
/// Ordering is deliberately absent: comparing two spellings of one instant
/// must go through [`CognitionTimestamp::instant`] or the shared D12
/// comparator, never a derived ordering over the raw text.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CognitionTimestamp {
    spelling: String,
    instant: DateTime<Utc>,
}

impl CognitionTimestamp {
    /// Parse one strict RFC 3339 timestamp, keeping its source spelling.
    pub fn parse(value: &str) -> Result<Self, ParseError> {
        Ok(Self {
            spelling: value.to_owned(),
            instant: parse_strict(value)?,
        })
    }

    /// The parsed instant, for the shared ordering predicate.
    #[must_use]
    pub fn instant(&self) -> DateTime<Utc> {
        self.instant
    }

    /// The original wire spelling (never normalized).
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.spelling
    }
}

impl fmt::Display for CognitionTimestamp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.spelling)
    }
}

impl std::str::FromStr for CognitionTimestamp {
    type Err = ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl serde::Serialize for CognitionTimestamp {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.spelling)
    }
}

struct CognitionTimestampVisitor;

impl Visitor<'_> for CognitionTimestampVisitor {
    type Value = CognitionTimestamp;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an RFC 3339 date-time with an explicit offset")
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<Self::Value, E> {
        CognitionTimestamp::parse(value).map_err(E::custom)
    }
}

impl<'de> serde::Deserialize<'de> for CognitionTimestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(CognitionTimestampVisitor)
    }
}

struct StrictVisitor;

impl Visitor<'_> for StrictVisitor {
    type Value = DateTime<Utc>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an RFC 3339 date-time with an explicit offset")
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<Self::Value, E> {
        parse_strict(value).map_err(E::custom)
    }
}

struct OptionalStrictVisitor;

impl<'de> Visitor<'de> for OptionalStrictVisitor {
    type Value = Option<DateTime<Utc>>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an RFC 3339 date-time with an explicit offset, or null")
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserialize_strict(deserializer).map(Some)
    }
}

/// Strict decode for a generated direct `DateTime<Utc>` wire field.
pub fn deserialize_strict<'de, D>(deserializer: D) -> Result<DateTime<Utc>, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_str(StrictVisitor)
}

/// Strict decode for a generated `Option<DateTime<Utc>>` wire field.
pub fn deserialize_optional_strict<'de, D>(
    deserializer: D,
) -> Result<Option<DateTime<Utc>>, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_option(OptionalStrictVisitor)
}

fn grammar_ok(bytes: &[u8]) -> bool {
    let mut i = 0;
    if !digits(bytes, &mut i, 4) || !lit(bytes, &mut i, b'-') {
        return false;
    }
    if !digits(bytes, &mut i, 2) || !lit(bytes, &mut i, b'-') {
        return false;
    }
    if !digits(bytes, &mut i, 2) || !matches!(bytes.get(i), Some(b'T') | Some(b't')) {
        return false;
    }
    i += 1;
    if !digits(bytes, &mut i, 2) || !lit(bytes, &mut i, b':') {
        return false;
    }
    if !digits(bytes, &mut i, 2) || !lit(bytes, &mut i, b':') {
        return false;
    }
    if !digits(bytes, &mut i, 2) {
        return false;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    if !offset(bytes, &mut i) {
        return false;
    }
    i == bytes.len()
}

fn digits(bytes: &[u8], i: &mut usize, count: usize) -> bool {
    for _ in 0..count {
        if !bytes.get(*i).is_some_and(u8::is_ascii_digit) {
            return false;
        }
        *i += 1;
    }
    true
}

fn lit(bytes: &[u8], i: &mut usize, byte: u8) -> bool {
    if bytes.get(*i) != Some(&byte) {
        return false;
    }
    *i += 1;
    true
}

fn offset(bytes: &[u8], i: &mut usize) -> bool {
    match bytes.get(*i) {
        Some(&byte) if byte == b'Z' || byte == b'z' => {
            *i += 1;
            true
        }
        Some(&byte) if byte == b'+' || byte == b'-' => {
            *i += 1;
            digits(bytes, i, 2) && lit(bytes, i, b':') && digits(bytes, i, 2)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{compare_strict, parse_strict};
    use std::cmp::Ordering;
    use std::path::Path;

    fn parity_cases() -> serde_json::Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/timestamp-parity-cases.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
    }

    #[test]
    fn accepts_the_wire_grammar() {
        for value in [
            "2026-07-23T09:00:00Z",
            "2026-07-23t09:00:00z",
            "2026-07-23T09:00:00.1234567890+08:00",
            "2026-07-23T09:00:00-00:00",
            "2026-07-23T09:00:60Z",
            "0000-01-01T00:00:00Z",
            "2026-07-23T09:00:00+23:59",
        ] {
            assert!(parse_strict(value).is_ok(), "expected {value} to parse");
        }
    }

    #[test]
    fn refuses_spellings_chrono_alone_admits() {
        for value in [
            "2026-11-23 10:00:00Z",
            "2026-11-23 10:00:00",
            "2026-11-23T10:00:00 UTC",
            "2026-11-23T10:00:00utc",
            "\u{a0}2026-11-23T10:00:00Z",
            "2026-11-23T10:00:00Z\n",
            "2026-11-23T10:00:5Z",
            "2026-11-23T10:00:00",
        ] {
            assert!(parse_strict(value).is_err(), "expected {value} to refuse");
        }
    }

    #[test]
    fn accepts_offset_crossings_beyond_the_utc_wire_year() {
        // The wire accept-set is shared with TypeScript: an offset may push
        // the normalized UTC instant outside the four-digit year. The typed
        // conversion boundary (`set_closed` in spoke-operations) refuses such
        // instants; the parser must keep accepting the spelling.
        for value in ["9999-12-31T23:30:00-01:00", "0000-01-01T00:30:00+01:00"] {
            assert!(parse_strict(value).is_ok(), "expected {value} to parse");
        }
    }

    #[test]
    fn normalizes_explicit_offsets_to_utc() {
        let parsed = parse_strict("2026-07-23T09:00:00+08:00").expect("offset timestamp parses");
        assert_eq!(parsed.to_rfc3339(), "2026-07-23T01:00:00+00:00");
    }

    #[test]
    fn refuses_values_outside_the_calendar_or_offset_range() {
        for value in [
            "2026-02-30T09:00:00Z",
            "2026-13-01T09:00:00Z",
            "2026-07-23T24:00:00Z",
            "2026-07-23T09:00:00+24:00",
            "2026-07-23T09:00:00+23:60",
            "2026-07-23T09:00:00+08",
        ] {
            assert!(parse_strict(value).is_err(), "expected {value} to refuse");
        }
    }

    #[test]
    fn orders_the_shared_ordered_groups() {
        let cases = parity_cases();
        let mut previous: Option<String> = None;
        for group in cases["ordered"].as_array().expect("ordered list") {
            let members: Vec<&str> = match group {
                serde_json::Value::String(value) => vec![value.as_str()],
                other => other
                    .as_array()
                    .expect("ordered group")
                    .iter()
                    .map(|value| value.as_str().expect("ordered member"))
                    .collect(),
            };
            assert!(!members.is_empty(), "ordered group must not be empty");
            for member in &members {
                assert_eq!(
                    compare_strict(members[0], member).expect("compare"),
                    Ordering::Equal,
                    "{member} should equal {}",
                    members[0]
                );
            }
            if let Some(previous) = &previous {
                assert_eq!(
                    compare_strict(previous, members[0]).expect("compare"),
                    Ordering::Less,
                    "{} should sort before {}",
                    previous,
                    members[0]
                );
            }
            previous = Some(members[0].to_string());
        }
    }

    #[test]
    fn refuses_the_shared_reject_set() {
        let cases = parity_cases();
        for value in cases["reject"].as_array().expect("reject list") {
            let value = value.as_str().expect("reject member");
            assert!(
                compare_strict(value, "2026-07-23T09:00:00Z").is_err(),
                "expected {value} to have no instant order"
            );
        }
    }

    #[test]
    fn cognition_timestamp_preserves_the_wire_spelling() {
        use super::CognitionTimestamp;
        use chrono::Datelike;

        for value in [
            "2026-07-23T06:00:00Z",
            "2026-07-23T08:00:00+02:00",
            "2026-07-23t09:00:00.1234567890z",
            "9999-12-31T23:30:00-01:00",
        ] {
            let parsed = CognitionTimestamp::parse(value).expect("strict spelling parses");
            assert_eq!(parsed.as_str(), value);
            assert_eq!(
                serde_json::to_value(&parsed).expect("serializes"),
                serde_json::json!(value),
                "encode keeps the supplied spelling"
            );
            let decoded: CognitionTimestamp =
                serde_json::from_value(serde_json::json!(value)).expect("decodes");
            assert_eq!(decoded.as_str(), value);
        }

        // Equivalent instants are one order but two identities.
        let zulu = CognitionTimestamp::parse("2026-07-23T06:00:00Z").expect("zulu");
        let offset = CognitionTimestamp::parse("2026-07-23T08:00:00+02:00").expect("offset");
        assert_eq!(zulu.instant(), offset.instant());
        assert_ne!(zulu.as_str(), offset.as_str());

        // A four-digit raw year crossing into UTC year 10000 keeps its text.
        let boundary = CognitionTimestamp::parse("9999-12-31T23:30:00-01:00").expect("boundary");
        assert_eq!(boundary.instant().year(), 10000);
        assert_eq!(boundary.as_str(), "9999-12-31T23:30:00-01:00");
        assert_eq!(
            serde_json::to_value(&boundary).expect("serializes"),
            serde_json::json!("9999-12-31T23:30:00-01:00")
        );

        for value in ["2026-11-23 10:00:00Z", "2026-11-23T10:00:00"] {
            assert!(
                CognitionTimestamp::parse(value).is_err(),
                "expected {value} to refuse"
            );
        }
    }
}
