#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alr_domain::llm::Provider;
use alr_jobs::{
    chat_task, BoxFuture, ChatPayload, ChatRunner, Executor, ExecutorConfig, Failure, KindRouter,
    Runner, CHAT_KIND,
};
use alr_llm::{ChatRequest, Endpoint, LlmClient};
use alr_store::{Actor, NewTask, ProjectStore, Task, TaskCounts, TaskState, TaskStore};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Respond, ResponseTemplate};

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: None,
    }
}

async fn project() -> (tempfile::TempDir, ProjectStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    (dir, store)
}

fn tasks(group: &str, provider: &str, n: usize) -> Vec<NewTask> {
    (0..n)
        .map(|i| NewTask {
            group_uuid: group.into(),
            kind: "fake".into(),
            provider: provider.into(),
            target: Some(format!("S{i}")),
            payload: json!({ "i": i }),
        })
        .collect()
}

fn config() -> ExecutorConfig {
    ExecutorConfig {
        limits: vec![("openRouter".into(), 3), ("ollama".into(), 1)],
        base_delay: Duration::from_millis(50),
        max_delay: Duration::from_millis(200),
        ..ExecutorConfig::default()
    }
}

async fn counts(store: &TaskStore, group: &str) -> TaskCounts {
    store
        .group(group)
        .await
        .unwrap()
        .map(|g| g.counts)
        .unwrap_or_default()
}

