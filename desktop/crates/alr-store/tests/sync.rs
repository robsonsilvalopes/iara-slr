//! The database side of the sync: push batches, responses, conflicts, and pull in a clone.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use alr_domain::planning::{NumberedInput, NumberedKind};
use alr_domain::studies::StudyInput;
use alr_store::{Actor, ProjectStore, PushBatch, Resolution, SyncMode, SyncPreferences};
use serde_json::{json, Value};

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

fn change<'a>(batch: &'a PushBatch, entity: &str) -> &'a Value {
    batch
        .changes
        .iter()
        .find(|c| c["entity"] == entity)
        .unwrap_or_else(|| panic!("no {entity} in the batch: {:#?}", batch.changes))
}

fn accepted(batch: &PushBatch, first_rev: i64) -> Vec<Value> {
    batch
        .changes
        .iter()
        .enumerate()
        .map(|(i, c)| {
            json!({"entity": c["entity"], "uuid": c["uuid"], "status": "accepted",
                   "rev": first_rev + i64::try_from(i).unwrap()})
        })
        .collect()
}

#[tokio::test]
async fn push_batches_results_conflicts_and_pull() {
    let dir = tempfile::tempdir().unwrap();
    let a = ProjectStore::create(dir.path(), "RSL", actor(1, "Ana"))
        .await
        .unwrap();
    let files = tempfile::tempdir().unwrap();
    let pdf = files.path().join("s.pdf");
    std::fs::write(&pdf, b"%PDF-1.4 sync").unwrap();
    let study = a
        .add_study(StudyInput {
            name: "Study".into(),
            year: Some(2019),
            initial_status: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    a.attach_pdf(&study.uuid, &pdf).await.unwrap();
    let rq = a
        .add_numbered(
            NumberedKind::ResearchQuestion,
            NumberedInput {
                custom_id: None,
                text: "RQ".into(),
                answer: None,
            },
        )
        .await
        .unwrap();

    // Linking: everything goes up as an insert; the project was already created by POST /projects.
    let info = a.info().await.unwrap();
    a.set_sync_link(
        "http://localhost:8081",
        &info.uuid,
        None,
        Some("owner"),
        &prefs(),
    )
    .await
    .unwrap();
    a.prepare_link().await.unwrap();
    let (uuid, fields) = a.project_fields().await.unwrap();
    assert_eq!(uuid, info.uuid);
    assert_eq!(fields["quality_assessment"], json!(false));
    a.project_created(1).await.unwrap();

    let batch = a
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    assert!(batch.changes.iter().all(|c| c["op"] == "insert"));
    assert!(batch.changes.iter().all(|c| c["entity"] != "project"));
    let entities: Vec<&str> = batch
        .changes
        .iter()
        .map(|c| c["entity"].as_str().unwrap())
        .collect();
    assert_eq!(entities, ["reviewer", "research_question", "study"]);
    let s = change(&batch, "study");
    assert_eq!(s["fields"]["initial_status"], json!(1));
    assert_eq!(s["fields"]["pdf_size"], json!(13));
    assert!(s["fields"]["pdf_sha256"].as_str().unwrap().len() == 64);
    assert!(s["fields"].get("pdf_path").is_none());
    assert!(s["fields"].get("md_path").is_none());
    assert!(change(&batch, "reviewer")["fields"]
        .get("user_uuid")
        .is_none());
    let uploads = a.batch_uploads(&batch).await.unwrap();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].size, 13);

    // Without a response: the same batch comes back, with the same batchId.
    let again = a
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(again.batch_id, batch.batch_id);

    let out = a
        .apply_push_results(&batch, &accepted(&batch, 2))
        .await
        .unwrap();
    assert_eq!(out.accepted, 3);
    assert_eq!(a.sync_state().await.unwrap().pending, 0);
    assert!(a
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .is_none());

    // A change becomes an update with the previous value in `base`.
    a.update_study(
        &study.uuid,
        StudyInput {
            custom_id: Some(study.custom_id.clone()),
            name: "Revised study".into(),
            year: Some(2019),
            initial_status: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let batch = a
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    let s = change(&batch, "study");
    assert_eq!(s["op"], "update");
    assert_eq!(s["baseRev"], json!(4));
    assert_eq!(s["fields"], json!({"name": "Revised study"}));
    assert_eq!(s["base"], json!({"name": "Study"}));

    // The server had another title: conflict on the field; its year is applied.
    let server = json!({
        "entity": "study", "uuid": study.uuid, "rev": 9,
        "createdAt": "2026-12-12T10:00:00Z", "updatedAt": "2026-12-12T11:00:00Z",
        "updatedBy": "0190f0c2-0000-7000-8000-000000000002", "deleted": false,
        "fields": {"name": "Title from the server", "year": 2020}
    });
    let result = json!({"entity": "study", "uuid": study.uuid, "status": "conflict",
        "conflict": {"kind": "fields", "fields": ["name"], "server": server}});
    let out = a.apply_push_results(&batch, &[result]).await.unwrap();
    assert_eq!(out.conflicts, 1);
    let local = a.study(&study.uuid).await.unwrap();
    assert_eq!(local.name, "Revised study");
    assert_eq!(local.year, Some(2020));
    let conflicts = a.sync_conflicts().await.unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].field.as_deref(), Some("name"));
    assert_eq!(conflicts[0].remote_value, json!("Title from the server"));
    assert!(a
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .is_none());

    // "Keep mine": goes up with the base equal to the server's value.
    a.resolve_conflict(conflicts[0].id, Resolution::Local)
        .await
        .unwrap();
    let batch = a
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    let s = change(&batch, "study");
    assert_eq!(s["fields"], json!({"name": "Revised study"}));
    assert_eq!(s["base"], json!({"name": "Title from the server"}));
    assert_eq!(s["baseRev"], json!(9));
    a.apply_push_results(&batch, &accepted(&batch, 10))
        .await
        .unwrap();

    // Deleting goes up as a delete with the current revision.
    a.delete_numbered(NumberedKind::ResearchQuestion, &rq.uuid)
        .await
        .unwrap();
    let batch = a
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    let d = change(&batch, "research_question");
    assert_eq!(d["op"], "delete");
    assert_eq!(d["baseRev"], json!(3));
    let invalid = json!({"entity": "research_question", "uuid": rq.uuid, "status": "invalid",
        "error": {"code": "schema", "detail": "teste"}});
    let out = a.apply_push_results(&batch, &[invalid]).await.unwrap();
    assert_eq!(out.problems.len(), 1);
    let state = a.sync_state().await.unwrap();
    assert_eq!(state.errors.len(), 1);
    assert_eq!(state.errors[0].error, "schema: teste");
    a.close().await;

    // Clone: the records arrive out of dependency order.
    let other = tempfile::tempdir().unwrap();
    let b = ProjectStore::create_clone(other.path(), "RSL", actor(2, "Bia"))
        .await
        .unwrap();
    b.set_sync_link(
        "http://localhost:8081",
        &info.uuid,
        None,
        Some("collaborator"),
        &prefs(),
    )
    .await
    .unwrap();
    let sha = alr_store::sha256_hex(b"%PDF-1.4 sync");
    let records = vec![
        json!({"entity": "study", "uuid": study.uuid, "rev": 10, "createdAt": "2026-12-12T10:00:00Z",
               "updatedAt": "2026-12-12T12:00:00Z", "updatedBy": actor(1, "").uuid, "deleted": false,
               "fields": {"custom_id": "S1", "name": "Revised study", "year": 2020, "initial_status": 1,
                          "pdf_sha256": sha, "pdf_size": 13}}),
        json!({"entity": "project", "uuid": info.uuid, "rev": 1, "createdAt": "2026-12-12T10:00:00Z",
               "updatedAt": "2026-12-12T10:00:00Z", "updatedBy": actor(1, "").uuid, "deleted": false,
               "fields": {"name": "RSL", "quality_assessment": false, "sample_calibration": true,
                          "calibration_settings": {"k": 1}}}),
        json!({"entity": "reviewer", "uuid": actor(1, "").uuid, "rev": 2, "createdAt": "2026-12-12T10:00:00Z",
               "updatedAt": "2026-12-12T10:00:00Z", "updatedBy": null, "deleted": false,
               "fields": {"name": "Ana", "initials": null,
                          "user_uuid": "0190f0c2-0000-7000-8000-0000000000aa"}}),
    ];
    let mut pull = b.begin_pull().await.unwrap();
    let out = pull.apply(&records, Some("r10")).await.unwrap();
    assert_eq!(out.applied, 3, "{out:?}");
    assert!(pull.finish().await.unwrap().is_empty());
    let info_b = b.info().await.unwrap();
    assert_eq!(info_b.uuid, info.uuid);
    assert!(info_b.sample_calibration);
    assert_eq!(
        b.sync_link().await.unwrap().unwrap().cursor.as_deref(),
        Some("r10")
    );
    // What came from the server does not go back in the push; only the local reviewer (Bia) goes
    // up.
    let batch = b
        .next_push_batch(100, 1 << 20, None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(batch.changes.len(), 1);
    assert_eq!(batch.changes[0]["uuid"], json!(actor(2, "").uuid));

    let missing = b.missing_pdfs().await.unwrap();
    assert_eq!(missing.len(), 1);
    let part = b.pdf_part_path(&missing[0].sha256);
    std::fs::write(&part, b"%PDF-1.4 sync").unwrap();
    assert!(b.adopt_pdf(&study.uuid, &part).await.unwrap());
    assert!(b.missing_pdfs().await.unwrap().is_empty());
    assert!(b.study_pdf(&study.uuid).await.unwrap().is_file());

    // Tombstone: the study is removed, with its PDF.
    let pdf_b = b.study_pdf(&study.uuid).await.unwrap();
    let tomb = json!({"entity": "study", "uuid": study.uuid, "rev": 11,
        "createdAt": "2026-12-12T10:00:00Z", "updatedAt": "2026-12-12T13:00:00Z",
        "updatedBy": actor(1, "").uuid, "deleted": true, "deletedAt": "2026-12-12T13:00:00Z"});
    let mut pull = b.begin_pull().await.unwrap();
    pull.apply(&[tomb], Some("r11")).await.unwrap();
    pull.finish().await.unwrap();
    assert!(b.study(&study.uuid).await.is_err());
    assert!(!pdf_b.exists());
}
