#![allow(clippy::unwrap_used)]

use alr_domain::calibration::{CalibrationError, CalibrationSettings, Seal};
use alr_domain::planning::{NumberedInput, NumberedKind};
use alr_domain::screening::{Scope, ScreeningError, ScreeningInput, ScreeningKind, ScreeningPhase};
use alr_domain::studies::StudyInput;
use alr_domain::templates::{TemplateInput, TemplateType};
use alr_domain::ProjectInfoUpdate;
use alr_store::{
    Actor, CalibrationStep, CriteriaPhase, IncludeNaOutcome, NewScreening, Prepared, ProjectStore,
    ScreeningOutcome, StoreError, StudyImport,
};
use serde_json::json;

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: Some("RA".into()),
    }
}

struct Setup {
    store: ProjectStore,
    template: String,
    ic: String,
    ec: String,
    studies: Vec<String>,
}

/// Project with `n` studies kept after the duplicates, an initial selection template, one inclusion
/// criterion, and one exclusion criterion.
async fn setup(dir: &std::path::Path, n: usize, calibration: bool) -> Setup {
    let store = ProjectStore::create(dir, "RSL", actor()).await.unwrap();
    store
        .import_studies(StudyImport {
            studies: (1..=n)
                .map(|i| StudyInput {
                    name: format!("Study {i}"),
                    abstract_text: Some(format!("Abstract {i}")),
                    ..Default::default()
                })
                .collect(),
            search_string_uuid: None,
            registration_method: "Import".into(),
        })
        .await
        .unwrap();
    store.include_unclassified().await.unwrap();
    let template = store
        .add_template(TemplateInput {
            name: "Likert".into(),
            kind: TemplateType::Initial,
            template:
                "[[id]] [[title]]\n[[abstract]]\n[[inclusioncriteria]]\n[[exclusioncriteria]]"
                    .into(),
        })
        .await
        .unwrap()
        .uuid;
    let ic = store
        .add_numbered(
            NumberedKind::InclusionCriterion,
            NumberedInput {
                custom_id: None,
                text: "About screening".into(),
                answer: None,
            },
        )
        .await
        .unwrap()
        .uuid;
    let ec = store
        .add_numbered(
            NumberedKind::ExclusionCriterion,
            NumberedInput {
                custom_id: None,
                text: "Not a study".into(),
                answer: None,
            },
        )
        .await
        .unwrap()
        .uuid;
    if calibration {
        let info = store.info().await.unwrap();
        store
            .update_info(ProjectInfoUpdate {
                name: info.name,
                description: info.description,
                objective: info.objective,
                research_time_interval: info.research_time_interval,
                area: info.area,
                type_of_publication: info.type_of_publication,
                quality_assessment: info.quality_assessment,
                sample_calibration: true,
            })
            .await
            .unwrap();
    }
    let studies = store
        .study_uuids(&alr_store::StudyQuery::default())
        .await
        .unwrap();
    Setup {
        store,
        template,
        ic,
        ec,
        studies,
    }
}

fn human(name: &str, scope: Scope) -> NewScreening {
    NewScreening {
        input: ScreeningInput {
            name: name.into(),
            kind: ScreeningKind::Human,
            scope,
            model_id: None,
            template_uuid: None,
            temperature: None,
            reasoning_effort: None,
            date: "2026-12-08".into(),
        },
        model_name: None,
        model_reasoning: None,
    }
}

fn ai(name: &str, scope: Scope, template: &str, temperature: f64) -> NewScreening {
    NewScreening {
        input: ScreeningInput {
            name: name.into(),
            kind: ScreeningKind::Ollama,
            scope,
            model_id: Some("llama3".into()),
            template_uuid: Some(template.into()),
            temperature: Some(temperature),
            reasoning_effort: None,
            date: "2026-12-08".into(),
        },
        model_name: Some("Llama 3".into()),
        model_reasoning: None,
    }
}

