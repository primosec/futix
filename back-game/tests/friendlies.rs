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

use common::{Reply, SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";
const THURSDAY: &str = "2026-11-05T13:00:00Z";
const DEBUT: &str = "2026-11-09T03:00:30Z";
const MONDAY: &str = "2026-11-09T13:00:00Z";

struct League {
    db: TestDb,
    owner: String,
    coach: String,
    rival: String,
    id: String,
    mine: String,
    theirs: String,
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

impl League {
    fn app(&self, now: &str) -> Router {
        self.db.app_at(at(now))
    }

    async fn club(&self, name: &str) -> String {
        let reply = send(
            &self.app(WEDNESDAY),
            Method::GET,
            &format!("/v1/leagues/{}/clubs", self.id),
            Some(&self.owner),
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

    async fn friendly(&self, now: &str, session: &str, opponent: Value) -> Reply {
        send(
            &self.app(now),
            Method::POST,
            &format!("/v1/leagues/{}/friendlies", self.id),
            Some(session),
            Some(json!({"opponent_id": opponent})),
        )
        .await
    }

    async fn friendlies(&self, session: &str) -> Vec<Value> {
        let reply = send(
            &self.app(WEDNESDAY),
            Method::GET,
            &format!("/v1/leagues/{}/friendlies", self.id),
            Some(session),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body["friendlies"]
            .as_array()
            .expect("friendlies")
            .clone()
    }

    async fn lineup(&self, session: &str, club: &str) -> Value {
        let reply = send(
            &self.app(WEDNESDAY),
            Method::GET,
            &format!("/v1/leagues/{}/clubs/{club}/lineup", self.id),
            Some(session),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body
    }

    async fn start(&self) {
        let started = send(
            &self.app(WEDNESDAY),
            Method::POST,
            &format!("/v1/leagues/{}/preparation", self.id),
            Some(&self.owner),
            None,
        )
        .await;
        assert_eq!(started.status, StatusCode::OK, "{}", started.body);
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
    let code = created.body["code"].as_str().expect("code").to_owned();
    let coach = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;
    let rival = signed_up(&db, &app, "rival@exemplo.com", Role::Player).await;
    let mut league = League {
        db,
        owner,
        coach,
        rival,
        id,
        mine: String::new(),
        theirs: String::new(),
    };
    league.mine = league.club("A 03").await;
    league.theirs = league.club("A 05").await;
    for (session, club) in [
        (&league.coach, &league.mine),
        (&league.rival, &league.theirs),
    ] {
        send(
            &app,
            Method::POST,
            "/v1/leagues/join",
            Some(session),
            Some(json!({"code": code})),
        )
        .await;
        let claimed = send(
            &app,
            Method::POST,
            &format!("/v1/leagues/{}/clubs/{club}/claim", league.id),
            Some(session),
            None,
        )
        .await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    }
    league
}

async fn players(pool: &PgPool) -> Vec<(Uuid, i16, i16, i32, i16, i16)> {
    sqlx::query_as(
        r"
        SELECT id, condition, injured_for, xp, idle_matches,
               velocidade + finalizacao + passe + drible + defesa + fisico + goleiro
        FROM players ORDER BY id
        ",
    )
    .fetch_all(pool)
    .await
    .expect("players")
}

fn goals_of(played: &Value, side: &str) -> usize {
    played["goals"]
        .as_array()
        .expect("goals")
        .iter()
        .filter(|goal| goal["side"] == side)
        .count()
}

#[tokio::test]
async fn a_friendly_is_played_at_once_and_leaves_no_trace() {
    let league = league().await;
    let ai_club = league.club("A 01").await;
    let early = league
        .friendly(WEDNESDAY, &league.coach, json!(ai_club))
        .await;
    assert_eq!(early.status, StatusCode::CONFLICT);
    assert_eq!(early.body["code"], "friendlies_closed");
    league.start().await;

    let suggested = league.lineup(&league.coach, &league.mine).await;
    assert_eq!(suggested["saved"], false);
    let before = players(&league.db.pool).await;
    let played = league
        .friendly(WEDNESDAY, &league.coach, json!(ai_club))
        .await;
    assert_eq!(played.status, StatusCode::OK, "{}", played.body);
    let friendly = &played.body["friendly"];
    assert_eq!(friendly["home"]["club"]["name"], "A 03");
    assert_eq!(friendly["away"]["club"]["name"], "A 01");
    assert_eq!(friendly["home"]["formation"], suggested["formation"]);
    assert_eq!(friendly["home"]["tactic"], suggested["tactic"]);
    assert_eq!(friendly["away"]["formation"], "4-3-3");
    assert_eq!(friendly["played_at"], WEDNESDAY);
    assert_eq!(friendly["home"]["goals"], goals_of(&played.body, "home"));
    assert_eq!(friendly["away"]["goals"], goals_of(&played.body, "away"));
    let possession = played.body["home_stats"]["possession_percent"]
        .as_u64()
        .expect("possession")
        + played.body["away_stats"]["possession_percent"]
            .as_u64()
            .expect("possession");
    assert_eq!(possession, 100);
    assert!(
        played.body["goals"]
            .as_array()
            .expect("goals")
            .iter()
            .all(|goal| goal["scorer"]["name"]
                .as_str()
                .is_some_and(|name| !name.is_empty()))
    );

    assert_eq!(players(&league.db.pool).await, before);
    let played_matches: i64 =
        sqlx::query_scalar("SELECT count(*) FROM matches WHERE played_at IS NOT NULL")
            .fetch_one(&league.db.pool)
            .await
            .expect("matches");
    assert_eq!(played_matches, 0);
    let match_income: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ledger_entries WHERE kind IN ('tickets', 'sponsorship')",
    )
    .fetch_one(&league.db.pool)
    .await
    .expect("ledger");
    assert_eq!(match_income, 0);

    let again = league
        .friendly(WEDNESDAY, &league.coach, json!(league.theirs))
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.body["code"], "friendly_already_played");
    let listed = league.friendlies(&league.coach).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], friendly["id"]);
    assert_eq!(listed[0]["home"]["goals"], friendly["home"]["goals"]);
    league.db.finish().await;
}

#[tokio::test]
async fn friendlies_follow_the_saved_lineups_once_a_day_until_the_debut() {
    let league = league().await;
    league.start().await;

    for (opponent, status) in [
        (json!(league.mine), StatusCode::UNPROCESSABLE_ENTITY),
        (json!(Uuid::nil()), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let refused = league.friendly(WEDNESDAY, &league.coach, opponent).await;
        assert_eq!(refused.status, status);
        assert_eq!(refused.body["code"], "invalid_opponent");
    }
    let malformed = league
        .friendly(WEDNESDAY, &league.coach, json!("not-an-id"))
        .await;
    assert_eq!(malformed.status, StatusCode::UNPROCESSABLE_ENTITY);
    let outsider = league
        .friendly(WEDNESDAY, &league.owner, json!(league.mine))
        .await;
    assert_eq!(outsider.status, StatusCode::FORBIDDEN);
    assert_eq!(league.friendlies(&league.owner).await, Vec::<Value>::new());

    let mut saved = league.lineup(&league.rival, &league.theirs).await;
    saved["tactic"] = json!("ataque-total");
    let body = json!({
        "formation": saved["formation"],
        "tactic": saved["tactic"],
        "starters": saved["starters"],
        "bench": saved["bench"],
    });
    let stored = send(
        &league.app(WEDNESDAY),
        Method::PUT,
        &format!("/v1/leagues/{}/clubs/{}/lineup", league.id, league.theirs),
        Some(&league.rival),
        Some(body),
    )
    .await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);

    let played = league
        .friendly(WEDNESDAY, &league.coach, json!(league.theirs))
        .await;
    assert_eq!(played.status, StatusCode::OK, "{}", played.body);
    assert_eq!(played.body["friendly"]["away"]["tactic"], "ataque-total");
    let received = league.friendlies(&league.rival).await;
    assert_eq!(received.len(), 1);
    assert_eq!(received[0]["away"]["club"]["name"], "A 05");

    let next_day = league
        .friendly(THURSDAY, &league.coach, json!(league.theirs))
        .await;
    assert_eq!(next_day.status, StatusCode::OK, "{}", next_day.body);
    let rival_day = league
        .friendly(THURSDAY, &league.rival, json!(league.mine))
        .await;
    assert_eq!(rival_day.status, StatusCode::OK, "{}", rival_day.body);
    assert_eq!(rival_day.body["friendly"]["home"]["tactic"], "ataque-total");
    assert_eq!(league.friendlies(&league.coach).await.len(), 3);

    matchdays::run_due(&league.db.pool, at(DEBUT))
        .await
        .expect("debut");
    let closed = league
        .friendly(MONDAY, &league.coach, json!(league.theirs))
        .await;
    assert_eq!(closed.status, StatusCode::CONFLICT);
    assert_eq!(closed.body["code"], "friendlies_closed");
    league.db.finish().await;
}
