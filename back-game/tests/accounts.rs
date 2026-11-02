#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use back_game::{domain::account::Role, services::throttle::MAX_FAILURES};
use serde_json::json;

use common::{database, invite, register, send, signed_up};

const PASSWORD: &str = "senha-forte-123";

#[tokio::test]
async fn registering_with_an_invite_signs_the_user_in() {
    let db = database().await;
    let app = db.app();
    let token = invite(&db.pool, Role::Player).await;

    let reply = register(&app, &token, "  Novo.Tecnico@Exemplo.com ").await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    assert_eq!(reply.body["email"], "novo.tecnico@exemplo.com");
    assert_eq!(reply.body["role"], "player");
    let cookie = reply.set_cookie();
    for attribute in [
        "__Host-sid=",
        "Path=/",
        "Secure",
        "HttpOnly",
        "SameSite=Lax",
    ] {
        assert!(
            cookie.contains(attribute),
            "{attribute} missing in {cookie}"
        );
    }

    let session = reply.session().expect("session cookie");
    let me = send(&app, Method::GET, "/v1/me", Some(&session), None).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["id"], reply.body["id"]);
    db.finish().await;
}

#[tokio::test]
async fn an_invite_works_only_once() {
    let db = database().await;
    let app = db.app();
    let token = invite(&db.pool, Role::Player).await;
    assert_eq!(
        register(&app, &token, "a@exemplo.com").await.status,
        StatusCode::CREATED
    );

    let again = register(&app, &token, "b@exemplo.com").await;
    assert_eq!(again.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(again.body["code"], "invalid_invite");
    db.finish().await;
}

#[tokio::test]
async fn the_same_invite_used_at_the_same_time_creates_one_account() {
    let db = database().await;
    let app = db.app();
    let token = invite(&db.pool, Role::Player).await;

    let (first, second) = tokio::join!(
        register(&app, &token, "um@exemplo.com"),
        register(&app, &token, "dois@exemplo.com"),
    );
    let mut statuses = [first.status, second.status];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::CREATED, StatusCode::UNPROCESSABLE_ENTITY]
    );
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&db.pool)
        .await
        .expect("count users");
    assert_eq!(users, 1);
    db.finish().await;
}

#[tokio::test]
async fn unknown_and_expired_invites_are_refused() {
    let db = database().await;
    let app = db.app();

    let unknown = register(&app, &"ab".repeat(32), "a@exemplo.com").await;
    assert_eq!(unknown.body["code"], "invalid_invite");
    let garbage = register(&app, "nao-e-um-convite", "a@exemplo.com").await;
    assert_eq!(garbage.body["code"], "invalid_invite");

    let token = invite(&db.pool, Role::Player).await;
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 minute'")
        .execute(&db.pool)
        .await
        .expect("expire the invite");
    let expired = register(&app, &token, "a@exemplo.com").await;
    assert_eq!(expired.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(expired.body["code"], "invalid_invite");
    db.finish().await;
}

#[tokio::test]
async fn a_taken_email_is_a_conflict_and_keeps_the_invite_unused() {
    let db = database().await;
    let app = db.app();
    signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;

    let token = invite(&db.pool, Role::Player).await;
    let reply = register(&app, &token, "DONO@exemplo.com").await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.body["code"], "email_taken");

    let unused: i64 = sqlx::query_scalar("SELECT count(*) FROM invites WHERE used_at IS NULL")
        .fetch_one(&db.pool)
        .await
        .expect("count invites");
    assert_eq!(unused, 1);
    db.finish().await;
}