/// Waits until the condition holds (10 s at most).
async fn until(store: &TaskStore, group: &str, done: impl Fn(&TaskCounts) -> bool) -> TaskCounts {
    for _ in 0..500 {
        let c = counts(store, group).await;
        if done(&c) {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("tempo esgotado: {:?}", counts(store, group).await);
}

/// Test runner: sleeps, counts how many run together, and fails as told.
#[derive(Default)]
struct Fake {
    sleep_ms: u64,
    running: AtomicUsize,
    max_running: AtomicUsize,
    /// Temporary failures before succeeding, by target.
    temporary: Mutex<HashMap<String, u32>>,
    /// Targets that fail for good.
    permanent: Vec<String>,
}

struct Running<'a>(&'a AtomicUsize);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct FakeRunner(Arc<Fake>);

impl Runner for FakeRunner {
    fn run(&self, task: Task) -> BoxFuture<Result<Value, Failure>> {
        let me = Arc::clone(&self.0);
        Box::pin(async move {
            let now = me.running.fetch_add(1, Ordering::SeqCst) + 1;
            me.max_running.fetch_max(now, Ordering::SeqCst);
            let _guard = Running(&me.running);
            tokio::time::sleep(Duration::from_millis(me.sleep_ms)).await;
            let target = task.target.clone().unwrap_or_default();
            if me.permanent.contains(&target) {
                return Err(Failure::permanent("HTTP 401"));
            }
            if let Some(left) = me.temporary.lock().unwrap().get_mut(&target) {
                if *left > 0 {
                    *left -= 1;
                    return Err(Failure::temporary("HTTP 503", None));
                }
            }
            Ok(json!({ "target": target, "attempt": task.attempts }))
        })
    }
}

fn start(store: &ProjectStore, fake: &Arc<Fake>) -> impl std::future::Future<Output = Executor> {
    let tasks = store.tasks();
    let runner: Arc<dyn Runner> =
        Arc::new(KindRouter::new().with("fake", Arc::new(FakeRunner(Arc::clone(fake)))));
    async move {
        Executor::start(tasks, runner, config(), |_| {})
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn respects_the_limit_per_provider() {
    let (_dir, store) = project().await;
    let fake = Arc::new(Fake {
        sleep_ms: 60,
        ..Default::default()
    });
    let executor = start(&store, &fake).await;
    executor
        .enqueue(&tasks("g", "openRouter", 10))
        .await
        .unwrap();
    let c = until(executor.store(), "g", |c| c.done == 10).await;
    assert_eq!(c.total(), 10);
    assert_eq!(fake.max_running.load(Ordering::SeqCst), 3);

    // Ollama, one at a time.
    executor.enqueue(&tasks("h", "ollama", 3)).await.unwrap();
    fake.max_running.store(0, Ordering::SeqCst);
    until(executor.store(), "h", |c| c.done == 3).await;
    assert_eq!(fake.max_running.load(Ordering::SeqCst), 1);
    executor.shutdown().await;
}

#[tokio::test]
async fn retries_temporary_failures_and_stops_on_permanent_ones() {
    let (_dir, store) = project().await;
    let fake = Arc::new(Fake {
        sleep_ms: 1,
        temporary: Mutex::new(HashMap::from([("S0".into(), 2), ("S1".into(), 99)])),
        permanent: vec!["S2".into()],
        ..Default::default()
    });
    let executor = start(&store, &fake).await;
    executor
        .enqueue(&tasks("g", "openRouter", 4))
        .await
        .unwrap();
    let c = until(executor.store(), "g", |c| !c.active()).await;
    assert_eq!((c.done, c.failed), (2, 2));

    let by_target: HashMap<String, Task> = executor
        .store()
        .group_tasks("g")
        .await
        .unwrap()
        .into_iter()
        .map(|t| (t.target.clone().unwrap(), t))
        .collect();
    // Two temporary failures and the third attempt succeeds.
    assert_eq!(by_target["S0"].state, TaskState::Done);
    assert_eq!(by_target["S0"].attempts, 3);
    assert_eq!(
        by_target["S0"].result,
        Some(json!({"target": "S0", "attempt": 3}))
    );
    // Always temporary: gives up at the attempt limit.
    assert_eq!(by_target["S1"].state, TaskState::Failed);
    assert_eq!(by_target["S1"].attempts, 5);
    assert_eq!(by_target["S1"].error.as_deref(), Some("HTTP 503"));
    // Permanent: a single attempt.
    assert_eq!(
        (by_target["S2"].state, by_target["S2"].attempts),
        (TaskState::Failed, 1)
    );

    // Reprocess the ones that failed.
    fake.temporary.lock().unwrap().clear();
    executor.retry_group("g").await.unwrap();
    let c = until(executor.store(), "g", |c| !c.active()).await;
    assert_eq!((c.done, c.failed), (3, 1));
    executor.shutdown().await;
}

#[tokio::test]
async fn cancel_stops_running_and_pending_tasks() {
    let (_dir, store) = project().await;
    let fake = Arc::new(Fake {
        sleep_ms: 30_000,
        ..Default::default()
    });
    let executor = start(&store, &fake).await;
    executor
        .enqueue(&tasks("g", "openRouter", 6))
        .await
        .unwrap();
    executor
        .enqueue(&tasks("other", "ollama", 1))
        .await
        .unwrap();
    until(executor.store(), "g", |c| c.running == 3).await;

    let removed = executor.cancel_group("g").await.unwrap();
    assert_eq!(removed, 3);
    let c = until(executor.store(), "g", |c| !c.active()).await;
    assert_eq!(c.cancelled, 6);
    assert_eq!(
        fake.running.load(Ordering::SeqCst),
        1,
        "only the other group's task goes on"
    );
    assert_eq!(counts(executor.store(), "other").await.running, 1);

    // After being canceled, the group can go back to the queue.
    executor.cancel_group("other").await.unwrap();
    assert_eq!(executor.retry_group("g").await.unwrap(), 6);
    until(executor.store(), "g", |c| c.running == 3).await;
    executor.shutdown().await;
}

#[tokio::test]
async fn shutdown_returns_tasks_to_the_queue_and_start_resumes_them() {
    let (_dir, store) = project().await;
    let slow = Arc::new(Fake {
        sleep_ms: 30_000,
        ..Default::default()
    });
    let executor = start(&store, &slow).await;
    executor
        .enqueue(&tasks("g", "openRouter", 5))
        .await
        .unwrap();
    until(executor.store(), "g", |c| c.running == 3).await;
    executor.shutdown().await;

    let c = counts(&store.tasks(), "g").await;
    assert_eq!(c.pending, 5, "{c:?}");
    assert!(store
        .tasks()
        .group_tasks("g")
        .await
        .unwrap()
        .iter()
        .all(|t| t.attempts == 0));

    // Project reopened: the queue continues from where it stopped.
    let fast = Arc::new(Fake {
        sleep_ms: 1,
        ..Default::default()
    });
    let executor = start(&store, &fast).await;
    let c = until(executor.store(), "g", |c| c.done == 5).await;
    assert_eq!(c.total(), 5);
    executor.shutdown().await;
}

/// 429 with Retry-After on the first call, 200 afterwards.
struct RateLimitedOnce(AtomicUsize);

impl Respond for RateLimitedOnce {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            ResponseTemplate::new(429)
                .insert_header("retry-after", "1")
                .set_body_json(json!({"error": {"code": 429, "message": "Rate limit exceeded"}}))
        } else {
            ResponseTemplate::new(200).set_body_json(json!({
                "choices": [{"message": {"content": "{\"status\": 1}"}}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 3, "total_tokens": 13, "cost": 0.00002}
            }))
        }
    }
}

#[tokio::test]
async fn chat_tasks_call_the_model_and_wait_when_rate_limited() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(RateLimitedOnce(AtomicUsize::new(0)))
        .mount(&server)
        .await;

    let (_dir, store) = project().await;
    let client = LlmClient::with_openrouter_url(&server.uri()).unwrap();
    let key: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(Some("sk-test".into())));
    let resolver_key = Arc::clone(&key);
    let runner = ChatRunner::new(
        client,
        Arc::new(move |provider| match provider {
            Provider::OpenRouter => resolver_key
                .lock()
                .unwrap()
                .clone()
                .map(|api_key| Endpoint::OpenRouter { api_key })
                .ok_or_else(|| Failure::permanent("OpenRouter API key not set")),
            Provider::Ollama => Ok(Endpoint::Ollama {
                url: "http://127.0.0.1:9".into(),
            }),
        }),
    );
    let runner: Arc<dyn Runner> = Arc::new(KindRouter::new().with(CHAT_KIND, Arc::new(runner)));
    let executor = Executor::start(store.tasks(), runner, config(), |_| {})
        .await
        .unwrap();

    let payload = ChatPayload {
        provider: Provider::OpenRouter,
        request: ChatRequest {
            model: "openai/gpt-5-mini".into(),
            prompt: "Include?".into(),
            temperature: None,
            effort: None,
            context_window: None,
        },
    };
    let started = std::time::Instant::now();
    executor
        .enqueue(&[chat_task("g", Some("S1"), &payload)])
        .await
        .unwrap();
    until(executor.store(), "g", |c| c.done == 1).await;
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "esperou o Retry-After"
    );
    let task = &executor.store().group_tasks("g").await.unwrap()[0];
    assert_eq!(task.attempts, 2);
    let result = task.result.as_ref().unwrap();
    assert_eq!(result["content"], json!("{\"status\": 1}"));
    assert_eq!(result["totalTokens"], json!(13));

    // Without a key: fails for good, with the message.
    *key.lock().unwrap() = None;
    executor
        .enqueue(&[chat_task("g", Some("S2"), &payload)])
        .await
        .unwrap();
    let c = until(executor.store(), "g", |c| c.failed == 1).await;
    assert_eq!(c.done, 1);
    let group = executor.store().group("g").await.unwrap().unwrap();
    assert!(group.last_error.unwrap().contains("API key"));
    executor.shutdown().await;
}
