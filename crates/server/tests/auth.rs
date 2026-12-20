use axum::{
    body::{to_bytes, Body},
    extract::connect_info::MockConnectInfo,
    http::{header, Request, StatusCode},
    response::Response,
    Router,
};
use labpilot_server::auth::{cleanup, init_admin, routes};
use serde_json::json;
use std::net::SocketAddr;
use tower::ServiceExt;

async fn request(
    app: &Router,
    action: &str,
    csrf: bool,
    cookie: &str,
    body: serde_json::Value,
) -> Response {
    let method = if action == "me" { "GET" } else { "POST" };
    api(app, method, &format!("auth/{action}"), csrf, cookie, body).await
}

async fn api(
    app: &Router,
    method: &str,
    path: &str,
    csrf: bool,
    cookie: &str,
    body: serde_json::Value,
) -> Response {
    let mut req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/{path}"));
    if csrf {
        req = req.header("X-LabPilot-CSRF", "1");
    }
    app.clone()
        .oneshot(
            req.header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn first_admin_is_atomic_and_logins_are_limited() {
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    let (a, b) = tokio::join!(
        init_admin(&pool, "a", "secret".into()),
        init_admin(&pool, "b", "secret".into())
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let name = if a.is_ok() { "a" } else { "b" };
    let router = routes(pool, false);
    let client = |ip, port| {
        router
            .clone()
            .layer(MockConnectInfo(SocketAddr::from((ip, port))))
    };
    let app = client([127, 0, 0, 1], 1000);
    for i in 0..10 {
        let user = if i % 2 == 0 { name } else { "unknown" };
        let response = request(
            &app,
            "login",
            true,
            "",
            json!({"username":user,"password":"wrong"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(to_bytes(response.into_body(), 1024)
            .await
            .unwrap()
            .is_empty());
    }
    let credentials = json!({"username":name,"password":"secret"});
    for (peer, expected) in [
        (client([127, 0, 0, 1], 1001), StatusCode::TOO_MANY_REQUESTS),
        (client([127, 0, 0, 2], 1001), StatusCode::NO_CONTENT),
        (app, StatusCode::TOO_MANY_REQUESTS),
    ] {
        assert_eq!(
            request(&peer, "login", true, "", credentials.clone())
                .await
                .status(),
            expected
        );
    }
}

#[tokio::test]
async fn session_lifecycle_across_server_restart() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("auth.db").display());
    let pool = labpilot_database::open(&url).await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let credentials = json!({"username":"admin","password":"secret"});
    assert_eq!(
        request(&app, "login", false, "", credentials.clone())
            .await
            .status(),
        403
    );
    let login = request(&app, "login", true, "", credentials.clone()).await;
    assert_eq!(login.status(), 204);
    let header = login.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(
        header.contains("HttpOnly")
            && header.contains("SameSite=Strict")
            && !header.contains("Secure")
    );
    let first = header.split(';').next().unwrap();
    drop(app);
    pool.close().await;

    let pool = labpilot_database::open(&url).await.unwrap();
    let app =
        routes(pool.clone(), true).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    for cookie in ["", "labpilot_session=invalid"] {
        assert_eq!(
            request(&app, "me", false, cookie, json!(null))
                .await
                .status(),
            401
        );
    }
    let identity = request(&app, "me", false, first, json!(null)).await;
    assert_eq!(identity.status(), 200);
    let bytes = to_bytes(identity.into_body(), 1024).await.unwrap();
    let identity: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(identity, json!({"id":1,"username":"admin","role":"admin"}));
    let login = request(&app, "login", true, "", credentials).await;
    let header = login.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(header.contains("; Secure"));
    let second = header.split(';').next().unwrap();
    assert_ne!(first, second);
    assert_eq!(
        request(&app, "logout", false, first, json!(null))
            .await
            .status(),
        403
    );
    assert_eq!(
        request(&app, "me", false, first, json!(null))
            .await
            .status(),
        200
    );
    let logout = request(&app, "logout", true, first, json!(null)).await;
    assert_eq!(logout.status(), 204);
    assert!(logout.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    assert_eq!(
        request(&app, "me", false, first, json!(null))
            .await
            .status(),
        401
    );
    assert_eq!(
        request(&app, "me", false, second, json!(null))
            .await
            .status(),
        200
    );
    sqlx::query("UPDATE sessions SET expires_at=unixepoch()")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        request(&app, "me", false, second, json!(null))
            .await
            .status(),
        401
    );
    cleanup(&pool).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn permissions_for_all_roles() {
    use labpilot_server::users::{Action::*, Role::*};
    for (action, expected) in [
        (View, [true, true, true]),
        (ChangePassword, [true, true, true]),
        (RestartService, [true, true, false]),
        (ManageServers, [true, false, false]),
        (ManageSettings, [true, false, false]),
        (ManageUsers, [true, false, false]),
    ] {
        assert_eq!(
            [Admin, Operator, Viewer].map(|role| role.allows(action)),
            expected
        );
    }
}

async fn login_cookie(app: &Router, name: &str, password: &str) -> String {
    let response = request(
        app,
        "login",
        true,
        "",
        json!({"username":name,"password":password}),
    )
    .await;
    assert_eq!(response.status(), 204);
    response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn password_changes_share_the_login_attempt_limit() {
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let router = routes(pool, false);
    let login_peer = router
        .clone()
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let app = router.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 2], 1000))));
    let cookie = login_cookie(&login_peer, "admin", "secret").await;
    for _ in 0..10 {
        let wrong = json!({"current_password":"wrong","new_password":"new"});
        assert_eq!(
            request(&app, "password", true, &cookie, wrong)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let correct = json!({"current_password":"secret","new_password":"new"});
    assert_eq!(
        request(&app, "password", true, &cookie, correct)
            .await
            .status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    let credentials = json!({"username":"admin","password":"secret"});
    assert_eq!(
        request(&app, "login", true, "", credentials).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    login_cookie(&login_peer, "admin", "secret").await;
}

#[tokio::test]
async fn role_changes_and_session_revocation() {
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool, false).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "secret").await;
    let create = json!({"username":"user","password":"old","role":"viewer"});
    assert_eq!(
        api(&app, "POST", "users", false, "", create.clone())
            .await
            .status(),
        401
    );
    assert_eq!(
        api(&app, "POST", "users", false, &admin, create.clone())
            .await
            .status(),
        403
    );
    let response = api(&app, "POST", "users", true, &admin, create).await;
    assert_eq!(response.status(), 201);
    let public: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024).await.unwrap()).unwrap();
    assert_eq!(
        public,
        json!({"id":2,"username":"user","role":"viewer","active":true})
    );
    let user = login_cookie(&app, "user", "old").await;
    for (role, status) in [("viewer", 403), ("admin", 200), ("operator", 403)] {
        assert_eq!(
            api(&app, "PATCH", "users/2", true, &admin, json!({"role":role}))
                .await
                .status(),
            200
        );
        assert_eq!(
            api(&app, "GET", "users", false, &user, json!(null))
                .await
                .status(),
            status
        );
    }
    for (body, status) in [
        (
            json!({"current_password":"old","new_password":"new","role":"admin"}),
            422,
        ),
        (
            json!({"current_password":"incorrect","new_password":"new"}),
            401,
        ),
        (json!({"current_password":"old","new_password":"new"}), 204),
    ] {
        assert_eq!(
            request(&app, "password", true, &user, body).await.status(),
            status
        );
    }
    assert_eq!(
        request(&app, "me", false, &user, json!(null))
            .await
            .status(),
        401
    );
    let first = login_cookie(&app, "user", "new").await;
    let second = login_cookie(&app, "user", "new").await;
    assert_eq!(
        api(
            &app,
            "POST",
            "users/2/password",
            true,
            &admin,
            json!({"new_password":"reset"})
        )
        .await
        .status(),
        204
    );
    for cookie in [first, second] {
        assert_eq!(
            request(&app, "me", false, &cookie, json!(null))
                .await
                .status(),
            401
        );
    }
    let cookie = login_cookie(&app, "user", "reset").await;
    for active in [false, true] {
        assert_eq!(
            api(
                &app,
                "PATCH",
                "users/2",
                true,
                &admin,
                json!({"active":active})
            )
            .await
            .status(),
            200
        );
        assert_eq!(
            request(&app, "me", false, &cookie, json!(null))
                .await
                .status(),
            401
        );
        assert_eq!(
            request(
                &app,
                "login",
                true,
                "",
                json!({"username":"user","password":"reset"})
            )
            .await
            .status(),
            if active { 204 } else { 401 }
        );
    }
}

#[tokio::test]
async fn concurrent_admin_updates_leave_one_active_admin() {
    let dir = tempfile::tempdir().unwrap();
    let pool = labpilot_database::open(&format!(
        "sqlite://{}",
        dir.path().join("roles.db").display()
    ))
    .await
    .unwrap();
    init_admin(&pool, "first", "secret".into()).await.unwrap();
    let app = routes(pool, false).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let first = login_cookie(&app, "first", "secret").await;
    assert_eq!(
        api(
            &app,
            "POST",
            "users",
            true,
            &first,
            json!({"username":"second","password":"secret","role":"admin"})
        )
        .await
        .status(),
        201
    );
    let second = login_cookie(&app, "second", "secret").await;
    let (a, b) = tokio::join!(
        api(
            &app,
            "PATCH",
            "users/1",
            true,
            &first,
            json!({"role":"operator"})
        ),
        api(
            &app,
            "PATCH",
            "users/2",
            true,
            &second,
            json!({"active":false})
        )
    );
    let mut statuses = [a.status().as_u16(), b.status().as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
}

#[tokio::test]
async fn login_accepts_escaped_credentials_after_separate_updates() {
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "old".into()).await.unwrap();
    let app = routes(pool, false).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "old").await;
    let username = format!("a{}", "\x01".repeat(2047));
    let rename = json!({"username": username});
    assert_eq!(
        api(&app, "PATCH", "users/1", true, &admin, rename)
            .await
            .status(),
        200
    );
    let password = "\x01".repeat(2048);
    let change = json!({"current_password": "old", "new_password": password});
    assert_eq!(
        request(&app, "password", true, &admin, change)
            .await
            .status(),
        204
    );
    let admin = login_cookie(&app, &username, &password).await;
    let reset_password = "\x02".repeat(2048);
    let reset = json!({"new_password": reset_password});
    assert_eq!(
        api(&app, "POST", "users/1/password", true, &admin, reset)
            .await
            .status(),
        204
    );
    login_cookie(&app, &username, &reset_password).await;
}

