//! Extraction and quality assessment (Phase 6): fields and questions, runs over the studies
//! included in the final selection, AI responses with `_evidence`, human editing, and the
//! spreadsheets.

#![allow(clippy::unwrap_used)]

use alr_domain::extraction::{ExtractionError, FieldInput};
use alr_domain::quality::{QualityError, QualityOption, QuestionInput};
use alr_domain::screening::{Scope, ScreeningInput, ScreeningKind};
use alr_domain::steps::StepDetail;
use alr_domain::studies::StudyInput;
use alr_domain::templates::{TemplateInput, TemplateType};
use alr_domain::ProjectInfoUpdate;
use alr_store::{
    Actor, NewRun, ProjectStore, RunOutcome, RunPhase, RunPrepared, ScoreInput, StoreError,
    StudyImport, StudyQuery, ValueInput,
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
    /// S1 to S3: S1 and S2 included in the final selection, S3 excluded.
    studies: Vec<String>,
}

async fn setup(dir: &std::path::Path) -> Setup {
    let store = ProjectStore::create(dir, "RSL", actor()).await.unwrap();
    store
        .import_studies(StudyImport {
            studies: (1..=3)
                .map(|i| StudyInput {
                    name: format!("Study {i}"),
                    ..Default::default()
                })
                .collect(),
            search_string_uuid: None,
            registration_method: "Import".into(),
        })
        .await
        .unwrap();
    store.include_unclassified().await.unwrap();
    let studies = store.study_uuids(&StudyQuery::default()).await.unwrap();
    for (i, uuid) in studies.iter().enumerate() {
        store
            .set_final_decision(uuid, Some(i < 2), &[], None)
            .await
            .unwrap();
    }
    Setup { store, studies }
}

fn run(name: &str, kind: ScreeningKind, template: Option<&str>) -> NewRun {
    NewRun {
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
    }
}

fn field(code: Option<&str>, name: &str, value: Option<&str>) -> FieldInput {
    FieldInput {
        custom_id: code.map(String::from),
        name: name.into(),
        value: value.map(String::from),
        note: None,
    }
}

async fn full_text(store: &ProjectStore, dir: &std::path::Path, study: &str, text: &str) {
    let pdf = dir.join(format!("{study}.pdf"));
    std::fs::write(&pdf, b"%PDF-1.4").unwrap();
    store.attach_pdf(study, &pdf).await.unwrap();
    let job = store.next_markdown_job().await.unwrap().unwrap();
    store.save_markdown(&job, text).await.unwrap();
}

