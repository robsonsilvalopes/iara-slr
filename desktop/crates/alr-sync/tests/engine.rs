//! The sync engine against a mock server that follows the contract: each push body is validated by
//! the JSON Schemas of `sync-api/`, and the responses follow the README's rules (field-by-field
//! merge, tombstones, cursor, chunked uploads).

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use alr_domain::planning::{NumberedInput, NumberedKind};
use alr_domain::studies::StudyInput;
use alr_store::{Actor, ProjectStore, Resolution, SyncMode, SyncPreferences};
use alr_sync::{clone_project, link_project, sync_project, Stage, SyncClient, TokenStore};
use jsonschema::{Registry, Resource};
use serde_json::{json, Map, Value};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const BASE: &str = "https://sync-api.alr.invalid/v1/schemas/";
const ACCOUNT_A: &str = "0190f0c2-0000-7000-8000-0000000000aa";

fn contract() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sync-api")
}

fn validator(reference: &str) -> jsonschema::Validator {
    let dir = contract().join("schemas");
    let mut builder = Registry::new();
    for sub in ["", "entities/"] {
        for entry in fs::read_dir(dir.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|x| x == "json") {
                let name = format!("{sub}{}", path.file_name().unwrap().to_string_lossy());
                let schema: Value =
                    serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
                builder = builder
                    .add(format!("{BASE}{name}"), Resource::from_contents(schema))
                    .unwrap();
            }
        }
    }
    let registry = builder.prepare().unwrap();
    jsonschema::options()
        .offline()
        .with_registry(&registry)
        .build(&json!({ "$ref": format!("{BASE}{reference}") }))
        .unwrap()
}

#[derive(Default)]
struct Server {
    rev: i64,
    records: BTreeMap<(String, String), Value>,
    batches: HashMap<String, Value>,
    files: HashMap<String, Vec<u8>>,
    uploads: HashMap<String, (String, u64, Vec<u8>)>,
    pushes: usize,
}

impl Server {
    fn next(&mut self) -> i64 {
        self.rev += 1;
        self.rev
    }

    fn put(
        &mut self,
        entity: &str,
        uuid: &str,
        fields: Map<String, Value>,
        by: &str,
        at: &str,
    ) -> i64 {
        let rev = self.next();
        let key = (entity.to_string(), uuid.to_string());
        let created = self
            .records
            .get(&key)
            .and_then(|r| r["createdAt"].as_str().map(str::to_string));
        self.records.insert(
            key,
            json!({"entity": entity, "uuid": uuid, "rev": rev,
                   "createdAt": created.unwrap_or_else(|| at.to_string()),
                   "updatedAt": at, "updatedBy": by, "deleted": false, "fields": fields}),
        );
        rev
    }