#[tokio::test]
async fn create_and_change_password_accept_two_maximally_escaped_fields() {
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "old".into()).await.unwrap();
    let app = routes(pool, false).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "old").await;
    let username = "\x01".repeat(2048);
    let password = "\x02".repeat(2048);
    let create = json!({"username": username, "password": password, "role": "viewer"});
    assert_eq!(
        api(&app, "POST", "users", true, &admin, create)
            .await
            .status(),
        201
    );

    let viewer = login_cookie(&app, &username, &password).await;
    let new_password = "\x03".repeat(2048);
    let change = json!({"current_password": password, "new_password": new_password});
    assert_eq!(
        request(&app, "password", true, &viewer, change)
            .await
            .status(),
        204
    );
    login_cookie(&app, &username, &new_password).await;
}

#[tokio::test]
async fn inventory_crud_and_permissions() {
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "secret").await;
    let device = json!({"location_id":1,"name":"NAS","hostname":"nas.lab","ip":"2001:db8::1","labels":"backup","notes":"Rack 2"});
    let location = json!({"name":"Lab"});
    for (method, path, input, status) in [
        ("POST", "locations", json!({"name":" "}), 422),
        ("POST", "locations", location.clone(), 201),
        (
            "POST",
            "devices",
            json!({"location_id":1,"name":"NAS","ip":"bad"}),
            422,
        ),
        ("POST", "devices", device.clone(), 201),
        ("DELETE", "locations/1?revision=1", json!(null), 409),
        (
            "PUT",
            "locations/1",
            json!({"revision":1,"name":"Studio"}),
            200,
        ),
    ] {
        assert_eq!(
            api(&app, method, path, true, &admin, input).await.status(),
            status
        );
    }
    let kind: String = sqlx::query_scalar("SELECT device_type FROM devices WHERE id=1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kind, "other");
    sqlx::query("UPDATE devices SET device_type='physical_server' WHERE id=1")
        .execute(&pool)
        .await
        .unwrap();
    let mut edit = device.clone();
    edit["revision"] = json!(1);
    assert_eq!(
        api(&app, "PUT", "devices/1", true, &admin, edit)
            .await
            .status(),
        200
    );
    let kind: String = sqlx::query_scalar("SELECT device_type FROM devices WHERE id=1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kind, "physical_server");
    for (field, value) in [
        ("name", "\0"),
        ("name", "Lab\0West"),
        ("name", "Lab\rWest"),
        ("name", "Lab\nWest"),
        ("labels", "lab,\rwest"),
        ("labels", "lab,\nwest"),
    ] {
        for (method, path, mut input) in [
            ("POST", "locations", location.clone()),
            ("PUT", "locations/1", location.clone()),
            ("POST", "devices", device.clone()),
            ("PUT", "devices/1", device.clone()),
        ] {
            input[field] = json!(value);
            assert_eq!(
                api(&app, method, path, true, &admin, input).await.status(),
                422,
                "{method} {path} {field} {value:?}"
            );
        }
    }
    let response = api(&app, "GET", "devices/1", false, &admin, json!(null)).await;
    let stored: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 2048).await.unwrap()).unwrap();
    let mut expected = device;
    expected["revision"] = json!(2);
    expected["id"] = json!(1);
    assert_eq!(stored, expected);
    for role in ["viewer", "operator"] {
        let user = json!({"username":role,"password":"secret","role":role});
        assert_eq!(
            api(&app, "POST", "users", true, &admin, user)
                .await
                .status(),
            201
        );
        let cookie = login_cookie(&app, role, "secret").await;
        for path in [
            "locations",
            "devices",
            "locations/1",
            "devices/1",
            "devices/1/services",
            "devices/1/addresses",
            "locations/1/subnets",
        ] {
            assert_eq!(
                api(&app, "GET", path, false, &cookie, json!(null))
                    .await
                    .status(),
                200
            );
        }
        for (method, path) in [
            ("POST", "devices/1/addresses"),
            ("DELETE", "devices/1/addresses/1"),
            ("POST", "locations/1/subnets"),
            ("PUT", "locations/1/subnets/1?revision=1"),
            ("DELETE", "locations/1/subnets/1?revision=1"),
        ] {
            assert_eq!(
                api(
                    &app,
                    method,
                    path,
                    true,
                    &cookie,
                    json!({"name":"LAN","cidr":"10.0.0.0/8"})
                )
                .await
                .status(),
                403
            );
        }
        let service = json!({"name":"ProPR","installation_type":"systemd"});
        for method in ["PUT", "DELETE"] {
            assert_eq!(
                api(
                    &app,
                    method,
                    "devices/1/services/1",
                    true,
                    &cookie,
                    service.clone()
                )
                .await
                .status(),
                403
            );
        }
        assert_eq!(
            api(&app, "POST", "devices/1/services", true, &cookie, service)
                .await
                .status(),
            403
        );
        assert_eq!(
            api(&app, "DELETE", "devices/1", true, &cookie, json!(null))
                .await
                .status(),
            403
        );
    }
    assert_eq!(
        api(&app, "DELETE", "devices/1", false, &admin, json!(null))
            .await
            .status(),
        403
    );
    for path in ["devices/1", "locations/1"] {
        assert_eq!(
            api(
                &app,
                "DELETE",
                &format!("{path}?revision=2"),
                true,
                &admin,
                json!(null)
            )
            .await
            .status(),
            204
        );
        assert_eq!(
            api(&app, "GET", path, false, &admin, json!(null))
                .await
                .status(),
            404
        );
    }
}

