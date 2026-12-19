use crate::auth::{Auth, INTERNAL};
use axum::response::ErrorResponse;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

pub(crate) fn reads() -> Router<Auth> {
    Router::new()
        .route("/api/v1/locations", get(list_locations))
        .route("/api/v1/locations/{id}", get(get_location))
        .route("/api/v1/devices", get(list_devices))
        .route("/api/v1/devices/{id}", get(get_device))
}

pub(crate) fn writes() -> Router<Auth> {
    Router::new()
        .route("/api/v1/locations", post(create_location))
        .route(
            "/api/v1/locations/{id}",
            put(update_location).delete(delete_location),
        )
        .route("/api/v1/devices", post(create_device))
        .route(
            "/api/v1/devices/{id}",
            put(update_device).delete(delete_device),
        )
}

fn db_error(error: sqlx::Error) -> StatusCode {
    if error
        .as_database_error()
        .is_some_and(|db| db.is_foreign_key_violation())
    {
        StatusCode::CONFLICT
    } else {
        INTERNAL
    }
}

async fn create_once<'q, T>(
    pool: &sqlx::SqlitePool,
    collection: &'static str,
    key: Option<&str>,
    fields: impl Serialize,
    record_id: impl FnOnce(&T) -> i64,
    insert: sqlx::query::QueryAs<'q, sqlx::Sqlite, T, sqlx::sqlite::SqliteArguments<'q>>,
) -> Result<(StatusCode, Json<T>), ErrorResponse>
where
    T: Serialize + Send + Unpin + for<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow>,
{
    let Some(key) = key else {
        return Ok((
            StatusCode::CREATED,
            Json(insert.fetch_one(pool).await.map_err(db_error)?),
        ));
    };
    if key.is_empty() || key.len() > 128 {
        return Err(StatusCode::UNPROCESSABLE_ENTITY.into());
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;
    sqlx::query("DELETE FROM inventory_create_receipts WHERE expires_at <= unixepoch()")
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    let fingerprint = Sha256::digest(serde_json::to_vec(&fields).map_err(|_| INTERNAL)?).to_vec();
    let receipt: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT record_id, fingerprint FROM inventory_create_receipts WHERE collection=? AND request_id=?",
    )
    .bind(collection)
    .bind(key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let row = if let Some((id, original)) = receipt {
        if fingerprint != original {
            return Err((StatusCode::CONFLICT, "request_id_conflict").into());
        }
        sqlx::query_as(&format!("SELECT * FROM {collection} WHERE id=?"))
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?
            .ok_or(StatusCode::GONE)?
    } else {
        let row = insert.fetch_one(&mut *tx).await.map_err(db_error)?;
        sqlx::query("INSERT INTO inventory_create_receipts (collection, request_id, record_id, fingerprint) VALUES (?, ?, ?, ?)")
            .bind(collection).bind(key).bind(record_id(&row)).bind(fingerprint)
            .execute(&mut *tx).await.map_err(db_error)?;
        row
    };
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(row)))
}

fn valid_fields(name: &str, labels: &str, notes: &str) -> bool {
    !name.trim().is_empty()
        && !name.contains(['\0', '\r', '\n'])
        && !labels.contains(['\r', '\n'])
        && name.chars().count() <= 120
        && labels.chars().count() <= 500
        && notes.chars().count() <= 2000
}

fn valid_hostname(value: &str) -> bool {
    let host = value.strip_suffix('.').unwrap_or(value);
    host.len() <= 253
        && host.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

// POST and PUT share inventory fields. Keep revision optional during decoding
// so PUT can distinguish a missing precondition (428) from malformed JSON.
macro_rules! inventory_inputs {
    ($create:ident, $update:ident { $($fields:tt)* }) => {
        #[derive(Deserialize, ToSchema)]
        #[serde(deny_unknown_fields)]
        pub(crate) struct $create {
            #[serde(rename = "revision")]
            _revision: Option<i64>,
            /// Gedurende 24 uur na aanmaak geeft dezelfde sleutel bij dezelfde invoer het actuele record terug. Daarna kan de sleutel een nieuw record aanmaken.
            request_id: Option<String>,
            $($fields)*
        }

        #[derive(Deserialize, ToSchema)]
        #[serde(deny_unknown_fields)]
        pub(crate) struct $update {
            /// Revisie van het geopende record.
            #[schema(required = true, value_type = i64)]
            revision: Option<i64>,
            #[serde(rename = "request_id")]
            _request_id: Option<String>,
            $($fields)*
        }
    };
}

inventory_inputs!(
    LocationInput,
    LocationUpdate {
        name: String,
        #[serde(default)]
        /// Kommagescheiden labels.
        labels: String,
        #[serde(default)]
        notes: String,
    }
);

#[derive(Deserialize, Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct Location {
    revision: i64,
    id: i64,
    name: String,
    /// Kommagescheiden labels.
    labels: String,
    notes: String,
}

