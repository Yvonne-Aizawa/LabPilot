pub mod auth;
mod inventory;
pub mod jobs;
pub mod users;
use axum::{
    extract::{MatchedPath, Request},
    middleware::{self, Next},
    response::{Html, Response},
    routing::get,
    Json, Router,
};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};

#[derive(Serialize, ToSchema)]
struct Health {
    status: &'static str,
}

#[derive(Serialize, ToSchema)]
struct Version {
    version: &'static str,
}

/// Controleer of de server bereikbaar is.
#[utoipa::path(get, path = "/health", responses((status = 200, description = "Server bereikbaar", body = Health)))]
async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

/// Lees de pakketversie van de server.
#[utoipa::path(get, path = "/api/v1/version", responses((status = 200, description = "Pakketversie", body = Version)))]
async fn version() -> Json<Version> {
    Json(Version {
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[derive(OpenApi)]
#[openapi(
    info(
        description = "Alle actieve rollen mogen dashboard, servers, statistieken en logs bekijken en hun eigen wachtwoord wijzigen. Admin en Operator mogen diensten herstarten. Alleen Admin mag servers toevoegen en verwijderen en gebruikers en systeeminstellingen beheren."
    ),
    paths(
        health,
        version,
        jobs::create,
        jobs::details,
        jobs::audit,
        auth::login,
        auth::me,
        auth::logout,
        inventory::list_locations,
        inventory::get_location,
        inventory::create_location,
        inventory::update_location,
        inventory::delete_location,
        inventory::list_devices,
        inventory::get_device,
        inventory::create_device,
        inventory::update_device,
        inventory::delete_device,
        inventory::subnets::list_subnets,
        inventory::subnets::create_subnet,
        inventory::subnets::update_subnet,
        inventory::subnets::delete_subnet,
        inventory::addresses::list_addresses,
        inventory::addresses::assign_address,
        inventory::addresses::detach_address,
        inventory::list_services,
        inventory::create_service,
        inventory::update_service,
        inventory::delete_service,
        users::list,
        users::details,
        users::create,
        users::update,
        users::reset,
        users::change_password
    ),
    components(schemas(Health, Version, auth::Credentials, auth::Identity))
)]
struct Api;

async fn log_request(request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().cloned();
    let response = next.run(request).await;
    tracing::info!(
        route = route.as_ref().map_or("onbekend", MatchedPath::as_str),
        status = response.status().as_u16(),
        "Verzoek afgehandeld"
    );
    response
}

pub fn router(database: sqlx::SqlitePool, secure: bool) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/v1/version", get(version))
        .route(
            "/api/v1/openapi.json",
            get(|| async { Json(Api::openapi()) }),
        )
        .route("/docs", get(|| async { Html(include_str!("docs.html")) }))
        .merge(auth::routes(database, secure))
        .layer(middleware::from_fn(log_request))
}
