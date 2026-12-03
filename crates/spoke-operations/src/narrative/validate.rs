//! Pack-aware narrative module validator.
//!
//! Mirrors `validateNarrativeModule` (TypeScript): partitions each Pack
//! container's keys, selects the stored Pack version on a declaring host and
//! validates structured slot items plus their same-slot lineage. Legacy and
//! opted-out containers are preserved without version, reserved-metadata or
//! slot validation. No manifest, router, storage or current-view selection is
//! involved.

use crate::narrative::open_loop::{validate_open_loop, validate_open_loop_items};
use crate::narrative::packs::{
    DYADIC_RESERVED_METADATA, NARRATIVE_PACK_IDS, NARRATIVE_PACK_INVENTORY,
    PARTICIPANT_RESERVED_METADATA, SHARED_RESERVED_METADATA,
};
use crate::narrative::slot_item::{
    join_member, render_member, validate_slot_item, validate_slot_items, NarrativeModule,
    NarrativePackId, SlotItemScope,
};
use crate::result::{spoke_ok, spoke_reject, SpokeReject, SpokeRejectCode, SpokeResult};
use serde_json::{json, Map, Value};
use spoke_schemas::integers::SCHEMA_VERSION_MAX;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Every Pack the host serves, keyed by the contract's three Pack ids. A host
/// must state each one and nothing else, matching the TypeScript `Record`; an
/// empty array is the explicit opt-out for that Pack.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NarrativeDeclaredPacks {
    pub participant: Vec<u64>,
    pub dyadic: Vec<u64>,
    pub shared: Vec<u64>,
}

/// Caller-supplied validation context: the holder, the module namespace and the
/// integer Pack versions the host serves. An empty array means the host does
/// not declare that Pack.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct NarrativeValidationContext {
    pub holder_entry_id: String,
    pub module: NarrativeModule,
    pub declared_packs: NarrativeDeclaredPacks,
}

/// Reported key partition of one Pack container.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NarrativeContainerPartition {
    pub container: String,
    pub recognized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pack_version: Option<u64>,
    pub known_slots: Vec<String>,
    pub reserved_metadata: Vec<String>,
    pub extension_slots: Vec<String>,
}

/// Reported partition of one module value.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NarrativeModulePartition {
    pub module: NarrativeModule,
    pub pack: NarrativePackId,
    pub containers: Vec<NarrativeContainerPartition>,
}

/// Settled nine mental-field order (`specs/pack-validation.md` § Result).
const MENTAL_FIELDS: [&str; 9] = [
    "identity",
    "beliefs",
    "attention",
    "goals",
    "intentions",
    "emotions",
    "dispositions",
    "norms",
    "constraints",
];

/// Participant reserved open-string metadata members beyond `pack_version`.
const PARTICIPANT_RESERVED_STRINGS: [&str; 2] = ["psychometric_profile", "velocity_tier"];

fn pack_of(module: NarrativeModule) -> NarrativePackId {
    match module {
        NarrativeModule::Mental => NarrativePackId::Participant,
        NarrativeModule::Relational => NarrativePackId::Dyadic,
        NarrativeModule::Shared => NarrativePackId::Shared,
    }
}

fn reserved_metadata(pack: NarrativePackId) -> &'static [&'static str] {
    match pack {
        NarrativePackId::Participant => &PARTICIPANT_RESERVED_METADATA,
        NarrativePackId::Dyadic => &DYADIC_RESERVED_METADATA,
        NarrativePackId::Shared => &SHARED_RESERVED_METADATA,
    }
}

/// Served version 2 and later validate the two owning open-loop slots with the
/// OpenLoop record rules; version 1 and every other slot keep M1 behavior.
fn uses_open_loop_validator(module: NarrativeModule, slot: &str, version: u64) -> bool {
    version >= 2
        && ((module == NarrativeModule::Relational && slot == "relationship.open_loop")
            || (module == NarrativeModule::Shared && slot == "storyworld.open_loop"))
}

/// Member names order by UTF-16 code units, matching `Object.keys().sort()`.
fn sorted_keys(map: &Map<String, Value>) -> Vec<&String> {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
    keys
}

