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
    services::matchdays::{self, Tick},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::{SEEDED_LEAGUE, TestDb, database, grow_squad, seed_catalog, send, signed_up};

const STARTED_ON_WEDNESDAY: &str = "2026-11-04T13:00:00Z";

struct League {
    id: String,
    code: String,
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

async fn prepared(db: &TestDb, mode: &str) -> (Router, String, League) {
    seed_catalog(&db.pool).await;
    let app = db.app_at(at(STARTED_ON_WEDNESDAY));
    let owner = signed_up(db, &app, "dono@exemplo.com", Role::Player).await;
    let created = send(
        &app,
        Method::POST,
        "/v1/leagues",
        Some(&owner),
        Some(json!({"name": "Liga Teste", "mode": mode, "source_league": SEEDED_LEAGUE})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let league = League {
        id: created.body["id"].as_str().expect("id").to_owned(),
        code: created.body["code"].as_str().expect("code").to_owned(),
    };
    (app, owner, league)
}

async fn start(app: &Router, owner: &str, league: &League) {
    let started = send(
        app,
        Method::POST,
        &format!("/v1/leagues/{}/preparation", league.id),
        Some(owner),
        None,
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    assert_eq!(started.body["season_starts_on"], "2026-11-09");
}

async fn tick(pool: &PgPool, now: &str) -> Tick {
    matchdays::run_due(pool, at(now))
        .await
        .expect("scheduler tick")
}

async fn get(app: &Router, session: &str, path: String) -> Value {
    let reply = send(app, Method::GET, &path, Some(session), None).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.body
}

async fn status(app: &Router, session: &str, league: &League) -> Value {
    get(app, session, format!("/v1/leagues/{}", league.id)).await["status"].clone()
}

fn played(matches: &[Value]) -> Vec<&Value> {
    matches
        .iter()
        .filter(|game| !game["score"].is_null())
        .collect()
}

fn club_name(game: &Value, side: &str) -> String {
    game[side]["name"].as_str().expect("club name").to_owned()
}

#[tokio::test]
async fn the_season_starts_on_monday_and_the_ai_cuts_squads_left_too_big() {
    let db = database().await;
    grow_squad(&db.pool, "A 02", 910_000).await;
    let (app, owner, league) = prepared(&db, "real").await;
    let friend = signed_up(&db, &app, "amigo@exemplo.com", Role::Player).await;
    let joined = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&friend),
        Some(json!({"code": league.code})),
    )
    .await;
    assert_eq!(joined.status, StatusCode::OK);
    let clubs = get(&app, &friend, format!("/v1/leagues/{}/clubs", league.id)).await;
    let coached = clubs["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|club| club["name"] == "A 02")
        .and_then(|club| club["id"].as_str())
        .expect("club A 02")
        .to_owned();
    let claimed = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{}/clubs/{coached}/claim", league.id),
        Some(&friend),
        None,
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK);
    start(&app, &owner, &league).await;
    let squad = format!("/v1/leagues/{}/clubs/{coached}/players", league.id);
    assert_eq!(
        get(&app, &friend, squad.clone()).await["players"]
            .as_array()
            .map(Vec::len),
        Some(31)
    );

    let sunday_night = tick(&db.pool, "2026-11-09T02:59:00Z").await;
    assert!(sunday_night.is_idle());
    assert_eq!(status(&app, &owner, &league).await, "preparation");

    let monday = tick(&db.pool, "2026-11-09T03:01:00Z").await;
    assert_eq!(
        monday,
        Tick {
            seasons_started: 1,
            days_played: 0
        }
    );
    assert_eq!(status(&app, &owner, &league).await, "season");
    assert_eq!(
        get(&app, &friend, squad).await["players"]
            .as_array()
            .map(Vec::len),
        Some(26)
    );
    assert!(tick(&db.pool, "2026-11-09T03:02:00Z").await.is_idle());
    db.finish().await;
}

#[tokio::test]
async fn the_rounds_are_played_at_eight_pm_and_the_cup_follows_the_first_half() {
    let db = database().await;
    let (app, owner, league) = prepared(&db, "base").await;
    let standings_path = format!("/v1/leagues/{}/standings", league.id);
    let matches_path = format!("/v1/leagues/{}/matches", league.id);
    let empty = get(&app, &owner, standings_path.clone()).await;
    assert_eq!(empty, json!({"season": null, "divisions": []}));
    start(&app, &owner, &league).await;

    assert_eq!(
        tick(&db.pool, "2026-11-09T22:59:00Z").await,
        Tick {
            seasons_started: 1,
            days_played: 0
        }
    );
    assert_eq!(status(&app, &owner, &league).await, "season");
    let schedule = get(&app, &owner, matches_path.clone()).await;
    assert_eq!(
        played(schedule["matches"].as_array().expect("matches")).len(),
        0
    );

    let first_round = tick(&db.pool, "2026-11-09T23:00:00Z").await;
    assert_eq!(first_round.days_played, 1);
    let schedule = get(&app, &owner, matches_path.clone()).await;
    let matches = schedule["matches"].as_array().expect("matches");
    let done = played(matches);
    assert_eq!(done.len(), 20);
    assert!(
        done.iter()
            .all(|game| game["round"] == 1 && game["competition"] == "league")
    );
    let tired: i64 = sqlx::query_scalar("SELECT count(*) FROM players WHERE condition < 100")
        .fetch_one(&db.pool)
        .await
        .expect("tired players");
    assert!(tired > 0);
    let table = get(&app, &owner, standings_path.clone()).await;
    for division in table["divisions"].as_array().expect("divisions") {
        let rows = division["rows"].as_array().expect("rows");
        assert_eq!(rows.len(), 20);
        assert!(rows.iter().all(|row| row["played"] == 1));
        let points: u64 = rows.iter().filter_map(|row| row["points"].as_u64()).sum();
        assert!((20..=30).contains(&points), "{points}");
    }
    assert!(tick(&db.pool, "2026-11-10T22:59:00Z").await.is_idle());

    let first_half = tick(&db.pool, "2026-12-03T23:00:00Z").await;
    assert_eq!(first_half.days_played, 24);
    let table = get(&app, &owner, standings_path.clone()).await;
    let top: Vec<String> = table["divisions"][0]["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .take(8)
        .map(|row| row["club"]["name"].as_str().expect("name").to_owned())
        .collect();
    assert_eq!(table["divisions"][0]["rows"][0]["played"], 19);
    let schedule = get(&app, &owner, format!("{matches_path}?division=1")).await;
    let quarters: Vec<(String, String)> = schedule["matches"]
        .as_array()
        .expect("matches")
        .iter()
        .filter(|game| game["competition"] == "cup" && game["round"] == 1)
        .map(|game| (club_name(game, "home"), club_name(game, "away")))
        .collect();
    let seed = |position: usize| top.get(position - 1).cloned().expect("seed");
    assert_eq!(
        quarters,
        vec![
            (seed(1), seed(8)),
            (seed(4), seed(5)),
            (seed(2), seed(7)),
            (seed(3), seed(6)),
        ]
    );

    let rest = tick(&db.pool, "2027-01-15T12:00:00Z").await;
    assert_eq!(rest.days_played, 24);
    assert!(tick(&db.pool, "2027-01-16T12:00:00Z").await.is_idle());
    let schedule = get(&app, &owner, matches_path).await;
    let matches = schedule["matches"].as_array().expect("matches");
    assert_eq!(played(matches).len(), 767);
    let final_match = matches
        .iter()
        .find(|game| game["competition"] == "cup" && game["round"] == 3)
        .expect("the final");
    let score = &final_match["score"];
    let level = score["home_goals"] == score["away_goals"];
    assert_eq!(level, !score["home_penalties"].is_null());
    let table = get(&app, &owner, standings_path).await;
    for division in table["divisions"].as_array().expect("divisions") {
        let rows = division["rows"].as_array().expect("rows");
        assert!(rows.iter().all(|row| row["played"] == 38));
        let won: u64 = rows.iter().filter_map(|row| row["won"].as_u64()).sum();
        let lost: u64 = rows.iter().filter_map(|row| row["lost"].as_u64()).sum();
        assert_eq!(won, lost);
        let points: Vec<u64> = rows
            .iter()
            .filter_map(|row| row["points"].as_u64())
            .collect();
        assert!(points.windows(2).all(|pair| pair[0] >= pair[1]));
    }
    db.finish().await;
}
