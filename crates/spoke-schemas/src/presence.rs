//! Presence-sensitive wire decoding for generated optional members.
//!
//! An absent member and an explicitly present `null` are different requests in
//! the closed SPOKE grammars, but a plain `Option<T>` collapses both into
//! `None` before any typed gate can see the difference.

use serde::de::{Deserializer, Error as DeError, Visitor};
use serde::Deserialize;
use std::fmt;
use std::marker::PhantomData;

/// Decode a present member as its own value: absence stays `None`, an
/// explicit `null` fails instead of collapsing into omission.
///
/// The codegen points `CognitionFilter.effective_at` at this decoder: the
/// member is an optional predicate, and dropping a present-but-null filter
/// before the selector re-checks its grammar would silently widen the
/// selection.
pub fn deserialize_present_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct PresentOption<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for PresentOption<T> {
        type Value = Option<T>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a present value; null is not accepted")
        }

        fn visit_some<De: Deserializer<'de>>(
            self,
            deserializer: De,
        ) -> Result<Self::Value, De::Error> {
            T::deserialize(deserializer).map(Some)
        }

        fn visit_none<E: DeError>(self) -> Result<Self::Value, E> {
            Err(E::custom("member must not be null"))
        }
    }

    deserializer.deserialize_option(PresentOption(PhantomData))
}

/// One optional arbitrary JSON member: present (including explicit `null`)
/// decodes to `Some`, absent stays `None`.
///
/// Without it, serde's `Option` collapses a present `null` to `None`, which
/// would drop the `value` of an `add`/`replace` operation on round-trip
/// (spoke-history §Diff).
pub fn deserialize_json_value<'de, D>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error>
where
    D: Deserializer<'de>,
{
    serde_json::Value::deserialize(deserializer).map(Some)
}
