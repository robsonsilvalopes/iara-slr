#![allow(clippy::unwrap_used)]

use alr_domain::planning::{ApiSource, NumberedInput, NumberedKind, SearchStringInput};
use alr_domain::studies::{MatchField, StudyInput};
use alr_store::{
    Actor, CriteriaPhase, ProjectStore, SortKey, StatusFilter, StudyImport, StudyQuery,
    DUPLICATE_CRITERION,
};

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: Some("RA".into()),
    }
}

fn study(name: &str, doi: Option<&str>) -> StudyInput {
    StudyInput {
        name: name.into(),
        doi: doi.map(str::to_string),
        ..Default::default()
    }
}

async fn project(dir: &std::path::Path) -> ProjectStore {
    ProjectStore::create(dir, "RSL", actor()).await.unwrap()
}

#[tokio::test]
async fn manual_and_imported_studies_get_codes_and_databases() {
    let dir = tempfile::tempdir().unwrap();
    let store = project(dir.path()).await;
    let scopus = store
        .add_search_string(SearchStringInput {
            database: "Scopus".into(),
            api_source: Some(ApiSource::Scopus),
            string: "x".into(),
        })
        .await
        .unwrap();

    let manual = store
        .add_study(StudyInput {
            source: Some("ACM".into()),
            ..study("Manual one", None)
        })
        .await
        .unwrap();
    assert_eq!(manual.custom_id, "S1");
    assert_eq!(manual.registration_method.as_deref(), Some("Manual"));

    let imported = store
        .import_studies(StudyImport {
            studies: vec![
                study("Imported A", Some("10.1/a")),
                StudyInput {
                    custom_id: Some("S10".into()),
                    ..study("Imported B", None)
                },
                study("Imported C", None),
            ],
            search_string_uuid: Some(scopus.uuid.clone()),
            registration_method: "RIS".into(),
        })
        .await
        .unwrap();
    assert_eq!(imported, 3);

    let page = store.study_page(&StudyQuery::default()).await.unwrap();
    let ids: Vec<_> = page.rows.iter().map(|r| r.custom_id.as_str()).collect();
    assert_eq!(
        ids,
        ["S1", "S2", "S10", "S11"],
        "natural order of the codes"
    );
    assert_eq!(page.total, 4);
    assert_eq!(page.rows[1].database.as_deref(), Some("Scopus"));

    assert_eq!(store.study_databases().await.unwrap(), ["ACM", "Scopus"]);
    let scopus_only = store
        .study_page(&StudyQuery {
            database: Some("scopus".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(scopus_only.filtered, 3);
    let searched = store
        .study_page(&StudyQuery {
            search: "imported b".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(searched.filtered, 1);

    // Deleting the search string unlinks the study; the text source stays.
    store.delete_search_string(&scopus.uuid).await.unwrap();
    let s2 = store.study(&page.rows[1].uuid).await.unwrap();
    assert_eq!(s2.search_string_uuid, None);
    assert_eq!(s2.database.as_deref(), Some("Scopus"));

    let by_name = store
        .study_page(&StudyQuery {
            sort: SortKey::Name,
            descending: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(by_name.rows[0].name, "Manual one");
}

#[tokio::test]
async fn update_keeps_origin_rules_and_delete_is_a_tombstone() {
    let dir = tempfile::tempdir().unwrap();
    let store = project(dir.path()).await;
    let s = store.add_study(study("A", None)).await.unwrap();
    let updated = store
        .update_study(
            &s.uuid,
            StudyInput {
                custom_id: Some("S1".into()),
                initial_status: Some(true),
                year: Some(2020),
                ..study("A changed", None)
            },
        )
        .await
        .unwrap();
    assert_eq!(updated.name, "A changed");
    assert_eq!(updated.initial_status, Some(true));

    assert!(store.update_study(&s.uuid, study("", None)).await.is_err());

    store.delete_study(&s.uuid).await.unwrap();
    assert_eq!(
        store
            .study_page(&StudyQuery::default())
            .await
            .unwrap()
            .total,
        0
    );
    let ops: Vec<_> = store
        .outbox()
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.entity == "study")
        .map(|e| e.op)
        .collect();
    assert_eq!(ops.len(), 3, "insert, update e delete");
}

#[tokio::test]
async fn pdfs_are_copied_and_matched_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = project(dir.path()).await;
    let a = store
        .add_study(study("Kept", Some("10.1/x")))
        .await
        .unwrap();
    let b = store
        .add_study(study("Copy", Some("10.1/X")))
        .await
        .unwrap();
    store
        .set_duplicates_decision(&a.uuid, Some(true), &[])
        .await
        .unwrap();
    store
        .set_duplicates_decision(&b.uuid, Some(false), &[])
        .await
        .unwrap();

    let files = tempfile::tempdir().unwrap();
    let write = |name: &str| {
        let p = files.path().join(name);
        std::fs::write(&p, b"%PDF-1.4 test").unwrap();
        p
    };
    let attached = store.attach_pdf(&a.uuid, &write("any.pdf")).await.unwrap();
    let first_pdf = store.root().join(attached.pdf_path.clone().unwrap());
    assert!(first_pdf.exists());

    // s2.pdf belongs to the excluded duplicate: it goes to the kept record, and the old PDF is
    // gone.
    let result = store
        .attach_pdfs_by_name(&[write("s2.pdf"), write("S99.pdf")])
        .await
        .unwrap();
    assert_eq!(result.assigned.len(), 1);
    assert_eq!(result.assigned[0].custom_id, "S1");
    assert_eq!(result.unassigned[0].file, "S99.pdf");
    assert!(!first_pdf.exists());

    let path = store.study_pdf(&a.uuid).await.unwrap();
    assert!(path.exists());
    let removed = store.remove_pdf(&a.uuid).await.unwrap();
    assert_eq!(removed.pdf_path, None);
    assert!(!path.exists());
}

#[tokio::test]
async fn duplicates_are_marked_with_the_duplicate_criterion() {
    let dir = tempfile::tempdir().unwrap();
    let store = project(dir.path()).await;
    store
        .add_numbered(
            NumberedKind::ExclusionCriterion,
            NumberedInput {
                custom_id: None,
                text: "Not in English".into(),
                answer: None,
            },
        )
        .await
        .unwrap();
    for (name, doi) in [
        ("Title", Some("10.1/a")),
        ("title", Some("10.1/b")),
        ("Other", Some("10.1/A")),
        ("Alone", None),
    ] {
        store.add_study(study(name, doi)).await.unwrap();
    }

    let flagged = store
        .study_page(&StudyQuery {
            only_flagged: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(flagged.filtered, 3);
    let matches = store
        .duplicate_matches(&flagged.rows[0].uuid)
        .await
        .unwrap();
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].fields, [MatchField::Title]);
    assert_eq!(matches[1].fields, [MatchField::Doi]);

    let result = store.auto_remove_duplicates().await.unwrap();
    assert_eq!((result.excluded, result.kept), (2, 2));
    let ec = store
        .numbered_items(NumberedKind::ExclusionCriterion)
        .await
        .unwrap();
    assert_eq!(ec[1].text, DUPLICATE_CRITERION);
    assert_eq!(ec[1].custom_id, "EC2");

    let excluded = store
        .study_page(&StudyQuery {
            duplicates: Some(StatusFilter::Exclude),
            ..Default::default()
        })
        .await
        .unwrap();
    let criteria = store
        .study_criteria(&excluded.rows[0].uuid, CriteriaPhase::Duplicates)
        .await
        .unwrap();
    assert_eq!(criteria.exclusion, [ec[1].uuid.clone()]);

    // Running again does not create another criterion or repeat the mark.
    store.auto_remove_duplicates().await.unwrap();
    assert_eq!(
        store
            .numbered_items(NumberedKind::ExclusionCriterion)
            .await
            .unwrap()
            .len(),
        2
    );

    assert_eq!(store.include_unclassified().await.unwrap(), 2);
    let steps = store.step_statuses().await.unwrap();
    let dup = steps.iter().find(|s| s.step.key == "duplicates").unwrap();
    assert!(dup.done);

    let included = store.included_after_duplicates().await.unwrap();
    assert_eq!(included.len(), 2);

    // Changing the decision to included removes the exclusion criteria.
    let s = store
        .set_duplicates_decision(&excluded.rows[0].uuid, Some(true), &[])
        .await
        .unwrap();
    assert_eq!(s.duplicates_status, Some(true));
    let criteria = store
        .study_criteria(&s.uuid, CriteriaPhase::Duplicates)
        .await
        .unwrap();
    assert!(criteria.exclusion.is_empty());
}

#[tokio::test]
async fn project_keys_ignore_deleted_studies() {
    let dir = tempfile::tempdir().unwrap();
    let store = project(dir.path()).await;
    store
        .add_study(study("Avaliação automática", Some("10.1/KEEP")))
        .await
        .unwrap();
    let gone = store
        .add_study(study("Removed study", Some("10.1/gone")))
        .await
        .unwrap();
    store.delete_study(&gone.uuid).await.unwrap();
    let keys = store.project_keys().await.unwrap();
    assert!(keys.contains(Some("10.1/keep"), None));
    assert!(keys.contains(None, Some("AVALIACAO automatica")));
    assert!(!keys.contains(Some("10.1/gone"), Some("Removed study")));
}
