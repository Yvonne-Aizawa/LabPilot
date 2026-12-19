use crate::auth::{Auth, Identity, INTERNAL};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use labpilot_core::{ActionResult, ManagementAction, Provider, ProviderError};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::time::Duration;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum JobAction {
    CheckHealth,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateJob {
    action: JobAction,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct Job {
    id: i64,
    requester_id: i64,
    action: String,
    status: String,
    created_at: i64,
    started_at: Option<i64>,
    finished_at: Option<i64>,
    error: Option<String>,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct AuditEntry {
    id: i64,
    job_id: i64,
    requester_id: i64,
    action: String,
    result: String,
    created_at: i64,
}

/// Plan een gesimuleerde actie (Admin of Operator, met X-LabPilot-CSRF).
#[utoipa::path(post, path="/api/v1/jobs", operation_id="createJob", request_body=CreateJob,
    params(("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header,description="Waarde 1")),
    responses((status=202,description="In de wachtrij geplaatst",body=Job),
              (status=401,description="Ongeldige sessie"),(status=403,description="Onvoldoende rechten of CSRF-controle mislukt"),
              (status=422,description="Ongeldige actie"),(status=500,description="Interne fout")))]
pub(crate) async fn create(
    State(state): State<Auth>,
    Extension(identity): Extension<Identity>,
    Json(request): Json<CreateJob>,
) -> Result<(StatusCode, Json<Job>), StatusCode> {
    let action = match request.action {
        JobAction::CheckHealth => "check_health",
    };
    let mut tx = state.pool.begin().await.map_err(|_| INTERNAL)?;
    let job = sqlx::query_as("INSERT INTO jobs(requester_id, action) VALUES (?, ?) RETURNING *")
        .bind(identity.id)
        .bind(action)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| INTERNAL)?;
    tx.commit().await.map_err(|_| INTERNAL)?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

/// Lees de taakstatus (alle actieve rollen).
#[utoipa::path(get, path="/api/v1/jobs/{id}", operation_id="getJob", params(("labpilot_session"=String,Cookie),("id"=i64,Path)),
    responses((status=200,description="Taakstatus",body=Job),(status=401,description="Ongeldige sessie"),
              (status=404,description="Onbekende taak"),(status=500,description="Interne fout")))]
pub(crate) async fn details(
    State(state): State<Auth>,
    Path(id): Path<i64>,
) -> Result<Json<Job>, StatusCode> {
    sqlx::query_as("SELECT * FROM jobs WHERE id=?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| INTERNAL)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

/// Lees aanvragen en resultaten in registratievolgorde (alle actieve rollen).
#[utoipa::path(get, path="/api/v1/audit-log", params(("labpilot_session"=String,Cookie)),
    responses((status=200,description="Auditlog",body=[AuditEntry]),(status=401,description="Ongeldige sessie"),(status=500,description="Interne fout")))]
pub(crate) async fn audit(State(state): State<Auth>) -> Result<Json<Vec<AuditEntry>>, StatusCode> {
    sqlx::query_as("SELECT * FROM job_audit ORDER BY id")
        .fetch_all(&state.pool)
        .await
        .map(Json)
        .map_err(|_| INTERNAL)
}

pub async fn recover(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE jobs SET status='failed', error='interrupted', finished_at=unixepoch()
         WHERE status='running'",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn run_one(pool: &SqlitePool, provider: &impl Provider) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(
        "UPDATE jobs SET status='running', started_at=unixepoch()
         WHERE id=(SELECT id FROM jobs WHERE status='queued' ORDER BY id LIMIT 1)
         RETURNING id",
    )
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let Some(id) = id else {
        return Ok(false);
    };
    let (status, error) = match provider.execute(ManagementAction::CheckHealth).await {
        Ok(ActionResult::Healthy) => ("succeeded", None),
        Err(ProviderError::Unreachable) => ("failed", Some("unreachable")),
        Err(ProviderError::ActionFailed) => ("failed", Some("action_failed")),
    };
    let mut delay = Duration::from_millis(25);
    loop {
        let result = sqlx::query(
            "UPDATE jobs SET status=?, error=?, finished_at=unixepoch()
             WHERE id=? AND status='running'",
        )
        .bind(status)
        .bind(error)
        .bind(id)
        .execute(pool)
        .await;
        match result {
            Ok(write) if write.rows_affected() == 1 => return Ok(true),
            Ok(_) => return Err(sqlx::Error::RowNotFound),
            Err(err) if transient_write_error(&err) => {
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(1));
            }
            Err(err) => return Err(err),
        }
    }
}

fn transient_write_error(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::PoolTimedOut => true,
        sqlx::Error::Database(db) => db
            .code()
            .and_then(|code| code.parse::<i32>().ok())
            // The low byte of an extended SQLite code is its primary result code.
            .is_some_and(|code| matches!(code & 0xff, 5 | 6 | 10 | 13)), // SQLITE_BUSY, SQLITE_LOCKED, SQLITE_IOERR, SQLITE_FULL
        _ => false,
    }
}

/// Allow an in-flight job to finish, then cancel and join before closing SQLite.
pub async fn finish_worker(mut worker: tokio::task::JoinHandle<()>, grace: Duration) {
    if tokio::time::timeout(grace, &mut worker).await.is_err() {
        worker.abort();
        let _ = worker.await;
    }
}
