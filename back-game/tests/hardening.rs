#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use std::net::SocketAddr;

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use back_game::{
    domain::account::Role,
    services::{
        accounts,
        leagues::MAX_OWNED_LEAGUES,
        throttle::{MAX_ADDRESS_ATTEMPTS, MAX_FAILURES},
    },
};
use serde_json::json;
use tokio::task::JoinSet;
use tower::ServiceExt;

use common::{Reply, SEEDED_LEAGUE, database, invite, raw, seed_catalog, send, signed_up};

const PASSWORD: &str = "senha-forte-123";

fn login_request(email: &str, password: &str, address: Option<SocketAddr>) -> Request<Body> {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri("/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"email": email, "password": password}).to_string(),
        ))
        .expect("valid request");
    if let Some(address) = address {
        request.extensions_mut().insert(ConnectInfo(address));
    }
    request
}

async fn headers_of(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap) {
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("the router is infallible");
    (response.status(), response.headers().clone())
}

fn logout(session: &str, extra: &[(&'static str, &'static str)]) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/v1/auth/logout")
        .header(header::COOKIE, session);
    for (name, value) in extra {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::empty()).expect("valid request")
}

#[tokio::test]
async fn parallel_guesses_never_pass_the_email_limit() {
    let db = database().await;
    let app = db.app();
    signed_up(&db, &app, "alvo@exemplo.com", Role::Player).await;

    let mut guesses = JoinSet::new();
    for attempt in 0..MAX_FAILURES * 4 {
        let app = app.clone();
        guesses.spawn(async move {
            let password = format!("senha-errada-{attempt:03}");
            raw(&app, login_request("alvo@exemplo.com", &password, None))
                .await
                .status
        });
    }
    let mut statuses = Vec::new();
    while let Some(status) = guesses.join_next().await {
        statuses.push(status.expect("the guess finished"));
    }
    let count = |wanted: StatusCode| {
        u32::try_from(statuses.iter().filter(|status| **status == wanted).count())
            .expect("few guesses")
    };
    assert_eq!(count(StatusCode::UNAUTHORIZED), MAX_FAILURES);
    assert_eq!(count(StatusCode::TOO_MANY_REQUESTS), MAX_FAILURES * 3);
    db.finish().await;
}