    fn push(&mut self, body: &Value) -> Value {
        let batch = body["batchId"].as_str().unwrap().to_string();
        if let Some(stored) = self.batches.get(&batch) {
            return stored.clone();
        }
        self.pushes += 1;
        let mut results = Vec::new();
        for c in body["changes"].as_array().unwrap() {
            let entity = c["entity"].as_str().unwrap();
            let uuid = c["uuid"].as_str().unwrap();
            let key = (entity.to_string(), uuid.to_string());
            let by = c["reviewerUuid"].as_str().unwrap();
            let at = c["changedAt"].as_str().unwrap();
            let fields = c["fields"].as_object().cloned().unwrap_or_default();
            let existing = self.records.get(&key).cloned();
            let result = match c["op"].as_str().unwrap() {
                "insert" => {
                    let rev = match existing {
                        Some(r)
                            if !matches!(entity, "project" | "reviewer")
                                || r["deleted"] == true =>
                        {
                            results
                                .push(json!({"entity": entity, "uuid": uuid, "status": "invalid",
                                "error": {"code": "alreadyExists"}}));
                            continue;
                        }
                        Some(r) => {
                            let mut merged = r["fields"].as_object().cloned().unwrap_or_default();
                            merged.extend(fields);
                            self.put(entity, uuid, merged, by, at)
                        }
                        None => self.put(entity, uuid, fields, by, at),
                    };
                    json!({"entity": entity, "uuid": uuid, "status": "accepted", "rev": rev})
                }
                "update" => {
                    let Some(r) = existing else {
                        results.push(json!({"entity": entity, "uuid": uuid, "status": "invalid",
                            "error": {"code": "unknownRecord"}}));
                        continue;
                    };
                    if r["deleted"] == true {
                        json!({"entity": entity, "uuid": uuid, "status": "conflict",
                            "conflict": {"kind": "deletedRemotely", "server": r}})
                    } else {
                        let mut current = r["fields"].as_object().cloned().unwrap_or_default();
                        let mut conflicted = Vec::new();
                        let mut applied = Vec::new();
                        for (f, v) in &fields {
                            let server = current.get(f).cloned().unwrap_or(Value::Null);
                            if server == c["base"][f] {
                                current.insert(f.clone(), v.clone());
                                applied.push(f.clone());
                            } else if &server != v {
                                conflicted.push(f.clone());
                            }
                        }
                        let rev = if applied.is_empty() {
                            None
                        } else {
                            Some(self.put(entity, uuid, current, by, at))
                        };
                        let server = self.records[&key].clone();
                        if conflicted.is_empty() {
                            json!({"entity": entity, "uuid": uuid, "status": "accepted",
                                "rev": rev.unwrap_or(server["rev"].as_i64().unwrap())})
                        } else {
                            let mut res = json!({"entity": entity, "uuid": uuid, "status": "conflict",
                                "applied": applied,
                                "conflict": {"kind": "fields", "fields": conflicted, "server": server}});
                            if let Some(rev) = rev {
                                res["rev"] = json!(rev);
                            }
                            res
                        }
                    }
                }
                _ => match existing {
                    None => json!({"entity": entity, "uuid": uuid, "status": "accepted"}),
                    Some(r) if r["deleted"] == true => {
                        json!({"entity": entity, "uuid": uuid, "status": "accepted"})
                    }
                    Some(r) if r["rev"] != c["baseRev"] => {
                        json!({"entity": entity, "uuid": uuid, "status": "conflict",
                            "conflict": {"kind": "editedRemotely", "server": r}})
                    }
                    Some(_) => {
                        let rev = self.next();
                        self.records.insert(
                            key,
                            json!({"entity": entity, "uuid": uuid, "rev": rev, "createdAt": at,
                                "updatedAt": at, "updatedBy": by, "deleted": true, "deletedAt": at}),
                        );
                        json!({"entity": entity, "uuid": uuid, "status": "accepted", "rev": rev})
                    }
                },
            };
            results.push(result);
        }
        let response = json!({"batchId": batch, "results": results});
        self.batches.insert(batch, response.clone());
        response
    }

    fn pull(&self, since: i64, limit: usize) -> Value {
        let mut changes: Vec<&Value> = self
            .records
            .values()
            .filter(|r| r["rev"].as_i64().unwrap() > since)
            .collect();
        changes.sort_by_key(|r| r["rev"].as_i64().unwrap());
        let has_more = changes.len() > limit;
        changes.truncate(limit);
        let cursor = changes.last().map_or(since, |r| r["rev"].as_i64().unwrap());
        json!({"changes": changes, "cursor": format!("r{cursor}"), "hasMore": has_more})
    }
}

