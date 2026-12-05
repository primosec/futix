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
use uuid::Uuid;

use common::{SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";
const SEASON_START: &str = "2026-11-09T03:30:00Z";
const FIRST_NIGHT: &str = "2026-11-09T23:30:00Z";
const SECOND_NIGHT: &str = "2026-11-10T23:30:00Z";

struct League {
    db: TestDb,
    app: Router,
    owner: String,
    coach: String,
    id: String,
    mine: String,
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

impl League {
    async fn get(&self, session: &str, path: &str) -> Value {
        let reply = send(&self.app, Method::GET, path, Some(session), None).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}: {}", reply.body);
        reply.body
    }

    async fn matches_of(&self, club: &str) -> Vec<Value> {
        self.get(
            &self.coach,
            &format!("/v1/leagues/{}/matches?club_id={club}", self.id),
        )
        .await["matches"]
            .as_array()
            .expect("matches")
            .clone()
    }

    async fn detail(&self, session: &str, game: &Value) -> Value {
        let id = game["id"].as_str().expect("match id");
        self.get(session, &format!("/v1/leagues/{}/matches/{id}", self.id))
            .await
    }

    async fn play(&self, now: &str) {
        matchdays::run_due(&self.db.pool, at(now))
            .await
            .expect("matchday");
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
    send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&coach),
        Some(json!({"code": code})),
    )
    .await;
    let clubs = send(
        &app,
        Method::GET,
        &format!("/v1/leagues/{id}/clubs"),
        Some(&coach),
        None,
    )
    .await;
    let mine = clubs.body["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|club| club["name"] == "A 03")
        .and_then(|club| club["id"].as_str())
        .expect("club A 03")
        .to_owned();
    send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{id}/clubs/{mine}/claim"),
        Some(&coach),
        None,
    )
    .await;
    let started = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{id}/preparation"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    League {
        db,
        app,
        owner,
        coach,
        id,
        mine,
    }
}

fn played(matches: &[Value]) -> Vec<Value> {
    matches
        .iter()
        .filter(|game| !game["score"].is_null())
        .cloned()
        .collect()
}

fn rival_of(game: &Value, mine: &str) -> String {
    let side = if game["home"]["id"] == mine {
        "away"
    } else {
        "home"
    };
    game[side]["id"].as_str().expect("rival").to_owned()
}

fn check_report(detail: &Value) {
    let game = &detail["match"];
    let stats = &detail["stats"];
    for side in ["home", "away"] {
        let goals = detail["events"]
            .as_array()
            .expect("events")
            .iter()
            .filter(|event| event["kind"] == "goal" && event["side"] == side)
            .count();
        assert_eq!(game["score"][format!("{side}_goals")], goals);
        assert_eq!(stats[side]["goals"], goals);
    }
    let possession = stats["home"]["possession_percent"]
        .as_u64()
        .expect("possession")
        + stats["away"]["possession_percent"]
            .as_u64()
            .expect("possession");
    assert_eq!(possession, 100);
    for event in detail["events"].as_array().expect("events") {
        assert!(
            event["player"]["name"]
                .as_str()
                .is_some_and(|name| !name.is_empty())
        );
        let kind = event["kind"].as_str().expect("kind");
        assert!(["goal", "injury", "substitution"].contains(&kind), "{kind}");
        if kind == "substitution" {
            assert!(event["replacement"]["id"].is_string());
            assert!(event["reason"].is_string());
        } else {
            assert!(event["replacement"].is_null());
        }
        if kind == "injury" {
            assert!(event["matches_out"].as_u64().is_some_and(|out| out >= 1));
        }
    }
}

