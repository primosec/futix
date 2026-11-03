#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use std::collections::BTreeMap;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use back_game::{
    domain::{
        account::Role,
        economy::{self, Money},
        turnover::division_after,
    },
    services::{auction, matchdays, turnover},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::{SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

const WEDNESDAY: &str = "2026-11-04T13:00:00Z";
const FINAL_NIGHT: &str = "2026-12-27T23:30:00Z";
const TURNOVER: &str = "2026-12-28T03:00:30Z";
const TURNOVER_TICK: &str = "2026-12-28T03:01:00Z";
const NEXT_DEBUT: &str = "2027-01-04T03:00:30Z";
const COACHED: &str = "A 03";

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

fn uuid(raw: &str) -> Uuid {
    raw.parse().expect("uuid")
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
    let mut league = League {
        db,
        app,
        owner,
        coach,
        id,
        mine: String::new(),
    };
    league.mine = league.club(COACHED).await;
    let claimed = league.claim(&league.coach, &league.mine).await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    let started = send(
        &league.app,
        Method::POST,
        &format!("/v1/leagues/{}/preparation", league.id),
        Some(&league.owner),
        None,
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    league
}

impl League {
    async fn get(&self, session: &str, path: &str) -> Value {
        let reply = send(&self.app, Method::GET, path, Some(session), None).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}: {}", reply.body);
        reply.body
    }

    async fn clubs(&self) -> Vec<Value> {
        self.get(&self.owner, &format!("/v1/leagues/{}/clubs", self.id))
            .await["clubs"]
            .as_array()
            .expect("clubs")
            .clone()
    }

    async fn club(&self, name: &str) -> String {
        self.clubs()
            .await
            .iter()
            .find(|club| club["name"] == name)
            .and_then(|club| club["id"].as_str())
            .expect("club")
            .to_owned()
    }

    async fn claim(&self, session: &str, club: &str) -> common::Reply {
        send(
            &self.app,
            Method::POST,
            &format!("/v1/leagues/{}/clubs/{club}/claim", self.id),
            Some(session),
            None,
        )
        .await
    }

    async fn squad(&self, club: &str) -> Vec<Value> {
        self.get(
            &self.owner,
            &format!("/v1/leagues/{}/clubs/{club}/players", self.id),
        )
        .await["players"]
            .as_array()
            .expect("players")
            .clone()
    }

    async fn turn(&self, now: &str) -> usize {
        turnover::run_due(&self.db.pool, at(now))
            .await
            .expect("turnover tick")
    }

    async fn finish_at_once(&self) {
        let league_id = uuid(&self.id);
        for statement in [
            "UPDATE leagues SET status = 'season' WHERE id = $1",
            "UPDATE seasons SET days_played = 49 WHERE league_id = $1",
            r"
            UPDATE season_clubs
            SET final_position = draw_rank,
                league_prize = 150000 * (21 - draw_rank),
                cup_prize = CASE WHEN division = 1 AND draw_rank = 1 THEN 4000000 ELSE 0 END
            WHERE league_id = $1
            ",
        ] {
            sqlx::query(statement)
                .bind(league_id)
                .execute(&self.db.pool)
                .await
                .expect("finish the season");
        }
    }
}

async fn balances(pool: &PgPool) -> BTreeMap<Uuid, i64> {
    sqlx::query_as::<_, (Uuid, i64)>("SELECT id, balance FROM clubs")
        .fetch_all(pool)
        .await
        .expect("balances")
        .into_iter()
        .collect()
}

async fn opening(pool: &PgPool) -> BTreeMap<(Uuid, String), i64> {
    sqlx::query_as::<_, (Uuid, String, i64)>(
        r"
        SELECT e.club_id, e.kind, e.amount
        FROM ledger_entries e
        JOIN seasons s ON s.id = e.season_id
        WHERE s.number = 2
        ",
    )
    .fetch_all(pool)
    .await
    .expect("opening entries")
    .into_iter()
    .map(|(club, kind, amount)| ((club, kind), amount))
    .collect()
}

type Final = (Uuid, i16, i16, i64, i64);

async fn finals(pool: &PgPool) -> Vec<Final> {
    sqlx::query_as(
        "SELECT club_id, division, final_position, league_prize, cup_prize FROM season_clubs",
    )
    .fetch_all(pool)
    .await
    .expect("final standings")
}

async fn squad_sizes(league: &League) -> BTreeMap<String, usize> {
    let mut sizes = BTreeMap::new();
    for club in league.clubs().await {
        let id = club["id"].as_str().expect("id").to_owned();
        sizes.insert(id.clone(), league.squad(&id).await.len());
    }
    sizes
}

async fn check_titles(league: &League, finals: &[Final]) {
    let titles = league
        .get(&league.coach, &format!("/v1/leagues/{}/titles", league.id))
        .await["titles"]
        .as_array()
        .expect("titles")
        .clone();
    assert_eq!(titles.len(), 3);
    let won = |competition: &str, division: i16, club: Uuid| {
        titles.iter().any(|title| {
            title["competition"] == competition
                && title["division"] == division
                && title["season"] == 1
                && uuid(title["club"]["id"].as_str().expect("club id")) == club
        })
    };
    for division in [1, 2] {
        let champion = finals
            .iter()
            .find(|row| row.1 == division && row.2 == 1)
            .expect("champion");
        assert!(won("league", division, champion.0));
    }
    let cup_winner = finals
        .iter()
        .find(|row| row.4 == 4_000_000)
        .expect("cup winner");
    assert!(won("cup", 1, cup_winner.0));

    let mine_won = titles
        .iter()
        .filter(|title| title["club"]["id"] == league.mine.as_str())
        .count();
    let trophies = league.get(&league.coach, "/v1/me/trophies").await["trophies"]
        .as_array()
        .expect("trophies")
        .clone();
    assert_eq!(trophies.len(), mine_won);
    assert!(trophies.iter().all(|trophy| trophy["club_name"] == COACHED));
    assert_eq!(
        league.get(&league.owner, "/v1/me/trophies").await["trophies"],
        json!([])
    );
}

async fn check_divisions(league: &League, finals: &[Final]) {
    let clubs = league.clubs().await;
    for (club, division, position, _, _) in finals {
        let expected = division_after(
            u8::try_from(*division).expect("division"),
            usize::try_from(*position).expect("position"),
            20,
        );
        let now = clubs
            .iter()
            .find(|row| uuid(row["id"].as_str().expect("id")) == *club)
            .expect("club");
        assert_eq!(now["division"], expected);
    }
    for division in [1, 2] {
        assert_eq!(
            clubs
                .iter()
                .filter(|club| club["division"] == division)
                .count(),
            20
        );
    }
}

async fn check_cofre(league: &League, finals: &[Final], before: &BTreeMap<Uuid, i64>) {
    let pool = &league.db.pool;
    let entries = opening(pool).await;
    let after = balances(pool).await;
    for (club, _, _, league_prize, cup_prize) in finals {
        let previous = before.get(club).copied().expect("balance");
        let carried = economy::carried_over(Money::new(previous)).reais();
        let entry = |kind: &str| entries.get(&(*club, kind.to_owned())).copied();
        assert_eq!(entry("carry_over"), (carried != 0).then_some(carried));
        assert_eq!(entry("league_prize"), Some(*league_prize));
        assert_eq!(entry("cup_prize"), (*cup_prize > 0).then_some(*cup_prize));
        let budget = entry("fixed_budget").expect("fixed budget");
        assert!((1_000_000..=4_000_000).contains(&budget));
        assert_eq!(
            after.get(club).copied(),
            Some(carried + league_prize + cup_prize + budget)
        );
    }

    let finances = league
        .get(
            &league.coach,
            &format!("/v1/leagues/{}/clubs/{}/finances", league.id, league.mine),
        )
        .await;
    let mine = uuid(&league.mine);
    assert_eq!(
        finances["balance"],
        after.get(&mine).copied().expect("balance")
    );
    assert_eq!(
        finances["season_totals"]["league_prize"],
        entries
            .get(&(mine, "league_prize".to_owned()))
            .copied()
            .expect("league prize")
    );
    let kinds: Vec<&str> = finances["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["kind"].as_str())
        .collect();
    for kind in ["carry_over", "league_prize", "fixed_budget"] {
        assert!(kinds.contains(&kind), "{kind}");
    }
}

async fn check_squads(league: &League, before: &BTreeMap<String, usize>) {
    let pool = &league.db.pool;
    for (club, size) in before {
        let squad = league.squad(club).await;
        assert_eq!(squad.len(), size + 1, "{club}");
        assert!(
            squad
                .iter()
                .all(|player| player["condition"] == 100 && player["injured_for"] == 0)
        );
    }
    let prospects: Vec<(Uuid, i64)> = sqlx::query_as(
        r"
        SELECT club_id, count(*) FROM players
        WHERE club_id IS NOT NULL AND academy_seasons = 2 AND age BETWEEN 17 AND 18
        GROUP BY club_id
        ",
    )
    .fetch_all(pool)
    .await
    .expect("prospects");
    assert_eq!(prospects.len(), 40);
    assert!(prospects.iter().all(|(_, count)| *count == 1));
    let ages: Vec<i16> = sqlx::query_scalar(
        "SELECT DISTINCT age FROM players WHERE catalog_player_id IS NOT NULL AND club_id IS NOT NULL",
    )
    .fetch_all(pool)
    .await
    .expect("ages");
    assert_eq!(ages, vec![26]);
}

async fn check_history(league: &League, finals: &[Final]) {
    let schedule = league
        .get(&league.coach, &format!("/v1/leagues/{}/matches", league.id))
        .await;
    assert_eq!(schedule["season"]["number"], 2);
    assert_eq!(schedule["season"]["starts_on"], "2027-01-04");
    let matches = schedule["matches"].as_array().expect("matches");
    assert_eq!(matches.len(), 2 * 380 + 7);
    assert!(matches.iter().all(|game| game["score"].is_null()));
    let past = league
        .get(
            &league.coach,
            &format!("/v1/leagues/{}/matches?season=1", league.id),
        )
        .await;
    assert_eq!(past["season"]["number"], 1);
    assert!(
        past["matches"]
            .as_array()
            .expect("matches")
            .iter()
            .all(|game| !game["score"].is_null())
    );
    let table = league
        .get(
            &league.coach,
            &format!("/v1/leagues/{}/standings?season=1", league.id),
        )
        .await;
    for division in table["divisions"].as_array().expect("divisions") {
        for row in division["rows"].as_array().expect("rows") {
            let club = uuid(row["club"]["id"].as_str().expect("club id"));
            let stored = finals
                .iter()
                .find(|final_row| final_row.0 == club)
                .expect("final");
            assert_eq!(row["position"], stored.2);
        }
    }
    for (query, status) in [
        ("season=3", StatusCode::NOT_FOUND),
        ("season=0", StatusCode::UNPROCESSABLE_ENTITY),
        ("season=dois", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let reply = send(
            &league.app,
            Method::GET,
            &format!("/v1/leagues/{}/standings?{query}", league.id),
            Some(&league.coach),
            None,
        )
        .await;
        assert_eq!(reply.status, status, "{query}");
    }
}

#[tokio::test]
async fn a_finished_season_turns_into_the_next_preparation() {
    let league = prepared().await;
    let pool = &league.db.pool;
    sqlx::query(
        r"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team
        )
        VALUES (990003, 'Reforço Exterior', 27, 'MC', 78, 78, 78, 78, 78, 78, 10, 78, 78, 'Teste', 'Ligue 1', 'Fora')
        ",
    )
    .execute(pool)
    .await
    .expect("a catalog player outside the league");
    let season = matchdays::run_due(pool, at(FINAL_NIGHT))
        .await
        .expect("season played");
    assert_eq!(season.days_played, matchdays::season_days());
    assert_eq!(league.turn(FINAL_NIGHT).await, 0);

    let finals = finals(pool).await;
    check_titles(&league, &finals).await;
    let before = balances(pool).await;
    let sizes = squad_sizes(&league).await;

    assert_eq!(league.turn(TURNOVER).await, 1);
    assert_eq!(league.turn(TURNOVER_TICK).await, 0);
    let shown = league
        .get(&league.coach, &format!("/v1/leagues/{}", league.id))
        .await;
    assert_eq!(shown["status"], "preparation");
    assert_eq!(shown["season_number"], 2);
    assert_eq!(shown["season_starts_on"], "2027-01-04");
    assert_eq!(shown["preparation_started_at"], "2026-12-28T03:00:30Z");
    check_divisions(&league, &finals).await;
    check_cofre(&league, &finals, &before).await;
    check_squads(&league, &sizes).await;
    check_history(&league, &finals).await;

    let market = auction::run_due(pool, at(TURNOVER_TICK))
        .await
        .expect("auction tick");
    assert_eq!(market.lots_opened, 1);
    let lots = league
        .get(&league.coach, &format!("/v1/leagues/{}/auction", league.id))
        .await;
    let lot = lots["lots"]
        .as_array()
        .and_then(|lots| lots.first())
        .expect("a lot of the new preparation");
    assert_eq!(lot["player"]["name"], "Reforço Exterior");
    assert_eq!(lot["player"]["age"], 28);
    let debut = matchdays::run_due(pool, at(NEXT_DEBUT))
        .await
        .expect("next debut");
    assert_eq!(debut.seasons_started, 1);
    league.db.finish().await;
}

#[tokio::test]
async fn veterans_retire_and_the_academy_fills_the_squad_to_fifteen() {
    let league = prepared().await;
    let pool = &league.db.pool;
    let ai_club = league.club("A 07").await;
    let veterans: Vec<String> = ["Jogador A7-1", "Jogador A7-2", "Jogador A7-3"]
        .map(str::to_owned)
        .to_vec();
    sqlx::query("UPDATE players SET age = 41 WHERE name = ANY($1)")
        .bind(&veterans)
        .execute(pool)
        .await
        .expect("veterans");
    sqlx::query("UPDATE players SET age = 37 WHERE name = 'Jogador A7-4'")
        .execute(pool)
        .await
        .expect("experienced player");
    sqlx::query("UPDATE players SET club_id = NULL, age = 41 WHERE name = 'Jogador A11-16'")
        .execute(pool)
        .await
        .expect("free veteran");
    sqlx::query(
        r"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team
        )
        VALUES
            (990001, 'Veterano Exterior', 41, 'ZAG', 70, 70, 70, 70, 70, 70, 10, 70, 70, 'Teste', 'Ligue 1', 'Fora'),
            (990002, 'Jovem Exterior', 30, 'ZAG', 70, 70, 70, 70, 70, 70, 10, 70, 70, 'Teste', 'Ligue 1', 'Fora')
        ",
    )
    .execute(pool)
    .await
    .expect("catalog players outside the league");
    assert_eq!(league.squad(&ai_club).await.len(), 17);

    league.finish_at_once().await;
    assert_eq!(league.turn(TURNOVER).await, 1);

    let squad = league.squad(&ai_club).await;
    assert_eq!(squad.len(), 15);
    assert!(
        squad
            .iter()
            .all(|player| !veterans.iter().any(|name| player["name"] == name.as_str()))
    );
    assert_eq!(
        squad
            .iter()
            .filter(|player| player["academy"] == true)
            .count(),
        2
    );
    assert!(
        squad
            .iter()
            .any(|player| player["name"] == "Jogador A7-4" && player["age"] == 38)
    );
    let mut retired: Vec<(String, i16)> =
        sqlx::query_as("SELECT name, age FROM players WHERE retired_at IS NOT NULL")
            .fetch_all(pool)
            .await
            .expect("retired players");
    retired.sort();
    assert_eq!(
        retired,
        vec![
            ("Jogador A11-16".to_owned(), 42),
            ("Jogador A7-1".to_owned(), 42),
            ("Jogador A7-2".to_owned(), 42),
            ("Jogador A7-3".to_owned(), 42),
            ("Veterano Exterior".to_owned(), 42),
        ]
    );
    let outside: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM players p JOIN catalog_players cp ON cp.id = p.catalog_player_id WHERE cp.name = 'Jovem Exterior'",
    )
    .fetch_one(pool)
    .await
    .expect("young player outside");
    assert_eq!(outside, 0);
    league.db.finish().await;
}

