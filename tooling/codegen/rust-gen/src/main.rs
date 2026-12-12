//! Generate Rust types from SPOKE JSON Schemas using typify.

use glob::glob;
use schemars::schema::RootSchema;
use serde_json::Value;
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use typify::{TypeSpace, TypeSpaceImpl, TypeSpaceSettings};

const EXPECTED_SCHEMA_COUNT: usize = 136;

// typify breaks recursion cycles by boxing the child type id it finds in its
// active set. When the cycle reaches a recursive struct through a *shared*
// `Option<T>` entry (deduped across properties), that entry itself is boxed:
// the struct field becomes `Box<Option<T>>` with a bare `#[serde(default)]`.
// serde then serializes an absent field as `null`, violating the wire rule
// that absent is never serialized as null. Reorder such fields to
// `Option<Box<T>>` with `skip_serializing_if` so the absent member stays
// absent. The remaining occurrences (builder struct fields and setters) use
// the same token prefix and only need the type-order swap; bracket positions
// are unchanged by the swap.
const BARE_DEFAULT_ATTR: &str = "# [serde (default)]";
const BOXED_OPTION: &str = ":: std :: boxed :: Box < :: std :: option :: Option";
const OPTION_BOXED: &str = ":: std :: option :: Option < :: std :: boxed :: Box";
const SKIP_NONE: &str =
    "# [serde (default , skip_serializing_if = \"::std::option::Option::is_none\")]";

// typify maps an optional array to `Vec<T>` + `skip_serializing_if =
// "Vec::is_empty"`, which collapses an explicitly present `[]` into absence on
// the typed round-trip. That is fine for pure value objects, but the memory
// transfer/import carriers are byte bound: §6.13 seals each chunk's JSON minus
// `chunk_digest`, and §7.1 counts the complete supplied `Content`. For those
// modules an optional array becomes `Option<Vec<T>>`, so absence and `[]` stay
// distinct while an explicit `null` stays invalid (the helper below rejects it
// instead of collapsing it to `None`). The builder keeps its `Vec`-taking
// setters and wraps the value in `Some`.
const PRESENCE_SENSITIVE_SCHEMAS: &[&str] = &[
    "data/revision-snapshot.schema.json",
    "data/memory-export-chunk.schema.json",
    "ops/history-revisions-get-response.schema.json",
    "ops/memory-capture-request.schema.json",
    "ops/memory-exports-get-response.schema.json",
    "ops/memory-imports-stage-request.schema.json",
    "ops/memory-records-create-request.schema.json",
    "ops/memory-records-update-request.schema.json",
];

// The same wire-presence rule applies to optional maps (`skip_serializing_if
// = "…Map::is_empty"` collapses `{}` into absence). The history snapshot
// carriers need it because revision replay must keep `modules: {}`,
// `body.state: {}` and friends byte-identical; the adoption request needs it
// because `extensions: {}` is a present member the TypeScript request keeps
// distinct from an absent one (spoke-knowledge-adoption contract §Request
// `extensions` emission). Every optional map in these modules becomes
// `Option<M>` — including enum-variant fields, which carry no `pub` and no
// builder.
const PRESENCE_SENSITIVE_MAP_SCHEMAS: &[&str] = &[
    "data/revision-snapshot.schema.json",
    "data/narrative-slot-item.schema.json",
    "data/narrative-dyadic-pack.schema.json",
    "data/narrative-participant-pack.schema.json",
    "data/narrative-shared-pack.schema.json",
    "ops/history-revisions-get-response.schema.json",
    "ops/knowledge-adopt-request.schema.json",
];

// Bundling inlines cross-document refs, so typify would redeclare a shared
// canonical type in every module that references it. These modules must
// compose with the single `data::HydrationHandle` the knowledge-view port
// uses instead of a module-local twin.
const CANONICAL_TYPE_REPLACEMENTS: &[(&str, &str, &str)] = &[
    (
        "ops/knowledge-hydrate-request.schema.json",
        "HydrationHandle",
        "crate::generated::data::HydrationHandle",
    ),
    (
        "ops/knowledge-hydrate-response.schema.json",
        "HydrationHandle",
        "crate::generated::data::HydrationHandle",
    ),
];

// History replay returns the stored entity byte-for-byte, so the nested
// `created_at` / `updated_at` must keep their wire spelling. typify maps the
// shared `Timestamp` definition to `chrono::DateTime<Utc>`, which re-spells on
// both decode (offset normalized to `Z`) and encode (fractional seconds
// trimmed to 0/3/6/9 digits). These modules' snapshot carriers type those
// members as `StoredTimestamp` — a `String`-backed newtype that still
// validates with chrono on decode (spoke-history §Stored timestamps).
const STORED_TIMESTAMP_SCHEMAS: &[&str] = &[
    "data/revision-snapshot.schema.json",
    "ops/history-revisions-get-response.schema.json",
];

// Narrative item carriers publish the Plan 3 lineage and validity members on
// the typed Pack path (`narrative-packs.md` § Generated types and lossless
// paths). typify emits a plain `Option` for `supersedes_item_key` and
// `Option<DateTime<Utc>>` for the two validity bounds, which collapses an
// explicit `null` into absence and re-spells a nonzero offset or more than
// nine fractional digits on encode. These modules type the two bounds as
// `WireTimestamp` and decode all three members presence-sensitively instead.
const NARRATIVE_WIRE_SCHEMAS: &[&str] = &[
    "data/narrative-slot-item.schema.json",
    "data/narrative-dyadic-pack.schema.json",
    "data/narrative-participant-pack.schema.json",
    "data/narrative-shared-pack.schema.json",
];

const NARRATIVE_VALIDITY_FIELDS: [&str; 2] = ["valid_from", "valid_until"];

/// Optional terminal timestamp on OpenLoop records. Participant has no
/// open-loop slot, so its absence from a Pack schema is expected.
const NARRATIVE_CLOSED_AT_FIELD: &str = "closed_at";

/// Optional resolution on OpenLoop records: an explicit `null` is outside the
/// `anyOf`, so it must stay invalid instead of collapsing into absence.
const NARRATIVE_RESOLUTION_FIELD: &str = "resolution";

// Decoded members carry this attribute in a wire struct (`pub` field) and in
// an enum's inline struct variant (private field); both decode from JSON, so
// both get the presence-sensitive decoder.
const PLAIN_OPTION_ATTR: &str =
    "# [serde (skip_serializing_if = \"::std::option::Option::is_none\")] ";
const PRESENT_OPTION_ATTR: &str = "# [serde (default , deserialize_with = \"deserialize_presence_sensitive\" , skip_serializing_if = \"::std::option::Option::is_none\")] ";
const OPTION_DATETIME_TYPE: &str =
    ":: std :: option :: Option < :: chrono :: DateTime < :: chrono :: offset :: Utc > >";
const OPTION_WIRE_TYPE: &str = ":: std :: option :: Option < WireTimestamp >";
const OPTION_BUILDER_WIRE_TYPE: &str =
    ":: std :: option :: Option < super :: WireTimestamp >";

const STORED_TIMESTAMP_FIELDS: [&str; 2] = ["created_at", "updated_at"];
const STORED_TIMESTAMP_OWNER: &str = "RevisionSnapshotSnapshot";
const STORED_TIMESTAMP_OPTION: &str = " : :: std :: option :: Option <";
const STORED_TIMESTAMP_TYPE: &str = " : :: std :: option :: Option < StoredTimestamp >";

const EMPTY_VEC_ATTR: &str =
    "# [serde (default , skip_serializing_if = \"::std::vec::Vec::is_empty\")] pub ";
const STRUCT_VEC_FIELD: &str = " : :: std :: vec :: Vec <";
const BUILDER_VEC_FIELD: &str = " : :: std :: result :: Result < :: std :: vec :: Vec <";
const BUILDER_STRING_TAIL: &str = " , :: std :: string :: String , >";
const SETTER_VEC_BOUND: &str = " < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < :: std :: vec :: Vec <";
const SETTER_VALUE: &str = "value . try_into ()";
const SETTER_SOME: &str = " . map (:: std :: option :: Option :: Some)";

const EMPTY_JSON_MAP_ATTR: &str =
    "# [serde (default , skip_serializing_if = \"::serde_json::Map::is_empty\")] ";
const EMPTY_HASH_MAP_ATTR: &str =
    "# [serde (default , skip_serializing_if = \"::std::collections::HashMap::is_empty\")] ";
const JSON_MAP_TYPE: &str = ":: serde_json :: Map <";
const HASH_MAP_TYPE: &str = ":: std :: collections :: HashMap <";
const BUILDER_RESULT_FIELD: &str = " : :: std :: result :: Result <";
const SETTER_BOUND_PREFIX: &str =
    " < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto <";

// The typify 0.4.x upgrade changed two pieces of the generated public API the
// wire contract already shipped: non-`String` newtypes lost their
// `TryFrom<&str>`/`TryFrom<String>` impls, and several `about` fields that the
// previous typify boxed inside `Option` came back unboxed. Both are breaking
// changes in an additive release, so the generator restores them.

// Schemas whose `about` fields were emitted as `Option<Box<SharedN>>` by the
// previous typify. Box placement was emission-order dependent and cannot be
// derived structurally — `memory-candidate`, `memory-export-chunk` and
// `memory-exports-get-response` carry `about: Option<SharedN>` fields that
// were never boxed and must stay unboxed — so the restore list is explicit.
const ABOUT_BOXED_SCHEMAS: &[&str] = &[
    "data/assemble-packet.schema.json",
    "data/memory-export-bundle.schema.json",
    "data/mind-state.schema.json",
    "ops/assemble-response.schema.json",
    "ops/memory-imports-stage-request.schema.json",
    "ops/memory-recall-response.schema.json",
    "ops/memory-records-get-response.schema.json",
    "ops/memory-records-list-response.schema.json",
];

// Final path segments that are never boxable field targets.
const NEVER_BOXED_ABOUT_TYPES: &[&str] =
    &["String", "Self", "Vec", "Box", "Option", "Result"];

/// Per-module presence decoder emitted by the optional-array rewrite.
const PRESENCE_ARRAY_DECODER: &str = "deserialize_presence_sensitive_array";

/// Shared exact-integer array decoder for modules whose members are bounded
/// integers (Narrative Pack advertisements): integral float spellings decode,
/// while `null`, negative, fractional and above-maximum members are refused.
const INTEGER_ARRAY_DECODER: &str = "crate::integers::deserialize_present_integer_array";

const PRESENCE_ARRAY_HELPER: &str = r#"
/// Presence-sensitive array decode: `Some` keeps an explicitly present array
/// (including `[]`) distinct from an absent member, while an explicit `null`
/// stays invalid — the schema admits arrays only.
fn deserialize_presence_sensitive_array<'de, D, T>(
    deserializer: D,
) -> ::std::result::Result<::std::option::Option<T>, D::Error>
where
    D: ::serde::Deserializer<'de>,
    T: ::serde::Deserialize<'de>,
{
    ::std::result::Result::Ok(::std::option::Option::Some(T::deserialize(
        deserializer,
    )?))
}
"#;

const PRESENCE_MAP_HELPER: &str = r#"
/// Presence-sensitive map decode: `Some` keeps an explicitly present map
/// (including `{}`) distinct from an absent member, while an explicit `null`
/// stays invalid — the schema admits objects only.
fn deserialize_presence_sensitive_map<'de, D, T>(
    deserializer: D,
) -> ::std::result::Result<::std::option::Option<T>, D::Error>
where
    D: ::serde::Deserializer<'de>,
    T: ::serde::Deserialize<'de>,
{
    ::std::result::Result::Ok(::std::option::Option::Some(T::deserialize(
        deserializer,
    )?))
}
"#;

const STORED_TIMESTAMP_IMPL: &str = r#"
/// RFC 3339 timestamp that keeps its stored wire spelling. Decode accepts the
/// same strings as `Timestamp` and encode returns the stored bytes, so a
/// replayed snapshot matches what the provider stored
/// (spoke-history §Stored timestamps).
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(try_from = "::std::string::String", into = "::std::string::String")]
pub struct StoredTimestamp(::std::string::String);

impl ::std::convert::TryFrom<&str> for StoredTimestamp {
    type Error = ::chrono::ParseError;

    fn try_from(value: &str) -> ::std::result::Result<Self, Self::Error> {
        crate::timestamp::parse_strict(value)?;
        ::std::result::Result::Ok(Self(value.to_string()))
    }
}

impl ::std::convert::TryFrom<::std::string::String> for StoredTimestamp {
    type Error = ::chrono::ParseError;

    fn try_from(value: ::std::string::String) -> ::std::result::Result<Self, Self::Error> {
        <Self as ::std::convert::TryFrom<&str>>::try_from(value.as_str())
    }
}

impl ::std::convert::From<StoredTimestamp> for ::std::string::String {
    fn from(value: StoredTimestamp) -> Self {
        value.0
    }
}
"#;

// typify maps the shared `Timestamp` definition to `chrono::DateTime<Utc>` and
// lets chrono parse it on both the serde path and `FromStr`; chrono's RFC 3339
// parsers admit a space separator, a `UTC` suffix, un-padded fields and
// surrounding whitespace, all refused by the wire grammar (spoke-data-model
// §Shared wire scalars). Every inlined copy of the definition is the same
// transparent newtype, so the rewrite matches on the inner type instead of the
// type name.
const TRANSPARENT_ATTR: &str = "# [serde (transparent)] pub struct ";
const STRICT_TIMESTAMP_ATTR: &str =
    "# [serde (try_from = \"::std::string::String\" , into = \"::std::string::String\")] pub struct ";
const CHRONO_PARSE_BODY: &str = "{ Ok (Self (value . parse () ?)) }";
const STRICT_PARSE_BODY: &str = "{ Ok (Self (crate :: timestamp :: parse_strict (value) ?)) }";

/// Whitespace-insensitive check for a transparent newtype whose inner type is
/// a `chrono::DateTime<…>` path, with or without a leading `::`. The rewrite
/// and the count share this predicate so a spelling variant cannot be counted
/// but left unrewritten.
fn is_datetime_newtype(tail: &str) -> bool {
    let body = tail.split(';').next().unwrap_or_default();
    let compact: String = body.chars().filter(|ch| !ch.is_whitespace()).collect();
    let Some(inner) = compact
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
    else {
        return false;
    };
    let inner = inner.strip_prefix("pub").unwrap_or(inner);
    let path = inner.strip_prefix("::").unwrap_or(inner);
    path.strip_prefix("chrono::DateTime<")
        .is_some_and(|suffix| suffix.ends_with('>'))
}

/// Byte length of the newtype name at the start of `rest`.
fn newtype_name_len(rest: &str) -> usize {
    rest.find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .unwrap_or(rest.len())
}

/// True for a transparent newtype whose inner type is `String` — typify's
/// bounded-string output for `minLength`/`pattern`. Its `TryFrom` already
/// enforces the bound, so no field-level integer decoder applies.
fn is_string_newtype(tail: &str) -> bool {
    let body = tail.split(';').next().unwrap_or_default();
    let compact: String = body.chars().filter(|ch| !ch.is_whitespace()).collect();
    let Some(inner) = compact
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
    else {
        return false;
    };
    let inner = inner.strip_prefix("pub").unwrap_or(inner);
    inner.strip_prefix("::").unwrap_or(inner) == "std::string::String"
}

/// Names of the transparent `String` newtypes declared in `rust`. A scalar
/// field named `revision` is a numeric revision-family member unless its type
/// is one of these bounded string carriers.
fn string_newtype_names(rust: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = rust;
    while let Some(idx) = rest.find(TRANSPARENT_ATTR) {
        rest = &rest[idx + TRANSPARENT_ATTR.len()..];
        let Some(end) = rest.find(';') else { break };
        let name_len = newtype_name_len(rest);
        if is_string_newtype(&rest[name_len..end]) {
            names.push(rest[..name_len].to_string());
        }
        rest = &rest[end + 1..];
    }
    names
}

/// Independent count of emitted transparent newtypes whose declaration carries
/// a `chrono::DateTime` inner type, regardless of the exact tail spelling the
/// rewrite matches. A copy that changes its inner-type representation is still
/// counted here, so the rewrite count cannot silently fall short.
fn count_datetime_newtypes(rust: &str) -> usize {
    let mut count = 0;
    let mut rest = rust;
    while let Some(idx) = rest.find(TRANSPARENT_ATTR) {
        rest = &rest[idx + TRANSPARENT_ATTR.len()..];
        let Some(end) = rest.find(';') else { break };
        if is_datetime_newtype(&rest[newtype_name_len(rest)..end]) {
            count += 1;
        }
        rest = &rest[end + 1..];
    }
    count
}

/// Strict-timestamp rewrite: every `DateTime<Utc>` newtype gets serde
/// `try_from`/`into = String` and one hand-written strict parser, so decode and
/// `FromStr` agree with the TypeScript gate. Encode uses the spelling chrono's
/// serde impl emits, keeping accepted values byte-identical.
fn rewrite_strict_timestamps(rust: &str) -> Result<String, String> {
    let rule = "strict timestamp";
    let mut out = String::with_capacity(rust.len() + 4096);
    let mut rest = rust;
    let mut names: Vec<String> = Vec::new();

    while let Some(idx) = rest.find(TRANSPARENT_ATTR) {
        out.push_str(&rest[..idx]);
        rest = &rest[idx + TRANSPARENT_ATTR.len()..];
        let name_len = newtype_name_len(rest);
        let name = &rest[..name_len];
        let tail = &rest[name_len..];
        if !is_datetime_newtype(tail) {
            // Some other transparent newtype keeps its generated attribute.
            out.push_str(TRANSPARENT_ATTR);
            continue;
        }
        out.push_str(STRICT_TIMESTAMP_ATTR);
        out.push_str(name);
        rest = tail;
        names.push(name.to_string());
    }
    out.push_str(rest);

    let datetime_newtypes = count_datetime_newtypes(rust);
    if datetime_newtypes != names.len() {
        return Err(format!(
            "{rule}: matched {} of {datetime_newtypes} DateTime newtype(s)",
            names.len()
        ));
    }

    for name in &names {
        let impl_head = format!("impl :: std :: str :: FromStr for {name} {{");
        let at = out
            .find(&impl_head)
            .ok_or_else(|| format!("{rule}: no FromStr impl for {name}"))?;
        // The parse body must belong to this impl: an unbounded search from the
        // head could consume a later newtype's body and leave this one relaxed.
        let brace = out[at..]
            .find('{')
            .map(|rel| at + rel)
            .ok_or_else(|| format!("{rule}: no FromStr body for {name}"))?;
        let close = matching_brace(&out, brace)
            .ok_or_else(|| format!("{rule}: unbalanced FromStr impl for {name}"))?;
        let body_at = out[brace..close]
            .find(CHRONO_PARSE_BODY)
            .map(|rel| brace + rel)
            .ok_or_else(|| format!("{rule}: unexpected FromStr body for {name}"))?;
        out.replace_range(
            body_at..body_at + CHRONO_PARSE_BODY.len(),
            STRICT_PARSE_BODY,
        );
    }

    if names.is_empty() {
        return Ok(out);
    }
    for name in &names {
        out.push_str(&format!(
            " impl :: std :: convert :: From < {name} > for :: std :: string :: String {{ fn from (value : {name}) -> Self {{ value . 0 . to_rfc3339_opts (:: chrono :: SecondsFormat :: AutoSi , true) }} }}"
        ));
    }
    eprintln!("{rule}s: {} newtype(s)", names.len());
    Ok(out)
}

// Bounded wire scalars (spoke-data-model §Shared wire scalars). typify maps
// every `SchemaVersion` inlined into an object to a bare `NonZeroU64`, and the
// revision family to `u64`/`NonZeroU64`; the shared newtype is typed
// `NonZeroU64`. The ceiling is enforced with a field-level decoder so those
// public types stay unchanged.
const WIRE_NONZERO_U64: &str = ":: std :: num :: NonZeroU64";
const WIRE_OPTION_NONZERO_U64: &str = ":: std :: option :: Option < :: std :: num :: NonZeroU64 >";
const WIRE_U64: &str = "u64";
const WIRE_I64: &str = "i64";
const WIRE_OPTION_U64: &str = ":: std :: option :: Option < u64 >";
const WIRE_DATETIME: &str = ":: chrono :: DateTime < :: chrono :: offset :: Utc >";
const WIRE_OPTION_DATETIME: &str =
    ":: std :: option :: Option < :: chrono :: DateTime < :: chrono :: offset :: Utc > >";
const WIRE_OPTION_JSON_VALUE: &str = ":: std :: option :: Option < :: serde_json :: Value >";

const REVISION_FIELDS: [&str; 9] = [
    "revision",
    "keep",
    "deleted",
    "floor_revision",
    "source_revision",
    "expected_base_revision",
    "expected_revision",
    "from_revision",
    "to_revision",
];

/// `Judgment` is the one member narrowed below the revision ceiling.
const JUDGMENT_OWNERS: [&str; 2] = ["JudgmentRef", "JudgmentEvidenceRef"];

