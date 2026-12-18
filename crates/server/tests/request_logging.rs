use axum::{body::Body, http::Request};
use serde_json::{json, Value};
use tower::ServiceExt;

#[tokio::test]
async fn composed_routes_log_one_completion_with_only_route_and_status() {
    use std::{
        io::{Read, Seek},
        sync::Mutex,
    };

    let mut log = tempfile::tempfile().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_writer(Mutex::new(log.try_clone().unwrap()))
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let pool = labpilot_database::open("sqlite::memory:").await.unwrap();
    let app = labpilot_server::router(pool, false);
    let cases = [
        ("GET", "/health", 200),
        ("GET", "/api/v1/auth/me", 401),
        ("POST", "/api/v1/auth/login", 403),
        ("POST", "/api/v1/auth/logout", 403),
    ];
    for (method, path, status) in cases {
        let request = Request::builder()
            .method(method)
            .uri(format!("{path}?private=value"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone()
                .oneshot(request)
                .await
                .unwrap()
                .status()
                .as_u16(),
            status
        );
    }
    log.rewind().unwrap();
    let mut output = String::new();
    log.read_to_string(&mut output).unwrap();
    let message = "Verzoek afgehandeld";
    let completions: Vec<_> = output
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["fields"].clone())
        .filter(|fields| fields["message"] == message)
        .collect();
    assert_eq!(
        completions,
        cases.map(
            |(_, route, status)| json!({ "message": message, "route": route, "status": status })
        )
    );
}
