use std::time::Duration;

use axum::{Json, extract::State};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    db,
    error::{AppError, Problem},
    state::AppState,
};

const READINESS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Serialize, ToSchema)]
pub(super) struct HealthResponse {
    #[schema(example = "ok")]
    status: &'static str,
}

#[allow(clippy::unused_async, reason = "axum handlers must be async")]
#[utoipa::path(
    get,
    path = "/healthz",
    tag = "health",
    responses((status = OK, description = "The process is alive", body = HealthResponse))
)]
pub(super) async fn liveness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

#[utoipa::path(
    get,
    path = "/readyz",
    tag = "health",
    responses(
        (status = OK, description = "The database answers", body = HealthResponse),
        (status = SERVICE_UNAVAILABLE, description = "unavailable", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn readiness(
    State(state): State<AppState>,
) -> Result<Json<HealthResponse>, AppError> {
    match tokio::time::timeout(READINESS_TIMEOUT, db::ping(&state.db)).await {
        Ok(Ok(())) => Ok(Json(HealthResponse { status: "ready" })),
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "database ping failed");
            Err(AppError::Unavailable)
        }
        Err(_) => {
            tracing::warn!("database ping timed out");
            Err(AppError::Unavailable)
        }
    }
}
