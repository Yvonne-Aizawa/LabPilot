use crate::auth::{Auth, Identity, CREDENTIAL_PAIR_LIMIT, INTERNAL};
use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::{
    extract::{ConnectInfo, Path, State},
    http::StatusCode,
    routing::{get, post},
    Extension, Json, Router,
};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use utoipa::ToSchema;

#[derive(Clone, Copy, Deserialize, Serialize, sqlx::Type, ToSchema)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum Role {
    Admin,
    Operator,
    Viewer,
}

#[derive(Clone, Copy)]
pub enum Action {
    View,
    RestartService,
    QueueJob,
    ManageServers,
    ManageUsers,
    ManageSettings,
    ChangePassword,
}

impl Role {
    pub fn allows(self, action: Action) -> bool {
        match action {
            Action::View | Action::ChangePassword => true,
            Action::RestartService | Action::QueueJob => {
                matches!(self, Self::Admin | Self::Operator)
            }
            Action::ManageServers | Action::ManageUsers | Action::ManageSettings => {
                matches!(self, Self::Admin)
            }
        }
    }
}

pub(crate) fn routes() -> Router<Auth> {
    Router::new()
        .route(
            "/api/v1/users",
            post(create).layer(CREDENTIAL_PAIR_LIMIT).get(list),
        )
        .route("/api/v1/users/{id}", get(details).patch(update))
        .route("/api/v1/users/{id}/password", post(reset))
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct User {
    id: i64,
    username: String,
    role: Role,
    active: bool,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateUser {
    username: String,
    password: String,
    role: Role,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateUser {
    username: Option<String>,
    role: Option<Role>,
    active: Option<bool>,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResetPassword {
    new_password: String,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangePassword {
    current_password: String,
    new_password: String,
}

fn write_error(error: sqlx::Error) -> StatusCode {
    if let Some(db) = error.as_database_error() {
        if db.is_unique_violation() || db.message() == "last active admin" {
            return StatusCode::CONFLICT;
        }
    }
    INTERNAL
}
fn validate_username(name: &str) -> Result<(), StatusCode> {
    if name.trim().is_empty() || name.len() > 2048 {
        Err(StatusCode::UNPROCESSABLE_ENTITY)
    } else {
        Ok(())
    }
}
async fn hash_password(password: String) -> Result<String, StatusCode> {
    if password.is_empty() || password.len() > 2048 {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|hash| hash.to_string())
            .map_err(|_| INTERNAL)
    })
    .await
    .map_err(|_| INTERNAL)?
}

/// Alle gebruikers (Admin).
#[utoipa::path(get, path = "/api/v1/users",
    params(("labpilot_session"=String,Cookie)),
    responses(
        (status=200,description="Gebruikersgegevens",body=[User]),
        (status=401,description="Ongeldige sessie of gegevens"),
        (status=403,description="Onvoldoende rechten of CSRF-controle mislukt"),
        (status=500,description="Interne fout")
    )
)]
pub(crate) async fn list(State(state): State<Auth>) -> Result<Json<Vec<User>>, StatusCode> {
    sqlx::query_as("SELECT id,username,role,active FROM users ORDER BY id")
        .fetch_all(&state.pool)
        .await
        .map(Json)
        .map_err(|_| INTERNAL)
}
/// Gebruiker opvragen (Admin).
#[utoipa::path(get, path = "/api/v1/users/{id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path)),
    responses(
        (status=200,description="Gebruikersgegevens",body=User),
        (status=404,description="Onbekende gebruiker"),
        (status=401,description="Ongeldige sessie of gegevens"),
        (status=403,description="Onvoldoende rechten of CSRF-controle mislukt"),
        (status=500,description="Interne fout")
    )
)]
pub(crate) async fn details(
    State(state): State<Auth>,
    Path(id): Path<i64>,
) -> Result<Json<User>, StatusCode> {
    sqlx::query_as("SELECT id,username,role,active FROM users WHERE id=?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| INTERNAL)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}
/// Actieve gebruiker aanmaken (Admin).
#[utoipa::path(post, path = "/api/v1/users",
    request_body = CreateUser,
    params(("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    responses(
        (status=201,description="Aangemaakt",body=User),
        (status=409,description="Naam bezet of laatste actieve Admin"),
        (status=401,description="Ongeldige sessie of gegevens"),
        (status=403,description="Onvoldoende rechten of CSRF-controle mislukt"),
        (status=500,description="Interne fout"),
        (status=422,description="Ongeldige velden")
    )
)]
pub(crate) async fn create(
    State(state): State<Auth>,
    Json(input): Json<CreateUser>,
) -> Result<(StatusCode, Json<User>), StatusCode> {
    validate_username(&input.username)?;
    let hash = hash_password(input.password).await?;
    let mut tx = state.pool.begin().await.map_err(write_error)?;
    let user = sqlx::query_as(
        "INSERT INTO users(username,password_hash,role) VALUES(?,?,?)
         RETURNING id,username,role,active",
    )
    .bind(input.username)
    .bind(hash)
    .bind(input.role)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_error)?;
    tx.commit().await.map_err(write_error)?;
    Ok((StatusCode::CREATED, Json(user)))
}
/// Naam, rol of actieve status wijzigen (Admin).
#[utoipa::path(patch, path = "/api/v1/users/{id}",
    request_body = UpdateUser,
    params(("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1"),("id"=i64,Path)),
    responses(
        (status=200,description="Gebruikersgegevens",body=User),
        (status=404,description="Onbekende gebruiker"),
        (status=409,description="Naam bezet of laatste actieve Admin"),
        (status=401,description="Ongeldige sessie of gegevens"),
        (status=403,description="Onvoldoende rechten of CSRF-controle mislukt"),
        (status=500,description="Interne fout"),
        (status=422,description="Ongeldige velden")
    )
)]
pub(crate) async fn update(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateUser>,
) -> Result<Json<User>, StatusCode> {
    if let Some(name) = &input.username {
        validate_username(name)?;
    }
    let mut tx = state.pool.begin().await.map_err(write_error)?;
    let user = sqlx::query_as(
        "UPDATE users SET username=coalesce(?,username),role=coalesce(?,role),active=coalesce(?,active) WHERE id=?
         RETURNING id,username,role,active"
    )
    .bind(input.username)
    .bind(input.role)
    .bind(input.active)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(write_error)?
    .ok_or(StatusCode::NOT_FOUND)?;
    tx.commit().await.map_err(write_error)?;
    Ok(Json(user))
}
/// Wachtwoord resetten en sessies intrekken (Admin).
#[utoipa::path(post, path = "/api/v1/users/{id}/password",
    request_body = ResetPassword,
    params(("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1"),("id"=i64,Path)),
    responses(
        (status=204,description="Gewijzigd"),
        (status=404,description="Onbekende gebruiker"),
        (status=401,description="Ongeldige sessie of gegevens"),
        (status=403,description="Onvoldoende rechten of CSRF-controle mislukt"),
        (status=500,description="Interne fout"),
        (status=422,description="Ongeldige velden")
    )
)]
pub(crate) async fn reset(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Json(input): Json<ResetPassword>,
) -> Result<StatusCode, StatusCode> {
    let hash = hash_password(input.new_password).await?;
    let result = sqlx::query("UPDATE users SET password_hash=? WHERE id=?")
        .bind(hash)
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(write_error)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}
/// Eigen wachtwoord wijzigen en alle eigen sessies intrekken (alle rollen).
#[utoipa::path(post, path = "/api/v1/auth/password",
    request_body = ChangePassword,
    params(("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    responses(
        (status=204,description="Gewijzigd"),
        (status=401,description="Ongeldige sessie of gegevens"),
        (status=403,description="Onvoldoende rechten of CSRF-controle mislukt"),
        (status=429,description="Te veel pogingen"),
        (status=500,description="Interne fout"),
        (status=422,description="Ongeldige velden")
    )
)]
pub(crate) async fn change_password(
    State(state): State<Auth>,
    Extension(user): Extension<Identity>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(input): Json<ChangePassword>,
) -> Result<StatusCode, StatusCode> {
    state.record_password_attempt(peer.ip())?;
    let old: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=? AND active")
        .bind(user.id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| INTERNAL)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let old = tokio::task::spawn_blocking(move || {
        let hash = PasswordHash::new(&old).map_err(|_| INTERNAL)?;
        Argon2::default()
            .verify_password(input.current_password.as_bytes(), &hash)
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        Ok::<_, StatusCode>(old)
    })
    .await
    .map_err(|_| INTERNAL)??;
    let new = hash_password(input.new_password).await?;
    let result =
        sqlx::query("UPDATE users SET password_hash=? WHERE id=? AND active AND password_hash=?")
            .bind(new)
            .bind(user.id)
            .bind(old)
            .execute(&state.pool)
            .await
            .map_err(write_error)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(StatusCode::NO_CONTENT)
}