#[tokio::test]
async fn inventory_rejects_stale_edits_and_deletes() {
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "secret").await;
    for (collection, create) in [
        ("locations", json!({"name":"Lab"})),
        (
            "devices",
            json!({"name":"NAS","location_id":1,"hostname":"nas.lab"}),
        ),
    ] {
        let path = format!("{collection}/1");
        let created = api(&app, "POST", collection, true, &admin, create.clone()).await;
        assert_eq!(created.status(), 201);
        let mut edit = create;
        assert_eq!(
            api(&app, "PUT", &path, true, &admin, edit.clone())
                .await
                .status(),
            428
        );
        edit["revision"] = json!(1);
        let mut winner = edit.clone();
        if collection == "devices" {
            let destination = api(
                &app,
                "POST",
                "locations",
                true,
                &admin,
                json!({"name":"Office"}),
            )
            .await;
            assert_eq!(destination.status(), 201);
            winner["location_id"] = json!(2);
            winner["hostname"] = json!("new.lab");
        } else {
            winner["name"] = json!("Studio");
        }
        assert_eq!(
            api(&app, "PUT", &path, true, &admin, winner.clone())
                .await
                .status(),
            200
        );
        edit["notes"] = json!("Rack 2");
        assert_eq!(
            api(&app, "PUT", &path, true, &admin, edit).await.status(),
            412
        );
        for (suffix, status) in [("", 428), ("?revision=1", 412)] {
            assert_eq!(
                api(
                    &app,
                    "DELETE",
                    &format!("{path}{suffix}"),
                    true,
                    &admin,
                    json!(null)
                )
                .await
                .status(),
                status
            );
        }
        let stored = api(&app, "GET", &path, false, &admin, json!(null)).await;
        let row: serde_json::Value =
            serde_json::from_slice(&to_bytes(stored.into_body(), 2048).await.unwrap()).unwrap();
        assert_eq!(row["name"], winner["name"]);
        assert_eq!(row["location_id"], winner["location_id"]);
        assert_eq!(row["notes"], "");
        if collection == "devices" {
            assert_eq!(row["hostname"], winner["hostname"]);
        }
    }
}

