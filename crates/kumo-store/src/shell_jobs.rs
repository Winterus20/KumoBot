//! Durable background shell job records.

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{Db, StoreError, StoreResult};

/// Durable record of one background shell job (`shell_exec` with `on_timeout="background"`).
///
/// The row outlives the tool call and the daemon: `boot_id` + `proc_starttime` let a later boot
/// prove a recorded PID is still the same live process instead of a recycled PID, and
/// `sentinel_path` points at the exit-status file the wrapper writes when the child ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShellJobRecord {
    pub job_id: String,
    pub bot_id: Option<String>,
    pub turn_id: Option<String>,
    pub command: String,
    pub cwd: String,
    pub pid: Option<i64>,
    pub pgid: Option<i64>,
    pub boot_id: Option<String>,
    pub proc_starttime: Option<i64>,
    pub status: ShellJobStatus,
    pub exit_code: Option<i32>,
    pub output_path: String,
    pub sentinel_path: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub last_seen_at: Option<String>,
}

/// Lifecycle of a background shell job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellJobStatus {
    Running,
    Exited,
    Killed,
    Lost,
}

impl ShellJobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ShellJobStatus::Running => "running",
            ShellJobStatus::Exited => "exited",
            ShellJobStatus::Killed => "killed",
            ShellJobStatus::Lost => "lost",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "running" => Some(ShellJobStatus::Running),
            "exited" => Some(ShellJobStatus::Exited),
            "killed" => Some(ShellJobStatus::Killed),
            "lost" => Some(ShellJobStatus::Lost),
            _ => None,
        }
    }
}

impl Db {
    // -------------------------------------------------------------------------
    // Background shell jobs (durable record; process supervision lives elsewhere)
    // -------------------------------------------------------------------------

    /// Persists a newly spawned background job. Fails if `job.job_id` already exists.
    pub async fn insert_shell_job(&self, job: ShellJobRecord) -> StoreResult<()> {
        self.call(move |conn| insert_shell_job_sync(conn, &job))
            .await
    }

    pub async fn get_shell_job(&self, job_id: &str) -> StoreResult<Option<ShellJobRecord>> {
        let job_id = job_id.to_string();
        self.call(move |conn| get_shell_job_sync(conn, &job_id))
            .await
    }

    /// Lists jobs newest first, optionally restricted to one status.
    pub async fn list_shell_jobs(
        &self,
        status: Option<ShellJobStatus>,
    ) -> StoreResult<Vec<ShellJobRecord>> {
        self.call(move |conn| list_shell_jobs_sync(conn, status))
            .await
    }

    /// Lists one bot's jobs newest first.
    pub async fn list_shell_jobs_for_bot(&self, bot_id: &str) -> StoreResult<Vec<ShellJobRecord>> {
        let bot_id = bot_id.to_string();
        self.call(move |conn| list_shell_jobs_for_bot_sync(conn, &bot_id))
            .await
    }

    /// Marks a job terminal, recording `exit_code`. Returns `true` only if this call performed
    /// the `running -> terminal` transition; a job that is already terminal is left untouched,
    /// so a duplicate observation can never overwrite a real exit code with a fabricated one.
    /// Passing `Running` is rejected with `false`: "finishing" into a non-terminal state would
    /// leave a half-closed row no reattach pass could interpret.
    pub async fn finish_shell_job(
        &self,
        job_id: &str,
        status: ShellJobStatus,
        exit_code: Option<i32>,
    ) -> StoreResult<bool> {
        let job_id = job_id.to_string();
        self.call(move |conn| finish_shell_job_sync(conn, &job_id, status, exit_code))
            .await
    }

    /// Bumps `last_seen_at` so a long-running job can be proven alive. Terminal jobs are left
    /// alone: their `last_seen_at` already records the moment they ended.
    pub async fn touch_shell_job(&self, job_id: &str) -> StoreResult<()> {
        let job_id = job_id.to_string();
        self.call(move |conn| {
            conn.execute(
                "UPDATE shell_jobs SET last_seen_at = ?1 WHERE job_id = ?2 AND status = 'running'",
                params![Utc::now().to_rfc3339(), job_id],
            )?;
            Ok(())
        })
        .await
    }

    /// Jobs still marked `running` — the boot-reattach candidate set.
    pub async fn running_shell_jobs(&self) -> StoreResult<Vec<ShellJobRecord>> {
        self.call(|conn| list_shell_jobs_sync(conn, Some(ShellJobStatus::Running)))
            .await
    }

    /// Deletes terminal job rows that became terminal before `created_at` (RFC 3339),
    /// falling back to `started_at` when `ended_at` is unset. Running jobs are never pruned,
    /// however old: they may still own a live process. Returns rows deleted.
    pub async fn prune_shell_jobs_before(&self, created_at: &str) -> StoreResult<usize> {
        let created_at = created_at.to_string();
        self.call(move |conn| {
            let deleted = conn.execute(
                "DELETE FROM shell_jobs \
                 WHERE status <> 'running' AND COALESCE(ended_at, started_at) < ?1",
                params![created_at],
            )?;
            Ok(deleted)
        })
        .await
    }
}

