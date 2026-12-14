//! Executor de tarefas em segundo plano (plano, seção 3.4): substitui a fila do Laravel.
//!
//! - As tarefas ficam na tabela `tasks` do projeto ([`TaskStore`]); fechar o app no meio não
//!   perde nada: ao iniciar, as que estavam rodando voltam para a fila.
//! - Cada provedor (OpenRouter, Ollama...) tem seu limite de tarefas simultâneas.
//! - Falhas temporárias (limite de pedidos, servidor fora) voltam para a fila com espera
//!   crescente, ou a pedida pela API (`Retry-After`), até [`ExecutorConfig::max_attempts`].
//! - Cancelar um grupo tira da fila as que não começaram e interrompe as que estão rodando.
//! - Cada mudança é avisada por `on_change(group)`, para a interface atualizar sem polling.

mod chat;
mod open_access;
mod runs;
mod screening;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use alr_store::{now_ms, NewTask, StoreError, Task, TaskStore};
use serde_json::Value;
use tokio::sync::{Mutex, Notify, Semaphore};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

pub use chat::{chat_task, ChatPayload, ChatRunner, EndpointResolver, CHAT_KIND};
pub use open_access::{
    open_access_task, CredentialsResolver, OpenAccessRunner, PdfAdded, PdfSearchResult,
    OPEN_ACCESS_KIND, OPEN_ACCESS_PROVIDER,
};
pub use runs::{run_task, RunPayload, RunRunner, EXTRACTION_KIND, QUALITY_KIND};
pub use screening::{
    screening_task, ScreeningPayload, ScreeningRunner, FINAL_OLLAMA_CONTEXT, FINAL_SCREENING_KIND,
    SCREENING_KIND,
};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Por que uma tarefa não terminou bem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    /// Vale tentar de novo mais tarde.
    pub retryable: bool,
    /// Espera pedida pela API.
    pub retry_after: Option<Duration>,
}

impl Failure {
    /// Falha definitiva.
    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
            retry_after: None,
        }
    }

    pub fn temporary(message: impl Into<String>, retry_after: Option<Duration>) -> Self {
        Self {
            message: message.into(),
            retryable: true,
            retry_after,
        }
    }
}

/// Quem executa as tarefas. O resultado vai para a coluna `result` da tarefa.
pub trait Runner: Send + Sync + 'static {
    fn run(&self, task: Task) -> BoxFuture<Result<Value, Failure>>;

    /// Chamado quando a tarefa falha de vez (sem mais tentativas), antes de marcá-la como
    /// falha. As triagens gravam o erro no estudo, como a web.
    fn failed(&self, _task: Task, _message: String) -> BoxFuture<()> {
        Box::pin(async {})
    }
}

/// Encaminha cada tarefa ao executor do seu tipo (`kind`).
#[derive(Default)]
pub struct KindRouter {
    runners: HashMap<String, Arc<dyn Runner>>,
}

impl KindRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, kind: &str, runner: Arc<dyn Runner>) -> Self {
        self.runners.insert(kind.to_string(), runner);
        self
    }
}

impl Runner for KindRouter {
    fn failed(&self, task: Task, message: String) -> BoxFuture<()> {
        match self.runners.get(&task.kind) {
            Some(runner) => runner.failed(task, message),
            None => Box::pin(async {}),
        }
    }

