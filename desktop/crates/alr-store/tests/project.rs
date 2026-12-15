#![allow(clippy::unwrap_used)]

use alr_domain::ProjectInfoUpdate;
use alr_store::{Actor, OutboxOp, ProjectStore, StoreError};

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: Some("RA".into()),
    }
}

fn update(name: &str) -> ProjectInfoUpdate {
    ProjectInfoUpdate {
        name: name.into(),
        description: None,
        objective: None,
        research_time_interval: None,
        area: None,
        type_of_publication: None,
        quality_assessment: false,
        sample_calibration: false,
    }
}

#[tokio::test]
async fn creates_folder_layout_and_project_row() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "Revisão: LLMs", actor())
        .await
        .unwrap();

    let root = dir.path().join("Revisão_ LLMs.alrproj");
    assert_eq!(store.root(), root);
    for sub in ["pdfs", "markdown", "exports"] {
        assert!(root.join(sub).is_dir(), "falta {sub}");
    }
    assert!(root.join("project.db").is_file());

    let info = store.info().await.unwrap();
    assert_eq!(info.name, "Revisão: LLMs");
    assert_eq!(info.uuid.len(), 36);
    assert!(!info.quality_assessment);
}

#[tokio::test]
async fn refuses_existing_folder() {
    let dir = tempfile::tempdir().unwrap();
    let first = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    first.close().await;
    let err = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::AlreadyExists(_)), "{err:?}");
}

#[tokio::test]
async fn reopens_with_the_same_data() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let root = store.root().to_path_buf();
    let uuid = store.info().await.unwrap().uuid;
    store
        .update_info(ProjectInfoUpdate {
            objective: Some("Map the use of LLMs in screening".into()),
            ..update("RSL")
        })
        .await
        .unwrap();
    store.close().await;

    let reopened = ProjectStore::open(&root, actor()).await.unwrap();
    let info = reopened.info().await.unwrap();
    assert_eq!(info.uuid, uuid);
    assert_eq!(
        info.objective.as_deref(),
        Some("Map the use of LLMs in screening")
    );
}

#[tokio::test]
async fn second_open_is_refused_while_first_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let root = store.root().to_path_buf();

    let err = ProjectStore::open(&root, actor()).await.unwrap_err();
    assert!(matches!(err, StoreError::InUse(_)), "{err:?}");

    store.close().await;
    ProjectStore::open(&root, actor()).await.unwrap();
}

#[tokio::test]
async fn rejects_folder_that_is_not_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let err = ProjectStore::open(dir.path(), actor()).await.unwrap_err();
    assert!(matches!(err, StoreError::NotAProject(_)), "{err:?}");
}

#[tokio::test]
async fn outbox_records_only_changed_fields() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();

    // No real change: nothing new in the outbox.
    let before = store.pending_changes().await.unwrap();
    store.update_info(update("  RSL  ")).await.unwrap();
    assert_eq!(store.pending_changes().await.unwrap(), before);

    store
        .update_info(ProjectInfoUpdate {
            area: Some("Software Engineering".into()),
            quality_assessment: true,
            ..update("RSL")
        })
        .await
        .unwrap();

    let outbox = store.outbox().await.unwrap();
    let kinds: Vec<_> = outbox.iter().map(|e| (e.entity.as_str(), e.op)).collect();
    assert_eq!(
        kinds,
        vec![
            ("reviewer", OutboxOp::Insert),
            ("project", OutboxOp::Insert),
            ("project", OutboxOp::Update),
        ]
    );
    let last = outbox.last().unwrap();
    let mut keys: Vec<_> = last.changed_fields.keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, vec!["area", "quality_assessment"]);
    assert_eq!(last.reviewer_uuid.as_deref(), Some(actor().uuid.as_str()));
    assert_eq!(last.base_rev, None);
}

#[tokio::test]
async fn reviewer_rename_is_recorded_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let root = store.root().to_path_buf();
    store.close().await;

    let renamed = Actor {
        name: "Revisora Ana".into(),
        ..actor()
    };
    let store = ProjectStore::open(&root, renamed.clone()).await.unwrap();
    let last = store.outbox().await.unwrap().pop().unwrap();
    assert_eq!(last.entity, "reviewer");
    assert_eq!(last.op, OutboxOp::Update);
    assert_eq!(last.changed_fields["name"], "Revisora Ana");

    // Opening again with the same name writes nothing.
    let count = store.pending_changes().await.unwrap();
    store.close().await;
    let store = ProjectStore::open(&root, renamed).await.unwrap();
    assert_eq!(store.pending_changes().await.unwrap(), count);
}

#[tokio::test]
async fn validation_errors_reach_the_caller() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        ProjectStore::create(dir.path(), "   ", actor())
            .await
            .unwrap_err(),
        StoreError::Validation(_)
    ));
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    assert!(matches!(
        store.update_info(update("")).await.unwrap_err(),
        StoreError::Validation(_)
    ));
}
