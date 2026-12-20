pub(crate) mod addresses;
pub(crate) mod subnets;
use crate::auth::{Auth, INTERNAL};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub(crate) fn reads() -> Router<Auth> {
    Router::new()
        .route("/api/v1/locations", get(list_locations))
        .route("/api/v1/locations/{id}", get(get_location))
        .route("/api/v1/locations/{id}/subnets", get(subnets::list_subnets))
        .route(
            "/api/v1/devices/{id}/addresses",
            get(addresses::list_addresses),
        )
        .route("/api/v1/devices", get(list_devices))
        .route("/api/v1/devices/{id}", get(get_device))
        .route("/api/v1/devices/{id}/services", get(list_services))
}

pub(crate) fn writes() -> Router<Auth> {
    Router::new()
        .route("/api/v1/locations", post(create_location))
        .route(
            "/api/v1/locations/{id}",
            put(update_location).delete(delete_location),
        )
        .route(
            "/api/v1/locations/{id}/subnets",
            post(subnets::create_subnet),
        )
        .route(
            "/api/v1/locations/{id}/subnets/{subnet_id}",
            put(subnets::update_subnet).delete(subnets::delete_subnet),
        )
        .route(
            "/api/v1/devices/{id}/addresses",
            post(addresses::assign_address),
        )
        .route(
            "/api/v1/devices/{id}/addresses/{address_id}",
            axum::routing::delete(addresses::detach_address),
        )
        .route("/api/v1/devices", post(create_device))
        .route("/api/v1/devices/{id}/services", post(create_service))
        .route(
            "/api/v1/devices/{id}/services/{service_id}",
            put(update_service).delete(delete_service),
        )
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
            $($fields)*
        }

        #[derive(Deserialize, ToSchema)]
        #[serde(deny_unknown_fields)]
        pub(crate) struct $update {
            /// Revisie van het geopende record.
            #[schema(required = true, value_type = i64)]
            revision: Option<i64>,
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
        (status=201,description="Geslaagd",body=Location),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=422,description="Ongeldige inventarisvelden"),
    )
)]
pub(crate) async fn create_location(
    State(state): State<Auth>,
    Json(input): Json<LocationInput>,
) -> Result<(StatusCode, Json<Location>), StatusCode> {
    if !valid_fields(&input.name, &input.labels, &input.notes) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let row =
        sqlx::query_as("INSERT INTO locations (name, labels, notes) VALUES (?, ?, ?) RETURNING *")
            .bind(input.name.trim())
            .bind(&input.labels)
            .bind(&input.notes)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(row)))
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
        (status=409,description="De locatie bevat nog apparaten of subnetten"),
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
    #[serde(skip)]
    #[sqlx(rename = "device_type")]
    _device_type: labpilot_database::DeviceType,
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
        (status=201,description="Geslaagd",body=Device),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=422,description="Ongeldige inventarisvelden"),
        (status=409,description="De gekozen locatie bestaat niet meer"),
    )
)]
pub(crate) async fn create_device(
    State(state): State<Auth>,
    Json(input): Json<DeviceInput>,
) -> Result<(StatusCode, Json<Device>), StatusCode> {
    validate_device(
        &input.name,
        &input.labels,
        &input.notes,
        input.location_id,
        &input.hostname,
        &input.ip,
    )?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let row = sqlx::query_as(
        "INSERT INTO devices (name, labels, notes, location_id, hostname, ip)
         VALUES (?, ?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(input.name.trim())
    .bind(&input.labels)
    .bind(&input.notes)
    .bind(input.location_id)
    .bind(&input.hostname)
    .bind(&input.ip)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(row)))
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

#[derive(Deserialize, Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
enum InstallationType {
    Systemd,
    DockerCompose,
    Lxc,
    Vm,
    DockerContainer,
    Other,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ServiceInput {
    #[schema(min_length = 1, max_length = 120)]
    name: String,
    installation_type: InstallationType,
    #[schema(max_length = 2000)]
    description: Option<String>,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct Service {
    revision: i64,
    id: i64,
    device_id: i64,
    name: String,
    installation_type: InstallationType,
    description: Option<String>,
}

impl ServiceInput {
    fn validate(&self) -> Result<(), StatusCode> {
        if !valid_fields(
            &self.name,
            "",
            self.description.as_deref().unwrap_or_default(),
        ) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        Ok(())
    }
}

/// Registreer een service op het apparaat.
#[utoipa::path(
    post, path="/api/v1/devices/{id}/services",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=ServiceInput,
    responses(
        (status=201,description="Service geregistreerd",body=Service),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=409,description="Het gekozen apparaat bestaat niet meer"),
        (status=422,description="Ongeldige inventarisvelden"),
    )
)]
pub(crate) async fn create_service(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Json(input): Json<ServiceInput>,
) -> Result<(StatusCode, Json<Service>), StatusCode> {
    input.validate()?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let service = sqlx::query_as(
        "INSERT INTO services (device_id, name, installation_type, description)
         VALUES (?, ?, ?, ?) RETURNING *",
    )
    .bind(id)
    .bind(input.name.trim())
    .bind(input.installation_type)
    .bind(input.description)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(service)))
}

