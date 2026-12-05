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

use common::{Reply, SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";

struct Setup {
    db: TestDb,
    owner: String,
    coach: String,
    league: String,
    club: String,
    rival: String,
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

fn app(db: &TestDb, now: &str) -> Router {
    db.app_at(at(now))
}

async fn club_id(app: &Router, session: &str, league: &str, name: &str) -> String {
    let reply = send(
        app,
        Method::GET,
        &format!("/v1/leagues/{league}/clubs"),
        Some(session),
        None,
    )
    .await;
    reply.body["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|club| club["name"] == name)
        .and_then(|club| club["id"].as_str())
        .expect("club")
        .to_owned()
}

async fn setup() -> Setup {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = app(&db, WEDNESDAY);
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let created = send(
        &app,
        Method::POST,
        "/v1/leagues",
        Some(&owner),
        Some(json!({"name": "Liga Teste", "mode": "base", "source_league": SEEDED_LEAGUE})),
    )
    .await;
    let league = created.body["id"].as_str().expect("id").to_owned();
    let code = created.body["code"].as_str().expect("code").to_owned();
    let coach = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;
    send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&coach),
        Some(json!({"code": code})),
    )
    .await;
    let club = club_id(&app, &coach, &league, "A 05").await;
    let rival = club_id(&app, &coach, &league, "A 06").await;
    let claimed = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{league}/clubs/{club}/claim"),
        Some(&coach),
        None,
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK);
    Setup {
        db,
        owner,
        coach,
        league,
        club,
        rival,
    }
}

impl Setup {
    fn lineup_path(&self, club: &str) -> String {
        format!("/v1/leagues/{}/clubs/{club}/lineup", self.league)
    }

    async fn start(&self) {
        let started = send(
            &app(&self.db, WEDNESDAY),
            Method::POST,
            &format!("/v1/leagues/{}/preparation", self.league),
            Some(&self.owner),
            None,
        )
        .await;
        assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    }

    async fn squad(&self, club: &str) -> Vec<String> {
        let reply = send(
            &app(&self.db, WEDNESDAY),
            Method::GET,
            &format!("/v1/leagues/{}/clubs/{club}/players", self.league),
            Some(&self.coach),
            None,
        )
        .await;
        reply.body["players"]
            .as_array()
            .expect("players")
            .iter()
            .filter_map(|player| player["id"].as_str().map(str::to_owned))
            .collect()
    }

    async fn save(&self, now: &str, body: Value) -> Reply {
        send(
            &app(&self.db, now),
            Method::PUT,
            &self.lineup_path(&self.club),
            Some(&self.coach),
            Some(body),
        )
        .await
    }

    async fn suggested(&self) -> Value {
        let reply = send(
            &app(&self.db, WEDNESDAY),
            Method::GET,
            &self.lineup_path(&self.club),
            Some(&self.coach),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body
    }
}

async fn seen(pool: &PgPool, email: &str, when: &str) {
    sqlx::query("UPDATE users SET last_seen_at = $2 WHERE email = $1")
        .bind(email)
        .bind(at(when))
        .execute(pool)
        .await
        .expect("set the last visit");
}

async fn picked_by(pool: &PgPool, club: &str, round: i16) -> (String, String, Vec<String>) {
    let (picked_by, tactic, starters): (String, String, Vec<uuid::Uuid>) = sqlx::query_as(
        r"
        SELECT ml.picked_by, ml.tactic, ml.starters
        FROM match_lineups ml
        JOIN matches m ON m.id = ml.match_id
        WHERE ml.club_id = $1::uuid AND m.round = $2 AND m.competition = 'league'
        ",
    )
    .bind(club)
    .bind(round)
    .fetch_one(pool)
    .await
    .expect("the lineup of the match");
    (
        picked_by,
        tactic,
        starters.iter().map(ToString::to_string).collect(),
    )
}

#[tokio::test]
async fn the_coach_saves_a_lineup_that_others_only_see_in_the_preparation() {
    let setup = setup().await;
    let suggestion = setup.suggested().await;
    assert_eq!(suggestion["saved"], false);
    assert_eq!(suggestion["formation"], "4-3-3");
    assert_eq!(suggestion["starters"].as_array().map(Vec::len), Some(11));
    let registered: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen_at FROM users WHERE email = 'tecnico@exemplo.com'")
            .fetch_one(&setup.db.pool)
            .await
            .expect("last visit");
    assert!(registered.is_some());

    let squad = setup.squad(&setup.club).await;
    let starters: Vec<&String> = squad.iter().take(11).collect();
    let bench: Vec<&String> = squad.iter().skip(11).take(3).collect();
    let lineup = json!({
        "formation": "4-4-2",
        "tactic": "retranca",
        "starters": starters,
        "bench": bench,
        "fatigue_threshold": 60,
    });
    let early = setup.save(WEDNESDAY, lineup.clone()).await;
    assert_eq!(early.body["code"], "league_in_setup");
    setup.start().await;

    let saved = setup.save(WEDNESDAY, lineup.clone()).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    assert_eq!(saved.body["saved"], true);
    assert_eq!(saved.body["tactic"], "retranca");
    assert_eq!(saved.body["starters"], json!(starters));
    let open = send(
        &app(&setup.db, WEDNESDAY),
        Method::GET,
        &setup.lineup_path(&setup.club),
        Some(&setup.owner),
        None,
    )
    .await;
    assert_eq!(open.status, StatusCode::OK);
    assert_eq!(open.body["formation"], "4-4-2");

    let stranger = setup.squad(&setup.rival).await;
    let mut ten = starters.clone();
    ten.pop();
    let mut repeated = starters.clone();
    repeated[10] = starters[0];
    let mut foreign = starters.clone();
    foreign[10] = stranger.first().expect("a rival player");
    for (change, code) in [
        (json!({"formation": "4-4-4"}), "invalid_formation"),
        (json!({"tactic": "chutao"}), "invalid_tactic"),
        (json!({"starters": ten}), "invalid_lineup"),
        (json!({"starters": repeated}), "invalid_lineup"),
        (json!({"starters": foreign}), "player_not_in_club"),
        (
            json!({"fatigue_threshold": 90}),
            "invalid_fatigue_threshold",
        ),
    ] {
        let mut body = lineup.clone();
        if let (Some(target), Some(fields)) = (body.as_object_mut(), change.as_object()) {
            for (key, value) in fields {
                target.insert(key.clone(), value.clone());
            }
        }
        let refused = setup.save(WEDNESDAY, body).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY, "{code}");
        assert_eq!(refused.body["code"], code);
    }
    let not_mine = send(
        &app(&setup.db, WEDNESDAY),
        Method::PUT,
        &setup.lineup_path(&setup.rival),
        Some(&setup.coach),
        Some(lineup),
    )
    .await;
    assert_eq!(not_mine.status, StatusCode::FORBIDDEN);
    setup.db.finish().await;
}