/// The existing `schema_version` gate: a safe integer of at least 1. An
/// integral float spelling (`1.0`) names the same wire number, as JavaScript
/// has one number type.
fn schema_version(value: &Value) -> Option<u64> {
    let number = value.as_number()?;
    if let Some(integer) = number.as_u64() {
        return (integer >= 1 && integer <= SCHEMA_VERSION_MAX).then_some(integer);
    }
    let float = number.as_f64()?;
    if float.fract() != 0.0 || !(1.0..=SCHEMA_VERSION_MAX as f64).contains(&float) {
        return None;
    }
    Some(float as u64)
}

struct ContainerEntry<'a> {
    container: &'static str,
    value: &'a Map<String, Value>,
    known: &'a [String],
}

struct LineageItem<'a> {
    item: &'a Map<String, Value>,
    path: String,
}

/// Validates one narrative module value against the caller's declared Packs.
///
/// Partitions each container's keys, selects the stored Pack version on a
/// declaring host and validates structured slot items plus their same-slot
/// lineage. Legacy and opted-out containers are preserved without version,
/// reserved-metadata or slot validation. No manifest, router, storage or
/// current-view selection is involved.
pub fn validate_narrative_module(
    value: &Value,
    context: &NarrativeValidationContext,
) -> SpokeResult<NarrativeModulePartition> {
    let pack = pack_of(context.module);
    let mut entries: Vec<ContainerEntry<'_>> = Vec::new();

    if let Some(object) = value.as_object() {
        if context.module == NarrativeModule::Mental {
            for field in MENTAL_FIELDS {
                let Some(field_value) = object.get(field).and_then(Value::as_object) else {
                    continue;
                };
                let known = NARRATIVE_PACK_INVENTORY
                    .mental
                    .slots(field)
                    .expect("mental field inventory");
                entries.push(ContainerEntry {
                    container: field,
                    value: field_value,
                    known,
                });
            }
        } else {
            let known = match context.module {
                NarrativeModule::Relational => &NARRATIVE_PACK_INVENTORY.dyadic,
                _ => &NARRATIVE_PACK_INVENTORY.shared,
            };
            entries.push(ContainerEntry {
                container: "",
                value: object,
                known,
            });
        }
    }

    let mut containers = Vec::with_capacity(entries.len());
    for entry in &entries {
        match validate_container(entry, context, pack) {
            SpokeResult::Ok(partition) => containers.push(partition),
            SpokeResult::Reject(reject) => return SpokeResult::Reject(reject),
        }
    }

    spoke_ok(NarrativeModulePartition {
        module: context.module,
        pack,
        containers,
    })
}

