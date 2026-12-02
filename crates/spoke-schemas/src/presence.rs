//! Presence-sensitive wire decoding.
//!
//! A member typed as optional arbitrary JSON keeps an explicitly present
//! `null` distinct from an absent member. serde's `Option` collapses both to
//! `None`, which would drop the `value` of an `add`/`replace` operation on
//! round-trip (spoke-history §Diff).

use serde::{Deserialize, Deserializer};

/// One optional arbitrary JSON member: present (including explicit `null`)
/// decodes to `Some`, absent stays `None`.
pub fn deserialize_json_value<'de, D>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error>
where
    D: Deserializer<'de>,
{
    serde_json::Value::deserialize(deserializer).map(Some)
}