#[tokio::test]
async fn extraction_fields_runs_and_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path()).await;
    let store = &s.store;

    let aim = store
        .add_extraction_field(field(None, "Aim", Some("text")))
        .await
        .unwrap();
    assert_eq!(aim.custom_id, "ED1");
    let size = store
        .add_extraction_field(field(None, "Sample size", Some("number")))
        .await
        .unwrap();
    assert_eq!(size.custom_id, "ED2");
    let taken = store
        .add_extraction_field(field(Some("ED1"), "Other", None))
        .await
        .unwrap_err();
    assert!(matches!(
        taken,
        StoreError::Extraction(ExtractionError::FieldIdTaken { .. })
    ));

    // An extraction template; the AI receives the full text and the [[jsondata]].
    let template = store
        .add_template(TemplateInput {
            name: "Extraction".into(),
            kind: TemplateType::Extraction,
            template: "[[id]] [[title]]\n[[fullstudy]]\n[[jsondata]]".into(),
        })
        .await
        .unwrap()
        .uuid;
    let ai = store
        .add_run(
            RunPhase::Extraction,
            run("IA", ScreeningKind::Ollama, Some(&template)),
        )
        .await
        .unwrap();
    assert_eq!(ai.number, 1);
    // Only those included in the final selection.
    let targets = store.run_targets(&ai.uuid, true).await.unwrap();
    assert_eq!(targets, s.studies[..2].to_vec());

    let jobs = store.run_jobs();
    assert!(matches!(
        jobs.prepare(&ai.uuid, &s.studies[0]).await.unwrap(),
        RunPrepared::NoFullText { .. }
    ));
    full_text(
        store,
        dir.path(),
        &s.studies[0],
        "# Study 1\n\nThe aim was to reduce errors.",
    )
    .await;
    let RunPrepared::Ready(work) = jobs.prepare(&ai.uuid, &s.studies[0]).await.unwrap() else {
        panic!("the full text exists");
    };
    assert!(work.prompt.contains("The aim was to reduce errors."));
    assert!(work.prompt.contains("\"ED1\": null"), "{}", work.prompt);

    let content = r#"```json
{"ED1": "Reduce errors", "ED2": 120, "_evidence": {"ED1": ["The aim was to reduce errors."], "ED2": []}}
```"#;
    let answered = jobs
        .save(
            &ai.uuid,
            &s.studies[0],
            &RunOutcome {
                input_ai: Some(work.prompt.clone()),
                output_ai: Some(content.into()),
                content: Some(content.into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answered, 2);
    // The answered study leaves the pending ones.
    assert_eq!(
        store.run_targets(&ai.uuid, true).await.unwrap(),
        vec![s.studies[1].clone()]
    );

    let detail = store
        .extraction_detail(&ai.uuid, &s.studies[0])
        .await
        .unwrap();
    assert_eq!(detail.values[&aim.uuid].as_deref(), Some("Reduce errors"));
    assert_eq!(detail.values[&size.uuid].as_deref(), Some("120"));
    assert!(detail.reply.answered);
    assert_eq!(
        detail.reply.evidence[&aim.uuid],
        vec!["The aim was to reduce errors.".to_string()]
    );
    // In the outbox, the passages go as a JSON object (sync-api contract), not as text.
    let sent = store
        .outbox()
        .await
        .unwrap()
        .into_iter()
        .rev()
        .find(|e| e.entity == "extraction_study" && e.changed_fields.contains_key("evidence"))
        .unwrap();
    assert_eq!(
        sent.changed_fields["evidence"][aim.uuid.as_str()][0],
        "The aim was to reduce errors."
    );

    // The person corrects the AI's answer; an empty one becomes null.
    store
        .save_extraction_values(
            &ai.uuid,
            &s.studies[0],
            &[
                ValueInput {
                    field: aim.uuid.clone(),
                    value: Some("Reduce medication errors".into()),
                },
                ValueInput {
                    field: size.uuid.clone(),
                    value: Some(String::new()),
                },
            ],
        )
        .await
        .unwrap();
    let detail = store
        .extraction_detail(&ai.uuid, &s.studies[0])
        .await
        .unwrap();
    assert_eq!(
        detail.values[&aim.uuid].as_deref(),
        Some("Reduce medication errors")
    );
    assert_eq!(detail.values.get(&size.uuid).cloned().flatten(), None);

    let sheet = store.extraction_sheet(&ai.uuid).await.unwrap();
    assert_eq!(
        sheet.headers,
        vec!["Study ID", "Study Name", "Aim (ED1)", "Sample size (ED2)"]
    );
    assert_eq!(sheet.rows.len(), 2);
    assert_eq!(sheet.rows[0][2], "Reduce medication errors");

    let studies = store.run_studies(&ai.uuid).await.unwrap();
    assert_eq!(studies.len(), 2);
    assert!(studies[0].done && !studies[1].done);

    let step = store
        .step_statuses()
        .await
        .unwrap()
        .into_iter()
        .find(|x| x.step.key == "extraction")
        .unwrap();
    assert!(step.done);
    assert_eq!(step.detail, StepDetail::Extraction { runs: 1, total: 2 });

    // Deleting a field deletes its values.
    store.delete_extraction_field(&aim.uuid).await.unwrap();
    let detail = store
        .extraction_detail(&ai.uuid, &s.studies[0])
        .await
        .unwrap();
    assert!(!detail.values.contains_key(&aim.uuid));
}

fn question(text: &str, dimension: Option<&str>) -> QuestionInput {
    QuestionInput {
        custom_id: None,
        dimension: dimension.map(String::from),
        question: text.into(),
        options: vec![
            QualityOption {
                score: 0.0,
                description: Some("No".into()),
            },
            QualityOption {
                score: 1.0,
                description: Some("Yes".into()),
            },
            QualityOption {
                score: 0.5,
                description: Some("Partly".into()),
            },
        ],
    }
}

#[tokio::test]
async fn quality_questions_scores_and_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path()).await;
    let store = &s.store;

    // Turned off in the project information, the assessment does not accept questions.
    let off = store
        .add_quality_question(question("Clear aim?", None))
        .await
        .unwrap_err();
    assert!(matches!(off, StoreError::Quality(QualityError::Disabled)));
    store
        .update_info(ProjectInfoUpdate {
            name: "RSL".into(),
            description: None,
            objective: None,
            research_time_interval: None,
            area: None,
            type_of_publication: None,
            quality_assessment: true,
            sample_calibration: false,
        })
        .await
        .unwrap();

    let q1 = store
        .add_quality_question(question("Clear aim?", Some("Reporting")))
        .await
        .unwrap();
    let q2 = store
        .add_quality_question(question("Valid method?", Some("Method")))
        .await
        .unwrap();
    let views = store.quality_question_views().await.unwrap();
    assert_eq!(views[0].question.custom_id, "QA1");
    assert_eq!(views[0].max_score, 1.0);

    let human = store
        .add_run(
            RunPhase::Quality,
            run("Revisora", ScreeningKind::Human, None),
        )
        .await
        .unwrap();
    // The score must be one of the options.
    let bad = store
        .save_quality_scores(
            &human.uuid,
            &s.studies[0],
            &[ScoreInput {
                question: q1.clone(),
                score: Some(0.7),
                justification: None,
            }],
        )
        .await
        .unwrap_err();
    assert!(matches!(
        bad,
        StoreError::Quality(QualityError::InvalidScore { .. })
    ));
    let total = store
        .save_quality_scores(
            &human.uuid,
            &s.studies[0],
            &[
                ScoreInput {
                    question: q1.clone(),
                    score: Some(1.0),
                    justification: Some("Stated in the intro".into()),
                },
                ScoreInput {
                    question: q2.clone(),
                    score: Some(0.5),
                    justification: None,
                },
            ],
        )
        .await
        .unwrap();
    assert_eq!(total, 1.5);

    let detail = store
        .quality_detail(&human.uuid, &s.studies[0])
        .await
        .unwrap();
    assert_eq!(detail.scores[&q1].score, Some(1.0));
    assert_eq!(
        detail.scores[&q1].justification.as_deref(),
        Some("Stated in the intro")
    );

    // An empty score and justification delete the row.
    store
        .save_quality_scores(
            &human.uuid,
            &s.studies[0],
            &[ScoreInput {
                question: q2.clone(),
                score: None,
                justification: None,
            }],
        )
        .await
        .unwrap();
    let detail = store
        .quality_detail(&human.uuid, &s.studies[0])
        .await
        .unwrap();
    assert!(!detail.scores.contains_key(&q2));

    // The AI: a score outside the options becomes null, with the warning in the justification.
    let template = store
        .add_template(TemplateInput {
            name: "Qualidade".into(),
            kind: TemplateType::Quality,
            template: "[[id]] [[title]]\n[[qualityquestions]]\n[[fullstudy]]".into(),
        })
        .await
        .unwrap()
        .uuid;
    let ai = store
        .add_run(
            RunPhase::Quality,
            run("IA", ScreeningKind::Ollama, Some(&template)),
        )
        .await
        .unwrap();
    full_text(
        store,
        dir.path(),
        &s.studies[1],
        "The method was validated twice.",
    )
    .await;
    let jobs = store.run_jobs();
    let RunPrepared::Ready(work) = jobs.prepare(&ai.uuid, &s.studies[1]).await.unwrap() else {
        panic!("the full text exists");
    };
    assert!(work.prompt.contains("QA1"), "{}", work.prompt);
    let content = r#"{"QA1": {"score": 3, "justification": "Clear"}, "QA2": {"score": "1", "justification": "Validated"}, "_evidence": {"QA2": ["The method was validated twice."]}}"#;
    jobs.save(
        &ai.uuid,
        &s.studies[1],
        &RunOutcome {
            content: Some(content.into()),
            output_ai: Some(content.into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let detail = store.quality_detail(&ai.uuid, &s.studies[1]).await.unwrap();
    assert_eq!(detail.scores[&q1].score, None);
    assert!(detail.scores[&q1]
        .justification
        .as_deref()
        .unwrap()
        .starts_with("Score given by the AI is not one of the options: 3."));
    assert_eq!(detail.scores[&q2].score, Some(1.0));
    assert_eq!(
        detail.reply.evidence[&q2],
        vec!["The method was validated twice.".to_string()]
    );

    let sheet = store.quality_sheet(&ai.uuid).await.unwrap();
    assert!(sheet.headers.iter().any(|h| h == "Total"));
    assert_eq!(sheet.rows.len(), 2);

    // Both eligible studies have a score in some assessment: the step is done.
    let step = store
        .step_statuses()
        .await
        .unwrap()
        .into_iter()
        .find(|x| x.step.key == "qualityAssessment")
        .unwrap();
    assert_eq!(
        step.detail,
        StepDetail::Quality {
            runs: 2,
            assessed: 2,
            total: 2
        }
    );
    assert!(step.done);
}