fn validate_container(
    entry: &ContainerEntry<'_>,
    context: &NarrativeValidationContext,
    pack: NarrativePackId,
) -> SpokeResult<NarrativeContainerPartition> {
    let keys = sorted_keys(entry.value);
    let reserved = reserved_metadata(pack);
    let known_slots: Vec<String> = keys
        .iter()
        .filter(|key| entry.known.contains(*key))
        .map(|key| (*key).clone())
        .collect();

    if known_slots.is_empty() {
        return spoke_ok(NarrativeContainerPartition {
            container: entry.container.to_string(),
            recognized: false,
            pack_version: None,
            known_slots: Vec::new(),
            reserved_metadata: Vec::new(),
            extension_slots: Vec::new(),
        });
    }

    let mut partition = NarrativeContainerPartition {
        container: entry.container.to_string(),
        recognized: true,
        pack_version: None,
        known_slots,
        reserved_metadata: keys
            .iter()
            .filter(|key| reserved.contains(&key.as_str()))
            .map(|key| (*key).clone())
            .collect(),
        extension_slots: keys
            .iter()
            .filter(|key| !entry.known.contains(*key) && !reserved.contains(&key.as_str()))
            .map(|key| (*key).clone())
            .collect(),
    };

    let declared: &[u64] = match pack {
        NarrativePackId::Participant => &context.declared_packs.participant,
        NarrativePackId::Dyadic => &context.declared_packs.dyadic,
        NarrativePackId::Shared => &context.declared_packs.shared,
    };
    if declared.is_empty() {
        return spoke_ok(partition);
    }

    let container_path = entry.container;
    let version_field = join_member(container_path, Some("pack_version"));
    let Some(stored_version) = entry.value.get("pack_version").and_then(schema_version) else {
        return invalid_pack_version(&version_field, pack);
    };
    if !declared.contains(&stored_version) {
        let mut details = Map::new();
        details.insert("reason".into(), json!("unsupported_pack_version"));
        details.insert("field".into(), json!(version_field));
        details.insert("pack".into(), json!(pack));
        details.insert("version".into(), json!(stored_version));
        return spoke_reject(
            SpokeRejectCode::InvalidInput,
            "Pack container version rejected: unsupported_pack_version",
            Some(details),
        );
    }
    partition.pack_version = Some(stored_version);

    if pack == NarrativePackId::Participant {
        for member in PARTICIPANT_RESERVED_STRINGS {
            if let Some(value) = entry.value.get(member) {
                if !value.as_str().is_some_and(|value| !value.is_empty()) {
                    let mut details = Map::new();
                    details.insert("reason".into(), json!("invalid_reserved_metadata"));
                    details.insert(
                        "field".into(),
                        json!(join_member(container_path, Some(member))),
                    );
                    details.insert("pack".into(), json!(pack));
                    return spoke_reject(
                        SpokeRejectCode::InvalidInput,
                        "Pack container metadata rejected: invalid_reserved_metadata",
                        Some(details),
                    );
                }
            }
        }
    }

    let mut groups: Vec<Vec<LineageItem<'_>>> = Vec::new();
    for slot in &partition.known_slots {
        let Some(slot_value) = entry.value.get(slot) else {
            continue;
        };
        if slot_value.is_string() {
            continue;
        }
        let slot_path = join_member(container_path, Some(&render_member(slot)));
        let scope = SlotItemScope {
            holder_entry_id: context.holder_entry_id.clone(),
            module: context.module,
            slot: slot.clone(),
        };
        let open_loop = uses_open_loop_validator(context.module, slot, stored_version);
        if let Some(items) = slot_value.as_array() {
            let result = if open_loop {
                validate_open_loop_items(slot_value, &scope)
            } else {
                validate_slot_items(slot_value, &scope)
            };
            if let SpokeResult::Reject(reject) = result {
                return SpokeResult::Reject(reject_under_slot(reject, &slot_path));
            }
            groups.push(
                items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| LineageItem {
                        item: item.as_object().expect("validated slot item"),
                        path: format!("{slot_path}[{index}]"),
                    })
                    .collect(),
            );
        } else if slot_value.is_object() {
            let result = if open_loop {
                validate_open_loop(slot_value, &scope)
            } else {
                validate_slot_item(slot_value, &scope)
            };
            if let SpokeResult::Reject(reject) = result {
                return SpokeResult::Reject(reject_under_slot(reject, &slot_path));
            }
            groups.push(vec![LineageItem {
                item: slot_value.as_object().expect("validated slot item"),
                path: slot_path,
            }]);
        } else {
            let mut details = Map::new();
            details.insert("reason".into(), json!("invalid_slot_item"));
            details.insert("field".into(), json!(slot_path));
            return spoke_reject(
                SpokeRejectCode::InvalidInput,
                "Pack container slot rejected: invalid_slot_item",
                Some(details),
            );
        }
    }

    for group in &groups {
        if let SpokeResult::Reject(reject) = validate_lineage(group) {
            return SpokeResult::Reject(reject);
        }
    }

    spoke_ok(partition)
}

fn invalid_pack_version<T>(field: &str, pack: NarrativePackId) -> SpokeResult<T> {
    let mut details = Map::new();
    details.insert("reason".into(), json!("invalid_pack_version"));
    details.insert("field".into(), json!(field));
    details.insert("pack".into(), json!(pack));
    spoke_reject(
        SpokeRejectCode::InvalidInput,
        "Pack container version rejected: invalid_pack_version",
        Some(details),
    )
}