    fn run(&self, task: Task) -> BoxFuture<Result<Value, Failure>> {
        match self.runners.get(&task.kind) {
            Some(runner) => runner.run(task),
            None => {
                let kind = task.kind.clone();
                Box::pin(async move {
                    Err(Failure::permanent(format!(
                        "tipo de tarefa desconhecido: {kind}"
                    )))
                })
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExecutorConfig {
    /// Tarefas simultâneas por provedor. Tarefas de um provedor fora da lista não rodam.
    pub limits: Vec<(String, usize)>,
    /// Execuções no máximo para uma tarefa com falhas temporárias.
    pub max_attempts: u32,
    /// Primeira espera depois de uma falha temporária; dobra a cada tentativa.
    pub base_delay: Duration,
    pub max_delay: Duration,
    /// Maior espera aceita de um `Retry-After`.
    pub max_retry_after: Duration,
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        Self {
            // Downloads de PDF: 4 simultâneos (plano, seção 3.4).
            limits: vec![
                ("openRouter".into(), 4),
                ("ollama".into(), 1),
                (open_access::OPEN_ACCESS_PROVIDER.into(), 4),
            ],
            max_attempts: 5,
            base_delay: Duration::from_secs(2),
            max_delay: Duration::from_secs(60),
            max_retry_after: Duration::from_secs(300),
        }
    }
}

impl ExecutorConfig {
    fn delay(&self, failure: &Failure, attempts: u32) -> Duration {
        match failure.retry_after {
            Some(wait) => wait.min(self.max_retry_after),
            None => {
                let factor = 2u32.saturating_pow(attempts.saturating_sub(1).min(16));
                self.base_delay.saturating_mul(factor).min(self.max_delay)
            }
        }
    }
}

/// Sem nada na fila, o despachante confere de novo de tempos em tempos.
const IDLE_CHECK: Duration = Duration::from_secs(60);
/// Espera depois de um erro do banco, para não girar em falso.
const STORE_ERROR_WAIT: Duration = Duration::from_secs(5);

type OnChange = Box<dyn Fn(&str) + Send + Sync>;

struct Inner {
    store: TaskStore,
    runner: Arc<dyn Runner>,
    config: ExecutorConfig,
    /// Cancelado ao parar o executor.
    root: CancellationToken,
    /// Um token por grupo com tarefas rodando. O mutex também serializa "pegar uma tarefa" e
    /// "cancelar o grupo", para nenhuma escapar do cancelamento.
    groups: Mutex<HashMap<String, CancellationToken>>,
    wakers: HashMap<String, Arc<Notify>>,
    workers: TaskTracker,
    on_change: OnChange,
}

impl Inner {
    fn wake_all(&self) {
        for waker in self.wakers.values() {
            waker.notify_one();
        }
    }

    fn changed(&self, group: &str) {
        (self.on_change)(group);
    }
}

/// O executor de um projeto aberto. Pare com [`Executor::shutdown`] antes de fechar o projeto.
pub struct Executor {
    inner: Arc<Inner>,
    dispatchers: StdMutex<Vec<JoinHandle<()>>>,
}

impl Executor {
    /// Retoma as tarefas interrompidas e começa a executar a fila.
    pub async fn start(
        store: TaskStore,
        runner: Arc<dyn Runner>,
        config: ExecutorConfig,
        on_change: impl Fn(&str) + Send + Sync + 'static,
    ) -> Result<Self, StoreError> {
        let resumed = store.reset_interrupted().await?;
        if resumed > 0 {
            tracing::info!(resumed, "tarefas interrompidas de volta à fila");
        }
        let wakers = config
            .limits
            .iter()
            .map(|(provider, _)| (provider.clone(), Arc::new(Notify::new())))
            .collect();
        let inner = Arc::new(Inner {
            store,
            runner,
            config,
            root: CancellationToken::new(),
            groups: Mutex::new(HashMap::new()),
            wakers,
            workers: TaskTracker::new(),
            on_change: Box::new(on_change),
        });
        let dispatchers = inner
            .config
            .limits
            .iter()
            .map(|(provider, limit)| {
                tokio::spawn(dispatch(
                    Arc::clone(&inner),
                    provider.clone(),
                    (*limit).max(1),
                ))
            })
            .collect();
        Ok(Self {
            inner,
            dispatchers: StdMutex::new(dispatchers),
        })
    }

    /// Avisa que pode haver tarefa nova na fila.
    pub fn wake(&self) {
        self.inner.wake_all();
    }

    pub fn store(&self) -> &TaskStore {
        &self.inner.store
    }

    /// Põe tarefas na fila e acorda os despachantes. Devolve quantas entraram.
    pub async fn enqueue(&self, tasks: &[NewTask]) -> Result<u64, StoreError> {
        let added = self.inner.store.enqueue(tasks).await?;
        self.inner.wake_all();
        let mut groups: Vec<&str> = tasks.iter().map(|t| t.group_uuid.as_str()).collect();
        groups.sort_unstable();
        groups.dedup();
        for group in groups {
            self.inner.changed(group);
        }
        Ok(added)
    }

    /// Como [`Executor::enqueue`], mas devolve à fila as tarefas do mesmo alvo que já
    /// terminaram ("processar de novo").
    pub async fn requeue(&self, tasks: &[NewTask]) -> Result<u64, StoreError> {
        let added = self.inner.store.requeue(tasks).await?;
        self.inner.wake_all();
        let mut groups: Vec<&str> = tasks.iter().map(|t| t.group_uuid.as_str()).collect();
        groups.sort_unstable();
        groups.dedup();
        for group in groups {
            self.inner.changed(group);
        }
        Ok(added)
    }

    /// Cancela o grupo: tira da fila as tarefas que não começaram e interrompe as que estão
    /// rodando. Devolve quantas saíram da fila.
    pub async fn cancel_group(&self, group: &str) -> Result<u64, StoreError> {
        let removed = {
            let mut groups = self.inner.groups.lock().await;
            let removed = self.inner.store.cancel_pending(group).await?;
            if let Some(token) = groups.remove(group) {
                token.cancel();
            }
            removed
        };
        self.inner.changed(group);
        Ok(removed)
    }

    /// Põe de volta na fila as tarefas do grupo que falharam ou foram canceladas.
    pub async fn retry_group(&self, group: &str) -> Result<u64, StoreError> {
        let n = self.inner.store.retry_group(group).await?;
        self.inner.wake_all();
        self.inner.changed(group);
        Ok(n)
    }

    /// Para tudo: as tarefas em andamento são interrompidas e voltam para a fila (rodam de
    /// novo quando o projeto for aberto).
    pub async fn shutdown(&self) {
        self.inner.root.cancel();
        let dispatchers = std::mem::take(
            &mut *self
                .dispatchers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for handle in dispatchers {
            let _ = handle.await;
        }
        self.inner.workers.close();
        self.inner.workers.wait().await;
    }
}

/// Pega tarefas do provedor enquanto houver vaga e as executa.
async fn dispatch(inner: Arc<Inner>, provider: String, limit: usize) {
    let slots = Arc::new(Semaphore::new(limit));
    let Some(waker) = inner.wakers.get(&provider).cloned() else {
        return;
    };
    loop {
        let permit = tokio::select! {
            permit = Arc::clone(&slots).acquire_owned() => match permit {
                Ok(p) => p,
                Err(_) => return,
            },
            _ = inner.root.cancelled() => return,
        };

        let claimed = {
            let mut groups = inner.groups.lock().await;
            match inner.store.claim(&provider).await {
                Ok(Some(task)) => {
                    let token = groups
                        .entry(task.group_uuid.clone())
                        .or_insert_with(|| inner.root.child_token())
                        .clone();
                    Ok(Some((task, token)))
                }
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            }
        };

        let wait = match claimed {
            Ok(Some((task, token))) => {
                let group = task.group_uuid.clone();
                inner.workers.spawn(run_one(
                    Arc::clone(&inner),
                    task,
                    token,
                    permit,
                    Arc::clone(&waker),
                ));
                inner.changed(&group);
                continue;
            }
            Ok(None) => match inner.store.next_not_before(&provider).await {
                Ok(Some(at)) => Duration::from_millis((at - now_ms()).max(0) as u64 + 5),
                Ok(None) => IDLE_CHECK,
                Err(e) => {
                    tracing::warn!(error = %e, "fila de tarefas indisponível");
                    STORE_ERROR_WAIT
                }
            },
            Err(e) => {
                tracing::warn!(error = %e, %provider, "não foi possível pegar a próxima tarefa");
                STORE_ERROR_WAIT
            }
        };
        drop(permit);
        tokio::select! {
            _ = waker.notified() => {}
            _ = tokio::time::sleep(wait) => {}
            _ = inner.root.cancelled() => return,
        }
    }
}

async fn run_one(
    inner: Arc<Inner>,
    task: Task,
    token: CancellationToken,
    permit: tokio::sync::OwnedSemaphorePermit,
    waker: Arc<Notify>,
) {
    let (id, attempts) = (task.id, task.attempts);
    let group = task.group_uuid.clone();
    let failed_task = task.clone();
    let run = inner.runner.run(task);
    let outcome = tokio::select! {
        biased;
        _ = token.cancelled() => None,
        result = run => Some(result),
    };

    let store = &inner.store;
    let saved = match &outcome {
        Some(Ok(result)) => store.complete(id, result).await,
        Some(Err(failure)) if failure.retryable && attempts < inner.config.max_attempts => {
            let wait = inner.config.delay(failure, attempts);
            tracing::info!(id, attempts, ?wait, error = %failure.message, "tarefa adiada");
            store
                .retry_later(id, now_ms() + wait.as_millis() as i64, &failure.message)
                .await
        }
        Some(Err(failure)) => {
            tracing::warn!(id, attempts, error = %failure.message, "tarefa falhou");
            inner
                .runner
                .failed(failed_task, failure.message.clone())
                .await;
            store.fail(id, &failure.message).await
        }
        None if inner.root.is_cancelled() => store.release(id).await,
        None => store.mark_cancelled(id).await,
    };
    if let Err(e) = saved {
        tracing::error!(id, error = %e, "estado da tarefa não gravado");
    }
    drop(permit);
    waker.notify_one();
    inner.changed(&group);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_double_and_respect_retry_after() {
        let c = ExecutorConfig::default();
        let temp = Failure::temporary("x", None);
        assert_eq!(c.delay(&temp, 1), Duration::from_secs(2));
        assert_eq!(c.delay(&temp, 2), Duration::from_secs(4));
        assert_eq!(c.delay(&temp, 3), Duration::from_secs(8));
        assert_eq!(c.delay(&temp, 30), Duration::from_secs(60));
        let asked = Failure::temporary("x", Some(Duration::from_secs(7)));
        assert_eq!(c.delay(&asked, 4), Duration::from_secs(7));
        let huge = Failure::temporary("x", Some(Duration::from_secs(9_999)));
        assert_eq!(c.delay(&huge, 1), Duration::from_secs(300));
    }
}
