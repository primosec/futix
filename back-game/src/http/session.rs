use std::{
    convert::Infallible,
    future::{self, Future},
    net::{IpAddr, SocketAddr},
};

use axum::{
    Json,
    extract::{
        ConnectInfo, FromRequest, FromRequestParts, Query, Request, rejection::JsonRejection,
    },
    http::{HeaderMap, HeaderValue, header, request::Parts},
};
use serde::de::DeserializeOwned;

use crate::{
    error::AppError,
    security::Token,
    services::accounts::{self, CurrentUser, SESSION_VALID_DAYS},
    state::AppState,
};

pub const SESSION_COOKIE: &str = "__Host-sid";
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

pub struct Authenticated(pub CurrentUser);

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = session_token(&parts.headers).ok_or(AppError::Unauthorized("unauthorized"))?;
        accounts::authenticate(&state.db, &token)
            .await?
            .map(Self)
            .ok_or(AppError::Unauthorized("unauthorized"))
    }
}

pub struct Administrator(pub CurrentUser);

impl FromRequestParts<AppState> for Administrator {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Authenticated(user) = Authenticated::from_request_parts(parts, state).await?;
        if user.is_admin() {
            Ok(Self(user))
        } else {
            Err(AppError::Forbidden)
        }
    }
}

pub struct ClientAddress(pub Option<IpAddr>);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddress {
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        let address = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(address)| address.ip());
        future::ready(Ok(Self(address)))
    }
}

pub struct JsonBody<T>(pub T);

impl<S, T> FromRequest<S> for JsonBody<T>
where
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        Json::<T>::from_request(request, state)
            .await
            .map(|Json(value)| Self(value))
            .map_err(|rejection| AppError::Rejected(rejection.status()))
    }
}

pub struct QueryParams<T>(pub T);

impl<S, T> FromRequestParts<S> for QueryParams<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|rejection| AppError::Rejected(rejection.status()))
    }
}

#[must_use]
pub fn session_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == SESSION_COOKIE)
        .map(|(_, value)| value.to_owned())
}

pub fn session_cookie(token: &Token) -> Result<HeaderValue, AppError> {
    let max_age = i64::from(SESSION_VALID_DAYS) * SECONDS_PER_DAY;
    cookie(token.expose(), max_age)
}

pub fn cleared_cookie() -> Result<HeaderValue, AppError> {
    cookie("", 0)
}

fn cookie(value: &str, max_age: i64) -> Result<HeaderValue, AppError> {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={value}; Path=/; Max-Age={max_age}; Secure; HttpOnly; SameSite=Lax"
    ))
    .map_err(|error| AppError::Internal(error.into()))
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{SESSION_COOKIE, cleared_cookie, session_token};

    #[test]
    fn reads_the_session_among_other_cookies() {
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("tema=escuro; idioma=pt"),
        );
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("outro=1; __Host-sid=abc123"),
        );
        assert_eq!(session_token(&headers), Some("abc123".to_owned()));
    }

    #[test]
    fn missing_or_lookalike_cookies_are_ignored() {
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("sid=abc; Host-sid=def"),
        );
        assert_eq!(session_token(&headers), None);
    }

    #[test]
    fn the_cleared_cookie_expires_immediately_with_the_safe_attributes() {
        let cookie = cleared_cookie().expect("valid header");
        let text = cookie.to_str().expect("ascii");
        assert!(text.starts_with(&format!("{SESSION_COOKIE}=;")));
        for attribute in ["Path=/", "Max-Age=0", "Secure", "HttpOnly", "SameSite=Lax"] {
            assert!(text.contains(attribute), "{attribute}");
        }
    }
}