/// An Ollama response with a decision and scores.
fn answer(status: Option<bool>, ec_score: i64) -> ScreeningOutcome {
    let content = match status {
        Some(s) => format!(
            "{{\"status\": {}, \"criteria\": [{{\"id\": \"EC1\", \"score\": {ec_score}}}]}}",
            u8::from(s)
        ),
        None => "I don't know".into(),
    };
    ScreeningOutcome {
        status,
        input_ai: Some("prompt".into()),
        output_ai: Some(json!({ "message": { "content": content } }).to_string()),
        duration_ms: Some(10),
        total_tokens: Some(100),
        cost: Some(0.0),
        ..Default::default()
    }
}

#[tokio::test]
async fn screenings_record_decisions_and_criteria() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path(), 3, false).await;
    let store = &s.store;

    // Validations of the web's `store`.
    let mut no_template = ai("x", Scope::All, &s.template, 0.1);
    no_template.input.template_uuid = None;
    assert!(matches!(
        store
            .add_screening(ScreeningPhase::Initial, no_template)
            .await,
        Err(StoreError::Screening(ScreeningError::TemplateRequired))
    ));
    assert!(matches!(
        store
            .add_screening(ScreeningPhase::Initial, human("sample", Scope::Sample))
            .await,
        Err(StoreError::Screening(ScreeningError::SampleRequired))
    ));

    let h = store
        .add_screening(ScreeningPhase::Initial, human("Ana", Scope::All))
        .await
        .unwrap();
    assert_eq!(h.number, 1);
    assert_eq!(h.reviewer_name.as_deref(), Some("Revisora A"));
    let a = store
        .add_screening(
            ScreeningPhase::Initial,
            ai("Llama", Scope::All, &s.template, 0.0),
        )
        .await
        .unwrap();
    assert_eq!(a.number, 2);
    assert_eq!(a.template_name.as_deref(), Some("Likert"));

    store
        .set_screening_decision(
            &h.uuid,
            &s.studies[0],
            Some(false),
            std::slice::from_ref(&s.ec),
        )
        .await
        .unwrap();
    // A criterion of another type does not count for the decision.
    assert!(store
        .set_screening_decision(
            &h.uuid,
            &s.studies[1],
            Some(false),
            std::slice::from_ref(&s.ic)
        )
        .await
        .is_err());

    // The task builds the prompt with the study and the criteria.
    let jobs = store.screening_jobs();
    let Prepared::Ready(work) = jobs.prepare(&a.uuid, &s.studies[0]).await.unwrap() else {
        panic!("task without a prompt")
    };
    assert!(work
        .prompt
        .starts_with("S1 Study 1\nAbstract 1\nIC1 - About screening"));
    let mut out = answer(Some(false), 7);
    out.criteria = work.criteria.applying(
        Some(false),
        &alr_domain::screening::parse_criteria(out.output_ai.as_deref()),
    );
    assert_eq!(out.criteria, vec![s.ec.clone()]);
    jobs.save(&a.uuid, &s.studies[0], &out).await.unwrap();
    jobs.save(
        &a.uuid,
        &s.studies[1],
        &ScreeningOutcome::failure(None, "no connection"),
    )
    .await
    .unwrap();

    let list = store.screenings(ScreeningPhase::Initial).await.unwrap();
    assert_eq!(list[0].progress.total, 3);
    assert_eq!(list[0].progress.excluded, 1);
    assert_eq!(list[1].progress.answered, 2);
    assert_eq!(list[1].progress.unparsed, 1);
    assert_eq!(list[1].progress.tokens, 100);

    let per_study = store
        .study_screenings(ScreeningPhase::Initial, &s.studies[0])
        .await
        .unwrap();
    assert_eq!(per_study.len(), 2);
    assert_eq!(per_study[0].criteria.exclusion, vec![s.ec.clone()]);
    assert_eq!(per_study[1].status, Some(false));
    assert_eq!(per_study[1].scores[0].score, 7);
    assert!(per_study[1]
        .content
        .as_deref()
        .unwrap()
        .contains("criteria"));
    let failed = store
        .study_screenings(ScreeningPhase::Initial, &s.studies[1])
        .await
        .unwrap();
    assert_eq!(failed[1].error.as_deref(), Some("no connection"));
    assert!(failed[1].answered);

    // Pending: only the study without a decision in this screening (the one with an error counts as
    // pending).
    assert_eq!(
        store.screening_targets(&a.uuid, true).await.unwrap(),
        vec![s.studies[1].clone(), s.studies[2].clone()]
    );
    assert_eq!(
        store.screening_targets(&h.uuid, false).await.unwrap(),
        Vec::<String>::new()
    );

    // Spreadsheet of the screening.
    let (sc, rows) = store.screening_export(&a.uuid).await.unwrap();
    assert_eq!(sc.name, "Llama");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].custom_id, "S1");

    // Only the date changes; deleting takes the responses and criteria.
    let moved = store
        .update_screening_date(&a.uuid, "2026-12-01")
        .await
        .unwrap();
    assert_eq!(moved.date, "2026-12-01");
    store.delete_screening(&a.uuid).await.unwrap();
    assert_eq!(
        store
            .screenings(ScreeningPhase::Initial)
            .await
            .unwrap()
            .len(),
        1
    );
    let again = store
        .add_screening(
            ScreeningPhase::Initial,
            ai("Outra", Scope::All, &s.template, 0.0),
        )
        .await
        .unwrap();
    assert_eq!(again.number, 3, "numbers do not come back");
}