#[tokio::test]
async fn invalid_fields_are_rejected_before_anything_is_stored() {
    let db = database().await;
    let app = db.app();
    let token = invite(&db.pool, Role::Player).await;

    let short = send(
        &app,
        Method::POST,
        "/v1/auth/register",
        None,
        Some(json!({"invite": token, "email": "a@exemplo.com", "display_name": "Tite", "password": "curta"})),
    )
    .await;
    assert_eq!(short.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(short.body["code"], "password_too_short");

    let email = send(
        &app,
        Method::POST,
        "/v1/auth/register",
        None,
        Some(json!({"invite": token, "email": "sem-arroba", "display_name": "Tite", "password": PASSWORD})),
    )
    .await;
    assert_eq!(email.body["code"], "invalid_email");

    let extra = send(
        &app,
        Method::POST,
        "/v1/auth/register",
        None,
        Some(json!({"invite": token, "email": "a@exemplo.com", "display_name": "Tite", "password": PASSWORD, "role": "admin"})),
    )
    .await;
    assert_eq!(extra.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(extra.body["code"], "invalid_request");
    assert_eq!(
        extra.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );

    let malformed = common::raw(
        &app,
        Request::builder()
            .method(Method::POST)
            .uri("/v1/auth/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{nao e json"))
            .expect("request"),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.body["code"], "invalid_request");

    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&db.pool)
        .await
        .expect("count users");
    assert_eq!(users, 0);
    db.finish().await;
}

#[tokio::test]
async fn login_failures_look_the_same_for_wrong_password_and_unknown_email() {
    let db = database().await;
    let app = db.app();
    signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;

    let login = |email: &'static str, password: &'static str| {
        let app = app.clone();
        async move {
            send(
                &app,
                Method::POST,
                "/v1/auth/login",
                None,
                Some(json!({"email": email, "password": password})),
            )
            .await
        }
    };

    let wrong = login("tecnico@exemplo.com", "senha-errada-9").await;
    let unknown = login("ninguem@exemplo.com", "senha-errada-9").await;
    for reply in [&wrong, &unknown] {
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.body["code"], "invalid_credentials");
        assert!(reply.session().is_none());
    }

    let right = login("TECNICO@exemplo.com", PASSWORD).await;
    assert_eq!(right.status, StatusCode::OK);
    assert!(right.session().is_some());
    db.finish().await;
}

#[tokio::test]
async fn repeated_failures_block_the_login_for_a_while() {
    let db = database().await;
    let app = db.app();
    signed_up(&db, &app, "alvo@exemplo.com", Role::Player).await;

    for _ in 0..MAX_FAILURES {
        let reply = send(
            &app,
            Method::POST,
            "/v1/auth/login",
            None,
            Some(json!({"email": "alvo@exemplo.com", "password": "senha-errada-9"})),
        )
        .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let blocked = send(
        &app,
        Method::POST,
        "/v1/auth/login",
        None,
        Some(json!({"email": "alvo@exemplo.com", "password": PASSWORD})),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    db.finish().await;
}

#[tokio::test]
async fn logout_ends_the_session() {
    let db = database().await;
    let app = db.app();
    let session = signed_up(&db, &app, "sai@exemplo.com", Role::Player).await;

    let logout = send(&app, Method::POST, "/v1/auth/logout", Some(&session), None).await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert!(logout.set_cookie().contains("Max-Age=0"));

    let me = send(&app, Method::GET, "/v1/me", Some(&session), None).await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
    db.finish().await;
}

#[tokio::test]
async fn requests_without_a_valid_session_are_unauthorized() {
    let db = database().await;
    let app = db.app();

    let missing = send(&app, Method::GET, "/v1/me", None, None).await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        missing.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );

    let forged = format!("__Host-sid={}", "cd".repeat(32));
    let reply = send(&app, Method::GET, "/v1/me", Some(&forged), None).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    db.finish().await;
}

#[tokio::test]
async fn only_admins_create_invites_and_those_invites_work() {
    let db = database().await;
    let app = db.app();
    let player = signed_up(&db, &app, "jogador@exemplo.com", Role::Player).await;
    let admin = signed_up(&db, &app, "admin@exemplo.com", Role::Admin).await;

    let refused = send(
        &app,
        Method::POST,
        "/v1/invites",
        Some(&player),
        Some(json!({})),
    )
    .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);

    let created = send(
        &app,
        Method::POST,
        "/v1/invites",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(created.body["role"], "player");
    let token = created.body["token"].as_str().expect("token").to_owned();

    let reply = register(&app, &token, "amigo@exemplo.com").await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(reply.body["role"], "player");
    db.finish().await;
}
