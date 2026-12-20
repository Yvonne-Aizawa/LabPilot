use super::{db_error, valid_fields, Auth, DeleteQuery};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SubnetInput {
    #[schema(min_length = 1, max_length = 120)]
    name: String,
    /// IPv4- of IPv6-netwerkadres met prefixlengte en zonder ingestelde hostbits.
    cidr: String,
    #[schema(minimum = 1, maximum = 4094)]
    vlan_id: Option<i64>,
    /// Optioneel IP-adres binnen het subnet.
    gateway: Option<String>,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub(crate) struct Subnet {
    id: i64,
    location_id: i64,
    revision: i64,
    name: String,
    cidr: String,
    vlan_id: Option<i64>,
    gateway: Option<String>,
}

impl SubnetInput {
    fn validate(&self) -> Result<(), StatusCode> {
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;
        if !valid_fields(&self.name, "", "")
            || self.vlan_id.is_some_and(|id| !(1..=4094).contains(&id))
        {
            return Err(invalid);
        }
        let gateway = self
            .gateway
            .as_deref()
            .map(str::parse::<IpAddr>)
            .transpose()
            .map_err(|_| invalid)?;
        validate_address(&self.cidr, gateway)
    }
}

pub(super) fn validate_address(cidr: &str, candidate: Option<IpAddr>) -> Result<(), StatusCode> {
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    let (address, prefix) = cidr.split_once('/').ok_or(invalid)?;
    let network: IpAddr = address.parse().map_err(|_| invalid)?;
    let prefix: u32 = prefix
        .parse()
        .ok()
        .filter(|_| prefix.bytes().all(|b| b.is_ascii_digit()))
        .ok_or(invalid)?;
    let gateway = candidate.unwrap_or(network);
    let (bits, base, candidate) = match (network, gateway) {
        (IpAddr::V4(net), IpAddr::V4(ip)) => {
            (32, u128::from(net.to_bits()), u128::from(ip.to_bits()))
        }
        (IpAddr::V6(net), IpAddr::V6(ip)) => (128, net.to_bits(), ip.to_bits()),
        _ => return Err(invalid),
    };
    if prefix > bits {
        return Err(invalid);
    }
    let mask = u128::MAX.checked_shl(bits - prefix).unwrap_or(0);
    if base & mask != base || candidate & mask != base {
        return Err(invalid);
    }
    Ok(())
}

/// Registreer een subnet bij de locatie.
#[utoipa::path(
    post, path="/api/v1/locations/{id}/subnets",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=SubnetInput,
    responses(
        (status=201,description="Subnet geregistreerd",body=Subnet),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=409,description="De gekozen locatie bestaat niet meer"),
        (status=422,description="Ongeldige inventarisvelden"),
    )
)]
pub(crate) async fn create_subnet(
    State(state): State<Auth>,
    Path(id): Path<i64>,
    Json(input): Json<SubnetInput>,
) -> Result<(StatusCode, Json<Subnet>), StatusCode> {
    input.validate()?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let subnet = sqlx::query_as(
        "INSERT INTO subnets (location_id, name, cidr, vlan_id, gateway)
         VALUES (?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(id)
    .bind(input.name.trim())
    .bind(&input.cidr)
    .bind(input.vlan_id)
    .bind(input.gateway)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(subnet)))
}

/// Lees de geregistreerde subnetten van de locatie.
#[utoipa::path(
    get, path="/api/v1/locations/{id}/subnets",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path)),
    responses(
        (status=200,description="Subnetten op naam gesorteerd",body=[Subnet]),
        (status=401,description="Sessie vereist"),
        (status=404,description="Onbekende locatie"),
    )
)]
pub(crate) async fn list_subnets(
    State(state): State<Auth>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Subnet>>, StatusCode> {
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    sqlx::query("SELECT id FROM locations WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let subnets = sqlx::query_as(
        "SELECT * FROM subnets WHERE location_id=? ORDER BY name COLLATE NOCASE, id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(subnets))
}

/// Corrigeer een registratie bij de gekoppelde locatie.
#[utoipa::path(
    put, path="/api/v1/locations/{id}/subnets/{subnet_id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("subnet_id"=i64,Path),("revision"=i64,Query),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    request_body=SubnetInput,
    responses(
        (status=200,description="Registratie gewijzigd",body=Subnet),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=409,description="Gekoppelde adressen verhinderen deze wijziging"),
        (status=412,description="Registratie is inmiddels gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=404,description="Onbekende registratie op deze locatie"),
        (status=422,description="Ongeldige inventarisvelden"),
    )
)]
pub(crate) async fn update_subnet(
    State(state): State<Auth>,
    Path((id, subnet_id)): Path<(i64, i64)>,
    Query(query): Query<DeleteQuery>,
    Json(input): Json<SubnetInput>,
) -> Result<Json<Subnet>, StatusCode> {
    input.validate()?;
    let revision = query.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let updated = sqlx::query_as(
        "UPDATE subnets SET revision=revision+1, name=?, cidr=?, vlan_id=?, gateway=?
         WHERE location_id=? AND id=? AND revision=? RETURNING *",
    )
    .bind(input.name.trim())
    .bind(&input.cidr)
    .bind(input.vlan_id)
    .bind(input.gateway)
    .bind(id)
    .bind(subnet_id)
    .bind(revision)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some(row) = updated else {
        return Err(subnet_mismatch(&mut tx, id, subnet_id).await);
    };
    let addresses =
        sqlx::query_scalar::<_, String>("SELECT address FROM device_addresses WHERE subnet_id=?")
            .bind(subnet_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_error)?;
    for address in addresses {
        let address = address.parse().map_err(|_| super::INTERNAL)?;
        validate_address(&input.cidr, Some(address)).map_err(|_| StatusCode::CONFLICT)?;
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(row))
}

/// Verwijder de registratie.
#[utoipa::path(
    delete, path="/api/v1/locations/{id}/subnets/{subnet_id}",
    params(("labpilot_session"=String,Cookie),("id"=i64,Path),("subnet_id"=i64,Path),("revision"=i64,Query),("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    responses(
        (status=204,description="Registratie verwijderd"),
        (status=401,description="Sessie vereist"),
        (status=403,description="Admin en CSRF-header vereist"),
        (status=409,description="Gekoppelde adressen verhinderen deze wijziging"),
        (status=412,description="Registratie is inmiddels gewijzigd"),
        (status=428,description="Revisie vereist"),
        (status=404,description="Onbekende registratie op deze locatie"),
    )
)]
pub(crate) async fn delete_subnet(
    State(state): State<Auth>,
    Path((id, subnet_id)): Path<(i64, i64)>,
    Query(query): Query<DeleteQuery>,
) -> Result<StatusCode, StatusCode> {
    let revision = query.revision.ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let result = sqlx::query("DELETE FROM subnets WHERE location_id=? AND id=? AND revision=?")
        .bind(id)
        .bind(subnet_id)
        .bind(revision)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(subnet_mismatch(&mut tx, id, subnet_id).await);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn subnet_mismatch(
    conn: &mut sqlx::SqliteConnection,
    location_id: i64,
    subnet_id: i64,
) -> StatusCode {
    match sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subnets WHERE location_id=? AND id=?)")
        .bind(location_id)
        .bind(subnet_id)
        .fetch_one(conn)
        .await
    {
        Ok(true) => StatusCode::PRECONDITION_FAILED,
        Ok(false) => StatusCode::NOT_FOUND,
        Err(error) => db_error(error),
    }
}