#[tokio::test]
async fn initial_decisions_follow_the_origin_rules() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path(), 3, false).await;
    let store = &s.store;

    let study = store
        .set_initial_decision(
            &s.studies[0],
            Some(true),
            std::slice::from_ref(&s.ic),
            Some("  ok  "),
        )
        .await
        .unwrap();
    assert_eq!(study.initial_status, Some(true));
    let (origin, comment) = store.initial_note(&s.studies[0]).await.unwrap();
    assert_eq!(origin.map(|o| o.as_str()), Some("human"));
    assert_eq!(comment.as_deref(), Some("ok"));
    assert_eq!(
        store
            .study_criteria(&s.studies[0], CriteriaPhase::Initial)
            .await
            .unwrap()
            .inclusion,
        vec![s.ic.clone()]
    );

    // An empty comment deletes it.
    store
        .set_initial_decision(&s.studies[0], Some(true), &[], Some("  "))
        .await
        .unwrap();
    assert_eq!(store.initial_note(&s.studies[0]).await.unwrap().1, None);

    // "Include all N/A".
    assert_eq!(
        store.include_initial_na(false).await.unwrap(),
        IncludeNaOutcome::Included { count: 2 }
    );
    let (origin, _) = store.initial_note(&s.studies[1]).await.unwrap();
    assert_eq!(origin.map(|o| o.as_str()), Some("na_bulk"));
    let included = store.initial_included().await.unwrap();
    assert_eq!(included.len(), 3);
    assert_eq!(included[0].decision_source, "Human");
    assert_eq!(
        included[1].decision_source,
        "Included with \"include all N/A\""
    );
}