#[tokio::test]
async fn queue_authorization_execution_and_restart() {
    use labpilot_providers::{Scenario, SimulatedProvider};
    use labpilot_server::jobs::{recover, run_one};
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("jobs.db").display());
    let pool = labpilot_database::open(&url).await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    sqlx::query("INSERT INTO users(username,password_hash,role) SELECT 'worker', password_hash, 'operator' FROM users")
        .execute(&pool).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let cookie = login_cookie(&app, "worker", "secret").await;
    let action = json!({"action":"check_health"});
    for (session, csrf, expected) in [("", true, 401), (&cookie, false, 403)] {
        assert_eq!(
            api(&app, "POST", "jobs", csrf, session, action.clone())
                .await
                .status(),
            expected
        );
    }
    for id in 1..=4 {
        let response = api(&app, "POST", "jobs", true, &cookie, action.clone()).await;
        assert_eq!(response.status(), 202);
        let job: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(job["id"], id);
        assert_eq!(job["status"], "queued");
        if id == 1 {
            let provider = SimulatedProvider::new(Scenario::Success);
            let (a, b) = tokio::join!(run_one(&pool, &provider), run_one(&pool, &provider));
            assert_ne!(a.unwrap(), b.unwrap());
        }
    }
    assert!(
        run_one(&pool, &SimulatedProvider::new(Scenario::ActionFailed))
            .await
            .unwrap()
    );
    sqlx::query("UPDATE jobs SET status='running',started_at=unixepoch() WHERE id=3")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET role='viewer' WHERE id=2")
        .execute(&pool)
        .await
        .unwrap();
    drop(app);
    pool.close().await;
    let pool = labpilot_database::open(&url).await.unwrap();
    recover(&pool).await.unwrap();
    recover(&pool).await.unwrap();
    let app = routes(pool.clone(), false);
    assert_eq!(
        api(&app, "POST", "jobs", true, &cookie, action)
            .await
            .status(),
        403
    );
    for (id, status, error) in [
        (1, "succeeded", None),
        (2, "failed", Some("action_failed")),
        (3, "failed", Some("interrupted")),
        (4, "queued", None),
    ] {
        let path = format!("jobs/{id}");
        assert_eq!(
            api(&app, "GET", &path, false, "", json!(null))
                .await
                .status(),
            401
        );
        let response = api(&app, "GET", &path, false, &cookie, json!(null)).await;
        assert_eq!(response.status(), 200);
        let job: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(job["status"], status);
        assert_eq!(job["error"], json!(error));
        assert_eq!(job["finished_at"].is_number(), status != "queued");
    }
    assert_eq!(
        api(&app, "GET", "audit-log", false, "", json!(null))
            .await
            .status(),
        401
    );
    let response = api(&app, "GET", "audit-log", false, &cookie, json!(null)).await;
    assert_eq!(response.status(), 200);
    let audit: Vec<serde_json::Value> =
        serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(audit.len(), 7);
    for entry in &audit {
        assert_eq!(entry["requester_id"], 2);
        assert_eq!(entry["action"], "check_health");
    }
    for (id, result) in [(1, "healthy"), (2, "action_failed"), (3, "interrupted")] {
        assert!(audit
            .iter()
            .any(|entry| entry["job_id"] == id && entry["result"] == result));
    }
    let provider = SimulatedProvider::new(Scenario::Success);
    assert!(run_one(&pool, &provider).await.unwrap());
    assert!(!run_one(&pool, &provider).await.unwrap());
}