#[tokio::test]
async fn the_cofre_keeps_a_fifth_of_savings_and_carries_a_debt_whole() {
    let league = prepared().await;
    let pool = &league.db.pool;
    let indebted = league.club("A 05").await;
    for (club, balance) in [(&league.mine, 5_000_000_i64), (&indebted, -800_000)] {
        sqlx::query("UPDATE clubs SET balance = $2 WHERE id = $1")
            .bind(uuid(club))
            .bind(balance)
            .execute(pool)
            .await
            .expect("balance");
    }
    league.finish_at_once().await;
    assert_eq!(league.turn(TURNOVER).await, 1);

    let entries = opening(pool).await;
    let entry = |club: &str, kind: &str| entries.get(&(uuid(club), kind.to_owned())).copied();
    assert_eq!(entry(&league.mine, "carry_over"), Some(1_000_000));
    assert_eq!(entry(&indebted, "carry_over"), Some(-800_000));

    let finances = league
        .get(
            &league.coach,
            &format!("/v1/leagues/{}/clubs/{}/finances", league.id, league.mine),
        )
        .await;
    let totals = &finances["season_totals"];
    assert_eq!(totals["carry_over"], 1_000_000);
    let league_prize = totals["league_prize"].as_i64().expect("league prize");
    let cup_prize = totals["cup_prize"].as_i64().expect("cup prize");
    let budget = totals["fixed_budget"].as_i64().expect("fixed budget");
    assert!(league_prize >= 150_000);
    assert_eq!(
        finances["balance"],
        1_000_000 + league_prize + cup_prize + budget
    );
    assert_eq!(totals["tickets"], 0);
    league.db.finish().await;
}