const SHELL_JOB_COLUMNS: &str = r#"
    job_id, bot_id, turn_id, command, cwd, pid, pgid, boot_id, proc_starttime,
    status, exit_code, output_path, sentinel_path, started_at, ended_at, last_seen_at
"#;

fn row_to_shell_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<ShellJobRecord> {
    let status_raw: String = row.get(9)?;
    let status = ShellJobStatus::parse(&status_raw).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            9,
            rusqlite::types::Type::Text,
            Box::new(StoreError::InvalidEnum {
                kind: "shell_job_status",
                value: status_raw,
            }),
        )
    })?;
    Ok(ShellJobRecord {
        job_id: row.get(0)?,
        bot_id: row.get(1)?,
        turn_id: row.get(2)?,
        command: row.get(3)?,
        cwd: row.get(4)?,
        pid: row.get(5)?,
        pgid: row.get(6)?,
        boot_id: row.get(7)?,
        proc_starttime: row.get(8)?,
        status,
        exit_code: row.get(10)?,
        output_path: row.get(11)?,
        sentinel_path: row.get(12)?,
        started_at: row.get(13)?,
        ended_at: row.get(14)?,
        last_seen_at: row.get(15)?,
    })
}

fn collect_shell_jobs<P: rusqlite::Params>(
    stmt: &mut rusqlite::Statement<'_>,
    params: P,
) -> StoreResult<Vec<ShellJobRecord>> {
    let rows = stmt.query_map(params, row_to_shell_job)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn insert_shell_job_sync(conn: &mut Connection, job: &ShellJobRecord) -> StoreResult<()> {
    conn.execute(
        r#"
        INSERT INTO shell_jobs (
            job_id, bot_id, turn_id, command, cwd, pid, pgid, boot_id,
            proc_starttime, status, exit_code, output_path, sentinel_path, started_at,
            ended_at, last_seen_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
        "#,
        params![
            job.job_id,
            job.bot_id,
            job.turn_id,
            job.command,
            job.cwd,
            job.pid,
            job.pgid,
            job.boot_id,
            job.proc_starttime,
            job.status.as_str(),
            job.exit_code,
            job.output_path,
            job.sentinel_path,
            job.started_at,
            job.ended_at,
            job.last_seen_at,
        ],
    )?;
    Ok(())
}

fn get_shell_job_sync(conn: &mut Connection, job_id: &str) -> StoreResult<Option<ShellJobRecord>> {
    conn.query_row(
        &format!("SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs WHERE job_id = ?1"),
        params![job_id],
        row_to_shell_job,
    )
    .optional()
    .map_err(StoreError::from)
}

fn list_shell_jobs_sync(
    conn: &mut Connection,
    status: Option<ShellJobStatus>,
) -> StoreResult<Vec<ShellJobRecord>> {
    // Newest first; rowid breaks ties so jobs sharing a whole-second timestamp stay stable.
    match status {
        Some(status) => {
            let mut stmt = conn.prepare(&format!(
                "SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs WHERE status = ?1 \
                 ORDER BY started_at DESC, rowid DESC"
            ))?;
            collect_shell_jobs(&mut stmt, params![status.as_str()])
        }
        None => {
            let mut stmt = conn.prepare(&format!(
                "SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs ORDER BY started_at DESC, rowid DESC"
            ))?;
            collect_shell_jobs(&mut stmt, [])
        }
    }
}

fn list_shell_jobs_for_bot_sync(
    conn: &mut Connection,
    bot_id: &str,
) -> StoreResult<Vec<ShellJobRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SHELL_JOB_COLUMNS} FROM shell_jobs WHERE bot_id = ?1 \
         ORDER BY started_at DESC, rowid DESC"
    ))?;
    collect_shell_jobs(&mut stmt, params![bot_id])
}

fn finish_shell_job_sync(
    conn: &mut Connection,
    job_id: &str,
    status: ShellJobStatus,
    exit_code: Option<i32>,
) -> StoreResult<bool> {
    // Refuse to "finish" a job into a non-terminal state: that would stamp `ended_at` on a row
    // that `running_shell_jobs` still returns, which no reattach pass could interpret.
    if matches!(status, ShellJobStatus::Running) {
        return Ok(false);
    }
    // The `status = 'running'` guard makes the transition write-once: whoever observes the
    // process first wins, and a late duplicate cannot clobber a real exit code.
    let changed = conn.execute(
        r#"
        UPDATE shell_jobs
        SET status = ?1, exit_code = ?2, ended_at = ?3, last_seen_at = ?3
        WHERE job_id = ?4 AND status = 'running'
        "#,
        params![status.as_str(), exit_code, Utc::now().to_rfc3339(), job_id],
    )?;
    Ok(changed > 0)
}
