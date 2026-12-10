#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use alr_domain::llm::Provider;
use alr_domain::planning::{NumberedInput, NumberedKind};
use alr_domain::screening::{Scope, ScreeningInput, ScreeningKind};
use alr_domain::studies::StudyInput;
use alr_domain::templates::{TemplateInput, TemplateType};
use alr_jobs::{
    screening_task, Executor, ExecutorConfig, Failure, KindRouter, Runner, ScreeningRunner,
    SCREENING_KIND,
};
use alr_llm::{Endpoint, LlmClient};
use alr_store::{
    Actor, NewScreening, ProjectStore, StudyImport, StudyQuery, TaskCounts, TaskStore,
};
use serde_json::json;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: None,
    }
}

async fn until(store: &TaskStore, group: &str, done: impl Fn(&TaskCounts) -> bool) -> TaskCounts {
    for _ in 0..500 {
        let c = store
            .group(group)
            .await
            .unwrap()
            .map(|g| g.counts)
            .unwrap_or_default();
        if done(&c) {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("tempo esgotado");
}

#[tokio::test]
async fn ai_screening_tasks_record_decisions_criteria_and_errors() {
    let server = MockServer::start().await;
    // "Study 1" é excluído com EC1 nota 7; "Study 2" recebe 400 (falha de vez).
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .and(body_string_contains("Study 1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{"message": {"content":
                "```json\n{\"criteria\": [{\"id\": \"ec1\", \"score\": 7}], \"overall\": \"exclude\", \"status\": false}\n```"}}],
            "usage": {"prompt_tokens": 50, "completion_tokens": 20, "total_tokens": 70, "cost": 0.0001}
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .and(body_string_contains("Study 2"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({"error": {"code": 400, "message": "bad model"}})),
        )
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    store
        .import_studies(StudyImport {
            studies: (1..=2)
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
    let ec = store
        .add_numbered(
            NumberedKind::ExclusionCriterion,
            NumberedInput {
                custom_id: None,
                text: "Off topic".into(),
                answer: None,
            },
        )
        .await
        .unwrap()
        .uuid;
    let template = store
        .add_template(TemplateInput {
            name: "T".into(),
            kind: TemplateType::Initial,
            template: "Title: [[title]]\n[[exclusioncriteria]]".into(),
        })
        .await
        .unwrap()
        .uuid;
    let screening = store
        .add_screening(NewScreening {
            input: ScreeningInput {
                name: "GPT".into(),
                kind: ScreeningKind::OpenRouter,
                scope: Scope::All,
                model_id: Some("openai/gpt-5-mini".into()),
                template_uuid: Some(template),
                temperature: None,
                reasoning_effort: None,
                date: "2026-12-08".into(),
            },
            model_name: None,
            model_reasoning: None,
        })
        .await
        .unwrap();
    assert_eq!(screening.temperature, Some(0.1));

    let runner = ScreeningRunner::new(
        LlmClient::with_openrouter_url(&server.uri()).unwrap(),
        Arc::new(|provider| match provider {
            Provider::OpenRouter => Ok(Endpoint::OpenRouter {
                api_key: "sk-test".into(),
            }),
            Provider::Ollama => Err(Failure::permanent("sem Ollama")),
        }),
        store.screening_jobs(),
    );
    let runner: Arc<dyn Runner> =
        Arc::new(KindRouter::new().with(SCREENING_KIND, Arc::new(runner)));
    let executor = Executor::start(
        store.tasks(),
        runner,
        ExecutorConfig {
            base_delay: Duration::from_millis(20),
            ..ExecutorConfig::default()
        },
        |_| {},
    )
    .await
    .unwrap();

    let targets = store
        .screening_targets(&screening.uuid, false)
        .await
        .unwrap();
    let tasks: Vec<_> = targets
        .iter()
        .map(|s| screening_task(&screening.uuid, s, "openRouter"))
        .collect();
    executor.enqueue(&tasks).await.unwrap();
    let c = until(executor.store(), &screening.uuid, |c| {
        c.done + c.failed == 2
    })
    .await;
    assert_eq!((c.done, c.failed), (1, 1));

    let studies = store.study_uuids(&StudyQuery::default()).await.unwrap();
    let first = store.study_screenings(&studies[0]).await.unwrap();
    assert_eq!(first[0].status, Some(false));
    assert_eq!(first[0].criteria.exclusion, vec![ec]);
    assert_eq!(first[0].total_tokens, Some(70));
    assert!(first[0]
        .input_ai
        .as_deref()
        .unwrap()
        .starts_with("Title: Study 1\nEC1 - Off topic"));
    let second = store.study_screenings(&studies[1]).await.unwrap();
    assert_eq!(second[0].status, None);
    assert!(second[0].error.as_deref().unwrap().contains("bad model"));
    let summary = store.screening(&screening.uuid).await.unwrap();
    assert_eq!(summary.progress.answered, 2);
    assert_eq!(summary.progress.unparsed, 1);

    // Processar de novo só os pendentes devolve a falha à fila.
    let pending = store
        .screening_targets(&screening.uuid, true)
        .await
        .unwrap();
    assert_eq!(pending, vec![studies[1].clone()]);
    let again: Vec<_> = pending
        .iter()
        .map(|s| screening_task(&screening.uuid, s, "openRouter"))
        .collect();
    assert_eq!(executor.requeue(&again).await.unwrap(), 1);
    until(executor.store(), &screening.uuid, |c| {
        c.failed == 1 && c.pending == 0 && c.running == 0
    })
    .await;
    executor.shutdown().await;
}