#[tokio::test]
async fn a_played_match_keeps_its_report_and_rivals_see_only_the_latest_lineup() {
    let league = league().await;
    let fixtures = league.matches_of(&league.mine).await;
    let upcoming = fixtures.first().expect("a fixture");
    let before = league.detail(&league.owner, upcoming).await;
    assert!(before["stats"].is_null());
    assert_eq!(before["events"], json!([]));
    assert!(before["home_lineup"].is_null() && before["away_lineup"].is_null());

    league.play(FIRST_NIGHT).await;
    let first = played(&league.matches_of(&league.mine).await)
        .first()
        .cloned()
        .expect("the first match");
    let rival = rival_of(&first, &league.mine);
    for session in [&league.coach, &league.owner] {
        let detail = league.detail(session, &first).await;
        check_report(&detail);
        assert_eq!(
            detail["home_lineup"]["starters"].as_array().map(Vec::len),
            Some(11)
        );
        assert_eq!(
            detail["away_lineup"]["starters"].as_array().map(Vec::len),
            Some(11)
        );
        assert_eq!(detail["home_lineup"]["picked_by"], "ai");
        assert!(
            detail["home_lineup"]["starters"]
                .as_array()
                .expect("starters")
                .iter()
                .all(|player| player["name"].as_str().is_some_and(|name| !name.is_empty()))
        );
    }
    let study = league
        .get(
            &league.coach,
            &format!("/v1/leagues/{}/clubs/{rival}/last-match", league.id),
        )
        .await;
    assert_eq!(study["last_match"]["match"]["id"], first["id"]);

    league.play(SECOND_NIGHT).await;
    let old = league.detail(&league.owner, &first).await;
    check_report(&old);
    assert!(old["home_lineup"].is_null() && old["away_lineup"].is_null());
    let own = league.detail(&league.coach, &first).await;
    let (own_side, rival_side) = if first["home"]["id"] == league.mine.as_str() {
        ("home_lineup", "away_lineup")
    } else {
        ("away_lineup", "home_lineup")
    };
    assert_eq!(own[own_side]["club_id"], league.mine.as_str());
    assert!(own[rival_side].is_null());

    let latest = league
        .get(
            &league.coach,
            &format!("/v1/leagues/{}/clubs/{rival}/last-match", league.id),
        )
        .await;
    assert_ne!(latest["last_match"]["match"]["id"], first["id"]);
    let rival_lineup = if latest["last_match"]["match"]["home"]["id"] == rival.as_str() {
        &latest["last_match"]["home_lineup"]
    } else {
        &latest["last_match"]["away_lineup"]
    };
    assert_eq!(rival_lineup["club_id"], rival.as_str());

    let missing = send(
        &league.app,
        Method::GET,
        &format!("/v1/leagues/{}/matches/{}", league.id, Uuid::nil()),
        Some(&league.coach),
        None,
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM match_events")
        .fetch_one(&league.db.pool)
        .await
        .expect("events");
    assert!(stored > 0);
    league.db.finish().await;
}

#[tokio::test]
async fn a_club_without_a_played_match_has_nothing_to_study() {
    let league = league().await;
    let study = league
        .get(
            &league.owner,
            &format!("/v1/leagues/{}/clubs/{}/last-match", league.id, league.mine),
        )
        .await;
    assert_eq!(study["last_match"], Value::Null);
    let unknown = send(
        &league.app,
        Method::GET,
        &format!("/v1/leagues/{}/clubs/{}/last-match", league.id, Uuid::nil()),
        Some(&league.owner),
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    league.db.finish().await;
}

#[tokio::test]
async fn saved_orders_run_in_the_match_and_their_tactic_follows_the_study_rule() {
    let league = league().await;
    league.play(SEASON_START).await;
    let lineup_path = format!("/v1/leagues/{}/clubs/{}/lineup", league.id, league.mine);
    let suggested = league.get(&league.coach, &lineup_path).await;
    let striker = suggested["starters"][10].clone();
    let reserve = suggested["bench"]
        .as_array()
        .and_then(|bench| bench.last())
        .cloned()
        .expect("a reserve");
    let lineup = |orders: Value| {
        json!({
            "formation": suggested["formation"],
            "tactic": "equilibrado",
            "starters": suggested["starters"],
            "bench": suggested["bench"],
            "orders": orders,
        })
    };
    let save = |body: Value| {
        send(
            &league.app,
            Method::PUT,
            &lineup_path,
            Some(&league.coach),
            Some(body),
        )
    };
    for orders in [
        json!([{"minute": 95, "score": "any", "tactic": "retranca"}]),
        json!([{"minute": 60, "score": "any"}]),
        json!([{"minute": 60, "score": "sempre", "tactic": "retranca"}]),
        json!([{"minute": 60, "score": "any", "off": reserve, "on": striker}]),
        json!([{"minute": 60, "score": "any", "off": striker}]),
        json!(
            (0..6)
                .map(|_| json!({"minute": 60, "score": "any", "tactic": "retranca"}))
                .collect::<Vec<_>>()
        ),
    ] {
        let refused = save(lineup(orders.clone())).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY, "{orders}");
        assert_eq!(refused.body["code"], "invalid_orders", "{orders}");
    }
    let orders = json!([
        {"minute": 60, "score": "any", "off": striker, "on": reserve, "tactic": "ataque-total"},
        {"minute": 85, "score": "losing", "tactic": "retranca"},
    ]);
    let saved = save(lineup(orders)).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    let stored = league.get(&league.coach, &lineup_path).await;
    assert_eq!(stored["orders"][0]["minute"], 60);
    assert_eq!(stored["orders"][0]["off"], striker);
    assert_eq!(stored["orders"][0]["tactic"], "ataque-total");
    assert_eq!(stored["orders"][1]["score"], "losing");
    assert!(stored["orders"][1]["off"].is_null());
    sqlx::query("UPDATE users SET last_seen_at = $1")
        .bind(at("2026-11-09T12:00:00Z"))
        .execute(&league.db.pool)
        .await
        .expect("the coach was here on the day of the match");

    league.play(FIRST_NIGHT).await;
    let first = played(&league.matches_of(&league.mine).await)
        .first()
        .cloned()
        .expect("the first match");
    let side = if first["home"]["id"] == league.mine.as_str() {
        "home"
    } else {
        "away"
    };
    let changed = |detail: &Value| {
        detail["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|event| {
                event["kind"] == "tactic_change"
                    && event["side"] == side
                    && event["minute"] == 60
                    && event["tactic"] == "ataque-total"
            })
    };
    let coach_view = league.detail(&league.coach, &first).await;
    assert!(changed(&coach_view));
    assert_eq!(coach_view[format!("{side}_lineup")]["picked_by"], "coach");
    assert!(changed(&league.detail(&league.owner, &first).await));

    league.play(SECOND_NIGHT).await;
    assert!(!changed(&league.detail(&league.owner, &first).await));
    assert!(changed(&league.detail(&league.coach, &first).await));
    league.db.finish().await;
}
