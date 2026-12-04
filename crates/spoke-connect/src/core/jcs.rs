//! RFC 8785 canonicalization with the revision endpoint re-spelling.
//!
//! `serde_jcs` refuses every integer beyond its `MAX_SAFE_INTEGER`
//! (`2^53 − 1`), but `2^53` is an exact IEEE-754 integer that the
//! TypeScript `canonicalize` reference emits as `9007199254740992`. The
//! signed envelope identity and the service digests must hash the same
//! bytes on both stacks, so an integer `±2^53` carried by a revision-typed
//! member is re-spelled as its equal `f64` before canonicalization.
//!
//! The re-spelling follows the owning wire paths of the payload shape, never
//! member spellings: `Relation.metadata` is an open product bag, so
//! `metadata.revision` and `metadata.counter` keep their integer token
//! (and `serde_jcs` refuses both at the endpoint) while `relation.revision`
//! is a contract-owned revision member and canonicalizes. Every member
//! outside the tables keeps its token, so an integer JavaScript cannot
//! represent (`2^53 + 1`) still refuses instead of being rounded into the
//! signed identity.
//!
//! Path matching is prefix-exact: each descent carries only the paths whose
//! components already matched, so an open object (`ErrorEnvelope.details`,
//! `Relation.metadata`) cannot borrow a component from a sibling path.
//!
//! Response owners are per op: a response envelope carries no `op`, so the
//! caller supplies the request op that produced it and only that op's
//! response set applies (own-keyed, empty fallback) — a
//! `knowledge.adopt` response never inherits `payload.deleted` from
//! `history.revisions.prune`. A reverse-invoke success wraps the served
//! value as `payload.result` (frozen §4), so the same set also owns those
//! paths one level deeper, exactly as `remote-adapter` emits them. The
//! adoption `details.adopted_revision`
//! exception additionally follows its owning discriminator: only a
//! `REVISION_CONFLICT` branch owns it, so a generic rejection on the same op
//! keeps the `2^53 − 1` bound.
//!
//! The same identity argument covers an integral float: the peer parses
//! `9007199254740992.0` into the same IEEE-754 number as the integer
//! spelling, so a non-owning value at `±2^53` refuses whatever its token,
//! and an owning path admits the endpoint in either spelling.

use serde::de::Error as _;
use serde::Serialize;
use serde_json::Value;

/// Largest integer exactly representable as an f64 (`2^53`) — the
/// inclusive canonicalization bound C5 states (`[0, 2^53]`, no exponent).
pub(crate) const EXACT_INTEGER_BOUND: u64 = 1 << 53;

/// `2^64` as an `f64`: the first magnitude past the integer tokens
/// `serde_json` keeps exact, mirroring the TypeScript endpoint guard.
const U64_RANGE_BOUND: f64 = 18_446_744_073_709_551_616.0;

/// `-2^63` as an `f64`: the low end of the integer token range.
const I64_RANGE_BOUND: f64 = -9_223_372_036_854_775_808.0;

/// One root-relative wire path (object keys; arrays are transparent).
pub(crate) type RevisionPath = &'static [&'static str];

/// Request paths that own a revision integer, per op, derived from
/// `schemas/ops/*-request.schema.json` and the `port.*` payload shapes.
const REQUEST_REVISION_PATHS: &[(&str, &[RevisionPath])] = &[
    ("assemble", &[&["payload", "exclude_injected", "revision"]]),
    ("history.revisions.get", &[&["payload", "revision"]]),
    ("history.revisions.list", &[]),
    (
        "history.revisions.diff",
        &[&["payload", "from_revision"], &["payload", "to_revision"]],
    ),
    ("history.revisions.prune", &[&["payload", "keep"]]),
    ("knowledge.adopt", &[&["payload", "source_revision"]]),
    (
        "knowledge.hydrate",
        &[
            &["payload", "handles", "revision"],
            &["payload", "handles", "byte_size"],
            &["payload", "handles", "byte_range", "start"],
            &["payload", "handles", "byte_range", "end"],
        ],
    ),
    (
        "memory.candidates.dismiss",
        &[&["payload", "expected_revision"]],
    ),
    (
        "memory.candidates.review",
        &[&["payload", "expected_revision"]],
    ),
    ("memory.grants.revoke", &[&["payload", "expected_revision"]]),
    (
        "memory.imports.stage",
        &[
            &["payload", "chunk", "candidates", "revision"],
            &["payload", "chunk", "grants", "revision"],
            &["payload", "chunk", "profiles", "revision"],
            &[
                "payload",
                "chunk",
                "records",
                "import_ref",
                "source_revision",
            ],
            &["payload", "chunk", "records", "revision"],
            &["payload", "chunk", "reflections", "revision"],
            &["payload", "chunk", "subjects", "revision"],
        ],
    ),
    (
        "memory.profile.update",
        &[&["payload", "expected_revision"]],
    ),
    (
        "memory.records.delete",
        &[&["payload", "expected_revision"]],
    ),
    (
        "memory.records.promote",
        &[&["payload", "expected_revision"]],
    ),
    (
        "memory.records.update",
        &[&["payload", "expected_revision"]],
    ),
    ("memory.spaces.freeze", &[&["payload", "expected_revision"]]),
    (
        "memory.spaces.unfreeze",
        &[&["payload", "expected_revision"]],
    ),
    (
        "memory.subjects.fence",
        &[&["payload", "expected_revision"]],
    ),
    (
        "port.knowledge.put",
        &[
            &["payload", "entry", "revision"],
            &["payload", "entry", "adoption_anchor", "source_revision"],
            &["payload", "expected_base_revision"],
        ],
    ),
    (
        "port.relation.put",
        &[
            &["payload", "relation", "revision"],
            &["payload", "expected_base_revision"],
        ],
    ),
    (
        "promote",
        &[
            &["payload", "candidate", "revision"],
            &["payload", "candidate", "adoption_anchor", "source_revision"],
        ],
    ),
    ("relate", &[&["payload", "relation", "revision"]]),
    (
        "upsert",
        &[
            &["payload", "knowledge_entries", "revision"],
            &[
                "payload",
                "knowledge_entries",
                "adoption_anchor",
                "source_revision",
            ],
        ],
    ),
];