#[utoipa::path(
    get, path="/api/v1/locations",
    params(("labpilot_session"=String,Cookie)),
    responses(
        (status=200,description="Geslaagd",body=[Location]),
        (status=401,description="Sessie vereist"),
    )
)]
pub(crate) async fn list_locations(
    State(state): State<Auth>,
) -> Result<Json<Vec<Location>>, StatusCode> {
    Ok(Json(
        sqlx::query_as("SELECT * FROM locations ORDER BY name COLLATE NOCASE, id")
            .fetch_all(&state.pool)
            .await
            .map_err(db_error)?,
    ))
}

#[utoipa::path(
    get, path="/api/v1/locations/{id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path)),
    responses(
        (status=200,description="Geslaagd",body=Location),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend ID"),
    )
)]
pub(crate) async fn get_location(
    State(state): State<Auth>,
    Path(id): Path<i64>,
) -> Result<Json<Location>, StatusCode> {
    sqlx::query_as("SELECT * FROM locations WHERE id=?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(db_error)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

#[utoipa::path(
    post, path="/api/v1/locations",
    params(("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=LocationInput,
    responses(
        (status=410,description="Het eerder aangemaakte record is verwijderd"),
        (status=201,description="Geslaagd",body=Location),
        (status=409,description="request_id_conflict: de aanvraagsleutel is al gebruikt met andere gegevens",body=String),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=422,description="Ongeldige inventarisvelden"),
    )
)]
pub(crate) async fn create_location(
    State(state): State<Auth>,
    Json(input): Json<LocationInput>,
) -> Result<(StatusCode, Json<Location>), ErrorResponse> {
    if !valid_fields(&input.name, &input.labels, &input.notes) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY.into());
    }
    create_once(
        &state.pool,
        "locations",
        input.request_id.as_deref(),
        (input.name.trim(), &input.labels, &input.notes),
        |row: &Location| row.id,
        sqlx::query_as("INSERT INTO locations (name, labels, notes) VALUES (?, ?, ?) RETURNING *")
            .bind(input.name.trim())
            .bind(&input.labels)
            .bind(&input.notes),
    )
    .await
}

#[utoipa::path(
    put, path="/api/v1/locations/{id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=LocationUpdate,
    responses(
        (status=412,description="Record is gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=200,description="Geslaagd",body=Location),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend ID"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=422,description="Ongeldige inventarisvelden"),
    )
)]
pub(crate) async fn update_location(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Json(input): Json<LocationUpdate>,
) -> Result<Json<Location>, StatusCode> {
    if !valid_fields(&input.name, &input.labels, &input.notes) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let revision = input.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let updated = sqlx::query_as("UPDATE locations SET revision=revision+1, name=?, labels=?, notes=? WHERE id=? AND revision=? RETURNING *")
        .bind(input.name.trim())
        .bind(input.labels)
        .bind(input.notes)
        .bind(id)
.bind(revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
    let result = match updated {
        Some(row) => Ok(Json(row)),
        None => {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM locations WHERE id=?)")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_error)?;
            Err(if exists {
                StatusCode::PRECONDITION_FAILED
            } else {
                StatusCode::NOT_FOUND
            })
        }
    };
    tx.commit().await.map_err(db_error)?;
    result
}

#[derive(Deserialize)]
pub(crate) struct DeleteQuery {
    revision: Option<i64>,
}

#[utoipa::path(
    delete, path="/api/v1/locations/{id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("revision"=i64,Query),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    responses(
        (status=412,description="Record gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=204,description="Geslaagd"),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend ID"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=409,description="De locatie bevat nog apparaten"),
    )
)]
pub(crate) async fn delete_location(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Query(query): Query<DeleteQuery>,
) -> Result<StatusCode, StatusCode> {
    let revision = query.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let deleted = sqlx::query("DELETE FROM locations WHERE id=? AND revision=?")
        .bind(id)
        .bind(revision)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if deleted.rows_affected() == 0 {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM locations WHERE id=?)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        return Err(if exists {
            StatusCode::PRECONDITION_FAILED
        } else {
            StatusCode::NOT_FOUND
        });
    }
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

inventory_inputs!(
    DeviceInput,
    DeviceUpdate {
        name: String,
        #[serde(default)]
        /// Kommagescheiden labels.
        labels: String,
        #[serde(default)]
        notes: String,
        location_id: i64,
        #[serde(default)]
        hostname: String,
        #[serde(default)]
        ip: String,
    }
);

fn validate_device(
    name: &str,
    labels: &str,
    notes: &str,
    location_id: i64,
    hostname: &str,
    ip: &str,
) -> Result<(), StatusCode> {
    if !valid_fields(name, labels, notes)
        || location_id <= 0
        || (hostname.is_empty() && ip.is_empty())
        || (!hostname.is_empty() && !valid_hostname(hostname))
        || (!ip.is_empty() && ip.parse::<std::net::IpAddr>().is_err())
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    Ok(())
}