/// Lees de geregistreerde services van het apparaat.
#[utoipa::path(
    get, path="/api/v1/devices/{id}/services",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path)),
    responses(
        (status=200,description="Services op naam gesorteerd",body=[Service]),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend apparaat"),
    )
)]
pub(crate) async fn list_services(
    State(state): State<Auth>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Service>>, StatusCode> {
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    sqlx::query("SELECT id FROM devices WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let services =
        sqlx::query_as("SELECT * FROM services WHERE device_id=? ORDER BY name COLLATE NOCASE, id")
            .bind(id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(services))
}

/// Corrigeer een registratie op het gekoppelde apparaat.
#[utoipa::path(
    put, path="/api/v1/devices/{id}/services/{service_id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("service_id"=i64,Path),("revision"=i64,Query),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=ServiceInput,
    responses(
        (status=200,description="Registratie gewijzigd",body=Service),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=412,description="Registratie is inmiddels gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=404,description="Onbekende registratie op dit apparaat"),
        (status=422,description="Ongeldige inventarisvelden"),
    )
)]
pub(crate) async fn update_service(
    State(state): State<Auth>,
    Path((id, service_id)): Path<(i64, i64)>,
    Query(query): Query<DeleteQuery>,
    Json(input): Json<ServiceInput>,
) -> Result<Json<Service>, StatusCode> {
    input.validate()?;
    let revision = query.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let updated = sqlx::query_as(
        "UPDATE services SET revision=revision+1, name=?, installation_type=?, description=?
         WHERE device_id=? AND id=? AND revision=? RETURNING *",
    )
    .bind(input.name.trim())
    .bind(input.installation_type)
    .bind(input.description)
    .bind(id)
    .bind(service_id)
    .bind(revision)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some(row) = updated else {
        return Err(service_mismatch(&mut tx, id, service_id).await);
    };
    tx.commit().await.map_err(db_error)?;
    Ok(Json(row))
}

/// Verwijder de registratie terwijl de service blijft draaien.
#[utoipa::path(
    delete, path="/api/v1/devices/{id}/services/{service_id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("service_id"=i64,Path),("revision"=i64,Query),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    responses(
        (status=204,description="Registratie verwijderd"),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=412,description="Registratie is inmiddels gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=404,description="Onbekende registratie op dit apparaat"),
    )
)]
pub(crate) async fn delete_service(
    State(state): State<Auth>,
    Path((id, service_id)): Path<(i64, i64)>,
    Query(query): Query<DeleteQuery>,
) -> Result<StatusCode, StatusCode> {
    let revision = query.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let result = sqlx::query("DELETE FROM services WHERE device_id=? AND id=? AND revision=?")
        .bind(id)
        .bind(service_id)
        .bind(revision)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(service_mismatch(&mut tx, id, service_id).await);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn service_mismatch(
    conn: &mut sqlx::SqliteConnection,
    device_id: i64,
    service_id: i64,
) -> StatusCode {
    match sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM services WHERE device_id=? AND id=?)")
        .bind(device_id)
        .bind(service_id)
        .fetch_one(conn)
        .await
    {
        Ok(true) => StatusCode::PRECONDITION_FAILED,
        Ok(false) => StatusCode::NOT_FOUND,
        Err(error) => db_error(error),
    }
}