#[tokio::test]
async fn sample_calibration_from_draw_to_consolidation() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(dir.path(), 20, true).await;
    let store = &s.store;

    assert_eq!(
        store.calibration_state().await.unwrap().step,
        CalibrationStep::Draw
    );
    store
        .save_calibration_settings(CalibrationSettings {
            recall: 0.5,
            kappa: 0.0,
            min_included: 1,
            margin: 0.0,
            fraction: 0.2,
            require_ci: false,
        })
        .await
        .unwrap();

    let state = store.draw_calibration(0.25, Some(42)).await.unwrap();
    let view = state.calibration.as_ref().unwrap();
    assert_eq!(view.sample_size, 5);
    assert_eq!(view.rest_size, 15);
    assert_eq!(state.step, CalibrationStep::Humans);
    assert!(matches!(
        store.draw_calibration(0.25, Some(42)).await,
        Err(StoreError::Calibration(CalibrationError::AlreadyDrawn))
    ));

    // Same seed, same studies; enlarging keeps those already drawn.
    let flags = store.calibration_flags().await.unwrap();
    assert_eq!(flags.sample.len(), 5);
    assert_eq!(store.enlarge_calibration(0.5).await.unwrap(), 5);
    let bigger = store.calibration_flags().await.unwrap();
    assert!(flags.sample.is_subset(&bigger.sample));
    let sample: Vec<String> = s
        .studies
        .iter()
        .filter(|u| bigger.sample.contains(*u))
        .cloned()
        .collect();
    let rest: Vec<String> = s
        .studies
        .iter()
        .filter(|u| !bigger.sample.contains(*u))
        .cloned()
        .collect();
    assert_eq!(sample.len(), 10);

    // Two people screen the sample; the reference decision is the study's.
    let h1 = store
        .add_screening(ScreeningPhase::Initial, human("Ana", Scope::Sample))
        .await
        .unwrap();
    let h2 = store
        .add_screening(ScreeningPhase::Initial, human("Bia", Scope::Sample))
        .await
        .unwrap();
    for (i, study) in sample.iter().enumerate() {
        let include = i % 2 == 0;
        store
            .set_screening_decision(&h1.uuid, study, Some(include), &[])
            .await
            .unwrap();
        // Bia disagrees on the first study.
        let other = if i == 0 { !include } else { include };
        store
            .set_screening_decision(&h2.uuid, study, Some(other), &[])
            .await
            .unwrap();
        store
            .set_initial_decision(study, Some(include), &[], None)
            .await
            .unwrap();
    }
    let state = store.calibration_state().await.unwrap();
    let view = state.calibration.as_ref().unwrap();
    assert_eq!(view.humans.compared, 10);
    assert_eq!(view.humans.divergent, 1);
    assert_eq!(state.step, CalibrationStep::Ai);
    assert_eq!(store.calibration_flags().await.unwrap().divergent.len(), 1);

    // One AI configuration gets everything right on the sample.
    let cfg = store
        .add_screening(
            ScreeningPhase::Initial,
            ai("Llama t0.7", Scope::Sample, &s.template, 0.7),
        )
        .await
        .unwrap();
    assert_eq!(cfg.calibration_uuid.as_deref(), Some(view.uuid.as_str()));
    let jobs = store.screening_jobs();
    for (i, study) in sample.iter().enumerate() {
        jobs.save(&cfg.uuid, study, &answer(Some(i % 2 == 0), 7))
            .await
            .unwrap();
    }
    let state = store.calibration_state().await.unwrap();
    let view = state.calibration.as_ref().unwrap();
    assert_eq!(view.configs[0].evaluation.seal, Seal::Approved);
    assert_eq!(view.suggested.as_deref(), Some(cfg.uuid.as_str()));
    assert_eq!(state.step, CalibrationStep::Apply);
    assert!(matches!(
        store.delete_calibration().await,
        Err(StoreError::Calibration(CalibrationError::HasScreenings))
    ));
    assert!(matches!(
        store.apply_calibration(&h1.uuid, false, 1).await,
        Err(StoreError::Calibration(CalibrationError::NotAConfig))
    ));

    // Applied to the rest in two runs.
    let runs = store.apply_calibration(&cfg.uuid, false, 2).await.unwrap();
    assert_eq!(runs.len(), 2);
    let run1 = store.screening(&runs[0]).await.unwrap();
    assert_eq!(run1.screening.name, "Llama t0.7 (rest, run 1)");
    assert_eq!(run1.screening.scope, Scope::Rest);
    assert_eq!(run1.progress.total, 10);
    assert_eq!(
        store.calibration_state().await.unwrap().step,
        CalibrationStep::Consolidate
    );

    // Rest: included, firm exclusion, weak exclusion, disagreement, unreadable, decided by a
    // person, and without a response.
    let both = |status: Option<bool>, score: i64| (answer(status, score), answer(status, score));
    let cases = [
        both(Some(true), 1),
        both(Some(false), 7),
        both(Some(false), 4),
        (answer(Some(true), 1), answer(Some(false), 7)),
        both(None, 0),
        both(Some(true), 1),
    ];
    for (study, (a, b)) in rest.iter().zip(cases.iter()) {
        jobs.save(&runs[0], study, a).await.unwrap();
        jobs.save(&runs[1], study, b).await.unwrap();
    }
    // Study 6: decided by a person before the consolidation.
    store
        .set_initial_decision(&rest[5], Some(false), &[], None)
        .await
        .unwrap();
    // A note on an open decision stays at the end of the comment.
    store
        .set_initial_decision(&rest[2], None, &[], Some("read the full text"))
        .await
        .unwrap();
    // The same AI criteria in both runs.
    let ec_uuid = s.ec.clone();
    let mut firm = answer(Some(false), 7);
    firm.criteria = vec![ec_uuid.clone()];
    jobs.save(&runs[0], &rest[1], &firm).await.unwrap();

    let summary = store.consolidate_calibration().await.unwrap();
    assert_eq!(summary["included"], json!(1));
    assert_eq!(summary["excluded"], json!(1));
    assert_eq!(summary["review"], json!(3));
    assert_eq!(summary["review_reasons"]["weak_exclusion"], json!(1));
    assert_eq!(summary["review_reasons"]["disagreement"], json!(1));
    assert_eq!(summary["review_reasons"]["unparsed"], json!(1));
    assert_eq!(summary["kept_human"], json!(1));
    assert_eq!(summary["pending"], json!(4));
    assert_eq!(summary["total"], json!(10));

    let (origin, comment) = store.initial_note(&rest[0]).await.unwrap();
    assert_eq!(origin.map(|o| o.as_str()), Some("ai"));
    assert!(comment
        .unwrap()
        .starts_with("Included by the AI screening \"Llama t0.7 (rest, run 1)\", \"Llama t0.7 (rest, run 2)\" after the sample calibration."));
    assert_eq!(
        store
            .study_criteria(&rest[1], CriteriaPhase::Initial)
            .await
            .unwrap()
            .exclusion,
        vec![ec_uuid]
    );
    let (origin, comment) = store.initial_note(&rest[2]).await.unwrap();
    assert_eq!(origin.map(|o| o.as_str()), Some("review"));
    let comment = comment.unwrap();
    assert!(comment.contains("weak exclusion (no criterion with an extreme score)"));
    assert!(comment.ends_with("\nread the full text"));
    assert_eq!(store.pending_review().await.unwrap(), 3);
    assert_eq!(
        store.calibration_state().await.unwrap().step,
        CalibrationStep::Done
    );

    // Initial selection table: calibration views and the decision of a screening.
    let page = |q: alr_store::StudyQuery| async move { store.study_page(&q).await.unwrap() };
    let base = alr_store::StudyQuery {
        initial_phase: true,
        ..Default::default()
    };
    let review = page(alr_store::StudyQuery {
        calibration: Some(alr_store::CalibrationFilter::Review),
        ..base.clone()
    })
    .await;
    assert_eq!(review.filtered, 3);
    let divergent = page(alr_store::StudyQuery {
        calibration: Some(alr_store::CalibrationFilter::Divergent),
        ..base.clone()
    })
    .await;
    assert_eq!(divergent.filtered, 1);
    assert!(divergent.rows[0].divergent && divergent.rows[0].in_sample);
    let excluded_by_bia = page(alr_store::StudyQuery {
        screening: Some(h2.uuid.clone()),
        screening_status: Some(alr_store::StatusFilter::Exclude),
        ..base.clone()
    })
    .await;
    assert_eq!(
        excluded_by_bia.filtered, 6,
        "Ana's 5 exclusions and the disagreement"
    );
    assert_eq!(excluded_by_bia.rows[0].screening_status, Some(false));
    let ai = page(alr_store::StudyQuery {
        calibration: Some(alr_store::CalibrationFilter::Ai),
        ..base.clone()
    })
    .await;
    assert_eq!(ai.filtered, 2);
    assert_eq!(ai.rows[0].initial_origin.as_deref(), Some("ai"));

    // Reviewing a flagged case makes it "reviewed"; including the N/A asks for confirmation.
    store
        .set_initial_decision(&rest[2], Some(true), &[], None)
        .await
        .unwrap();
    assert_eq!(
        store
            .initial_note(&rest[2])
            .await
            .unwrap()
            .0
            .map(|o| o.as_str()),
        Some("reviewed")
    );
    assert_eq!(
        store.include_initial_na(false).await.unwrap(),
        IncludeNaOutcome::NeedsConfirmation { pending: 2 }
    );
    assert_eq!(
        store.include_initial_na(true).await.unwrap(),
        IncludeNaOutcome::Included { count: 6 }
    );

    // The "Initial selection" step is complete.
    let steps = store.step_statuses().await.unwrap();
    let initial = steps
        .iter()
        .find(|st| st.step.key == "initialSelection")
        .unwrap();
    assert!(initial.done);
}