/// Keeps an item rejection's reason and reason-specific details, reporting its
/// item-relative field under the container path.
fn reject_under_slot(reject: SpokeReject, slot_path: &str) -> SpokeReject {
    let mut details = reject.details.unwrap_or_default();
    let field = match details.get("field").and_then(Value::as_str) {
        Some(item_field) => join_member(slot_path, Some(item_field)),
        None => slot_path.to_string(),
    };
    details.insert("field".into(), json!(field));
    SpokeReject {
        code: reject.code,
        message: reject.message,
        details: Some(details),
    }
}

/// Same-slot lineage: every `supersedes_item_key` names another item of the
/// slot, no item supersedes itself, and no walk returns to an item on its own
/// path. Multiple successors stay valid and nothing selects a current view.
/// A cycle is reported at the item where its walk started.
fn validate_lineage(items: &[LineageItem<'_>]) -> SpokeResult<()> {
    let by_key: HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            (
                entry.item["item_key"].as_str().expect("validated item_key"),
                index,
            )
        })
        .collect();

    for start in 0..items.len() {
        let mut walked: HashSet<usize> = HashSet::new();
        let mut current = start;
        loop {
            if !walked.insert(current) {
                let start_item = &items[start];
                return SpokeResult::Reject(reject_lineage(
                    &start_item.path,
                    start_item.item["item_key"]
                        .as_str()
                        .expect("validated item_key"),
                ));
            }
            let Some(reference) = items[current].item.get("supersedes_item_key") else {
                break;
            };
            let reference = reference.as_str().expect("validated supersedes_item_key");
            match by_key.get(reference) {
                Some(&predecessor) if predecessor != current => current = predecessor,
                _ => {
                    return SpokeResult::Reject(reject_lineage(&items[current].path, reference));
                }
            }
        }
    }
    spoke_ok(())
}

fn reject_lineage(item_path: &str, item_key: &str) -> SpokeReject {
    let mut details = Map::new();
    details.insert("reason".into(), json!("invalid_lineage"));
    details.insert(
        "field".into(),
        json!(join_member(item_path, Some("supersedes_item_key"))),
    );
    details.insert("item_key".into(), json!(item_key));
    SpokeReject {
        code: SpokeRejectCode::InvalidInput,
        message: "Pack container lineage rejected: invalid_lineage".to_string(),
        details: Some(details),
    }
}

/// Ordered `(pack, version)` pairs a KnowledgeEntry's containers require.
pub type NarrativePackRequirement = Vec<(NarrativePackId, u64)>;

/// Mirrors `validate_container`'s recognition: at least one known slot key.
fn is_recognized_container(container: &Map<String, Value>, known: &[String]) -> bool {
    container.keys().any(|key| known.iter().any(|slot| slot == key))
}

