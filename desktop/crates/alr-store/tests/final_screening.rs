//! Final selection (Phase 5): screenings over the studies included in the initial selection, full
//! text in the prompt, study decisions, and the open-access PDF search.

#![allow(clippy::unwrap_used)]

use alr_domain::planning::{NumberedInput, NumberedKind};
use alr_domain::screening::{Scope, ScreeningError, ScreeningInput, ScreeningKind, ScreeningPhase};
use alr_domain::studies::StudyInput;
use alr_domain::templates::{TemplateInput, TemplateType};
use alr_store::{
    Actor, CriteriaPhase, MarkdownFailure, NewScreening, Prepared, ProjectStore, StoreError,
    StudyImport, StudyQuery,
};

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: Some("RA".into()),
    }
}

struct Setup {
    store: ProjectStore,
    initial_template: String,
    final_template: String,
    ic: String,
    ec: String,
    /// S1 to S4; S1, S2, and S3 included in the initial selection, S4 excluded.
    studies: Vec<String>,
}

async fn setup(dir: &std::path::Path) -> Setup {
    let store = ProjectStore::create(dir, "RSL", actor()).await.unwrap();
    store
        .import_studies(StudyImport {
            studies: (1..=4)
                .map(|i| StudyInput {
                    name: format!("Study {i}"),
                    abstract_text: Some(format!("Abstract {i}")),
                    doi: match i {
                        1 => Some("https://doi.org/10.1234/one".into()),
                        2 => Some("not a doi".into()),
                        _ => Some(format!("10.1234/s{i}")),
                    },
                    ..Default::default()
                })
                .collect(),
            search_string_uuid: None,
            registration_method: "Import".into(),
        })
        .await
        .unwrap();
    store.include_unclassified().await.unwrap();
    let template = |name: &str, kind| TemplateInput {
        name: name.into(),
        kind,
        template: "[[id]] [[title]]\n[[abstract]][[fullstudy]]\n[[inclusioncriteria]]".into(),
    };
    let initial_template = store
        .add_template(template("Inicial", TemplateType::Initial))
        .await
        .unwrap()
        .uuid;
    let final_template = store
        .add_template(template("Final", TemplateType::Final))
        .await
        .unwrap()
        .uuid;
    let numbered = |text: &str| NumberedInput {
        custom_id: None,
        text: text.into(),
        answer: None,
    };
    let ic = store
        .add_numbered(NumberedKind::InclusionCriterion, numbered("Empirical"))
        .await
        .unwrap()
        .uuid;
    let ec = store
        .add_numbered(NumberedKind::ExclusionCriterion, numbered("Not a study"))
        .await
        .unwrap()
        .uuid;
    let studies = store.study_uuids(&StudyQuery::default()).await.unwrap();
    for (i, uuid) in studies.iter().enumerate() {
        store
            .set_initial_decision(uuid, Some(i < 3), &[], None)
            .await
            .unwrap();
    }
    Setup {
        store,
        initial_template,
        final_template,
        ic,
        ec,
        studies,
    }
}

fn screening(name: &str, kind: ScreeningKind, template: Option<&str>) -> NewScreening {
    NewScreening {
        input: ScreeningInput {
            name: name.into(),
            kind,
            scope: Scope::All,
            model_id: (kind != ScreeningKind::Human).then(|| "llama3".into()),
            template_uuid: template.map(String::from),
            temperature: None,
            reasoning_effort: None,
            date: "2026-12-10".into(),
        },
        model_name: None,
        model_reasoning: None,
    }
}

