//! Report and PRISMA 2020 (Phase 7): the flow computed from the decisions, the adjustments and the
//! checklist stored in the project, the steps, and the report data.

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};

use alr_domain::planning::{NumberedInput, NumberedKind, SearchStringInput};
use alr_domain::prisma::{Answer, FlowAdjustments, PrismaError};
use alr_domain::studies::StudyInput;
use alr_store::{Actor, ProjectStore, StoreError, StudyImport, StudyQuery};

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: Some("RA".into()),
    }
}

fn numbered(text: &str) -> NumberedInput {
    NumberedInput {
        custom_id: None,
        text: text.into(),
        answer: None,
    }
}

#[tokio::test]
async fn prisma_flow_checklist_and_report() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "Minha RSL", actor())
        .await
        .unwrap();
    let scopus = store
        .add_search_string(SearchStringInput {
            database: "Scopus".into(),
            api_source: None,
            string: "llm AND screening".into(),
        })
        .await
        .unwrap()
        .uuid;
    store
        .import_studies(StudyImport {
            studies: (1..=5)
                .map(|i| StudyInput {
                    name: format!("Study {i}"),
                    abstract_text: Some(format!("Abstract {i}")),
                    ..Default::default()
                })
                .collect(),
            search_string_uuid: Some(scopus),
            registration_method: "Import".into(),
        })
        .await
        .unwrap();
    let ec = store
        .add_numbered(NumberedKind::ExclusionCriterion, numbered("Not a study"))
        .await
        .unwrap()
        .uuid;
    let rq = store
        .add_numbered(NumberedKind::ResearchQuestion, numbered("What?"))
        .await
        .unwrap();
    let s = store.study_uuids(&StudyQuery::default()).await.unwrap();
    // S1 duplicate; S2 excluded in the initial selection; S3, S4, and S5 included; S3 included in
    // the final selection, S4 excluded with EC1; S5 without a PDF or a final decision (not
    // retrieved).
    store
        .set_duplicates_decision(&s[0], Some(false), &[])
        .await
        .unwrap();
    for uuid in &s[1..] {
        store
            .set_duplicates_decision(uuid, Some(true), &[])
            .await
            .unwrap();
    }
    store
        .set_initial_decision(&s[1], Some(false), &[], None)
        .await
        .unwrap();
    for uuid in &s[2..] {
        store
            .set_initial_decision(uuid, Some(true), &[], None)
            .await
            .unwrap();
    }
    store
        .set_final_decision(&s[2], Some(true), &[], None)
        .await
        .unwrap();
    store
        .set_final_decision(&s[3], Some(false), std::slice::from_ref(&ec), None)
        .await
        .unwrap();

    let view = store.prisma_view().await.unwrap();
    let n = view.flow.numbers;
    assert_eq!(view.flow.identified, 5);
    assert_eq!(view.flow.databases[0].name, "Scopus");
    assert_eq!((n.duplicates, n.screened, n.screening_excluded), (1, 4, 1));
    assert_eq!((n.sought, n.not_retrieved, n.assessed), (3, 1, 2));
    assert_eq!((n.assessed_excluded, n.included), (1, 1));
    assert_eq!(view.flow.reasons[0].label, "EC1: Not a study");
    assert!(view.svg.contains("(n = 5)"));
    assert_eq!(view.checklist.len(), 42);
    let item6 = view.checklist.iter().find(|r| r.id == "6").unwrap();
    assert!(item6
        .suggestion
        .as_deref()
        .unwrap()
        .starts_with("Scopus: 5 records imported on "));

    // Adjustments: derived numbers follow; a number out of range is refused.
    let view = store
        .save_prisma_flow(FlowAdjustments {
            numbers: BTreeMap::from([("registers".into(), 2)]),
            reasons_text: "Wrong design: 1".into(),
        })
        .await
        .unwrap();
    assert_eq!(view.flow.numbers.screened, 6);
    assert_eq!(view.flow.reasons[0].label, "Wrong design");
    assert_eq!(view.adjustments.numbers.get("registers"), Some(&2));
    let err = store
        .save_prisma_flow(FlowAdjustments {
            numbers: BTreeMap::from([("registers".into(), -3)]),
            reasons_text: String::new(),
        })
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        StoreError::Prisma(PrismaError::NumberOutOfRange)
    ));
    assert!(store
        .prisma_svg(true)
        .await
        .unwrap()
        .contains(">Minha RSL</text>"));

    // Checklist and steps.
    let answered = store
        .save_prisma_checklist(HashMap::from([
            (
                "1".to_string(),
                Answer {
                    status: "reported".into(),
                    location: "Title".into(),
                    notes: String::new(),
                },
            ),
            (
                "2".to_string(),
                Answer {
                    status: "not_reported".into(),
                    ..Answer::default()
                },
            ),
        ]))
        .await
        .unwrap();
    assert_eq!(answered, 1);
    let rows = store.prisma_checklist().await.unwrap();
    assert_eq!(rows[0].location, "Title");
    assert_eq!(rows[1].status, "not_reported");
    let steps = store.step_statuses().await.unwrap();
    let prisma = steps.iter().find(|s| s.step.key == "prisma").unwrap();
    assert!(!prisma.done);
    let report = steps.iter().find(|s| s.step.key == "report").unwrap();
    assert!(!report.done);
    store
        .update_numbered(
            NumberedKind::ResearchQuestion,
            &rq.uuid,
            NumberedInput {
                custom_id: Some(rq.custom_id.clone()),
                text: "What?".into(),
                answer: Some("This.".into()),
            },
        )
        .await
        .unwrap();
    let steps = store.step_statuses().await.unwrap();
    assert!(steps.iter().find(|s| s.step.key == "report").unwrap().done);

    // Report.
    let report = store.project_report().await.unwrap();
    assert_eq!(report.studies.len(), 5);
    assert_eq!(report.studies[3].final_status, Some(false));
    assert_eq!(report.studies[3].criteria["final"].exclusion, vec!["EC1"]);
    assert_eq!(
        report.research_questions[0].answer.as_deref(),
        Some("This.")
    );
    assert_eq!(report.reviewers, vec!["Revisora A"]);
    assert_eq!(report.sankey.total, 5);
    assert_eq!(report.sankey.passed_to_final, 3);
    assert_eq!(report.sankey.final_excluded, 1);
    assert!(report.quality.is_none());
    assert!(report.calibration.is_none());
}