/// True for a shared NonZeroU64 newtype that carries `schema_version`; its own
/// gated decoder already enforces the ceiling.
fn is_version_newtype(type_text: &str) -> bool {
    type_text == "SchemaVersion"
        || (type_text.starts_with("Shared")
            && type_text
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
}

fn bounded_field_path(
    owner: &str,
    name: &str,
    type_text: &str,
    doc: &str,
) -> Option<&'static str> {
    let judgment = JUDGMENT_OWNERS.contains(&owner);
    match (name, type_text) {
        // The diff response's `value` keeps an explicit `null` distinct from
        // an absent member; serde's `Option` would otherwise drop it.
        ("value", WIRE_OPTION_JSON_VALUE) if owner == "OneOfOperationsItem" => {
            Some("crate::presence::deserialize_json_value")
        }
        // History list `limit`: integral float spellings decode, an explicit
        // `null` is refused, and the service keeps the `[1, 1000]` bound.
        ("limit", WIRE_OPTION_NONZERO_U64) if owner == "HistoryRevisionsListRequest" => {
            Some("crate::integers::deserialize_optional_limit")
        }
        ("revision", WIRE_NONZERO_U64) if judgment => {
            Some("crate::integers::deserialize_judgment_revision")
        }
        ("revision", WIRE_OPTION_NONZERO_U64) if judgment => {
            Some("crate::integers::deserialize_optional_judgment_revision")
        }
        ("schema_version", WIRE_NONZERO_U64) => {
            Some("crate::integers::deserialize_schema_version")
        }
        (name, WIRE_NONZERO_U64) if REVISION_FIELDS.contains(&name) => {
            Some("crate::integers::deserialize_positive_revision")
        }
        (name, WIRE_OPTION_NONZERO_U64) if REVISION_FIELDS.contains(&name) => {
            Some("crate::integers::deserialize_optional_positive_revision")
        }
        (name, WIRE_U64) if REVISION_FIELDS.contains(&name) => {
            Some("crate::integers::deserialize_revision")
        }
        // `AssembleEntry.revision` is optional but not nullable: omission stays
        // valid through the serde default, while an explicit `null` is refused
        // like any other non-integer (spoke-ops assemble exclusion).
        ("revision", WIRE_OPTION_U64)
            if doc == "assemble-packet.schema.json" || doc == "assemble-response.schema.json" =>
        {
            Some("crate::integers::deserialize_strict_optional_revision")
        }
        (name, WIRE_OPTION_U64) if REVISION_FIELDS.contains(&name) => {
            Some("crate::integers::deserialize_optional_revision")
        }
        // `HostCapabilityManifest.module_packs` is an optional object, not a
        // nullable one: absence stays `None`, but a present `null` is outside
        // the schema domain (`type: object`) (spoke-data-model §Narrative
        // module packs). The generic presence decoder is the same strict
        // optional shape used by other non-nullable members.
        ("module_packs", ":: std :: option :: Option < HostCapabilityManifestModulePacks >") => {
            Some("crate::presence::deserialize_present_option")
        }
        // Pinned section byte facts. typify emits a bare `i64` for the
        // `[0, 2^53]` schema domain, so the generated handle would otherwise
        // accept negative and above-ceiling byte values.
        ("byte_size", WIRE_I64) if owner == "HydrationHandle" => {
            Some("crate::integers::deserialize_byte_size")
        }
        ("start" | "end", WIRE_I64) if owner == "HydrationHandleByteRange" => {
            Some("crate::integers::deserialize_byte_offset")
        }
        (_, WIRE_DATETIME) => Some("crate::timestamp::deserialize_strict"),
        (_, WIRE_OPTION_DATETIME) => Some("crate::timestamp::deserialize_optional_strict"),
        _ => None,
    }
}

/// The type expression starting at `text`, ending at the first depth-zero
/// `,`, `}` or `;`.
fn leading_type(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'<' => depth += 1,
            b'>' => depth = depth.saturating_sub(1),
            b',' | b'}' | b';' if depth == 0 => break,
            _ => {}
        }
        i += 1;
    }
    text[..i].trim_end()
}

/// Body range of the braced `struct`/`enum` declaration introduced by
/// `keyword` at `at`, plus its name. `None` for tuple/newtype forms.
fn braced_type_body(rust: &str, at: usize, keyword: &str) -> Option<(String, usize, usize)> {
    let name_at = at + keyword.len();
    let name_len = newtype_name_len(&rust[name_at..]);
    if name_len == 0 {
        return None;
    }
    let name = rust[name_at..name_at + name_len].to_string();
    let open = skip_ws(rust.as_bytes(), name_at + name_len);
    if rust.as_bytes().get(open) != Some(&b'{') {
        return None;
    }
    let close = matching_brace(rust, open)?;
    Some((name, open + 1, close))
}

/// Body range of `keyword`'s module, if present.
fn module_body_range(rust: &str, keyword: &str) -> Option<(usize, usize)> {
    let at = rust.find(keyword)?;
    let open = rust[at..].find('{').map(|rel| at + rel)?;
    let close = matching_brace(rust, open)?;
    Some((open, close))
}

