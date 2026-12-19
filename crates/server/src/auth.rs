use crate::users::{self, Action, Role};
use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::Extension;
use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    io,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use utoipa::ToSchema;

// Both 2048-byte fields can expand sixfold when JSON escapes control characters.
pub(crate) const CREDENTIAL_PAIR_LIMIT: DefaultBodyLimit = DefaultBodyLimit::max(32 * 1024);

const SESSION_SECONDS: u32 = 8 * 3600;
pub(crate) const INTERNAL: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;

pub async fn init_admin(pool: &SqlitePool, username: &str, password: String) -> io::Result<()> {
    if username.trim().is_empty() || password.is_empty() || username.len() + password.len() > 2048 {
        return Err(io::Error::other("Ongeldige gebruikersnaam of wachtwoord"));
    }
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map_err(|_| io::Error::other("Wachtwoord hashen mislukt"))?
        .to_string();
    let result = sqlx::query("INSERT INTO users(username,password_hash,role) SELECT ?,?,'admin' WHERE NOT EXISTS (SELECT 1 FROM users)")
        .bind(username).bind(hash).execute(pool).await.map_err(io::Error::other)?;
    if result.rows_affected() == 0 {
        return Err(io::Error::other("Er bestaat al een account"));
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Auth {
    pub(crate) pool: SqlitePool,
    secure: bool,
    attempts: Arc<Mutex<HashMap<IpAddr, Vec<Instant>>>>,
}

impl Auth {
    pub(crate) fn record_password_attempt(&self, ip: IpAddr) -> Result<(), StatusCode> {
        let mut attempts = self.attempts.lock().map_err(|_| INTERNAL)?;
        let now = Instant::now();
        attempts.retain(|_, window| {
            window.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
            !window.is_empty()
        });
        let attempts = attempts.entry(ip.to_canonical()).or_default();
        if attempts.len() >= 10 {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        attempts.push(now);
        Ok(())
    }
}

pub fn routes(pool: SqlitePool, secure: bool) -> Router {
    let state = Auth {
        pool,
        secure,
        attempts: Default::default(),
    };
    let protected =
        |router: Router<Auth>, action: Action| {
            router.route_layer(middleware::from_fn(csrf)).route_layer(
                middleware::from_fn_with_state((state.clone(), action), authorize),
            )
        };
    Router::new()
        .route(
            "/api/v1/auth/login",
            post(login).layer(CREDENTIAL_PAIR_LIMIT),
        )
        .route("/api/v1/auth/logout", post(logout))
        .route_layer(middleware::from_fn(csrf))
        .merge(protected(
            Router::new().route("/api/v1/auth/me", get(me)),
            Action::View,
        ))
        .merge(protected(
            Router::new().route(
                "/api/v1/auth/password",
                post(users::change_password).layer(CREDENTIAL_PAIR_LIMIT),
            ),
            Action::ChangePassword,
        ))
        .merge(protected(crate::inventory::reads(), Action::View))
        .merge(protected(crate::inventory::writes(), Action::ManageServers))
        .merge(protected(
            Router::new().route("/api/v1/jobs", post(crate::jobs::create)),
            Action::QueueJob,
        ))
        .merge(protected(
            Router::new()
                .route("/api/v1/jobs/{id}", get(crate::jobs::details))
                .route("/api/v1/audit-log", get(crate::jobs::audit)),
            Action::View,
        ))
        .merge(protected(users::routes(), Action::ManageUsers))
        .layer(DefaultBodyLimit::max(16384))
        .layer(middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
        .with_state(state)
}

async fn csrf(req: Request, next: Next) -> Result<Response, StatusCode> {
    if !matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    ) && req
        .headers()
        .get("x-labpilot-csrf")
        .is_none_or(|v| v != "1")
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(req).await)
}

pub async fn cleanup(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE expires_at <= unixepoch()")
        .execute(pool)
        .await?;
    Ok(())
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct Credentials {
    username: String,
    password: String,
}
#[derive(Clone, Serialize, ToSchema, sqlx::FromRow)]
pub(crate) struct Identity {
    pub(crate) id: i64,
    username: String,
    role: Role,
}

fn cookie_response(token: &str, age: u32, secure: bool) -> Response {
    let flag = if secure { "; Secure" } else { "" };
    (
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            format!(
                "labpilot_session={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{flag}"
            ),
        )],
    )
        .into_response()
}

fn token_hash(headers: &HeaderMap) -> Option<Vec<u8>> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|s| s.trim().strip_prefix("labpilot_session="))
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .map(|s| Sha256::digest(s.as_bytes()).to_vec())
}