#[tokio::test]
async fn final_screenings_cover_the_initial_inclusions() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path()).await;
    let store = &s.store;

    // An initial selection template does not work for the final one, and vice versa.
    let wrong = store
        .add_screening(
            ScreeningPhase::Final,
            screening("x", ScreeningKind::Ollama, Some(&s.initial_template)),
        )
        .await;
    assert!(matches!(
        wrong,
        Err(StoreError::Screening(ScreeningError::InvalidTemplate))
    ));
    let wrong = store
        .add_screening(
            ScreeningPhase::Initial,
            screening("x", ScreeningKind::Ollama, Some(&s.final_template)),
        )
        .await;
    assert!(matches!(
        wrong,
        Err(StoreError::Screening(ScreeningError::InvalidTemplate))
    ));

    let initial = store
        .add_screening(
            ScreeningPhase::Initial,
            screening("Inicial", ScreeningKind::Human, None),
        )
        .await
        .unwrap();
    let ana = store
        .add_screening(
            ScreeningPhase::Final,
            screening("Ana", ScreeningKind::Human, None),
        )
        .await
        .unwrap();
    let bia = store
        .add_screening(
            ScreeningPhase::Final,
            screening("Bia", ScreeningKind::Human, None),
        )
        .await
        .unwrap();
    // The numbering is per phase.
    assert_eq!((initial.number, ana.number, bia.number), (1, 1, 2));
    assert_eq!(ana.phase, ScreeningPhase::Final);

    let finals = store.screenings(ScreeningPhase::Final).await.unwrap();
    assert_eq!(finals.len(), 2);
    assert_eq!(
        finals[0].progress.total, 3,
        "only those included in the initial selection"
    );
    assert_eq!(
        store
            .screenings(ScreeningPhase::Initial)
            .await
            .unwrap()
            .len(),
        1
    );

    // Decisions of the two reviewers and the kappa between them.
    for (i, study) in s.studies[..3].iter().enumerate() {
        let a = Some(i != 1);
        let criteria = if a == Some(true) {
            vec![s.ic.clone()]
        } else {
            vec![s.ec.clone()]
        };
        store
            .set_screening_decision(&ana.uuid, study, a, &criteria)
            .await
            .unwrap();
        store
            .set_screening_decision(&bia.uuid, study, Some(i == 0), &[])
            .await
            .unwrap();
    }
    let agreement = store
        .compare_screenings(&ana.uuid, &bia.uuid)
        .await
        .unwrap();
    assert_eq!(agreement.compared, 3);
    let progress = store.screening(&ana.uuid).await.unwrap().progress;
    assert_eq!((progress.included, progress.excluded), (2, 1));

    // The study window shows only the phase's screenings, with the marked criteria.
    let per_study = store
        .study_screenings(ScreeningPhase::Final, &s.studies[1])
        .await
        .unwrap();
    assert_eq!(per_study.len(), 2);
    assert!(per_study.iter().all(|r| r.in_scope));
    assert_eq!(per_study[0].criteria.exclusion, vec![s.ec.clone()]);
    let excluded = store
        .study_screenings(ScreeningPhase::Final, &s.studies[3])
        .await
        .unwrap();
    assert!(
        excluded.iter().all(|r| !r.in_scope),
        "S4 left in the initial selection"
    );

    // The spreadsheet of a final screening has no scope row, but has the responses.
    let (sc, rows) = store.screening_export(&ana.uuid).await.unwrap();
    assert_eq!(sc.phase, ScreeningPhase::Final);
    assert_eq!(rows.len(), 3);

    // Deleting the final screening does not touch the others.
    store.delete_screening(&bia.uuid).await.unwrap();
    assert_eq!(
        store.screenings(ScreeningPhase::Final).await.unwrap().len(),
        1
    );
    assert_eq!(
        store
            .screenings(ScreeningPhase::Initial)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn study_decision_and_review_step() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path()).await;
    let store = &s.store;

    let step = |all: Vec<alr_domain::steps::StepStatus>| {
        all.into_iter()
            .find(|x| x.step.key == "finalSelection")
            .unwrap()
    };
    let before = step(store.step_statuses().await.unwrap());
    assert!(!before.done);
    assert_eq!(
        before.detail,
        alr_domain::steps::StepDetail::FinalSelection {
            total: 3,
            included: 0,
            excluded: 0,
            unclassified: 3
        }
    );

    let study = store
        .set_final_decision(
            &s.studies[0],
            Some(false),
            std::slice::from_ref(&s.ec),
            Some("  no data  "),
        )
        .await
        .unwrap();
    assert_eq!(study.final_status, Some(false));
    assert_eq!(
        store.final_note(&s.studies[0]).await.unwrap().as_deref(),
        Some("no data")
    );
    let criteria = store
        .study_criteria(&s.studies[0], CriteriaPhase::Final)
        .await
        .unwrap();
    assert_eq!(criteria.exclusion, vec![s.ec.clone()]);
    // The initial decision and its criteria stay as they were.
    assert_eq!(study.initial_status, Some(true));
    assert!(store
        .study_criteria(&s.studies[0], CriteriaPhase::Initial)
        .await
        .unwrap()
        .exclusion
        .is_empty());

    for uuid in &s.studies[1..3] {
        store
            .set_final_decision(uuid, Some(true), std::slice::from_ref(&s.ic), None)
            .await
            .unwrap();
    }
    let after = step(store.step_statuses().await.unwrap());
    assert!(after.done);

    // Final selection table: only those included in the initial one, with the filter by final
    // decision.
    let query = StudyQuery {
        final_phase: true,
        final_decision: Some(alr_store::StatusFilter::Include),
        ..Default::default()
    };
    assert_eq!(store.study_uuids(&query).await.unwrap().len(), 2);
    let included = store.final_included().await.unwrap();
    let codes: Vec<_> = included.iter().map(|r| r.custom_id.as_str()).collect();
    assert_eq!(codes, vec!["S2", "S3"]);
}

