use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};

use crate::{
    domain::account::Role,
    error::AppError,
    http::session::{Authenticated, JsonBody},
    services::accounts::{self, INVITE_VALID_DAYS},
    state::AppState,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InviteRequest {
    role: Option<String>,
}

#[derive(Serialize)]
pub(super) struct InviteResponse {
    token: String,
    role: &'static str,
    valid_days: i32,
}

pub(super) async fn create(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    JsonBody(body): JsonBody<InviteRequest>,
) -> Result<(StatusCode, Json<InviteResponse>), AppError> {
    let role = body.role.as_deref().map_or(Ok(Role::Player), Role::parse)?;
    let token = accounts::invite(&state.db, &user, role).await?;
    Ok((
        StatusCode::CREATED,
        Json(InviteResponse {
            token: token.expose().to_owned(),
            role: role.as_str(),
            valid_days: INVITE_VALID_DAYS,
        }),
    ))
}
