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
    services::auction::{self, AuctionTick},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use common::{
    FakeLeague, Reply, SEEDED_LEAGUE, TestDb, database, grow_squad, seed_catalog, seed_league,
    send, signed_up,
};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";
const SATURDAY_MIDNIGHT: &str = "2026-11-07T03:00:30Z";
const SUNDAY_MIDNIGHT: &str = "2026-11-08T03:00:30Z";

struct League {
    db: TestDb,
    app: Router,
    coach: String,
    id: String,
    club: String,
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

async fn foreign_market(db: &TestDb) {
    for (prefix, base, first_id) in [("S", 90, 700_000), ("G", 80, 710_000), ("Q", 72, 720_000)] {
        seed_league(
            &db.pool,
            &FakeLeague {
                league: "Serie A Enilive",
                prefix,
                teams: 4,
                base,
                squad: 16,
                first_id,
            },
        )
        .await;
    }
}

async fn prepared(club_name: &str) -> League {
    let db = database().await;
    seed_catalog(&db.pool).await;
    foreign_market(&db).await;
    grow_squad(&db.pool, "A 10", 950_000).await;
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
    let club = clubs.body["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|club| club["name"] == club_name)
        .and_then(|club| club["id"].as_str())
        .expect("the club")
        .to_owned();
    let claimed = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{id}/clubs/{club}/claim"),
        Some(&coach),
        None,
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK);
    sqlx::query("UPDATE users SET last_seen_at = '2026-11-07T02:00:00Z' WHERE email = 'tecnico@exemplo.com'")
        .execute(&db.pool)
        .await
        .expect("the coach is around during the simulated week");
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
        coach,
        id,
        club,
    }
}

impl League {
    async fn tick(&self, now: &str) -> AuctionTick {
        auction::run_due(&self.db.pool, at(now))
            .await
            .expect("auction tick")
    }

    async fn lots(&self) -> Vec<Value> {
        let reply = send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/auction", self.id),
            Some(&self.coach),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body["lots"].as_array().cloned().expect("lots")
    }

    async fn bid(&self, lot: &str, amount: i64) -> Reply {
        send(
            &self.app,
            Method::POST,
            &format!("/v1/leagues/{}/auction/lots/{lot}/bids", self.id),
            Some(&self.coach),
            Some(json!({ "amount": amount })),
        )
        .await
    }

    async fn finances(&self) -> Value {
        send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/clubs/{}/finances", self.id, self.club),
            Some(&self.coach),
            None,
        )
        .await
        .body
    }

    async fn squad_size(&self) -> usize {
        send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/clubs/{}/players", self.id, self.club),
            Some(&self.coach),
            None,
        )
        .await
        .body["players"]
            .as_array()
            .map_or(0, Vec::len)
    }
}

fn id(lot: &Value) -> String {
    lot["id"].as_str().expect("lot id").to_owned()
}

#[tokio::test]
async fn each_day_opens_its_lots_once_and_the_ai_bids_up_to_its_ceiling() {
    let league = prepared("A 05").await;
    assert_eq!(
        league.tick(WEDNESDAY).await,
        AuctionTick {
            lots_opened: 1,
            lots_closed: 0,
            offers_expired: 0,
            offers_answered: 0,
        }
    );
    assert!(league.tick("2026-11-04T20:00:00Z").await.is_idle());
    let lots = league.lots().await;
    assert_eq!(lots.len(), 1);
    let lot = lots.first().expect("a lot");
    assert_eq!(lot["status"], "open");
    assert_eq!(lot["origin"], "foreign");
    assert_eq!(lot["closes_at"], "2026-11-05T03:00:00Z");
    let overall = lot["player"]["overall"].as_u64().expect("overall");
    assert!((75..=85).contains(&overall), "{overall}");
    if let Some(amount) = lot["leader_amount"].as_i64() {
        assert!(amount >= lot["starting_bid"].as_i64().expect("starting bid"));
        assert_eq!(
            lot["minimum_bid"].as_i64(),
            Some(amount + lot["increment"].as_i64().expect("increment"))
        );
    }

    let saturday = league.tick("2026-11-07T03:00:30Z").await;
    assert_eq!(saturday.lots_opened, 10);
    let sunday_after_the_window = league.tick("2026-12-21T12:00:00Z").await;
    assert_eq!(sunday_after_the_window.lots_opened, 0);
    league.db.finish().await;
}

