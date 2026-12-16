//! `data/history/history.db`의 Run과 Step 기록.
//!
//! 실행 큐와 이력은 같은 Run 행이다. `id`는 등록 순서이고 `run_id`는 요청마다 발급하는 UUID다.
//! Job ID, Trigger ID, Trigger 종류, Step ID, 실행 순서는 기록한 뒤 바꾸지 않는다.
//! 현재 Job이나 Trigger를 수정하거나 삭제해도 이 행은 그대로 남는다.
//! 실행 큐는 `queued` 상태인 Run이고, 순서는 `id`다. 동시에 `running`인 Run은 하나다.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use thiserror::Error;
use uuid::Uuid;

use crate::job::JobId;

const SCHEMA_VERSION: i64 = 1;

/// Core가 다시 켜질 때 끝나지 않은 Run에 남기는 실패 원인.
pub const RESTART_FAILURE_REASON: &str = "Core restarted while this run was queued or running";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS job_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL UNIQUE,
    job_id TEXT NOT NULL,
    trigger_id TEXT NOT NULL,
    trigger_type TEXT NOT NULL,
    status TEXT NOT NULL,
    job_snapshot TEXT,
    requested_at_ms INTEGER NOT NULL,
    started_at_ms INTEGER,
    finished_at_ms INTEGER,
    duration_ms INTEGER,
    error TEXT
);

CREATE TABLE IF NOT EXISTS step_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL REFERENCES job_runs(run_id) ON DELETE CASCADE,
    step_id TEXT NOT NULL,
    execution_order INTEGER NOT NULL,
    started_at_ms INTEGER NOT NULL,
    finished_at_ms INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    status TEXT NOT NULL,
    error TEXT,
    UNIQUE (run_id, step_id),
    UNIQUE (run_id, execution_order)
);

CREATE INDEX IF NOT EXISTS job_runs_status_id ON job_runs (status, id);
";

#[derive(Debug, Error)]
pub enum HistoryError {
    #[error("failed to create the history directory {path}: {source}")]
    CreateDirectory {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to {operation} in {path}: {source}")]
    Sqlite {
        operation: &'static str,
        path: PathBuf,
        source: rusqlite::Error,
    },

    #[error("history database {path} uses schema version {version}, expected {SCHEMA_VERSION}")]
    UnsupportedSchema { path: PathBuf, version: i64 },

    #[error("run {run_id} was not found")]
    NotFound { run_id: Uuid },

    #[error("run {run_id} already has {field}")]
    AlreadyRecorded { run_id: Uuid, field: &'static str },

    #[error("step {step_id} is already recorded for run {run_id}")]
    DuplicateStep { run_id: Uuid, step_id: Uuid },

    #[error("run {run_id} already has execution order {execution_order}")]
    DuplicateOrder { run_id: Uuid, execution_order: u32 },

    #[error("{message}")]
    Invalid { message: String },
}

/// 요청 당시의 Trigger 종류. 이후 Trigger 설정이 바뀌어도 이 값은 유지한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    Manual,
    Interval,
    FileEvent,
    Http,
}

impl TriggerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Interval => "interval",
            Self::FileEvent => "file_event",
            Self::Http => "http",
        }
    }

    fn parse(value: &str) -> Result<Self, HistoryError> {
        match value {
            "manual" => Ok(Self::Manual),
            "interval" => Ok(Self::Interval),
            "file_event" => Ok(Self::FileEvent),
            "http" => Ok(Self::Http),
            _ => Err(HistoryError::invalid(format!(
                "trigger type `{value}` is not supported"
            ))),
        }
    }
}

/// Run의 현재 또는 최종 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Queued,
    Running,
    Success,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Success => "success",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(value: &str) -> Result<Self, HistoryError> {
        match value {
            "queued" => Ok(Self::Queued),
            "running" => Ok(Self::Running),
            "success" => Ok(Self::Success),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(HistoryError::invalid(format!(
                "run status `{value}` is not supported"
            ))),
        }
    }

    fn is_terminal(self) -> bool {
        matches!(self, Self::Success | Self::Failed | Self::Cancelled)
    }
}

/// Step 하나의 실행 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Success,
    Failed,
    Cancelled,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(value: &str) -> Result<Self, HistoryError> {
        match value {
            "success" => Ok(Self::Success),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(HistoryError::invalid(format!(
                "step status `{value}` is not supported"
            ))),
        }
    }
}

/// 실행 요청 접수에 필요한 정보. 시각은 Unix epoch 밀리초다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRequest {
    job_id: JobId,
    trigger_id: Uuid,
    trigger_kind: TriggerKind,
    requested_at_ms: i64,
}

impl RunRequest {
    pub fn new(
        job_id: JobId,
        trigger_id: Uuid,
        trigger_kind: TriggerKind,
        requested_at_ms: i64,
    ) -> Self {
        Self {
            job_id,
            trigger_id,
            trigger_kind,
            requested_at_ms,
        }
    }
}

/// 종료 처리에 남기는 상태, 시각, 실패 원인.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFinish {
    status: RunStatus,
    finished_at_ms: i64,
    error: Option<String>,
}

