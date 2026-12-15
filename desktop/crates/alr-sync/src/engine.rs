//! Linking, downloading, and syncing a project (`sync-api/README.md`, section 1): meta, reviewers,
//! uploads, push in batches, pull in pages, and PDF downloads.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use alr_store::{Actor, ProjectStore, SyncHistoryEntry, SyncPreferences, UploadItem};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::client::{Limits, ProjectSummary, SyncClient};
use crate::SyncError;

/// Stage in progress, for the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "stage", rename_all = "camelCase")]
pub enum Stage {
    Connecting,
    Uploading { done: usize, total: usize },
    Pushing { sent: usize },
    Pulling { received: usize },
    Downloading { done: usize, total: usize },
}

/// What a sync did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub pushed: i64,
    pub pulled: i64,
    pub conflicts: i64,
    pub uploaded: i64,
    pub downloaded: i64,
    pub problems: Vec<String>,
}

fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

async fn checked_meta(client: &SyncClient) -> Result<Limits, SyncError> {
    let meta = client.meta().await?;
    if !meta.compatible() {
        return Err(SyncError::Incompatible(
            meta.schema_versions,
            crate::SCHEMA_VERSION,
        ));
    }
    Ok(meta.limits)
}

/// Syncs a linked project and records the sync in the history.
pub async fn sync_project(
    store: &ProjectStore,
    client: &SyncClient,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<SyncReport, SyncError> {
    let started = now();
    let result = run_sync(store, client, progress).await;
    record_history(store, "sync", &started, &result).await;
    result
}

async fn record_history(
    store: &ProjectStore,
    kind: &str,
    started: &str,
    result: &Result<SyncReport, SyncError>,
) {
    let (report, error) = match result {
        Ok(r) => (r.clone(), None),
        Err(e) => (SyncReport::default(), Some(e.to_string())),
    };
    let entry = SyncHistoryEntry {
        id: 0,
        started_at: started.to_string(),
        finished_at: now(),
        kind: kind.to_string(),
        pushed: report.pushed,
        pulled: report.pulled,
        conflicts: report.conflicts,
        uploaded: report.uploaded,
        downloaded: report.downloaded,
        problems: report.problems,
        error,
    };
    if let Err(e) = store.add_sync_history(&entry).await {
        tracing::warn!(error = %e, "sync history not saved");
    }
}

async fn run_sync(
    store: &ProjectStore,
    client: &SyncClient,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<SyncReport, SyncError> {
    let link = store
        .sync_link()
        .await?
        .ok_or_else(|| SyncError::Other("the project is not linked to a server".into()))?;
    if crate::normalize_server_url(&link.server_url)? != client.server() {
        return Err(SyncError::Other(format!(
            "the project is linked to another server ({})",
            link.server_url
        )));
    }
    progress(Stage::Connecting);
    let limits = checked_meta(client).await?;
    let project = link.project_uuid.clone();
    let mut report = SyncReport::default();
    let mut tried = BTreeSet::new();

    // 1. Reviewers first: the local reviewer must exist and be linked to the account before the
    //    records that cite it.
    push_all(
        store,
        client,
        &project,
        &limits,
        link.sync_pdfs,
        Some(&["reviewer"]),
        &mut tried,
        &mut report,
        progress,
    )
    .await?;
    let claim = store.reviewers_to_claim().await?;
    if !claim.is_empty() {
        match client.claim_reviewers(&project, &claim).await {
            Ok(records) => {
                let mut pull = store.begin_pull().await?;
                pull.apply(&records, None).await?;
                pull.finish().await?;
            }
            Err(e) => report
                .problems
                .push(format!("local reviewer not linked to the account: {e}")),
        }
    }

    // 2. The rest of the push.
    push_all(
        store,
        client,
        &project,
        &limits,
        link.sync_pdfs,
        None,
        &mut tried,
        &mut report,
        progress,
    )
    .await?;

    // 3. Pull.
    pull_all(
        store,
        client,
        &project,
        link.cursor.clone(),
        link.omit_ai_io,
        &limits,
        &mut report,
        progress,
    )
    .await?;

    // 4. Missing PDFs.
    if link.sync_pdfs {
        download_missing(store, client, &project, &limits, &mut report, progress).await?;
    }
    store.mark_synced().await?;
    Ok(report)
}

#[allow(clippy::too_many_arguments)]
async fn push_all(
    store: &ProjectStore,
    client: &SyncClient,
    project: &str,
    limits: &Limits,
    sync_pdfs: bool,
    only: Option<&[&str]>,
    tried: &mut BTreeSet<(String, String)>,
    report: &mut SyncReport,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<(), SyncError> {
    let mut max_changes = limits.max_batch_changes.max(1);
    let mut uploaded = BTreeSet::new();
    loop {
        let Some(batch) = store
            .next_push_batch(max_changes, limits.max_batch_bytes, only, tried)
            .await?
        else {
            return Ok(());
        };
        if sync_pdfs {
            let uploads = store.batch_uploads(&batch).await?;
            let total = uploads.len();
            for (i, item) in uploads.into_iter().enumerate() {
                progress(Stage::Uploading { done: i, total });
                if item.size > limits.max_file_bytes || !uploaded.insert(item.sha256.clone()) {
                    continue;
                }
                match upload_file(client, project, &item).await {
                    Ok(true) => report.uploaded += 1,
                    Ok(false) => {}
                    Err(e @ SyncError::Network(_)) | Err(e @ SyncError::Unauthorized) => {
                        return Err(e)
                    }
                    Err(e) => report
                        .problems
                        .push(format!("PDF {} not sent: {e}", &item.sha256[..12])),
                }
            }
        }
        for item in &batch.items {
            tried.insert((item.entity.clone(), item.uuid.clone()));
        }
        let response = match client.push(project, &batch.request()).await {
            Ok(r) => r,
            Err(e) if e.code() == Some("batchTooLarge") && batch.changes.len() > 1 => {
                store.discard_pending_batch().await?;
                for item in &batch.items {
                    tried.remove(&(item.entity.clone(), item.uuid.clone()));
                }
                max_changes = (batch.changes.len() / 2).max(1);
                continue;
            }
            Err(e) if matches!(e.code(), Some("batchIdReused" | "invalidRequest")) => {
                // The server does not accept the batch as it is: it is dropped and the records are
                // left for the next batch, compacted again.
                store.discard_pending_batch().await?;
                report.problems.push(format!("lote recusado: {e}"));
                continue;
            }
            Err(e) => return Err(e),
        };
        if response.batch_id != batch.batch_id || response.results.len() != batch.changes.len() {
            return Err(SyncError::BadResponse(
                "the push response does not match the batch".into(),
            ));
        }
        let outcome = store.apply_push_results(&batch, &response.results).await?;
        report.pushed += outcome.accepted;
        report.conflicts += outcome.conflicts;
        report.problems.extend(outcome.problems);
        progress(Stage::Pushing {
            sent: usize::try_from(report.pushed).unwrap_or(0),
        });
        if !outcome.refetch.is_empty() {
            let mut records = Vec::new();
            for (entity, uuid) in &outcome.refetch {
                if let Some(record) = client.record(project, entity, uuid).await? {
                    records.push(record);
                }
            }
            if !records.is_empty() {
                let mut pull = store.begin_pull().await?;
                pull.apply(&records, None).await?;
                pull.finish().await?;
            }
        }
    }
}

/// Uploads a PDF in parts. `false` if the server already had it.
async fn upload_file(
    client: &SyncClient,
    project: &str,
    item: &UploadItem,
) -> Result<bool, SyncError> {
    let state = client
        .start_upload(project, &item.sha256, item.size)
        .await?;
    if state.complete {
        return Ok(false);
    }
    let upload = state
        .upload_id
        .clone()
        .ok_or_else(|| SyncError::BadResponse("upload without uploadId".into()))?;
    let chunk = state.chunk_bytes.unwrap_or(4 * 1024 * 1024).max(1);
    let mut received = state.received;
    let mut file = tokio::fs::File::open(&item.path).await?;
    let mut stalls = 0;
    while received < item.size {
        file.seek(std::io::SeekFrom::Start(received)).await?;
        let len = usize::try_from(chunk.min(item.size - received)).unwrap_or(4 * 1024 * 1024);
        let mut buf = vec![0u8; len];
        file.read_exact(&mut buf).await?;
        match client
            .put_chunk(project, &upload, received, buf, item.size)
            .await
        {
            Ok(state) => {
                if state.received <= received {
                    stalls += 1;
                } else {
                    stalls = 0;
                }
                received = state.received;
            }
            Err(SyncError::Problem {
                code,
                received: Some(server_has),
                ..
            }) if code == "uploadOffset" => {
                stalls += 1;
                received = server_has;
            }
            Err(e) => return Err(e),
        }
        if stalls > 3 {
            return Err(SyncError::BadResponse("the upload is not advancing".into()));
        }
    }
    let done = client.complete_upload(project, &upload).await?;
    if !done.complete {
        return Err(SyncError::BadResponse("upload not finished".into()));
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
async fn pull_all(
    store: &ProjectStore,
    client: &SyncClient,
    project: &str,
    cursor: Option<String>,
    omit_ai_io: bool,
    limits: &Limits,
    report: &mut SyncReport,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<(), SyncError> {
    let mut since = cursor;
    let mut pull = store.begin_pull().await?;
    let limit = limits.max_page_size.clamp(1, 1000);
    loop {
        let page = match client
            .pull(project, since.as_deref(), limit, omit_ai_io)
            .await
        {
            Ok(p) => p,
            Err(e) if e.code() == Some("cursorExpired") && since.is_some() => {
                // Cursor too old: start from scratch. Records with a pending change stay.
                report.problems.push(
                    "the cursor expired on the server; the whole project was read again".into(),
                );
                since = None;
                continue;
            }
            Err(e) => {
                pull.finish().await?;
                return Err(e);
            }
        };
        let outcome = pull.apply(&page.changes, Some(&page.cursor)).await?;
        report.pulled += outcome.applied;
        report.conflicts += outcome.conflicts;
        report.problems.extend(outcome.problems);
        progress(Stage::Pulling {
            received: usize::try_from(report.pulled).unwrap_or(0),
        });
        since = Some(page.cursor);
        if !page.has_more {
            break;
        }
    }
    let broken = pull.finish().await?;
    if !broken.is_empty() {
        report.problems.push(format!(
            "references the server did not send in: {}",
            broken.join(", ")
        ));
    }
    Ok(())
}

async fn download_missing(
    store: &ProjectStore,
    client: &SyncClient,
    project: &str,
    limits: &Limits,
    report: &mut SyncReport,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<(), SyncError> {
    let missing = store.missing_pdfs().await?;
    let total = missing.len();
    let mut absent = BTreeSet::new();
    for (i, pdf) in missing.into_iter().enumerate() {
        progress(Stage::Downloading { done: i, total });
        if pdf.size.is_some_and(|s| s > limits.max_file_bytes) || absent.contains(&pdf.sha256) {
            continue;
        }
        let part = store.pdf_part_path(&pdf.sha256);
        if !client.download(project, &pdf.sha256, &part).await? {
            absent.insert(pdf.sha256.clone());
            continue;
        }
        let ok = store.adopt_pdf(&pdf.study_uuid, &part).await?;
        if ok {
            report.downloaded += 1;
        } else {
            // Different hash (damaged partial file): next time it downloads from scratch.
            report.problems.push(format!(
                "PDF {} arrived different from expected",
                &pdf.sha256[..12]
            ));
        }
        // The partial copy is removed after use (another study with the same hash only downloads
        // again if needed; `adopt_pdf` makes its own copy).
        let still_needed = store
            .missing_pdfs()
            .await?
            .iter()
            .any(|m| m.sha256 == pdf.sha256);
        if !still_needed || !ok {
            let _ = tokio::fs::remove_file(&part).await;
        }
    }
    Ok(())
}

/// Sends a local project to the server: creates the remote project and uploads everything.
pub async fn link_project(
    store: &ProjectStore,
    client: &SyncClient,
    prefs: &SyncPreferences,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<SyncReport, SyncError> {
    let started = now();
    let result = async {
        if store.sync_link().await?.is_some() {
            return Err(SyncError::Other(
                "the project is already linked to a server".into(),
            ));
        }
        progress(Stage::Connecting);
        checked_meta(client).await?;
        store.prepare_link().await?;
        let (uuid, fields) = store.project_fields().await?;
        let created = client
            .create_project(&uuid, &fields, &[store.actor().uuid.clone()])
            .await
            .map_err(|e| match e.code() {
                Some("projectExists") => SyncError::Other(
                    "this project already exists on the server: download it from there instead of sending it".into(),
                ),
                _ => e,
            })?;
        store
            .set_sync_link(
                client.server(),
                &uuid,
                Some(&created.cursor),
                Some(&created.project.role),
                prefs,
            )
            .await?;
        store.project_created(created.project.rev).await?;
        run_sync(store, client, progress).await
    }
    .await;
    record_history(store, "link", &started, &result).await;
    result
}

/// Downloads a project from the server to `<parent>/<name>.alrproj` and returns the folder.
pub async fn clone_project(
    parent: &Path,
    summary: &ProjectSummary,
    actor: Actor,
    installation: &str,
    client: &SyncClient,
    prefs: &SyncPreferences,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<PathBuf, SyncError> {
    let started = now();
    let mut store = ProjectStore::create_clone(parent, &summary.name, actor).await?;
    store.set_installation(installation).await?;
    let result = async {
        store
            .set_sync_link(
                client.server(),
                &summary.uuid,
                None,
                Some(&summary.role),
                prefs,
            )
            .await?;
        let report = run_sync(&store, client, progress).await?;
        // The project row must have arrived.
        store.info().await?;
        Ok::<_, SyncError>(report)
    }
    .await;
    match result {
        Ok(report) => {
            record_history(&store, "clone", &started, &Ok(report)).await;
            let root = store.root().to_path_buf();
            store.close().await;
            Ok(root)
        }
        Err(e) => {
            store.discard().await;
            Err(e)
        }
    }
}