/// Response paths that own a revision integer, per op — derived from
/// `schemas/ops/*-response.schema.json` plus the bare entity payloads of the
/// `port.*` reads and writes. A response envelope carries no `op`, so the
/// caller supplies the request op that produced it and only that op's
/// response set applies: no response inherits another op's exception
/// (own-keyed, empty fallback). The same set also applies under the
/// reverse-invoke success wrapper `payload.result` (frozen §4), so the shape
/// `remote-adapter` emits owns the same revisions one level deeper.
const RESPONSE_REVISION_PATHS: &[(&str, &[RevisionPath])] = &[
    (
        "assemble",
        &[
            &["payload", "packet", "entries", "revision"],
            // A negotiated knowledge view injects one outline handle per
            // section; its revision and byte-accounting members share the
            // exact-integer `[0, 2^53]` domain.
            &["payload", "packet", "entries", "outline", "revision"],
            &["payload", "packet", "entries", "outline", "byte_size"],
            &[
                "payload",
                "packet",
                "entries",
                "outline",
                "byte_range",
                "start",
            ],
            &[
                "payload",
                "packet",
                "entries",
                "outline",
                "byte_range",
                "end",
            ],
        ],
    ),
    (
        "extract",
        &[
            &["payload", "candidates", "adoption_anchor", "source_revision"],
            &["payload", "candidates", "revision"],
        ],
    ),
    (
        "history.revisions.get",
        &[
            &["payload", "snapshot", "revision"],
            &[
                "payload",
                "snapshot",
                "snapshot",
                "adoption_anchor",
                "source_revision",
            ],
            &["payload", "snapshot", "snapshot", "revision"],
        ],
    ),
    (
        "history.revisions.prune",
        &[&["payload", "deleted"], &["payload", "floor_revision"]],
    ),
    (
        "history.revisions.list",
        &[
            &["payload", "revisions", "revision"],
            &["payload", "floor_revision"],
        ],
    ),
    (
        "history.revisions.diff",
        &[
            &["payload", "from_revision"],
            &["payload", "to_revision"],
        ],
    ),
    (
        "knowledge.adopt",
        &[
            &["payload", "entry", "adoption_anchor", "source_revision"],
            &["payload", "entry", "revision"],
        ],
    ),
    (
        "knowledge.hydrate",
        &[
            &["payload", "spans", "handle", "revision"],
            &["payload", "spans", "handle", "byte_size"],
            &["payload", "spans", "handle", "byte_range", "start"],
            &["payload", "spans", "handle", "byte_range", "end"],
        ],
    ),
    (
        "memory.candidates.get",
        &[&["payload", "candidate", "revision"]],
    ),
    (
        "memory.candidates.list",
        &[&["payload", "candidates", "revision"]],
    ),
    (
        "memory.exports.get",
        &[
            &["payload", "chunk", "candidates", "revision"],
            &["payload", "chunk", "grants", "revision"],
            &["payload", "chunk", "profiles", "revision"],
            &[
                "payload",
                "chunk",
                "records",
                "import_ref",
                "source_revision",
            ],
            &["payload", "chunk", "records", "revision"],
            &["payload", "chunk", "reflections", "revision"],
            &["payload", "chunk", "subjects", "revision"],
        ],
    ),
    ("memory.grants.grant", &[&["payload", "result", "revision"]]),
    (
        "memory.grants.list",
        &[&["payload", "grants", "revision"]],
    ),
    (
        "memory.grants.revoke",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.profile.get",
        &[&["payload", "profiles", "revision"]],
    ),
    (
        "memory.profile.update",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.recall",
        &[
            &["payload", "records", "import_ref", "source_revision"],
            &["payload", "records", "revision"],
        ],
    ),
    (
        "memory.receipts.get",
        &[&["payload", "receipt", "result", "revision"]],
    ),
    (
        "memory.records.create",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.records.get",
        &[
            &["payload", "record", "import_ref", "source_revision"],
            &["payload", "record", "revision"],
        ],
    ),
    (
        "memory.records.list",
        &[
            &["payload", "records", "import_ref", "source_revision"],
            &["payload", "records", "revision"],
        ],
    ),
    (
        "memory.records.promote",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.records.update",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.reflections.list",
        &[&["payload", "reflections", "revision"]],
    ),
    (
        "memory.spaces.create",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.spaces.freeze",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.spaces.list",
        &[&["payload", "spaces", "revision"]],
    ),
    (
        "memory.spaces.unfreeze",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.subjects.ensure",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.subjects.fence",
        &[&["payload", "result", "revision"]],
    ),
    (
        "memory.subjects.get",
        &[&["payload", "subject", "revision"]],
    ),
    (
        "port.knowledge.get",
        &[
            &["payload", "adoption_anchor", "source_revision"],
            &["payload", "revision"],
            &["payload", "outline", "revision"],
            &["payload", "outline", "byte_size"],
            &["payload", "outline", "byte_range", "start"],
            &["payload", "outline", "byte_range", "end"],
        ],
    ),
    (
        "port.knowledge.put",
        &[
            &["payload", "adoption_anchor", "source_revision"],
            &["payload", "revision"],
        ],
    ),
    ("port.relation.get", &[&["payload", "revision"]]),
    ("port.relation.put", &[&["payload", "revision"]]),
    (
        "port.scope.list_knowledge_entries",
        &[
            &["payload", "adoption_anchor", "source_revision"],
            &["payload", "revision"],
            &["payload", "outline", "revision"],
            &["payload", "outline", "byte_size"],
            &["payload", "outline", "byte_range", "start"],
            &["payload", "outline", "byte_range", "end"],
        ],
    ),
    (
        "promote",
        &[
            &[
                "payload",
                "knowledge_entry",
                "adoption_anchor",
                "source_revision",
            ],
            &["payload", "knowledge_entry", "revision"],
        ],
    ),
    ("relate", &[&["payload", "relation", "revision"]]),
    (
        "upsert",
        &[
            &[
                "payload",
                "knowledge_entries",
                "adoption_anchor",
                "source_revision",
            ],
            &["payload", "knowledge_entries", "revision"],
        ],
    ),
];