impl RunFinish {
    pub fn new(
        status: RunStatus,
        finished_at_ms: i64,
        error: Option<String>,
    ) -> Result<Self, HistoryError> {
        if !status.is_terminal() {
            return Err(HistoryError::invalid(
                "a finished run must be success, failed, or cancelled".to_string(),
            ));
        }
        let error = clean_error(error)?;
        match status {
            RunStatus::Failed if error.is_none() => {
                return Err(HistoryError::invalid(
                    "a failed run needs a failure reason".to_string(),
                ));
            }
            RunStatus::Success if error.is_some() => {
                return Err(HistoryError::invalid(
                    "a successful run cannot have a failure reason".to_string(),
                ));
            }
            _ => {}
        }
        Ok(Self {
            status,
            finished_at_ms,
            error,
        })
    }
}

/// 한 번의 실행 요청. 식별 필드는 생성 이후 바뀌지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    id: i64,
    run_id: Uuid,
    job_id: JobId,
    trigger_id: Uuid,
    trigger_kind: TriggerKind,
    status: RunStatus,
    job_snapshot: Option<String>,
    requested_at_ms: i64,
    started_at_ms: Option<i64>,
    finished_at_ms: Option<i64>,
    duration_ms: Option<i64>,
    error: Option<String>,
}

impl RunRecord {
    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn run_id(&self) -> Uuid {
        self.run_id
    }

    pub fn job_id(&self) -> &JobId {
        &self.job_id
    }

    pub fn trigger_id(&self) -> Uuid {
        self.trigger_id
    }

    pub fn trigger_kind(&self) -> TriggerKind {
        self.trigger_kind
    }

    pub fn status(&self) -> RunStatus {
        self.status
    }

    pub fn job_snapshot(&self) -> Option<&str> {
        self.job_snapshot.as_deref()
    }

    pub fn requested_at_ms(&self) -> i64 {
        self.requested_at_ms
    }

    pub fn started_at_ms(&self) -> Option<i64> {
        self.started_at_ms
    }

    pub fn finished_at_ms(&self) -> Option<i64> {
        self.finished_at_ms
    }

