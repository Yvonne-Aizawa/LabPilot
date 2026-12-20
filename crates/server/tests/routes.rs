use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn get(path: &str, content_type: &str) -> Vec<u8> {
    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = labpilot_server::router(
        sqlx::SqlitePool::connect_lazy("sqlite::memory:").unwrap(),
        false,
    )
    .oneshot(request)
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], content_type);
    to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap()
        .to_vec()
}

async fn json_body(path: &str) -> Value {
    serde_json::from_slice(&get(path, "application/json").await).unwrap()
}

#[tokio::test]
async fn health_and_version_return_package_information() {
    assert_eq!(json_body("/health").await, json!({"status":"ok"}));
    assert_eq!(
        json_body("/api/v1/version").await,
        json!({"version":env!("CARGO_PKG_VERSION")})
    );
}

#[tokio::test]
async fn specification_describes_both_json_responses() {
    let spec = json_body("/api/v1/openapi.json").await;
    assert!(spec["openapi"].as_str().unwrap().starts_with("3."));
    for (path, field) in [("/health", "status"), ("/api/v1/version", "version")] {
        let schema = &spec["paths"][path]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"];
        let pointer = schema["$ref"].as_str().unwrap().strip_prefix('#').unwrap();
        let definition = spec.pointer(pointer).unwrap();
        assert_eq!(definition["properties"][field]["type"], "string");
        assert_eq!(definition["required"], json!([field]));
    }
}

#[tokio::test]
async fn specification_identifies_operations_uniquely() {
    let spec = json_body("/api/v1/openapi.json").await;
    let paths = spec["paths"].as_object().unwrap();
    for (path, method, expected) in [
        ("/api/v1/jobs", "post", "createJob"),
        ("/api/v1/jobs/{id}", "get", "getJob"),
        ("/api/v1/users", "post", "create"),
        ("/api/v1/users/{id}", "get", "details"),
    ] {
        assert_eq!(paths[path][method]["operationId"], expected);
    }

    let mut ids = std::collections::HashSet::new();
    for (path, item) in paths {
        for method in [
            "get", "put", "post", "delete", "options", "head", "patch", "trace",
        ] {
            if let Some(operation) = item.get(method) {
                let id = operation["operationId"].as_str().unwrap();
                assert!(
                    ids.insert(id),
                    "duplicate operationId {id} at {method} {path}"
                );
            }
        }
    }
}

#[tokio::test]
async fn docs_use_local_specification() {
    let page = String::from_utf8(get("/docs", "text/html; charset=utf-8").await).unwrap();
    assert!(page.contains("href=\"/api/v1/openapi.json\""));
    assert!(!page.contains("https://"));
}

#[tokio::test]
async fn inventory_specification_includes_crud_and_location_conflict() {
    let spec = json_body("/api/v1/openapi.json").await;
    assert_eq!(
        spec["components"]["schemas"]["InstallationType"]["enum"],
        json!([
            "systemd",
            "docker_compose",
            "lxc",
            "vm",
            "docker_container",
            "other"
        ])
    );
    for resource in ["locations", "devices"] {
        let collection = format!("/api/v1/{resource}");
        let item = format!("{collection}/{{id}}");
        assert!(spec["paths"][&collection]["get"]["responses"]["200"].is_object());
        for (path, method) in [(&collection, "post"), (&item, "put")] {
            let reference = spec["paths"][path][method]["requestBody"]["content"]
                ["application/json"]["schema"]["$ref"]
                .as_str()
                .unwrap();
            let schema = spec.pointer(reference.strip_prefix('#').unwrap()).unwrap();
            let required = schema["required"].as_array().unwrap();
            assert_eq!(
                required.iter().any(|field| field == "revision"),
                method == "put"
            );
            if method == "put" {
                assert_eq!(schema["properties"]["revision"]["type"], "integer");
            }
        }
        for method in ["get", "put", "delete"] {
            assert!(spec["paths"][&item][method]["responses"]["404"].is_object());
        }
    }
    for (path, method, description) in [
        (
            "/api/v1/locations/{id}",
            "delete",
            "De locatie bevat nog apparaten of subnetten",
        ),
        (
            "/api/v1/devices",
            "post",
            "De gekozen locatie bestaat niet meer",
        ),
        (
            "/api/v1/devices/{id}",
            "put",
            "De gekozen locatie bestaat niet meer",
        ),
    ] {
        assert_eq!(
            spec["paths"][path][method]["responses"]["409"]["description"],
            description
        );
    }
}

#[tokio::test]
async fn subnet_contract_documents_collection_and_revisioned_writes() {
    let spec = json_body("/api/v1/openapi.json").await;
    let collection = &spec["paths"]["/api/v1/locations/{id}/subnets"];
    let item = &spec["paths"]["/api/v1/locations/{id}/subnets/{subnet_id}"];
    assert_eq!(collection["get"]["operationId"], "list_subnets");
    assert_eq!(collection["post"]["operationId"], "create_subnet");
    for method in ["put", "delete"] {
        let operation = &item[method];
        assert!(operation["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "revision" && p["in"] == "query" && p["required"] == true));
        for status in ["403", "404", "412", "428"] {
            assert!(operation["responses"][status].is_object());
        }
    }
    let schema = &spec["components"]["schemas"]["SubnetInput"];
    for field in ["name", "cidr", "vlan_id", "gateway"] {
        assert!(schema["properties"][field].is_object());
    }
}