#[tokio::test]
async fn a_coach_switches_clubs_only_in_the_preparation_after_a_season() {
    let league = prepared().await;
    let pool = &league.db.pool;
    let target = league.club("A 07").await;
    let other = league.club("A 09").await;
    let early = league.claim(&league.coach, &target).await;
    assert_eq!(early.status, StatusCode::CONFLICT);
    assert_eq!(early.body["code"], "already_has_club");
    sqlx::query(
        r"
        INSERT INTO lineups (league_id, club_id, formation, tactic, starters)
        SELECT league_id, club_id, '4-4-2', 'equilibrado', (array_agg(id ORDER BY id))[1:11]
        FROM players WHERE club_id = $1
        GROUP BY league_id, club_id
        ",
    )
    .bind(uuid(&league.mine))
    .execute(pool)
    .await
    .expect("saved lineup");

    league.finish_at_once().await;
    let during = league.claim(&league.coach, &target).await;
    assert_eq!(during.status, StatusCode::CONFLICT);
    assert_eq!(during.body["code"], "already_has_club");

    assert_eq!(league.turn(TURNOVER).await, 1);
    let switched = league.claim(&league.coach, &target).await;
    assert_eq!(switched.status, StatusCode::OK, "{}", switched.body);
    assert_eq!(switched.body["is_mine"], true);
    let clubs = league.clubs().await;
    let coach_of = |id: &str| {
        clubs
            .iter()
            .find(|club| club["id"] == id)
            .map(|club| club["coach"].clone())
            .expect("club")
    };
    assert!(coach_of(&league.mine).is_null());
    assert!(coach_of(&target).is_string());
    let lineups: i64 = sqlx::query_scalar("SELECT count(*) FROM lineups WHERE club_id = $1")
        .bind(uuid(&league.mine))
        .fetch_one(pool)
        .await
        .expect("lineups");
    assert_eq!(lineups, 0);

    let taken = league.claim(&league.owner, &target).await;
    assert_eq!(taken.status, StatusCode::CONFLICT);
    assert_eq!(taken.body["code"], "club_taken");
    let again = league.claim(&league.coach, &other).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    let back = league.claim(&league.owner, &target).await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.body);

    matchdays::run_due(pool, at(NEXT_DEBUT))
        .await
        .expect("next debut");
    let late = league.claim(&league.coach, &league.mine).await;
    assert_eq!(late.status, StatusCode::CONFLICT);
    assert_eq!(late.body["code"], "already_has_club");
    league.db.finish().await;
}

#[tokio::test]
async fn the_turnover_waits_for_the_market_to_close() {
    let league = prepared().await;
    let pool = &league.db.pool;
    league.finish_at_once().await;
    let lot: Uuid = sqlx::query_scalar(
        r"
        INSERT INTO auction_lots (
            league_id, season_id, player_id, origin, starting_bid, increment, opens_at, closes_at
        )
        SELECT p.league_id, s.id, p.id, 'domestic', 100000, 10000,
               '2026-12-20T03:00:00Z', '2026-12-21T03:00:00Z'
        FROM players p JOIN seasons s ON s.league_id = p.league_id
        WHERE p.name = 'Jogador A9-16'
        RETURNING id
        ",
    )
    .fetch_one(pool)
    .await
    .expect("open lot");
    assert_eq!(league.turn(TURNOVER).await, 0);
    sqlx::query("UPDATE auction_lots SET status = 'unsold', closed_at = $2 WHERE id = $1")
        .bind(lot)
        .bind(at("2026-12-21T03:00:00Z"))
        .execute(pool)
        .await
        .expect("closed lot");
    assert_eq!(league.turn(TURNOVER_TICK).await, 1);
    league.db.finish().await;
}
