#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use std::{cmp::Ordering, collections::BTreeMap};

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
use uuid::Uuid;

use common::{SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";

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

async fn prepared() -> League {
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

impl League {
    async fn tick(&self, now: &str) -> Tick {
        matchdays::run_due(&self.db.pool, at(now))
            .await
            .expect("scheduler tick")
    }

    async fn played(&self) -> Vec<Value> {
        let reply = send(
            &self.app,
            Method::GET,
            &format!("/v1/leagues/{}/matches", self.id),
            Some(&self.coach),
            None,
        )
        .await;
        reply.body["matches"]
            .as_array()
            .expect("matches")
            .iter()
            .filter(|game| !game["score"].is_null())
            .cloned()
            .collect()
    }
}

async fn entries_of(pool: &PgPool, kind: &str) -> BTreeMap<(Option<Uuid>, Uuid), i64> {
    let rows: Vec<(Uuid, Option<Uuid>, i64)> =
        sqlx::query_as("SELECT club_id, match_id, amount FROM ledger_entries WHERE kind = $1")
            .bind(kind)
            .fetch_all(pool)
            .await
            .expect("ledger entries");
    rows.into_iter()
        .map(|(club, game, amount)| ((game, club), amount))
        .collect()
}

fn id(value: &Value) -> Uuid {
    value
        .as_str()
        .and_then(|raw| raw.parse().ok())
        .expect("uuid")
}

fn goals(game: &Value, field: &str) -> i64 {
    game["score"][field].as_i64().unwrap_or_default()
}

fn sponsorship(scored: i64, conceded: i64, cup: bool) -> i64 {
    let league = match scored.cmp(&conceded) {
        Ordering::Greater => 70_000,
        Ordering::Equal => 50_000,
        Ordering::Less => 30_000,
    };
    if cup { league * 120 / 100 } else { league }
}

#[tokio::test]
async fn the_preparation_pays_the_fixed_budget_by_squad_strength() {
    let league = prepared().await;
    let budgets: Vec<(i16, i64, String)> = sqlx::query_as(
        r"
        SELECT sc.division, sc.fixed_budget, c.name
        FROM season_clubs sc JOIN clubs c ON c.id = sc.club_id
        ORDER BY sc.division, sc.fixed_budget
        ",
    )
    .fetch_all(&league.db.pool)
    .await
    .expect("budgets");
    for division in [1, 2] {
        let amounts: Vec<i64> = budgets
            .iter()
            .filter(|(at, _, _)| *at == division)
            .map(|(_, amount, _)| *amount)
            .collect();
        assert_eq!(amounts.first(), Some(&1_000_000));
        assert_eq!(amounts.last(), Some(&4_000_000));
        assert!(amounts.iter().all(|amount| amount % 10_000 == 0));
    }
    assert!(
        budgets
            .iter()
            .any(|(_, amount, name)| name == "A 01" && *amount == 1_000_000)
    );

    let path = format!("/v1/leagues/{}/clubs/{}/finances", league.id, league.mine);
    let finances = send(&league.app, Method::GET, &path, Some(&league.coach), None).await;
    assert_eq!(finances.status, StatusCode::OK, "{}", finances.body);
    let balance = finances.body["balance"].as_i64().expect("balance");
    assert_eq!(finances.body["season_totals"]["fixed_budget"], balance);
    assert_eq!(finances.body["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(finances.body["entries"][0]["kind"], "fixed_budget");
    let hidden = send(&league.app, Method::GET, &path, Some(&league.owner), None).await;
    assert_eq!(hidden.status, StatusCode::FORBIDDEN);
    league.db.finish().await;
}

#[tokio::test]
async fn every_league_match_pays_tickets_and_sponsorship_to_both_clubs() {
    let league = prepared().await;
    assert_eq!(league.tick("2026-11-09T23:00:00Z").await.days_played, 1);
    let tickets = entries_of(&league.db.pool, "tickets").await;
    let sponsorships = entries_of(&league.db.pool, "sponsorship").await;
    let round = league.played().await;
    assert_eq!(round.len(), 20);
    assert_eq!(tickets.len(), 40);
    for game in &round {
        let key = |side: &str| (Some(id(&game["id"])), id(&game[side]["id"]));
        let (home_goals, away_goals) = (goals(game, "home_goals"), goals(game, "away_goals"));
        assert_eq!(tickets.get(&key("home")), Some(&80_000));
        assert_eq!(tickets.get(&key("away")), Some(&20_000));
        assert_eq!(
            sponsorships.get(&key("home")),
            Some(&sponsorship(home_goals, away_goals, false))
        );
        assert_eq!(
            sponsorships.get(&key("away")),
            Some(&sponsorship(away_goals, home_goals, false))
        );
    }
    league.db.finish().await;
}

#[tokio::test]
async fn sunday_charges_the_week_with_its_away_matches() {
    let league = prepared().await;
    assert_eq!(league.tick("2026-11-14T23:00:00Z").await.days_played, 6);
    assert_eq!(entries_of(&league.db.pool, "expenses").await.len(), 0);
    assert_eq!(league.tick("2026-11-15T23:00:00Z").await.days_played, 1);
    let week = league.played().await;
    assert_eq!(week.len(), 120);
    let mut away: BTreeMap<Uuid, i64> = BTreeMap::new();
    for game in &week {
        *away.entry(id(&game["away"]["id"])).or_default() += 1;
    }
    let expenses = entries_of(&league.db.pool, "expenses").await;
    assert_eq!(expenses.len(), 40);
    for ((_, club), amount) in &expenses {
        let trips = away.get(club).copied().unwrap_or_default();
        assert_eq!(*amount, -(30_000 + 10_000 * trips));
    }
    league.db.finish().await;
}

#[tokio::test]
async fn the_season_ends_with_prizes_due_and_balances_matching_the_ledger() {
    let league = prepared().await;
    let season = league.tick("2027-01-15T12:00:00Z").await;
    assert_eq!(season.days_played, matchdays::season_days());
    let played = league.played().await;
    let final_match = played
        .iter()
        .find(|game| game["competition"] == "cup" && game["round"] == 3)
        .expect("the final");
    let final_id = Some(id(&final_match["id"]));
    let (home, away) = (
        id(&final_match["home"]["id"]),
        id(&final_match["away"]["id"]),
    );
    let home_won = goals(final_match, "home_goals") > goals(final_match, "away_goals")
        || goals(final_match, "home_penalties") > goals(final_match, "away_penalties");
    let (champion, runner_up) = if home_won { (home, away) } else { (away, home) };
    let sponsorships = entries_of(&league.db.pool, "sponsorship").await;
    assert_eq!(sponsorships.get(&(final_id, champion)), Some(&84_000));
    assert_eq!(sponsorships.get(&(final_id, runner_up)), Some(&36_000));
    let tickets = entries_of(&league.db.pool, "tickets").await;
    assert_eq!(tickets.get(&(final_id, home)), Some(&96_000));
    assert_eq!(tickets.get(&(final_id, away)), Some(&24_000));

    let prizes: Vec<(Uuid, i16, i64, i64)> =
        sqlx::query_as("SELECT club_id, final_position, league_prize, cup_prize FROM season_clubs")
            .fetch_all(&league.db.pool)
            .await
            .expect("prizes");
    assert_eq!(prizes.len(), 40);
    for (club, position, league_prize, cup_prize) in &prizes {
        assert_eq!(*league_prize, 150_000 * (21 - i64::from(*position)));
        let expected = match *club {
            club if club == champion => 4_000_000,
            club if club == runner_up => 2_000_000,
            _ => 0,
        };
        assert_eq!(*cup_prize, expected);
    }

    let charged: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ledger_entries WHERE kind = 'expenses'")
            .fetch_one(&league.db.pool)
            .await
            .expect("expenses");
    assert_eq!(charged, 40 * 7);
    let mismatched: i64 = sqlx::query_scalar(
        r"
        SELECT count(*) FROM clubs c
        WHERE c.balance <> (
            SELECT coalesce(sum(amount), 0) FROM ledger_entries e WHERE e.club_id = c.id
        )
        ",
    )
    .fetch_one(&league.db.pool)
    .await
    .expect("balance check");
    assert_eq!(mismatched, 0);
    league.db.finish().await;
}
