use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::types::RoleName;
use crate::{
    domain::account::{DisplayName, Email, Password},
    error::{AppError, Problem},
    http::session::{
        Authenticated, ClientAddress, JsonBody, cleared_cookie, session_cookie, session_token,
    },
    services::accounts::{self, CurrentUser, Registration, SignedIn},
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RegisterRequest {
    #[schema(value_type = String)]
    invite: SecretString,
    #[schema(example = "tecnico@exemplo.com")]
    email: String,
    #[schema(min_length = 2, max_length = 30)]
    display_name: String,
    #[schema(value_type = String, format = Password, min_length = 12, max_length = 128)]
    password: SecretString,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct LoginRequest {
    email: String,
    #[schema(value_type = String, format = Password)]
    password: SecretString,
}

#[derive(Debug, Serialize, ToSchema)]
pub(super) struct UserResponse {
    id: Uuid,
    email: String,
    display_name: String,
    role: RoleName,
}

impl From<CurrentUser> for UserResponse {
    fn from(user: CurrentUser) -> Self {
        Self {
            id: user.id,
            email: user.email,
            display_name: user.display_name,
            role: user.role.into(),
        }
    }
}

#[utoipa::path(
    post,
    path = "/auth/register",
    tag = "auth",
    request_body = RegisterRequest,
    responses(
        (status = CREATED, description = "Registered and signed in", body = UserResponse,
            headers(("set-cookie" = String, description = "Session cookie"))),
        (status = CONFLICT, description = "email_taken", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_invite, invalid_email, password_too_short, password_too_long, invalid_display_name, invalid_request", body = Problem, content_type = "application/problem+json"),
        (status = TOO_MANY_REQUESTS, description = "too_many_requests: 30 sign-up or sign-in attempts from one address in 15 minutes", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn register(
    State(state): State<AppState>,
    ClientAddress(address): ClientAddress,
    JsonBody(body): JsonBody<RegisterRequest>,
) -> Result<Response, AppError> {
    let registration = Registration {
        invite: body.invite,
        email: Email::parse(&body.email)?,
        display_name: DisplayName::parse(&body.display_name)?,
        password: Password::parse(body.password)?,
    };
    let signed_in = accounts::register(&state.db, &state.throttle, address, registration).await?;
    signed_in_response(StatusCode::CREATED, signed_in)
}

#[utoipa::path(
    post,
    path = "/auth/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = OK, description = "Signed in; a session cookie sent with the request is ended", body = UserResponse,
            headers(("set-cookie" = String, description = "Session cookie"))),
        (status = UNAUTHORIZED, description = "invalid_credentials", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_request", body = Problem, content_type = "application/problem+json"),
        (status = TOO_MANY_REQUESTS, description = "too_many_requests: five attempts without success lock the email for 15 minutes; 30 sign-up or sign-in attempts from one address in 15 minutes", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn login(
    State(state): State<AppState>,
    ClientAddress(address): ClientAddress,
    headers: HeaderMap,
    JsonBody(body): JsonBody<LoginRequest>,
) -> Result<Response, AppError> {
    let signed_in = accounts::login(
        &state.db,
        &state.throttle,
        address,
        &body.email,
        body.password,
    )
    .await?;
    if let Some(previous) = session_token(&headers) {
        accounts::logout(&state.db, &previous).await?;
    }
    signed_in_response(StatusCode::OK, signed_in)
}

#[utoipa::path(
    post,
    path = "/auth/logout",
    tag = "auth",
    responses(
        (status = NO_CONTENT, description = "Signed out; the session cookie is cleared",
            headers(("set-cookie" = String, description = "Expired session cookie"))),
    )
)]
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

#[utoipa::path(
    post,
    path = "/auth/logout-all",
    operation_id = "logout_everywhere",
    tag = "auth",
    security(("session" = [])),
    responses(
        (status = NO_CONTENT, description = "Every session of the user ends, on every device; the session cookie is cleared",
            headers(("set-cookie" = String, description = "Expired session cookie"))),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn logout_everywhere(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
) -> Result<Response, AppError> {
    accounts::logout_everywhere(&state.db, &user).await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, cleared_cookie()?)],
    )
        .into_response())
}

#[allow(clippy::unused_async, reason = "axum handlers must be async")]
#[utoipa::path(
    get,
    path = "/me",
    operation_id = "get_me",
    tag = "auth",
    security(("session" = [])),
    responses(
        (status = OK, description = "The signed in user", body = UserResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
    )
)]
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