#[tokio::test]
async fn ai_tasks_use_the_full_text() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path()).await;
    let store = &s.store;
    let sc = store
        .add_screening(
            ScreeningPhase::Final,
            screening("Llama", ScreeningKind::Ollama, Some(&s.final_template)),
        )
        .await
        .unwrap();
    assert_eq!(sc.temperature, Some(0.1));
    let jobs = store.screening_jobs();
    let targets = store.screening_targets(&sc.uuid, true).await.unwrap();
    assert_eq!(targets.len(), 3);

    // Without a PDF: stays pending, without calling the AI.
    match jobs.prepare(&sc.uuid, &s.studies[0]).await.unwrap() {
        Prepared::NoFullText { reason } => assert!(reason.contains("No PDF")),
        other => panic!("expected no text: {other:?}"),
    }
    jobs.save(
        &sc.uuid,
        &s.studies[0],
        &alr_store::ScreeningOutcome::no_text(),
    )
    .await
    .unwrap();
    let progress = store.screening(&sc.uuid).await.unwrap().progress;
    assert_eq!(progress.answered, 0, "no text does not count as an answer");

    // With a PDF still without Markdown: waits for the conversion.
    let pdf = dir.path().join("a.pdf");
    std::fs::write(&pdf, b"%PDF-1.4").unwrap();
    store.attach_pdf(&s.studies[1], &pdf).await.unwrap();
    assert!(matches!(
        jobs.prepare(&sc.uuid, &s.studies[1]).await.unwrap(),
        Prepared::TextPending
    ));

    // Converted: the prompt carries the full text and not the abstract.
    let job = store.next_markdown_job().await.unwrap().unwrap();
    assert_eq!(job.uuid, s.studies[1]);
    store
        .save_markdown(&job, "# Full text of study 2")
        .await
        .unwrap();
    let Prepared::Ready(work) = jobs.prepare(&sc.uuid, &s.studies[1]).await.unwrap() else {
        panic!("esperava o prompt");
    };
    assert_eq!(work.phase, ScreeningPhase::Final);
    assert_eq!(
        work.prompt,
        "S2 Study 2\n# Full text of study 2\nIC1 - Empirical"
    );

    // PDF that did not convert: no text, with the reason.
    store.attach_pdf(&s.studies[2], &pdf).await.unwrap();
    let job = store.next_markdown_job().await.unwrap().unwrap();
    store
        .record_markdown_failure(&job, MarkdownFailure::NoText, None)
        .await
        .unwrap();
    assert!(matches!(
        jobs.prepare(&sc.uuid, &s.studies[2]).await.unwrap(),
        Prepared::NoFullText { .. }
    ));

    // A repeated task does not redo a study that is already decided.
    store
        .set_screening_decision(&sc.uuid, &s.studies[1], Some(true), &[])
        .await
        .unwrap();
    assert!(matches!(
        jobs.prepare(&sc.uuid, &s.studies[1]).await.unwrap(),
        Prepared::AlreadyDecided
    ));
    let pending = store.screening_targets(&sc.uuid, true).await.unwrap();
    assert_eq!(pending.len(), 2);
}

