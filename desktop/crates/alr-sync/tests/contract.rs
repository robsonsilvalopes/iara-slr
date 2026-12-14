//! Confere o contrato `sync-api/`: os schemas são JSON Schema 2020-12 válidos e se resolvem
//! entre si, os exemplos válidos passam e os inválidos falham, as referências do OpenAPI
//! existem e o manifesto `entities.json` bate com os schemas.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::{Registry, Resource};
use serde_json::{json, Value};

const BASE: &str = "https://sync-api.alr.invalid/v1/schemas/";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sync-api")
}

fn read(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Todos os schemas: (caminho relativo a `schemas/`, conteúdo).
fn schemas() -> Vec<(String, Value)> {
    let dir = root().join("schemas");
    let mut out = Vec::new();
    for sub in ["", "entities/"] {
        let mut files: Vec<_> = fs::read_dir(dir.join(sub))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        for path in files {
            let name = format!("{sub}{}", path.file_name().unwrap().to_string_lossy());
            out.push((name, read(&path)));
        }
    }
    out
}

fn validator(registry: &Registry<'_>, reference: &str) -> jsonschema::Validator {
    jsonschema::options()
        .offline()
        .with_registry(registry)
        .build(&json!({ "$ref": format!("{BASE}{reference}") }))
        .unwrap_or_else(|e| panic!("{reference}: {e}"))
}

fn pointer_exists(schemas: &[(String, Value)], reference: &str) -> bool {
    let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
    schemas
        .iter()
        .find(|(name, _)| name == file)
        .is_some_and(|(_, doc)| doc.pointer(pointer).is_some())
}

#[test]
fn schemas_are_valid_and_have_matching_ids() {
    for (name, schema) in schemas() {
        assert_eq!(
            schema["$id"],
            json!(format!("{BASE}{name}")),
            "$id de {name} não bate com o caminho"
        );
        assert!(
            jsonschema::meta::is_valid(&schema),
            "{name} não é um JSON Schema válido"
        );
    }
}

#[test]
fn examples_follow_the_schemas() {
    let all = schemas();
    let mut builder = Registry::new();
    for (name, schema) in &all {
        builder = builder
            .add(
                format!("{BASE}{name}"),
                Resource::from_contents(schema.clone()),
            )
            .unwrap();
    }
    let registry = builder.prepare().unwrap();

    let dir = root().join("examples");
    let index = read(&dir.join("index.json"));
    let mut listed = BTreeSet::new();
    for (group, should_pass) in [("valid", true), ("invalid", false)] {
        let entries = index[group].as_object().unwrap();
        assert!(!entries.is_empty());
        for (file, reference) in entries {
            listed.insert(file.clone());
            let reference = reference.as_str().unwrap();
            assert!(pointer_exists(&all, reference), "{reference} não existe");
            let instance = read(&dir.join(file));
            let validator = validator(&registry, reference);
            let errors: Vec<String> = validator
                .iter_errors(&instance)
                .map(|e| format!("{} em {}", e, e.instance_path()))
                .collect();
            if should_pass {
                assert!(
                    errors.is_empty(),
                    "{file} deveria passar:\n{}",
                    errors.join("\n")
                );
            } else {
                assert!(!errors.is_empty(), "{file} deveria falhar e passou");
            }
        }
    }

    // Todo exemplo no disco está no índice.
    for sub in ["", "invalid/"] {
        for entry in fs::read_dir(dir.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_file() && name != "index.json" {
                assert!(
                    listed.contains(&format!("{sub}{name}")),
                    "{sub}{name} fora do índice"
                );
            }
        }
    }
}

#[test]
fn openapi_references_exist() {
    let all = schemas();
    let text = fs::read_to_string(root().join("openapi.yaml")).unwrap();
    let mut count = 0;
    for piece in text.split("\"schemas/").skip(1) {
        let reference = piece.split('"').next().unwrap();
        assert!(
            pointer_exists(&all, reference),
            "openapi.yaml: schemas/{reference} não existe"
        );
        count += 1;
    }
    assert!(count > 20, "poucas referências encontradas ({count})");
}

#[test]
fn manifest_matches_entity_schemas() {
    let all = schemas();
    let manifest = read(&root().join("entities.json"));
    assert_eq!(manifest["schemaVersion"], json!(alr_sync::SCHEMA_VERSION));

    let entities = manifest["entities"].as_array().unwrap();
    let names: Vec<&str> = entities
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();

    // O enum de entidades do envelope é o mesmo do manifesto, na mesma ordem.
    let change = &all.iter().find(|(n, _)| n == "change.json").unwrap().1;
    let enum_names: Vec<&str> = change["$defs"]["entityName"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(names, enum_names);

    let files: BTreeSet<String> = all
        .iter()
        .filter_map(|(n, _)| n.strip_prefix("entities/").map(str::to_string))
        .collect();
    assert_eq!(
        files.len(),
        entities.len(),
        "schema de entidade sem manifesto"
    );

    for (i, entity) in entities.iter().enumerate() {
        let name = entity["name"].as_str().unwrap();
        assert_eq!(entity["order"], json!(i + 1), "{name}: ordem");
        let file = entity["schema"].as_str().unwrap();
        let schema = &all
            .iter()
            .find(|(n, _)| format!("schemas/{n}") == file)
            .unwrap_or_else(|| panic!("{file} não existe"))
            .1;
        let props = schema["properties"].as_object().unwrap();
        for required in schema["$defs"]["full"]["required"].as_array().unwrap() {
            assert!(
                props.contains_key(required.as_str().unwrap()),
                "{name}: obrigatório {required} sem propriedade"
            );
        }
        for local in entity["localOnly"].as_array().into_iter().flatten() {
            assert!(
                !props.contains_key(local.as_str().unwrap()),
                "{name}: {local} é local e não pode estar no contrato"
            );
        }
        for field in entity["notYetInDesktop"].as_array().into_iter().flatten() {
            assert!(
                props.contains_key(field.as_str().unwrap()),
                "{name}: {field} em notYetInDesktop sem propriedade"
            );
        }
    }
}