#[tokio::test]
async fn a_coach_bid_holds_the_money_and_the_player_joins_at_midnight() {
    let league = prepared("B 02").await;
    assert_eq!(league.tick(SATURDAY_MIDNIGHT).await.lots_opened, 10);
    let lot = league
        .lots()
        .await
        .into_iter()
        .min_by_key(|row| row["minimum_bid"].as_i64())
        .expect("a lot");
    let lot_id = id(&lot);
    let low = league.bid(&lot_id, 1).await;
    assert_eq!(low.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(low.body["code"], "bid_too_low");

    let before = league.finances().await;
    let budget = before["balance"].as_i64().expect("balance");
    let offer = budget - 100_000;
    let starting = lot["starting_bid"].as_i64().expect("starting bid");
    assert!(offer > starting * 2, "{offer} against {starting}");
    let placed = league.bid(&lot_id, offer).await;
    assert_eq!(placed.status, StatusCode::OK, "{}", placed.body);
    assert_eq!(placed.body["leader"]["id"], league.club.as_str());
    assert_eq!(placed.body["leader_amount"], offer);
    let held = league.finances().await;
    assert_eq!(held["locked"], offer);
    assert_eq!(held["available"], 100_000);
    assert_eq!(
        league.bid(&lot_id, offer + 500_000).await.body["code"],
        "already_leading"
    );

    let squad = league.squad_size().await;
    let midnight = league.tick(SUNDAY_MIDNIGHT).await;
    assert_eq!(midnight.lots_closed, 10);
    assert_eq!(league.squad_size().await, squad + 1);
    let paid = league.finances().await;
    assert_eq!(paid["balance"], budget - offer);
    assert_eq!(paid["locked"], 0);
    assert_eq!(paid["season_totals"]["purchases"], -offer);
    let closed = league
        .lots()
        .await
        .into_iter()
        .find(|row| row["id"] == lot_id.as_str())
        .expect("the closed lot");
    assert_eq!(closed["status"], "sold");

    let next = league
        .lots()
        .await
        .into_iter()
        .find(|row| row["status"] == "open")
        .expect("a sunday lot");
    let poor = league
        .bid(&id(&next), next["minimum_bid"].as_i64().expect("minimum"))
        .await;
    assert_eq!(poor.body["code"], "insufficient_funds");
    assert_eq!(league.bid(&lot_id, offer).await.body["code"], "lot_closed");
    league.db.finish().await;
}

#[tokio::test]
async fn second_division_and_full_squads_cannot_bid() {
    let league = prepared("B 03").await;
    league.tick(WEDNESDAY).await;
    let lot = league.lots().await.first().cloned().expect("a lot");
    let refused = league
        .bid(&id(&lot), lot["minimum_bid"].as_i64().expect("minimum"))
        .await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["code"], "base_players_only");
    league.db.finish().await;
}

#[tokio::test]
async fn a_full_squad_cannot_bid_until_it_releases_someone() {
    let league = prepared("A 10").await;
    league.tick(WEDNESDAY).await;
    let lot = league.lots().await.first().cloned().expect("a lot");
    let minimum = lot["minimum_bid"].as_i64().expect("minimum");
    assert_eq!(league.squad_size().await, 31);
    assert_eq!(
        league.bid(&id(&lot), minimum).await.body["code"],
        "squad_full"
    );
    league.db.finish().await;
}
