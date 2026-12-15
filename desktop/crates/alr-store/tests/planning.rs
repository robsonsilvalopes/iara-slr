#![allow(clippy::unwrap_used)]

use alr_domain::exchange::{self, Counts, Section, SectionResult};
use alr_domain::framework::FrameworkInput;
use alr_domain::planning::{ApiSource, NumberedInput, NumberedKind, SearchStringInput};
use alr_domain::templates::{TemplateInput, TemplateType};
use alr_store::{templates_of, to_pretty_json, Actor, OutboxOp, ProjectStore, StoreError};
use serde_json::json;

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: Some("RA".into()),
    }
}

fn rq(text: &str, id: Option<&str>) -> NumberedInput {
    NumberedInput {
        custom_id: id.map(str::to_string),
        text: text.into(),
        answer: None,
    }
}

#[tokio::test]
async fn numbered_items_get_next_codes_and_soft_delete() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let kind = NumberedKind::ResearchQuestion;

    let a = store.add_numbered(kind, rq(" What? ", None)).await.unwrap();
    let b = store
        .add_numbered(kind, rq("How?", Some("RQ7")))
        .await
        .unwrap();
    let c = store.add_numbered(kind, rq("Why?", None)).await.unwrap();
    assert_eq!((a.custom_id.as_str(), a.text.as_str()), ("RQ1", "What?"));
    assert_eq!(b.custom_id, "RQ7");
    assert_eq!(c.custom_id, "RQ8");

    let updated = store
        .update_numbered(
            kind,
            &a.uuid,
            NumberedInput {
                custom_id: Some("RQ1".into()),
                text: "What exactly?".into(),
                answer: Some("Something".into()),
            },
        )
        .await
        .unwrap();
    assert_eq!(updated.answer.as_deref(), Some("Something"));
    // Without `answer`, the answer stays.
    let kept = store
        .update_numbered(kind, &a.uuid, rq("What exactly?", Some("RQ1")))
        .await
        .unwrap();
    assert_eq!(kept.answer.as_deref(), Some("Something"));

    store.delete_numbered(kind, &b.uuid).await.unwrap();
    let ids: Vec<_> = store
        .numbered_items(kind)
        .await
        .unwrap()
        .into_iter()
        .map(|i| i.custom_id)
        .collect();
    assert_eq!(ids, vec!["RQ1", "RQ8"]);
    assert!(matches!(
        store.delete_numbered(kind, &b.uuid).await,
        Err(StoreError::NotFound)
    ));

    let outbox = store.outbox().await.unwrap();
    let last = outbox.last().unwrap();
    assert_eq!(
        (last.entity.as_str(), last.op),
        ("research_question", OutboxOp::Delete)
    );
    let update = outbox
        .iter()
        .find(|e| e.entity == "research_question" && e.op == OutboxOp::Update)
        .unwrap();
    let keys: Vec<_> = update.changed_fields.keys().cloned().collect();
    assert_eq!(keys, vec!["research_question", "answer"]);

    // Criteria have no answer.
    let ic = store
        .add_numbered(
            NumberedKind::InclusionCriterion,
            NumberedInput {
                answer: Some("x".into()),
                ..rq("Primary studies", None)
            },
        )
        .await
        .unwrap();
    assert_eq!((ic.custom_id.as_str(), ic.answer), ("IC1", None));
}