    pub fn duration_ms(&self) -> Option<i64> {
        self.duration_ms
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Snapshot 순서에 맞춰 남기는 Step 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRecord {
    run_id: Uuid,
    step_id: Uuid,
    execution_order: u32,
    started_at_ms: i64,
    finished_at_ms: i64,
    duration_ms: i64,
    status: StepStatus,
    error: Option<String>,
}

impl StepRecord {
    pub fn run_id(&self) -> Uuid {
        self.run_id
    }

    pub fn step_id(&self) -> Uuid {
        self.step_id
    }

    pub fn execution_order(&self) -> u32 {
        self.execution_order
    }

    pub fn started_at_ms(&self) -> i64 {
        self.started_at_ms
    }

    pub fn finished_at_ms(&self) -> i64 {
        self.finished_at_ms
    }

    pub fn duration_ms(&self) -> i64 {
        self.duration_ms
    }

    pub fn status(&self) -> StepStatus {
        self.status
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// 아직 저장하지 않은 Step 결과. 소요 시간은 시작·종료 시각으로 계산한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewStepRecord {
    run_id: Uuid,
    step_id: Uuid,
    execution_order: u32,
    started_at_ms: i64,
    finished_at_ms: i64,
    status: StepStatus,
    error: Option<String>,
}

impl NewStepRecord {
    pub fn new(
        run_id: Uuid,
        step_id: Uuid,
        execution_order: u32,
        started_at_ms: i64,
        finished_at_ms: i64,
        status: StepStatus,
        error: Option<String>,
    ) -> Result<Self, HistoryError> {
        if finished_at_ms < started_at_ms {
            return Err(HistoryError::invalid(
                "step finish time is earlier than its start time".to_string(),
            ));
        }
        let error = clean_error(error)?;
        match status {
            StepStatus::Failed if error.is_none() => {
                return Err(HistoryError::invalid(
                    "a failed step needs a failure reason".to_string(),
                ));
            }
            StepStatus::Success if error.is_some() => {
                return Err(HistoryError::invalid(
                    "a successful step cannot have a failure reason".to_string(),
                ));
            }
            _ => {}
        }
        Ok(Self {
            run_id,
            step_id,
            execution_order,
            started_at_ms,
            finished_at_ms,
            status,
            error,
        })
    }
}

/// `claim_next`가 큐에서 꺼낸 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueClaim {
    Started(RunRecord),
    Idle,
    Busy,
}

pub struct HistoryStore {
    path: PathBuf,
    connection: Mutex<Connection>,
}

impl HistoryStore {
    /// 파일이 없으면 만들고 스키마를 연다. 이미 있는 기록은 유지한다.
    pub fn open(path: &Path) -> Result<Self, HistoryError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| HistoryError::CreateDirectory {
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let connection = Connection::open(path).map_err(|source| HistoryError::Sqlite {
            operation: "open the database",
            path: path.to_path_buf(),
            source,
        })?;
        connection
            .pragma_update(None, "foreign_keys", 1_i64)
            .map_err(|source| HistoryError::Sqlite {
                operation: "enable foreign keys",
                path: path.to_path_buf(),
                source,
            })?;
        prepare_schema(&connection, path)?;

        Ok(Self {
            path: path.to_path_buf(),
            connection: Mutex::new(connection),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `queued` Run을 추가한다. FIFO 순번은 요청 시각이 아니라 등록 순서다.
    pub fn insert_queued(&self, request: &RunRequest) -> Result<RunRecord, HistoryError> {
        let run_id = Uuid::new_v4();
        self.with_connection("insert a run", |connection| {
            connection.execute(
                "INSERT INTO job_runs (
                    run_id, job_id, trigger_id, trigger_type, status, requested_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, 'queued', ?5)",
                params![
                    run_id.to_string(),
                    request.job_id.as_str(),
                    request.trigger_id.to_string(),
                    request.trigger_kind.as_str(),
                    request.requested_at_ms,
                ],
            )?;
            Ok(connection.last_insert_rowid())
        })?;
        self.get(run_id)
    }

    pub fn get(&self, run_id: Uuid) -> Result<RunRecord, HistoryError> {
        self.with_connection("read a run", |connection| {
            let record = connection
                .query_row(
                    "SELECT id, run_id, job_id, trigger_id, trigger_type, status, job_snapshot,
                            requested_at_ms, started_at_ms, finished_at_ms, duration_ms, error
                     FROM job_runs WHERE run_id = ?1",
                    params![run_id.to_string()],
                    map_run,
                )
                .optional()?;
            record.ok_or(HistoryError::NotFound { run_id })
        })
    }

    /// 실행에 실제로 사용한 Job JSON을 한 번만 남긴다.
    pub fn record_snapshot(&self, run_id: Uuid, job_json: &str) -> Result<(), HistoryError> {
        serde_json::from_str::<serde_json::Value>(job_json).map_err(|error| {
            HistoryError::invalid(format!("job snapshot is not valid JSON: {error}"))
        })?;

        self.with_connection("record a job snapshot", |connection| {
            let tx = connection.transaction()?;
            let current = load_run(&tx, run_id)?;
            if current.job_snapshot.is_some() {
                return Err(HistoryError::AlreadyRecorded {
                    run_id,
                    field: "a job snapshot",
                });
            }
            if current.status.is_terminal() {
                return Err(HistoryError::invalid(format!(
                    "run {run_id} is already finished and cannot gain a job snapshot"
                )));
            }
            tx.execute(
                "UPDATE job_runs SET job_snapshot = ?1 WHERE run_id = ?2",
                params![job_json, run_id.to_string()],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    /// 가장 오래된 `queued` Run만 `running`으로 바꾼다. 이미 실행 중이면 다른 Run을 시작하지 않는다.
    pub fn record_started(&self, run_id: Uuid, started_at_ms: i64) -> Result<(), HistoryError> {
        self.with_connection("record a run start", |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            start_queued(&tx, run_id, started_at_ms)?;
            tx.commit()?;
            Ok(())
        })
    }

    /// 큐에서 가장 오래된 Run의 실행 권한을 원자적으로 가져온다.
    ///
    /// 대기 Run이 없으면 `Idle`, 이미 실행 중인 Run이 있으면 `Busy`다.
    /// 취소가 먼저 반영된 Run은 시작하지 않는다.
    pub fn claim_next(&self, started_at_ms: i64) -> Result<QueueClaim, HistoryError> {
        self.with_connection("claim the next run", |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if running_id(&tx)?.is_some() {
                tx.commit()?;
                return Ok(QueueClaim::Busy);
            }
            let Some(oldest) = oldest_queued_id(&tx)? else {
                tx.commit()?;
                return Ok(QueueClaim::Idle);
            };
            let run_id = run_id_for_sequence(&tx, oldest)?;
            start_queued(&tx, run_id, started_at_ms)?;
            let started = load_run(&tx, run_id)?;
            tx.commit()?;
            Ok(QueueClaim::Started(started))
        })
    }

    /// 아직 시작하지 않은 Run만 취소한다. 이미 `running`으로 넘어간 Run은 그대로 둔다.
    pub fn cancel_queued(
        &self,
        run_id: Uuid,
        finished_at_ms: i64,
        error: Option<String>,
    ) -> Result<RunRecord, HistoryError> {
        let finish = RunFinish::new(RunStatus::Cancelled, finished_at_ms, error)?;
        self.with_connection("cancel a queued run", |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current = load_run(&tx, run_id)?;
            if current.status != RunStatus::Queued {
                return Err(HistoryError::invalid(format!(
                    "run {run_id} is {} and cannot be cancelled from the queue",
                    current.status.as_str()
                )));
            }
            apply_finish(&tx, &current, &finish)?;
            tx.commit()?;
            Ok(())
        })?;
        self.get(run_id)
    }

    /// 이전 실행에서 남은 `queued`와 `running` Run을 `failed`로 닫는다. 새 Run은 만들지 않는다.
    pub fn fail_unfinished_runs(
        &self,
        finished_at_ms: i64,
    ) -> Result<Vec<RunRecord>, HistoryError> {
        let finish = RunFinish::new(
            RunStatus::Failed,
            finished_at_ms,
            Some(RESTART_FAILURE_REASON.to_string()),
        )?;
        self.with_connection("fail unfinished runs", |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let ids = unfinished_run_ids(&tx)?;
            let mut failed = Vec::with_capacity(ids.len());
            for run_id in ids {
                let current = load_run(&tx, run_id)?;
                apply_finish(&tx, &current, &finish)?;
                failed.push(load_run(&tx, run_id)?);
            }
            tx.commit()?;
            Ok(failed)
        })
    }

    /// 종료 상태와 종료 시각을 남긴다. 시작하지 않은 Run에는 소요 시간을 쓰지 않는다.
    ///
    /// 끝난 Run은 다시 `queued`로 돌아가지 않는다.
    pub fn record_finished(&self, run_id: Uuid, finish: &RunFinish) -> Result<(), HistoryError> {
        self.with_connection("record a run finish", |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current = load_run(&tx, run_id)?;
            if current.finished_at_ms.is_some() || current.status.is_terminal() {
                return Err(HistoryError::AlreadyRecorded {
                    run_id,
                    field: "a finish time",
                });
            }
            apply_finish(&tx, &current, finish)?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Step 결과를 해당 Run에 한 번만 붙인다. 실행 순서는 Snapshot 기준이다.
    pub fn record_step(&self, step: &NewStepRecord) -> Result<(), HistoryError> {
        self.with_connection("record a step", |connection| {
            let tx = connection.transaction()?;
            let _run = load_run(&tx, step.run_id)?;
            let existing_step: Option<String> = tx
                .query_row(
                    "SELECT step_id FROM step_runs WHERE run_id = ?1 AND step_id = ?2",
                    params![step.run_id.to_string(), step.step_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            if existing_step.is_some() {
                return Err(HistoryError::DuplicateStep {
                    run_id: step.run_id,
                    step_id: step.step_id,
                });
            }
            let existing_order: Option<i64> = tx
                .query_row(
                    "SELECT execution_order FROM step_runs WHERE run_id = ?1 AND execution_order = ?2",
                    params![step.run_id.to_string(), step.execution_order],
                    |row| row.get(0),
                )
                .optional()?;
            if existing_order.is_some() {
                return Err(HistoryError::DuplicateOrder {
                    run_id: step.run_id,
                    execution_order: step.execution_order,
                });
            }

            let duration_ms = step.finished_at_ms - step.started_at_ms;
            tx.execute(
                "INSERT INTO step_runs (
                    run_id, step_id, execution_order, started_at_ms, finished_at_ms,
                    duration_ms, status, error
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    step.run_id.to_string(),
                    step.step_id.to_string(),
                    step.execution_order,
                    step.started_at_ms,
                    step.finished_at_ms,
                    duration_ms,
                    step.status.as_str(),
                    step.error,
                ],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Snapshot에 기록된 실행 순서대로 Step을 돌려준다.
    pub fn steps(&self, run_id: Uuid) -> Result<Vec<StepRecord>, HistoryError> {
        self.with_connection("read steps", |connection| {
            let _run = load_run(connection, run_id)?;
            let mut statement = connection.prepare(
                "SELECT run_id, step_id, execution_order, started_at_ms, finished_at_ms,
                        duration_ms, status, error
                 FROM step_runs WHERE run_id = ?1 ORDER BY execution_order ASC",
            )?;
            let rows = statement.query_map(params![run_id.to_string()], map_step)?;
            let mut steps = Vec::new();
            for row in rows {
                steps.push(row?);
            }
            Ok(steps)
        })
    }

    fn with_connection<T>(
        &self,
        operation: &'static str,
        body: impl FnOnce(&mut Connection) -> Result<T, HistoryError>,
    ) -> Result<T, HistoryError> {
        let mut connection = self
            .connection
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        body(&mut connection).map_err(|error| match error {
            HistoryError::Sqlite { source, .. } => HistoryError::Sqlite {
                operation,
                path: self.path.clone(),
                source,
            },
            other => other,
        })
    }
}

impl HistoryError {
    fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid {
            message: message.into(),
        }
    }
}

fn prepare_schema(connection: &Connection, path: &Path) -> Result<(), HistoryError> {
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|source| HistoryError::Sqlite {
            operation: "read the schema version",
            path: path.to_path_buf(),
            source,
        })?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    if version != 0 {
        return Err(HistoryError::UnsupportedSchema {
            path: path.to_path_buf(),
            version,
        });
    }

    connection
        .execute_batch(SCHEMA)
        .map_err(|source| HistoryError::Sqlite {
            operation: "create the schema",
            path: path.to_path_buf(),
            source,
        })?;
    connection
        .pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(|source| HistoryError::Sqlite {
            operation: "store the schema version",
            path: path.to_path_buf(),
            source,
        })?;
    Ok(())
}

pub fn current_time_ms() -> Result<i64, HistoryError> {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| {
            HistoryError::invalid("system clock is earlier than the Unix epoch".to_string())
        })?;
    i64::try_from(elapsed.as_millis()).map_err(|_| {
        HistoryError::invalid("system clock does not fit a millisecond timestamp".to_string())
    })
}

fn start_queued(
    tx: &Transaction<'_>,
    run_id: Uuid,
    started_at_ms: i64,
) -> Result<(), HistoryError> {
    let current = load_run(tx, run_id)?;
    if current.status != RunStatus::Queued {
        return Err(HistoryError::invalid(format!(
            "run {run_id} is {} and cannot start",
            current.status.as_str()
        )));
    }
    if current.started_at_ms.is_some() {
        return Err(HistoryError::AlreadyRecorded {
            run_id,
            field: "a start time",
        });
    }
    if running_id(tx)?.is_some() {
        return Err(HistoryError::invalid(
            "another run is already running".to_string(),
        ));
    }
    let Some(oldest) = oldest_queued_id(tx)? else {
        return Err(HistoryError::invalid(format!(
            "run {run_id} is not waiting in the queue"
        )));
    };
    if oldest != current.id {
        return Err(HistoryError::invalid(
            "only the oldest queued run can start".to_string(),
        ));
    }

    let changed = tx.execute(
        "UPDATE job_runs
         SET status = 'running', started_at_ms = ?1
         WHERE run_id = ?2 AND status = 'queued'",
        params![started_at_ms, run_id.to_string()],
    )?;
    if changed != 1 {
        return Err(HistoryError::invalid(format!(
            "run {run_id} left the queue before it could start"
        )));
    }
    Ok(())
}

fn apply_finish(
    tx: &Transaction<'_>,
    current: &RunRecord,
    finish: &RunFinish,
) -> Result<(), HistoryError> {
    if !finish_is_allowed(current.status, finish.status) {
        return Err(HistoryError::invalid(format!(
            "run {} cannot move from {} to {}",
            current.run_id,
            current.status.as_str(),
            finish.status.as_str()
        )));
    }
    let duration_ms = match current.started_at_ms {
        Some(started) if finish.finished_at_ms < started => {
            return Err(HistoryError::invalid(format!(
                "run {} finish time is earlier than its start time",
                current.run_id
            )));
        }
        Some(started) => Some(finish.finished_at_ms - started),
        None => None,
    };
    let changed = tx.execute(
        "UPDATE job_runs
         SET status = ?1, finished_at_ms = ?2, duration_ms = ?3, error = ?4
         WHERE run_id = ?5 AND status = ?6 AND finished_at_ms IS NULL",
        params![
            finish.status.as_str(),
            finish.finished_at_ms,
            duration_ms,
            finish.error,
            current.run_id.to_string(),
            current.status.as_str(),
        ],
    )?;
    if changed != 1 {
        return Err(HistoryError::invalid(format!(
            "run {} changed before its result could be recorded",
            current.run_id
        )));
    }
    Ok(())
}

fn finish_is_allowed(current: RunStatus, next: RunStatus) -> bool {
    match current {
        RunStatus::Queued => matches!(next, RunStatus::Failed | RunStatus::Cancelled),
        RunStatus::Running => next.is_terminal(),
        RunStatus::Success | RunStatus::Failed | RunStatus::Cancelled => false,
    }
}

fn running_id(tx: &Transaction<'_>) -> Result<Option<i64>, HistoryError> {
    tx.query_row(
        "SELECT id FROM job_runs WHERE status = 'running' LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
    .map_err(HistoryError::from)
}

fn oldest_queued_id(tx: &Transaction<'_>) -> Result<Option<i64>, HistoryError> {
    tx.query_row(
        "SELECT id FROM job_runs WHERE status = 'queued' ORDER BY id ASC LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
    .map_err(HistoryError::from)
}

fn unfinished_run_ids(tx: &Transaction<'_>) -> Result<Vec<Uuid>, HistoryError> {
    let mut statement = tx.prepare(
        "SELECT run_id FROM job_runs
         WHERE status IN ('queued', 'running')
         ORDER BY id ASC",
    )?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(parse_stored_uuid(&row?)?);
    }
    Ok(ids)
}

fn run_id_for_sequence(tx: &Transaction<'_>, id: i64) -> Result<Uuid, HistoryError> {
    let run_id: String = tx.query_row(
        "SELECT run_id FROM job_runs WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )?;
    parse_stored_uuid(&run_id)
}

fn parse_stored_uuid(value: &str) -> Result<Uuid, HistoryError> {
    Uuid::parse_str(value)
        .map_err(|_| HistoryError::invalid(format!("stored run id `{value}` is not a UUID")))
}

fn load_run(connection: &Connection, run_id: Uuid) -> Result<RunRecord, HistoryError> {
    connection
        .query_row(
            "SELECT id, run_id, job_id, trigger_id, trigger_type, status, job_snapshot,
                    requested_at_ms, started_at_ms, finished_at_ms, duration_ms, error
             FROM job_runs WHERE run_id = ?1",
            params![run_id.to_string()],
            map_run,
        )
        .optional()
        .map_err(sqlite)?
        .ok_or(HistoryError::NotFound { run_id })
}

fn map_run(row: &rusqlite::Row<'_>) -> Result<RunRecord, rusqlite::Error> {
    let run_id: String = row.get(1)?;
    let job_id: String = row.get(2)?;
    let trigger_id: String = row.get(3)?;
    let trigger_kind: String = row.get(4)?;
    let status: String = row.get(5)?;
    Ok(RunRecord {
        id: row.get(0)?,
        run_id: parse_uuid(&run_id)?,
        job_id: parse_job_id(&job_id)?,
        trigger_id: parse_uuid(&trigger_id)?,
        trigger_kind: parse_trigger_kind(&trigger_kind)?,
        status: parse_run_status(&status)?,
        job_snapshot: row.get(6)?,
        requested_at_ms: row.get(7)?,
        started_at_ms: row.get(8)?,
        finished_at_ms: row.get(9)?,
        duration_ms: row.get(10)?,
        error: row.get(11)?,
    })
}

fn map_step(row: &rusqlite::Row<'_>) -> Result<StepRecord, rusqlite::Error> {
    let run_id: String = row.get(0)?;
    let step_id: String = row.get(1)?;
    let status: String = row.get(6)?;
    let execution_order: i64 = row.get(2)?;
    let execution_order = u32::try_from(execution_order).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Integer,
            Box::new(error),
        )
    })?;
    Ok(StepRecord {
        run_id: parse_uuid(&run_id)?,
        step_id: parse_uuid(&step_id)?,
        execution_order,
        started_at_ms: row.get(3)?,
        finished_at_ms: row.get(4)?,
        duration_ms: row.get(5)?,
        status: parse_step_status(&status)?,
        error: row.get(7)?,
    })
}

fn parse_uuid(value: &str) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn parse_job_id(value: &str) -> Result<JobId, rusqlite::Error> {
    JobId::parse(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn parse_trigger_kind(value: &str) -> Result<TriggerKind, rusqlite::Error> {
    TriggerKind::parse(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn parse_run_status(value: &str) -> Result<RunStatus, rusqlite::Error> {
    RunStatus::parse(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn parse_step_status(value: &str) -> Result<StepStatus, rusqlite::Error> {
    StepStatus::parse(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn sqlite(source: rusqlite::Error) -> HistoryError {
    HistoryError::Sqlite {
        operation: "query",
        path: PathBuf::new(),
        source,
    }
}

impl From<rusqlite::Error> for HistoryError {
    fn from(source: rusqlite::Error) -> Self {
        sqlite(source)
    }
}

fn clean_error(error: Option<String>) -> Result<Option<String>, HistoryError> {
    let Some(error) = error else {
        return Ok(None);
    };
    if error.trim().is_empty() {
        return Err(HistoryError::invalid(
            "a failure reason must not be empty".to_string(),
        ));
    }
    Ok(Some(error))
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{
        HistoryStore, NewStepRecord, QueueClaim, RESTART_FAILURE_REASON, RunFinish, RunRequest,
        RunStatus, StepStatus, TriggerKind,
    };
    use crate::job::{Job, JobId};
    use crate::paths::test_support::TempDir;

    const REQUESTED_AT: i64 = 1_700_000_000_000;

    #[test]
    fn opening_twice_keeps_the_recorded_run() {
        let temp = TempDir::new("history-open");
        let path = temp.path().join("history").join("history.db");
        let store = HistoryStore::open(&path).expect("create");
        let run = store
            .insert_queued(&request("sensor-connect", REQUESTED_AT))
            .expect("insert");
        drop(store);

        let reopened = HistoryStore::open(&path).expect("reopen");
        let loaded = reopened.get(run.run_id()).expect("kept");
        assert_eq!(loaded, run);
        assert!(path.is_file());
    }

    #[test]
    fn fifo_sequence_follows_insert_order_and_identity_stays_put() {
        let (_temp, store) = open_store("history-fifo");
        let later = store
            .insert_queued(&request("sensor-connect", REQUESTED_AT + 5_000))
            .expect("later request inserted first");
        let earlier = store
            .insert_queued(&request("data-collection", REQUESTED_AT))
            .expect("earlier request inserted second");

        assert!(
            later.id() < earlier.id(),
            "registration order is the integer id"
        );
        assert_ne!(later.run_id(), earlier.run_id());
        assert_eq!(later.status(), RunStatus::Queued);
        assert_eq!(later.job_id().as_str(), "sensor-connect");
        assert_eq!(later.trigger_kind(), TriggerKind::Manual);
        assert!(later.job_snapshot().is_none());
        assert!(later.started_at_ms().is_none());
        assert!(later.duration_ms().is_none());

        let mut renamed = Job::create(later.job_id().clone(), "Renamed", false).expect("job");
        renamed.rename("Changed after the request").expect("rename");
        let stored = store.get(later.run_id()).expect("stored");
        assert_eq!(stored.job_id().as_str(), "sensor-connect");
        assert_eq!(stored.trigger_id(), later.trigger_id());
        assert_eq!(stored.requested_at_ms(), REQUESTED_AT + 5_000);
        assert_ne!(renamed.name(), "sensor-connect");
    }

    #[test]
    fn records_the_snapshot_timing_and_steps_without_rewriting_them() {
        let (_temp, store) = open_store("history-steps");
        let run = store
            .insert_queued(&request("sensor-connect", REQUESTED_AT))
            .expect("insert");
        let job = Job::create(run.job_id().clone(), "Sensor", true).expect("job");
        let snapshot = job.to_json().expect("json");

        store
            .record_snapshot(run.run_id(), &snapshot)
            .expect("snapshot");
        let again = store
            .record_snapshot(run.run_id(), &snapshot)
            .expect_err("second snapshot");
        assert!(again.to_string().contains("job snapshot"), "{again}");

        store
            .record_started(run.run_id(), REQUESTED_AT + 20)
            .expect("start");
        let first_step = Uuid::new_v4();
        let second_step = Uuid::new_v4();
        store
            .record_step(&step(
                run.run_id(),
                second_step,
                1,
                StepStatus::Success,
                None,
            ))
            .expect("second in snapshot order");
        store
            .record_step(&step(
                run.run_id(),
                first_step,
                0,
                StepStatus::Failed,
                Some("image was not found".to_string()),
            ))
            .expect("first in snapshot order");

        let duplicate = store
            .record_step(&step(
                run.run_id(),
                first_step,
                2,
                StepStatus::Success,
                None,
            ))
            .expect_err("duplicate step");
        assert!(
            duplicate.to_string().contains("already recorded"),
            "{duplicate}"
        );

        store
            .record_finished(
                run.run_id(),
                &RunFinish::new(
                    RunStatus::Failed,
                    REQUESTED_AT + 80,
                    Some("step failed".to_string()),
                )
                .expect("finish"),
            )
            .expect("finish");

        let stored = store.get(run.run_id()).expect("run");
        assert_eq!(stored.job_snapshot(), Some(snapshot.as_str()));
        assert_eq!(stored.status(), RunStatus::Failed);
        assert_eq!(stored.started_at_ms(), Some(REQUESTED_AT + 20));
        assert_eq!(stored.finished_at_ms(), Some(REQUESTED_AT + 80));
        assert_eq!(stored.duration_ms(), Some(60));
        assert_eq!(stored.error(), Some("step failed"));
        assert_eq!(stored.job_id().as_str(), "sensor-connect");
        assert_eq!(stored.trigger_id(), run.trigger_id());

        let steps = store.steps(run.run_id()).expect("steps");
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].execution_order(), 0);
        assert_eq!(steps[0].step_id(), first_step);
        assert_eq!(steps[0].status(), StepStatus::Failed);
        assert_eq!(steps[0].error(), Some("image was not found"));
        assert_eq!(steps[0].duration_ms(), 15);
        assert_eq!(steps[1].execution_order(), 1);
        assert_eq!(steps[1].step_id(), second_step);
        assert_eq!(steps[1].run_id(), run.run_id());
    }

    #[test]
    fn a_cancelled_queued_run_has_no_start_time_or_duration() {
        let (_temp, store) = open_store("history-cancel");
        let run = store
            .insert_queued(&request("sensor-connect", REQUESTED_AT))
            .expect("insert");
        store
            .record_finished(
                run.run_id(),
                &RunFinish::new(RunStatus::Cancelled, REQUESTED_AT + 5, None).expect("cancel"),
            )
            .expect("cancel");

        let stored = store.get(run.run_id()).expect("stored");
        assert_eq!(stored.status(), RunStatus::Cancelled);
        assert!(stored.started_at_ms().is_none());
        assert!(stored.duration_ms().is_none());
        assert!(stored.job_snapshot().is_none());
        assert_eq!(stored.finished_at_ms(), Some(REQUESTED_AT + 5));
        assert!(store.steps(run.run_id()).expect("no steps").is_empty());

        let repeat = store
            .record_finished(
                run.run_id(),
                &RunFinish::new(
                    RunStatus::Failed,
                    REQUESTED_AT + 9,
                    Some("again".to_string()),
                )
                .expect("second finish"),
            )
            .expect_err("already finished");
        assert!(repeat.to_string().contains("finish time"), "{repeat}");
        assert_eq!(
            store.get(run.run_id()).expect("unchanged").status(),
            RunStatus::Cancelled
        );
    }

    #[test]
    fn the_queue_starts_the_oldest_run_and_keeps_duplicate_jobs() {
        let (_temp, store) = open_store("history-queue");
        let first = store
            .insert_queued(&request("sensor-connect", REQUESTED_AT + 50))
            .expect("first");
        let second = store
            .insert_queued(&request("sensor-connect", REQUESTED_AT))
            .expect("duplicate job");
        let third = store
            .insert_queued(&request("data-collection", REQUESTED_AT + 10))
            .expect("third");
        assert!(first.id() < second.id() && second.id() < third.id());

        let QueueClaim::Started(started) = store.claim_next(REQUESTED_AT + 100).expect("claim")
        else {
            panic!("the oldest queued run should start");
        };
        assert_eq!(started.run_id(), first.run_id());
        assert_eq!(started.status(), RunStatus::Running);
        assert_eq!(started.started_at_ms(), Some(REQUESTED_AT + 100));
        assert_eq!(
            store.get(second.run_id()).expect("second").status(),
            RunStatus::Queued
        );

        assert_eq!(
            store.claim_next(REQUESTED_AT + 110).expect("busy"),
            QueueClaim::Busy
        );
        let skipped = store
            .record_started(second.run_id(), REQUESTED_AT + 110)
            .expect_err("second start");
        assert!(skipped.to_string().contains("already running"), "{skipped}");
        assert_eq!(
            store.get(second.run_id()).expect("still queued").status(),
            RunStatus::Queued
        );

        let not_cancelled = store
            .cancel_queued(first.run_id(), REQUESTED_AT + 120, None)
            .expect_err("running run stays running");
        assert!(
            not_cancelled.to_string().contains("running"),
            "{not_cancelled}"
        );
        assert_eq!(
            store.get(first.run_id()).expect("running").status(),
            RunStatus::Running
        );

        let cancelled = store
            .cancel_queued(second.run_id(), REQUESTED_AT + 120, None)
            .expect("cancel the waiting duplicate");
        assert_eq!(cancelled.status(), RunStatus::Cancelled);
        assert!(cancelled.started_at_ms().is_none());
        assert!(cancelled.duration_ms().is_none());

        let queued_success = store
            .record_finished(
                third.run_id(),
                &RunFinish::new(RunStatus::Success, REQUESTED_AT + 130, None).expect("success"),
            )
            .expect_err("a queued run cannot succeed");
        assert!(
            queued_success.to_string().contains("cannot move"),
            "{queued_success}"
        );
        assert_eq!(
            store.get(third.run_id()).expect("still queued").status(),
            RunStatus::Queued
        );

        store
            .record_finished(
                first.run_id(),
                &RunFinish::new(RunStatus::Success, REQUESTED_AT + 140, None).expect("success"),
            )
            .expect("finish");
        let QueueClaim::Started(next) = store.claim_next(REQUESTED_AT + 150).expect("next") else {
            panic!("the remaining queued run should start");
        };
        assert_eq!(next.run_id(), third.run_id());

        let requeued = store
            .record_started(first.run_id(), REQUESTED_AT + 160)
            .expect_err("finished run stays finished");
        assert!(requeued.to_string().contains("cannot start"), "{requeued}");
        assert_eq!(
            store.get(first.run_id()).expect("success").status(),
            RunStatus::Success
        );

        let success_from_queue = store.record_finished(
            third.run_id(),
            &RunFinish::new(RunStatus::Success, REQUESTED_AT + 170, None).expect("too early"),
        );
        assert!(success_from_queue.is_ok());
    }

    #[test]
    fn startup_fails_unfinished_runs_without_queueing_them_again() {
        let temp = TempDir::new("history-restart");
        let path = temp.path().join("history.db");
        let snapshot = "{\"schema_version\":1}";
        let (running_id, waiting_id) = {
            let store = HistoryStore::open(&path).expect("open");
            let running = store
                .insert_queued(&request("sensor-connect", REQUESTED_AT))
                .expect("first");
            let waiting = store
                .insert_queued(&request("sensor-connect", REQUESTED_AT + 1))
                .expect("second");
            store.claim_next(REQUESTED_AT + 10).expect("start oldest");
            store
                .record_snapshot(running.run_id(), snapshot)
                .expect("running snapshot");
            store
                .record_snapshot(waiting.run_id(), snapshot)
                .expect("queued snapshot");
            store
                .record_step(&step(
                    running.run_id(),
                    Uuid::new_v4(),
                    0,
                    StepStatus::Success,
                    None,
                ))
                .expect("step");
            (running.run_id(), waiting.run_id())
        };

        let store = HistoryStore::open(&path).expect("reopen");
        let failed = store
            .fail_unfinished_runs(REQUESTED_AT + 40)
            .expect("cleanup");
        assert_eq!(failed.len(), 2);
        assert_eq!(
            store.claim_next(REQUESTED_AT + 50).expect("not rerun"),
            QueueClaim::Idle
        );

        let waiting = store.get(waiting_id).expect("queued");
        assert_eq!(waiting.status(), RunStatus::Failed);
        assert!(waiting.started_at_ms().is_none());
        assert!(waiting.duration_ms().is_none());
        assert_eq!(waiting.job_snapshot(), Some(snapshot));
        assert_eq!(waiting.error(), Some(RESTART_FAILURE_REASON));

        let running = store.get(running_id).expect("running");
        assert_eq!(running.status(), RunStatus::Failed);
        assert_eq!(running.started_at_ms(), Some(REQUESTED_AT + 10));
        assert_eq!(running.duration_ms(), Some(30));
        assert_eq!(running.job_snapshot(), Some(snapshot));
        assert_eq!(running.error(), Some(RESTART_FAILURE_REASON));
        assert_eq!(store.steps(running_id).expect("steps").len(), 1);

        let fresh = store
            .insert_queued(&request("data-collection", REQUESTED_AT + 60))
            .expect("new request after cleanup");
        assert_eq!(fresh.status(), RunStatus::Queued);
        assert_ne!(fresh.run_id(), running_id);
    }

    fn open_store(label: &str) -> (TempDir, HistoryStore) {
        let temp = TempDir::new(label);
        let path = temp.path().join("history.db");
        let store = HistoryStore::open(&path).expect("open");
        (temp, store)
    }

    fn request(job_id: &str, requested_at_ms: i64) -> RunRequest {
        RunRequest::new(
            JobId::parse(job_id).expect("job id"),
            Uuid::new_v4(),
            TriggerKind::Manual,
            requested_at_ms,
        )
    }

    fn step(
        run_id: Uuid,
        step_id: Uuid,
        execution_order: u32,
        status: StepStatus,
        error: Option<String>,
    ) -> NewStepRecord {
        NewStepRecord::new(
            run_id,
            step_id,
            execution_order,
            REQUESTED_AT + 30,
            REQUESTED_AT + 45,
            status,
            error,
        )
        .expect("step")
    }
}