/// Next `{` at or after `from`, before `limit`, skipping string literals.
fn next_brace(rust: &str, from: usize, limit: usize) -> Option<usize> {
    let bytes = rust.as_bytes();
    let mut i = from;
    while i < limit {
        match bytes[i] {
            b'"' => i = skip_string(bytes, i),
            b'{' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Every wire-field scope: each struct body plus each brace-delimited variant
/// body inside an enum. Builder structs, impls and function signatures are not
/// scopes, so their `value : Type` forms cannot be read as wire fields.
fn wire_field_scopes(rust: &str) -> Vec<(String, usize, usize)> {
    let builder = module_body_range(rust, "pub mod builder");
    let mut scopes = Vec::new();

    let mut search = 0usize;
    while let Some(rel) = rust[search..].find("pub struct ") {
        let at = search + rel;
        match braced_type_body(rust, at, "pub struct ") {
            Some((name, start, end)) => {
                let in_builder =
                    builder.is_some_and(|(open, close)| start > open && start < close);
                if !in_builder {
                    scopes.push((name, start, end));
                }
                search = end;
            }
            None => search = at + "pub struct ".len(),
        }
    }

    let mut search = 0usize;
    while let Some(rel) = rust[search..].find("pub enum ") {
        let at = search + rel;
        match braced_type_body(rust, at, "pub enum ") {
            Some((name, start, end)) => {
                let mut inner = start;
                while let Some(open) = next_brace(rust, inner, end) {
                    let Some(close) = matching_brace(rust, open) else {
                        break;
                    };
                    scopes.push((name.clone(), open + 1, close));
                    inner = close + 1;
                }
                search = end;
            }
            None => search = at + "pub enum ".len(),
        }
    }

    scopes.sort_by_key(|(_, start, _)| *start);
    scopes
}

/// Field name, its offset in `chunk`, and the declared type of the first
/// depth-zero `name : Type` in `chunk`.
fn chunk_field(chunk: &str) -> Option<(&str, usize, &str)> {
    let bytes = chunk.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                continue;
            }
            b'<' | b'(' | b'[' | b'{' => depth += 1,
            b'>' | b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b' ' if depth == 0 && bytes[i + 1] == b':' && bytes[i + 2] == b' ' => {
                let mut name_end = i;
                while name_end > 0 && bytes[name_end - 1] == b' ' {
                    name_end -= 1;
                }
                let mut name_start = name_end;
                while name_start > 0
                    && (bytes[name_start - 1].is_ascii_alphanumeric()
                        || bytes[name_start - 1] == b'_')
                {
                    name_start -= 1;
                }
                if name_start == name_end {
                    return None;
                }
                return Some((
                    &chunk[name_start..name_end],
                    name_start,
                    leading_type(&chunk[i + 3..]),
                ));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Annotate one field chunk. `None` when the chunk holds no gated field.
fn annotate_wire_chunk(
    owner: &str,
    chunk: &str,
    string_newtypes: &[String],
    doc: &str,
) -> Result<Option<String>, String> {
    let rule = "bounded wire field";
    let Some((name, name_start, type_text)) = chunk_field(chunk) else {
        return Ok(None);
    };
    let Some(path) = bounded_field_path(owner, name, type_text, doc) else {
        if name == "schema_version" {
            if !is_version_newtype(type_text) {
                return Err(format!(
                    "{rule}: unexpected type for {owner}::{name}: {type_text}"
                ));
            }
        } else if REVISION_FIELDS.contains(&name)
            && !string_newtypes.iter().any(|newtype| newtype == type_text)
        {
            return Err(format!(
                "{rule}: unexpected type for {owner}::{name}: {type_text}"
            ));
        } else if type_text.contains("DateTime") {
            return Err(format!(
                "{rule}: unrecognized timestamp type for {owner}::{name}: {type_text}"
            ));
        }
        return Ok(None);
    };
    let bytes = chunk.as_bytes();
    // typify already emits `deserialize_with = "::std::option::Option::deserialize"`
    // on some nullable members; the bounded decoder replaces that path rather
    // than adding a second serde attribute.
    const DESERIALIZE_WITH: &str = "deserialize_with = \"";
    if let Some(at) = chunk.find(DESERIALIZE_WITH) {
        let value_start = at + DESERIALIZE_WITH.len();
        let value_end = chunk[value_start..]
            .find('"')
            .map(|rel| value_start + rel)
            .ok_or_else(|| format!("{rule}: unterminated deserialize_with for {owner}::{name}"))?;
        let mut out = String::with_capacity(chunk.len() + path.len());
        out.push_str(&chunk[..value_start]);
        out.push_str(path);
        out.push_str(&chunk[value_end..]);
        return Ok(Some(out));
    }
    let mut insert = name_start;
    while insert > 0 && bytes[insert - 1] == b' ' {
        insert -= 1;
    }
    if insert >= 3 && &chunk[insert - 3..insert] == "pub" {
        let boundary = insert == 3 || matches!(bytes[insert - 4], b' ' | b'{' | b',' | b']');
        if boundary {
            insert -= 3;
            while insert > 0 && bytes[insert - 1] == b' ' {
                insert -= 1;
            }
        }
    }
    // `deserialize_with` removes serde's implicit `None` for an absent optional
    // member; keep the original absent-to-`None` behavior explicit. A required
    // nullable member (typify already emitted its own `deserialize_with`) must
    // stay required, so `default` is only added where absence was accepted.
    let needs_default = type_text.starts_with(":: std :: option :: Option <")
        && !attrs_have_serde_default(&chunk[..name_start]);
    let attr = if needs_default {
        format!("# [serde (default , deserialize_with = \"{path}\")] ")
    } else {
        format!("# [serde (deserialize_with = \"{path}\")] ")
    };
    let mut out = String::with_capacity(chunk.len() + attr.len());
    out.push_str(&chunk[..insert]);
    out.push_str(&attr);
    out.push_str(&chunk[insert..]);
    Ok(Some(out))
}

fn annotate_wire_scope(
    owner: &str,
    body: &str,
    string_newtypes: &[String],
    doc: &str,
) -> Result<(String, usize), String> {
    let mut out = String::with_capacity(body.len() + 64);
    let mut count = 0usize;
    for (index, chunk) in field_chunks(body).into_iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        match annotate_wire_chunk(owner, chunk, string_newtypes, doc)? {
            Some(annotated) => {
                out.push_str(&annotated);
                count += 1;
            }
            None => out.push_str(chunk),
        }
    }
    Ok((out, count))
}

/// Add `serde(deserialize_with = …)` to every bounded wire field, leaving the
/// public field types untouched.
fn enforce_bounded_wire_fields(rust: &str, doc: &str) -> Result<String, String> {
    let scopes = wire_field_scopes(rust);
    let string_newtypes = string_newtype_names(rust);
    let mut out = rust.to_string();
    let mut expected = 0usize;
    for (owner, start, end) in scopes.iter().rev() {
        if start >= end {
            continue;
        }
        let (body, count) = annotate_wire_scope(owner, &rust[*start..*end], &string_newtypes, doc)?;
        out.replace_range(*start..*end, &body);
        expected += count;
    }
    if expected == 0 {
        return Ok(rust.to_string());
    }
    // Prove every planned decoder landed: a shifted scope would leave a
    // bounded field decoding through the relaxed path.
    let written = out.matches("deserialize_with = \"crate::").count();
    if written != expected {
        return Err(format!(
            "bounded wire field: wrote {written} decoder(s) for {expected} field(s)"
        ));
    }
    eprintln!("bounded wire fields: {expected}");
    Ok(out)
}

const VERSION_NEWTYPE_TAIL: &str = " (pub :: std :: num :: NonZeroU64) ;";
const VERSION_NEWTYPE_ATTR_GATED: &str =
    "# [serde (try_from = \"u64\" , into = \"::std::num::NonZeroU64\")] pub struct ";
const SCHEMA_VERSION_PARSE_BODY: &str =
    "{ Ok (Self (crate :: integers :: parse_schema_version (value) ?)) }";

/// Names of the transparent `NonZeroU64` newtypes typify emits for a shared
/// `SchemaVersion` definition (the definition module uses `SchemaVersion`, every
/// inlined copy is named `SharedN`).
fn version_newtype_names(rust: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = rust[search..].find(TRANSPARENT_ATTR) {
        let at = search + rel + TRANSPARENT_ATTR.len();
        let name_len = newtype_name_len(&rust[at..]);
        let name = &rust[at..at + name_len];
        if !name.is_empty() && rust[at + name_len..].starts_with(VERSION_NEWTYPE_TAIL) {
            names.push(name.to_string());
        }
        search = at + name_len.max(1);
    }
    names
}

const DIGEST_ALGORITHM_ENUM: &str = "SourceAnchorSpanDigestAlgorithm";
const DIGEST_ALGORITHM_DERIVE: &str = ":: serde :: Deserialize , ";
const DIGEST_ALGORITHM_DESERIALIZE: &str = r#" impl < 'de > :: serde :: Deserialize < 'de > for SourceAnchorSpanDigestAlgorithm { fn deserialize < D > (deserializer : D) -> :: std :: result :: Result < Self , D :: Error > where D : :: serde :: Deserializer < 'de > , { let value = < :: std :: string :: String as :: serde :: Deserialize > :: deserialize (deserializer) ? ; if value == "sha256" { :: std :: result :: Result :: Ok (Self :: Sha256) } else { :: std :: result :: Result :: Err (:: serde :: de :: Error :: custom ("algorithm must be the string \"sha256\"")) } } }"#;

/// The digest algorithm is a string enum on the wire. Serde's derived unit
/// enum also accepts the externally tagged object form (`{"sha256":null}`),
/// so the generated enum gets a string-only decoder; the public enum and its
/// `"sha256"` spelling stay unchanged.
fn rewrite_string_only_digest_algorithm(rust: &str) -> Result<String, String> {
    let rule = "string-only digest algorithm";
    let marker = format!("pub enum {DIGEST_ALGORITHM_ENUM}");
    match rust.matches(&marker).count() {
        0 => return Ok(rust.to_string()),
        1 => {}
        count => return Err(format!("{rule}: found {count} {DIGEST_ALGORITHM_ENUM} enums")),
    }
    let enum_at = rust
        .find(&marker)
        .ok_or_else(|| format!("{rule}: no {DIGEST_ALGORITHM_ENUM}"))?;
    let derive_at = rust[..enum_at]
        .rfind("# [derive (")
        .ok_or_else(|| format!("{rule}: no derive attribute for {DIGEST_ALGORITHM_ENUM}"))?;
    let derive_end = rust[derive_at..]
        .find(")]")
        .map(|rel| derive_at + rel + 2)
        .ok_or_else(|| format!("{rule}: unterminated derive for {DIGEST_ALGORITHM_ENUM}"))?;
    let derive = &rust[derive_at..derive_end];
    let deserialize_at = derive
        .find(DIGEST_ALGORITHM_DERIVE)
        .ok_or_else(|| format!("{rule}: {DIGEST_ALGORITHM_ENUM} does not derive Deserialize"))?;
    let mut without_deserialize = String::with_capacity(derive.len());
    without_deserialize.push_str(&derive[..deserialize_at]);
    without_deserialize.push_str(&derive[deserialize_at + DIGEST_ALGORITHM_DERIVE.len()..]);

    let mut out = rust.to_string();
    out.replace_range(derive_at..derive_end, &without_deserialize);
    let enum_at = out
        .find(&marker)
        .ok_or_else(|| format!("{rule}: {DIGEST_ALGORITHM_ENUM} disappeared"))?;
    let open = out[enum_at..]
        .find('{')
        .map(|rel| enum_at + rel)
        .ok_or_else(|| format!("{rule}: no body for {DIGEST_ALGORITHM_ENUM}"))?;
    let close = matching_brace(&out, open)
        .ok_or_else(|| format!("{rule}: unbalanced {DIGEST_ALGORITHM_ENUM}"))?;
    out.insert_str(close + 1, DIGEST_ALGORITHM_DESERIALIZE);
    Ok(out)
}

/// Field names in `rust` whose declared type is exactly `name`.
fn scoped_field_uses(rust: &str, name: &str) -> BTreeSet<String> {
    let mut uses = BTreeSet::new();
    for (_, start, end) in wire_field_scopes(rust) {
        for chunk in field_chunks(&rust[start..end]) {
            if let Some((field, _, type_text)) = chunk_field(chunk) {
                if type_text == name {
                    uses.insert(field.to_string());
                }
            }
        }
    }
    uses
}

/// Gate one shared version newtype: serde decode converts through
/// `TryFrom<u64>` and `FromStr` through the bounded parser, so both entry
/// points refuse `2^53` while the public inner type stays `NonZeroU64`.
fn gate_version_newtype(rust: &str, name: &str) -> Result<String, String> {
    let rule = "schema-version ceiling";
    let transparent = format!("{TRANSPARENT_ATTR}{name}{VERSION_NEWTYPE_TAIL}");
    if !rust.contains(&transparent) {
        return Err(format!("{rule}: no NonZeroU64 newtype {name}"));
    }
    let gated = format!("{VERSION_NEWTYPE_ATTR_GATED}{name}{VERSION_NEWTYPE_TAIL}");
    let mut out = rust.replacen(&transparent, &gated, 1);

    let impl_head = format!("impl :: std :: str :: FromStr for {name} {{");
    let at = out
        .find(&impl_head)
        .ok_or_else(|| format!("{rule}: no FromStr impl for {name}"))?;
    let brace = out[at..]
        .find('{')
        .map(|rel| at + rel)
        .ok_or_else(|| format!("{rule}: no FromStr body for {name}"))?;
    let close = matching_brace(&out, brace)
        .ok_or_else(|| format!("{rule}: unbalanced FromStr impl for {name}"))?;
    let body_at = out[brace..close]
        .find(CHRONO_PARSE_BODY)
        .map(|rel| brace + rel)
        .ok_or_else(|| format!("{rule}: unexpected FromStr body for {name}"))?;
    out.replace_range(
        body_at..body_at + CHRONO_PARSE_BODY.len(),
        SCHEMA_VERSION_PARSE_BODY,
    );
    out.push_str(&format!(
        " impl :: std :: convert :: TryFrom < u64 > for {name} {{ type Error = :: std :: num :: ParseIntError ; fn try_from (value : u64) -> :: std :: result :: Result < Self , Self :: Error > {{ if value > crate :: integers :: SCHEMA_VERSION_MAX {{ return :: std :: result :: Result :: Err (crate :: integers :: out_of_domain ()) ; }} let inner = :: std :: num :: NonZeroU64 :: new (value) . ok_or_else (crate :: integers :: out_of_domain) ? ; :: std :: result :: Result :: Ok (Self (inner)) }} }}"
    ));
    Ok(out)
}

/// Gate every shared version newtype. A newtype that also carries a
/// non-`schema_version` wire field cannot be bounded by one ceiling, so
/// generation fails rather than leaving the version side relaxed.
fn gate_version_newtypes(rust: &str) -> Result<String, String> {
    let names = version_newtype_names(rust);
    let mut out = rust.to_string();
    let mut gated = 0usize;
    for name in names {
        let uses = scoped_field_uses(&out, &name);
        if uses.is_empty() {
            if name == "SchemaVersion" {
                out = gate_version_newtype(&out, &name)?;
                gated += 1;
            }
            continue;
        }
        if uses.iter().any(|field| field != "schema_version") {
            if uses.contains("schema_version") {
                return Err(format!(
                    "schema-version ceiling: {name} carries schema_version and {uses:?}"
                ));
            }
            continue;
        }
        out = gate_version_newtype(&out, &name)?;
        gated += 1;
    }
    if gated > 0 {
        eprintln!("schema-version ceilings: {gated} newtype(s)");
    }
    Ok(out)
}

/// Index of the `>` matching the `<` at `open`.
fn matching_angle(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, ch) in text[open..].char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

/// Identifier ending exactly at `end`.
fn identifier_before(text: &str, end: usize) -> Option<String> {
    let bytes = text.as_bytes();
    let mut start = end;
    while start > 0 {
        let byte = bytes[start - 1];
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            start -= 1;
        } else {
            break;
        }
    }
    if start == end {
        None
    } else {
        Some(text[start..end].to_string())
    }
}

/// Name introduced by the last `keyword` (e.g. `pub struct ` or `impl `).
fn declared_name(text: &str, keyword: &str) -> Option<String> {
    let idx = text.rfind(keyword)? + keyword.len();
    let name: String = text[idx..]
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Nearest enclosing struct/enum name before a declaration position.
fn enclosing_type(prefix: &str) -> Option<String> {
    match (prefix.rfind("pub struct "), prefix.rfind("pub enum ")) {
        (Some(struct_at), Some(enum_at)) if struct_at > enum_at => {
            declared_name(prefix, "pub struct ")
        }
        (Some(_), Some(_)) => declared_name(prefix, "pub enum "),
        (Some(_), None) => declared_name(prefix, "pub struct "),
        (None, Some(_)) => declared_name(prefix, "pub enum "),
        (None, None) => None,
    }
}

/// Byte index after the string literal that starts at `start` (a quote).
fn skip_string(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// Index of the `}` matching the `{` at `open`, skipping string literals.
fn matching_brace(text: &str, open: usize) -> Option<usize> {
    matching_delim(text, open, b'{', b'}')
}

/// Index of the delimiter closing the one at `open`, skipping string literals.
fn matching_delim(text: &str, open: usize, opening: u8, closing: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                continue;
            }
            byte if byte == opening => depth += 1,
            byte if byte == closing => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Name and body of every `pub struct Name { .. }` in the generated module.
fn struct_bodies(rust: &str) -> Vec<(&str, &str)> {
    let bytes = rust.as_bytes();
    let mut bodies = Vec::new();
    let mut search_from = 0usize;
    while let Some(rel) = rust[search_from..].find("pub struct ") {
        let keyword = search_from + rel + "pub struct ".len();
        let mut i = keyword;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let name = &rust[keyword..i];
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if !name.is_empty() && i < bytes.len() && bytes[i] == b'{' {
            if let Some(close) = matching_brace(rust, i) {
                bodies.push((name, &rust[i + 1..close]));
                search_from = close + 1;
                continue;
            }
        }
        search_from = keyword;
    }
    bodies
}

/// Top-level field declaration chunks of one struct body: split on commas at
/// nesting depth zero, skipping string literals.
fn field_chunks(body: &str) -> Vec<&str> {
    let bytes = body.as_bytes();
    let mut chunks = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                continue;
            }
            b'<' | b'(' | b'[' | b'{' => depth += 1,
            b'>' | b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                chunks.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    chunks.push(&body[start..]);
    chunks
}

/// Offset of the depth-zero `pub` introducing a struct field, if any. Builder
/// struct fields are private, so only real wire fields match.
fn field_pub_offset(chunk: &str) -> Option<usize> {
    let bytes = chunk.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                continue;
            }
            b'<' | b'(' | b'[' | b'{' => depth += 1,
            b'>' | b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'p' if depth == 0
                && chunk[i..].starts_with("pub ")
                && (i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b']') =>
            {
                return Some(i);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn field_name_and_type(chunk: &str, pub_at: usize) -> Option<(&str, &str)> {
    let after = &chunk[pub_at + "pub ".len()..];
    let name_len = after
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .count();
    if name_len == 0 {
        return None;
    }
    let name = &after[..name_len];
    let rest = after[name_len..].strip_prefix(" : ")?;
    Some((name, rest))
}

/// Index of the first non-whitespace byte at or after `from`.
fn skip_ws(bytes: &[u8], from: usize) -> usize {
    let mut i = from;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Argument-list range of the first `serde(...)` attribute at or after `from`.
/// String literals are skipped so doc text cannot be read as an attribute.
fn find_serde_args(text: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_string(bytes, i);
            continue;
        }
        if text[i..].starts_with("serde") {
            let open = skip_ws(bytes, i + "serde".len());
            if bytes.get(open) == Some(&b'(') {
                if let Some(close) = matching_delim(text, open, b'(', b')') {
                    return Some((open, close));
                }
            }
            i += "serde".len();
            continue;
        }
        i += 1;
    }
    None
}

/// True when a `serde(...)` argument list carries the `default` argument,
/// whatever its position among the other arguments.
fn serde_args_have_default(args: &str) -> bool {
    let bytes = args.as_bytes();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = skip_string(bytes, i);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                if is_default_arg(&args[start..i]) {
                    return true;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    is_default_arg(&args[start..])
}

/// True for the `default` serde argument, including its `= "path"` form.
fn is_default_arg(arg: &str) -> bool {
    let Some(rest) = arg.trim().strip_prefix("default") else {
        return false;
    };
    let rest = rest.trim_start();
    rest.is_empty() || rest.starts_with('=')
}

/// True for a generated optional-collection attribute carrying `serde(default)`,
/// independent of argument order.
fn attrs_have_serde_default(prefix: &str) -> bool {
    let mut from = 0usize;
    while let Some((open, close)) = find_serde_args(prefix, from) {
        if serde_args_have_default(&prefix[open + 1..close]) {
            return true;
        }
        from = close + 1;
    }
    false
}

fn is_vec_type(type_text: &str) -> bool {
    type_text
        .trim_start()
        .starts_with(":: std :: vec :: Vec <")
}

/// A field selected for a presence rewrite: owning struct, field name and
/// emitted type text.
type WireField = (String, String, String);

fn is_map_type(type_text: &str) -> bool {
    let trimmed = type_text.trim_start();
    trimmed.starts_with(JSON_MAP_TYPE) || trimmed.starts_with(HASH_MAP_TYPE)
}

/// Wire fields of the generated module whose type satisfies `is_target`:
/// the optional ones (`serde(default)`) still awaiting presence
/// normalization, and the required ones that must keep their type. Only
/// `pub` struct fields are seen — enum-variant fields have no `pub` and are
/// covered by the map rule's leftover-attribute check instead.
fn struct_typed_fields(
    rust: &str,
    is_target: fn(&str) -> bool,
) -> (Vec<WireField>, Vec<WireField>) {
    let mut optional = Vec::new();
    let mut required = Vec::new();
    for (owner, body) in struct_bodies(rust) {
        for chunk in field_chunks(body) {
            let Some(pub_at) = field_pub_offset(chunk) else {
                continue;
            };
            let Some((name, type_text)) = field_name_and_type(chunk, pub_at) else {
                continue;
            };
            if !is_target(type_text) {
                continue;
            }
            let entry = (
                owner.to_string(),
                name.to_string(),
                type_text.to_string(),
            );
            if attrs_have_serde_default(&chunk[..pub_at]) {
                optional.push(entry);
            } else {
                required.push(entry);
            }
        }
    }
    (optional, required)
}

fn struct_array_fields(rust: &str) -> (Vec<WireField>, Vec<WireField>) {
    struct_typed_fields(rust, is_vec_type)
}

fn struct_map_fields(rust: &str) -> (Vec<WireField>, Vec<WireField>) {
    struct_typed_fields(rust, is_map_type)
}

/// `Content.cognition` across every inlined clone: typify names the owning
/// struct `Content` in some modules and `SharedNN` in others, so the shared
/// owner/field rule keys on the field name plus its `CognitionRecord` element
/// type instead of a per-module list. Both `content_override` and
/// `fragments[].content` clones match.
fn is_content_cognition(_owner: &str, name: &str, type_text: &str) -> bool {
    name == "cognition" && type_text.contains("CognitionRecord")
}

fn selects_all_fields(_owner: &str, _name: &str, _type_text: &str) -> bool {
    true
}

fn normalize_presence_sensitive_arrays(rust: &str) -> Result<String, String> {
    normalize_arrays_matching(
        rust,
        selects_all_fields,
        "presence-sensitive array",
        true,
    )
}

/// Content.cognition presence rule: only the `cognition` field of an inlined
/// Content clone becomes `Option<Vec<_>>`; every unrelated optional array keeps
/// the generated `Vec` shape.
fn normalize_content_cognition_arrays(rust: &str) -> Result<String, String> {
    normalize_arrays_matching(
        rust,
        is_content_cognition,
        "Content.cognition presence",
        false,
    )
}

/// Scope optional-array refinements: the derived copies appear as `Scope`,
/// `CheckRequestScope` and `AssembleRequestScope`. Omitted is a wildcard while
/// an explicitly present `[]` matches nothing, so presence must survive typed
/// decode on every copy — otherwise the served path widens `[]` to absent.
fn is_scope_refinement_array(owner: &str, name: &str, _type_text: &str) -> bool {
    owner.ends_with("Scope")
        && matches!(name, "entry_ids" | "entry_types" | "timeline_event_ids")
}

/// Scope refinement presence rule (see [`is_scope_refinement_array`]).
fn normalize_scope_arrays(rust: &str) -> Result<String, String> {
    normalize_arrays_matching(
        rust,
        is_scope_refinement_array,
        "Scope refinement presence",
        false,
    )
}

/// Schemas whose emitted output must carry the three Pack advertisement
/// arrays: the standalone manifest and the hello-inlined copy.
const MODULE_PACKS_ARRAY_SCHEMAS: &[&str] = &[
    "data/host-capability-manifest.schema.json",
    "connect/connect-hello.schema.json",
];

/// The Pack advertisement arrays, required independently by the presence rule.
const MODULE_PACKS_ARRAY_FIELDS: [&str; 3] = ["participant", "dyadic", "shared"];

/// Emitted owner of the Pack advertisement member in both listed schemas.
const MODULE_PACKS_OWNER: &str = "HostCapabilityManifestModulePacks";

/// Narrative Pack advertisement presence: a wire-legal explicit `[]` is the
/// host's opt-out (`module_packs.<pack>: []`), so the typed decoder must keep
/// it distinct from an absent Pack key — otherwise the hello signer's and
/// verifier's JCS bytes disagree. Applies to the standalone manifest and the
/// hello-inlined copy of the same struct.
fn is_module_packs_array(owner: &str, name: &str, _type_text: &str) -> bool {
    owner == MODULE_PACKS_OWNER && MODULE_PACKS_ARRAY_FIELDS.contains(&name)
}

/// Narrative Pack advertisement presence rule (see [`is_module_packs_array`]).
///
/// Fail-closed: the emitted manifest of every listed schema must carry all
/// three Pack arrays as `serde(default)` optional `Vec`s on the exact owner
/// before the rewrite runs. A dropped or renamed field, a field emitted
/// without `serde(default)`, a renamed owner, or a separate suffix-matching
/// struct supplying a field all fail generation instead of silently skipping
/// or splitting the rewrite. The rewrite itself keeps
/// [`normalize_arrays_matching`]'s builder/setter coverage checks.
fn normalize_module_packs_arrays(rust: &str) -> Result<String, String> {
    let (optional, _required) = struct_array_fields(rust);
    // Fields of the exact owner only: a suffix-matching sibling must not
    // complete the member.
    let owner_fields: BTreeSet<&str> = optional
        .iter()
        .filter(|(owner, _name, _type_text)| owner == MODULE_PACKS_OWNER)
        .map(|(_owner, name, _type_text)| name.as_str())
        .collect();
    for field in MODULE_PACKS_ARRAY_FIELDS {
        if !owner_fields.contains(field) {
            return Err(format!(
                "module_packs presence: expected optional array field {field} on {MODULE_PACKS_OWNER}"
            ));
        }
    }
    normalize_arrays_with_decoder(
        rust,
        is_module_packs_array,
        "module_packs presence",
        true,
        INTEGER_ARRAY_DECODER,
        false,
    )
}

/// L1 outline presence: an entry with no sections carries `outline: []`, which
/// must survive typed round-trip instead of collapsing into absence. Keyed on
/// the field and its handle element type so it applies wherever an outline is
/// generated (`data/knowledge-view`, `data/assemble-packet` and its inlined
/// `ops/assemble-response` copy) without touching unrelated optional arrays.
fn is_view_outline_array(_owner: &str, name: &str, type_text: &str) -> bool {
    name == "outline" && type_text.contains("HydrationHandle")
}

/// View outline presence rule (see [`is_view_outline_array`]).
fn normalize_view_outline_arrays(rust: &str) -> Result<String, String> {
    normalize_arrays_matching(
        rust,
        is_view_outline_array,
        "view outline presence",
        false,
    )
}

/// Rewrite every `serde(default)` `Vec` wire field selected by `matches` to
/// `Option<Vec<_>>`, together with its builder field and setter. `require_any`
/// fails generation when a module-wide rule selects nothing.
fn normalize_arrays_matching(
    rust: &str,
    matches: fn(&str, &str, &str) -> bool,
    rule: &str,
    require_any: bool,
) -> Result<String, String> {
    normalize_arrays_with_decoder(rust, matches, rule, require_any, PRESENCE_ARRAY_DECODER, true)
}

/// [`normalize_arrays_matching`] with the decoder named in every rewritten
/// attribute. `emit_helper` controls the per-module presence helper, which a
/// rule pointing at a shared crate decoder does not consume.
fn normalize_arrays_with_decoder(
    rust: &str,
    matches: fn(&str, &str, &str) -> bool,
    rule: &str,
    require_any: bool,
    decoder: &str,
    emit_helper: bool,
) -> Result<String, String> {
    // Intended arrays, read from the generator's own emitted shapes: every
    // selected `serde(default)` `Vec` wire field. Required arrays must stay
    // `Vec`, so they are counted separately and re-checked at the end.
    let (intended_all, required_before) = struct_array_fields(rust);
    let intended_optional: Vec<WireField> = intended_all
        .into_iter()
        .filter(|(owner, name, type_text)| matches(owner, name, type_text))
        .collect();
    let required_before: Vec<WireField> = required_before
        .into_iter()
        .filter(|(owner, name, type_text)| matches(owner, name, type_text))
        .collect();
    let mut keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut out = String::with_capacity(rust.len() + rust.len() / 8);
    let mut rest = rust;

    // Struct and enum-variant fields: `Vec<T>` -> `Option<Vec<T>>`.
    while let Some(idx) = rest.find(EMPTY_VEC_ATTR) {
        let (head, tail) = rest.split_at(idx);
        out.push_str(head);
        let after = &tail[EMPTY_VEC_ATTR.len()..];
        let Some(vec_pos) = after.find(STRUCT_VEC_FIELD) else {
            out.push_str(&tail[..EMPTY_VEC_ATTR.len()]);
            rest = after;
            continue;
        };
        let name = &after[..vec_pos];
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        {
            out.push_str(&tail[..EMPTY_VEC_ATTR.len()]);
            rest = after;
            continue;
        }
        let open = vec_pos + STRUCT_VEC_FIELD.len() - 1;
        let close = matching_angle(after, open).ok_or_else(|| {
            format!("{rule}: unbalanced type for field {name}")
        })?;
        let owner = enclosing_type(&out).ok_or_else(|| {
            format!("{rule}: no enclosing type for field {name}")
        })?;
        if !matches(&owner, name, &after[open + 1..close]) {
            out.push_str(&tail[..EMPTY_VEC_ATTR.len()]);
            rest = after;
            continue;
        }
        keys.insert((owner, name.to_string()));
        out.push_str(&format!(
            "# [serde (default , deserialize_with = \"{decoder}\" , skip_serializing_if = \"::std::option::Option::is_none\")] pub "
        ));
        out.push_str(name);
        out.push_str(" : :: std :: option :: Option < :: std :: vec :: Vec <");
        out.push_str(&after[open + 1..close]);
        out.push_str(" > >");
        rest = &after[close + 1..];
    }
    out.push_str(rest);

    let intended: BTreeSet<(String, String)> = intended_optional
        .into_iter()
        .map(|(owner, name, _type_text)| (owner, name))
        .collect();
    if keys != intended {
        let missed: Vec<String> = intended
            .difference(&keys)
            .map(|(owner, field)| format!("{owner}::{field}"))
            .collect();
        let unexpected: Vec<String> = keys
            .difference(&intended)
            .map(|(owner, field)| format!("{owner}::{field}"))
            .collect();
        return Err(format!(
            "{rule} normalization coverage mismatch: missed {missed:?}, unexpected {unexpected:?}"
        ));
    }
    if keys.is_empty() {
        if require_any {
            return Err(format!("{rule} normalization matched no fields"));
        }
        return Ok(rust.to_string());
    }

    // Builder struct fields for the same type/field pairs.
    let mut with_builders = String::with_capacity(out.len() + out.len() / 16);
    let mut rest = out.as_str();
    let mut builder_keys: BTreeSet<(String, String)> = BTreeSet::new();
    while let Some(idx) = rest.find(BUILDER_VEC_FIELD) {
        let (head, tail) = rest.split_at(idx);
        with_builders.push_str(head);
        let name = identifier_before(&with_builders, with_builders.len());
        let owner = declared_name(&with_builders, "pub struct ");
        let selected = match (&name, &owner) {
            (Some(field), Some(owner)) => keys.contains(&(owner.clone(), field.clone())),
            _ => false,
        };
        if !selected {
            with_builders.push_str(BUILDER_VEC_FIELD);
            rest = &tail[BUILDER_VEC_FIELD.len()..];
            continue;
        }
        let (Some(field), Some(owner)) = (name, owner) else {
            unreachable!("selected builder field carries a name and owner");
        };
        builder_keys.insert((owner, field.clone()));
        let open = BUILDER_VEC_FIELD.len() - 1;
        let close = matching_angle(tail, open).ok_or_else(|| {
            format!("{rule}: unbalanced builder type for {field}")
        })?;
        let tail_after_vec = close + 1;
        if !tail[tail_after_vec..].starts_with(BUILDER_STRING_TAIL) {
            return Err(format!("{rule}: unexpected builder type tail for {field}"));
        }
        with_builders.push_str(
            " : :: std :: result :: Result < :: std :: option :: Option < :: std :: vec :: Vec <",
        );
        with_builders.push_str(&tail[open + 1..close]);
        with_builders.push_str(" > > , :: std :: string :: String , >");
        rest = &tail[tail_after_vec + BUILDER_STRING_TAIL.len()..];
    }
    with_builders.push_str(rest);

    // Setters: keep the `TryInto<Vec<T>>` argument and wrap it in `Some`.
    let mut with_setters = String::with_capacity(with_builders.len() + 64 * keys.len());
    let mut rest = with_builders.as_str();
    let mut setter_keys: BTreeSet<(String, String)> = BTreeSet::new();
    while let Some(idx) = rest.find(SETTER_VEC_BOUND) {
        let (head, tail) = rest.split_at(idx);
        with_setters.push_str(head);
        let name = identifier_before(&with_setters, with_setters.len());
        let owner = declared_name(&with_setters, "impl ");
        let selected = match (&name, &owner) {
            (Some(name), Some(owner)) => keys.contains(&(owner.clone(), name.clone())),
            _ => false,
        };
        if !selected {
            with_setters.push_str(SETTER_VEC_BOUND);
            rest = &tail[SETTER_VEC_BOUND.len()..];
            continue;
        }
        let (Some(field), Some(owner)) = (name, owner) else {
            unreachable!("selected setter carries a name and owner");
        };
        setter_keys.insert((owner, field));
        let open = SETTER_VEC_BOUND.len() - 1;
        let close = matching_angle(tail, open)
            .ok_or_else(|| format!("{rule}: unbalanced setter bound"))?;
        let body = &tail[close + 1..];
        let Some(value_at) = body.find(SETTER_VALUE) else {
            return Err(format!("{rule}: setter without try_into body"));
        };
        let insert_at = close + 1 + value_at + SETTER_VALUE.len();
        with_setters.push_str(&tail[..insert_at]);
        with_setters.push_str(SETTER_SOME);
        rest = &tail[insert_at..];
    }
    with_setters.push_str(rest);
    // Two presence rules may select fields in the same module; the shared
    // decode helper is emitted once.
    if emit_helper && !with_setters.contains("fn deserialize_presence_sensitive_array") {
        with_setters.push_str(PRESENCE_ARRAY_HELPER);
    }

    // Fail loudly on partial builder/setter drift: every converted wire field
    // must have exactly one builder field and one setter rewrite.
    for (kind, covered) in [("builder", &builder_keys), ("setter", &setter_keys)] {
        if covered != &keys {
            let missed: Vec<String> = keys
                .difference(covered)
                .map(|(owner, field)| format!("{owner}::{field}"))
                .collect();
            return Err(format!(
                "{rule} {kind} coverage mismatch: missed {missed:?}"
            ));
        }
    }

    // Prove the rewrite is complete and that required arrays stayed `Vec`.
    let (leftover_all, required_after_all) = struct_array_fields(&with_setters);
    let leftover_optional: Vec<&WireField> = leftover_all
        .iter()
        .filter(|(owner, name, type_text)| matches(owner, name, type_text))
        .collect();
    if !leftover_optional.is_empty() {
        let missed: Vec<String> = leftover_optional
            .iter()
            .map(|(owner, field, _type_text)| format!("{owner}::{field}"))
            .collect();
        return Err(format!(
            "{rule} normalization left optional Vec fields unconverted: {missed:?}"
        ));
    }
    let required_after = required_after_all
        .iter()
        .filter(|(owner, name, type_text)| matches(owner, name, type_text))
        .count();
    if required_after != required_before.len() {
        return Err(format!(
            "{rule} normalization changed required array count {} -> {}",
            required_before.len(),
            required_after
        ));
    }

    eprintln!(
        "{rule}s: {} field(s), {} builder field(s), {} setter(s), {} required array(s)",
        keys.len(),
        builder_keys.len(),
        setter_keys.len(),
        required_after
    );
    Ok(with_setters)
}

/// Earliest empty-map attribute (`serde_json::Map` or `HashMap`) in `text`.
fn next_empty_map_attr(text: &str) -> Option<(usize, usize)> {
    let json = text.find(EMPTY_JSON_MAP_ATTR);
    let hash = text.find(EMPTY_HASH_MAP_ATTR);
    match (json, hash) {
        (Some(j), Some(h)) if j <= h => Some((j, EMPTY_JSON_MAP_ATTR.len())),
        (Some(_), Some(h)) => Some((h, EMPTY_HASH_MAP_ATTR.len())),
        (Some(j), None) => Some((j, EMPTY_JSON_MAP_ATTR.len())),
        (None, Some(h)) => Some((h, EMPTY_HASH_MAP_ATTR.len())),
        (None, None) => None,
    }
}

/// Presence-sensitive map rewrite for [`PRESENCE_SENSITIVE_MAP_SCHEMAS`]:
/// every `serde(default)` map wire field becomes `Option<M>` so a present `{}`
/// stays distinct from absence, while required maps keep their plain type.
/// Unlike the array rule this also covers enum-variant fields (`modules`,
/// `metadata` on `RevisionSnapshotSnapshot`), which carry no `pub` and no
/// builder; only `pub` struct fields get builder/setter rewrites, tracked in
/// `pub_keys`. Intended coverage for `pub` fields is verified against
/// `struct_map_fields`, and any leftover `Map::is_empty` attribute fails.
fn normalize_presence_sensitive_maps(rust: &str) -> Result<String, String> {
    let rule = "presence-sensitive map";
    let (intended_all, required_before) = struct_map_fields(rust);
    let intended: BTreeSet<(String, String)> = intended_all
        .into_iter()
        .map(|(owner, name, _type_text)| (owner, name))
        .collect();
    let mut keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut pub_keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut variant_keys = 0usize;
    let mut out = String::with_capacity(rust.len() + rust.len() / 8);
    let mut rest = rust;

    // Struct and enum-variant fields: `M` -> `Option<M>`; variant fields carry
    // no `pub`, so the prefix is optional here (unlike the array rule).
    while let Some((idx, attr_len)) = next_empty_map_attr(rest) {
        let (head, tail) = rest.split_at(idx);
        out.push_str(head);
        let field = &tail[attr_len..];
        let (had_pub, field) = match field.strip_prefix("pub ") {
            Some(without_pub) => (true, without_pub),
            None => (false, field),
        };
        let name_len: usize = field
            .chars()
            .take_while(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || *ch == '_')
            .map(char::len_utf8)
            .sum();
        if name_len == 0 {
            return Err(format!("{rule}: attribute not followed by a field name"));
        }
        let name = &field[..name_len];
        let Some(type_part) = field[name_len..].strip_prefix(" : ") else {
            return Err(format!("{rule}: field {name} not followed by ` : `"));
        };
        let type_start = if type_part.starts_with(JSON_MAP_TYPE) {
            JSON_MAP_TYPE.len()
        } else if type_part.starts_with(HASH_MAP_TYPE) {
            HASH_MAP_TYPE.len()
        } else {
            return Err(format!("{rule}: field {name} is not a map type"));
        };
        let open = type_start - 1;
        let close = matching_angle(type_part, open)
            .ok_or_else(|| format!("{rule}: unbalanced type for field {name}"))?;
        let owner = enclosing_type(&out)
            .ok_or_else(|| format!("{rule}: no enclosing type for field {name}"))?;
        keys.insert((owner.clone(), name.to_string()));
        if had_pub {
            pub_keys.insert((owner, name.to_string()));
        } else {
            // Enum-variant fields have no `pub` and no builder; their
            // coverage is the leftover `Map::is_empty` check below.
            variant_keys += 1;
        }
        out.push_str("# [serde (default , deserialize_with = \"deserialize_presence_sensitive_map\" , skip_serializing_if = \"::std::option::Option::is_none\")] ");
        if had_pub {
            out.push_str("pub ");
        }
        out.push_str(name);
        out.push_str(" : :: std :: option :: Option < ");
        out.push_str(&type_part[..=close]);
        out.push_str(" >");
        rest = &type_part[close + 1..];
    }
    out.push_str(rest);

    // `pub` struct fields must match the independent field scan exactly;
    // variant fields are covered by the leftover check below.
    if pub_keys != intended {
        let missed: Vec<String> = intended
            .difference(&pub_keys)
            .map(|(owner, field)| format!("{owner}::{field}"))
            .collect();
        let unexpected: Vec<String> = pub_keys
            .difference(&intended)
            .map(|(owner, field)| format!("{owner}::{field}"))
            .collect();
        return Err(format!(
            "{rule} normalization coverage mismatch: missed {missed:?}, unexpected {unexpected:?}"
        ));
    }
    if keys.is_empty() {
        return Err(format!("{rule} normalization matched no fields"));
    }

    // Builder struct fields for `pub` wire fields:
    // `Result<M, String>` -> `Result<Option<M>, String>`.
    let mut with_builders = String::with_capacity(out.len() + out.len() / 16);
    let mut rest = out.as_str();
    let mut builder_keys: BTreeSet<(String, String)> = BTreeSet::new();
    while let Some(idx) = rest.find(BUILDER_RESULT_FIELD) {
        let (head, tail) = rest.split_at(idx);
        with_builders.push_str(head);
        let inner = &tail[BUILDER_RESULT_FIELD.len()..];
        if !is_map_type(inner) {
            with_builders.push_str(BUILDER_RESULT_FIELD);
            rest = inner;
            continue;
        }
        let name = identifier_before(&with_builders, with_builders.len());
        let owner = declared_name(&with_builders, "pub struct ");
        let selected = match (&name, &owner) {
            (Some(field), Some(owner)) => pub_keys.contains(&(owner.clone(), field.clone())),
            _ => false,
        };
        if !selected {
            with_builders.push_str(BUILDER_RESULT_FIELD);
            rest = inner;
            continue;
        }
        let (Some(field), Some(owner)) = (name, owner) else {
            unreachable!("selected builder field carries a name and owner");
        };
        builder_keys.insert((owner, field.clone()));
        let open = inner
            .find('<')
            .ok_or_else(|| format!("{rule}: builder map type for {field}"))?;
        let close = matching_angle(inner, open).ok_or_else(|| {
            format!("{rule}: unbalanced builder type for {field}")
        })?;
        if !inner[close + 1..].starts_with(BUILDER_STRING_TAIL) {
            return Err(format!("{rule}: unexpected builder type tail for {field}"));
        }
        with_builders.push_str(
            " : :: std :: result :: Result < :: std :: option :: Option < ",
        );
        with_builders.push_str(&inner[..=close]);
        with_builders.push_str(" > , :: std :: string :: String , >");
        rest = &inner[close + 1 + BUILDER_STRING_TAIL.len()..];
    }
    with_builders.push_str(rest);

    // Setters for `pub` fields: keep the `TryInto<M>` argument, wrap `Some`.
    let mut with_setters = String::with_capacity(with_builders.len() + 64 * pub_keys.len());
    let mut rest = with_builders.as_str();
    let mut setter_keys: BTreeSet<(String, String)> = BTreeSet::new();
    while let Some(idx) = rest.find(SETTER_BOUND_PREFIX) {
        let (head, tail) = rest.split_at(idx);
        with_setters.push_str(head);
        let bound = &tail[SETTER_BOUND_PREFIX.len()..];
        if !is_map_type(bound) {
            with_setters.push_str(SETTER_BOUND_PREFIX);
            rest = bound;
            continue;
        }
        let name = identifier_before(&with_setters, with_setters.len());
        let owner = declared_name(&with_setters, "impl ");
        let selected = match (&name, &owner) {
            (Some(name), Some(owner)) => pub_keys.contains(&(owner.clone(), name.clone())),
            _ => false,
        };
        if !selected {
            with_setters.push_str(SETTER_BOUND_PREFIX);
            rest = bound;
            continue;
        }
        let (Some(field), Some(owner)) = (name, owner) else {
            unreachable!("selected setter carries a name and owner");
        };
        setter_keys.insert((owner, field));
        let open = bound
            .find('<')
            .ok_or_else(|| format!("{rule}: unbalanced setter bound"))?;
        let close = matching_angle(bound, open)
            .ok_or_else(|| format!("{rule}: unbalanced setter bound"))?;
        let body = &bound[close + 1..];
        let Some(value_at) = body.find(SETTER_VALUE) else {
            return Err(format!("{rule}: setter without try_into body"));
        };
        let insert_at = SETTER_BOUND_PREFIX.len() + close + 1 + value_at + SETTER_VALUE.len();
        with_setters.push_str(&tail[..insert_at]);
        with_setters.push_str(SETTER_SOME);
        rest = &tail[insert_at..];
    }
    with_setters.push_str(rest);

    if !with_setters.contains("fn deserialize_presence_sensitive_map") {
        with_setters.push_str(PRESENCE_MAP_HELPER);
    }

    // Builder/setter coverage is required for `pub` fields only — enum-variant
    // fields (`modules`, `metadata`) have no builder or setter.
    for (kind, covered) in [("builder", &builder_keys), ("setter", &setter_keys)] {
        if covered != &pub_keys {
            let missed: Vec<String> = pub_keys
                .difference(covered)
                .map(|(owner, field)| format!("{owner}::{field}"))
                .collect();
            return Err(format!(
                "{rule} {kind} coverage mismatch: missed {missed:?}"
            ));
        }
    }

    // Nothing empty-skipping may remain (covers non-canonical attribute
    // spellings on variant fields), and required maps must be untouched.
    if with_setters.contains("Map::is_empty") {
        return Err(format!("{rule} normalization left a Map::is_empty attribute"));
    }
    let (leftover_optional, required_after_all) = struct_map_fields(&with_setters);
    if !leftover_optional.is_empty() {
        let missed: Vec<String> = leftover_optional
            .iter()
            .map(|(owner, field, _type_text)| format!("{owner}::{field}"))
            .collect();
        return Err(format!(
            "{rule} normalization left optional map fields unconverted: {missed:?}"
        ));
    }
    if required_after_all.len() != required_before.len() {
        return Err(format!(
            "{rule} normalization changed required map count {} -> {}",
            required_before.len(),
            required_after_all.len()
        ));
    }

    eprintln!(
        "{rule}s: {} field(s), {} variant field(s), {} builder field(s), {} setter(s), {} required map(s)",
        pub_keys.len(),
        variant_keys,
        builder_keys.len(),
        setter_keys.len(),
        required_after_all.len()
    );
    Ok(with_setters)
}

/// First stored-timestamp wire field in `text`: byte offset and field name.
fn stored_timestamp_field(text: &str) -> Option<(usize, &'static str)> {
    STORED_TIMESTAMP_FIELDS
        .iter()
        .filter_map(|name| {
            let needle = format!("{name} : ");
            text.match_indices(&needle)
                .find(|(at, _)| {
                    let at = *at;
                    at == 0
                        || !(text.as_bytes()[at - 1].is_ascii_alphanumeric()
                            || text.as_bytes()[at - 1] == b'_')
                })
                .map(|(at, _)| (at, *name))
        })
        .min()
}

/// Stored-timestamp rewrite for [`STORED_TIMESTAMP_SCHEMAS`]: every
/// `created_at` / `updated_at` field of `RevisionSnapshotSnapshot` becomes
/// `Option<StoredTimestamp>` so a replay keeps its stored wire spelling.
/// Fields owned by any other type fail generation; the newtype impl is
/// appended once.
fn normalize_stored_timestamps(rust: &str) -> Result<String, String> {
    let rule = "stored timestamp";
    if rust.contains("struct StoredTimestamp") {
        return Err(format!("{rule}: StoredTimestamp already present"));
    }
    let mut out = String::with_capacity(rust.len() + STORED_TIMESTAMP_IMPL.len());
    let mut rest = rust;
    let mut fields = 0usize;
    while let Some((idx, name)) = stored_timestamp_field(rest) {
        out.push_str(&rest[..idx]);
        let field = &rest[idx + name.len()..];
        if !field.starts_with(STORED_TIMESTAMP_OPTION) {
            return Err(format!("{rule}: field {name} is not an optional timestamp"));
        }
        let open = STORED_TIMESTAMP_OPTION.len() - 1;
        let close = matching_angle(field, open)
            .ok_or_else(|| format!("{rule}: unbalanced type for field {name}"))?;
        let owner = enclosing_type(&out)
            .ok_or_else(|| format!("{rule}: no enclosing type for field {name}"))?;
        if owner != STORED_TIMESTAMP_OWNER {
            return Err(format!(
                "{rule}: field {owner}::{name} is outside {STORED_TIMESTAMP_OWNER}"
            ));
        }
        out.push_str(name);
        out.push_str(STORED_TIMESTAMP_TYPE);
        rest = &field[close + 1..];
        fields += 1;
    }
    out.push_str(rest);
    if fields == 0 {
        return Err(format!("{rule} normalization matched no fields"));
    }
    out.push_str(STORED_TIMESTAMP_IMPL);
    eprintln!("{rule}s: {fields} field(s)");
    Ok(out)
}

const PRESENCE_OPTION_HELPER: &str = r#"
/// Presence-sensitive decode for an optional wire value: an absent member stays
/// `None`, while an explicit `null` is invalid because the schema admits the
/// member only with its declared type.
fn deserialize_presence_sensitive<'de, D, T>(
    deserializer: D,
) -> ::std::result::Result<::std::option::Option<T>, D::Error>
where
    D: ::serde::Deserializer<'de>,
    T: ::serde::Deserialize<'de>,
{
    ::std::result::Result::Ok(::std::option::Option::Some(T::deserialize(
        deserializer,
    )?))
}
"#;

const WIRE_TIMESTAMP_IMPL: &str = r#"
/// RFC 3339 timestamp that keeps its validated wire spelling. Decode runs the
/// strict grammar gate and encode returns the stored string, so a typed Pack
/// round-trip keeps a nonzero offset and fractional precision beyond
/// `chrono`'s nanosecond resolution (`narrative-packs.md` § Generated types
/// and lossless paths).
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Debug)]
#[serde(try_from = "::std::string::String", into = "::std::string::String")]
pub struct WireTimestamp(::std::string::String);

impl ::std::convert::TryFrom<&str> for WireTimestamp {
    type Error = ::chrono::ParseError;

    fn try_from(value: &str) -> ::std::result::Result<Self, Self::Error> {
        crate::timestamp::parse_strict(value)?;
        ::std::result::Result::Ok(Self(value.to_string()))
    }
}

impl ::std::convert::TryFrom<::std::string::String> for WireTimestamp {
    type Error = ::chrono::ParseError;

    fn try_from(value: ::std::string::String) -> ::std::result::Result<Self, Self::Error> {
        <Self as ::std::convert::TryFrom<&str>>::try_from(value.as_str())
    }
}

impl ::std::convert::From<WireTimestamp> for ::std::string::String {
    fn from(value: WireTimestamp) -> Self {
        value.0
    }
}
"#;

/// Narrative wire members (`NARRATIVE_WIRE_SCHEMAS`): `supersedes_item_key`
/// refuses an explicit `null` instead of collapsing it into absence, and the
/// two validity bounds plus the optional `closed_at` keep their validated wire
/// string through `WireTimestamp`. The newtype and decoder helper are appended once.
fn normalize_narrative_wire_members(rust: &str) -> Result<String, String> {
    let rule = "narrative wire member";
    if rust.contains("fn deserialize_presence_sensitive<")
        || rust.contains("pub struct WireTimestamp")
    {
        return Err(format!("{rule}: narrative wire helpers already present"));
    }
    let mut out = rust.to_string();
    let mut supersedes = 0usize;
    for owner in ["pub ", ""] {
        let from = format!(
            "{PLAIN_OPTION_ATTR}{owner}supersedes_item_key : :: std :: option :: Option <"
        );
        let to = format!(
            "{PRESENT_OPTION_ATTR}{owner}supersedes_item_key : :: std :: option :: Option <"
        );
        supersedes += out.matches(&from).count();
        out = out.replace(&from, &to);
    }
    if supersedes == 0 {
        return Err(format!("{rule}: no supersedes_item_key wire field"));
    }
    let mut validity = 0usize;
    for name in NARRATIVE_VALIDITY_FIELDS {
        let mut count = 0usize;
        for owner in ["pub ", ""] {
            let from = format!("{PLAIN_OPTION_ATTR}{owner}{name} : {OPTION_DATETIME_TYPE}");
            let to = format!("{PRESENT_OPTION_ATTR}{owner}{name} : {OPTION_WIRE_TYPE}");
            count += out.matches(&from).count();
            out = out.replace(&from, &to);
        }
        if count == 0 {
            return Err(format!("{rule}: no {name} wire field"));
        }
        validity += count;
    }
    let mut closed_at = 0usize;
    for owner in ["pub ", ""] {
        let from = format!(
            "{PLAIN_OPTION_ATTR}{owner}{NARRATIVE_CLOSED_AT_FIELD} : {OPTION_DATETIME_TYPE}"
        );
        let to = format!(
            "{PRESENT_OPTION_ATTR}{owner}{NARRATIVE_CLOSED_AT_FIELD} : {OPTION_WIRE_TYPE}"
        );
        closed_at += out.matches(&from).count();
        out = out.replace(&from, &to);
    }
    // The resolution enum is inlined under a generated name in Pack modules,
    // so match the field prefix rather than a specific type.
    let mut resolution = 0usize;
    for owner in ["pub ", ""] {
        let from = format!("{PLAIN_OPTION_ATTR}{owner}{NARRATIVE_RESOLUTION_FIELD} : ");
        let to = format!("{PRESENT_OPTION_ATTR}{owner}{NARRATIVE_RESOLUTION_FIELD} : ");
        resolution += out.matches(&from).count();
        out = out.replace(&from, &to);
    }
    // Builder struct fields and setter bounds share the same optional inner
    // type inside `mod builder`; nothing else in these modules is a `DateTime`
    // field by this point.
    let builder_at = out
        .find("pub mod builder")
        .ok_or_else(|| format!("{rule}: no builder module"))?;
    let tail = out[builder_at..].replace(OPTION_DATETIME_TYPE, OPTION_BUILDER_WIRE_TYPE);
    let builder = tail.matches("super :: WireTimestamp").count();
    out.truncate(builder_at);
    out.push_str(&tail);
    if out.contains(":: chrono :: DateTime <") {
        return Err(format!("{rule}: leftover DateTime<Utc> wire type"));
    }
    out.push_str(PRESENCE_OPTION_HELPER);
    out.push_str(WIRE_TIMESTAMP_IMPL);
    eprintln!(
        "{rule}s: {supersedes} supersedes field(s), {validity} validity field(s), {closed_at} closed_at field(s), {resolution} resolution field(s), {builder} builder type(s)"
    );
    Ok(out)
}

fn normalize_boxed_option_fields(rust: &str) -> Result<String, String> {
    let mut out = String::with_capacity(rust.len());
    let mut rest = rust;
    let mut swapped_fields = 0usize;

    while let Some(idx) = rest.find(BOXED_OPTION) {
        out.push_str(&rest[..idx]);
        rest = &rest[idx..];

        // Struct field declarations carry the bare default attr immediately
        // before `pub <name> :`. Upgrade that attr so None is not serialized.
        let after_attr = out
            .rfind(BARE_DEFAULT_ATTR)
            .map(|attr_idx| &out[attr_idx + BARE_DEFAULT_ATTR.len()..]);
        if let Some(between) = after_attr {
            let between = between.trim_start_matches(' ');
            if let Some(name) = between.strip_prefix("pub ").and_then(|s| s.strip_suffix(" : "))
            {
                if !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_digit(10) || c == '_') {
                    let attr_idx = out.rfind(BARE_DEFAULT_ATTR).unwrap();
                    out.replace_range(attr_idx..attr_idx + BARE_DEFAULT_ATTR.len(), SKIP_NONE);
                    swapped_fields += 1;
                }
            }
        }

        out.push_str(OPTION_BOXED);
        rest = &rest[BOXED_OPTION.len()..];
    }
    out.push_str(rest);

    if out.contains(BOXED_OPTION) {
        return Err("normalize_boxed_option_fields: leftover Box<Option<..>>".to_string());
    }
    if swapped_fields > 0 {
        eprintln!(
            "normalized {swapped_fields} boxed Option field(s) to Option<Box<..>>"
        );
    }
    Ok(out)
}

