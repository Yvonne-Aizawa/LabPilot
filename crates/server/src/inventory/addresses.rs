use super::{db_error, subnets::validate_address, valid_fields, Auth};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddressInput {
    interface: String,
    subnet_id: i64,
    address: String,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct Address {
    id: i64,
    interface: String,
    subnet_id: i64,
    address: String,
}

/// Lees de adreskoppelingen per netwerkinterface.
#[utoipa::path(
    get,path="/api/v1/devices/{id}/addresses",
    params(("id"=i64,Path),("labpilot_session"=String,Cookie)),
    responses(
        (status=200,body=[Address]),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekend apparaat"),
    )
)]
pub(crate) async fn list_addresses(
    State(state): State<Auth>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Address>>, StatusCode> {
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    sqlx::query("SELECT id FROM devices WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let rows =
        sqlx::query_as("SELECT * FROM device_addresses WHERE device_id=? ORDER BY interface, id")
            .bind(id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(rows))
}

/// Koppel een adres aan een interface binnen het gekozen subnet.
#[utoipa::path(
    post,path="/api/v1/devices/{id}/addresses",
    params(("id"=i64,Path),("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header)),
    request_body=AddressInput,
    responses(
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=201,body=Address),
        (status=409,description="Adres al gekoppeld"),
        (status=422,description="Ongeldig adres, interface of subnet"),
    )
)]
pub(crate) async fn assign_address(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Json(input): Json<AddressInput>,
) -> Result<(StatusCode, Json<Address>), StatusCode> {
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    if !valid_fields(&input.interface, "", "") {
        return Err(invalid);
    }
    let address: IpAddr = input.address.parse().map_err(|_| invalid)?;
    let mut tx = state
        .pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(db_error)?;
    let location: i64 = sqlx::query_scalar("SELECT location_id FROM devices WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let cidr: String = sqlx::query_scalar("SELECT cidr FROM subnets WHERE id=? AND location_id=?")
        .bind(input.subnet_id)
        .bind(location)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(invalid)?;
    validate_address(&cidr, Some(address))?;
    let row = sqlx::query_as(
        "INSERT INTO device_addresses(device_id, location_id, subnet_id, interface, address)
         VALUES (?, ?, ?, ?, ?) ON CONFLICT(subnet_id, address) DO NOTHING RETURNING *",
    )
    .bind(id)
    .bind(location)
    .bind(input.subnet_id)
    .bind(input.interface.trim())
    .bind(address.to_string())
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or(StatusCode::CONFLICT)?;
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// Koppel één adres los van het apparaat.
#[utoipa::path(
    delete,path="/api/v1/devices/{id}/addresses/{address_id}",
    params(("id"=i64,Path),("address_id"=i64,Path),("labpilot_session"=String,Cookie),("X-LabPilot-CSRF"=String,Header)),
    responses(
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=204,description="Adres losgekoppeld"),
        (status=404,description="Onbekende koppeling"),
    )
)]
pub(crate) async fn detach_address(
    State(state): State<Auth>,
    Path((id, address_id)): Path<(i64, i64)>,
) -> Result<StatusCode, StatusCode> {
    let result = sqlx::query("DELETE FROM device_addresses WHERE device_id=? AND id=?")
        .bind(id)
        .bind(address_id)
        .execute(&state.pool)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}