#[tokio::test]
async fn the_lineup_locks_at_seven_and_the_ai_takes_over_after_three_days_away() {
    let setup = setup().await;
    setup.start().await;
    let squad = setup.squad(&setup.club).await;
    let starters: Vec<String> = squad.iter().rev().take(11).cloned().collect();
    let lineup = json!({"formation": "4-4-2", "tactic": "retranca", "starters": starters});
    assert_eq!(
        setup.save(WEDNESDAY, lineup.clone()).await.status,
        StatusCode::OK
    );

    let pool = &setup.db.pool;
    matchdays::run_due(pool, at("2026-11-09T03:01:00Z"))
        .await
        .expect("season start");
    let discarded = send(
        &app(&setup.db, "2026-11-09T12:00:00Z"),
        Method::GET,
        &setup.lineup_path(&setup.club),
        Some(&setup.coach),
        None,
    )
    .await;
    assert_eq!(discarded.status, StatusCode::OK);
    assert_eq!(discarded.body["saved"], false);
    let locked = setup.save("2026-11-09T22:30:00Z", lineup.clone()).await;
    assert_eq!(locked.status, StatusCode::CONFLICT);
    assert_eq!(locked.body["code"], "lineup_locked");
    assert_eq!(
        setup
            .save("2026-11-09T21:59:00Z", lineup.clone())
            .await
            .status,
        StatusCode::OK
    );
    let hidden = send(
        &app(&setup.db, "2026-11-09T21:59:00Z"),
        Method::GET,
        &setup.lineup_path(&setup.club),
        Some(&setup.owner),
        None,
    )
    .await;
    assert_eq!(hidden.status, StatusCode::FORBIDDEN);

    seen(pool, "tecnico@exemplo.com", "2026-11-09T12:00:00Z").await;
    matchdays::run_due(pool, at("2026-11-09T23:00:00Z"))
        .await
        .expect("first round");
    let (who, tactic, played) = picked_by(pool, &setup.club, 1).await;
    assert_eq!((who.as_str(), tactic.as_str()), ("coach", "retranca"));
    assert_eq!(played, starters);
    assert_eq!(picked_by(pool, &setup.rival, 1).await.0, "ai");
    assert_eq!(
        setup.save("2026-11-10T00:00:00Z", lineup).await.status,
        StatusCode::OK
    );

    seen(pool, "tecnico@exemplo.com", "2026-11-06T12:00:00Z").await;
    matchdays::run_due(pool, at("2026-11-10T23:00:00Z"))
        .await
        .expect("second round");
    assert_eq!(picked_by(pool, &setup.club, 2).await.0, "ai");
    setup.db.finish().await;
}