#[tokio::test]
async fn one_address_cannot_try_more_than_its_share_of_emails() {
    let db = database().await;
    let app = db.app();
    signed_up(&db, &app, "alvo@exemplo.com", Role::Player).await;
    let attacker: SocketAddr = "203.0.113.7:50000".parse().expect("address");
    let neighbour: SocketAddr = "203.0.113.8:50000".parse().expect("address");

    for attempt in 0..MAX_ADDRESS_ATTEMPTS {
        let email = format!("alguem{attempt}@exemplo.com");
        let reply = raw(&app, login_request(&email, PASSWORD, Some(attacker))).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let blocked = raw(
        &app,
        login_request("alvo@exemplo.com", PASSWORD, Some(attacker)),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    let token = invite(&db.pool, Role::Player).await;
    let mut register = Request::builder()
        .method(Method::POST)
        .uri("/v1/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"invite": token, "email": "novo@exemplo.com", "display_name": "Novo", "password": PASSWORD})
                .to_string(),
        ))
        .expect("valid request");
    register.extensions_mut().insert(ConnectInfo(attacker));
    assert_eq!(
        raw(&app, register).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );

    let other = raw(
        &app,
        login_request("alvo@exemplo.com", PASSWORD, Some(neighbour)),
    )
    .await;
    assert_eq!(other.status, StatusCode::OK, "{}", other.body);
    db.finish().await;
}

#[tokio::test]
async fn passwords_need_twelve_characters() {
    let db = database().await;
    let app = db.app();
    let token = invite(&db.pool, Role::Player).await;
    let short = send(
        &app,
        Method::POST,
        "/v1/auth/register",
        None,
        Some(
            json!({"invite": token, "email": "a@exemplo.com", "display_name": "Tite", "password": "onze-chars1"}),
        ),
    )
    .await;
    assert_eq!(short.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(short.body["code"], "password_too_short");
    db.finish().await;
}

#[tokio::test]
async fn writes_from_another_site_are_refused_and_reads_are_not() {
    let db = database().await;
    let app = db.app();
    let session = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;

    for extra in [
        [
            ("sec-fetch-site", "cross-site"),
            ("origin", "https://mal.com"),
        ],
        [
            ("sec-fetch-site", "same-site"),
            ("origin", "https://outro.jogo.com"),
        ],
        [("origin", "https://mal.com"), ("host", "jogo.com")],
    ] {
        let refused: Reply = raw(&app, logout(&session, &extra)).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{extra:?}");
        assert_eq!(refused.body["code"], "cross_origin");
        assert!(refused.body["request_id"].is_string());
    }
    let read = Request::builder()
        .method(Method::GET)
        .uri("/v1/me")
        .header(header::COOKIE, &session)
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .expect("valid request");
    assert_eq!(raw(&app, read).await.status, StatusCode::OK);

    let same = raw(&app, logout(&session, &[("sec-fetch-site", "same-origin")])).await;
    assert_eq!(same.status, StatusCode::NO_CONTENT);
    let gone = send(&app, Method::GET, "/v1/me", Some(&session), None).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    db.finish().await;
}

#[tokio::test]
async fn trusted_origins_may_write_from_another_port() {
    let db = database().await;
    let app = back_game::http::router(
        back_game::state::AppState::new(db.pool.clone())
            .trusting(vec!["http://localhost:5173".to_owned()]),
    );
    let session = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;
    let allowed = raw(
        &app,
        logout(
            &session,
            &[
                ("sec-fetch-site", "same-site"),
                ("origin", "http://localhost:5173"),
            ],
        ),
    )
    .await;
    assert_eq!(allowed.status, StatusCode::NO_CONTENT);
    db.finish().await;
}

#[tokio::test]
async fn every_response_carries_the_security_headers_and_large_ones_are_compressed() {
    let db = database().await;
    let app = db.app();
    let session = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;

    for request in [
        Request::builder()
            .uri("/healthz")
            .body(Body::empty())
            .expect("valid request"),
        Request::builder()
            .uri("/v1/nada")
            .body(Body::empty())
            .expect("valid request"),
    ] {
        let (_, headers) = headers_of(&app, request).await;
        for (name, value) in [
            ("x-content-type-options", "nosniff"),
            ("x-frame-options", "DENY"),
            ("referrer-policy", "no-referrer"),
            ("cache-control", "no-store"),
            ("cross-origin-resource-policy", "same-origin"),
            ("strict-transport-security", "max-age=31536000"),
        ] {
            assert_eq!(
                headers.get(name).and_then(|value| value.to_str().ok()),
                Some(value),
                "{name}"
            );
        }
        assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
    }

    let compressed = Request::builder()
        .uri("/v1/me")
        .header(header::COOKIE, &session)
        .header(header::ACCEPT_ENCODING, "gzip")
        .body(Body::empty())
        .expect("valid request");
    let (status, headers) = headers_of(&app, compressed).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_ENCODING)
            .and_then(|value| value.to_str().ok()),
        Some("gzip")
    );
    db.finish().await;
}

