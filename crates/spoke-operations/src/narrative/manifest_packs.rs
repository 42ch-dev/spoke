//! Manifest → validator context adapter for Narrative Pack declarations.
//!
//! Mirrors `narrativePacksFromManifest` (TypeScript): refuses an
//! `extensions.<ns>.<key>` restatement of `module_packs` first, then maps the
//! optional member to the validator context's three declared version arrays.
//! Pure helper — no validator entry point reads a manifest.

use crate::narrative::validate::NarrativeDeclaredPacks;
use crate::result::{spoke_ok, spoke_reject, SpokeReject, SpokeRejectCode, SpokeResult};
use serde_json::{json, Map, Value};
use spoke_schemas::integers::SCHEMA_VERSION_MAX;
use spoke_schemas::HostCapabilityManifest;

/// Extension restatement shape: any integral JSON number, unbounded by the
/// top-level advertisement interval.
fn integral_number(value: &Value) -> bool {
    let Some(number) = value.as_number() else {
        return false;
    };
    if number.is_u64() || number.is_i64() {
        return true;
    }
    number
        .as_f64()
        .is_some_and(|float| float.fract() == 0.0)
}

/// A non-empty object keyed only by Pack ids whose values are integer arrays.
fn is_pack_declaration(value: &Value) -> bool {
    let Some(bag) = value.as_object() else {
        return false;
    };
    !bag.is_empty()
        && bag.iter().all(|(key, versions)| {
            matches!(key.as_str(), "participant" | "dyadic" | "shared")
                && versions.as_array().is_some_and(|items| {
                    items.iter().all(integral_number)
                })
        })
}

/// The first `extensions.<ns>.<key>` restatement. Namespaces and member keys
/// order by UTF-8 byte order — never JSON input order or a language default.
fn duplicate_module_packs(manifest: &HostCapabilityManifest) -> Option<SpokeReject> {
    let mut namespaces: Vec<(&str, &Map<String, Value>)> = manifest
        .extensions
        .iter()
        .map(|(namespace, bag)| (namespace.as_str(), bag))
        .collect();
    namespaces.sort_unstable_by_key(|(namespace, _)| *namespace);

    for (namespace, bag) in namespaces {
        let mut keys: Vec<&String> = bag.keys().collect();
        keys.sort_unstable();
        let Some(key) = keys
            .into_iter()
            .find(|key| is_pack_declaration(&bag[*key]))
        else {
            continue;
        };
        let mut details = Map::new();
        details.insert("reason".to_owned(), json!("duplicate_module_packs"));
        details.insert("field".to_owned(), json!("extensions"));
        details.insert("namespace".to_owned(), json!(namespace));
        details.insert("key".to_owned(), json!(key));
        return Some(SpokeReject {
            code: SpokeRejectCode::InvalidInput,
            message: "Host capability manifest rejected: duplicate_module_packs".to_owned(),
            details: Some(details),
        });
    }
    None
}

fn invalid_module_packs<T>(pack: &str) -> SpokeResult<T> {
    let mut details = Map::new();
    details.insert("reason".to_owned(), json!("invalid_module_packs"));
    details.insert("field".to_owned(), json!(format!("module_packs.{pack}")));
    spoke_reject(
        SpokeRejectCode::InvalidInput,
        "Host capability manifest rejected: invalid_module_packs",
        Some(details),
    )
}