#[tokio::test]
async fn terminal_write_retries_without_repeating_provider_action() {
    use labpilot_core::{ActionResult, HostStatus, ManagementAction, Provider, ProviderError};
    use sqlx::sqlite::SqliteConnectOptions;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::sync::Notify;
    use tokio::time::timeout;

    struct PausedProvider {
        calls: AtomicUsize,
        started: Notify,
        resume: Notify,
        outcome: Result<ActionResult, ProviderError>,
    }

    impl Provider for PausedProvider {
        async fn status(&self) -> Result<HostStatus, ProviderError> {
            unreachable!()
        }

        async fn execute(&self, _: ManagementAction) -> Result<ActionResult, ProviderError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.started.notify_one();
            self.resume.notified().await;
            self.outcome
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("jobs.db").display());
    let pool = labpilot_database::open(&url).await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let worker_pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            url.parse::<SqliteConnectOptions>()
                .unwrap()
                .busy_timeout(Duration::ZERO),
        )
        .await
        .unwrap();

    // Inject a single extended SQLite I/O error from inside the terminal audit insert.
    static SYNC_ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "C" fn fail_first_sync(
        ctx: *mut libsqlite3_sys::sqlite3_context,
        _: std::ffi::c_int,
        _: *mut *mut libsqlite3_sys::sqlite3_value,
    ) {
        if SYNC_ATTEMPTS.fetch_add(1, Ordering::SeqCst) == 0 {
            // SQLite supplies a valid context for the duration of this callback.
            unsafe {
                libsqlite3_sys::sqlite3_result_error_code(ctx, libsqlite3_sys::SQLITE_IOERR_FSYNC)
            };
        }
    }

    enum Failure {
        Io,
        Full,
        Locked,
        LockedThroughShutdown,
    }
    use Failure::*;
    for (failure, outcome, status, audit) in [
        (
            LockedThroughShutdown,
            Ok(ActionResult::Healthy),
            "failed",
            "interrupted",
        ),
        (Locked, Ok(ActionResult::Healthy), "succeeded", "healthy"),
        (
            Locked,
            Err(ProviderError::ActionFailed),
            "failed",
            "action_failed",
        ),
        (
            Locked,
            Err(ProviderError::Unreachable),
            "failed",
            "unreachable",
        ),
        (Io, Ok(ActionResult::Healthy), "succeeded", "healthy"),
        (Full, Ok(ActionResult::Healthy), "succeeded", "healthy"),
    ] {
        let id = sqlx::query("INSERT INTO jobs(requester_id, action) VALUES (1,'check_health')")
            .execute(&pool)
            .await
            .unwrap()
            .last_insert_rowid();
        let provider = std::sync::Arc::new(PausedProvider {
            calls: AtomicUsize::new(0),
            started: Notify::new(),
            resume: Notify::new(),
            outcome,
        });
        let mut work = tokio::spawn({
            let provider = provider.clone();
            let pool = worker_pool.clone();
            async move {
                assert!(labpilot_server::jobs::run_one(&pool, provider.as_ref())
                    .await
                    .unwrap());
            }
        });
        tokio::select! {
            result = &mut work => panic!("worker ended before provider execution: {result:?}"),
            () = provider.started.notified() => {}
        }
        let lock = if matches!(failure, Io) {
            let mut conn = worker_pool.acquire().await.unwrap();
            {
                let mut handle = conn.lock_handle().await.unwrap();
                // The handle lock excludes the SQLx worker during registration.
                let rc = unsafe {
                    libsqlite3_sys::sqlite3_create_function_v2(
                        handle.as_raw_handle().as_ptr(),
                        c"fail_first_sync".as_ptr(),
                        0,
                        libsqlite3_sys::SQLITE_UTF8,
                        std::ptr::null_mut(),
                        Some(fail_first_sync),
                        None,
                        None,
                        None,
                    )
                };
                assert_eq!(rc, libsqlite3_sys::SQLITE_OK);
            }
            sqlx::query("CREATE TEMP TRIGGER fail_sync AFTER INSERT ON job_audit BEGIN SELECT fail_first_sync(); END")
                .execute(&mut *conn).await.unwrap();
            None
        } else if matches!(failure, Full) {
            // Force an audit insert to need more pages than the writer can allocate.
            sqlx::query("CREATE TABLE padding(data BLOB)")
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query(
                "CREATE TRIGGER grow_audit AFTER INSERT ON job_audit BEGIN
                         INSERT INTO padding VALUES (zeroblob(1048576)); END",
            )
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query("PRAGMA max_page_count=1")
                .execute(&worker_pool)
                .await
                .unwrap();
            None
        } else {
            let mut lock = pool.begin().await.unwrap();
            sqlx::query("UPDATE jobs SET action=action WHERE id=?")
                .bind(id)
                .execute(&mut *lock)
                .await
                .unwrap();
            Some(lock)
        };
        provider.resume.notify_one();
        if !matches!(failure, Io) {
            assert!(timeout(Duration::from_millis(150), &mut work)
                .await
                .is_err());
        }
        if matches!(failure, LockedThroughShutdown) {
            let worker = work.abort_handle();
            timeout(
                Duration::from_secs(2),
                labpilot_server::jobs::finish_worker(work, Duration::from_millis(50)),
            )
            .await
            .unwrap();
            assert!(worker.is_finished());
            lock.unwrap().rollback().await.unwrap();
            labpilot_server::jobs::recover(&pool).await.unwrap();
            provider.resume.notify_one();
            assert!(!labpilot_server::jobs::run_one(&pool, provider.as_ref())
                .await
                .unwrap());
        } else {
            if let Some(lock) = lock {
                lock.rollback().await.unwrap();
            } else if matches!(failure, Full) {
                sqlx::query("PRAGMA max_page_count=1073741823")
                    .execute(&worker_pool)
                    .await
                    .unwrap();
            }
            labpilot_server::jobs::finish_worker(work, Duration::from_secs(5)).await;
        }
        if matches!(failure, Io) {
            assert_eq!(SYNC_ATTEMPTS.load(Ordering::SeqCst), 2);
            sqlx::query("DROP TRIGGER temp.fail_sync")
                .execute(&worker_pool)
                .await
                .unwrap();
        }
        assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
        let saved: String = sqlx::query_scalar("SELECT status FROM jobs WHERE id=?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(saved, status);
        let entries: Vec<String> =
            sqlx::query_scalar("SELECT result FROM job_audit WHERE job_id=? ORDER BY id")
                .bind(id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(entries, ["queued", audit]);
    }
}

#[tokio::test]
async fn failed_job_commits_prevent_acceptance_and_execution() {
    use labpilot_core::{ActionResult, HostStatus, ManagementAction, Provider, ProviderError};
    use labpilot_server::jobs::run_one;
    use sqlx::Executor;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingProvider(AtomicUsize);

    impl Provider for CountingProvider {
        async fn status(&self) -> Result<HostStatus, ProviderError> {
            unreachable!()
        }

        async fn execute(&self, _: ManagementAction) -> Result<ActionResult, ProviderError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(ActionResult::Healthy)
        }
    }

    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let cookie = login_cookie(&app, "admin", "secret").await;
    let action = json!({"action":"check_health"});

    // The trigger succeeds during the write. SQLite checks the missing user at commit.
    pool.execute("CREATE TABLE commit_fault(user_id INTEGER REFERENCES users(id) DEFERRABLE INITIALLY DEFERRED)").await.unwrap();
    pool.execute("CREATE TRIGGER reject_enqueue AFTER INSERT ON jobs BEGIN INSERT INTO commit_fault VALUES (-1); END").await.unwrap();
    assert_eq!(
        api(&app, "POST", "jobs", true, &cookie, action.clone())
            .await
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let counts: (i64, i64) =
        sqlx::query_as("SELECT (SELECT COUNT(*) FROM jobs), (SELECT COUNT(*) FROM job_audit)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(counts, (0, 0));

    pool.execute("DROP TRIGGER reject_enqueue").await.unwrap();
    assert_eq!(
        api(&app, "POST", "jobs", true, &cookie, action)
            .await
            .status(),
        StatusCode::ACCEPTED
    );
    pool.execute("CREATE TRIGGER reject_claim AFTER UPDATE OF status ON jobs WHEN NEW.status='running' BEGIN INSERT INTO commit_fault VALUES (-1); END").await.unwrap();
    let provider = CountingProvider(AtomicUsize::new(0));
    let err = run_one(&pool, &provider).await.unwrap_err();
    assert!(err.as_database_error().unwrap().is_foreign_key_violation());
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
    let saved: (String, Option<i64>) = sqlx::query_as("SELECT status, started_at FROM jobs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(saved, ("queued".into(), None));

    pool.execute("DROP TRIGGER reject_claim").await.unwrap();
    assert!(run_one(&pool, &provider).await.unwrap());
    assert!(!run_one(&pool, &provider).await.unwrap());
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn user_and_inventory_responses_follow_sqlite_commits() {
    use sqlx::Executor;

    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "secret").await;
    pool.execute(
        "CREATE TABLE commit_fault(id INTEGER REFERENCES users(id) DEFERRABLE INITIALLY DEFERRED)",
    )
    .await
    .unwrap();

    let device = json!({"name":"NAS","location_id":1,"hostname":"nas.lab"});
    let mut device_edit = device.clone();
    device_edit["revision"] = json!(1);
    device_edit["name"] = json!("New NAS");
    for (event, method, path, input, failure, success) in [
        (
            "INSERT ON users",
            "POST",
            "users",
            json!({"username":"user","password":"old","role":"viewer"}),
            500,
            201,
        ),
        (
            "INSERT ON locations",
            "POST",
            "locations",
            json!({"name":"Lab"}),
            409,
            201,
        ),
        ("INSERT ON devices", "POST", "devices", device, 409, 201),
        (
            "INSERT ON services",
            "POST",
            "devices/1/services",
            json!({"name":"Original","installation_type":"systemd"}),
            409,
            201,
        ),
        (
            "UPDATE ON services",
            "PUT",
            "devices/1/services/1?revision=1",
            json!({"name":"Edited","installation_type":"other"}),
            409,
            200,
        ),
        (
            "DELETE ON services",
            "DELETE",
            "devices/1/services/1?revision=2",
            json!(null),
            409,
            204,
        ),
        (
            "UPDATE ON devices",
            "PUT",
            "devices/1",
            device_edit,
            409,
            200,
        ),
        (
            "UPDATE ON locations",
            "PUT",
            "locations/1",
            json!({"revision":1,"name":"Studio"}),
            409,
            200,
        ),
        (
            "DELETE ON devices",
            "DELETE",
            "devices/1?revision=2",
            json!(null),
            409,
            204,
        ),
        (
            "DELETE ON locations",
            "DELETE",
            "locations/1?revision=2",
            json!(null),
            409,
            204,
        ),
    ] {
        let collection = if path.contains("/services") {
            "devices/1/services"
        } else {
            path.split('/').next().unwrap()
        };
        let snapshot = || async {
            let response = api(&app, "GET", collection, false, &admin, json!(null)).await;
            assert_eq!(response.status(), 200);
            to_bytes(response.into_body(), usize::MAX).await.unwrap()
        };
        let before = snapshot().await;
        let trigger = format!("CREATE TRIGGER reject_write AFTER {event} BEGIN INSERT INTO commit_fault VALUES(-1); END");
        pool.execute(trigger.as_str()).await.unwrap();
        assert_eq!(
            api(&app, method, path, true, &admin, input.clone())
                .await
                .status(),
            failure,
            "{event}"
        );
        let faults: i64 = sqlx::query_scalar("SELECT count(*) FROM commit_fault")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(faults, 0, "{event}");
        assert_eq!(snapshot().await, before, "{event}");
        pool.execute("DROP TRIGGER reject_write").await.unwrap();
        assert_eq!(
            api(&app, method, path, true, &admin, input).await.status(),
            success,
            "{event}"
        );
    }

    let user = login_cookie(&app, "user", "old").await;
    pool.execute("CREATE TRIGGER reject_user_update AFTER UPDATE ON users BEGIN INSERT INTO commit_fault VALUES(-1); END").await.unwrap();
    for (method, path, cookie, input) in [
        ("PATCH", "users/2", &admin, json!({"active":false})),
        (
            "POST",
            "users/2/password",
            &admin,
            json!({"new_password":"replacement"}),
        ),
        (
            "POST",
            "auth/password",
            &user,
            json!({"current_password":"old","new_password":"replacement"}),
        ),
    ] {
        assert_eq!(
            api(&app, method, path, true, cookie, input).await.status(),
            500,
            "{path}"
        );
        assert_eq!(
            api(&app, "GET", "auth/me", false, &user, json!(null))
                .await
                .status(),
            200,
            "{path}"
        );
    }
    login_cookie(&app, "user", "old").await;
    pool.execute("DROP TRIGGER reject_user_update")
        .await
        .unwrap();
    assert_eq!(
        api(
            &app,
            "PATCH",
            "users/2",
            true,
            &admin,
            json!({"active":false})
        )
        .await
        .status(),
        200
    );
    assert_eq!(
        api(&app, "GET", "auth/me", false, &user, json!(null))
            .await
            .status(),
        401
    );
}

#[tokio::test]
async fn service_registration_is_persistent_and_scoped_to_the_device() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("services.db").display());
    let pool = labpilot_database::open(&url).await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "secret").await;
    let first = "devices/1/services";
    let second = "devices/2/services";
    let missing = "devices/99/services";
    let service =
        json!({"name":" ProPR ","installation_type":"docker_compose","description":"Build server"});
    for (method, path, csrf, cookie, input, status) in [
        (
            "POST",
            "locations",
            true,
            admin.as_str(),
            json!({"name":"Lab"}),
            201,
        ),
        (
            "POST",
            "devices",
            true,
            &admin,
            json!({"name":"One","location_id":1,"hostname":"one"}),
            201,
        ),
        (
            "POST",
            "devices",
            true,
            &admin,
            json!({"name":"Two","location_id":1,"hostname":"two"}),
            201,
        ),
        ("GET", first, false, "", json!(null), 401),
        ("POST", first, true, "", service.clone(), 401),
        ("POST", first, false, &admin, service.clone(), 403),
        (
            "POST",
            first,
            true,
            &admin,
            json!({"name":" ","installation_type":"systemd"}),
            422,
        ),
        (
            "POST",
            first,
            true,
            &admin,
            json!({"name":"ProPR","installation_type":"unknown"}),
            422,
        ),
        ("POST", missing, true, &admin, service.clone(), 409),
        ("GET", missing, false, &admin, json!(null), 404),
        ("POST", first, true, &admin, service, 201),
        (
            "POST",
            first,
            true,
            &admin,
            json!({"name":"agent","installation_type":"systemd"}),
            201,
        ),
        (
            "POST",
            second,
            true,
            &admin,
            json!({"name":"app","installation_type":"docker_compose","description":"Inventory app"}),
            201,
        ),
    ] {
        assert_eq!(
            api(&app, method, path, csrf, cookie, input).await.status(),
            status,
            "{method} {path}"
        );
    }
    let response = api(&app, "GET", first, false, &admin, json!(null)).await;
    assert_eq!(response.status(), 200);
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&to_bytes(response.into_body(), 2048).await.unwrap()).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["agent", "ProPR"]
    );
    let record = "devices/1/services/1?revision=1";
    let update = json!({"name":" Corrected ","installation_type":"other","description":null});
    for method in ["PUT", "DELETE"] {
        for (path, csrf, cookie, status) in [
            (record, true, "", 401),
            (record, false, admin.as_str(), 403),
            ("devices/2/services/1?revision=1", true, &admin, 404),
            ("devices/1/services/99?revision=1", true, &admin, 404),
        ] {
            assert_eq!(
                api(&app, method, path, csrf, cookie, update.clone())
                    .await
                    .status(),
                status
            );
        }
    }
    for invalid in [
        json!({"name":" ","installation_type":"other"}),
        json!({"name":"Moved","installation_type":"other","device_id":2}),
    ] {
        assert_eq!(
            api(&app, "PUT", record, true, &admin, invalid)
                .await
                .status(),
            422
        );
    }
    assert_eq!(
        api(&app, "PUT", record, true, &admin, update)
            .await
            .status(),
        200
    );
    for method in ["PUT", "DELETE"] {
        let stale_edit = json!({"name":"Stale","installation_type":"systemd"});
        assert_eq!(
            api(&app, method, record, true, &admin, stale_edit.clone())
                .await
                .status(),
            412
        );
        assert_eq!(
            api(
                &app,
                method,
                "devices/1/services/1",
                true,
                &admin,
                stale_edit
            )
            .await
            .status(),
            428
        );
    }
    assert_eq!(
        api(
            &app,
            "DELETE",
            "devices/1/services/2?revision=1",
            true,
            &admin,
            json!(null)
        )
        .await
        .status(),
        204
    );
    drop(app);
    pool.close().await;

    let pool = labpilot_database::open(&url).await.unwrap();
    let app = routes(pool.clone(), false);
    for (path, expected) in [
        (
            first,
            json!([
                {"revision":2,"id":1,"device_id":1,"name":"Corrected","installation_type":"other","description":null}
            ]),
        ),
        (
            second,
            json!([{"revision":1,"id":3,"device_id":2,"name":"app","installation_type":"docker_compose","description":"Inventory app"}]),
        ),
    ] {
        let response = api(&app, "GET", path, false, &admin, json!(null)).await;
        assert_eq!(response.status(), 200);
        let rows: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 2048).await.unwrap()).unwrap();
        assert_eq!(rows, expected);
    }
    let new_types = ["docker_container", "lxc", "vm"];
    for kind in new_types {
        let input = json!({"name":kind, "installation_type":kind});
        assert_eq!(
            api(&app, "POST", first, true, &admin, input).await.status(),
            201
        );
    }
    let response = api(&app, "GET", first, false, &admin, json!(null)).await;
    assert_eq!(response.status(), 200);
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&to_bytes(response.into_body(), 2048).await.unwrap()).unwrap();
    for kind in new_types {
        assert!(rows
            .iter()
            .any(|row| row["name"] == kind && row["installation_type"] == kind));
    }
    assert_eq!(
        api(
            &app,
            "DELETE",
            "devices/1?revision=1",
            true,
            &admin,
            json!(null)
        )
        .await
        .status(),
        204
    );
    let remaining: Vec<i64> = sqlx::query_scalar("SELECT device_id FROM services")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, vec![2]);
}