#[tokio::test]
async fn expired_sessions_and_unused_invites_are_purged() {
    let db = database().await;
    let app = db.app();
    let session = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;
    let stale = signed_up(&db, &app, "sumido@exemplo.com", Role::Player).await;
    invite(&db.pool, Role::Player).await;
    invite(&db.pool, Role::Player).await;
    sqlx::query(
        "UPDATE sessions SET last_seen_at = now() - interval '8 days' WHERE user_id = (SELECT id FROM users WHERE email = 'sumido@exemplo.com')",
    )
    .execute(&db.pool)
    .await
    .expect("idle session");
    sqlx::query(
        "UPDATE invites SET expires_at = now() - interval '1 minute' WHERE id = (SELECT id FROM invites WHERE used_at IS NULL ORDER BY created_at LIMIT 1)",
    )
    .execute(&db.pool)
    .await
    .expect("expired invite");
    sqlx::query(
        "UPDATE invites SET expires_at = now() - interval '1 minute' WHERE used_at IS NOT NULL",
    )
    .execute(&db.pool)
    .await
    .expect("used invites in the past");

    let purged = accounts::purge_expired(&db.pool).await.expect("purge");
    assert_eq!((purged.sessions, purged.invites), (1, 1));
    let left: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM sessions), (SELECT count(*) FROM invites WHERE used_at IS NULL), (SELECT count(*) FROM invites WHERE used_at IS NOT NULL)",
    )
    .fetch_one(&db.pool)
    .await
    .expect("counts");
    assert_eq!(left, (1, 1, 2));
    let me = send(&app, Method::GET, "/v1/me", Some(&session), None).await;
    assert_eq!(me.status, StatusCode::OK);
    let gone = send(&app, Method::GET, "/v1/me", Some(&stale), None).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        accounts::purge_expired(&db.pool).await.expect("purge"),
        accounts::Purged::default()
    );
    db.finish().await;
}

async fn login(app: &Router, email: &str, previous: Option<&str>) -> Reply {
    send(
        app,
        Method::POST,
        "/v1/auth/login",
        previous,
        Some(json!({"email": email, "password": PASSWORD})),
    )
    .await
}

#[tokio::test]
async fn signing_in_again_ends_the_old_session_and_one_can_leave_every_device() {
    let db = database().await;
    let app = db.app();
    let first = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;
    let rotated = login(&app, "tecnico@exemplo.com", Some(&first)).await;
    assert_eq!(rotated.status, StatusCode::OK);
    let second = rotated.session().expect("a new session");
    assert_ne!(second, first);
    let old = send(&app, Method::GET, "/v1/me", Some(&first), None).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);

    let phone = login(&app, "tecnico@exemplo.com", None)
        .await
        .session()
        .expect("another device");
    let other = signed_up(&db, &app, "outro@exemplo.com", Role::Player).await;
    let everywhere = send(
        &app,
        Method::POST,
        "/v1/auth/logout-all",
        Some(&second),
        None,
    )
    .await;
    assert_eq!(everywhere.status, StatusCode::NO_CONTENT);
    assert!(everywhere.set_cookie().contains("Max-Age=0"));
    for (session, expected) in [
        (&second, StatusCode::UNAUTHORIZED),
        (&phone, StatusCode::UNAUTHORIZED),
        (&other, StatusCode::OK),
    ] {
        let me = send(&app, Method::GET, "/v1/me", Some(session), None).await;
        assert_eq!(me.status, expected);
    }
    let anonymous = send(&app, Method::POST, "/v1/auth/logout-all", None, None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    db.finish().await;
}

#[tokio::test]
async fn a_player_owns_a_limited_number_of_leagues_and_the_admin_does_not() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let admin = signed_up(&db, &app, "admin@exemplo.com", Role::Admin).await;
    let create = |session: String, name: String| {
        let app = app.clone();
        async move {
            send(
                &app,
                Method::POST,
                "/v1/leagues",
                Some(&session),
                Some(json!({"name": name, "mode": "real", "source_league": SEEDED_LEAGUE})),
            )
            .await
        }
    };
    let mut created = Vec::new();
    for number in 0..MAX_OWNED_LEAGUES {
        let reply = create(owner.clone(), format!("Liga {number}")).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        created.push(reply.body["id"].as_str().expect("league id").to_owned());
    }
    let refused = create(owner.clone(), "Liga Demais".to_owned()).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["code"], "league_limit");

    let first = created.first().expect("a league");
    let closed = send(
        &app,
        Method::DELETE,
        &format!("/v1/leagues/{first}"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(closed.status, StatusCode::NO_CONTENT);
    let again = create(owner.clone(), "Liga Nova".to_owned()).await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.body);

    for number in 0..=MAX_OWNED_LEAGUES {
        let reply = create(admin.clone(), format!("Teste {number}")).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    }
    db.finish().await;
}
