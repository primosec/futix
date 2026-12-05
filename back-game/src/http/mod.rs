mod health;
mod openapi;
pub mod session;
mod v1;

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, HeaderName, HeaderValue, Request, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use tower_http::{
    catch_panic::CatchPanicLayer,
    compression::CompressionLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    set_header::SetResponseHeaderLayer,
    timeout::TimeoutLayer,
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::{Level, Span};
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{error::AppError, state::AppState};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const BODY_LIMIT_BYTES: usize = 64 * 1024;
const REQUEST_ID_HEADER: &str = "x-request-id";
const PROBLEM_JSON: &str = "application/problem+json";
const PROBLEM_BODY_LIMIT: usize = 16 * 1024;
const FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");
const SECURITY_HEADERS: [(HeaderName, &str); 7] = [
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::X_FRAME_OPTIONS, "DENY"),
    (header::REFERRER_POLICY, "no-referrer"),
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; frame-ancestors 'none'",
    ),
    (header::CACHE_CONTROL, "no-store"),
    (CROSS_ORIGIN_RESOURCE_POLICY, "same-origin"),
    (header::STRICT_TRANSPORT_SECURITY, "max-age=31536000"),
];

#[must_use]
pub fn api_spec() -> utoipa::openapi::OpenApi {
    api().into_openapi()
}

pub fn router(state: AppState) -> Router {
    let trusted = Arc::clone(&state.trusted_origins);
    let (routes, _) = api().split_for_parts();
    let mut app = routes
        .fallback(not_found)
        .with_state(state)
        .layer(middleware::from_fn_with_state(trusted, same_origin_writes))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            REQUEST_TIMEOUT,
        ))
        .layer(CatchPanicLayer::new())
        .layer(middleware::from_fn(problem_request_id))
        .layer(CompressionLayer::new());
    for (name, value) in SECURITY_HEADERS {
        app = app.layer(SetResponseHeaderLayer::if_not_present(
            name,
            HeaderValue::from_static(value),
        ));
    }
    app.layer(
        TraceLayer::new_for_http()
            .make_span_with(make_span)
            .on_response(DefaultOnResponse::new().level(Level::INFO)),
    )
    .layer(PropagateRequestIdLayer::x_request_id())
    .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
}

fn api() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(openapi::ApiDoc::openapi())
        .routes(routes!(health::liveness))
        .routes(routes!(health::readiness))
        .nest("/v1", v1::router())
}

fn make_span<B>(request: &Request<B>) -> Span {
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();

    tracing::info_span!(
        "http_request",
        method = %request.method(),
        path = %request.uri().path(),
        request_id,
    )
}

#[allow(clippy::unused_async, reason = "axum handlers must be async")]
async fn not_found() -> AppError {
    AppError::NotFound
}

async fn same_origin_writes(
    State(trusted): State<Arc<[String]>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    if request.method().is_safe() || !is_cross_origin(request.headers(), &trusted) {
        return next.run(request).await;
    }
    tracing::warn!(method = %request.method(), "cross origin write refused");
    AppError::CrossOrigin.into_response()
}

fn is_cross_origin(headers: &HeaderMap, trusted: &[String]) -> bool {
    let text = |name: &HeaderName| headers.get(name).and_then(|value| value.to_str().ok());
    let origin = text(&header::ORIGIN);
    if origin.is_some_and(|origin| trusted.iter().any(|allowed| allowed == origin)) {
        return false;
    }
    match text(&FETCH_SITE) {
        Some(site) => !matches!(site, "same-origin" | "none"),
        None => origin.is_some_and(|origin| {
            let origin_host = origin
                .strip_prefix("https://")
                .or_else(|| origin.strip_prefix("http://"));
            origin_host.is_none() || origin_host != text(&header::HOST)
        }),
    }
}

async fn problem_request_id(request: Request<Body>, next: Next) -> Response {
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let response = next.run(request).await;
    let is_problem = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| value == PROBLEM_JSON);
    let Some(request_id) = request_id.filter(|_| is_problem) else {
        return response;
    };

    let (mut parts, body) = response.into_parts();
    parts.headers.remove(header::CONTENT_LENGTH);
    let Ok(bytes) = to_bytes(body, PROBLEM_BODY_LIMIT).await else {
        return Response::from_parts(parts, Body::empty());
    };
    let body = match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(mut fields)) => {
            fields.insert("request_id".to_owned(), Value::String(request_id));
            serde_json::to_vec(&fields).unwrap_or_else(|_| bytes.to_vec())
        }
        _ => bytes.to_vec(),
    };
    Response::from_parts(parts, Body::from(body))
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{FETCH_SITE, is_cross_origin};

    fn headers(pairs: &[(&str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            let name = match *name {
                "origin" => header::ORIGIN,
                "host" => header::HOST,
                _ => FETCH_SITE,
            };
            headers.insert(name, HeaderValue::from_static(value));
        }
        headers
    }

    #[test]
    fn writes_from_the_same_origin_or_without_a_browser_pass() {
        let trusted = ["http://localhost:5173".to_owned()];
        for allowed in [
            headers(&[]),
            headers(&[("site", "same-origin")]),
            headers(&[("site", "none")]),
            headers(&[("origin", "https://jogo.com"), ("host", "jogo.com")]),
            headers(&[("site", "cross-site"), ("origin", "http://localhost:5173")]),
        ] {
            assert!(!is_cross_origin(&allowed, &trusted), "{allowed:?}");
        }
    }

    #[test]
    fn writes_from_another_site_or_a_sibling_are_refused() {
        let trusted = ["http://localhost:5173".to_owned()];
        for refused in [
            headers(&[("site", "same-site"), ("origin", "https://outro.jogo.com")]),
            headers(&[("site", "cross-site")]),
            headers(&[("origin", "https://mal.com"), ("host", "jogo.com")]),
            headers(&[("origin", "null"), ("host", "jogo.com")]),
            headers(&[("origin", "https://jogo.com")]),
        ] {
            assert!(is_cross_origin(&refused, &trusted), "{refused:?}");
        }
    }
}
