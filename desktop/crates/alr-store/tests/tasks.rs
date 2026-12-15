#![allow(clippy::unwrap_used)]

use alr_store::{now_ms, Actor, NewTask, ProjectStore, TaskCounts, TaskState};
use serde_json::json;

fn actor() -> Actor {
    Actor {
        uuid: "0190f0c2-0000-7000-8000-000000000001".into(),
        name: "Revisora A".into(),
        initials: None,
    }
}

fn task(group: &str, provider: &str, target: &str) -> NewTask {
    NewTask {
        group_uuid: group.into(),
        kind: "chat".into(),
        provider: provider.into(),
        target: Some(target.into()),
        payload: json!({ "study": target }),
    }
}

#[tokio::test]
async fn task_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProjectStore::create(dir.path(), "RSL", actor())
        .await
        .unwrap();
    let tasks = store.tasks();

    // A repeated target in the same group is ignored.
    let added = tasks
        .enqueue(&[
            task("g1", "openRouter", "s1"),
            task("g1", "openRouter", "s2"),
            task("g1", "openRouter", "s1"),
            task("g2", "ollama", "s1"),
        ])
        .await
        .unwrap();
    assert_eq!(added, 3);

    // Queue order, by provider.
    let a = tasks.claim("openRouter").await.unwrap().unwrap();
    assert_eq!(
        (a.target.as_deref(), a.state, a.attempts),
        (Some("s1"), TaskState::Running, 1)
    );
    assert_eq!(a.payload, json!({ "study": "s1" }));
    let b = tasks.claim("openRouter").await.unwrap().unwrap();
    assert_eq!(b.target.as_deref(), Some("s2"));
    assert!(tasks.claim("openRouter").await.unwrap().is_none());

    assert!(tasks.complete(a.id, &json!({"ok": true})).await.unwrap());
    // A repeated result changes nothing.
    assert!(!tasks.complete(a.id, &json!({"ok": false})).await.unwrap());
    assert_eq!(
        tasks.task(a.id).await.unwrap().result,
        Some(json!({"ok": true}))
    );

    // Postponed: does not leave before its time.
    let later = now_ms() + 1_500;
    assert!(tasks.retry_later(b.id, later, "HTTP 429").await.unwrap());
    assert!(tasks.claim("openRouter").await.unwrap().is_none());
    assert_eq!(
        tasks.next_not_before("openRouter").await.unwrap(),
        Some(later)
    );
    // The reset on opening the project does not change it (it was not running).
    assert_eq!(tasks.reset_interrupted().await.unwrap(), 0);
    tasks
        .enqueue(&[task("g3", "openRouter", "s9")])
        .await
        .unwrap();
    let other = tasks.claim("openRouter").await.unwrap().unwrap();
    assert_eq!(other.target.as_deref(), Some("s9"));
    assert_eq!(
        tasks.delete_group("g3").await.unwrap(),
        0,
        "running is not deleted"
    );
    assert!(tasks
        .retry_later(other.id, now_ms() - 1, "HTTP 503")
        .await
        .unwrap());
    let due = tasks.claim("openRouter").await.unwrap().unwrap();
    assert_eq!(
        (due.id, due.attempts, due.error.as_deref()),
        (other.id, 2, Some("HTTP 503"))
    );
    assert!(tasks.complete(due.id, &json!(null)).await.unwrap());
    assert_eq!(tasks.delete_group("g3").await.unwrap(), 1);
    // Already pending: a second postponement does not apply.
    assert!(!tasks.retry_later(b.id, now_ms(), "x").await.unwrap());
    tokio::time::sleep(std::time::Duration::from_millis(1_600)).await;
    let again = tasks.claim("openRouter").await.unwrap().unwrap();
    assert_eq!((again.id, again.attempts), (b.id, 2));
    assert!(tasks.fail(b.id, "HTTP 401").await.unwrap());

    let g1 = tasks.group("g1").await.unwrap().unwrap();
    assert_eq!(
        g1.counts,
        TaskCounts {
            done: 1,
            failed: 1,
            ..Default::default()
        }
    );
    assert_eq!(g1.last_error.as_deref(), Some("HTTP 401"));

    // Reprocess: the failed one comes back, with its attempts reset to zero.
    assert_eq!(tasks.retry_group("g1").await.unwrap(), 1);
    let retried = tasks.claim("openRouter").await.unwrap().unwrap();
    assert_eq!(
        (retried.id, retried.attempts, retried.error),
        (b.id, 1, None)
    );

    // Project closed midway: the task goes back to the queue without using an attempt.
    assert_eq!(tasks.reset_interrupted().await.unwrap(), 1);
    let resumed = tasks.claim("openRouter").await.unwrap().unwrap();
    assert_eq!((resumed.id, resumed.attempts), (b.id, 1));
    assert!(tasks.release(resumed.id).await.unwrap());
    assert_eq!(tasks.task(b.id).await.unwrap().attempts, 0);

    // Cancel: the pending ones stop; one that was running does not become "done" afterwards.
    let running = tasks.claim("ollama").await.unwrap().unwrap();
    assert_eq!(tasks.cancel_pending("g1").await.unwrap(), 1);
    assert!(tasks.mark_cancelled(running.id).await.unwrap());
    assert!(!tasks.complete(running.id, &json!({})).await.unwrap());
    let groups = tasks.groups().await.unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].group_uuid, "g2");
    assert_eq!(groups[0].counts.cancelled, 1);
    assert!(!groups[0].counts.active());

    assert_eq!(tasks.delete_group("g2").await.unwrap(), 1);
    assert_eq!(tasks.group_tasks("g1").await.unwrap().len(), 2);
}
