#![allow(clippy::unwrap_used)]

use alr_domain::studies::StudyInput;
use alr_store::{Actor, MarkdownCounts, MarkdownFailure, ProjectStore};

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: None,
    }
}

fn counts(pending: u32, done: u32, failed: u32) -> MarkdownCounts {
    MarkdownCounts {
        pending,
        done,
        failed,
    }
}

#[tokio::test]
async fn markdown_queue_save_failures_and_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let files = tempfile::tempdir().unwrap();
    let pdf = files.path().join("a.pdf");
    std::fs::write(&pdf, b"%PDF-1.4 test").unwrap();

    let a = store
        .add_study(StudyInput {
            name: "A".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    let b = store
        .add_study(StudyInput {
            name: "B".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(store.next_markdown_job().await.unwrap(), None);
    assert_eq!(store.markdown_counts().await.unwrap(), counts(0, 0, 0));

    store.attach_pdf(&a.uuid, &pdf).await.unwrap();
    store.attach_pdf(&b.uuid, &pdf).await.unwrap();
    assert_eq!(store.markdown_counts().await.unwrap(), counts(2, 0, 0));

    // The first in the queue is the first registered; the Markdown gets the PDF's name.
    let job = store.next_markdown_job().await.unwrap().unwrap();
    assert_eq!(job.custom_id, "S1");
    assert!(store.save_markdown(&job, "# A\n").await.unwrap());
    let saved = store.study(&a.uuid).await.unwrap();
    let md_path = saved.md_path.clone().unwrap();
    let pdf_stem = std::path::Path::new(saved.pdf_path.as_deref().unwrap())
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(md_path, format!("markdown/{pdf_stem}.md"));
    assert_eq!(store.study_markdown(&a.uuid).await.unwrap(), "# A\n");
    assert_eq!(store.markdown_counts().await.unwrap(), counts(1, 1, 0));

    // Failure: leaves the queue and appears on the study.
    let job_b = store.next_markdown_job().await.unwrap().unwrap();
    assert_eq!(job_b.custom_id, "S2");
    store
        .record_markdown_failure(&job_b, MarkdownFailure::NoText, None)
        .await
        .unwrap();
    assert_eq!(store.next_markdown_job().await.unwrap(), None);
    assert_eq!(store.markdown_counts().await.unwrap(), counts(0, 1, 1));
    assert_eq!(
        store
            .study(&b.uuid)
            .await
            .unwrap()
            .markdown_error
            .as_deref(),
        Some("noText")
    );

    // Replacing the PDF discards the Markdown, and the old PDF's failure no longer applies.
    store.attach_pdf(&a.uuid, &pdf).await.unwrap();
    assert!(!store.root().join(&md_path).exists());
    store.attach_pdf(&b.uuid, &pdf).await.unwrap();
    assert_eq!(store.study(&b.uuid).await.unwrap().markdown_error, None);
    assert_eq!(store.markdown_counts().await.unwrap(), counts(2, 0, 0));

    // The conversion of a PDF that was replaced midway is not saved.
    let stale = store.next_markdown_job().await.unwrap().unwrap();
    store.attach_pdf(&a.uuid, &pdf).await.unwrap();
    assert!(!store.save_markdown(&stale, "velho").await.unwrap());
    assert_eq!(store.study(&a.uuid).await.unwrap().md_path, None);
    assert_eq!(
        std::fs::read_dir(store.root().join("markdown"))
            .unwrap()
            .count(),
        0
    );

    // Trying again: the failures go back to the queue; reset redoes one study.
    let job = store.next_markdown_job().await.unwrap().unwrap();
    store
        .record_markdown_failure(&job, MarkdownFailure::Unreadable, Some("x"))
        .await
        .unwrap();
    assert_eq!(store.retry_markdown_failures().await.unwrap(), 1);
    let job = store.next_markdown_job().await.unwrap().unwrap();
    assert!(store.save_markdown(&job, "text").await.unwrap());
    let reset = store.reset_markdown(&job.uuid).await.unwrap();
    assert_eq!(reset.md_path, None);
    assert_eq!(store.markdown_counts().await.unwrap(), counts(2, 0, 0));
}
