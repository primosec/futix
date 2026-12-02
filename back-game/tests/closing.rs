#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use back_game::{
    domain::account::Role,
    services::{auction, matchdays},
};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use common::{SEEDED_LEAGUE, database, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";
const SECOND_NIGHT: &str = "2026-11-10T23:30:00Z";

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

async fn create(app: &Router, owner: &str, name: &str) -> (String, String) {
    let created = send(
        app,
        Method::POST,
        "/v1/leagues",
        Some(owner),
        Some(json!({"name": name, "mode": "real", "source_league": SEEDED_LEAGUE})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    (
        created.body["id"].as_str().expect("id").to_owned(),
        created.body["code"].as_str().expect("code").to_owned(),
    )
}

async fn rows_of(pool: &PgPool, league: &str) -> Vec<i64> {
    let id = Uuid::parse_str(league).expect("league id");
    let mut counts = Vec::new();
    for query in [
        "SELECT count(*) FROM clubs WHERE league_id = $1",
        "SELECT count(*) FROM players WHERE league_id = $1",
        "SELECT count(*) FROM seasons WHERE league_id = $1",
        "SELECT count(*) FROM matches m JOIN seasons s ON s.id = m.season_id WHERE s.league_id = $1",
        "SELECT count(*) FROM match_events e JOIN matches m ON m.id = e.match_id JOIN seasons s ON s.id = m.season_id WHERE s.league_id = $1",
        "SELECT count(*) FROM ledger_entries l JOIN seasons s ON s.id = l.season_id WHERE s.league_id = $1",
        "SELECT count(*) FROM auction_lots WHERE league_id = $1",
        "SELECT count(*) FROM league_members WHERE league_id = $1",
    ] {
        let count: i64 = sqlx::query_scalar(query)
            .bind(id)
            .fetch_one(pool)
            .await
            .expect("count");
        counts.push(count);
    }
    counts
}

async fn put_on_sale(app: &Router, owner: &str, league: &str) {
    let clubs = send(
        app,
        Method::GET,
        &format!("/v1/leagues/{league}/clubs"),
        Some(owner),
        None,
    )
    .await;
    let club = clubs.body["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|club| club["name"] == "A 03")
        .and_then(|club| club["id"].as_str())
        .expect("club")
        .to_owned();
    let claimed = send(
        app,
        Method::POST,
        &format!("/v1/leagues/{league}/clubs/{club}/claim"),
        Some(owner),
        None,
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    let squad = send(
        app,
        Method::GET,
        &format!("/v1/leagues/{league}/clubs/{club}/players"),
        Some(owner),
        None,
    )
    .await;
    let player = squad.body["players"][15]["id"]
        .as_str()
        .expect("a reserve")
        .to_owned();
    let listed = send(
        app,
        Method::POST,
        &format!("/v1/leagues/{league}/clubs/{club}/players/{player}/sale"),
        Some(owner),
        Some(json!({})),
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
}

#[tokio::test]
async fn only_the_owner_closes_a_league_and_everything_of_it_goes_away() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app_at(at(WEDNESDAY));
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let member = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;
    let outsider = signed_up(&db, &app, "fora@exemplo.com", Role::Player).await;
    let (closing, code) = create(&app, &owner, "Liga Encerrada").await;
    let (kept, _) = create(&app, &owner, "Liga Mantida").await;
    let joined = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&member),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    for league in [&closing, &kept] {
        let started = send(
            &app,
            Method::POST,
            &format!("/v1/leagues/{league}/preparation"),
            Some(&owner),
            None,
        )
        .await;
        assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    }
    put_on_sale(&app, &owner, &closing).await;
    auction::run_due(&db.pool, at(WEDNESDAY))
        .await
        .expect("auction tick");
    matchdays::run_due(&db.pool, at(SECOND_NIGHT))
        .await
        .expect("two matchdays");
    let before = rows_of(&db.pool, &closing).await;
    assert!(before.iter().all(|count| *count > 0), "{before:?}");
    let kept_before = rows_of(&db.pool, &kept).await;

    let path = format!("/v1/leagues/{closing}");
    let by_member = send(&app, Method::DELETE, &path, Some(&member), None).await;
    assert_eq!(by_member.status, StatusCode::FORBIDDEN);
    let by_outsider = send(&app, Method::DELETE, &path, Some(&outsider), None).await;
    assert_eq!(by_outsider.status, StatusCode::NOT_FOUND);
    let anonymous = send(&app, Method::DELETE, &path, None, None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!(rows_of(&db.pool, &closing).await, before);

    let closed = send(&app, Method::DELETE, &path, Some(&owner), None).await;
    assert_eq!(closed.status, StatusCode::NO_CONTENT, "{}", closed.body);
    assert!(
        rows_of(&db.pool, &closing)
            .await
            .iter()
            .all(|count| *count == 0)
    );
    let gone = send(&app, Method::GET, &path, Some(&owner), None).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    let again = send(&app, Method::DELETE, &path, Some(&owner), None).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);

    assert_eq!(rows_of(&db.pool, &kept).await, kept_before);
    let listed = send(&app, Method::GET, "/v1/leagues", Some(&owner), None).await;
    assert_eq!(listed.body["leagues"].as_array().map(Vec::len), Some(1));
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&db.pool)
        .await
        .expect("users");
    assert_eq!(users, 3);
    db.finish().await;
}
