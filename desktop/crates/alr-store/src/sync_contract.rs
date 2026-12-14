//! Confere o banco do desktop contra o contrato de sincronização (`sync-api/entities.json` e os
//! schemas das entidades): nomes das entidades na outbox e colunas de cada tabela.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{entity, Actor, ProjectStore};

/// Colunas de sincronização: viajam no envelope, não em `fields`.
const ENVELOPE: &[&str] = &[
    "uuid",
    "created_at",
    "updated_at",
    "updated_by",
    "deleted_at",
    "server_rev",
];

fn contract() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sync-api")
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn manifest() -> Vec<Value> {
    read(&contract().join("entities.json"))["entities"]
        .as_array()
        .unwrap()
        .clone()
}

fn strings(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn outbox_entity_names_are_the_contract_names() {
    let contract: BTreeSet<String> = manifest()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    let mut desktop: BTreeSet<String> = entity::ALL.iter().map(|e| e.name.to_string()).collect();
    desktop.insert("reviewer".into());
    assert_eq!(desktop, contract);

    for e in entity::ALL {
        let m = manifest()
            .into_iter()
            .find(|m| m["name"] == e.name)
            .unwrap();
        assert_eq!(m["desktopTable"], e.table, "{}: tabela", e.name);
    }
}

#[tokio::test]
async fn tables_have_the_contract_columns() {
    let dir = tempfile::tempdir().unwrap();
    let actor = Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: None,
    };
    let store = ProjectStore::create(dir.path(), "Contrato", actor)
        .await
        .unwrap();

    for m in manifest() {
        let name = m["name"].as_str().unwrap();
        let table = m["desktopTable"].as_str().unwrap();
        let schema = read(&contract().join(m["schema"].as_str().unwrap()));

        let renames = m["desktopColumns"].as_object().cloned().unwrap_or_default();
        let expected: BTreeSet<String> = schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(|k| {
                renames
                    .get(k)
                    .and_then(Value::as_str)
                    .unwrap_or(k)
                    .to_string()
            })
            .collect();

        let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM pragma_table_info('{table}')"
        )))
        .fetch_all(&store.pool)
        .await
        .unwrap();
        assert!(!columns.is_empty(), "{name}: tabela {table} não existe");
        let local = strings(&m["localOnly"]);
        let actual: BTreeSet<String> = columns
            .into_iter()
            .filter(|c| !ENVELOPE.contains(&c.as_str()) && !local.contains(c))
            .filter(|c| !(table == "project" && c == "id"))
            .collect();

        assert_eq!(
            actual, expected,
            "{name}: colunas do desktop (esquerda) e do contrato (direita) diferentes"
        );
    }
}

#[test]
fn sync_entities_follow_the_manifest() {
    let manifest = manifest();
    let names: Vec<&str> = manifest
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    let ours: Vec<&str> = crate::sync::ENTITIES.iter().map(|e| e.name).collect();
    assert_eq!(ours, names, "ordem das entidades");
    for (m, e) in manifest.iter().zip(crate::sync::ENTITIES) {
        assert_eq!(m["desktopTable"], e.table, "{}: tabela", e.name);
        let local: BTreeSet<String> = e.local_only.iter().map(|s| s.to_string()).collect();
        assert_eq!(strings(&m["localOnly"]), local, "{}: campos locais", e.name);
    }
}
