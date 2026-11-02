use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::types::RoleName;
use crate::{
    domain::account::Role,
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::accounts::{self, INVITE_VALID_DAYS},
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct InviteRequest {
    #[schema(value_type = Option<RoleName>)]
    role: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct InviteResponse {
    token: String,
    role: RoleName,
    valid_days: i32,
}

#[utoipa::path(
    post,
    path = "/invites",
    operation_id = "create_invite",
    tag = "invites",
    security(("session" = [])),
    request_body = InviteRequest,
    responses(
        (status = CREATED, description = "The invite code, shown only once", body = InviteResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only administrators invite", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_role, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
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
            role: role.into(),
            valid_days: INVITE_VALID_DAYS,
        }),
    ))
}
