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

use common::{Reply, SEEDED_LEAGUE, TestDb, database, grow_squad, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";
const A_DAY_LATER: &str = "2026-11-05T13:00:30Z";
const MONDAY_MIDNIGHT: &str = "2026-11-09T03:00:30Z";
const SELLER: &str = "A 10";
const BUYER: &str = "A 05";
const AI_CLUB: &str = "A 03";

struct Coach {
    session: String,
    club: String,
}

struct Market {
    db: TestDb,
    app: Router,
    id: String,
    code: String,
    seller: Coach,
    buyer: Coach,
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

async fn club_id(app: &Router, league: &str, session: &str, name: &str) -> String {
    let clubs = send(
        app,
        Method::GET,
        &format!("/v1/leagues/{league}/clubs"),
        Some(session),
        None,
    )
    .await;
    clubs.body["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|club| club["name"] == name)
        .and_then(|club| club["id"].as_str())
        .expect("the club")
        .to_owned()
}

async fn coach(
    db: &TestDb,
    app: &Router,
    league: &str,
    code: &str,
    email: &str,
    name: &str,
) -> Coach {
    let session = signed_up(db, app, email, Role::Player).await;
    send(
        app,
        Method::POST,
        "/v1/leagues/join",
        Some(&session),
        Some(json!({ "code": code })),
    )
    .await;
    let club = club_id(app, league, &session, name).await;
    let claimed = send(
        app,
        Method::POST,
        &format!("/v1/leagues/{league}/clubs/{club}/claim"),
        Some(&session),
        None,
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    Coach { session, club }
}

async fn market() -> Market {
    let db = database().await;
    seed_catalog(&db.pool).await;
    grow_squad(&db.pool, SELLER, 950_000).await;
    grow_squad(&db.pool, AI_CLUB, 960_000).await;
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
    let seller = coach(&db, &app, &id, &code, "vendedor@exemplo.com", SELLER).await;
    let buyer = coach(&db, &app, &id, &code, "comprador@exemplo.com", BUYER).await;
    sqlx::query("UPDATE users SET last_seen_at = '2026-11-07T02:00:00Z' WHERE email IN ('vendedor@exemplo.com', 'comprador@exemplo.com')")
        .execute(&db.pool)
        .await
        .expect("both coaches are around during the simulated week");
    let started = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{id}/preparation"),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    Market {
        db,
        app,
        id,
        code,
        seller,
        buyer,
    }
}

impl Market {
    async fn join(&self, email: &str, club: &str) -> Coach {
        coach(&self.db, &self.app, &self.id, &self.code, email, club).await
    }

    async fn tick(&self, now: &str) -> AuctionTick {
        auction::run_due(&self.db.pool, at(now))
            .await
            .expect("auction tick")
    }

    async fn squad(&self, session: &str, club: &str) -> Vec<Value> {
        let reply = send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/clubs/{club}/players", self.id),
            Some(session),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body["players"].as_array().cloned().expect("players")
    }

    async fn player(&self, club: &str, name: &str) -> String {
        self.squad(&self.seller.session, club)
            .await
            .iter()
            .find(|player| player["name"] == name)
            .and_then(|player| player["id"].as_str())
            .expect("the player")
            .to_owned()
    }

    async fn holds(&self, coach: &Coach, player: &str) -> bool {
        self.squad(&coach.session, &coach.club)
            .await
            .iter()
            .any(|row| row["id"] == player)
    }

    async fn finances(&self, coach: &Coach) -> Value {
        send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/clubs/{}/finances", self.id, coach.club),
            Some(&coach.session),
            None,
        )
        .await
        .body
    }

    async fn lots(&self) -> Vec<Value> {
        let reply = send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/auction", self.id),
            Some(&self.buyer.session),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body["lots"].as_array().cloned().expect("lots")
    }

    async fn sell(&self, coach: &Coach, club: &str, player: &str, body: Value) -> Reply {
        send(
            &self.app,
            Method::POST,
            &format!("/v1/leagues/{}/clubs/{club}/players/{player}/sale", self.id),
            Some(&coach.session),
            Some(body),
        )
        .await
    }

    async fn offer(&self, coach: &Coach, player: &str, amount: i64) -> Reply {
        send(
            &self.app,
            Method::POST,
            &format!("/v1/leagues/{}/offers", self.id),
            Some(&coach.session),
            Some(json!({ "player_id": player, "amount": amount })),
        )
        .await
    }

    async fn answer(&self, coach: &Coach, offer: &str, action: &str) -> Reply {
        send(
            &self.app,
            Method::POST,
            &format!("/v1/leagues/{}/offers/{offer}/{action}", self.id),
            Some(&coach.session),
            None,
        )
        .await
    }

    async fn offers(&self, coach: &Coach) -> Vec<Value> {
        let reply = send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/offers", self.id),
            Some(&coach.session),
            None,
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body["offers"].as_array().cloned().expect("offers")
    }
}

fn id(row: &Value) -> String {
    row["id"].as_str().expect("an id").to_owned()
}

#[tokio::test]
async fn a_player_nobody_bids_for_stays_at_the_club() {
    let market = market().await;
    let player = market.player(&market.seller.club, "Reserva A 10 2").await;
    let squad = market
        .squad(&market.seller.session, &market.seller.club)
        .await
        .len();

    let greedy = market
        .sell(
            &market.seller,
            &market.seller.club,
            &player,
            json!({ "asking_price": 9_000_000 }),
        )
        .await;
    assert_eq!(greedy.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(greedy.body["code"], "asking_price_too_high");
    sqlx::query("UPDATE clubs SET balance = 0 WHERE league_id = $1::uuid AND coach_id IS NULL")
        .bind(&market.id)
        .execute(&market.db.pool)
        .await
        .expect("the ai clubs have no money");
    let listed = market
        .sell(
            &market.seller,
            &market.seller.club,
            &player,
            json!({ "asking_price": 200_000 }),
        )
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(listed.body["seller"]["id"], market.seller.club.as_str());
    assert_eq!(listed.body["starting_bid"], 200_000);
    assert_eq!(listed.body["origin"], "domestic");
    assert_eq!(listed.body["status"], "open");
    assert_eq!(listed.body["closes_at"], "2026-11-05T13:00:00Z");
    assert!(listed.body["leader"].is_null());

    let again = market
        .sell(&market.seller, &market.seller.club, &player, json!({}))
        .await;
    assert_eq!(again.body["code"], "player_on_sale");
    let released = send(
        &market.app,
        Method::POST,
        &format!(
            "/v1/leagues/{}/clubs/{}/release",
            market.id, market.seller.club
        ),
        Some(&market.seller.session),
        Some(json!({ "players": [player] })),
    )
    .await;
    assert_eq!(released.body["code"], "player_on_sale");
    assert_eq!(
        market.offer(&market.buyer, &player, 100_000).await.body["code"],
        "player_on_sale"
    );

    let closed = market.tick(A_DAY_LATER).await;
    assert_eq!(closed.lots_closed, 1);
    let lot = market
        .lots()
        .await
        .into_iter()
        .find(|row| row["id"] == listed.body["id"])
        .expect("the sale lot");
    assert_eq!(lot["status"], "unsold");
    assert!(market.holds(&market.seller, &player).await);
    assert_eq!(
        market
            .squad(&market.seller.session, &market.seller.club)
            .await
            .len(),
        squad
    );
    market.db.finish().await;
}

#[tokio::test]
async fn a_sold_player_moves_at_closing_and_the_seller_is_paid() {
    let market = market().await;
    let player = market.player(&market.seller.club, "Reserva A 10 2").await;
    let forbidden = market
        .sell(&market.buyer, &market.seller.club, &player, json!({}))
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
    let foreign = market
        .sell(&market.buyer, &market.buyer.club, &player, json!({}))
        .await;
    assert_eq!(foreign.body["code"], "player_not_in_club");
    let negative = market
        .sell(
            &market.seller,
            &market.seller.club,
            &player,
            json!({ "asking_price": -1 }),
        )
        .await;
    assert_eq!(negative.status, StatusCode::UNPROCESSABLE_ENTITY);

    let listed = market
        .sell(&market.seller, &market.seller.club, &player, json!({}))
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(listed.body["starting_bid"], 90_000);
    let lot = id(&listed.body);
    let own = send(
        &market.app,
        Method::POST,
        &format!("/v1/leagues/{}/auction/lots/{lot}/bids", market.id),
        Some(&market.seller.session),
        Some(json!({ "amount": 90_000 })),
    )
    .await;
    assert_eq!(own.body["code"], "own_player");

    let amount = 900_000;
    let bid = send(
        &market.app,
        Method::POST,
        &format!("/v1/leagues/{}/auction/lots/{lot}/bids", market.id),
        Some(&market.buyer.session),
        Some(json!({ "amount": amount })),
    )
    .await;
    assert_eq!(bid.status, StatusCode::OK, "{}", bid.body);
    assert_eq!(bid.body["leader"]["id"], market.buyer.club.as_str());
    let seller_before = market.finances(&market.seller).await["balance"]
        .as_i64()
        .expect("balance");
    let buyer_before = market.finances(&market.buyer).await["balance"]
        .as_i64()
        .expect("balance");

    assert_eq!(market.tick(A_DAY_LATER).await.lots_closed, 1);
    assert!(market.holds(&market.buyer, &player).await);
    assert!(!market.holds(&market.seller, &player).await);
    let seller = market.finances(&market.seller).await;
    assert_eq!(seller["balance"], seller_before + amount);
    assert_eq!(seller["season_totals"]["sales"], amount);
    assert!(
        seller["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|entry| entry["kind"] == "sale" && entry["amount"] == amount)
    );
    let buyer = market.finances(&market.buyer).await;
    assert_eq!(buyer["balance"], buyer_before - amount);
    assert_eq!(buyer["locked"], 0);
    assert_eq!(buyer["season_totals"]["purchases"], -amount);
    market.db.finish().await;
}

#[tokio::test]
async fn an_accepted_offer_moves_the_player_and_the_money_at_once() {
    let market = market().await;
    let player = market.player(&market.seller.club, "Reserva A 10 7").await;
    let amount = 500_000;
    let made = market.offer(&market.buyer, &player, amount).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    assert_eq!(made.body["status"], "pending");
    assert_eq!(made.body["seller"]["id"], market.seller.club.as_str());
    assert_eq!(made.body["buyer"]["id"], market.buyer.club.as_str());
    assert_eq!(made.body["expires_at"], "2026-11-05T13:00:00Z");
    let offer = id(&made.body);
    assert_eq!(market.finances(&market.buyer).await["locked"], amount);
    assert_eq!(
        market.offer(&market.buyer, &player, amount + 1).await.body["code"],
        "offer_exists"
    );
    assert_eq!(
        market.offers(&market.seller).await.first().map(id),
        Some(offer.clone())
    );
    assert_eq!(
        market.answer(&market.buyer, &offer, "accept").await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        market.answer(&market.seller, &offer, "cancel").await.status,
        StatusCode::FORBIDDEN
    );
    let second_division = market.join("segunda@exemplo.com", "B 03").await;
    assert_eq!(
        market.offer(&second_division, &player, amount).await.body["code"],
        "base_players_only"
    );
    let rival = market.join("rival@exemplo.com", "A 07").await;
    let competing = id(&market.offer(&rival, &player, 450_000).await.body);
    assert_eq!(market.finances(&rival).await["locked"], 450_000);
    let seller_before = market.finances(&market.seller).await["balance"]
        .as_i64()
        .expect("balance");
    let buyer_before = market.finances(&market.buyer).await["balance"]
        .as_i64()
        .expect("balance");

    let accepted = market.answer(&market.seller, &offer, "accept").await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.body);
    assert_eq!(accepted.body["status"], "accepted");
    assert_eq!(accepted.body["decided_at"], "2026-11-04T13:00:00Z");
    assert!(market.holds(&market.buyer, &player).await);
    assert!(!market.holds(&market.seller, &player).await);
    let buyer = market.finances(&market.buyer).await;
    assert_eq!(buyer["balance"], buyer_before - amount);
    assert_eq!(buyer["locked"], 0);
    assert_eq!(buyer["season_totals"]["purchases"], -amount);
    let seller = market.finances(&market.seller).await;
    assert_eq!(seller["balance"], seller_before + amount);
    assert_eq!(seller["season_totals"]["sales"], amount);
    let lost = market
        .offers(&rival)
        .await
        .into_iter()
        .find(|row| row["id"] == competing.as_str())
        .expect("the competing offer");
    assert_eq!(lost["status"], "rejected");
    assert_eq!(market.finances(&rival).await["locked"], 0);
    assert_eq!(
        market.answer(&market.seller, &offer, "accept").await.body["code"],
        "offer_closed"
    );
    market.db.finish().await;
}

#[tokio::test]
async fn rejected_cancelled_and_expired_offers_free_the_money() {
    let market = market().await;
    let player = market.player(&market.seller.club, "Reserva A 10 8").await;
    let own = market
        .squad(&market.buyer.session, &market.buyer.club)
        .await
        .first()
        .map(id)
        .expect("a buyer player");
    assert_eq!(
        market.offer(&market.buyer, &own, 100_000).await.body["code"],
        "own_player"
    );
    assert_eq!(
        market.offer(&market.buyer, &player, 0).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let first = id(&market.offer(&market.buyer, &player, 300_000).await.body);
    let rejected = market.answer(&market.seller, &first, "reject").await;
    assert_eq!(rejected.body["status"], "rejected");
    assert_eq!(market.finances(&market.buyer).await["locked"], 0);

    let second = id(&market.offer(&market.buyer, &player, 400_000).await.body);
    let cancelled = market.answer(&market.buyer, &second, "cancel").await;
    assert_eq!(cancelled.body["status"], "cancelled");
    assert_eq!(market.finances(&market.buyer).await["locked"], 0);

    let third = id(&market.offer(&market.buyer, &player, 500_000).await.body);
    assert_eq!(market.finances(&market.buyer).await["locked"], 500_000);
    let thursday = market.tick(A_DAY_LATER).await;
    assert_eq!(thursday.lots_closed, 0);
    assert_eq!(thursday.offers_expired, 1);
    let expired = market
        .offers(&market.buyer)
        .await
        .into_iter()
        .find(|row| row["id"] == third.as_str())
        .expect("the expired offer");
    assert_eq!(expired["status"], "expired");
    assert_eq!(market.finances(&market.buyer).await["locked"], 0);
    assert_eq!(
        market.answer(&market.seller, &third, "accept").await.body["code"],
        "offer_closed"
    );
    assert!(market.holds(&market.seller, &player).await);
    market.db.finish().await;
}

#[tokio::test]
async fn the_ai_answers_at_once_from_the_national_curve() {
    let market = market().await;
    let ai_club = club_id(&market.app, &market.id, &market.buyer.session, AI_CLUB).await;
    let player = market.player(&ai_club, "Reserva A 03 6").await;

    let low = market.offer(&market.buyer, &player, 150_000).await;
    assert_eq!(low.status, StatusCode::OK, "{}", low.body);
    assert_eq!(low.body["status"], "rejected");
    assert_eq!(market.finances(&market.buyer).await["locked"], 0);

    let fair = market.offer(&market.buyer, &player, 160_000).await;
    assert_eq!(fair.status, StatusCode::OK, "{}", fair.body);
    assert_eq!(fair.body["status"], "accepted");
    assert!(market.holds(&market.buyer, &player).await);
    assert_eq!(
        market.finances(&market.buyer).await["season_totals"]["purchases"],
        -160_000
    );
    market.db.finish().await;
}

#[tokio::test]
async fn on_monday_the_ai_lists_its_best_idle_reserve() {
    let market = market().await;
    let ai_club = club_id(&market.app, &market.id, &market.buyer.session, AI_CLUB).await;
    sqlx::query("DELETE FROM players WHERE club_id = $1::uuid AND academy_seasons > 0")
        .bind(&ai_club)
        .execute(&market.db.pool)
        .await
        .expect("the prospect of the season stays out of this sale");
    sqlx::query("UPDATE players SET idle_matches = 10 WHERE club_id = $1::uuid")
        .bind(&ai_club)
        .execute(&market.db.pool)
        .await
        .expect("the reserves have not played for a while");

    let monday = market.tick(MONDAY_MIDNIGHT).await;
    let sales: Vec<Value> = market
        .lots()
        .await
        .into_iter()
        .filter(|row| !row["seller"].is_null())
        .collect();
    assert_eq!(sales.len(), 1);
    let lot = sales.first().expect("the AI sale");
    assert_eq!(lot["seller"]["id"], ai_club.as_str());
    assert_eq!(lot["player"]["name"], "Reserva A 03 12");
    assert_eq!(lot["starting_bid"], 240_000);
    assert_eq!(lot["closes_at"], "2026-11-10T03:00:30Z");
    assert!(monday.lots_opened >= 1);
    market.db.finish().await;
}

#[tokio::test]
async fn the_ai_answers_the_offers_left_to_a_coach_who_went_away() {
    let market = market().await;
    let fair_player = market.player(&market.seller.club, "Reserva A 10 6").await;
    let low_player = market.player(&market.seller.club, "Reserva A 10 7").await;
    let fair = id(&market
        .offer(&market.buyer, &fair_player, 160_000)
        .await
        .body);
    let low = id(&market.offer(&market.buyer, &low_player, 50_000).await.body);
    let waiting = market.tick("2026-11-04T14:00:00Z").await;
    assert_eq!(waiting.offers_answered, 0);
    assert_eq!(market.offers(&market.seller).await.len(), 2);

    sqlx::query("UPDATE users SET last_seen_at = '2026-10-31T00:00:00Z' WHERE email = 'vendedor@exemplo.com'")
        .execute(&market.db.pool)
        .await
        .expect("the seller goes away");
    let answered = market.tick("2026-11-04T20:00:00Z").await;
    assert_eq!(answered.offers_answered, 2);
    let status = |offers: &[Value], wanted: &str| {
        offers
            .iter()
            .find(|row| row["id"] == wanted)
            .map(|row| row["status"].clone())
    };
    let offers = market.offers(&market.buyer).await;
    assert_eq!(status(&offers, &fair), Some(json!("accepted")));
    assert_eq!(status(&offers, &low), Some(json!("rejected")));
    assert!(market.holds(&market.buyer, &fair_player).await);
    assert_eq!(market.finances(&market.buyer).await["locked"], 0);
    assert!(market.tick("2026-11-04T21:00:00Z").await.is_idle());
    market.db.finish().await;
}
