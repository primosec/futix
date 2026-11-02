#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

use std::time::Duration;

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use back_game::{http::router, state::AppState};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

fn app_with_unreachable_database() -> Router {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(500))
        .connect_lazy("postgres://nobody:nothing@127.0.0.1:1/nothing")
        .expect("valid connection string");
    router(AppState::new(pool))
}

async fn get(app: Router, uri: &str) -> (StatusCode, HeaderMap, Value) {
    let request = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .expect("valid request");
    let response = app.oneshot(request).await.expect("router is infallible");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("readable body")
        .to_bytes();
    let body = serde_json::from_slice(&bytes).expect("json body");
    (status, headers, body)
}

#[tokio::test]
async fn liveness_returns_ok_without_database() {
    let (status, _, body) = get(app_with_unreachable_database(), "/healthz").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn readiness_returns_unavailable_when_database_is_down() {
    let (status, headers, body) = get(app_with_unreachable_database(), "/readyz").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(body["code"], "unavailable");
    assert_eq!(body["status"], 503);
}

#[tokio::test]
async fn unknown_route_returns_problem_not_found() {
    let (status, headers, body) = get(app_with_unreachable_database(), "/missing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(body["code"], "not_found");
    assert_eq!(
        body["request_id"].as_str(),
        headers["x-request-id"].to_str().ok()
    );
}

#[tokio::test]
async fn responses_carry_a_request_id() {
    let (_, headers, _) = get(app_with_unreachable_database(), "/healthz").await;
    assert!(headers.contains_key("x-request-id"));
}