/// The adoption refusal vocabulary belongs to `REVISION_CONFLICT` alone
/// (`.agents/specs/protocol/spoke-knowledge-adoption.md` §Refusal
/// vocabulary): `details.adopted_revision` is that code's exact detail, so a
/// generic rejection on the same op owns no revision slot. The two owning
/// response branches are the transport error envelope and the served error
/// branch `KnowledgeAdoptResponse` carries inside `payload`.
const ADOPTION_CONFLICT_CODE: &str = "REVISION_CONFLICT";
const ADOPTION_TRANSPORT_CONFLICT_PATH: RevisionPath =
    &["error", "details", "adopted_revision"];
const ADOPTION_SERVED_CONFLICT_PATH: RevisionPath =
    &["payload", "error", "details", "adopted_revision"];

/// `HISTORY_TRUNCATED` carries the retained floor in `details.floor_revision`
/// — a revision-typed number, so the `2^53` endpoint is legal there while it
/// stays out of the generic number domain. Only the three history reads own
/// that refusal (`history.revisions.prune` does not); any other op or code
/// keeps the generic bound. Both error forms are owning: the transport error
/// envelope at the root and the served error branch inside `payload`.
const HISTORY_TRUNCATED_CODE: &str = "HISTORY_TRUNCATED";
const HISTORY_TRUNCATED_ERROR_PATH: RevisionPath = &["error", "details", "floor_revision"];
const HISTORY_TRUNCATED_SERVED_PATH: RevisionPath =
    &["payload", "error", "details", "floor_revision"];

/// Whether `op` is one of the history reads that may carry a
/// `HISTORY_TRUNCATED` floor.
fn is_history_revision_read_op(op: &str) -> bool {
    matches!(
        op,
        "history.revisions.get" | "history.revisions.list" | "history.revisions.diff"
    )
}

/// The reverse-invoke success wrapper (frozen §4): a served value sits at
/// `payload.result`, so the op's declared paths apply with their tails
/// indexed two components below the signed root.
const SERVED_RESULT_MEMBER: &str = "result";
const SERVED_RESULT_DEPTH: usize = 2;

/// Re-spell an integer `±2^53` as its equal `f64`; every other value keeps
/// its token.
pub(crate) fn respell_endpoint(value: &Value) -> Option<Value> {
    let number = value.as_number()?;
    if number.as_u64() == Some(EXACT_INTEGER_BOUND) {
        Some(Value::from(EXACT_INTEGER_BOUND as f64))
    } else if number.as_i64() == Some(-(EXACT_INTEGER_BOUND as i64)) {
        Some(Value::from(-(EXACT_INTEGER_BOUND as f64)))
    } else {
        None
    }
}