#[tokio::test]
async fn framework_and_steps() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let fw = store
        .save_framework(FrameworkInput {
            framework: Some("pcc".into()),
            elements: vec![
                json!({"key": "P", "description": "Students", "keywords": "student; learner", "search": true}),
                json!({"key": "C", "description": "LLMs", "keywords": ["ChatGPT"], "search": true}),
                json!({"key": "C", "description": "Higher education"}),
            ],
            date_limit: true,
            date_from: Some("2020-01-01".into()),
            date_to: Some("2025-12-31".into()),
        })
        .await
        .unwrap();
    assert_eq!(store.framework().await.unwrap(), fw);
    assert_eq!(fw.elements[0].keywords, vec!["student", "learner"]);
    assert!(fw
        .search_drafts()
        .drafts
        .iter()
        .any(|d| d.text.contains("PUBYEAR")));

    let steps = store.step_statuses().await.unwrap();
    let framework = steps
        .iter()
        .find(|s| s.step.key == "questionFramework")
        .unwrap();
    assert!(framework.done);

    // Without a framework, the elements go away and the dates stay.
    let cleared = store
        .save_framework(FrameworkInput {
            framework: None,
            date_from: Some("2020-01-01".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(cleared.elements.is_empty() && !cleared.date_limit);
    assert_eq!(cleared.date_from.as_deref(), Some("2020-01-01"));
}

async fn fill(store: &ProjectStore) {
    let info_update = alr_domain::ProjectInfoUpdate {
        name: "Fonte".into(),
        description: Some("A review".into()),
        objective: Some("Mapear / comparar".into()),
        research_time_interval: Some("2020-2025".into()),
        area: None,
        type_of_publication: Some("Journals".into()),
        quality_assessment: true,
        sample_calibration: false,
    };
    store.update_info(info_update).await.unwrap();

    store
        .add_numbered(NumberedKind::ResearchQuestion, rq("Quais modelos?", None))
        .await
        .unwrap();
    store
        .add_numbered(
            NumberedKind::ExclusionCriterion,
            rq("Not a primary study", None),
        )
        .await
        .unwrap();
    store
        .add_search_string(SearchStringInput {
            database: "Scopus".into(),
            api_source: Some(ApiSource::Scopus),
            string: "TITLE-ABS-KEY(\"large language model\")".into(),
        })
        .await
        .unwrap();
    for kind in [
        TemplateType::Quality,
        TemplateType::Final,
        TemplateType::Initial,
    ] {
        store
            .add_template(TemplateInput {
                name: format!("{} default", kind.as_str()),
                kind,
                template: kind.example(),
            })
            .await
            .unwrap();
    }
    store
        .save_framework(FrameworkInput {
            framework: Some("pico".into()),
            elements: vec![json!({"key": "P", "description": "Adultos", "keywords": "adult"})],
            ..Default::default()
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn export_matches_web_layout_and_imports_back() {
    let dir = tempfile::tempdir().unwrap();
    let source = ProjectStore::create(dir.path(), "Fonte", actor())
        .await
        .unwrap();
    fill(&source).await;
    // The web import adds quality questions; here they come in through the import.
    let quality = exchange::parse(
        &json!({
            "format": "ai-litreview-project",
            "quality_assessment": {"enabled": true, "questions": [
                {"custom_id": "QA10", "question": "B?", "options": [{"score": 1, "description": "Sim"}, {"score": 0.5}]},
                {"custom_id": "QA2", "dimension": "Rigor", "question": "A?", "options": [{"score": "1.005"}]}
            ]},
            "sample_calibration": {"enabled": false, "thresholds": {"recall": 0.95, "min_included": "12"}}
        })
        .to_string(),
    )
    .unwrap();
    source
        .import_planning(
            &quality,
            &[Section::QualityAssessment, Section::SampleCalibration],
        )
        .await
        .unwrap();

    let doc = source.export_planning(&Section::ALL).await.unwrap();
    let keys: Vec<_> = doc.as_object().unwrap().keys().cloned().collect();
    assert_eq!(
        keys,
        vec![
            "format",
            "version",
            "exported_at",
            "project",
            "sections",
            "protocol",
            "question_framework",
            "search_strings",
            "research_questions",
            "inclusion_criteria",
            "exclusion_criteria",
            "prompt_templates",
            "quality_assessment",
            "sample_calibration",
        ]
    );
    let types: Vec<_> = doc["prompt_templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, vec!["initial", "final", "quality"]);
    let qa: Vec<_> = doc["quality_assessment"]["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["custom_id"].as_str().unwrap())
        .collect();
    assert_eq!(qa, vec!["QA2", "QA10"]);
    assert_eq!(
        doc["quality_assessment"]["questions"][0]["options"][0]["score"],
        json!(1.01)
    );
    assert_eq!(
        doc["sample_calibration"]["thresholds"]["recall"],
        json!(0.95)
    );
    assert_eq!(
        doc["sample_calibration"]["thresholds"]["min_included"],
        json!(12)
    );
    assert_eq!(
        doc["research_questions"][0],
        json!({"custom_id": "RQ1", "research_question": "Quais modelos?", "answer": null})
    );
    assert_eq!(
        doc["question_framework"]["elements"][0]["label"],
        json!("Population / Problem")
    );
    let text = to_pretty_json(&doc).unwrap();
    assert!(text.contains("\n    \"format\": \"ai-litreview-project\""));
    assert!(text.contains("Mapear / comparar"));

    // Round trip: the target receives everything; the second import skips what already exists.
    let target = ProjectStore::create(dir.path(), "Destino", actor())
        .await
        .unwrap();
    let data = exchange::parse(&text).unwrap();
    let summary = target.import_planning(&data, &Section::ALL).await.unwrap();
    assert_eq!(summary.len(), 9);
    let again = target.import_planning(&data, &Section::ALL).await.unwrap();
    let rq = again
        .iter()
        .find(|s| s.section == Section::ResearchQuestions)
        .unwrap();
    assert_eq!(
        rq.result,
        SectionResult::Counts(Counts {
            imported: 0,
            skipped: 1
        })
    );

    let mut exported = target.export_planning(&Section::ALL).await.unwrap();
    let mut original = doc.clone();
    for d in [&mut exported, &mut original] {
        let o = d.as_object_mut().unwrap();
        o.remove("exported_at");
        o.remove("project");
    }
    assert_eq!(exported, original, "the target exports the same planning");
    assert!(target.info().await.unwrap().quality_assessment);
}

#[tokio::test]
async fn import_rejects_files_without_selected_sections() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let data = exchange::parse(r#"{"format":"ai-litreview-project","protocol":"x"}"#).unwrap();
    let err = store
        .import_planning(&data, &Section::ALL)
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Exchange(_)), "{err:?}");
}

#[tokio::test]
async fn copies_templates_from_another_project() {
    let dir = tempfile::tempdir().unwrap();
    let other = ProjectStore::create(dir.path(), "Outro", actor())
        .await
        .unwrap();
    let t = other
        .add_template(TemplateInput {
            name: "Screening".into(),
            kind: TemplateType::Initial,
            template: "Use {criteria}".into(),
        })
        .await
        .unwrap();
    let other_root = other.root().to_path_buf();

    // The other project is still open: reading does not need the lock.
    let listed = templates_of(&other_root).await.unwrap();
    assert_eq!(listed.len(), 1);

    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let copy = store
        .copy_template_from(&other_root, &t.uuid)
        .await
        .unwrap();
    assert_ne!(copy.uuid, t.uuid);
    assert_eq!(
        (copy.name.as_str(), copy.kind),
        ("Screening", TemplateType::Initial)
    );
    assert!(matches!(
        store.copy_template_from(&other_root, "nope").await,
        Err(StoreError::NotFound)
    ));
}
