use super::*;

#[tokio::test]
async fn shell_job_insert_and_get_round_trip_every_field() {
    let db = Db::open_in_memory().unwrap();
    let job = sample_shell_job("job_rt", "bot_rt", ShellJobStatus::Running);

    db.insert_shell_job(job.clone()).await.unwrap();
    let loaded = db.get_shell_job("job_rt").await.unwrap().unwrap();
    assert_eq!(loaded, job);

    assert_eq!(db.get_shell_job("job_missing").await.unwrap(), None);

    // job_id is the identity of a live process: a second row for the same id would make
    // "which PID do I signal?" ambiguous, so the insert must fail loudly.
    assert!(matches!(
        db.insert_shell_job(job).await.unwrap_err(),
        StoreError::Sqlite(_)
    ));
}

#[tokio::test]
async fn shell_jobs_list_filters_by_status() {
    let db = Db::open_in_memory().unwrap();
    db.insert_shell_job(sample_shell_job(
        "job_running",
        "bot_a",
        ShellJobStatus::Running,
    ))
    .await
    .unwrap();
    db.insert_shell_job(sample_shell_job(
        "job_exited",
        "bot_a",
        ShellJobStatus::Exited,
    ))
    .await
    .unwrap();
    db.insert_shell_job(sample_shell_job(
        "job_killed",
        "bot_a",
        ShellJobStatus::Killed,
    ))
    .await
    .unwrap();

    let running = db
        .list_shell_jobs(Some(ShellJobStatus::Running))
        .await
        .unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].job_id, "job_running");

    let killed = db
        .list_shell_jobs(Some(ShellJobStatus::Killed))
        .await
        .unwrap();
    assert_eq!(killed.len(), 1);
    assert_eq!(killed[0].job_id, "job_killed");

    assert!(db
        .list_shell_jobs(Some(ShellJobStatus::Lost))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(db.list_shell_jobs(None).await.unwrap().len(), 3);
}

/// The `status = 'running'` guard makes completion write-once: whoever sees the process
/// exit first records the truth, and a later duplicate cannot fabricate a different code.
#[tokio::test]
async fn finish_shell_job_transitions_once_and_keeps_the_first_exit_code() {
    let db = Db::open_in_memory().unwrap();
    db.insert_shell_job(sample_shell_job(
        "job_fin",
        "bot_fin",
        ShellJobStatus::Running,
    ))
    .await
    .unwrap();

    assert!(
        db.finish_shell_job("job_fin", ShellJobStatus::Exited, Some(0))
            .await
            .unwrap(),
        "first completion must win"
    );
    let done = db.get_shell_job("job_fin").await.unwrap().unwrap();
    assert_eq!(done.status, ShellJobStatus::Exited);
    assert_eq!(done.exit_code, Some(0));
    assert!(
        done.ended_at.is_some(),
        "terminal jobs must record ended_at"
    );

    assert!(
        !db.finish_shell_job("job_fin", ShellJobStatus::Killed, Some(137))
            .await
            .unwrap(),
        "a second completion must be a no-op"
    );
    let again = db.get_shell_job("job_fin").await.unwrap().unwrap();
    assert_eq!(again.status, ShellJobStatus::Exited);
    assert_eq!(
        again.exit_code,
        Some(0),
        "exit code must not be overwritten"
    );
    assert_eq!(again.ended_at, done.ended_at);

    assert!(!db
        .finish_shell_job("job_unknown", ShellJobStatus::Exited, Some(0))
        .await
        .unwrap());

    // "Finishing" into a non-terminal state would stamp `ended_at` on a row that
    // `running_shell_jobs` still returns, so it must be rejected outright.
    db.insert_shell_job(sample_shell_job(
        "job_open",
        "bot_fin",
        ShellJobStatus::Running,
    ))
    .await
    .unwrap();
    assert!(!db
        .finish_shell_job("job_open", ShellJobStatus::Running, None)
        .await
        .unwrap());
    let still_open = db.get_shell_job("job_open").await.unwrap().unwrap();
    assert_eq!(still_open.status, ShellJobStatus::Running);
    assert_eq!(still_open.ended_at, None);
}