/// True when an `Option` inner type is a plain value type that restores to
/// `Box<..>`: a local name (`Shared13`) or `super :: Shared13` path segment.
/// Paths into crates (`:: std ::`, `:: chrono ::`) and primitives/maps stay
/// unboxed, and generic inners (`Vec<T>`, `BTreeMap<..>`) never reach here
/// because the caller only accepts angle-free inners.
fn is_boxable_about_inner(inner: &str) -> bool {
    if inner.contains('<') || inner.contains('"') {
        return false;
    }
    let inner = inner.trim();
    let last = inner.rsplit("::").next().unwrap_or(inner).trim();
    let first = last.chars().next().unwrap_or(' ');
    if !first.is_ascii_uppercase() {
        return false;
    }
    !inner.starts_with("::")
        && last
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && !NEVER_BOXED_ABOUT_TYPES.contains(&last)
}

/// Restore `about : Option<SharedN>` -> `about : Option<Box<SharedN>>` for the
/// schemas in [`ABOUT_BOXED_SCHEMAS`], covering the wire field, the builder
/// field and the setter bound. The setter's bound does not follow a `about :`
/// token (`pub fn about < T > ... TryInto < Option < .. > >`), so the bound is
/// located through the setter's own name and rewritten when the enclosing
/// builder already boxed that field.
fn normalize_about_boxed_option_fields(rust: &str) -> Result<String, String> {
    let mut out = String::with_capacity(rust.len() + 512);
    let mut rest = rust;
    let mut keys: BTreeSet<String> = BTreeSet::new();

    // Pass 1: `about : .. Option < inner >` in field/decl positions (wire
    // struct fields and builder struct fields). Everything before `Option`
    // must be whitespace or `Result`-wrapper path tokens.
    while let Some(idx) = rest.find("about") {
        out.push_str(&rest[..idx + "about".len()]);
        rest = &rest[idx + "about".len()..];

        let mut pos = skip_ws(rest.as_bytes(), 0);
        if rest.as_bytes().get(pos) != Some(&b':') {
            continue;
        }
        pos = skip_ws(rest.as_bytes(), pos + 1);

        let window = &rest[pos..(pos + 64).min(rest.len())];
        let Some(option_at) = window.find("Option") else {
            continue;
        };
        if window[..option_at]
            .chars()
            .any(|ch| !(ch == ':' || ch == ' ' || ch == '<' || ch.is_ascii_alphabetic()))
        {
            continue;
        }
        pos = skip_ws(rest.as_bytes(), pos + option_at + "Option".len());
        if rest.as_bytes().get(pos) != Some(&b'<') {
            continue;
        }
        let close =
            matching_angle(rest, pos).ok_or("about-boxing: unbalanced Option type")?;
        let inner = &rest[pos + 1..close];
        if inner.contains("boxed :: Box")
            || inner.contains("::boxed::Box")
            || !is_boxable_about_inner(inner)
        {
            continue;
        }

        if let Some(owner) = enclosing_type(&out) {
            keys.insert(owner);
        }
        out.push_str(&rest[..pos + 1]);
        out.push_str(" :: std :: boxed :: Box < ");
        out.push_str(inner.trim());
        out.push_str(" > >");
        rest = &rest[skip_ws(rest.as_bytes(), close + 1)..];
    }
    out.push_str(rest);

    if keys.is_empty() {
        return Err(
            "about-boxing: schema expected a Box restore but none was emitted".to_string(),
        );
    }

    // Pass 2: `pub fn about` setters on boxed owners. The bound sits inside
    // `TryInto < Option < inner > >` in the signature, so locate `TryInto`
    // before the setter body and wrap the inner when the setter's `impl`
    // owner was boxed in pass 1.
    let mut with_setters = String::with_capacity(out.len() + 128);
    let mut rest = out.as_str();
    let mut setters = 0usize;
    while let Some(idx) = rest.find("pub fn about") {
        with_setters.push_str(&rest[..idx + "pub fn about".len()]);
        rest = &rest[idx + "pub fn about".len()..];

        let body_at = rest.find('{').unwrap_or(rest.len());
        let signature = &rest[..body_at];
        let Some(try_into_at) = signature.find("TryInto") else {
            continue;
        };
        let mut pos = skip_ws(rest.as_bytes(), try_into_at + "TryInto".len());
        if rest.as_bytes().get(pos) != Some(&b'<') {
            continue;
        }
        pos = skip_ws(rest.as_bytes(), pos + 1);
        let window = &rest[pos..(pos + 64).min(rest.len())];
        let Some(option_at) = window.find("Option") else {
            continue;
        };
        if window[..option_at]
            .chars()
            .any(|ch| !(ch == ':' || ch == ' ' || ch.is_ascii_alphabetic()))
        {
            continue;
        }
        pos = skip_ws(rest.as_bytes(), pos + option_at + "Option".len());
        if rest.as_bytes().get(pos) != Some(&b'<') {
            continue;
        }
        let close =
            matching_angle(rest, pos).ok_or("about-boxing: unbalanced setter bound")?;
        let inner = &rest[pos + 1..close];
        if inner.contains("boxed :: Box")
            || inner.contains("::boxed::Box")
            || !is_boxable_about_inner(inner)
        {
            continue;
        }
        match declared_name(&with_setters, "impl ") {
            Some(owner) if keys.contains(&owner) => {}
            _ => continue,
        }

        with_setters.push_str(&rest[..pos + 1]);
        with_setters.push_str(" :: std :: boxed :: Box < ");
        with_setters.push_str(inner.trim());
        with_setters.push_str(" > >");
        rest = &rest[skip_ws(rest.as_bytes(), close + 1)..];
        setters += 1;
    }
    with_setters.push_str(rest);

    eprintln!(
        "restored {} about decl position(s) + {setters} setter bound(s) to Option<Box<..>>",
        keys.len()
    );
    Ok(with_setters)
}

