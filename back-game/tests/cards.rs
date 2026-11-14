#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use back_game::{domain::account::Role, services::matchdays};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::{SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";
const SECOND_NIGHT: &str = "2026-11-10T23:30:00Z";

struct League {
    db: TestDb,
    app: Router,
    owner: String,
    id: String,
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

impl League {
    async fn get(&self, path: &str) -> Value {
        let reply = send(&self.app, Method::GET, path, Some(&self.owner), None).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}: {}", reply.body);
        reply.body
    }

    async fn status(&self, path: &str) -> (StatusCode, Value) {
        let reply = send(&self.app, Method::GET, path, Some(&self.owner), None).await;
        (reply.status, reply.body)
    }

    async fn card(&self, player: Uuid) -> Value {
        self.get(&format!("/v1/leagues/{}/players/{player}", self.id))
            .await
    }
}

async fn league() -> League {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app_at(at(WEDNESDAY));
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let created = send(
        &app,
        Method::POST,
        "/v1/leagues",
        Some(&owner),
        Some(json!({"name": "Liga Teste", "mode": "real", "source_league": SEEDED_LEAGUE})),
    )
    .await;
    let id = created.body["id"].as_str().expect("id").to_owned();
    let started = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{id}/preparation"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    League { db, app, owner, id }
}

async fn player_named(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM players WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("player")
}

async fn contributions(pool: &PgPool, player: Uuid) -> (i64, i64) {
    sqlx::query_as(
        r"
        SELECT count(*) FILTER (WHERE player_id = $1), count(*) FILTER (WHERE other_player_id = $1)
        FROM match_events WHERE kind = 'goal'
        ",
    )
    .bind(player)
    .fetch_one(pool)
    .await
    .expect("goal events")
}

#[tokio::test]
async fn the_card_shows_the_base_data_and_hides_the_ceiling() {
    let league = league().await;
    let pool = &league.db.pool;
    sqlx::query(
        r"
        UPDATE catalog_players
        SET detailed = array_fill(70::int2, ARRAY[29]), goalkeeping = '{}', weak_foot = 4,
            skill_moves = 3, preferred_foot = 'left', height_cm = 181, weight_kg = 76,
            play_styles = '{Rapid,Quick Step+}'
        WHERE name = 'Jogador A3-12'
        ",
    )
    .execute(pool)
    .await
    .expect("card data");
    let striker = league.card(player_named(pool, "Jogador A3-12").await).await;
    assert_eq!(striker["name"], "Jogador A3-12");
    assert_eq!(striker["primary_position"], "ATA");
    assert_eq!(striker["club"]["name"], "A 03");
    assert_eq!(striker["retired"], false);
    assert!(striker.get("ceiling").is_none() && striker.get("xp").is_none());
    let base = &striker["base"];
    assert_eq!(base["league"], SEEDED_LEAGUE);
    assert_eq!(base["team"], "A 03");
    let details = &base["details"];
    assert_eq!(details["attributes"].as_array().map(Vec::len), Some(29));
    assert_eq!(
        details["attributes"][0],
        json!({"name": "acceleration", "value": 70})
    );
    assert_eq!(details["attributes"][28]["name"], "aggression");
    assert_eq!(details["goalkeeping"], json!([]));
    assert_eq!(details["preferred_foot"], "left");
    assert_eq!(
        (details["weak_foot"].clone(), details["height_cm"].clone()),
        (json!(4), json!(181))
    );
    assert_eq!(details["play_styles"], json!(["Rapid", "Quick Step+"]));
    assert_eq!(striker["season"]["number"], 1);
    assert_eq!(striker["season"]["appearances"], 0);

    let plain = league.card(player_named(pool, "Jogador A3-11").await).await;
    assert!(plain["base"]["details"].is_null());
    let prospect: Uuid = sqlx::query_scalar(
        "SELECT id FROM players WHERE catalog_player_id IS NULL AND club_id IS NOT NULL LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("an academy player");
    let academy = league.card(prospect).await;
    assert!(academy["base"].is_null());
    assert_eq!(academy["academy"], true);

    let (missing, _) = league
        .status(&format!(
            "/v1/leagues/{}/players/{}",
            league.id,
            Uuid::nil()
        ))
        .await;
    assert_eq!(missing, StatusCode::NOT_FOUND);
    league.db.finish().await;
}

#[tokio::test]
async fn scorers_and_season_numbers_come_from_the_match_reports() {
    let league = league().await;
    let pool = &league.db.pool;
    let path = format!("/v1/leagues/{}/scorers", league.id);
    let empty = league.get(&path).await;
    assert_eq!(empty["season"]["number"], 1);
    assert_eq!(empty["scorers"], json!([]));

    matchdays::run_due(pool, at(SECOND_NIGHT))
        .await
        .expect("two matchdays");
    let table = league.get(&path).await;
    let scorers = table["scorers"].as_array().expect("scorers");
    assert!(!scorers.is_empty() && scorers.len() <= 20);
    let goals: Vec<i64> = scorers
        .iter()
        .map(|scorer| scorer["goals"].as_i64().expect("goals"))
        .collect();
    assert!(goals.windows(2).all(|pair| pair[0] >= pair[1]));
    for scorer in scorers {
        let player: Uuid = scorer["player"]["id"]
            .as_str()
            .and_then(|raw| raw.parse().ok())
            .expect("player id");
        let (goals, assists) = contributions(pool, player).await;
        assert_eq!(scorer["goals"], goals);
        assert_eq!(scorer["assists"], assists);
        let card = league.card(player).await;
        assert_eq!(card["season"]["goals"], scorer["goals"]);
        assert_eq!(card["season"]["assists"], scorer["assists"]);
        assert!(
            card["season"]["appearances"]
                .as_i64()
                .is_some_and(|games| games >= 1)
        );
        assert!(
            card["season"]["starts"]
                .as_i64()
                .is_some_and(|starts| starts <= 2)
        );
    }
    let second = league.get(&format!("{path}?division=2")).await;
    assert!(
        second["scorers"]
            .as_array()
            .expect("scorers")
            .iter()
            .all(|scorer| scorer["club"]["id"] != scorers[0]["club"]["id"])
    );
    let cup = league.get(&format!("{path}?competition=cup")).await;
    assert_eq!(cup["scorers"], json!([]));
    for (query, status) in [
        ("competition=friendly", StatusCode::UNPROCESSABLE_ENTITY),
        (
            "competition=cup&division=2",
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        ("division=3", StatusCode::UNPROCESSABLE_ENTITY),
        ("season=2", StatusCode::NOT_FOUND),
    ] {
        let (code, _) = league.status(&format!("{path}?{query}")).await;
        assert_eq!(code, status, "{query}");
    }
    league.db.finish().await;
}
