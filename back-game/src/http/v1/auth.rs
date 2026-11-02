use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    domain::account::{DisplayName, Email, Password},
    error::AppError,
    http::session::{Authenticated, JsonBody, cleared_cookie, session_cookie, session_token},
    services::accounts::{self, CurrentUser, Registration, SignedIn},
    state::AppState,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegisterRequest {
    invite: SecretString,
    email: String,
    display_name: String,
    password: SecretString,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoginRequest {
    email: String,
    password: SecretString,
}

#[derive(Debug, Serialize)]
pub(super) struct UserResponse {
    id: Uuid,
    email: String,
    display_name: String,
    role: &'static str,
}

impl From<CurrentUser> for UserResponse {
    fn from(user: CurrentUser) -> Self {
        Self {
            id: user.id,
            email: user.email,
            display_name: user.display_name,
            role: user.role.as_str(),
        }
    }
}

pub(super) async fn register(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<RegisterRequest>,
) -> Result<Response, AppError> {
    let registration = Registration {
        invite: body.invite,
        email: Email::parse(&body.email)?,
        display_name: DisplayName::parse(&body.display_name)?,
        password: Password::parse(body.password)?,
    };
    let signed_in = accounts::register(&state.db, registration).await?;
    signed_in_response(StatusCode::CREATED, signed_in)
}

pub(super) async fn login(
    State(state): State<AppState>,
    JsonBody(body): JsonBody<LoginRequest>,
) -> Result<Response, AppError> {
    let signed_in = accounts::login(&state.db, &state.throttle, &body.email, body.password).await?;
    signed_in_response(StatusCode::OK, signed_in)
}

pub(super) async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Some(token) = session_token(&headers) {
        accounts::logout(&state.db, &token).await?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, cleared_cookie()?)],
    )
        .into_response())
}

#[allow(clippy::unused_async, reason = "axum handlers must be async")]
pub(super) async fn me(Authenticated(user): Authenticated) -> Json<UserResponse> {
    Json(user.into())
}

fn signed_in_response(status: StatusCode, signed_in: SignedIn) -> Result<Response, AppError> {
    let cookie = session_cookie(&signed_in.session)?;
    Ok((
        status,
        [(header::SET_COOKIE, cookie)],
        Json(UserResponse::from(signed_in.user)),
    )
        .into_response())
}