#[utoipa::path(post,path="/api/v1/auth/login",request_body=Credentials,
    params(("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1")),
    responses(
        (status=204,description="Ingelogd",headers(("Set-Cookie"=String,description="Sessiecookie"))),
        (status=401,description="Ongeldige gegevens"),
        (status=403,description="CSRF-controle mislukt"),
        (status=429,description="Te veel pogingen"),
        (status=400,description="Ongeldige JSON"),
        (status=413,description="Verzoek te groot"),
        (status=415,description="JSON vereist"),
        (status=422,description="Ongeldige velden"),
        (status=500,description="Interne fout")
    )
)]
pub(crate) async fn login(
    State(state): State<Auth>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(input): Json<Credentials>,
) -> Result<Response, StatusCode> {
    state.record_password_attempt(peer.ip())?;
    let row: Option<(i64, String)> =
        sqlx::query_as("SELECT id,password_hash FROM users WHERE username=? AND active")
            .bind(input.username)
            .fetch_optional(&state.pool)
            .await
            .map_err(|_| INTERNAL)?;
    let (id, verified_hash) = tokio::task::spawn_blocking(move || {
        // Gebruik ook bij een onbekende naam dezelfde Argon2id-parameters.
        const DUMMY: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let encoded = row.as_ref().map_or(DUMMY, |(_, hash)| hash.as_str());
        let hash = PasswordHash::new(encoded).map_err(|_| INTERNAL)?;
        Argon2::default()
            .verify_password(input.password.as_bytes(), &hash)
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        row.ok_or(StatusCode::UNAUTHORIZED)
    })
    .await
    .map_err(|_| INTERNAL)??;
    let mut bytes = [0u8; 32];
    OsRng.try_fill_bytes(&mut bytes).map_err(|_| INTERNAL)?;
    let token = hex::encode(bytes);
    let inserted = sqlx::query("INSERT INTO sessions(token_hash,user_id,expires_at) SELECT ?,id,unixepoch()+? FROM users WHERE id=? AND active AND password_hash=?")
        .bind(Sha256::digest(token.as_bytes()).to_vec())
        .bind(SESSION_SECONDS)
        .bind(id).bind(verified_hash)
        .execute(&state.pool)
        .await
        .map_err(|_| INTERNAL)?;
    if inserted.rows_affected() == 0 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(cookie_response(&token, SESSION_SECONDS, state.secure))
}

#[utoipa::path(get,path="/api/v1/auth/me",
    params(("labpilot_session"=String,Cookie)),
    responses(
        (status=200,description="Eigen identiteit",body=Identity),
        (status=401,description="Geen geldige sessie"),
        (status=500,description="Interne fout")
    )
)]
pub(crate) async fn me(Extension(identity): Extension<Identity>) -> Json<Identity> {
    Json(identity)
}

async fn authorize(
    State((state, action)): State<(Auth, Action)>,
    mut req: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let hash = token_hash(req.headers()).ok_or(StatusCode::UNAUTHORIZED)?;
    let identity: Identity = sqlx::query_as("SELECT users.id, username, role FROM sessions JOIN users ON user_id = users.id WHERE token_hash=? AND expires_at > unixepoch() AND active")
        .bind(hash).fetch_optional(&state.pool).await.map_err(|_| INTERNAL)?.ok_or(StatusCode::UNAUTHORIZED)?;
    if !identity.role.allows(action) {
        return Err(StatusCode::FORBIDDEN);
    }
    req.extensions_mut().insert(identity);
    Ok(next.run(req).await)
}

#[utoipa::path(post,path="/api/v1/auth/logout",
    params(("X-LabPilot-CSRF"=String,Header,description="Verplicht: 1"),("labpilot_session"=Option<String>,Cookie)),
    responses(
        (status=204,description="Sessie ingetrokken",headers(("Set-Cookie"=String,description="Verwijdert sessiecookie"))),
        (status=403,description="CSRF-controle mislukt"),
        (status=500,description="Interne fout")
    )
)]
pub(crate) async fn logout(
    State(state): State<Auth>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if let Some(hash) = token_hash(&headers) {
        sqlx::query("DELETE FROM sessions WHERE token_hash=?")
            .bind(hash)
            .execute(&state.pool)
            .await
            .map_err(|_| INTERNAL)?;
    }
    Ok(cookie_response("", 0, state.secure))
}