#[tokio::test]
async fn running_shell_jobs_excludes_already_terminal_jobs() {
    let db = Db::open_in_memory().unwrap();
    db.insert_shell_job(sample_shell_job(
        "job_live",
        "bot_x",
        ShellJobStatus::Running,
    ))
    .await
    .unwrap();
    db.insert_shell_job(sample_shell_job(
        "job_done",
        "bot_x",
        ShellJobStatus::Exited,
    ))
    .await
    .unwrap();

    let running = db.running_shell_jobs().await.unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].job_id, "job_live");

    db.touch_shell_job("job_live").await.unwrap();
    let touched = db.get_shell_job("job_live").await.unwrap().unwrap();
    assert_ne!(
        touched.last_seen_at.as_deref(),
        Some("2026-12-01T00:00:05Z"),
        "touch must bump last_seen_at"
    );

    db.touch_shell_job("job_done").await.unwrap();
    let done = db.get_shell_job("job_done").await.unwrap().unwrap();
    assert_eq!(
        done.last_seen_at.as_deref(),
        Some("2026-12-01T00:00:05Z"),
        "a terminal job's last_seen_at is history, not liveness"
    );
}

#[tokio::test]
async fn prune_shell_jobs_before_keeps_running_jobs_and_recent_terminals() {
    let db = Db::open_in_memory().unwrap();

    let mut old_exited = sample_shell_job("job_old_exited", "bot_p", ShellJobStatus::Exited);
    old_exited.started_at = "2020-01-01T00:00:00Z".into();
    let mut old_killed = sample_shell_job("job_old_killed", "bot_p", ShellJobStatus::Killed);
    old_killed.started_at = "2020-02-01T00:00:00Z".into();
    old_killed.ended_at = Some("2020-02-01T00:05:00Z".into());
    let mut old_running = sample_shell_job("job_old_running", "bot_p", ShellJobStatus::Running);
    old_running.started_at = "2020-01-01T00:00:00Z".into();
    let mut new_exited = sample_shell_job("job_new_exited", "bot_p", ShellJobStatus::Exited);
    new_exited.started_at = "2026-06-01T00:00:00Z".into();
    // Retention follows completion, so a job that ran for years but just ended is kept:
    // its output is still the fresh thing the operator would want to inspect.
    let mut long_lived = sample_shell_job("job_long_lived", "bot_p", ShellJobStatus::Exited);
    long_lived.started_at = "2020-01-01T00:00:00Z".into();
    long_lived.ended_at = Some("2026-06-01T00:00:00Z".into());

    for job in [old_exited, old_killed, old_running, new_exited, long_lived] {
        db.insert_shell_job(job).await.unwrap();
    }

    assert_eq!(
        db.prune_shell_jobs_before("2026-01-01T00:00:00Z")
            .await
            .unwrap(),
        2,
        "only the two old terminal rows are prunable"
    );
    assert!(db.get_shell_job("job_old_exited").await.unwrap().is_none());
    assert!(db.get_shell_job("job_old_killed").await.unwrap().is_none());
    assert!(
        db.get_shell_job("job_old_running").await.unwrap().is_some(),
        "a running job may still own a live process and must survive any cutoff"
    );
    assert!(db.get_shell_job("job_new_exited").await.unwrap().is_some());
    assert!(db.get_shell_job("job_long_lived").await.unwrap().is_some());

    assert_eq!(
        db.prune_shell_jobs_before("2026-01-01T00:00:00Z")
            .await
            .unwrap(),
        0,
        "pruning is idempotent"
    );
}

#[tokio::test]
async fn list_shell_jobs_for_bot_is_scoped_and_newest_first() {
    let db = Db::open_in_memory().unwrap();

    let mut a_old = sample_shell_job("job_a_old", "bot_a", ShellJobStatus::Exited);
    a_old.started_at = "2026-01-01T00:00:00Z".into();
    let mut a_new = sample_shell_job("job_a_new", "bot_a", ShellJobStatus::Running);
    a_new.started_at = "2026-05-01T00:00:00Z".into();
    let mut b = sample_shell_job("job_b", "bot_b", ShellJobStatus::Running);
    b.started_at = "2026-03-01T00:00:00Z".into();

    for job in [a_old, a_new, b] {
        db.insert_shell_job(job).await.unwrap();
    }

    let for_a = db.list_shell_jobs_for_bot("bot_a").await.unwrap();
    assert_eq!(
        for_a.iter().map(|j| j.job_id.as_str()).collect::<Vec<_>>(),
        vec!["job_a_new", "job_a_old"]
    );
    assert!(for_a.iter().all(|j| j.bot_id.as_deref() == Some("bot_a")));

    let for_missing = db.list_shell_jobs_for_bot("bot_missing").await.unwrap();
    assert!(for_missing.is_empty());
}