#[tokio::test]
async fn subnet_registration_checks_scope_revision_and_network_fields() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("subnets.db").display());
    let pool = labpilot_database::open(&url).await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    let app = routes(pool.clone(), false)
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "secret").await;
    for name in ["West", "East"] {
        assert_eq!(
            api(
                &app,
                "POST",
                "locations",
                true,
                &admin,
                json!({"name":name})
            )
            .await
            .status(),
            201
        );
    }
    let collection = "locations/1/subnets";
    let record = "locations/1/subnets/1?revision=1";
    let lan =
        json!({"name":" LAN ","cidr":"192.168.1.0/24","gateway":"192.168.1.1","vlan_id":4094});
    for (field, value) in [
        ("cidr", json!("192.168.1.2/24")),
        ("cidr", json!("::/129")),
        ("cidr", json!("invalid")),
        ("cidr", json!("192.168.1.0/33")),
        ("name", json!(" ")),
        ("vlan_id", json!(4095)),
        ("vlan_id", json!(0)),
        ("gateway", json!("::1")),
        ("gateway", json!("192.168.2.1")),
        ("gateway", json!("invalid")),
    ] {
        let mut input = lan.clone();
        input[field] = value;
        assert_eq!(
            api(&app, "POST", collection, true, &admin, input)
                .await
                .status(),
            422
        );
    }
    for (method, path, csrf, cookie, expected) in [
        ("GET", collection, false, "", 401),
        ("POST", collection, false, admin.as_str(), 403),
        ("POST", "locations/99/subnets", true, &admin, 409),
        ("GET", "locations/99/subnets", false, &admin, 404),
        ("POST", collection, true, &admin, 201),
        ("DELETE", "locations/1?revision=1", true, &admin, 409),
        ("PUT", "locations/2/subnets/1?revision=1", true, &admin, 404),
        (
            "DELETE",
            "locations/2/subnets/1?revision=1",
            true,
            &admin,
            404,
        ),
        ("PUT", "locations/1/subnets/1", true, &admin, 428),
    ] {
        assert_eq!(
            api(&app, method, path, csrf, cookie, lan.clone())
                .await
                .status(),
            expected,
            "{method} {path}"
        );
    }
    let ipv6 = json!({"name":" LAN ","cidr":"2001:db8::/64","gateway":"2001:db8::1"});
    assert_eq!(
        api(&app, "PUT", record, true, &admin, ipv6.clone())
            .await
            .status(),
        200
    );
    for method in ["PUT", "DELETE"] {
        assert_eq!(
            api(&app, method, record, true, &admin, ipv6.clone())
                .await
                .status(),
            412
        );
    }
    drop(app);
    pool.close().await;
    let app = routes(labpilot_database::open(&url).await.unwrap(), false);
    for (path, expected) in [
        (
            collection,
            json!([{"id":1,"location_id":1,"name":"LAN","revision":2,"cidr":"2001:db8::/64","gateway":"2001:db8::1","vlan_id":null}]),
        ),
        ("locations/2/subnets", json!([])),
    ] {
        let response = api(&app, "GET", path, false, &admin, json!(null)).await;
        assert_eq!(response.status(), 200);
        let rows: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 2048).await.unwrap()).unwrap();
        assert_eq!(rows, expected);
    }
    for path in ["locations/1/subnets/1?revision=2", "locations/1?revision=1"] {
        assert_eq!(
            api(&app, "DELETE", path, true, &admin, json!(null))
                .await
                .status(),
            204
        );
    }
}