/// A project created before Phase 4 (migrations 1 to 5) with studies and marked criteria opens,
/// migrates without breaking references, and now accepts the source `na_bulk`.
#[tokio::test]
async fn projects_from_before_phase_4_are_migrated() {
    use sqlx::{ConnectOptions, Connection};
    use std::str::FromStr;

    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "Antigo", actor())
        .await
        .unwrap();
    let root = store.root().to_path_buf();
    store.close().await;
    for name in ["project.db", "project.db-wal", "project.db-shm"] {
        let _ = std::fs::remove_file(root.join(name));
    }

    // Database with only migrations 1 to 5.
    let old = tempfile::tempdir().unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(&source).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.as_str() < "0006" {
            std::fs::copy(&path, old.path().join(&name)).unwrap();
        }
    }
    let mut conn = sqlx::sqlite::SqliteConnectOptions::from_str("sqlite:")
        .unwrap()
        .filename(root.join("project.db"))
        .create_if_missing(true)
        .foreign_keys(true)
        .connect()
        .await
        .unwrap();
    sqlx::migrate::Migrator::new(old.path())
        .await
        .unwrap()
        .run(&mut conn)
        .await
        .unwrap();
    let t = "2026-01-01T00:00:00Z";
    for sql in [
        format!("INSERT INTO schema_info (key, value) VALUES ('format', '{}')", alr_store::FORMAT),
        format!("INSERT INTO project (id, uuid, name, created_at, updated_at) VALUES (1, 'p', 'Antigo', '{t}', '{t}')"),
        format!("INSERT INTO inclusion_criteria (uuid, custom_id, inclusion_criteria, created_at, updated_at) VALUES ('ic', 'IC1', 'x', '{t}', '{t}')"),
        format!("INSERT INTO studies (uuid, custom_id, name, duplicates_status, initial_status, initial_origin, created_at, updated_at) VALUES ('s1', 'S1', 'Um', 1, 1, 'human', '{t}', '{t}')"),
        format!("INSERT INTO studies (uuid, custom_id, name, duplicates_status, created_at, updated_at) VALUES ('s2', 'S2', 'Dois', 1, '{t}', '{t}')"),
        format!("INSERT INTO study_inclusion_criteria (uuid, study_uuid, criterion_uuid, type, created_at, updated_at) VALUES ('pv', 's1', 'ic', 'initial', '{t}', '{t}')"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&mut conn).await.unwrap();
    }
    let rowid: i64 = sqlx::query_scalar("SELECT rowid FROM studies WHERE uuid = 's2'")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();

    let store = ProjectStore::open(&root, actor()).await.unwrap();
    let study = store.study("s1").await.unwrap();
    assert_eq!(study.initial_status, Some(true));
    assert_eq!(
        store
            .study_criteria("s1", CriteriaPhase::Initial)
            .await
            .unwrap()
            .inclusion,
        vec!["ic".to_string()]
    );
    assert_eq!(
        store.include_initial_na(false).await.unwrap(),
        IncludeNaOutcome::Included { count: 1 }
    );
    assert_eq!(
        store
            .initial_note("s2")
            .await
            .unwrap()
            .0
            .map(|o| o.as_str()),
        Some("na_bulk")
    );
    // The rowid (basis of the sample draw) is the same as before.
    let order = store
        .study_uuids(&alr_store::StudyQuery::default())
        .await
        .unwrap();
    assert_eq!(order, vec!["s1".to_string(), "s2".to_string()]);
    assert_eq!(rowid, 2);
}