#[tokio::test]
async fn open_access_targets_and_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path()).await;
    let store = &s.store;

    // S1 (DOI with a prefix) and S3 go in; S2 has no valid DOI; S4 left in the initial selection.
    let counts = store.open_access_counts().await.unwrap();
    assert_eq!(
        (
            counts.final_selection,
            counts.with_pdf,
            counts.searchable,
            counts.without_doi
        ),
        (3, 0, 2, 1)
    );
    let targets = store.open_access_targets().await.unwrap();
    assert_eq!(targets, vec![s.studies[0].clone(), s.studies[2].clone()]);

    let jobs = store.pdf_jobs();
    let info = jobs.target(&s.studies[0]).await.unwrap().unwrap();
    assert!(!info.has_pdf);
    let study = jobs
        .attach(&s.studies[0], b"%PDF-1.7 baixado")
        .await
        .unwrap()
        .unwrap();
    let path = store.root().join(study.pdf_path.unwrap());
    assert_eq!(std::fs::read(path).unwrap(), b"%PDF-1.7 baixado");
    // The study goes into the Markdown conversion.
    assert_eq!(
        store.next_markdown_job().await.unwrap().unwrap().uuid,
        s.studies[0]
    );
    // A PDF already present (uploaded by hand during the search) is not replaced.
    assert!(jobs
        .attach(&s.studies[0], b"%PDF outro")
        .await
        .unwrap()
        .is_none());

    let counts = store.open_access_counts().await.unwrap();
    assert_eq!((counts.with_pdf, counts.searchable), (1, 1));
    assert_eq!(
        store.open_access_targets().await.unwrap(),
        vec![s.studies[2].clone()]
    );
}

#[tokio::test]
async fn final_screenings_travel_between_reviewers() {
    let dir_a = tempfile::tempdir().unwrap();
    let a = setup(dir_a.path()).await;
    let sc = a
        .store
        .add_screening(
            ScreeningPhase::Final,
            screening("Ana final", ScreeningKind::Human, None),
        )
        .await
        .unwrap();
    a.store
        .set_screening_decision(
            &sc.uuid,
            &a.studies[0],
            Some(false),
            std::slice::from_ref(&a.ec),
        )
        .await
        .unwrap();
    let file = a.store.export_screening(&sc.uuid).await.unwrap();
    assert_eq!(file.screening.phase, ScreeningPhase::Final);

    // File from Phase 4, without the phase field: it is from the initial selection.
    let mut old = serde_json::to_value(&file).unwrap();
    old["screening"].as_object_mut().unwrap().remove("phase");
    let parsed: alr_store::ScreeningFile = serde_json::from_value(old).unwrap();
    assert_eq!(parsed.screening.phase, ScreeningPhase::Initial);

    let dir_b = tempfile::tempdir().unwrap();
    let b = setup(dir_b.path()).await;
    let text = serde_json::to_string(&file).unwrap();
    let imported = b
        .store
        .import_screening(&alr_store::parse_screening_file(&text).unwrap())
        .await
        .unwrap();
    assert_eq!(imported.screening.phase, ScreeningPhase::Final);
    assert_eq!(imported.matched, 1);
    assert!(b
        .store
        .screenings(ScreeningPhase::Initial)
        .await
        .unwrap()
        .is_empty());
    let finals = b.store.screenings(ScreeningPhase::Final).await.unwrap();
    assert_eq!(finals.len(), 1);
    assert_eq!(finals[0].progress.excluded, 1);
}

#[tokio::test]
async fn screening_studies_list_the_screening_decisions() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path()).await;
    let store = &s.store;

    let human = store
        .add_screening(
            ScreeningPhase::Final,
            screening("Revisora", ScreeningKind::Human, None),
        )
        .await
        .unwrap();
    store
        .set_screening_decision(
            &human.uuid,
            &s.studies[0],
            Some(true),
            std::slice::from_ref(&s.ic),
        )
        .await
        .unwrap();
    store
        .set_screening_decision(
            &human.uuid,
            &s.studies[1],
            Some(false),
            std::slice::from_ref(&s.ec),
        )
        .await
        .unwrap();

    // Only those included in the initial selection (S1 to S3), in code order.
    let list = store.screening_studies(&human.uuid).await.unwrap();
    assert_eq!(
        list.iter().map(|x| x.uuid.clone()).collect::<Vec<_>>(),
        s.studies[..3].to_vec()
    );
    assert!(list[0].answered && list[0].status == Some(true));
    assert_eq!(list[0].criteria.inclusion, vec![s.ic.clone()]);
    assert!(list[0].criteria.exclusion.is_empty());
    assert_eq!(list[1].status, Some(false));
    assert_eq!(list[1].criteria.exclusion, vec![s.ec.clone()]);
    assert!(!list[2].answered && !list[2].unparsed && !list[2].has_pdf);

    // Going back to N/A leaves the study pending and without criteria.
    store
        .set_screening_decision(&human.uuid, &s.studies[0], None, &[])
        .await
        .unwrap();
    let list = store.screening_studies(&human.uuid).await.unwrap();
    assert!(!list[0].answered);
    assert!(list[0].criteria.inclusion.is_empty());
}