#[tokio::test]
async fn addresses_are_scoped_atomic_and_individually_detachable() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("addresses.db").display());
    let pool = labpilot_database::open(&url).await.unwrap();
    init_admin(&pool, "admin", "secret".into()).await.unwrap();
    sqlx::raw_sql("INSERT INTO locations(name) VALUES ('Lab'),('Remote');
        INSERT INTO devices(location_id,name,ip) VALUES (1,'server','192.0.2.1'),(1,'router','192.0.2.2');
        INSERT INTO subnets(location_id,name,cidr) VALUES (1,'LAN','2001:db8::/64'),(1,'Guest','2001:db8::/64'),(2,'Remote','::/0');")
        .execute(&pool).await.unwrap();
    let app = routes(pool, false).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1000))));
    let admin = login_cookie(&app, "admin", "secret").await;
    let call = |method, path, body| api(&app, method, path, true, &admin, body);
    let path = "devices/1/addresses";
    let input = |interface, subnet, address| json!({"interface":interface,"subnet_id":subnet,"address":address});
    let first = input("eth0", 1, "2001:db8::1");
    assert_eq!(
        api(&app, "POST", path, false, &admin, first.clone())
            .await
            .status(),
        403
    );
    for invalid in [
        input("", 1, "2001:db8::1"),
        input("eth0", 1, "broken"),
        input("eth0", 1, "::1"),
        input("eth0", 1, "10.0.0.1"),
        input("eth0", 3, "::1"),
    ] {
        assert_eq!(call("POST", path, invalid).await.status(), 422);
    }
    let (a, b) = tokio::join!(call("POST", path, first.clone()), call("POST", path, first));
    let mut statuses = [a.status().as_u16(), b.status().as_u16()];
    statuses.sort();
    assert_eq!(statuses, [201, 409]);
    assert_eq!(
        call(
            "POST",
            "devices/2/addresses",
            input("eth0", 1, "2001:0db8::1")
        )
        .await
        .status(),
        409
    );
    assert_eq!(
        call("POST", path, input("eth1", 2, "2001:db8::1"))
            .await
            .status(),
        201
    );
    let subnet = "locations/1/subnets/1?revision=1";
    assert_eq!(
        call("PUT", subnet, json!({"name":"LAN","cidr":"::/128"}))
            .await
            .status(),
        409
    );
    assert_eq!(call("DELETE", subnet, json!(null)).await.status(), 409);
    assert_eq!(
        call("DELETE", "devices/2/addresses/1", json!(null))
            .await
            .status(),
        404
    );
    assert_eq!(
        call("DELETE", "devices/1/addresses/1", json!(null))
            .await
            .status(),
        204
    );
    assert_eq!(call("DELETE", subnet, json!(null)).await.status(), 204);
    let response = call("GET", path, json!(null)).await;
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["interface"], "eth1");
}