#[derive(Deserialize, Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct Device {
    revision: i64,
    id: i64,
    name: String,
    /// Kommagescheiden labels.
    labels: String,
    notes: String,
    location_id: i64,
    hostname: String,
    ip: String,
}

#[utoipa::path(
    get, path="/api/v1/devices",
    params(("labpilot_session"=String,Cookie)),
    responses(
        (status=200,description="Geslaagd",body=[Device]),
        (status=401,description="Sessie vereist"),
    )
)]
pub(crate) async fn list_devices(
    State(state): State<Auth>,
) -> Result<Json<Vec<Device>>, StatusCode> {
    Ok(Json(
        sqlx::query_as("SELECT * FROM devices ORDER BY name COLLATE NOCASE, id")
            .fetch_all(&state.pool)
            .await
            .map_err(db_error)?,
    ))
}

#[utoipa::path(
    get, path="/api/v1/devices/{id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path)),
    responses(
        (status=200,description="Geslaagd",body=Device),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend ID"),
    )
)]
pub(crate) async fn get_device(
    State(state): State<Auth>,
    Path(id): Path<i64>,
) -> Result<Json<Device>, StatusCode> {
    sqlx::query_as("SELECT * FROM devices WHERE id=?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(db_error)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

#[utoipa::path(
    post, path="/api/v1/devices",
    params(("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=DeviceInput,
    responses(
        (status=410,description="Het eerder aangemaakte record is verwijderd"),
        (status=201,description="Geslaagd",body=Device),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=422,description="Ongeldige inventarisvelden"),
        (status=409,description="Onbekende locatie (lege respons) of aanvraagsleutel gebruikt met andere gegevens (request_id_conflict)",body=String),
    )
)]
pub(crate) async fn create_device(
    State(state): State<Auth>,
    Json(input): Json<DeviceInput>,
) -> Result<(StatusCode, Json<Device>), ErrorResponse> {
    validate_device(
        &input.name,
        &input.labels,
        &input.notes,
        input.location_id,
        &input.hostname,
        &input.ip,
    )?;
    create_once(
        &state.pool,
        "devices",
        input.request_id.as_deref(),
        (
            input.name.trim(),
            &input.labels,
            &input.notes,
            input.location_id,
            &input.hostname,
            &input.ip,
        ),
        |row: &Device| row.id,
        sqlx::query_as(
            "INSERT INTO devices (name, labels, notes, location_id, hostname, ip)
         VALUES (?, ?, ?, ?, ?, ?) RETURNING *",
        )
        .bind(input.name.trim())
        .bind(&input.labels)
        .bind(&input.notes)
        .bind(input.location_id)
        .bind(&input.hostname)
        .bind(&input.ip),
    )
    .await
}

#[utoipa::path(
    put, path="/api/v1/devices/{id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=DeviceUpdate,
    responses(
        (status=412,description="Record is gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=200,description="Geslaagd",body=Device),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend ID"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=422,description="Ongeldige inventarisvelden"),
        (status=409,description="De gekozen locatie bestaat niet meer"),
    )
)]
pub(crate) async fn update_device(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Json(input): Json<DeviceUpdate>,
) -> Result<Json<Device>, StatusCode> {
    validate_device(
        &input.name,
        &input.labels,
        &input.notes,
        input.location_id,
        &input.hostname,
        &input.ip,
    )?;
    let revision = input.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let updated = sqlx::query_as(
        "UPDATE devices SET revision=revision+1, name=?, labels=?, notes=?, location_id=?, hostname=?, ip=?
         WHERE id=? AND revision=? RETURNING *",
    )
    .bind(input.name.trim())
    .bind(input.labels)
    .bind(input.notes)
    .bind(input.location_id)
    .bind(input.hostname)
    .bind(input.ip)
    .bind(id)
.bind(revision)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let result = match updated {
        Some(row) => Ok(Json(row)),
        None => {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM devices WHERE id=?)")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_error)?;
            Err(if exists {
                StatusCode::PRECONDITION_FAILED
            } else {
                StatusCode::NOT_FOUND
            })
        }
    };
    tx.commit().await.map_err(db_error)?;
    result
}

#[utoipa::path(
    delete, path="/api/v1/devices/{id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("revision"=i64,Query),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    responses(
        (status=412,description="Record gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=204,description="Geslaagd"),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend ID"),
        (status=403,description="Admin en CSRF-header vereist"),
    )
)]
pub(crate) async fn delete_device(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Query(query): Query<DeleteQuery>,
) -> Result<StatusCode, StatusCode> {
    let revision = query.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let deleted = sqlx::query("DELETE FROM devices WHERE id=? AND revision=?")
        .bind(id)
        .bind(revision)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if deleted.rows_affected() == 0 {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM devices WHERE id=?)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        return Err(if exists {
            StatusCode::PRECONDITION_FAILED
        } else {
            StatusCode::NOT_FOUND
        });
    }
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}