/// Derives the requirement a selection payload's `entry` imposes: one pair per
/// recognized container whose stored `pack_version` passes the schema-version
/// gate, deduplicated in frozen Pack order with versions ascending. A
/// non-object `entry` or one carrying no recognized container yields no pairs.
pub fn narrative_pack_requirement(entry: &Value) -> NarrativePackRequirement {
    let Some(modules) = entry.get("modules").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut collected: [BTreeSet<u64>; 3] = Default::default();
    let mut contribute = |container: &Map<String, Value>, known: &[String], index: usize| {
        if is_recognized_container(container, known) {
            if let Some(version) = container.get("pack_version").and_then(schema_version) {
                collected[index].insert(version);
            }
        }
    };

    if let Some(mental) = modules.get("mental").and_then(Value::as_object) {
        for field in MENTAL_FIELDS {
            let Some(container) = mental.get(field).and_then(Value::as_object) else {
                continue;
            };
            let known = NARRATIVE_PACK_INVENTORY
                .mental
                .slots(field)
                .expect("mental field inventory");
            contribute(container, known, 0);
        }
    }
    for (member, index) in [("relational", 1), ("shared", 2)] {
        let Some(container) = modules.get(member).and_then(Value::as_object) else {
            continue;
        };
        let known = if index == 1 {
            &NARRATIVE_PACK_INVENTORY.dyadic
        } else {
            &NARRATIVE_PACK_INVENTORY.shared
        };
        contribute(container, known, index);
    }

    let mut requirement = Vec::new();
    for (pack, versions) in NARRATIVE_PACK_IDS.into_iter().zip(collected) {
        requirement.extend(versions.into_iter().map(|version| (pack, version)));
    }
    requirement
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn load_vectors(file: &str) -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/narrative")
            .join(file);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
    }

    fn context_of(vector: &Value) -> NarrativeValidationContext {
        serde_json::from_value(json!({
            "holder_entry_id": vector["holder_entry_id"],
            "module": vector["module"],
            "declared_packs": vector["declared_packs"],
        }))
        .expect("vector context")
    }

    #[test]
    fn context_requires_every_declared_pack_key() {
        let complete: NarrativeValidationContext = serde_json::from_value(json!({
            "holder_entry_id": "kb_tw_bo",
            "module": "relational",
            "declared_packs": { "participant": [], "dyadic": [], "shared": [] },
        }))
        .expect("all three Pack keys decode");
        assert!(complete.declared_packs.dyadic.is_empty());

        let missing: Result<NarrativeValidationContext, _> = serde_json::from_value(json!({
            "holder_entry_id": "kb_tw_bo",
            "module": "mental",
            "declared_packs": { "dyadic": [1], "shared": [1] },
        }));
        assert!(missing.is_err(), "an omitted Pack declaration must not decode");

        let extra: Result<NarrativeValidationContext, _> = serde_json::from_value(json!({
            "holder_entry_id": "kb_tw_bo",
            "module": "mental",
            "declared_packs": {
                "participant": [1],
                "dyadic": [1],
                "shared": [1],
                "product": [1],
            },
        }));
        assert!(extra.is_err(), "an unknown Pack key must not decode");
    }

    #[test]
    fn pack_validation_vectors_match_decisions_and_partitions() {
        let fixture = load_vectors("pack-validation-vectors.json");
        let vectors = fixture["vectors"].as_array().expect("vectors");
        for vector in vectors {
            let id = vector["id"].as_str().expect("vector id");
            let context = context_of(vector);
            let result = validate_narrative_module(&vector["input"], &context);
            let expected = &vector["expect"];

            if let Some(accept) = expected.get("accept") {
                let partition = match result {
                    SpokeResult::Ok(partition) => partition,
                    SpokeResult::Reject(reject) => {
                        panic!("vector {id} must accept, rejected: {reject:?}")
                    }
                };
                let expected_pack = match context.module {
                    NarrativeModule::Mental => NarrativePackId::Participant,
                    NarrativeModule::Relational => NarrativePackId::Dyadic,
                    NarrativeModule::Shared => NarrativePackId::Shared,
                };
                assert_eq!(partition.pack, expected_pack, "vector {id} pack");
                let actual = serde_json::to_value(&partition).expect("partition serializes");
                assert_eq!(
                    actual["containers"], accept["containers"],
                    "vector {id} partition"
                );
                assert_eq!(actual["module"], vector["module"], "vector {id} module");
                continue;
            }

            let expected = &expected["reject"];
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
            for key in ["pack", "version", "item_key"] {
                if let Some(value) = expected.get(key) {
                    expected_details.insert(key.to_owned(), value.clone());
                }
            }
            assert_eq!(
                reject.details.expect("reject details"),
                expected_details,
                "vector {id} reject details"
            );
        }
    }

    #[test]
    fn requirement_matches_every_routing_vector() {
        let fixture = load_vectors("module-packs-decision-vectors.json");
        let mut seen = 0;
        for vector in fixture["vectors"].as_array().expect("vectors") {
            if vector["family"] != "routing" {
                continue;
            }
            seen += 1;
            let id = vector["id"].as_str().expect("vector id");
            let actual: Vec<Value> = narrative_pack_requirement(&vector["payload"]["entry"])
                .into_iter()
                .map(|(pack, version)| json!([pack, version]))
                .collect();
            assert_eq!(
                json!(actual),
                vector["expect"]["requirement"],
                "vector {id} requirement"
            );
        }
        assert!(seen > 0, "routing vectors present");
    }
}
