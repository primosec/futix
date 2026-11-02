#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::http::{Method, StatusCode, header};
use back_game::{domain::account::Role, services::leagues::MAX_MEMBERS};
use serde_json::json;

use common::{database, send, signed_up};

async fn create_league(app: &axum::Router, session: &str) -> common::Reply {
    send(
        app,
        Method::POST,
        "/v1/leagues",
        Some(session),
        Some(json!({"name": "Liga dos Amigos", "mode": "real"})),
    )
    .await
}

#[tokio::test]
async fn creating_a_league_returns_its_code_and_location() {
    let db = database().await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;

    let reply = create_league(&app, &owner).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let id = reply.body["id"].as_str().expect("id");
    assert_eq!(reply.headers[header::LOCATION], format!("/v1/leagues/{id}"));
    let code = reply.body["code"].as_str().expect("code");
    assert_eq!(code.len(), 8);
    assert_eq!(reply.body["members"], 1);
    assert_eq!(reply.body["is_owner"], true);
    assert_eq!(reply.body["mode"], "real");
    db.finish().await;
}

#[tokio::test]
async fn friends_join_with_the_code_once() {
    let db = database().await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let friend = signed_up(&db, &app, "amigo@exemplo.com", Role::Player).await;
    let league = create_league(&app, &owner).await;
    let code = league.body["code"].as_str().expect("code");
    let typed = format!("{}-{}", &code[..4], &code[4..]).to_lowercase();

    let joined = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&friend),
        Some(json!({"code": typed})),
    )
    .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    assert_eq!(joined.body["members"], 2);
    assert_eq!(joined.body["is_owner"], false);

    let again = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&friend),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.body["code"], "already_member");

    let listed = send(&app, Method::GET, "/v1/leagues", Some(&friend), None).await;
    assert_eq!(listed.body["leagues"].as_array().map(Vec::len), Some(1));
    db.finish().await;
}

#[tokio::test]
async fn unknown_and_malformed_codes_are_refused() {
    let db = database().await;
    let app = db.app();
    let user = signed_up(&db, &app, "a@exemplo.com", Role::Player).await;

    let unknown = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&user),
        Some(json!({"code": "ZZZZ2222"})),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);

    let malformed = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&user),
        Some(json!({"code": "O0I1"})),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(malformed.body["code"], "invalid_code");
    db.finish().await;
}

#[tokio::test]
async fn a_league_is_visible_only_to_its_members() {
    let db = database().await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let outsider = signed_up(&db, &app, "fora@exemplo.com", Role::Player).await;
    let league = create_league(&app, &owner).await;
    let path = format!("/v1/leagues/{}", league.body["id"].as_str().expect("id"));

    assert_eq!(
        send(&app, Method::GET, &path, Some(&owner), None)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        send(&app, Method::GET, &path, Some(&outsider), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            "/v1/leagues/nao-e-uuid",
            Some(&owner),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    let listed = send(&app, Method::GET, "/v1/leagues", Some(&outsider), None).await;
    assert_eq!(listed.body["leagues"].as_array().map(Vec::len), Some(0));
    db.finish().await;
}

#[tokio::test]
async fn a_full_league_refuses_new_members() {
    let db = database().await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let late = signed_up(&db, &app, "atrasado@exemplo.com", Role::Player).await;
    let league = create_league(&app, &owner).await;
    let id: uuid::Uuid = league.body["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .expect("league id");

    sqlx::query(
        r"
        WITH filler AS (
            INSERT INTO users (email, display_name, password_hash)
            SELECT 'extra' || n || '@exemplo.com', 'Extra ' || n, 'x'
            FROM generate_series(2, $2) AS n
            RETURNING id
        )
        INSERT INTO league_members (league_id, user_id) SELECT $1, id FROM filler
        ",
    )
    .bind(id)
    .bind(MAX_MEMBERS)
    .execute(&db.pool)
    .await
    .expect("fill the league");

    let reply = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&late),
        Some(json!({"code": league.body["code"]})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.body["code"], "league_full");
    db.finish().await;
}

#[tokio::test]
async fn leagues_need_a_session_and_valid_fields() {
    let db = database().await;
    let app = db.app();
    let user = signed_up(&db, &app, "a@exemplo.com", Role::Player).await;

    let anonymous = send(
        &app,
        Method::POST,
        "/v1/leagues",
        None,
        Some(json!({"name": "Liga", "mode": "real"})),
    )
    .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    let short = send(
        &app,
        Method::POST,
        "/v1/leagues",
        Some(&user),
        Some(json!({"name": "AB", "mode": "real"})),
    )
    .await;
    assert_eq!(short.body["code"], "invalid_league_name");

    let mode = send(
        &app,
        Method::POST,
        "/v1/leagues",
        Some(&user),
        Some(json!({"name": "Liga Boa", "mode": "misto"})),
    )
    .await;
    assert_eq!(mode.body["code"], "invalid_mode");
    db.finish().await;
}