/// Two people with separate copies of the project: one's screening goes to the other through the
/// exchange file, matching the studies by DOI or title and the criteria by code.
#[tokio::test]
async fn screenings_travel_between_reviewers() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = setup(dir_a.path(), 4, false).await;
    let b = setup(dir_b.path(), 4, false).await;
    let bia = Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000002".into(),
        name: "Revisora B".into(),
        initials: Some("RB".into()),
    };
    // B's copy is opened by Bia.
    let root_b = b.store.root().to_path_buf();
    b.store.close().await;
    let store_b = ProjectStore::open(&root_b, bia).await.unwrap();

    let mine = store_b
        .add_screening(ScreeningPhase::Initial, human("Bia", Scope::All))
        .await
        .unwrap();
    // The uuids of the studies differ in the two copies: the title is used.
    let b_studies = store_b
        .study_uuids(&alr_store::StudyQuery::default())
        .await
        .unwrap();
    store_b
        .set_screening_decision(
            &mine.uuid,
            &b_studies[0],
            Some(false),
            std::slice::from_ref(&b.ec),
        )
        .await
        .unwrap();
    store_b
        .set_screening_decision(
            &mine.uuid,
            &b_studies[1],
            Some(true),
            std::slice::from_ref(&b.ic),
        )
        .await
        .unwrap();

    let file = store_b.export_screening(&mine.uuid).await.unwrap();
    assert_eq!(file.reviewer.name, "Revisora B");
    assert_eq!(file.studies.len(), 2);
    assert_eq!(file.studies[0].exclusion, vec!["EC1".to_string()]);
    let text = serde_json::to_string(&file).unwrap();
    let parsed = alr_store::parse_screening_file(&text).unwrap();

    let result = a.store.import_screening(&parsed).await.unwrap();
    assert!(!result.updated);
    assert_eq!(result.matched, 2);
    assert!(result.unmatched.is_empty());
    assert_eq!(
        result.screening.reviewer_name.as_deref(),
        Some("Revisora B")
    );
    let per_study = a
        .store
        .study_screenings(ScreeningPhase::Initial, &a.studies[0])
        .await
        .unwrap();
    assert_eq!(per_study[0].status, Some(false));
    assert_eq!(per_study[0].criteria.exclusion, vec![a.ec.clone()]);

    // Bia continues and sends it again: the same screening is updated.
    store_b
        .set_screening_decision(&mine.uuid, &b_studies[2], Some(true), &[])
        .await
        .unwrap();
    let again = store_b.export_screening(&mine.uuid).await.unwrap();
    let result = a.store.import_screening(&again).await.unwrap();
    assert!(result.updated);
    assert_eq!(result.matched, 3);
    assert_eq!(
        a.store
            .screenings(ScreeningPhase::Initial)
            .await
            .unwrap()
            .len(),
        1
    );

    // Kappa between Ana and Bia.
    let ana = a
        .store
        .add_screening(ScreeningPhase::Initial, human("Ana", Scope::All))
        .await
        .unwrap();
    for (i, status) in [false, false, true].into_iter().enumerate() {
        a.store
            .set_screening_decision(&ana.uuid, &a.studies[i], Some(status), &[])
            .await
            .unwrap();
    }
    let k = a
        .store
        .compare_screenings(&ana.uuid, &result.screening.uuid)
        .await
        .unwrap();
    assert_eq!(k.compared, 3);
    assert_eq!(k.divergent, vec![a.studies[1].clone()]);
    assert!(k.kappa.unwrap() > 0.3 && k.kappa.unwrap() < 0.5);
}