fn param(req: &Request, name: &str) -> Option<String> {
    req.url
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

async fn fake_server() -> (MockServer, Arc<Mutex<Server>>) {
    let mock = MockServer::start().await;
    let state = Arc::new(Mutex::new(Server::default()));
    let push_schema = Arc::new(validator("api.json#/$defs/pushRequest"));
    let create_schema = Arc::new(validator("api.json#/$defs/createProject"));

    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(|_: &Request| {
            ResponseTemplate::new(200).set_body_json(json!({
                "access_token": "access", "refresh_token": "refresh-2", "expires_in": 3600}))
        })
        .mount(&mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/sync/v1/meta"))
        .respond_with(|_: &Request| {
            ResponseTemplate::new(200).set_body_json(json!({
                "apiVersion": "1.0", "schemaVersions": [1],
                "server": {"name": "Simulado", "version": "1.0.0"},
                "limits": {"maxBatchChanges": 3, "maxBatchBytes": 1_000_000, "maxPageSize": 2,
                           "maxFileBytes": 50_000_000, "chunkBytes": 5},
                "user": {"uuid": ACCOUNT_A, "name": "Ana"}}))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("POST"))
        .and(path("/api/sync/v1/projects"))
        .respond_with(move |req: &Request| {
            let body: Value = serde_json::from_slice(&req.body).unwrap();
            let errors: Vec<String> = create_schema
                .iter_errors(&body)
                .map(|e| e.to_string())
                .collect();
            assert!(
                errors.is_empty(),
                "createProject does not follow the contract: {errors:?}"
            );
            let mut s = s.lock().unwrap();
            let uuid = body["uuid"].as_str().unwrap();
            let at = "2026-12-12T10:00:00.000Z";
            let fields = body["fields"].as_object().cloned().unwrap();
            let rev = s.put(
                "project",
                uuid,
                fields,
                body["reviewers"][0].as_str().unwrap(),
                at,
            );
            for r in body["reviewers"].as_array().unwrap() {
                let r = r.as_str().unwrap();
                s.put(
                    "reviewer",
                    r,
                    json!({"name": "?", "initials": null, "user_uuid": ACCOUNT_A})
                        .as_object()
                        .cloned()
                        .unwrap(),
                    r,
                    at,
                );
            }
            let cursor = format!("r{}", s.rev);
            ResponseTemplate::new(201).set_body_json(json!({
                "project": {"uuid": uuid, "name": body["fields"]["name"], "role": "owner",
                            "owner": {"uuid": ACCOUNT_A, "name": "Ana"}, "rev": rev,
                            "updatedAt": at},
                "cursor": cursor}))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("POST"))
        .and(path_regex(r"^/api/sync/v1/projects/[^/]+/reviewers/claim$"))
        .respond_with(move |req: &Request| {
            let body: Value = serde_json::from_slice(&req.body).unwrap();
            let mut s = s.lock().unwrap();
            let mut out = Vec::new();
            for r in body["reviewers"].as_array().unwrap() {
                let key = ("reviewer".to_string(), r.as_str().unwrap().to_string());
                let mut fields = s.records[&key]["fields"].as_object().cloned().unwrap();
                fields.insert(
                    "user_uuid".into(),
                    json!("0190f0c2-0000-7000-8000-0000000000bb"),
                );
                s.put(
                    "reviewer",
                    r.as_str().unwrap(),
                    fields,
                    r.as_str().unwrap(),
                    "2026-12-12T10:00:00.000Z",
                );
                out.push(s.records[&key].clone());
            }
            ResponseTemplate::new(200).set_body_json(json!({"reviewers": out}))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("POST"))
        .and(path_regex(r"^/api/sync/v1/projects/[^/]+/changes$"))
        .respond_with(move |req: &Request| {
            let body: Value = serde_json::from_slice(&req.body).unwrap();
            let errors: Vec<String> = push_schema
                .iter_errors(&body)
                .map(|e| format!("{e} at {}", e.instance_path()))
                .collect();
            assert!(
                errors.is_empty(),
                "push does not follow the contract: {errors:?}\n{body:#}"
            );
            ResponseTemplate::new(200).set_body_json(s.lock().unwrap().push(&body))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/sync/v1/projects/[^/]+/changes$"))
        .respond_with(move |req: &Request| {
            let since = param(req, "since")
                .map(|c| c.trim_start_matches('r').parse().unwrap())
                .unwrap_or(0);
            let limit = param(req, "limit").unwrap().parse().unwrap();
            ResponseTemplate::new(200).set_body_json(s.lock().unwrap().pull(since, limit))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("POST"))
        .and(path_regex(r"^/api/sync/v1/projects/[^/]+/uploads$"))
        .respond_with(move |req: &Request| {
            let body: Value = serde_json::from_slice(&req.body).unwrap();
            let sha = body["sha256"].as_str().unwrap().to_string();
            let size = body["size"].as_u64().unwrap();
            let mut s = s.lock().unwrap();
            if s.files.contains_key(&sha) {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "sha256": sha, "size": size, "received": size, "complete": true}));
            }
            let id = "0190f0c2-0000-7000-8000-0000000000f1".to_string();
            s.uploads
                .insert(id.clone(), (sha.clone(), size, Vec::new()));
            ResponseTemplate::new(201).set_body_json(json!({
                "uploadId": id, "sha256": sha, "size": size, "received": 0, "chunkBytes": 5,
                "complete": false, "expiresAt": "2026-12-13T10:00:00Z"}))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("PUT"))
        .and(path_regex(r"^/api/sync/v1/projects/[^/]+/uploads/[^/]+$"))
        .respond_with(move |req: &Request| {
            let id = req.url.path().rsplit('/').next().unwrap().to_string();
            let range = req
                .headers
                .get("Content-Range")
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            let start: usize = range["bytes ".len()..]
                .split('-')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let mut s = s.lock().unwrap();
            let (sha, size, data) = s.uploads.get_mut(&id).unwrap();
            assert_eq!(start, data.len(), "chunk out of order");
            data.extend_from_slice(&req.body);
            ResponseTemplate::new(200).set_body_json(json!({
                "uploadId": id, "sha256": sha, "size": size, "received": data.len(),
                "chunkBytes": 5, "complete": false, "expiresAt": "2026-12-13T10:00:00Z"}))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("POST"))
        .and(path_regex(
            r"^/api/sync/v1/projects/[^/]+/uploads/[^/]+/complete$",
        ))
        .respond_with(move |req: &Request| {
            let parts: Vec<&str> = req.url.path().rsplit('/').collect();
            let id = parts[1].to_string();
            let mut s = s.lock().unwrap();
            let (sha, size, data) = s.uploads.remove(&id).unwrap();
            assert_eq!(alr_store::sha256_hex(&data), sha);
            s.files.insert(sha.clone(), data);
            ResponseTemplate::new(200).set_body_json(json!({
                "sha256": sha, "size": size, "received": size, "complete": true}))
        })
        .mount(&mock)
        .await;

    let s = state.clone();
    Mock::given(method("GET"))
        .and(path_regex(r"^/api/sync/v1/projects/[^/]+/files/[0-9a-f]+$"))
        .respond_with(move |req: &Request| {
            let sha = req.url.path().rsplit('/').next().unwrap();
            match s.lock().unwrap().files.get(sha) {
                Some(bytes) => ResponseTemplate::new(200).set_body_bytes(bytes.clone()),
                None => ResponseTemplate::new(404),
            }
        })
        .mount(&mock)
        .await;

    (mock, state)
}

struct Tokens(Mutex<Option<String>>);

impl TokenStore for Tokens {
    fn refresh_token(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn save_refresh_token(&self, token: &str) {
        *self.0.lock().unwrap() = Some(token.to_string());
    }
    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

fn client(server: &MockServer, installation: &str) -> SyncClient {
    let tokens = Arc::new(Tokens(Mutex::new(Some("refresh-1".into()))));
    SyncClient::new(
        &server.uri().replace("127.0.0.1", "localhost"),
        installation,
        tokens,
    )
    .unwrap()
}

fn actor(n: u8, name: &str) -> Actor {
    Actor {
        uuid: format!("0190f0c2-0000-7000-8000-00000000000{n}"),
        name: name.into(),
        initials: None,
    }
}

fn prefs() -> SyncPreferences {
    SyncPreferences {
        mode: SyncMode::Manual,
        interval_minutes: 15,
        sync_pdfs: true,
        omit_ai_io: false,
    }
}

fn quiet(_: Stage) {}

fn rq(text: &str) -> NumberedInput {
    NumberedInput {
        custom_id: Some("RQ1".into()),
        text: text.into(),
        answer: None,
    }
}

#[tokio::test]
async fn link_clone_edit_conflict_and_delete() {
    let (mock, state) = fake_server().await;
    let dir = tempfile::tempdir().unwrap();

    // A (the owner) creates the project and sends it to the server.
    let mut a = ProjectStore::create(dir.path(), "RSL", actor(1, "Ana"))
        .await
        .unwrap();
    a.set_installation("0190f0c2-0000-7000-8000-0000000000c1")
        .await
        .unwrap();
    let files = tempfile::tempdir().unwrap();
    let pdf = files.path().join("s.pdf");
    fs::write(&pdf, b"%PDF-1.4 study content").unwrap();
    let mut studies = Vec::new();
    for i in 1..=4 {
        studies.push(
            a.add_study(StudyInput {
                name: format!("Study {i}"),
                year: Some(2020 + i64::from(i)),
                ..Default::default()
            })
            .await
            .unwrap(),
        );
    }
    a.attach_pdf(&studies[0].uuid, &pdf).await.unwrap();
    let question = a
        .add_numbered(NumberedKind::ResearchQuestion, rq("Pergunta"))
        .await
        .unwrap();
    let ca = client(&mock, "0190f0c2-0000-7000-8000-0000000000c1");
    let report = link_project(&a, &ca, &prefs(), &quiet).await.unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.uploaded, 1);
    assert_eq!(a.sync_state().await.unwrap().pending, 0);
    {
        let s = state.lock().unwrap();
        assert!(s.pushes >= 3, "batches of up to 3 changes");
        assert_eq!(s.records.keys().filter(|(e, _)| e == "study").count(), 4);
        assert_eq!(s.files.len(), 1);
    }

    // B (a collaborator) downloads the project: records, PDF, and their reviewer linked to the
    // account.
    let other = tempfile::tempdir().unwrap();
    let cb = client(&mock, "0190f0c2-0000-7000-8000-0000000000c2");
    let summary = alr_sync::ProjectSummary {
        uuid: a.info().await.unwrap().uuid,
        name: "RSL".into(),
        role: "collaborator".into(),
        owner: alr_sync::User {
            uuid: ACCOUNT_A.into(),
            name: "Ana".into(),
            initials: None,
        },
        rev: 1,
        updated_at: "2026-12-12T10:00:00Z".into(),
    };
    let root = clone_project(
        other.path(),
        &summary,
        actor(2, "Bia"),
        "0190f0c2-0000-7000-8000-0000000000c2",
        &cb,
        &prefs(),
        &quiet,
    )
    .await
    .unwrap();
    let b = ProjectStore::open(&root, actor(2, "Bia")).await.unwrap();
    assert_eq!(b.info().await.unwrap().name, "RSL");
    assert_eq!(
        b.study_uuids(&alr_store::StudyQuery::default())
            .await
            .unwrap()
            .len(),
        4
    );
    assert!(b.study_pdf(&studies[0].uuid).await.unwrap().is_file());
    assert_eq!(b.sync_state().await.unwrap().pending, 0);
    {
        let s = state.lock().unwrap();
        let bia = &s.records[&("reviewer".to_string(), actor(2, "").uuid)];
        assert_eq!(bia["fields"]["name"], "Bia");
        assert!(
            bia["fields"]["user_uuid"].is_string(),
            "reviewer linked to the account"
        );
    }

    // Both change the same question: whoever syncs later gets the conflict.
    a.update_numbered(
        NumberedKind::ResearchQuestion,
        &question.uuid,
        rq("Ana's version"),
    )
    .await
    .unwrap();
    b.update_numbered(
        NumberedKind::ResearchQuestion,
        &question.uuid,
        rq("Bia's version"),
    )
    .await
    .unwrap();
    sync_project(&a, &ca, &quiet).await.unwrap();
    let report = sync_project(&b, &cb, &quiet).await.unwrap();
    assert_eq!(report.conflicts, 1, "{report:?}");
    let conflicts = b.sync_conflicts().await.unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].remote_value, json!("Ana's version"));
    assert_eq!(conflicts[0].local_value, json!("Bia's version"));
    b.resolve_conflict(conflicts[0].id, Resolution::Remote)
        .await
        .unwrap();
    let text = |items: Vec<alr_domain::planning::NumberedItem>| {
        items
            .into_iter()
            .find(|i| i.uuid == question.uuid)
            .unwrap()
            .text
    };
    assert_eq!(
        text(
            b.numbered_items(NumberedKind::ResearchQuestion)
                .await
                .unwrap()
        ),
        "Ana's version"
    );
    sync_project(&b, &cb, &quiet).await.unwrap();
    assert_eq!(b.sync_state().await.unwrap().pending, 0);

    // A deletes a study; B receives the tombstone.
    a.delete_study(&studies[3].uuid).await.unwrap();
    sync_project(&a, &ca, &quiet).await.unwrap();
    sync_project(&b, &cb, &quiet).await.unwrap();
    assert_eq!(
        b.study_uuids(&alr_store::StudyQuery::default())
            .await
            .unwrap()
            .len(),
        3
    );
    let history = b.sync_history(10).await.unwrap();
    assert!(history.iter().all(|h| h.error.is_none()), "{history:?}");
    assert_eq!(history.last().unwrap().kind, "clone");
}