/// Re-emit the `TryFrom<&str>` and `TryFrom<String>` impls typify 0.4.x
/// stopped producing for non-`String` newtypes (`DateTime`, `NonZeroU64`
/// inners such as `Timestamp`, `SchemaVersion` and the shared `SharedN`
/// copies). Detection mirrors the previous typify output: a `FromStr`
/// newtype with a `(pub Inner)` tuple inner and no `TryFrom` impls gets
/// both impls appended; `String` newtypes kept theirs and are skipped.
fn restore_newtype_try_from(rust: &str) -> Result<String, String> {
    let mut inners: Vec<(String, String)> = Vec::new();
    let mut rest = rust;

    while let Some(rel) = rest.find("pub struct ") {
        let name_at = rel + "pub struct ".len();
        let name_len = rest[name_at..]
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
            .unwrap_or(rest.len() - name_at);
        let name = &rest[name_at..name_at + name_len];

        // Tuple newtype shape: `pub struct Name (pub Inner) ;`
        let mut pos = skip_ws(rest.as_bytes(), name_at + name_len);
        if rest.as_bytes().get(pos) == Some(&b'(') {
            pos = skip_ws(rest.as_bytes(), pos + 1);
            if rest[pos..].starts_with("pub") {
                pos = skip_ws(rest.as_bytes(), pos + 3);
                if let Some(close) = rest[pos..].find(')') {
                    let inner = rest[pos..pos + close].trim();
                    if !inner.is_empty() {
                        inners.push((name.to_string(), inner.to_string()));
                    }
                }
            }
        }
        rest = &rest[name_at + name_len..];
    }

    let mut impls = String::new();
    let mut restored = 0usize;
    for (name, inner) in inners {
        // `From<String>`/`From<&str>` activate the blanket TryFrom (U: Into<T>),
        // so a newtype carrying one already has the impl and must not be
        // re-emitted (TimelineScale, whose base output equally lacks explicit
        // TryFrom impls).
        let has_from = |source: &str| {
            rust.contains(&format!(
                "impl :: std :: convert :: From < {source} > for {name} {{"
            ))
        };
        if !rust.contains(&format!("impl :: std :: str :: FromStr for {name} {{"))
            || rust
                .contains(&format!("impl :: std :: convert :: TryFrom < & str > for {name} {{"))
            || rust.contains(&format!(
                "impl :: std :: convert :: TryFrom < String > for {name} {{"
            ))
            || rust.contains(&format!(
                "impl :: std :: convert :: TryFrom < :: std :: string :: String > for {name} {{"
            ))
            || has_from("& str")
            || has_from("String")
            || has_from(":: std :: string :: String")
        {
            continue;
        }
        impls.push_str(&format!(
            " impl :: std :: convert :: TryFrom < & str > for {name} {{ type Error = < {inner} as :: std :: str :: FromStr > :: Err ; fn try_from (value : & str) -> :: std :: result :: Result < Self , Self :: Error > {{ value . parse () }} }}"
        ));
        impls.push_str(&format!(
            " impl :: std :: convert :: TryFrom < String > for {name} {{ type Error = < {inner} as :: std :: str :: FromStr > :: Err ; fn try_from (value : String) -> :: std :: result :: Result < Self , Self :: Error > {{ value . parse () }} }}"
        ));
        restored += 1;
    }

    if restored > 0 {
        eprintln!("restored TryFrom<&str>/TryFrom<String> for {restored} newtype(s)");
        let mut out = String::with_capacity(rust.len() + impls.len());
        out.push_str(rust);
        out.push_str(&impls);
        return Ok(out);
    }
    Ok(rust.to_string())
}


struct GeneratedModule {
    rust_mod: String,
    rel_parent: PathBuf,
    export_all: bool,
    export_types: Vec<String>,
}

