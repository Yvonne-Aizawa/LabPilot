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
    let path = format!("/api/v1/auth/{action}");
    let mut req = if action == "me" {
        Request::get(path)
    } else {
        Request::post(path)
    };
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
    assert_eq!(identity, json!({"id":1,"username":"admin"}));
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