/// The revision paths of one signed object: a request selects its op's
/// request paths, a response takes only the supplying request op's response
/// paths plus the served tails of those paths under the reverse-invoke
/// success wrapper `payload.result` plus the adoption `REVISION_CONFLICT`
/// detail when that branch's discriminator matches, and a session envelope
/// owns no revision member. Returned as (root-relative set, op-scoped
/// exceptions, served tails rooted at the wrapper).
fn revision_paths(
    signed: &Value,
    response_op: Option<&str>,
) -> (&'static [RevisionPath], Vec<RevisionPath>, Vec<RevisionPath>) {
    if let Some(op) = signed.get("op").and_then(Value::as_str) {
        return (
            REQUEST_REVISION_PATHS
                .iter()
                .find_map(|(name, paths)| (*name == op).then_some(*paths))
                .unwrap_or(&[]),
            Vec::new(),
            Vec::new(),
        );
    }
    if signed.get("payload").is_some() || signed.get("error").is_some() {
        // A response carries one variant: a transport error at the root or a
        // served `payload.error` owns no success path, so a malformed payload
        // carrying both `entry` and `error` cannot borrow the success set.
        let error_variant = signed.get("error").is_some()
            || signed
                .get("payload")
                .is_some_and(|payload| payload.get("error").is_some());
        let paths = if error_variant {
            &[][..]
        } else {
            response_op
                .and_then(|op| {
                    RESPONSE_REVISION_PATHS
                        .iter()
                        .find_map(|(name, paths)| (*name == op).then_some(*paths))
                })
                .unwrap_or(&[])
        };
        let mut exceptions = Vec::new();
        if response_op == Some("knowledge.adopt") {
            if signed.pointer("/error/code").and_then(Value::as_str)
                == Some(ADOPTION_CONFLICT_CODE)
            {
                exceptions.push(ADOPTION_TRANSPORT_CONFLICT_PATH);
            }
            if signed.pointer("/payload/error/code").and_then(Value::as_str)
                == Some(ADOPTION_CONFLICT_CODE)
            {
                exceptions.push(ADOPTION_SERVED_CONFLICT_PATH);
            }
        }
        if response_op.is_some_and(is_history_revision_read_op) {
            if signed.pointer("/error/code").and_then(Value::as_str)
                == Some(HISTORY_TRUNCATED_CODE)
            {
                exceptions.push(HISTORY_TRUNCATED_ERROR_PATH);
            }
            if signed.pointer("/payload/error/code").and_then(Value::as_str)
                == Some(HISTORY_TRUNCATED_CODE)
            {
                exceptions.push(HISTORY_TRUNCATED_SERVED_PATH);
            }
        }
        // A reverse-invoke success wraps the served value as `payload.result`
        // (frozen §4), so the same op's declared paths own that branch one
        // level deeper. The walk enters these tails at the wrapper.
        let mut served = Vec::new();
        for path in paths {
            if let Some((root, tail)) = path.split_first() {
                if *root == "payload" && !tail.is_empty() {
                    served.push(tail);
                }
            }
        }
        return (paths, exceptions, served);
    }
    (&[], Vec::new(), Vec::new())
}

/// Refuse an integral float whose parsed value the peer would classify as an
/// out-of-domain integer: only the `±2^53` endpoint of an owning revision
/// path has a shared IEEE-754 identity, so signing any other such value
/// would emit bytes the peer refuses to verify.
fn float_domain_error(number: &serde_json::Number, revision: bool) -> Option<serde_json::Error> {
    // An integer token keeps its own treatment: exactly `±2^53` re-spells on
    // an owning path and `serde_jcs` refuses the rest past `2^53 − 1`.
    if number.is_u64() || number.is_i64() {
        return None;
    }
    let value = number.as_f64()?;
    let bound = EXACT_INTEGER_BOUND as f64;
    let out_of_domain = (value >= bound && value < U64_RANGE_BOUND)
        || (value <= -bound && value >= I64_RANGE_BOUND);
    if !out_of_domain || (revision && value.abs() == bound) {
        return None;
    }
    Some(serde_json::Error::custom(format!(
        "number {value} is outside the revision member domain of the signed object"
    )))
}

/// Re-spell an integer `±2^53` only at the given root-relative paths
/// (nested members and array elements included), refusing an integral float
/// outside an owning revision path. Every other integer keeps its token, so
/// `serde_jcs` refuses it at the endpoint.
#[cfg(any(test, feature = "remote-adapter"))]
pub(crate) fn respell_paths(
    value: Value,
    paths: &[RevisionPath],
) -> Result<Value, serde_json::Error> {
    respell_paths_with(value, paths, &[], &[], None)
}

/// The owning path sets of one object level: the root-relative sets plus the
/// served tails the reverse-invoke success wrapper `payload.result` adds.
#[derive(Clone, Copy)]
struct Owners<'a> {
    paths: &'a [RevisionPath],
    extra: &'a [RevisionPath],
    served: &'a [RevisionPath],
    /// The subtree is one diff response's `payload.operations` array.
    patch_operations: bool,
}

/// The one non-revision owner a signed diff response adds: the patch value a
/// complete stored-entity diff emits at `/revision` when the target revision
/// is the `2^53` endpoint (owner decision D17). The bare success form keeps
/// it under `payload`; the reverse-invoke success wrapper under
/// `payload.result`.
const DIFF_OPERATIONS_PATH: RevisionPath = &["payload", "operations"];
const DIFF_OPERATIONS_SERVED_PATH: RevisionPath = &["payload", "result", "operations"];

/// Whether `value` is the scalar `2^53` endpoint in any numeric spelling.
/// Integer tokens are compared exactly (`2^53 + 1` is not the endpoint) and
/// floats by their exact `f64` identity.
fn is_endpoint_value(value: &Value) -> bool {
    match value {
        Value::Number(number) => match number.as_u64() {
            Some(integer) => integer == EXACT_INTEGER_BOUND,
            None => number.as_f64() == Some(EXACT_INTEGER_BOUND as f64),
        },
        _ => false,
    }
}