fn repo_root() -> PathBuf {
    if let Ok(root) = env::var("SPOKE_REPO_ROOT") {
        return PathBuf::from(root);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("repo root")
}

fn schemas_dir(root: &Path) -> PathBuf {
    if let Ok(dir) = env::var("SPOKE_SCHEMAS_DIR") {
        return PathBuf::from(dir);
    }
    root.join("schemas")
}

fn to_rust_module_name(base: &str) -> String {
    base.replace('-', "_")
}

fn source_schemas_dir(root: &Path) -> PathBuf {
    root.join("schemas")
}

/// Contract definitions published beside their schema title. The generator owns
/// this list; a `definitions` rule would publish every titled auxiliary type.
const CONTRACT_DEFINITION_EXPORTS: &[(&str, &[&str])] = &[
    (
        "data/narrative-slot-item.schema.json",
        &[
            "SlotItemProvenance",
            "OpenLoopStatus",
            "OpenLoopScopeKind",
            "OpenLoopResolution",
            "OpenLoop",
        ],
    ),
    (
        "data/narrative-dyadic-pack.schema.json",
        &["DyadicSlotItem", "DyadicOpenLoop"],
    ),
    (
        "data/knowledge-view.schema.json",
        &[
            "KnowledgeViewLayer",
            "KnowledgeViewEntryLayer",
            "HydrationHandle",
            "KnowledgeViewEntry",
        ],
    ),
    ("ops/knowledge-hydrate-response.schema.json", &["KnowledgeHydrateSpan"]),
];

fn export_mode_for_schema(schema_path: &Path, rel_key: &str) -> (bool, Vec<String>) {
    let content = fs::read_to_string(schema_path).expect("read source schema");
    let raw: Value = serde_json::from_str(&content).expect("parse source schema");

    let title = raw.get("title").and_then(Value::as_str);
    let mut exports: Vec<String> = Vec::new();

    // Mirror TS buildTypeScriptBarrelExport: a single-word title is the
    // module's root type; contract definitions are added explicitly.
    if let Some(t) = title {
        if !t.contains(' ') {
            exports.push(t.to_string());
        }
    }
    for (key, names) in CONTRACT_DEFINITION_EXPORTS {
        if *key == rel_key {
            exports.extend(names.iter().map(|name| (*name).to_string()));
        }
    }

    if exports.is_empty() {
        (true, exports)
    } else {
        (false, exports)
    }
}

fn write_mod_rs(dir: &Path, child_modules: &[String], generated: &[&GeneratedModule]) {
    let mut lines = vec![
        "//! AUTO-GENERATED FROM JSON SCHEMA - DO NOT MODIFY".to_string(),
        "//! Generated by: pnpm run codegen".to_string(),
        String::new(),
    ];

    for m in child_modules {
        lines.push(format!("pub mod {m};"));
    }
    for module in generated {
        lines.push(format!("pub mod {};", module.rust_mod));
    }
    lines.push(String::new());

    for m in child_modules {
        lines.push(format!("pub use {m}::*;"));
    }
    for module in generated {
        if module.export_all {
            lines.push(format!("pub use {}::*;", module.rust_mod));
        } else {
            for type_name in &module.export_types {
                lines.push(format!("pub use {}::{type_name};", module.rust_mod));
            }
        }
    }
    lines.push(String::new());

    fs::write(dir.join("mod.rs"), lines.join("\n")).expect("write mod.rs");
}

/// The spelling-preserving timestamp carrier the scoped rewrite points at.
const COGNITION_TIMESTAMP: &str = "crate :: timestamp :: CognitionTimestamp";

/// Lineage interval members that keep the caller's spelling.
const COGNITION_LINEAGE_MEMBERS: [&str; 2] = ["valid_from", "valid_until"];

/// Lineage record members whose explicit presence must survive typed decode:
/// an explicit `null` is not the same request as an omitted member.
const COGNITION_LINEAGE_PRESENCE_MEMBERS: [&str; 3] =
    ["supersedes_record_id", "valid_from", "valid_until"];

/// D8 spelling-preserving carriers for the cognition identity members.
///
/// typify maps three cognition members to the normalizing shared `Timestamp`:
/// the filter cutoff `effective_at.max` and the lineage `valid_from` /
/// `valid_until` bounds. The raw filter JSON is the Memory cursor binding and
/// the typed filter is the ReflectionBasis / pinned-list identity, so the
/// cutoff must keep the caller's spelling; a four-digit lineage bound crossing
/// UTC year 10000 renders a non-four-digit year once normalized, which the
/// strict grammar then rejects. The filter's `effective_at` member also must
/// not let an explicit `null` collapse into absence, or the typed selector
/// drops a malformed filter before its grammar gate sees it.
///
/// Rewrite exactly those members — struct and enum-variant fields, builder
/// fields and setters — and fail generation when the dereferenced `schema`
/// still defines one of them but no generated construct matched. The shared
/// `Timestamp` definition and every record timestamp stay untouched.
fn rewrite_cognition_timestamps(rust: &str, schema: &Value) -> Result<String, String> {
    let cutoff_defined = schema_defines_member(schema, "effective_at", Some("max"));
    let lineage_defined = schema_defines_member(schema, "valid_from", None)
        || schema_defines_member(schema, "valid_until", None);
    let rust = rewrite_cutoff_presence(rust, cutoff_defined)?;
    // An explicit `null` lineage member is not an omitted one: the record
    // grammar distinguishes them, so the typed carrier must too.
    let rust = rewrite_lineage_presence(&rust, schema)?;
    let rust = rewrite_cutoff_timestamp(&rust, cutoff_defined)?;
    rewrite_lineage_bounds(&rust, lineage_defined)
}

/// True when `schema` defines the member `name`: any object whose `properties`
/// carries it, and — given `inner` — that member is itself an object defining
/// `inner`. The generator reads the dereferenced schema tree, so a `$ref`
/// inlined from another schema counts too.
fn schema_defines_member(schema: &Value, name: &str, inner: Option<&str>) -> bool {
    let Value::Object(map) = schema else {
        return match schema {
            Value::Array(items) => items
                .iter()
                .any(|item| schema_defines_member(item, name, inner)),
            _ => false,
        };
    };
    if let Some(Value::Object(properties)) = map.get("properties") {
        if let Some(member) = properties.get(name) {
            let nested = match inner {
                None => true,
                Some(inner) => member
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_some_and(|member_properties| member_properties.contains_key(inner)),
            };
            if nested {
                return true;
            }
        }
    }
    map.values()
        .any(|value| schema_defines_member(value, name, inner))
}

/// A member whose value is present must decode as that value: an explicit
/// `null` fails decode instead of collapsing into omission.
const COGNITION_PRESENT_OPTION_ATTR: &str = "# [serde (default , deserialize_with = \"crate::presence::deserialize_present_option\" , skip_serializing_if = \"::std::option::Option::is_none\")] ";

/// The plain option attribute typify emits on every optional wire member.
const OPTION_ATTR: &str =
    "# [serde (skip_serializing_if = \"::std::option::Option::is_none\")] ";

/// Add the presence-checking decoder to every filter `effective_at` member.
/// Only the filter carries an optional `effective_at`; record fields are
/// required timestamps.
fn rewrite_cutoff_presence(rust: &str, defined: bool) -> Result<String, String> {
    const MARKER: &str = "pub effective_at : :: std :: option :: Option <";
    let mut out = String::with_capacity(rust.len() + 128);
    let mut rest = rust;
    let mut members = 0usize;
    while let Some(at) = rest.find(MARKER) {
        out.push_str(&rest[..at]);
        if !out.ends_with(OPTION_ATTR) {
            return Err(
                "cognition filter effective_at member lost its generated option attribute"
                    .to_string(),
            );
        }
        out.truncate(out.len() - OPTION_ATTR.len());
        out.push_str(COGNITION_PRESENT_OPTION_ATTR);
        out.push_str(MARKER);
        rest = &rest[at + MARKER.len()..];
        members += 1;
    }
    out.push_str(rest);
    if defined && members == 0 {
        return Err(
            "cognition cutoff is defined in the schema but no generated filter effective_at member matched"
                .to_string(),
        );
    }
    if members > 0 {
        eprintln!("cognition cutoff presence: {members} member(s)");
    }
    Ok(out)
}

/// Add the presence-checking decoder to every lineage record member field.
/// Finds each optional wire field by its type, not by its attribute, so a
/// partially rewritten module fails generation: every occurrence must already
/// carry the plain option attribute (or the presence one) and nothing else.
/// The generated builders hold `Result<Option<..>>` and never match.
fn rewrite_lineage_presence(rust: &str, schema: &Value) -> Result<String, String> {
    let mut out = String::with_capacity(rust.len() + 512);
    let mut rest = rust;
    let mut counts = [0usize; COGNITION_LINEAGE_PRESENCE_MEMBERS.len()];
    loop {
        let next = COGNITION_LINEAGE_PRESENCE_MEMBERS
            .iter()
            .enumerate()
            .filter_map(|(index, member)| {
                let marker = format!("{member} : :: std :: option :: Option <");
                rest.find(&marker).map(|at| (at, index, *member, marker))
            })
            .min_by_key(|(at, ..)| *at);
        let Some((at, index, member, marker)) = next else {
            break;
        };
        // Struct fields carry `pub `; untagged enum-variant fields do not.
        let field_at = if rest[..at].ends_with("pub ") {
            at - "pub ".len()
        } else {
            at
        };
        let head = &rest[..field_at];
        let already_present = head.ends_with(COGNITION_PRESENT_OPTION_ATTR);
        let attr = if already_present {
            COGNITION_PRESENT_OPTION_ATTR
        } else if head.ends_with(OPTION_ATTR) {
            COGNITION_PRESENT_OPTION_ATTR
        } else {
            return Err(format!(
                "lineage member {member} is an optional wire field without the generated option attribute"
            ));
        };
        let keep_from = field_at
            - if already_present {
                COGNITION_PRESENT_OPTION_ATTR.len()
            } else {
                OPTION_ATTR.len()
            };
        out.push_str(&rest[..keep_from]);
        out.push_str(attr);
        out.push_str(&rest[field_at..at + marker.len()]);
        rest = &rest[at + marker.len()..];
        counts[index] += 1;
    }
    out.push_str(rest);
    let mut members = 0usize;
    for (index, member) in COGNITION_LINEAGE_PRESENCE_MEMBERS.iter().enumerate() {
        if schema_defines_member(schema, member, None) && counts[index] == 0 {
            return Err(format!(
                "lineage member {member} is defined in the schema but no generated optional field matched"
            ));
        }
        members += counts[index];
    }
    if members > 0 {
        eprintln!("cognition lineage presence: {members} member(s)");
    }
    Ok(out)
}

fn rewrite_cutoff_timestamp(rust: &str, defined: bool) -> Result<String, String> {
    let names = effective_at_filter_names(rust);
    if names.is_empty() {
        if defined {
            return Err(
                "cognition cutoff is defined in the schema but no generated filter cutoff struct matched"
                    .to_string(),
            );
        }
        return Ok(rust.to_owned());
    }
    let mut out = rust.to_owned();
    for name in &names {
        out = rewrite_cutoff_structs(&out, name)?;
        out = rewrite_cutoff_setter_impl(&out, name)?;
        let structs = out.matches(&format!("pub struct {name} {{")).count();
        let setters = out
            .match_indices(&format!("impl {name} {{"))
            .filter(|(at, _)| {
                matching_brace(&out, at + format!("impl {name} {{").len() - 1)
                    .is_some_and(|close| out[*at..close].contains("pub fn max < T >"))
            })
            .count();
        if structs != 2 || setters != 1 {
            return Err(format!(
                "{name}: expected 2 struct(s) and 1 setter, got {structs} and {setters}"
            ));
        }
    }
    eprintln!("cutoff timestamp: {} construct(s)", names.len());
    Ok(out)
}

/// Every generated struct behind a filter `effective_at` member: the member's
/// `Option<X>` carrier. typify names the shared construct
/// `CognitionFilterEffectiveAt` and dedups inlined copies as
/// `SharedN...EffectiveAt` or a plain `SharedN`, so the emitted member shape —
/// never its name — identifies the construct to rewrite.
fn effective_at_filter_names(rust: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (_, body) in struct_bodies(rust) {
        for chunk in field_chunks(body) {
            let Some(pub_at) = field_pub_offset(chunk) else {
                continue;
            };
            let Some(("effective_at", type_text)) = field_name_and_type(chunk, pub_at) else {
                continue;
            };
            let Some(inner) = option_inner(type_text.trim()) else {
                continue;
            };
            if !names.iter().any(|known| known == inner) {
                names.push(inner.to_owned());
            }
        }
    }
    names
}

/// Inner type of a compact `:: std :: option :: Option < T >` text.
fn option_inner(type_text: &str) -> Option<&str> {
    let inner = type_text
        .strip_prefix(":: std :: option :: Option < ")?
        .strip_suffix(" >")?;
    Some(inner.trim())
}

/// Rewrite the `max` member of every `pub struct <name> { .. }` body. Both the
/// main struct and the generated builder struct carry that name.
fn rewrite_cutoff_structs(rust: &str, name: &str) -> Result<String, String> {
    const NEW_TYPE: &str = "crate :: timestamp :: CognitionTimestamp";
    let head = format!("pub struct {name} {{");
    let mut out = String::with_capacity(rust.len() + 512);
    let mut rest = rust;
    while let Some(rel) = rest.find(&head) {
        let open = rel + head.len() - 1;
        out.push_str(&rest[..=open]);
        let close = matching_brace(rest, open)
            .ok_or_else(|| format!("unbalanced body for {name} at byte {rel}"))?;
        out.push_str(&rewrite_cutoff_field(&rest[open + 1..close], NEW_TYPE)?);
        out.push('}');
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Rewrite the `impl <name> { pub fn max<T> ... TryInto<TYPE> .. }` setter so
/// callers still supply the type the field holds.
fn rewrite_cutoff_setter_impl(rust: &str, name: &str) -> Result<String, String> {
    const NEW_TYPE: &str = "crate :: timestamp :: CognitionTimestamp";
    let head = format!("impl {name} {{");
    let mut out = String::with_capacity(rust.len() + 256);
    let mut rest = rust;
    while let Some(rel) = rest.find(&head) {
        let open = rel + head.len() - 1;
        out.push_str(&rest[..=open]);
        let close = matching_brace(rest, open)
            .ok_or_else(|| format!("unbalanced impl for {name} at byte {rel}"))?;
        let body = &rest[open + 1..close];
        if body.contains("pub fn max < T >") {
            out.push_str(&rewrite_cutoff_setter(body, NEW_TYPE)?);
        } else {
            out.push_str(body);
        }
        out.push('}');
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Rewrite the single `max` member body (main struct or builder struct). The
/// strict decoder lives on `CognitionTimestamp`, so a generated
/// `deserialize_with` on the field is removed; a builder field keeps its
/// `Result<.., String>` wrapper and only the inner type changes.
fn rewrite_cutoff_field(body: &str, new_type: &str) -> Result<String, String> {
    let strict = "# [serde (deserialize_with = \"crate::timestamp::deserialize_strict\")] ";
    let body = body.replace(strict, "");
    let field = " max : ";
    let at = body
        .find(field)
        .ok_or_else(|| "cutoff struct has no max member".to_string())?;
    let type_start = at + field.len();
    let result_prefix = ":: std :: result :: Result < ";
    if body[type_start..].starts_with(result_prefix) {
        // Builder field: `Result<INNER, String>` — replace only INNER so the
        // generated fallible conversion shape stays intact.
        let inner_open = type_start + result_prefix.len() - 2;
        let inner_end = matching_angle(&body, inner_open)
            .ok_or_else(|| "cutoff max builder Result is unterminated".to_string())?;
        let comma = body[inner_open + 1..inner_end]
            .find(" ,")
            .map(|offset| inner_open + 1 + offset)
            .ok_or_else(|| "cutoff max builder Result has no error parameter".to_string())?;
        let mut out = String::with_capacity(body.len() + new_type.len());
        out.push_str(&body[..inner_open + 1]);
        out.push_str(new_type);
        out.push_str(&body[comma..]);
        return Ok(out);
    }
    let type_end = body[type_start..]
        .find(" ,")
        .map(|end| type_start + end)
        .ok_or_else(|| "cutoff max member has no type terminator".to_string())?;
    let mut out = String::with_capacity(body.len() + new_type.len());
    out.push_str(&body[..type_start]);
    out.push_str(new_type);
    out.push_str(&body[type_end..]);
    Ok(out)
}

/// Rewrite the builder `max` setter bound inside an impl body.
fn rewrite_cutoff_setter(body: &str, new_type: &str) -> Result<String, String> {
    let marker = "pub fn max < T >";
    let at = body
        .find(marker)
        .ok_or_else(|| "cutoff builder has no max setter".to_string())?;
    let bound = "TryInto < ";
    let bound_at = body[at..]
        .find(bound)
        .map(|offset| at + offset)
        .ok_or_else(|| "cutoff max setter has no TryInto bound".to_string())?;
    let type_start = bound_at + bound.len();
    let type_end = body[type_start..]
        .find(" > , T :: Error")
        .map(|end| type_start + end)
        .ok_or_else(|| "cutoff max setter has no bound terminator".to_string())?;
    let mut out = String::with_capacity(body.len() + new_type.len());
    out.push_str(&body[..type_start]);
    out.push_str(new_type);
    out.push_str(&body[type_end..]);
    Ok(out)
}

/// Rewrite the lineage interval members of every cognition record carrier:
/// `valid_from` / `valid_until` become `Option<CognitionTimestamp>` in the
/// main struct, the enum-variant fields, the builder field and the builder
/// setter. Only the generated optional-timestamp shapes are touched; a
/// record constructor (`valid_from : Ok (value . valid_from)`) is left alone.
fn rewrite_lineage_bounds(rust: &str, defined: bool) -> Result<String, String> {
    let mut out = rust.to_owned();
    let mut fields = 0usize;
    let mut setters = 0usize;
    for member in COGNITION_LINEAGE_MEMBERS {
        let marker = format!(" {member} : ");
        let mut from = 0usize;
        while let Some(rel) = out[from..].find(&marker) {
            let type_start = from + rel + marker.len();
            let Some(type_end) = type_text_end(&out, type_start) else {
                return Err(format!("lineage member {member} has an unterminated type"));
            };
            let type_text = out[type_start..type_end].to_owned();
            if !optional_shared_timestamp(&type_text) {
                from = type_end;
                continue;
            }
            let replaced = replace_shared_timestamp(&type_text).ok_or_else(|| {
                format!("lineage member {member} carries no shared timestamp: {type_text}")
            })?;
            out.replace_range(type_start..type_end, &replaced);
            from = type_start + replaced.len();
            fields += 1;
        }
        let setter = format!("pub fn {member} < T >");
        let mut from = 0usize;
        while let Some(rel) = out[from..].find(&setter) {
            let at = from + rel;
            let Some(bound_at) = out[at..].find("TryInto < ").map(|offset| at + offset) else {
                return Err(format!("lineage setter {member} has no TryInto bound"));
            };
            let open = bound_at + "TryInto ".len();
            let close = matching_angle(&out, open)
                .ok_or_else(|| format!("lineage setter {member} has an unterminated bound"))?;
            let type_text = out[open + 1..close].to_owned();
            if !optional_shared_timestamp(type_text.trim()) {
                return Err(format!(
                    "lineage setter {member} bound is not the generated optional timestamp: {type_text}"
                ));
            }
            let replaced = replace_shared_timestamp(&type_text).ok_or_else(|| {
                format!("lineage setter {member} carries no shared timestamp")
            })?;
            out.replace_range(open + 1..close, &replaced);
            from = open + 1 + replaced.len();
            setters += 1;
        }
    }
    for member in COGNITION_LINEAGE_MEMBERS {
        let marker = format!(" {member} : ");
        let mut from = 0usize;
        while let Some(rel) = out[from..].find(&marker) {
            let type_start = from + rel + marker.len();
            let Some(type_end) = type_text_end(&out, type_start) else {
                return Err(format!("lineage member {member} has an unterminated type"));
            };
            if optional_shared_timestamp(&out[type_start..type_end]) {
                return Err(format!(
                    "lineage member {member} kept the normalizing timestamp carrier"
                ));
            }
            from = type_end;
        }
    }
    if defined && fields == 0 {
        return Err(
            "lineage bounds are defined in the schema but no generated member matched".to_string(),
        );
    }
    if fields > 0 {
        eprintln!("lineage timestamps: {fields} field(s), {setters} setter(s)");
    }
    Ok(out)
}

/// End of a compact generated type text starting at `start`: the first comma
/// outside `<..>`, `(..)`, `[..]` and `{..}`.
fn type_text_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'<' | b'(' | b'[' | b'{' => depth += 1,
            b'>' | b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// True when `type_text` is a generated optional lineage timestamp: the wire
/// field's `Option<SharedN>`, the builder field's
/// `Result<Option<super::SharedN>, String>`, or the setter bound's
/// `Option<super::SharedN>`.
fn optional_shared_timestamp(type_text: &str) -> bool {
    let type_text = type_text.trim();
    if let Some(inner) = option_inner(type_text) {
        return is_shared_timestamp(inner);
    }
    type_text
        .strip_prefix(":: std :: result :: Result < ")
        .and_then(|rest| rest.strip_suffix(" , :: std :: string :: String , >"))
        .and_then(option_inner)
        .is_some_and(is_shared_timestamp)
}

/// True for typify's shared `Timestamp` newtype reference (`SharedN`) or its
/// `super`-qualified builder form.
fn is_shared_timestamp(type_text: &str) -> bool {
    let name = type_text.strip_prefix("super :: ").unwrap_or(type_text);
    name.strip_prefix("Shared").is_some_and(|digits| {
        !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
    })
}

/// Replace the shared `Timestamp` reference inside one member type text with
/// the spelling-preserving carrier, dropping a `super ::` qualifier.
fn replace_shared_timestamp(type_text: &str) -> Option<String> {
    let at = type_text.find("Shared")?;
    let digit_start = at + "Shared".len();
    let digit_len = type_text[digit_start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .count();
    if digit_len == 0 {
        return None;
    }
    let start = if type_text[..at].ends_with("super :: ") {
        at - "super :: ".len()
    } else {
        at
    };
    let mut out = String::with_capacity(type_text.len() + COGNITION_TIMESTAMP.len());
    out.push_str(&type_text[..start]);
    out.push_str(COGNITION_TIMESTAMP);
    out.push_str(&type_text[digit_start + digit_len..]);
    Some(out)
}

// typify 0.10.2 emits `const` fields as single-value enums and registers them
// by title. An open field with the same title then inherits that restricted
// type. Keep const validation in JSON Schema and restore the pre-0.10.2 Rust
// shapes used by the published wire types. Const discriminators inside union
// branches retain their singleton enum so typify keeps tagged variants.
fn normalize_const_keywords(value: &mut Value, direct_branch: bool) {
    match value {
        Value::Object(object) => {
            if let Some(constant) = object.get("const").cloned() {
                object.remove("const");
                if direct_branch {
                    object.insert("enum".to_string(), Value::Array(vec![constant]));
                }
            }
            for (keyword, child) in object {
                if matches!(keyword.as_str(), "allOf") {
                    if let Value::Array(parts) = child {
                        for part in parts {
                            normalize_const_keywords(part, direct_branch);
                        }
                    }
                } else if matches!(keyword.as_str(), "oneOf" | "anyOf") {
                    if let Value::Array(branches) = child {
                        for branch in branches {
                            normalize_const_keywords(branch, true);
                        }
                    }
                } else if matches!(keyword.as_str(), "properties" | "patternProperties") {
                    if let Value::Object(properties) = child {
                        for property in properties.values_mut() {
                            normalize_const_property(property, direct_branch);
                        }
                    }
                } else {
                    normalize_const_keywords(child, false);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                normalize_const_keywords(child, false);
            }
        }
        _ => {}
    }
}

fn normalize_const_property(value: &mut Value, direct_branch: bool) {
    if let Value::Object(object) = value {
        if let Some(constant) = object.remove("const") {
            if direct_branch {
                object.insert("enum".to_string(), Value::Array(vec![constant]));
            }
            return;
        }
    }
    normalize_const_keywords(value, false);
}

fn generate_schema_rust(
    schema_path: &Path,
    schemas_dir: &Path,
    out_path: &Path,
    rel_key: &str,
    presence_sensitive: bool,
    presence_sensitive_map: bool,
    about_boxed: bool,
    stored_timestamps: bool,
    narrative_wire_members: bool,
    module_packs_arrays: bool,
) -> Result<(), String> {
    let content = fs::read_to_string(schema_path)
        .map_err(|err| format!("failed to read {}: {err}", schema_path.display()))?;
    let mut schema_json: Value = serde_json::from_str(&content)
        .map_err(|err| format!("invalid JSON Schema in {}: {err}", schema_path.display()))?;
    normalize_const_keywords(&mut schema_json, false);
    let schema: RootSchema = serde_json::from_value(schema_json.clone()).map_err(|err| {
        format!(
            "invalid JSON Schema in {}: {err}",
            schema_path.display()
        )
    })?;
    // The scoped timestamp rewrite fails closed on schema/construct drift, so it
    // reads the same dereferenced tree the types were compiled from.
    let mut settings = TypeSpaceSettings::default();
    settings.map_typespace_settings(|s| s.with_struct_builder(true));
    for (schema_key, type_name, replace_type) in CANONICAL_TYPE_REPLACEMENTS {
        if *schema_key == rel_key {
            settings.with_replacement(*type_name, *replace_type, std::iter::empty::<TypeSpaceImpl>());
        }
    }

    let mut type_space = TypeSpace::new(&settings);

    let previous_dir = env::current_dir().ok();
    if let Some(parent) = schema_path.parent() {
        let _ = env::set_current_dir(parent);
    }

    let add_result = type_space.add_root_schema(schema);
    if let Some(prev) = previous_dir {
        let _ = env::set_current_dir(prev);
    }

    add_result.map_err(|err| {
        format!(
            "typify failed for {}: {err}",
            schema_path.display()
        )
    })?;

    let rust = type_space
        .to_stream()
        .map_err(|err| format!("typify to_stream failed for {}: {err}", schema_path.display()))?
        .to_string();
    if rust.trim().is_empty() {
        return Err(format!(
            "typify produced empty output for {}",
            schema_path.display()
        ));
    }
    let rust = normalize_boxed_option_fields(&rust).map_err(|err| {
        format!(
            "boxed-option normalization failed for {}: {err}",
            schema_path.display()
        )
    })?;
    // typify 0.4.x stopped emitting TryFrom<&str>/TryFrom<String> for
    // non-String newtypes and unboxed several `about` fields that shipped
    // boxed; restore the released API shape before the other rewrites.
    let rust = restore_newtype_try_from(&rust).map_err(|err| {
        format!(
            "newtype TryFrom restore failed for {}: {err}",
            schema_path.display()
        )
    })?;
    let rust = rewrite_strict_timestamps(&rust).map_err(|err| {
        format!(
            "strict-timestamp rewrite failed for {}: {err}",
            schema_path.display()
        )
    })?;
    let rust = if about_boxed {
        normalize_about_boxed_option_fields(&rust).map_err(|err| {
            format!(
                "about-boxing normalization failed for {}: {err}",
                schema_path.display()
            )
        })?
    } else {
        rust
    };
    let rust = if presence_sensitive {
        normalize_presence_sensitive_arrays(&rust).map_err(|err| {
            format!(
                "presence-sensitive array normalization failed for {}: {err}",
                schema_path.display()
            )
        })?
    } else {
        rust
    };
    let rust = if presence_sensitive_map {
        normalize_presence_sensitive_maps(&rust).map_err(|err| {
            format!(
                "presence-sensitive map normalization failed for {}: {err}",
                schema_path.display()
            )
        })?
    } else {
        rust
    };
    let rust = if stored_timestamps {
        normalize_stored_timestamps(&rust).map_err(|err| {
            format!(
                "stored-timestamp normalization failed for {}: {err}",
                schema_path.display()
            )
        })?
    } else {
        rust
    };
    let rust = if narrative_wire_members {
        normalize_narrative_wire_members(&rust).map_err(|err| {
            format!(
                "narrative wire member normalization failed for {}: {err}",
                schema_path.display()
            )
        })?
    } else {
        rust
    };
    // Stored timestamps are already `StoredTimestamp` newtypes by this point, so
    // the direct-field scan only sees the fields that keep `DateTime<Utc>`.
    let schema_name = schema_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let rust = enforce_bounded_wire_fields(&rust, schema_name).map_err(|err| {
        format!(
            "bounded wire field rewrite failed for {}: {err}",
            schema_path.display()
        )
    })?;
    let rust = gate_version_newtypes(&rust).map_err(|err| {
        format!(
            "schema-version rewrite failed for {}: {err}",
            schema_path.display()
        )
    })?;
    // Every inlined Content clone keeps absent/`[]`/non-empty distinct,
    // whatever module it was inlined into.
    let rust = normalize_content_cognition_arrays(&rust).map_err(|err| {
        format!(
            "Content.cognition presence normalization failed for {}: {err}",
            schema_path.display()
        )
    })?;

    // Every inlined Scope copy keeps optional-array presence distinct, whatever
    // module it was generated into.
    let rust = normalize_scope_arrays(&rust).map_err(|err| {
        format!(
            "Scope refinement presence normalization failed for {}: {err}",
            schema_path.display()
        )
    })?;

    // The Pack advertisement arrays keep an explicit `[]` opt-out on the typed
    // path, so a TypeScript-signed hello with an empty Pack array verifies at a
    // Rust peer.
    let rust = if module_packs_arrays {
        normalize_module_packs_arrays(&rust).map_err(|err| {
            format!(
                "module_packs presence normalization failed for {}: {err}",
                schema_path.display()
            )
        })?
    } else {
        rust
    };

    // Every generated L1 outline keeps an explicitly present `[]` distinct from
    // absence, including the packet copy inlined into the assemble response.
    let rust = normalize_view_outline_arrays(&rust).map_err(|err| {
        format!(
            "view outline presence normalization failed for {}: {err}",
            schema_path.display()
        )
    })?;

    let rust = rewrite_string_only_digest_algorithm(&rust).map_err(|err| {
        format!(
            "string-only digest algorithm rewrite failed for {}: {err}",
            schema_path.display()
        )
    })?;

    // D8: the cutoff and lineage bounds keep the caller's spelling through
    // typed decode/encode because the raw filter JSON is part of the Memory
    // cursor binding and the typed ReflectionBasis / projection identity, and
    // a four-digit lineage bound may cross UTC year 10000. Rewrite only those
    // members and their generated builders; the shared Timestamp definition and
    // every record timestamp stay untouched. A narrative wire module already
    // carries its own presence decoder and spelling-preserving carrier for the
    // same members, so this rule stays off them.
    let rust = if narrative_wire_members {
        rust
    } else {
        rewrite_cognition_timestamps(&rust, &schema_json).map_err(|err| {
            format!(
                "cognition timestamp rewrite failed for {}: {err}",
                schema_path.display()
            )
        })?
    };

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create output directory {}: {err}",
                parent.display()
            )
        })?;
    }

    let header = format!(
        "//! AUTO-GENERATED FROM JSON SCHEMA - DO NOT MODIFY\n//! Source: {}\n//! Generated by: pnpm run codegen\n\n",
        schema_path
            .strip_prefix(schemas_dir)
            .unwrap_or(schema_path)
            .display()
    );
    fs::write(out_path, format!("{header}{rust}")).map_err(|err| {
        format!(
            "failed to write {}: {err}",
            out_path.display()
        )
    })?;
    Ok(())
}

fn main() {
    let root = repo_root();
    let schemas_dir = schemas_dir(&root);
    let source_schemas_dir = source_schemas_dir(&root);
    let out_root = root.join("crates/spoke-schemas/src/generated");

    fs::remove_dir_all(&out_root).ok();
    fs::create_dir_all(&out_root).expect("mkdir out");

    let pattern = schemas_dir.join("**/*.schema.json");
    let mut schema_paths: Vec<PathBuf> = glob(pattern.to_str().unwrap())
        .expect("glob pattern")
        .filter_map(Result::ok)
        .collect();
    schema_paths.sort();

    let mut generated_files: BTreeSet<PathBuf> = BTreeSet::new();
    let mut generated_modules: Vec<GeneratedModule> = Vec::new();
    let mut failures: Vec<String> = Vec::new();

    for schema_path in &schema_paths {
        let rel = schema_path.strip_prefix(&schemas_dir).expect("under schemas");
        let rel_parent = rel.parent().unwrap_or(Path::new("")).to_path_buf();
        let base = schema_path
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("stem")
            .strip_suffix(".schema")
            .unwrap_or("schema");
        let rust_mod = to_rust_module_name(base);
        let out_path = out_root.join(&rel_parent).join(format!("{rust_mod}.rs"));

        let source_schema = source_schemas_dir.join(rel);
        let rel_key = rel.to_string_lossy().replace('\\', "/");
        let (export_all, export_types) = export_mode_for_schema(&source_schema, &rel_key);
        let presence_sensitive = PRESENCE_SENSITIVE_SCHEMAS.contains(&rel_key.as_str());
        let presence_sensitive_map =
            PRESENCE_SENSITIVE_MAP_SCHEMAS.contains(&rel_key.as_str());
        let about_boxed = ABOUT_BOXED_SCHEMAS.contains(&rel_key.as_str());
        let stored_timestamps = STORED_TIMESTAMP_SCHEMAS.contains(&rel_key.as_str());
        let narrative_wire_members = NARRATIVE_WIRE_SCHEMAS.contains(&rel_key.as_str());
        let module_packs_arrays = MODULE_PACKS_ARRAY_SCHEMAS.contains(&rel_key.as_str());

        match generate_schema_rust(
            schema_path,
            &schemas_dir,
            &out_path,
            &rel_key,
            presence_sensitive,
            presence_sensitive_map,
            about_boxed,
            stored_timestamps,
            narrative_wire_members,
            module_packs_arrays,
        ) {
            Ok(()) => {
                generated_files.insert(out_path.clone());
                generated_modules.push(GeneratedModule {
                    rust_mod: rust_mod.clone(),
                    rel_parent,
                    export_all,
                    export_types,
                });
                println!(
                    "wrote {}",
                    out_path.strip_prefix(&root).unwrap().display()
                );
            }
            Err(err) => failures.push(err),
        }
    }

    if !failures.is_empty() {
        for err in &failures {
            eprintln!("error: {err}");
        }
        process::exit(1);
    }

    if generated_files.len() != EXPECTED_SCHEMA_COUNT {
        eprintln!(
            "error: expected {EXPECTED_SCHEMA_COUNT} Rust schema file(s), generated {}",
            generated_files.len()
        );
        process::exit(1);
    }

    // A typify token change would silently relax every Timestamp newtype; the
    // common module always carries one, so fail generation instead.
    let common_module = out_root.join("common/common.rs");
    let common_source = fs::read_to_string(&common_module).unwrap_or_default();
    let strict_timestamp = common_source.contains("crate :: timestamp :: parse_strict (value)");
    if !strict_timestamp {
        eprintln!(
            "error: no strict Timestamp rewrite in {}",
            common_module.display()
        );
        process::exit(1);
    }
    // Same for the shared SchemaVersion newtype: the ceiling must hold on both
    // the serde and the string-parse entry points.
    let gated_version = common_source.contains("crate :: integers :: parse_schema_version (value)")
        && common_source.contains("try_from = \"u64\" , into = \"::std::num::NonZeroU64\"");
    if !gated_version {
        eprintln!(
            "error: no bounded SchemaVersion rewrite in {}",
            common_module.display()
        );
        process::exit(1);
    }

    for sub in ["", "common", "connect", "data", "ops"] {
        let dir = if sub.is_empty() {
            out_root.clone()
        } else {
            out_root.join(sub)
        };
        if !dir.exists() {
            continue;
        }

        let mut child_modules = Vec::new();

        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    child_modules.push(entry.file_name().to_string_lossy().into_owned());
                }
            }
        }

        child_modules.sort();

        let dir_modules: Vec<&GeneratedModule> = generated_modules
            .iter()
            .filter(|m| {
                let module_dir = if m.rel_parent.as_os_str().is_empty() {
                    out_root.clone()
                } else {
                    out_root.join(&m.rel_parent)
                };
                module_dir == dir
            })
            .collect();

        write_mod_rs(&dir, &child_modules, &dir_modules);
    }

    println!("Rust: {} file(s)", generated_files.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONAL_ATTR: &str =
        "# [serde (default , skip_serializing_if = \"::std::vec::Vec::is_empty\")] pub ";
    const STRING_VEC: &str = ":: std :: vec :: Vec < :: std :: string :: String >";

    fn field(attr: &str, name: &str) -> String {
        format!("{attr}{name} : {STRING_VEC} , ")
    }

    fn builder_field(name: &str) -> String {
        format!(
            "{name} : :: std :: result :: Result < :: std :: vec :: Vec < :: std :: string :: String > , :: std :: string :: String , > , "
        )
    }

    fn setter(name: &str) -> String {
        format!(
            "pub fn {name} < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < :: std :: vec :: Vec < :: std :: string :: String > > , T :: Error : :: std :: fmt :: Display , {{ self . {name} = value . try_into () . map_err (| e | format ! (\"error for {name}: {{e}}\")) ; self }} "
        )
    }

    fn module(fields: &[(&str, &str)]) -> String {
        module_with_owner("Foo", fields)
    }

    fn module_with_owner(owner: &str, fields: &[(&str, &str)]) -> String {
        let mut wire = format!("pub struct {owner} {{ ");
        let mut builder = format!("pub mod builder {{ pub struct {owner} {{ ");
        let mut setter_source = format!("impl {owner} {{ ");
        for (attr, name) in fields {
            wire.push_str(&field(attr, name));
            builder.push_str(&builder_field(name));
            setter_source.push_str(&setter(name));
        }
        wire.push_str("pub required : ");
        wire.push_str(STRING_VEC);
        wire.push_str(" , } ");
        builder.push_str("required : :: std :: result :: Result < :: std :: vec :: Vec < :: std :: string :: String > , :: std :: string :: String , > , } ");
        setter_source.push_str("} }");
        format!("{wire}{builder}{setter_source}")
    }

    #[test]
    fn converts_every_optional_array_and_keeps_required_arrays() {
        let source = module(&[(OPTIONAL_ATTR, "first"), (OPTIONAL_ATTR, "second")]);
        let output = normalize_presence_sensitive_arrays(&source).expect("normalizes");
        assert_eq!(output.matches("deserialize_presence_sensitive_array").count(), 3);
        assert_eq!(
            output.matches("pub first : :: std :: option :: Option < :: std :: vec :: Vec <").count(),
            1
        );
        assert_eq!(
            output.matches("pub second : :: std :: option :: Option < :: std :: vec :: Vec <").count(),
            1
        );
        assert!(
            output.contains("pub required : :: std :: vec :: Vec <"),
            "required arrays stay Vec: {output}"
        );
        assert!(!output.contains("Option < :: std :: vec :: Vec < :: std :: string :: String > > , } "), "required array was wrapped");
    }

    #[test]
    fn partial_attribute_drift_fails_loudly() {
        // The second field still carries an empty-skipping optional Vec but its
        // attribute spelling changed, so the targeted rewrite misses it.
        let drifted = "# [serde (default , skip_serializing_if = \"Vec::is_empty\")] pub ";
        let source = module(&[(OPTIONAL_ATTR, "first"), (drifted, "second")]);
        let error = normalize_presence_sensitive_arrays(&source)
            .expect_err("partial drift must fail generation");
        assert!(
            error.contains("coverage mismatch") && error.contains("second"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn reordered_serde_default_is_still_an_optional_array() {
        // `default` after `skip_serializing_if` is the same serde default, so
        // the field is intended-optional: leaving it as `Vec` must not pass.
        let reordered =
            "# [serde (skip_serializing_if = \"::std::vec::Vec::is_empty\" , default)] pub ";
        let source = module(&[(OPTIONAL_ATTR, "first"), (reordered, "second")]);
        let error = normalize_presence_sensitive_arrays(&source)
            .expect_err("reordered default must not be silently left as Vec");
        assert!(
            error.contains("coverage mismatch") && error.contains("second"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn missing_builder_or_setter_fails_loudly() {
        let source = module(&[(OPTIONAL_ATTR, "first")]);
        let without_setter = source.replace(&setter("first"), "");
        let error = normalize_presence_sensitive_arrays(&without_setter)
            .expect_err("missing setter must fail generation");
        assert!(
            error.contains("setter coverage mismatch") && error.contains("first"),
            "unexpected error: {error}"
        );

        let without_builder = source.replace(&builder_field("first"), "");
        let error = normalize_presence_sensitive_arrays(&without_builder)
            .expect_err("missing builder must fail generation");
        assert!(
            error.contains("builder coverage mismatch") && error.contains("first"),
            "unexpected error: {error}"
        );
    }

    const COGNITION_VEC: &str = ":: std :: vec :: Vec < CognitionRecord >";

    /// Generated shape of one inlined `Content` clone plus an unrelated
    /// optional array, with the matching builder and setters.
    fn content_clone_module(owner: &str) -> String {
        let wire = format!(
            "pub struct {owner} {{ # [serde (default , skip_serializing_if = \"::std::vec::Vec::is_empty\")] pub cognition : {COGNITION_VEC} , # [serde (default , skip_serializing_if = \"::std::vec::Vec::is_empty\")] pub context_ids : {STRING_VEC} , }} "
        );
        let builder = format!(
            "pub mod builder {{ # [derive (Clone , Debug)] pub struct {owner} {{ cognition : :: std :: result :: Result < :: std :: vec :: Vec < super :: CognitionRecord > , :: std :: string :: String , > , context_ids : :: std :: result :: Result < :: std :: vec :: Vec < :: std :: string :: String > , :: std :: string :: String , > , }} }} "
        );
        let setters = format!(
            "impl {owner} {{ pub fn cognition < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < :: std :: vec :: Vec < super :: CognitionRecord > > , T :: Error : :: std :: fmt :: Display , {{ self . cognition = value . try_into () . map_err (| e | format ! (\"error converting supplied value for cognition: {{e}}\")) ; self }} pub fn context_ids < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < :: std :: vec :: Vec < :: std :: string :: String > > , T :: Error : :: std :: fmt :: Display , {{ self . context_ids = value . try_into () . map_err (| e | format ! (\"error converting supplied value for context_ids: {{e}}\")) ; self }} }}"
        );
        format!("{wire}{builder}{setters}")
    }

    #[test]
    fn content_cognition_becomes_presence_sensitive_and_other_arrays_do_not() {
        let source = content_clone_module("Content");
        let output = normalize_content_cognition_arrays(&source).expect("normalizes");
        assert_eq!(output.matches("deserialize_presence_sensitive_array").count(), 2);
        assert!(
            output.contains(
                "# [serde (default , deserialize_with = \"deserialize_presence_sensitive_array\" , skip_serializing_if = \"::std::option::Option::is_none\")] pub cognition : :: std :: option :: Option < :: std :: vec :: Vec < CognitionRecord"
            ),
            "cognition field must keep `[]` distinct: {output}"
        );
        assert!(
            output.contains(
                "# [serde (default , skip_serializing_if = \"::std::vec::Vec::is_empty\")] pub context_ids : :: std :: vec :: Vec < :: std :: string :: String >"
            ),
            "unrelated optional array must keep its Vec shape: {output}"
        );
        assert!(output.contains(
            "cognition : :: std :: result :: Result < :: std :: option :: Option < :: std :: vec :: Vec < super :: CognitionRecord"
        ));
        assert!(output.contains("context_ids : :: std :: result :: Result < :: std :: vec :: Vec < :: std :: string :: String > , :: std :: string :: String , >"));
        assert!(output.contains(
            "self . cognition = value . try_into () . map (:: std :: option :: Option :: Some)"
        ));
        assert!(output.contains("self . context_ids = value . try_into () . map_err"));
    }

    #[test]
    fn content_cognition_rule_covers_shared_owner_names() {
        // typify names an inlined Content clone `SharedNN` in several modules.
        let output = normalize_content_cognition_arrays(&content_clone_module("Shared56"))
            .expect("normalizes");
        assert!(output.contains(
            "pub cognition : :: std :: option :: Option < :: std :: vec :: Vec < CognitionRecord"
        ));
    }

    #[test]
    fn content_cognition_rule_leaves_modules_without_a_content_clone_unchanged() {
        let source = module(&[(OPTIONAL_ATTR, "first")]);
        assert_eq!(
            normalize_content_cognition_arrays(&source).expect("no-op"),
            source
        );
    }

    #[test]
    fn content_cognition_attribute_drift_fails_loudly() {
        let drifted = "# [serde (default , skip_serializing_if = \"Vec::is_empty\")] pub ";
        let source = content_clone_module("Content")
            .replace(OPTIONAL_ATTR, drifted);
        let error = normalize_content_cognition_arrays(&source)
            .expect_err("drifted Content.cognition must fail generation");
        assert!(
            error.contains("coverage mismatch") && error.contains("Content::cognition"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn scope_refinement_arrays_keep_presence_on_every_derived_copy() {
        for owner in ["Scope", "CheckRequestScope", "AssembleRequestScope"] {
            let source = module_with_owner(
                owner,
                &[
                    (OPTIONAL_ATTR, "entry_ids"),
                    (OPTIONAL_ATTR, "entry_types"),
                    (OPTIONAL_ATTR, "timeline_event_ids"),
                ],
            );
            let output = normalize_scope_arrays(&source).expect("normalizes");
            for name in ["entry_ids", "entry_types", "timeline_event_ids"] {
                assert!(
                    output.contains(&format!(
                        "deserialize_with = \"deserialize_presence_sensitive_array\" , skip_serializing_if = \"::std::option::Option::is_none\")] pub {name} : :: std :: option :: Option < :: std :: vec :: Vec <"
                    )),
                    "{owner}::{name} must keep `[]` distinct: {output}"
                );
            }
        }
    }

    const ABOUT_OPT: &str = ":: std :: option :: Option < Shared3 > ";
    const ABOUT_BOXED: &str =
        ":: std :: option :: Option < :: std :: boxed :: Box < Shared3 > >";

    /// Emitted shape of one `about` field set: wire field, builder field and
    /// setter bound, as typify renders them.
    fn about_module() -> String {
        format!(
            "pub struct Target {{ # [serde (skip_serializing_if = \"::std::option::Option::is_none\")] pub about : {ABOUT_OPT} , pub carrier : Shared4 , }} pub mod builder {{ pub struct Target {{ about : :: std :: result :: Result < {ABOUT_OPT} , :: std :: string :: String , > , }} impl Target {{ pub fn about < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < {ABOUT_OPT} > , T :: Error : :: std :: fmt :: Display , {{ self . about = value . try_into () . map_err (| e | format ! (\"error\")) ; self }} }} }}"
        )
    }

    #[test]
    fn about_option_fields_box_wire_builder_and_setter() {
        let output = normalize_about_boxed_option_fields(&about_module()).expect("boxes");
        assert_eq!(output.matches(ABOUT_BOXED).count(), 3, "{output}");
        assert!(
            !output.contains(&format!(" : {ABOUT_OPT} ,")),
            "wire field stayed unboxed"
        );
        assert!(
            !output.contains(&format!("TryInto < {ABOUT_OPT} >")),
            "setter bound stayed unboxed"
        );
    }

    const BOXED_ALREADY: &str =
        ":: std :: option :: Option < :: std :: boxed :: Box < Shared9 > >";

    /// Same shapes as [`about_module`] with one already-boxed self
    /// recursion (`Shared9.about`) plus the unboxed `about` to restore.
    fn about_module_with_self_recursive() -> String {
        format!(
            "pub struct Target {{ pub about : {ABOUT_OPT} , }} pub struct Shared9 {{ pub about : {BOXED_ALREADY} , }} pub mod builder {{ pub struct Shared9 {{ about : :: std :: result :: Result < {BOXED_ALREADY} , :: std :: string :: String , > , }} impl Shared9 {{ pub fn about < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < {BOXED_ALREADY} > , T :: Error : :: std :: fmt :: Display , {{ self }} }} }}"
        )
    }

    #[test]
    fn about_pass_leaves_already_boxed_self_recursion_alone() {
        let output = normalize_about_boxed_option_fields(&about_module_with_self_recursive())
            .expect("boxes the unboxed field");
        assert_eq!(output.matches("boxed :: Box").count(), 4, "{output}");
        assert!(output.contains("pub fn about < T >"));
    }

    #[test]
    fn about_pass_rejects_foreign_and_generic_inners() {
        let source = "pub struct T { pub about : :: std :: option :: Option < :: std :: vec :: Vec < Shared3 > > , }";
        let error = normalize_about_boxed_option_fields(source)
            .expect_err("no boxable inner must fail for a listed schema");
        assert!(error.contains("none was emitted"), "{error}");
    }

    const TIMESTAMP_NEWTYPE: &str =
        "pub struct Timestamp (pub :: chrono :: DateTime < :: chrono :: offset :: Utc >) ; impl :: std :: str :: FromStr for Timestamp { type Err = < :: chrono :: DateTime < :: chrono :: offset :: Utc > as :: std :: str :: FromStr > :: Err ; fn from_str (value : & str) -> :: std :: result :: Result < Self , Self :: Err > { Ok (Self (value . parse () ?)) } }";

    #[test]
    fn newtype_try_from_restores_str_and_string_impls() {
        let output = restore_newtype_try_from(TIMESTAMP_NEWTYPE).expect("restores");
        assert!(
            output.contains("impl :: std :: convert :: TryFrom < & str > for Timestamp {"),
            "{output}"
        );
        assert!(
            output.contains("impl :: std :: convert :: TryFrom < String > for Timestamp {"),
            "{output}"
        );
        assert!(
            output.contains(
                "type Error = < :: chrono :: DateTime < :: chrono :: offset :: Utc > as :: std :: str :: FromStr > :: Err"
            ),
            "{output}"
        );
    }

    #[test]
    fn newtype_try_from_skips_types_that_kept_impls() {
        let source = format!(
            "{TIMESTAMP_NEWTYPE} impl :: std :: convert :: TryFrom < & str > for Timestamp {{ }}"
        );
        assert_eq!(restore_newtype_try_from(&source).expect("no-op"), source);
    }

    #[test]
    fn newtype_try_from_ignores_named_field_structs() {
        let source = "pub struct Truth { pub value : bool , }";
        assert_eq!(restore_newtype_try_from(source).expect("no-op"), source);
    }

    #[test]
    fn scope_refinement_rule_leaves_other_owners_unchanged() {
        // `Rule.entry_types` is an open-vocabulary selector on a non-Scope
        // owner: its generated `Vec` shape must survive this rule.
        let source = module_with_owner("Rule", &[(OPTIONAL_ATTR, "entry_types")]);
        assert_eq!(normalize_scope_arrays(&source).expect("no-op"), source);
    }

    const JSON_MAP_FIELD: &str =
        ":: serde_json :: Map < :: std :: string :: String , :: serde_json :: Value >";

    const HASH_MAP_FIELD: &str = ":: std :: collections :: HashMap < Key , Value >";

    /// One optional `serde_json::Map` struct field, one `HashMap` enum-variant
    /// field, one required `HashMap`, with the builder and setters of the
    /// `pub` field.
    fn map_module() -> String {
        format!(
            "pub enum Snapshot {{ KnowledgeEntry {{ # [serde (default , skip_serializing_if = \"::std::collections::HashMap::is_empty\")] modules : {HASH_MAP_FIELD} , }} }} \
             pub struct Target {{ # [serde (default , skip_serializing_if = \"::serde_json::Map::is_empty\")] pub state : {JSON_MAP_FIELD} , pub required : {HASH_MAP_FIELD} , }} \
             pub mod builder {{ pub struct Target {{ state : :: std :: result :: Result < {JSON_MAP_FIELD} , :: std :: string :: String , > , required : :: std :: result :: Result < {HASH_MAP_FIELD} , :: std :: string :: String , > , }} }} \
             impl Target {{ pub fn state < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < {JSON_MAP_FIELD} > , T :: Error : :: std :: fmt :: Display , {{ self . state = value . try_into () . map_err (| e | format ! (\"error for state: {{e}}\")) ; self }} }}"
        )
    }

    #[test]
    fn map_fields_become_presence_sensitive_and_required_maps_stay() {
        let output = normalize_presence_sensitive_maps(&map_module()).expect("normalizes");
        assert_eq!(output.matches("deserialize_presence_sensitive_map").count(), 3);
        // `pub` struct field keeps `pub`, variant field keeps no `pub`.
        assert!(output.contains(
            "deserialize_with = \"deserialize_presence_sensitive_map\" , skip_serializing_if = \"::std::option::Option::is_none\")] pub state : :: std :: option :: Option <"
        ));
        assert!(output.contains(
            "deserialize_with = \"deserialize_presence_sensitive_map\" , skip_serializing_if = \"::std::option::Option::is_none\")] modules : :: std :: option :: Option <"
        ));
        assert!(
            output.contains(&format!("pub required : {HASH_MAP_FIELD} ,")),
            "required map stays plain: {output}"
        );
        // Builder and setter for the `pub` field wrap `Some`; the variant
        // field has neither.
        assert!(output.contains(&format!(
            "state : :: std :: result :: Result < :: std :: option :: Option <  {JSON_MAP_FIELD} > , :: std :: string :: String , >"
        )), "builder field must wrap Option: {{output}}");
        assert!(output.contains(
            "self . state = value . try_into () . map (:: std :: option :: Option :: Some)"
        ));
        assert!(!output.contains("Map::is_empty"), "leftover empty-map attr: {output}");
    }

    #[test]
    fn map_module_without_optional_maps_fails_loudly() {
        let source = "pub struct Target { pub required : :: std :: collections :: HashMap < Key , Value > , }";
        let error = normalize_presence_sensitive_maps(&source)
            .expect_err("no optional maps must fail generation");
        assert!(error.contains("matched no fields"), "unexpected error: {error}");
    }

    #[test]
    fn missing_map_builder_or_setter_fails_loudly() {
        let source = map_module();
        let setter_start = source.find("pub fn state").expect("setter present");
        let without_setter = format!("{}{}}}", &source[..setter_start], " ");
        let error = normalize_presence_sensitive_maps(&without_setter)
            .expect_err("missing setter must fail generation");
        assert!(
            error.contains("setter coverage mismatch") && error.contains("Target::state"),
            "unexpected error: {error}"
        );

        let without_builder = source.replace(&format!(
            "state : :: std :: result :: Result < {JSON_MAP_FIELD} , :: std :: string :: String , > , "
        ), "");
        let error = normalize_presence_sensitive_maps(&without_builder)
            .expect_err("missing builder must fail generation");
        assert!(
            error.contains("builder coverage mismatch") && error.contains("Target::state"),
            "unexpected error: {error}"
        );
    }

    /// One snapshot carrier with an inline `DateTime<Utc>` field and a shared
    /// `Timestamp` newtype field, both optional.
    const STORED_TIMESTAMP_MODULE: &str = "pub enum RevisionSnapshotSnapshot { KnowledgeEntry { # [serde (skip_serializing_if = \"::std::option::Option::is_none\")] created_at : :: std :: option :: Option < :: chrono :: DateTime < :: chrono :: offset :: Utc > > , updated_at : :: std :: option :: Option < Shared3 > , } }";

    #[test]
    fn snapshot_timestamps_become_stored_timestamps() {
        let output = normalize_stored_timestamps(STORED_TIMESTAMP_MODULE).expect("normalizes");
        let fields = output
            .matches(" : :: std :: option :: Option < StoredTimestamp >")
            .count();
        assert_eq!(fields, 2, "both timestamp fields rewritten: {output}");
        assert!(output.contains("pub struct StoredTimestamp"));
        assert!(
            !output.contains(":: chrono :: DateTime < :: chrono :: offset :: Utc > > ,"),
            "a date-time field was left behind: {output}"
        );
    }

    #[test]
    fn timestamp_fields_outside_the_snapshot_carrier_fail_loudly() {
        let source =
            "pub struct Revision { pub created_at : :: std :: option :: Option < Shared3 > , }";
        let error = normalize_stored_timestamps(source)
            .expect_err("non-snapshot owner must fail generation");
        assert!(
            error.contains("outside RevisionSnapshotSnapshot"),
            "unexpected error: {error}"
        );
    }

    fn datetime_newtype(name: &str) -> String {
        format!(
            "# [serde (transparent)] pub struct {name} (pub :: chrono :: DateTime < :: chrono :: offset :: Utc >) ; impl :: std :: str :: FromStr for {name} {{ type Err = < :: chrono :: DateTime < :: chrono :: offset :: Utc > as :: std :: str :: FromStr > :: Err ; fn from_str (value : & str) -> :: std :: result :: Result < Self , Self :: Err > {{ Ok (Self (value . parse () ?)) }} }}"
        )
    }

    #[test]
    fn datetime_newtypes_parse_through_the_strict_gate() {
        let source = format!(
            "{}{}# [serde (transparent)] pub struct Plain (pub :: std :: string :: String) ;",
            datetime_newtype("Timestamp"),
            datetime_newtype("Shared0"),
        );
        let output = rewrite_strict_timestamps(&source).expect("rewrites");
        assert_eq!(
            output
                .matches("try_from = \"::std::string::String\" , into = \"::std::string::String\"")
                .count(),
            2
        );
        assert_eq!(
            output.matches("crate :: timestamp :: parse_strict (value)").count(),
            2
        );
        assert_eq!(
            output
                .matches("impl :: std :: convert :: From <")
                .count() >= 2,
            true
        );
        assert!(
            output.contains("# [serde (transparent)] pub struct Plain (pub :: std :: string :: String) ;"),
            "unrelated newtype must keep its attribute: {output}"
        );
    }

    #[test]
    fn a_datetime_newtype_without_its_parser_fails_loudly() {
        let broken = datetime_newtype("Timestamp").replace(CHRONO_PARSE_BODY, "");
        let error = rewrite_strict_timestamps(&broken)
            .expect_err("missing FromStr body must fail generation");
        assert!(
            error.contains("unexpected FromStr body for Timestamp"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn datetime_newtype_path_spellings_are_all_rewritten() {
        // Mixed module: the standard `:: chrono :: DateTime` copy and a valid
        // variant without the leading `::` (and looser spacing). Both must be
        // counted and rewritten; the old exact-tail match left the variant
        // behind while the count still agreed.
        let variant = datetime_newtype("Shared0").replace(
            "(pub :: chrono :: DateTime < :: chrono :: offset :: Utc >)",
            "( pub chrono :: DateTime< :: chrono :: offset :: Utc > )",
        );
        let source = format!("{}{variant}", datetime_newtype("Timestamp"));
        assert!(
            !variant.contains("(pub :: chrono :: DateTime"),
            "variant must not carry the old matched tail"
        );
        assert_eq!(count_datetime_newtypes(&source), 2);

        let output = rewrite_strict_timestamps(&source).expect("rewrites both spellings");
        assert_eq!(
            output
                .matches("try_from = \"::std::string::String\" , into = \"::std::string::String\"")
                .count(),
            2
        );
        assert_eq!(
            output
                .matches("crate :: timestamp :: parse_strict (value)")
                .count(),
            2
        );
        assert_eq!(
            output
                .matches("impl :: std :: convert :: From <")
                .count(),
            2
        );
        assert!(
            !output.contains("# [serde (transparent)]"),
            "a DateTime newtype kept its transparent attribute: {output}"
        );
    }

    fn bounded_module() -> String {
        [
            "# [serde (deny_unknown_fields)] pub struct Relation { # [doc = \"Wire schema version (integer >= 1).\"] pub schema_version : :: std :: num :: NonZeroU64 , # [serde (skip_serializing_if = \"::std::option::Option::is_none\")] pub revision : :: std :: option :: Option < u64 > , # [serde (skip_serializing_if = \"::std::option::Option::is_none\")] pub created_at : :: std :: option :: Option < :: chrono :: DateTime < :: chrono :: offset :: Utc > > , }",
            "pub struct JudgmentRef { # [serde (skip_serializing_if = \"::std::option::Option::is_none\")] pub revision : :: std :: option :: Option < :: std :: num :: NonZeroU64 > , }",
            "pub enum Wrapped { Item { recorded_at : :: chrono :: DateTime < :: chrono :: offset :: Utc > , } }",
        ]
        .join(" ")
    }

    #[test]
    fn bounded_fields_get_strict_decoders_without_type_flips() {
        let source = bounded_module();
        let output = enforce_bounded_wire_fields(&source, "test.schema.json").expect("annotates");
        for path in [
            "crate::integers::deserialize_schema_version",
            "crate::integers::deserialize_optional_revision",
            "crate::timestamp::deserialize_optional_strict",
            "crate::integers::deserialize_optional_judgment_revision",
            "crate::timestamp::deserialize_strict",
        ] {
            assert_eq!(output.matches(path).count(), 1, "missing {path}: {output}");
        }
        for kept in [
            "pub schema_version : :: std :: num :: NonZeroU64 ,",
            "pub revision : :: std :: option :: Option < u64 > ,",
            "recorded_at : :: chrono :: DateTime < :: chrono :: offset :: Utc > ,",
        ] {
            assert!(output.contains(kept), "type changed for {kept}: {output}");
        }
    }

    #[test]
    fn an_unrecognized_bounded_type_fails_loudly() {
        let source =
            "pub struct JudgmentEvidenceRef { pub revision : :: std :: num :: NonZeroU32 , }";
        let error = enforce_bounded_wire_fields(source, "test.schema.json")
            .expect_err("unknown bounded type must fail generation");
        assert!(
            error.contains("JudgmentEvidenceRef::revision"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn module_packs_member_is_not_nullable() {
        let source = "pub struct HostCapabilityManifest { # [serde (skip_serializing_if = \"::std::option::Option::is_none\")] pub module_packs : :: std :: option :: Option < HostCapabilityManifestModulePacks > , }";
        let output = enforce_bounded_wire_fields(source, "host-capability-manifest.schema.json")
            .expect("annotates the optional object");
        assert!(
            output.contains(
                "deserialize_with = \"crate::presence::deserialize_present_option\""
            ) && output.contains(
                "pub module_packs : :: std :: option :: Option < HostCapabilityManifestModulePacks >"
            ),
            "absent module_packs must stay optional while a present null is refused: {output}"
        );
    }

    #[test]
    fn digest_algorithm_enum_decodes_only_the_string_form() {
        let source = "# [doc = \"Named digest algorithm. Only sha256 is defined.\"] # [derive (:: serde :: Deserialize , :: serde :: Serialize , Clone , Copy , Debug , Eq , Hash , Ord , PartialEq , PartialOrd)] pub enum SourceAnchorSpanDigestAlgorithm { # [serde (rename = \"sha256\")] Sha256 , } impl :: std :: fmt :: Display for SourceAnchorSpanDigestAlgorithm { fn fmt (& self , f : & mut :: std :: fmt :: Formatter < '_ >) -> :: std :: fmt :: Result { match * self { Self :: Sha256 => f . write_str (\"sha256\") , } } }";
        let output = rewrite_string_only_digest_algorithm(source).expect("rewrites");
        assert!(
            !output.contains("# [derive (:: serde :: Deserialize , :: serde :: Serialize"),
            "derived Deserialize must be replaced: {output}"
        );
        assert!(
            output.contains(
                "impl < 'de > :: serde :: Deserialize < 'de > for SourceAnchorSpanDigestAlgorithm"
            ),
            "string-only impl missing: {output}"
        );
        assert!(
            output.contains("< :: std :: string :: String as :: serde :: Deserialize >"),
            "decoder must read a string: {output}"
        );
        assert!(
            output.contains("value == \"sha256\""),
            "decoder must require the sha256 spelling: {output}"
        );
    }

    #[test]
    fn digest_algorithm_rewrite_is_a_no_op_without_the_enum() {
        let source = "pub struct Plain { pub value : :: std :: string :: String , }";
        assert_eq!(
            rewrite_string_only_digest_algorithm(source).expect("no-op"),
            source
        );
    }

    const STRING_REVISION_NEWTYPE: &str = "# [serde (transparent)] pub struct SourceAnchorSourceSnapshotRevision (:: std :: string :: String) ;";

    #[test]
    fn string_revision_newtype_is_left_untagged() {
        let source = format!(
            "{STRING_REVISION_NEWTYPE} pub struct SourceAnchorSourceSnapshot {{ pub revision : SourceAnchorSourceSnapshotRevision , }}"
        );
        let output = enforce_bounded_wire_fields(&source, "test.schema.json").expect("string revision passes");
        assert!(
            output.contains("pub revision : SourceAnchorSourceSnapshotRevision ,"),
            "string revision field changed: {output}"
        );
        assert!(
            !output.contains("deserialize_with"),
            "string revision was tagged as a numeric bound: {output}"
        );
    }

    #[test]
    fn numeric_revision_beside_string_newtype_still_gets_a_decoder() {
        let source = format!(
            "{STRING_REVISION_NEWTYPE} pub struct SourceAnchorSourceSnapshot {{ pub revision : SourceAnchorSourceSnapshotRevision , }} pub struct Relation {{ pub revision : u64 , }}"
        );
        let output = enforce_bounded_wire_fields(&source, "test.schema.json").expect("annotates numeric revision");
        assert_eq!(
            output.matches("crate::integers::deserialize_revision").count(),
            1,
            "numeric revision lost its decoder: {output}"
        );
        assert!(
            output.contains("pub revision : SourceAnchorSourceSnapshotRevision ,"),
            "string revision field changed: {output}"
        );
    }

    #[test]
    fn an_unrecognized_timestamp_type_fails_loudly() {
        let source = "pub struct X { pub opened_at : :: std :: option :: Option < :: std :: boxed :: Box < :: chrono :: DateTime < :: chrono :: offset :: Utc > > > , }";
        let error = enforce_bounded_wire_fields(source, "test.schema.json")
            .expect_err("unrecognized timestamp shape must fail generation");
        assert!(error.contains("opened_at"), "unexpected error: {error}");
    }

    #[test]
    fn fromstr_body_search_does_not_cross_into_another_impl() {
        let broken = datetime_newtype("Timestamp").replace(CHRONO_PARSE_BODY, "");
        let source = format!("{broken}{}", datetime_newtype("Shared0"));
        let error = rewrite_strict_timestamps(&source)
            .expect_err("a body from a later impl must not satisfy the missing one");
        assert!(
            error.contains("unexpected FromStr body for Timestamp"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn schema_version_newtype_gates_decode_and_parse() {
        let source = "# [serde (transparent)] pub struct SchemaVersion (pub :: std :: num :: NonZeroU64) ; impl :: std :: str :: FromStr for SchemaVersion { type Err = < :: std :: num :: NonZeroU64 as :: std :: str :: FromStr > :: Err ; fn from_str (value : & str) -> :: std :: result :: Result < Self , Self :: Err > { Ok (Self (value . parse () ?)) } }";
        let output = gate_version_newtypes(source).expect("gates");
        assert!(output.contains(
            "# [serde (try_from = \"u64\" , into = \"::std::num::NonZeroU64\")] pub struct SchemaVersion"
        ));
        assert!(output.contains("crate :: integers :: parse_schema_version (value)"));
        assert!(output.contains("TryFrom < u64 > for SchemaVersion"));
        assert!(
            !output.contains("# [serde (transparent)] pub struct SchemaVersion"),
            "the transparent attribute must be replaced: {output}"
        );
    }

    #[test]
    fn a_missing_schema_version_parse_body_fails_loudly() {
        let source = "# [serde (transparent)] pub struct SchemaVersion (pub :: std :: num :: NonZeroU64) ; impl :: std :: str :: FromStr for SchemaVersion { type Err = < :: std :: num :: NonZeroU64 as :: std :: str :: FromStr > :: Err ; fn from_str (value : & str) -> :: std :: result :: Result < Self , Self :: Err > { Ok (Self (9)) } }";
        let error = gate_version_newtypes(source).expect_err("missing body must fail generation");
        assert!(
            error.contains("unexpected FromStr body for SchemaVersion"),
            "unexpected error: {error}"
        );
    }

    fn shared_version_newtype(name: &str) -> String {
        format!("{}{}", TRANSPARENT_ATTR, format!("{name} (pub :: std :: num :: NonZeroU64) ; impl :: std :: str :: FromStr for {name} {{ type Err = < :: std :: num :: NonZeroU64 as :: std :: str :: FromStr > :: Err ; fn from_str (value : & str) -> :: std :: result :: Result < Self , Self :: Err > {{ Ok (Self (value . parse () ?)) }} }}"))
    }

    #[test]
    fn inlined_version_copies_are_gated_too() {
        let source = format!(
            "{} pub struct Entry {{ pub schema_version : Shared1 , }}",
            shared_version_newtype("Shared1")
        );
        let output = gate_version_newtypes(&source).expect("gates the inlined copy");
        assert!(output.contains(
            "# [serde (try_from = \"u64\" , into = \"::std::num::NonZeroU64\")] pub struct Shared1"
        ));
        assert!(output.contains("impl :: std :: str :: FromStr for Shared1 { type Err = < :: std :: num :: NonZeroU64 as :: std :: str :: FromStr > :: Err ; fn from_str (value : & str) -> :: std :: result :: Result < Self , Self :: Err > { Ok (Self (crate :: integers :: parse_schema_version (value) ?)) } }"));
        assert!(output.contains("TryFrom < u64 > for Shared1"));
    }

    #[test]
    fn a_version_copy_carrying_another_field_fails_loudly() {
        let source = format!(
            "{} pub struct Entry {{ pub schema_version : Shared1 , pub revision : Shared1 , }}",
            shared_version_newtype("Shared1")
        );
        let error = gate_version_newtypes(&source)
            .expect_err("one ceiling cannot cover both fields");
        assert!(
            error.contains("Shared1 carries schema_version"),
            "unexpected error: {error}"
        );
    }

    // typify reuses the first type registered under a title without checking
    // its shape. SPOKE titles repeated const positions identically, so a typify
    // release that turns `const` into a single-variant enum silently narrows
    // every later occurrence of that title. Generation must keep the closed set
    // the schemas declare instead of the first const that happens to register.
    #[test]
    fn normalize_const_keywords_preserves_union_discriminators() {
        let mut schema = serde_json::json!({
            "oneOf": [
                {"type": "object", "properties": {"mode": {"const": "all", "type": "string"}}},
                {"type": "object", "properties": {"mode": {"const": "selected", "type": "string"}}}
            ]
        });
        normalize_const_keywords(&mut schema, false);
        assert_eq!(
            schema,
            serde_json::json!({
                "oneOf": [
                    {"type": "object", "properties": {"mode": {"enum": ["all"], "type": "string"}}},
                    {"type": "object", "properties": {"mode": {"enum": ["selected"], "type": "string"}}}
                ]
            })
        );
    }

    #[test]
    fn normalize_const_keywords_preserves_allof_discriminators() {
        let mut schema = serde_json::json!({
            "oneOf": [{
                "allOf": [
                    {"properties": {"mode": {"const": "all", "type": "string"}}},
                    {"properties": {"status": {"const": "done", "type": "string"}}}
                ]
            }]
        });
        normalize_const_keywords(&mut schema, false);
        assert_eq!(
            schema,
            serde_json::json!({
                "oneOf": [{
                    "allOf": [
                        {"properties": {"mode": {"enum": ["all"], "type": "string"}}},
                        {"properties": {"status": {"enum": ["done"], "type": "string"}}}
                    ]
                }]
            })
        );
    }

    #[test]
    fn normalize_const_keywords_preserves_sibling_validation() {
        let mut schema = serde_json::json!({
            "type": "object",
            "required": ["kind"],
            "properties": {
                "kind": {"const": "evidence", "type": "string", "minLength": 1, "title": "Kind"},
                "values": {"type": "array", "items": {"const": true}}
            },
            "const": {"kind": "evidence"}
        });
        normalize_const_keywords(&mut schema, false);
        assert_eq!(
            schema,
            serde_json::json!({
                "type": "object",
                "required": ["kind"],
                "properties": {
                    "kind": {"type": "string", "minLength": 1, "title": "Kind"},
                    "values": {"type": "array", "items": {}}
                }
            })
        );
    }

    // typify reuses the first type registered under the title without checking
    // its shape. SPOKE titles repeated const positions identically, so a typify
    // release that turns `const` into a single-variant enum silently narrows
    // every later occurrence of that title. Generation must keep the closed set
    // the schemas declare instead of the first const that happens to register.
    #[test]
    fn duplicate_titles_do_not_narrow_closed_vocabularies() {
        let dir = env::temp_dir().join(format!("spoke-rust-gen-titles-{}", process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let schema = serde_json::json!({
            "$schema": "http://json-schema.org/draft-07/schema#",
            "title": "DuplicateTitleFixture",
            "type": "object",
            "required": ["const_holder", "open_holder", "enum_holder"],
            "properties": {
                "const_holder": {
                    "type": "object",
                    "title": "ConstHolder",
                    "required": ["kind", "retry_class", "chunk_ordinal"],
                    "properties": {
                        "kind": {"const": "evidence", "type": "string", "title": "Kind"},
                        "retry_class": {"const": "terminal", "type": "string", "title": "RetryClass"},
                        "chunk_ordinal": {"const": 0, "type": "integer"}
                    }
                },
                "open_holder": {
                    "type": "object",
                    "title": "OpenHolder",
                    "required": ["kind"],
                    "properties": {
                        "kind": {"type": "string", "minLength": 1, "title": "Kind"}
                    }
                },
                "enum_holder": {
                    "type": "object",
                    "title": "EnumHolder",
                    "required": ["retry_class"],
                    "properties": {
                        "retry_class": {
                            "type": "string",
                            "enum": ["retryable", "terminal", "uncertain"],
                            "title": "RetryClass"
                        }
                    }
                }
            }
        });
        let schema_path = dir.join("fixture.schema.json");
        fs::write(&schema_path, schema.to_string()).expect("write schema");
        let out = dir.join("fixture.rs");
        generate_schema_rust(
            &schema_path,
            &dir,
            &out,
            "fixture.schema.json",
            false,
            false,
            false,
            false,
            false,
            false,
        )
        .expect("generates");
        let rust = fs::read_to_string(&out).expect("read output");
        let _ = fs::remove_dir_all(&dir);
        let compact = rust.split_whitespace().collect::<String>();

        // The open vocabulary keeps the shared title; the const must not claim
        // it as a single-variant enum every later occurrence reuses.
        assert!(
            compact.contains("pubstructKind(::std::string::String)"),
            "open Kind was narrowed by a duplicate title: {rust}"
        );
        // A const integer keeps the plain integer the wire accepts elsewhere;
        // a [0] newtype would reject the ordinals the schemas allow.
        assert!(
            compact.contains("chunk_ordinal:i64"),
            "const integer became a restricted newtype: {rust}"
        );
        assert!(
            !compact.contains("[0_i64]"),
            "const integer narrowed the accepted domain: {rust}"
        );
        // The explicit closed enum owns RetryClass and keeps every variant.
        assert!(
            compact.contains("pubenumRetryClass{"),
            "explicit RetryClass enum missing: {rust}"
        );
        for variant in ["Retryable", "Terminal", "Uncertain"] {
            assert!(
                compact.contains(&format!("{variant},")),
                "RetryClass lost {variant}: {rust}"
            );
        }
    }
    /// The generated shapes the scoped cognition timestamp rewrite targets: a
    /// filter cutoff member + its struct/builder/setter, and a record lineage
    /// pair + the same three shapes.
    const COGNITION_WIRE: &str = r#"pub struct CognitionFilter { # [serde (skip_serializing_if = "::std::option::Option::is_none")] pub effective_at : :: std :: option :: Option < CognitionFilterEffectiveAt > , } pub struct CognitionFilterEffectiveAt { pub max : Shared0 , } pub struct CognitionFilterEffectiveAt { max : :: std :: result :: Result < Shared0 , :: std :: string :: String , > , } impl CognitionFilterEffectiveAt { pub fn max < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < Shared0 > , T :: Error : :: std :: fmt :: Display , { self . max = value . try_into () . map_err (| e | format ! ("bad {e}")) ; self } } pub struct BeliefRecordWithLineage { # [serde (skip_serializing_if = "::std::option::Option::is_none")] pub supersedes_record_id : :: std :: option :: Option < BeliefRecordWithLineageSupersedesRecordId > , # [serde (skip_serializing_if = "::std::option::Option::is_none")] pub valid_from : :: std :: option :: Option < Shared0 > , # [serde (skip_serializing_if = "::std::option::Option::is_none")] pub valid_until : :: std :: option :: Option < Shared0 > , } pub enum LineageVariant { Row { # [serde (skip_serializing_if = "::std::option::Option::is_none")] supersedes_record_id : :: std :: option :: Option < BeliefRecordWithLineageSupersedesRecordId > , # [serde (skip_serializing_if = "::std::option::Option::is_none")] valid_from : :: std :: option :: Option < Shared0 > , # [serde (skip_serializing_if = "::std::option::Option::is_none")] valid_until : :: std :: option :: Option < Shared0 > , } } pub struct BeliefRecordWithLineage { valid_from : :: std :: result :: Result < :: std :: option :: Option < super :: Shared0 > , :: std :: string :: String , > , valid_until : :: std :: result :: Result < :: std :: option :: Option < super :: Shared0 > , :: std :: string :: String , > , } impl BeliefRecordWithLineage { pub fn valid_from < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < :: std :: option :: Option < super :: Shared0 > > , T :: Error : :: std :: fmt :: Display , { self . valid_from = value . try_into () . map_err (| e | format ! ("bad {e}")) ; self } pub fn valid_until < T > (mut self , value : T) -> Self where T : :: std :: convert :: TryInto < :: std :: option :: Option < super :: Shared0 > > , T :: Error : :: std :: fmt :: Display , { self . valid_until = value . try_into () . map_err (| e | format ! ("bad {e}")) ; self } }"#;

    #[test]
    fn cognition_timestamp_rewrite_is_scoped_and_closed() {
        let schema = serde_json::json!({
            "properties": {
                "effective_at": { "properties": { "max": {} } },
                "supersedes_record_id": {},
                "valid_from": {},
                "valid_until": {},
            }
        });
        let output = rewrite_cognition_timestamps(COGNITION_WIRE, &schema).expect("rewrites");
        // Presence decoders on the filter cutoff and every lineage field (main
        // struct + enum variant); every cutoff and lineage carrier keeps the
        // supplied spelling.
        assert_eq!(
            output
                .matches("crate::presence::deserialize_present_option")
                .count(),
            7,
            "{output}"
        );
        for member in COGNITION_LINEAGE_PRESENCE_MEMBERS {
            assert!(
                !output.contains(&format!("{OPTION_ATTR}pub {member} : "))
                    && !output.contains(&format!("{OPTION_ATTR}{member} : ")),
                "{member} kept the collapsing option attribute: {output}"
            );
        }
        assert!(
            output.contains("valid_from : :: std :: result :: Result < :: std :: option :: Option < crate :: timestamp :: CognitionTimestamp >"),
            "builder field shape changed: {output}"
        );
        assert_eq!(output.matches(COGNITION_TIMESTAMP).count(), 11, "{output}");
        assert!(
            !output.contains("Shared0"),
            "normalizing carrier left in place: {output}"
        );

        // Shape-defined but construct-less modules fail generation instead of
        // silently leaving the normalizing carrier.
        let other = "pub struct Other { pub field : Shared0 , }";
        let error = rewrite_cognition_timestamps(other, &schema).expect_err("must fail closed");
        assert!(error.contains("effective_at"), "unexpected error: {error}");
        let unrelated = serde_json::json!({ "properties": { "kind": {} } });
        assert_eq!(
            rewrite_cognition_timestamps(other, &unrelated).expect("no-op"),
            other
        );
    }

    #[test]
    fn lineage_presence_rewrite_is_scoped_and_closed() {
        let schema = serde_json::json!({
            "properties": {
                "supersedes_record_id": {},
                "valid_from": {},
                "valid_until": {},
            }
        });
        let output = rewrite_cognition_timestamps(COGNITION_WIRE, &schema).expect("rewrites");
        // The filter cutoff plus the three lineage fields on the main struct
        // and the enum variant.
        assert_eq!(
            output
                .matches("crate::presence::deserialize_present_option")
                .count(),
            7,
            "{output}"
        );
        // A schema-defined lineage member with no generated optional field is
        // drift, not a module that simply has no lineage records.
        let error = rewrite_cognition_timestamps(
            "pub struct Other { pub field : :: std :: option :: Option < Shared0 > , }",
            &schema,
        )
        .expect_err("must fail closed");
        assert!(
            error.contains("supersedes_record_id"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn lineage_presence_rejects_a_partially_rewritten_module() {
        let schema = serde_json::json!({
            "properties": { "supersedes_record_id": {} }
        });
        // The same member twice: one field keeps the generated attribute, the
        // other carries a foreign one. Counting matches alone would rewrite the
        // first and let the module pass with the second still collapsing null.
        let mixed = "pub struct First { # [serde (skip_serializing_if = \"::std::option::Option::is_none\")] pub supersedes_record_id : :: std :: option :: Option < RecordId > , } pub struct Second { # [serde (skip_serializing_if = \"::std::anything_else\")] pub supersedes_record_id : :: std :: option :: Option < RecordId > , }";
        let error = rewrite_cognition_timestamps(mixed, &schema).expect_err("must fail closed");
        assert!(
            error.contains("supersedes_record_id"),
            "unexpected error: {error}"
        );
    }


    #[test]
    fn narrative_wire_members_reject_bare_datetime_fields() {
        const PLAIN: &str = "# [serde (skip_serializing_if = \"::std::option::Option::is_none\")] ";
        const OPTION_DATETIME: &str =
            ":: std :: option :: Option < :: chrono :: DateTime < :: chrono :: offset :: Utc > >";
        let source = format!(
            "pub struct Item {{ {PLAIN}pub supersedes_item_key : :: std :: option :: Option < ItemKey > , \
             {PLAIN}pub valid_from : {OPTION_DATETIME} , \
             {PLAIN}pub valid_until : {OPTION_DATETIME} , \
             pub observed : :: chrono :: DateTime < :: chrono :: offset :: Utc > , }} \
             pub mod builder {{ }}"
        );
        let error = normalize_narrative_wire_members(&source).expect_err("bare DateTime must fail");
        assert!(error.contains("DateTime"), "{error}");
    }

    fn integer_array_rewrote(rewritten: &str, field_name: &str) -> bool {
        rewritten.contains(&format!(
            "# [serde (default , deserialize_with = \"crate::integers::deserialize_present_integer_array\" , \
             skip_serializing_if = \"::std::option::Option::is_none\")] pub {field_name} : \
             :: std :: option :: Option <"
        ))
    }

    #[test]
    fn module_packs_presence_rewrites_all_three_arrays() {
        let source = module_with_owner(
            MODULE_PACKS_OWNER,
            &[
                (OPTIONAL_ATTR, "participant"),
                (OPTIONAL_ATTR, "dyadic"),
                (OPTIONAL_ATTR, "shared"),
            ],
        );
        let rewritten = normalize_module_packs_arrays(&source).expect("complete member rewrites");
        for field in MODULE_PACKS_ARRAY_FIELDS {
            assert!(integer_array_rewrote(&rewritten, field), "{field} not rewritten");
        }
        assert!(
            !rewritten.contains("fn deserialize_presence_sensitive_array"),
            "a shared integer decoder must not emit the per-module presence helper"
        );
    }

    #[test]
    fn module_packs_presence_fails_closed_on_a_missing_pack_array() {
        let source = module_with_owner(
            MODULE_PACKS_OWNER,
            &[(OPTIONAL_ATTR, "participant"), (OPTIONAL_ATTR, "dyadic")],
        );
        let error = normalize_module_packs_arrays(&source)
            .expect_err("a missing Pack array must fail generation");
        assert!(error.contains("shared"), "{error}");
    }

    #[test]
    fn module_packs_presence_fails_closed_on_a_required_pack_array() {
        // `shared` emitted without `serde(default)` cannot be selected by the
        // optional-array rewrite; the member must not become half plain.
        let source = module_with_owner(
            MODULE_PACKS_OWNER,
            &[
                (OPTIONAL_ATTR, "participant"),
                (OPTIONAL_ATTR, "dyadic"),
                ("pub ", "shared"),
            ],
        );
        let error = normalize_module_packs_arrays(&source)
            .expect_err("a required Pack array must fail generation");
        assert!(error.contains("shared"), "{error}");
        assert!(error.contains("optional"), "{error}");
    }

    #[test]
    fn module_packs_presence_fails_closed_on_a_renamed_inlined_owner() {
        let source = module_with_owner(
            "RenamedModulePacks",
            &[
                (OPTIONAL_ATTR, "participant"),
                (OPTIONAL_ATTR, "dyadic"),
                (OPTIONAL_ATTR, "shared"),
            ],
        );
        let error = normalize_module_packs_arrays(&source)
            .expect_err("a renamed inlined owner must fail generation");
        assert!(error.contains(MODULE_PACKS_OWNER), "{error}");
    }

    #[test]
    fn module_packs_presence_fails_closed_on_a_suffix_matching_sibling() {
        // A renamed owner that keeps the suffix must not pass, and a sibling
        // struct must not complete a field missing from the exact owner.
        let renamed = module_with_owner(
            "InlinedHostCapabilityManifestModulePacks",
            &[
                (OPTIONAL_ATTR, "participant"),
                (OPTIONAL_ATTR, "dyadic"),
                (OPTIONAL_ATTR, "shared"),
            ],
        );
        let error = normalize_module_packs_arrays(&renamed)
            .expect_err("a suffix-retaining owner rename must fail generation");
        assert!(error.contains("participant"), "{error}");

        let sibling = format!(
            "{}{}",
            module_with_owner(
                MODULE_PACKS_OWNER,
                &[(OPTIONAL_ATTR, "participant"), (OPTIONAL_ATTR, "dyadic")],
            ),
            module_with_owner(
                "InlinedHostCapabilityManifestModulePacks",
                &[(OPTIONAL_ATTR, "shared")],
            ),
        );
        let error = normalize_module_packs_arrays(&sibling)
            .expect_err("a sibling struct must not supply the missing field");
        assert!(error.contains("shared"), "{error}");
    }
}
