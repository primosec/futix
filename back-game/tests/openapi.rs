#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

use back_game::http::{api_spec, session::SESSION_COOKIE};
use serde_json::Value;

const PUBLIC_OPERATIONS: [&str; 5] = [
    "get /healthz",
    "get /readyz",
    "post /v1/auth/register",
    "post /v1/auth/login",
    "post /v1/auth/logout",
];

fn spec() -> Value {
    serde_json::to_value(api_spec()).expect("the spec is JSON")
}

fn operations(spec: &Value) -> Vec<(String, Value)> {
    spec["paths"]
        .as_object()
        .expect("paths")
        .iter()
        .flat_map(|(path, item)| {
            item.as_object()
                .expect("path item")
                .iter()
                .map(move |(method, operation)| (format!("{method} {path}"), operation.clone()))
        })
        .collect()
}

#[test]
fn the_committed_spec_matches_the_code() {
    let generated = format!(
        "{}\n",
        api_spec().to_pretty_json().expect("serialize the spec")
    );
    let committed = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi.json"))
        .expect("openapi.json exists (cargo run --bin openapi)");
    assert!(
        committed.replace("\r\n", "\n") == generated,
        "openapi.json is out of date: run `cargo run --bin openapi`"
    );
}

#[test]
fn every_private_operation_asks_for_the_session_cookie_and_documents_401() {
    let spec = spec();
    let scheme = &spec["components"]["securitySchemes"]["session"];
    assert_eq!(scheme["type"], "apiKey");
    assert_eq!(scheme["in"], "cookie");
    assert_eq!(scheme["name"], SESSION_COOKIE);

    let all = operations(&spec);
    assert_eq!(all.len(), 23);
    for (name, operation) in &all {
        if PUBLIC_OPERATIONS.contains(&name.as_str()) {
            assert_eq!(operation["security"], Value::Null, "{name}");
            continue;
        }
        assert_eq!(
            operation["security"],
            serde_json::json!([{"session": []}]),
            "{name}"
        );
        assert!(operation["responses"]["401"].is_object(), "{name}");
    }
}

#[test]
fn operation_ids_are_unique() {
    let spec = spec();
    let all = operations(&spec);
    let mut ids: Vec<&str> = all
        .iter()
        .filter_map(|(_, operation)| operation["operationId"].as_str())
        .collect();
    assert_eq!(ids.len(), all.len());
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all.len());
}

#[test]
fn errors_are_documented_as_problem_json() {
    let spec = spec();
    for (name, operation) in operations(&spec) {
        let responses = operation["responses"].as_object().expect("responses");
        for (status, response) in responses {
            if status.starts_with('4') || status.starts_with('5') {
                assert_eq!(
                    response["content"]["application/problem+json"]["schema"]["$ref"],
                    "#/components/schemas/Problem",
                    "{name} {status}"
                );
            }
        }
    }
    let problem = &spec["components"]["schemas"]["Problem"]["properties"];
    for field in ["type", "title", "status", "code", "request_id"] {
        assert!(problem[field].is_object(), "{field}");
    }
}