/// The operations path of the diff success form whose target is the `2^53`
/// endpoint, or `None`. The target and the operations array must come from
/// the same shape: a bare success keeps both under `payload`, the
/// reverse-invoke success wrapper at `payload.result`.
fn diff_endpoint_operations(signed: &Value) -> Option<RevisionPath> {
    if signed
        .pointer("/payload/to_revision")
        .is_some_and(is_endpoint_value)
    {
        Some(DIFF_OPERATIONS_PATH)
    } else if signed
        .pointer("/payload/result/to_revision")
        .is_some_and(is_endpoint_value)
    {
        Some(DIFF_OPERATIONS_SERVED_PATH)
    } else {
        None
    }
}

/// [`respell_paths`] over one direction-wide set plus the op-scoped paths a
/// response owns; the extra paths only apply at the root of `value`. Served
/// tails only apply inside the reverse-invoke wrapper `payload.result`.
/// `diff_operations` names the operations path of a signed diff response whose
/// target is the `2^53` endpoint, so the one `/revision` endpoint patch value
/// is admitted in the form that carries that target. The walk carries the
/// still-unmatched tail of that path, so only the complete matched prefix
/// grants the exception.
fn respell_paths_with(
    value: Value,
    paths: &[RevisionPath],
    extra: &[RevisionPath],
    served: &[RevisionPath],
    diff_operations: Option<RevisionPath>,
) -> Result<Value, serde_json::Error> {
    fn walk(
        value: Value,
        owners: Owners<'_>,
        depth: usize,
        revision: bool,
        in_payload: bool,
        diff_pending: Option<RevisionPath>,
    ) -> Result<Value, serde_json::Error> {
        match value {
            Value::Number(number) => {
                if let Some(error) = float_domain_error(&number, revision) {
                    return Err(error);
                }
                let respelled = revision
                    .then(|| respell_endpoint(&Value::Number(number.clone())))
                    .flatten();
                Ok(respelled.unwrap_or(Value::Number(number)))
            }
            // An array element shares its array's path: positional indexes
            // are not wire members. Only a direct object element of the
            // operations array is an operation; a nested array keeps the
            // generic bound.
            Value::Array(items) => items
                .into_iter()
                .map(|item| {
                    let owners = if owners.patch_operations && item.is_object() {
                        owners
                    } else {
                        Owners {
                            patch_operations: false,
                            ..owners
                        }
                    };
                    walk(item, owners, depth, false, false, None)
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array),
            Value::Object(members) => {
                // A diff operation at `/revision` may carry the target
                // endpoint as its value; that one member is revision-owned,
                // every other patch value keeps the generic bound.
                let endpoint_value = owners.patch_operations
                    && members
                        .get("op")
                        .and_then(Value::as_str)
                        .is_some_and(|op| matches!(op, "add" | "replace"))
                    && members.get("path").and_then(Value::as_str) == Some("/revision")
                    && members.get("value").is_some_and(is_endpoint_value);
                let mut walked = Vec::with_capacity(members.len());
                for (key, member) in members {
                    if endpoint_value && key == "value" {
                        let member = walk(
                            member,
                            Owners {
                                paths: &[],
                                extra: &[],
                                served: &[],
                                patch_operations: false,
                            },
                            depth + 1,
                            true,
                            false,
                            None,
                        )?;
                        walked.push((key, member));
                        continue;
                    }
                    // Carry only the paths whose prefix already matched, so a
                    // sibling path never supplies this member's component.
                    let mut continuations: Vec<RevisionPath> = Vec::new();
                    let mut served_continuations: Vec<RevisionPath> = Vec::new();
                    let mut terminal = false;
                    for path in owners.paths.iter().chain(owners.extra.iter()) {
                        if !matches!(path.get(depth), Some(component) if *component == key.as_str())
                        {
                            continue;
                        }
                        if path.len() == depth + 1 {
                            terminal = true;
                        } else {
                            continuations.push(*path);
                        }
                    }
                    if let Some(index) = depth.checked_sub(SERVED_RESULT_DEPTH) {
                        // Served tails already entered the wrapper: match
                        // them by prefix like the root set.
                        for path in owners.served {
                            if !matches!(path.get(index), Some(component) if *component == key.as_str())
                            {
                                continue;
                            }
                            if path.len() == index + 1 {
                                terminal = true;
                            } else {
                                served_continuations.push(*path);
                            }
                        }
                    }
                    // The wrapper is entered only on its own spine
                    // (`payload.result`), so a sibling member under `payload`
                    // owns no served path.
                    let payload_entry = depth == 0 && key == "payload";
                    let spine = payload_entry || (in_payload && key == SERVED_RESULT_MEMBER);
                    let child_served: &[RevisionPath] = if spine {
                        owners.served
                    } else {
                        &served_continuations
                    };
                    // Only a member reached through the complete matched
                    // `payload` / `result` prefix owns the operations array;
                    // an unrelated member of the same name does not.
                    let (operations_entry, diff_next) = match diff_pending {
                        Some(path) if path.first() == Some(&key.as_str()) => {
                            (path.len() == 1, Some(&path[1..]))
                        }
                        _ => (false, None),
                    };
                    // A member no path owns keeps no path state, but its own
                    // subtree still faces the endpoint refusal.
                    // Only the operations array itself admits the D17 patch
                    // exception; any other member type keeps the generic
                    // bound.
                    let member = if operations_entry && member.is_array() {
                        walk(
                            member,
                            Owners {
                                paths: &[],
                                extra: &[],
                                served: &[],
                                patch_operations: true,
                            },
                            depth + 1,
                            false,
                            false,
                            None,
                        )?
                    } else if terminal {
                        walk(
                            member,
                            Owners {
                                paths: &[],
                                extra: &[],
                                served: &[],
                                patch_operations: false,
                            },
                            depth + 1,
                            true,
                            false,
                            None,
                        )?
                    } else {
                        walk(
                            member,
                            Owners {
                                paths: &continuations,
                                extra: &[],
                                served: child_served,
                                patch_operations: false,
                            },
                            depth + 1,
                            false,
                            payload_entry,
                            diff_next,
                        )?
                    };
                    walked.push((key, member));
                }
                Ok(Value::Object(walked.into_iter().collect()))
            }
            other => Ok(other),
        }
    }
    walk(
        value,
        Owners {
            paths,
            extra,
            served,
            patch_operations: false,
        },
        0,
        false,
        false,
        diff_operations,
    )
}

/// JCS-canonical UTF-8 bytes with the `±2^53` revision endpoint re-spelling
/// at the signed object's owning paths: `serde_json::to_value` (so typed
/// signed objects and opaque payloads share one path) → [`respell_paths`] →
/// `serde_jcs::to_vec`. A request or session envelope carries its own owner
/// set; a response needs the request op that produced it
/// ([`canonical_bytes_with_op`]). Production signing always names the op
/// (requests carry theirs inside the signed object), so the no-op form is
/// test-facing.
#[cfg(test)]
pub(crate) fn canonical_bytes<T>(value: &T) -> Result<Vec<u8>, serde_json::Error>
where
    T: Serialize + ?Sized,
{
    canonical_bytes_with_op(value, None)
}

/// [`canonical_bytes`] with the request op that produced a response envelope
/// (ignored when the signed object carries its own `op`).
pub(crate) fn canonical_bytes_with_op<T>(
    value: &T,
    response_op: Option<&str>,
) -> Result<Vec<u8>, serde_json::Error>
where
    T: Serialize + ?Sized,
{
    let signed = serde_json::to_value(value)?;
    let (paths, extra, served) = revision_paths(&signed, response_op);
    // A diff response's `/revision` patch value may be the requested target
    // endpoint (owner decision D17), in either numeric spelling; every other
    // response op owns no such exception. The operations array is admitted
    // only in the form that carries the endpoint target (bare `payload` or
    // the reverse-invoke success wrapper `payload.result`).
    let diff_operations = (response_op == Some("history.revisions.diff"))
        .then(|| diff_endpoint_operations(&signed))
        .flatten();
    serde_jcs::to_vec(&respell_paths_with(
        signed,
        paths,
        &extra,
        &served,
        diff_operations,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The inclusive `2^53` endpoint both stacks represent exactly.
    const ENDPOINT: u64 = 9_007_199_254_740_992;

    fn signed(value: &Value, response_op: Option<&str>) -> Result<Vec<u8>, serde_json::Error> {
        canonical_bytes_with_op(value, response_op)
    }

    /// Behavioral request ownership: signing a list request owns no revision
    /// member, while a diff request owns both endpoints — and only those.
    #[test]
    fn history_read_requests_own_only_their_frozen_revisions() {
        assert!(signed(
            &json!({
                "op": "history.revisions.list",
                "payload": {"entity_kind": "knowledge_entry", "entity_id": "ke_1", "limit": 3},
            }),
            None,
        )
        .is_ok());

        let diff = |payload: Value| {
            signed(
                &json!({"op": "history.revisions.diff", "payload": payload}),
                None,
            )
        };
        assert!(diff(json!({
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_1",
            "from_revision": ENDPOINT,
            "to_revision": ENDPOINT,
        }))
        .is_ok());
        // A non-owning member at the same endpoint keeps the generic bound.
        assert!(diff(json!({
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_1",
            "from_revision": 1,
            "to_revision": 2,
            "note": ENDPOINT,
        }))
        .is_err());
        // The first integer past the endpoint has no canonical identity.
        assert!(diff(json!({
            "entity_kind": "knowledge_entry",
            "entity_id": "ke_1",
            "from_revision": ENDPOINT + 1,
            "to_revision": ENDPOINT + 1,
        }))
        .is_err());
        // The list request owns nothing, so the endpoint refuses there.
        assert!(signed(
            &json!({
                "op": "history.revisions.list",
                "payload": {
                    "entity_kind": "knowledge_entry",
                    "entity_id": "ke_1",
                    "extensions": {"product": {"position": ENDPOINT}},
                },
            }),
            None,
        )
        .is_err());
    }

    /// Behavioral success ownership: list entry revisions and the floor are
    /// revisions (arrays transparent), diff owns both endpoints, and a patch
    /// `value` stays outside the revision domain.
    #[test]
    fn history_read_success_owns_the_frozen_revisions() {
        assert!(signed(
            &json!({
                "payload": {
                    "revisions": [{"revision": ENDPOINT}, {"revision": ENDPOINT}],
                    "floor_revision": ENDPOINT,
                },
            }),
            Some("history.revisions.list"),
        )
        .is_ok());
        assert!(signed(
            &json!({
                "payload": {"from_revision": ENDPOINT, "to_revision": ENDPOINT, "operations": []},
            }),
            Some("history.revisions.diff"),
        )
        .is_ok());
        // Owner decision D17: the complete stored-entity diff carries the
        // endpoint at `/revision` only.
        assert!(signed(
            &json!({
                "payload": {
                    "from_revision": ENDPOINT - 1,
                    "to_revision": ENDPOINT,
                    "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT}],
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_ok());
        // frozen §4: the reverse-invoke success wrapper `payload.result`
        // owns the same `/revision` endpoint patch value.
        assert!(signed(
            &json!({
                "payload": {
                    "result": {
                        "from_revision": ENDPOINT - 1,
                        "to_revision": ENDPOINT,
                        "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT}],
                    },
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_ok());
        // Only the complete `payload` / `result` prefix owns the operations
        // array: an unrelated member of that name keeps the generic bound.
        assert!(signed(
            &json!({
                "payload": {"to_revision": ENDPOINT, "operations": []},
                "shadow": {
                    "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT}],
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        assert!(signed(
            &json!({
                "payload": {
                    "result": {
                        "to_revision": ENDPOINT,
                        "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT}],
                    },
                    "shadow": {
                        "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT}],
                    },
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        // D17 owns only direct object elements of the operations array: a
        // non-array `operations` member and a nested array keep the generic
        // bound.
        assert!(signed(
            &json!({
                "payload": {
                    "to_revision": ENDPOINT,
                    "operations": {"op": "replace", "path": "/revision", "value": ENDPOINT},
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        assert!(signed(
            &json!({
                "payload": {
                    "to_revision": ENDPOINT,
                    "operations": [[{"op": "replace", "path": "/revision", "value": ENDPOINT}]],
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        // The wrapped form shares that refusal.
        assert!(signed(
            &json!({
                "payload": {
                    "result": {
                        "to_revision": ENDPOINT,
                        "operations": {"op": "replace", "path": "/revision", "value": ENDPOINT},
                    },
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        assert!(signed(
            &json!({
                "payload": {
                    "result": {
                        "to_revision": ENDPOINT,
                        "operations": [[{"op": "replace", "path": "/revision", "value": ENDPOINT}]],
                    },
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        // The endpoint target in one form never admits the other form's
        // operations: a bare target does not own a wrapped operations array.
        assert!(signed(
            &json!({
                "payload": {
                    "to_revision": ENDPOINT,
                    "result": {
                        "from_revision": 1,
                        "to_revision": ENDPOINT,
                        "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT}],
                    },
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        // A wrapped non-endpoint target keeps the generic bound.
        assert!(signed(
            &json!({
                "payload": {
                    "result": {
                        "from_revision": 1,
                        "to_revision": 2,
                        "operations": [{"op": "add", "path": "/revision", "value": ENDPOINT}],
                    },
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        // QC2-05: an integral-float spelling of the target is the same
        // endpoint — its canonical bytes must match the integer spelling.
        let endpoint_float = ENDPOINT as f64;
        let float_bytes = signed(
            &json!({
                "payload": {
                    "from_revision": ENDPOINT - 1,
                    "to_revision": endpoint_float,
                    "operations": [{"op": "replace", "path": "/revision", "value": endpoint_float}],
                },
            }),
            Some("history.revisions.diff"),
        )
        .expect("a float-spelled endpoint signs");
        let integer_bytes = signed(
            &json!({
                "payload": {
                    "from_revision": ENDPOINT - 1,
                    "to_revision": ENDPOINT,
                    "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT}],
                },
            }),
            Some("history.revisions.diff"),
        )
        .expect("the integer endpoint signs");
        assert_eq!(float_bytes, integer_bytes);
        // An exact integer token above the endpoint stays refused.
        assert!(signed(
            &json!({
                "payload": {
                    "from_revision": ENDPOINT,
                    "to_revision": ENDPOINT,
                    "operations": [{"op": "replace", "path": "/revision", "value": ENDPOINT + 1}],
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        assert!(signed(
            &json!({
                "payload": {
                    "from_revision": ENDPOINT - 1,
                    "to_revision": ENDPOINT,
                    "operations": [{"op": "replace", "path": "/other", "value": ENDPOINT}],
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
        // A patch value is opaque: the endpoint is out of the generic domain.
        assert!(signed(
            &json!({
                "payload": {
                    "from_revision": 1,
                    "to_revision": 2,
                    "operations": [{"op": "add", "path": "/a", "value": ENDPOINT}],
                },
            }),
            Some("history.revisions.diff"),
        )
        .is_err());
    }

    /// A `HISTORY_TRUNCATED` floor owns the endpoint only for the three
    /// history reads and only under that code, in both error forms.
    #[test]
    fn history_truncated_error_owns_the_floor_only_for_history_reads() {
        let served = json!({
            "payload": {"error": {"code": "HISTORY_TRUNCATED", "details": {"floor_revision": ENDPOINT}}},
        });
        let transport = json!({
            "error": {"code": "HISTORY_TRUNCATED", "details": {"floor_revision": ENDPOINT}},
        });
        for op in [
            "history.revisions.get",
            "history.revisions.list",
            "history.revisions.diff",
        ] {
            assert!(signed(&served, Some(op)).is_ok(), "served {op}");
            assert!(signed(&transport, Some(op)).is_ok(), "transport {op}");
        }
        for op in [
            Some("history.revisions.prune"),
            Some("memory.recall"),
            None,
        ] {
            assert!(signed(&served, op).is_err(), "served {op:?}");
            assert!(signed(&transport, op).is_err(), "transport {op:?}");
        }
        // Another refusal code keeps the generic bound.
        for error in [
            json!({"payload": {"error": {"code": "HISTORY_NOT_RETAINED", "details": {"floor_revision": ENDPOINT}}}}),
            json!({"error": {"code": "HISTORY_NOT_RETAINED", "details": {"floor_revision": ENDPOINT}}}),
        ] {
            assert!(signed(&error, Some("history.revisions.list")).is_err());
        }
        // Another detail member under the owning code is not a revision.
        assert!(signed(
            &json!({
                "payload": {
                    "error": {"code": "HISTORY_TRUNCATED", "details": {"other_revision": ENDPOINT}},
                },
            }),
            Some("history.revisions.list"),
        )
        .is_err());
    }

    /// Behavioral assemble ownership: the request owns each exclusion pair's
    /// `revision` (arrays transparent), the success owns every packet entry's
    /// injected `revision`, and the reverse-invoke wrapper applies the same
    /// response paths. Every other member keeps the generic endpoint bound.
    #[test]
    fn assemble_owns_the_exclusion_pair_and_entry_revisions() {
        assert!(signed(
            &json!({
                "op": "assemble",
                "payload": {
                    "scope": {"scope_id": "s"},
                    "exclude_injected": [
                        {"entry_id": "e", "revision": ENDPOINT},
                        {"entry_id": "e2", "revision": 0},
                    ],
                },
            }),
            None,
        )
        .is_ok());
        // A non-owning member at the endpoint keeps the generic bound.
        assert!(signed(
            &json!({
                "op": "assemble",
                "payload": {
                    "scope": {"scope_id": "s"},
                    "exclude_injected": [{"entry_id": "e", "revision": 1}],
                    "max_entries": ENDPOINT,
                },
            }),
            None,
        )
        .is_err());
        // The first integer past the endpoint has no canonical identity.
        assert!(signed(
            &json!({
                "op": "assemble",
                "payload": {
                    "scope": {"scope_id": "s"},
                    "exclude_injected": [{"entry_id": "e", "revision": ENDPOINT + 1}],
                },
            }),
            None,
        )
        .is_err());

        let success = json!({
            "payload": {
                "packet": {
                    "entries": [{"revision": ENDPOINT}, {"revision": 2}],
                },
            },
        });
        assert!(signed(&success, Some("assemble")).is_ok());
        assert!(signed(
            &json!({"payload": {"result": {"packet": {"entries": [{"revision": ENDPOINT}]}}}}),
            Some("assemble"),
        )
        .is_ok());
        // Outside the owned entry path the endpoint still refuses.
        assert!(signed(
            &json!({
                "payload": {"packet": {"entries": [{"revision": 1}], "note": ENDPOINT}},
            }),
            Some("assemble"),
        )
        .is_err());
        // Another op never owns the assemble path.
        assert!(signed(&success, Some("check")).is_err());
    }

    #[test]
    fn views_own_outline_revision_and_byte_accounting_paths() {
        let handle = json!({
            "revision": ENDPOINT,
            "byte_size": ENDPOINT,
            "byte_range": {"start": 0, "end": ENDPOINT},
        });
        // Zero-length range at the endpoint: only the `start` path admits it,
        // so deleting that path would leave this case red.
        let zero_length = json!({
            "revision": ENDPOINT,
            "byte_size": 0,
            "byte_range": {"start": ENDPOINT, "end": ENDPOINT},
        });
        // Assemble composes one handle per section on each served entry.
        assert!(signed(
            &json!({
                "payload": {"packet": {"entries": [
                    {"revision": 1, "outline": [handle.clone(), zero_length.clone()]},
                ]}},
            }),
            Some("assemble"),
        )
        .is_ok());
        // Bare get/list views own the same members at the payload root; a
        // list response is a bare array.
        assert!(signed(
            &json!({
                "payload": [
                    {"revision": 1, "outline": [handle.clone(), zero_length.clone()]},
                ],
            }),
            Some("port.scope.list_knowledge_entries"),
        )
        .is_ok());
        assert!(signed(
            &json!({
                "payload": {"revision": 1, "outline": [zero_length.clone()]},
            }),
            Some("port.knowledge.get"),
        )
        .is_ok());
        // Outside the outline path the endpoint still refuses.
        assert!(signed(
            &json!({
                "payload": {"packet": {"entries": [{"revision": 1, "note": ENDPOINT}]}},
            }),
            Some("assemble"),
        )
        .is_err());
    }
}