/// Validates the advertised domain and converts with an explicit range check —
/// never an unchecked signed-to-unsigned cast.
fn checked_versions(versions: &[i64], pack: &'static str) -> Result<Vec<u64>, &'static str> {
    versions
        .iter()
        .map(|version| {
            u64::try_from(*version)
                .ok()
                .filter(|value| *value <= SCHEMA_VERSION_MAX)
                .ok_or(pack)
        })
        .collect()
}

/// Builds the validator context's `declared_packs` from the manifest's optional
/// `module_packs` member, refusing an `extensions` restatement of it first.
///
/// All three Pack keys are always present; an absent member or Pack maps to an
/// empty array (the explicit opt-out), and each array is copied exactly — same
/// order, same duplicates.
pub fn narrative_packs_from_manifest(
    manifest: &HostCapabilityManifest,
) -> SpokeResult<NarrativeDeclaredPacks> {
    if let Some(reject) = duplicate_module_packs(manifest) {
        return SpokeResult::Reject(reject);
    }

    let member = manifest.module_packs.as_ref();
    let participant = match checked_versions(
        member
            .and_then(|packs| packs.participant.as_deref())
            .unwrap_or_default(),
        "participant",
    ) {
        Ok(versions) => versions,
        Err(pack) => return invalid_module_packs(pack),
    };
    let dyadic = match checked_versions(
        member
            .and_then(|packs| packs.dyadic.as_deref())
            .unwrap_or_default(),
        "dyadic",
    ) {
        Ok(versions) => versions,
        Err(pack) => return invalid_module_packs(pack),
    };
    let shared = match checked_versions(
        member
            .and_then(|packs| packs.shared.as_deref())
            .unwrap_or_default(),
        "shared",
    ) {
        Ok(versions) => versions,
        Err(pack) => return invalid_module_packs(pack),
    };

    spoke_ok(NarrativeDeclaredPacks {
        participant,
        dyadic,
        shared,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn load_vectors() -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/narrative/module-packs-decision-vectors.json");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()))
    }

    fn manifest_of(vector: &Value) -> HostCapabilityManifest {
        let mut manifest = json!({
            "schema_version": 1,
            "host_id": "host_manifest_helper",
            "roles": ["data-store"],
            "capabilities": ["spoke-knowledge"],
            "namespaces": ["acme"],
            "extensions": vector.get("extensions").cloned().unwrap_or(json!({})),
        });
        if let Some(module_packs) = vector.get("module_packs") {
            manifest["module_packs"] = module_packs.clone();
        }
        serde_json::from_value(manifest).expect("manifest decodes")
    }

    fn declared_json(declared: NarrativeDeclaredPacks) -> Value {
        json!({
            "participant": declared.participant,
            "dyadic": declared.dyadic,
            "shared": declared.shared,
        })
    }

    #[test]
    fn adapter_vectors_map_to_declared_packs() {
        let fixture = load_vectors();
        let mut seen = 0;
        for vector in fixture["vectors"].as_array().expect("vectors") {
            if vector["family"] != "adapter" {
                continue;
            }
            seen += 1;
            let id = vector["id"].as_str().expect("vector id");
            match narrative_packs_from_manifest(&manifest_of(vector)) {
                SpokeResult::Ok(declared) => assert_eq!(
                    declared_json(declared),
                    vector["expect"]["declared_packs"],
                    "vector {id}"
                ),
                SpokeResult::Reject(reject) => {
                    panic!("vector {id} must map, rejected: {reject:?}")
                }
            }
        }
        assert!(seen > 0, "adapter vectors present");
    }

    #[test]
    fn no_duplication_vectors_decide_before_mapping() {
        let fixture = load_vectors();
        let mut seen = 0;
        for vector in fixture["vectors"].as_array().expect("vectors") {
            if vector["family"] != "no_duplication" {
                continue;
            }
            seen += 1;
            let id = vector["id"].as_str().expect("vector id");
            let expected = &vector["expect"];
            let result = narrative_packs_from_manifest(&manifest_of(vector));
            if expected.get("ok").is_some() {
                assert!(result.is_ok(), "vector {id} must accept");
                continue;
            }
            let SpokeResult::Reject(reject) = result else {
                panic!("vector {id} must reject");
            };
            assert_eq!(
                reject.code,
                SpokeRejectCode::InvalidInput,
                "vector {id} reject code"
            );
            assert_eq!(
                reject.details.as_ref(),
                expected["reject"].as_object(),
                "vector {id} reject details"
            );
        }
        assert!(seen > 0, "no_duplication vectors present");
    }

    #[test]
    fn negative_integer_extension_restatement_rejects() {
        let manifest: HostCapabilityManifest = serde_json::from_value(json!({
            "schema_version": 1,
            "host_id": "host_manifest_helper",
            "roles": ["data-store"],
            "capabilities": ["spoke-knowledge"],
            "namespaces": ["acme"],
            "extensions": { "acme": { "packs": { "participant": [-1] } } },
        }))
        .expect("manifest decodes");
        let SpokeResult::Reject(reject) = narrative_packs_from_manifest(&manifest) else {
            panic!("negative-integer extension restatement must reject");
        };
        let mut expected = Map::new();
        expected.insert("reason".to_owned(), json!("duplicate_module_packs"));
        expected.insert("field".to_owned(), json!("extensions"));
        expected.insert("namespace".to_owned(), json!("acme"));
        expected.insert("key".to_owned(), json!("packs"));
        assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
        assert_eq!(
            reject.message,
            "Host capability manifest rejected: duplicate_module_packs"
        );
        assert_eq!(reject.details, Some(expected));
    }

    #[test]
    fn out_of_domain_advertisements_fail_at_the_decode_boundary() {
        for invalid in [-1_i64, SCHEMA_VERSION_MAX as i64 + 1] {
            let decoded = serde_json::from_value::<HostCapabilityManifest>(json!({
                "schema_version": 1,
                "host_id": "host_manifest_helper",
                "roles": ["data-store"],
                "capabilities": ["spoke-knowledge"],
                "namespaces": ["acme"],
                "extensions": {},
                "module_packs": { "participant": [invalid] },
            }));
            assert!(
                decoded.is_err(),
                "advertisement {invalid} must fail the decode boundary"
            );
        }
    }

    #[test]
    fn programmatic_out_of_domain_advertisements_reject() {
        for invalid in [-1_i64, SCHEMA_VERSION_MAX as i64 + 1] {
            let mut manifest: HostCapabilityManifest = serde_json::from_value(json!({
                "schema_version": 1,
                "host_id": "host_manifest_helper",
                "roles": ["data-store"],
                "capabilities": ["spoke-knowledge"],
                "namespaces": ["acme"],
                "extensions": {},
                "module_packs": { "participant": [1] },
            }))
            .expect("valid manifest decodes");
            // Programmatic callers can bypass `serde`: the helper must still
            // refuse an out-of-domain advertisement it receives typed.
            manifest
                .module_packs
                .as_mut()
                .expect("member present")
                .participant = Some(vec![invalid]);
            let SpokeResult::Reject(reject) = narrative_packs_from_manifest(&manifest) else {
                panic!("advertisement {invalid} must reject");
            };
            let mut expected = Map::new();
            expected.insert("reason".to_owned(), json!("invalid_module_packs"));
            expected.insert("field".to_owned(), json!("module_packs.participant"));
            assert_eq!(reject.code, SpokeRejectCode::InvalidInput);
            assert_eq!(reject.details, Some(expected), "advertisement {invalid}");
        }
    }
}
