use std::time::Duration;

use axum::{Json, extract::State};
use serde::Serialize;

use crate::{db, error::AppError, state::AppState};

const READINESS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Serialize)]
pub(super) struct HealthResponse {
    status: &'static str,
}

#[allow(clippy::unused_async, reason = "axum handlers must be async")]
pub(super) async fn liveness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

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
