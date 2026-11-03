#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use back_game::domain::{account::Role, calendar::GAME_TIME_ZONE};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Timelike, Utc, Weekday};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::{
    FakeLeague, Reply, SEEDED_LEAGUE, TestDb, database, grow_squad, seed_catalog, seed_league,
    send, signed_up,
};

struct League {
    id: String,
    code: String,
}

async fn create(app: &Router, session: &str, mode: &str, source: &str) -> League {
    let reply = send(
        app,
        Method::POST,
        "/v1/leagues",
        Some(session),
        Some(json!({"name": "Liga Teste", "mode": mode, "source_league": source})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    League {
        id: reply.body["id"].as_str().expect("id").to_owned(),
        code: reply.body["code"].as_str().expect("code").to_owned(),
    }
}

async fn member(db: &TestDb, app: &Router, league: &League, email: &str) -> String {
    let session = signed_up(db, app, email, Role::Player).await;
    let joined = send(
        app,
        Method::POST,
        "/v1/leagues/join",
        Some(&session),
        Some(json!({"code": league.code})),
    )
    .await;
    assert_eq!(joined.status, StatusCode::OK);
    session
}

async fn club_id(app: &Router, session: &str, league: &League, name: &str) -> String {
    let reply = send(
        app,
        Method::GET,
        &format!("/v1/leagues/{}/clubs", league.id),
        Some(session),
        None,
    )
    .await;
    reply.body["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|club| club["name"] == name)
        .and_then(|club| club["id"].as_str().map(str::to_owned))
        .expect("club in league")
}

async fn start(app: &Router, session: &str, league: &League) -> Reply {
    send(
        app,
        Method::POST,
        &format!("/v1/leagues/{}/preparation", league.id),
        Some(session),
        None,
    )
    .await
}

async fn schedule(app: &Router, session: &str, league: &League, query: &str) -> Reply {
    send(
        app,
        Method::GET,
        &format!("/v1/leagues/{}/matches{query}", league.id),
        Some(session),
        None,
    )
    .await
}

fn local(raw: &Value) -> DateTime<Tz> {
    raw.as_str()
        .expect("timestamp")
        .parse::<DateTime<Utc>>()
        .expect("valid timestamp")
        .with_timezone(&GAME_TIME_ZONE)
}

fn date(raw: &Value) -> NaiveDate {
    raw.as_str().expect("date").parse().expect("valid date")
}

async fn squad(app: &Router, session: &str, league: &League, club: &str) -> Vec<Value> {
    let reply = send(
        app,
        Method::GET,
        &format!("/v1/leagues/{}/clubs/{club}/players", league.id),
        Some(session),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.body["players"].as_array().cloned().expect("players")
}

async fn release(app: &Router, session: &str, league: &League, club: &str, ids: &[&str]) -> Reply {
    send(
        app,
        Method::POST,
        &format!("/v1/leagues/{}/clubs/{club}/release", league.id),
        Some(session),
        Some(json!({ "players": ids })),
    )
    .await
}

fn ids_where(players: &[Value], keep: impl Fn(&Value) -> bool) -> Vec<String> {
    players
        .iter()
        .filter(|player| keep(player))
        .filter_map(|player| player["id"].as_str().map(str::to_owned))
        .collect()
}

fn as_refs(ids: &[String]) -> Vec<&str> {
    ids.iter().map(String::as_str).collect()
}

async fn free_agents(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT name FROM players WHERE club_id IS NULL ORDER BY name")
        .fetch_all(pool)
        .await
        .expect("list free agents")
}

#[tokio::test]
async fn the_owner_starts_the_preparation_and_clubs_without_a_coach_keep_twenty_six() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    grow_squad(&db.pool, "A 01", 900_000).await;
    grow_squad(&db.pool, "A 02", 910_000).await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let league = create(&app, &owner, "real", SEEDED_LEAGUE).await;
    let friend = member(&db, &app, &league, "amigo@exemplo.com").await;
    let coached = club_id(&app, &friend, &league, "A 02").await;
    let claimed = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{}/clubs/{coached}/claim", league.id),
        Some(&friend),
        None,
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK);

    assert_eq!(
        start(&app, &friend, &league).await.status,
        StatusCode::FORBIDDEN
    );
    let before = Utc::now();
    let started = start(&app, &owner, &league).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    assert_eq!(started.body["status"], "preparation");

    let started_at: DateTime<Utc> = started.body["preparation_started_at"]
        .as_str()
        .expect("preparation start")
        .parse()
        .expect("timestamp");
    assert!(started_at >= before - Duration::seconds(1));
    let starts_on = date(&started.body["season_starts_on"]);
    assert_eq!(starts_on.weekday(), Weekday::Mon);
    let today = started_at.with_timezone(&GAME_TIME_ZONE).date_naive();
    let wait = (starts_on - today).num_days();
    assert!((1..=7).contains(&wait), "{wait}");

    let ai_club = club_id(&app, &owner, &league, "A 01").await;
    assert_eq!(squad(&app, &owner, &league, &ai_club).await.len(), 26);
    assert_eq!(squad(&app, &owner, &league, &coached).await.len(), 31);
    let released = free_agents(&db.pool).await;
    assert_eq!(released.len(), 5);
    assert!(released.iter().all(|name| name.starts_with("Reserva A 01")));

    let again = start(&app, &owner, &league).await;
    assert_eq!(again.body["code"], "league_not_in_setup");
    db.finish().await;
}

#[tokio::test]
async fn the_coach_cuts_the_squad_during_the_preparation() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    grow_squad(&db.pool, "A 02", 910_000).await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let league = create(&app, &owner, "real", SEEDED_LEAGUE).await;
    let friend = member(&db, &app, &league, "amigo@exemplo.com").await;
    let mine = club_id(&app, &friend, &league, "A 02").await;
    let other = club_id(&app, &friend, &league, "A 03").await;
    send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{}/clubs/{mine}/claim", league.id),
        Some(&friend),
        None,
    )
    .await;

    let players = squad(&app, &friend, &league, &mine).await;
    assert_eq!(players.len(), 30);
    assert_eq!(
        players
            .first()
            .map(|player| player["primary_position"].clone()),
        Some(json!("GOL"))
    );
    let reserves = ids_where(&players, |player| {
        player["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("Reserva"))
    });
    let five = reserves.get(4..9).expect("five reserves");
    let early = release(&app, &friend, &league, &mine, &as_refs(five)).await;
    assert_eq!(early.status, StatusCode::CONFLICT);
    assert_eq!(early.body["code"], "league_in_setup");

    assert_eq!(start(&app, &owner, &league).await.status, StatusCode::OK);
    assert_eq!(free_agents(&db.pool).await, Vec::<String>::new());

    let prepared = squad(&app, &friend, &league, &mine).await;
    let keepers = ids_where(&prepared, |player| player["primary_position"] == "GOL");
    assert!(keepers.len() >= 4);
    let other_players = squad(&app, &friend, &league, &other).await;
    let strangers = ids_where(&other_players, |_| true);
    let too_many = ids_where(&players, |_| true);
    for (ids, status, code) in [
        (keepers.clone(), StatusCode::CONFLICT, "last_at_position"),
        (
            too_many.get(..17).expect("seventeen").to_vec(),
            StatusCode::CONFLICT,
            "squad_too_small",
        ),
        (
            strangers.get(..1).expect("one").to_vec(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "player_not_in_club",
        ),
        (
            Vec::new(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_players",
        ),
        (
            vec![five[0].clone(), five[0].clone()],
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_players",
        ),
    ] {
        let reply = release(&app, &friend, &league, &mine, &as_refs(&ids)).await;
        assert_eq!(reply.status, status, "{}", reply.body);
        assert_eq!(reply.body["code"], code);
    }
    assert_eq!(
        release(&app, &owner, &league, &mine, &as_refs(five))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        release(&app, &friend, &league, &other, &as_refs(&strangers[..1]))
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    let cut = release(&app, &friend, &league, &mine, &as_refs(five)).await;
    assert_eq!(cut.status, StatusCode::OK, "{}", cut.body);
    let left = cut.body["players"].as_array().expect("players");
    assert_eq!(left.len(), 26);
    assert!(
        left.iter()
            .all(|player| !five.iter().any(|id| player["id"] == id.as_str()))
    );
    assert_eq!(free_agents(&db.pool).await.len(), 5);
    assert_eq!(squad(&app, &owner, &league, &mine).await.len(), 26);
    db.finish().await;
}

#[tokio::test]
async fn the_preparation_needs_both_divisions_full_and_a_member() {
    let db = database().await;
    seed_league(
        &db.pool,
        &FakeLeague {
            league: "Eredivisie",
            prefix: "E",
            teams: 6,
            base: 72,
            squad: 16,
            first_id: 600_000,
        },
    )
    .await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let outsider = signed_up(&db, &app, "fora@exemplo.com", Role::Player).await;
    let league = create(&app, &owner, "real", "Eredivisie").await;

    let short = start(&app, &owner, &league).await;
    assert_eq!(short.status, StatusCode::CONFLICT);
    assert_eq!(short.body["code"], "divisions_incomplete");
    assert_eq!(
        start(&app, &outsider, &league).await.status,
        StatusCode::NOT_FOUND
    );

    let shown = send(
        &app,
        Method::GET,
        &format!("/v1/leagues/{}", league.id),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(shown.body["status"], "setup");
    assert_eq!(shown.body["season_starts_on"], Value::Null);
    db.finish().await;
}

#[tokio::test]
async fn base_squads_start_the_preparation_untouched() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let outsider = signed_up(&db, &app, "fora@exemplo.com", Role::Player).await;
    let league = create(&app, &owner, "base", SEEDED_LEAGUE).await;
    assert_eq!(start(&app, &owner, &league).await.status, StatusCode::OK);
    assert_eq!(free_agents(&db.pool).await, Vec::<String>::new());

    let club = club_id(&app, &owner, &league, "A 01").await;
    let players = squad(&app, &owner, &league, &club).await;
    assert_eq!(players.len(), 21);
    assert_eq!(
        players
            .iter()
            .filter(|player| player["academy"] == true)
            .count(),
        1
    );
    let first = players.first().expect("a player");
    assert!(first["overall"].as_u64().is_some_and(|overall| overall > 0));
    assert_eq!(first["condition"], 100);
    assert!(first["ratings"]["goleiro"].is_u64());

    let hidden = send(
        &app,
        Method::GET,
        &format!("/v1/leagues/{}/clubs/{club}/players", league.id),
        Some(&outsider),
        None,
    )
    .await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    db.finish().await;
}

#[tokio::test]
async fn the_season_starts_on_the_next_monday_within_a_week() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let wednesday_morning_in_brasilia: DateTime<Utc> =
        "2026-11-04T13:00:00Z".parse().expect("timestamp");
    let app = db.app_at(wednesday_morning_in_brasilia);
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let league = create(&app, &owner, "base", SEEDED_LEAGUE).await;
    let path = format!("/v1/leagues/{}/preparation", league.id);

    let preview = send(&app, Method::GET, &path, Some(&owner), None).await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.body);
    assert_eq!(
        preview.body,
        json!({"season_starts_on": "2026-11-09", "preparation_days": 5})
    );

    let started = start(&app, &owner, &league).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    assert_eq!(started.body["season_starts_on"], "2026-11-09");
    assert_eq!(
        started.body["preparation_started_at"],
        "2026-11-04T13:00:00Z"
    );

    let closed = send(&app, Method::GET, &path, Some(&owner), None).await;
    assert_eq!(closed.status, StatusCode::CONFLICT);
    assert_eq!(closed.body["code"], "league_not_in_setup");
    db.finish().await;
}

#[tokio::test]
async fn the_fixtures_are_drawn_and_saved_with_their_dates() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let outsider = signed_up(&db, &app, "fora@exemplo.com", Role::Player).await;
    let league = create(&app, &owner, "base", SEEDED_LEAGUE).await;

    let empty = schedule(&app, &owner, &league, "").await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.body);
    assert_eq!(empty.body["season"], Value::Null);
    assert_eq!(empty.body["matches"], json!([]));

    let started = start(&app, &owner, &league).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    let starts_on = date(&started.body["season_starts_on"]);

    let all = schedule(&app, &owner, &league, "").await;
    assert_eq!(
        all.body["season"],
        json!({"number": 1, "starts_on": starts_on.to_string()})
    );
    let matches = all.body["matches"].as_array().expect("matches");
    assert_eq!(matches.len(), 767);
    let (cup, league_matches): (Vec<&Value>, Vec<&Value>) = matches
        .iter()
        .partition(|game| game["competition"] == "cup");
    assert_eq!(league_matches.len(), 760);
    assert!(
        cup.iter()
            .all(|game| game["home"].is_null() && game["away"].is_null() && game["division"] == 1)
    );
    let cup_days: Vec<(i64, i64)> = cup
        .iter()
        .map(|game| {
            (
                game["round"].as_i64().expect("round"),
                (local(&game["kickoff_at"]).date_naive() - starts_on).num_days(),
            )
        })
        .collect();
    let mut expected = vec![(1, 34); 4];
    expected.extend([(2, 41), (2, 41), (3, 48)]);
    assert_eq!(cup_days, expected);

    let mut league_days: Vec<i64> = league_matches
        .iter()
        .map(|game| {
            let kickoff = local(&game["kickoff_at"]);
            assert_eq!((kickoff.hour(), kickoff.minute()), (20, 0));
            assert_ne!(kickoff.weekday(), Weekday::Sun);
            (kickoff.date_naive() - starts_on).num_days()
        })
        .collect();
    league_days.dedup();
    assert_eq!(league_days.len(), 38);
    assert_eq!(league_days.first(), Some(&0));
    assert_eq!(league_days.last(), Some(&47));
    for rest in [9, 16, 23, 30] {
        assert!(!league_days.contains(&rest), "day {rest}");
    }

    let second = schedule(&app, &owner, &league, "?division=2").await;
    assert_eq!(second.body["matches"].as_array().map(Vec::len), Some(380));
    let club = club_id(&app, &owner, &league, "B 05").await;
    let own = schedule(&app, &owner, &league, &format!("?club_id={club}")).await;
    let own_matches = own.body["matches"].as_array().expect("matches");
    assert_eq!(own_matches.len(), 38);
    assert_eq!(
        own_matches
            .iter()
            .filter(|game| game["home"]["id"] == club.as_str())
            .count(),
        19
    );
    for (query, code) in [
        ("?division=3", "invalid_division"),
        ("?club_id=abc", "invalid_club"),
    ] {
        let reply = schedule(&app, &owner, &league, query).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.body["code"], code);
    }
    assert_eq!(
        schedule(&app, &outsider, &league, "").await.status,
        StatusCode::NOT_FOUND
    );

    let draws: Vec<(i16, Vec<i16>)> = sqlx::query_as(
        "SELECT division, array_agg(draw_rank ORDER BY draw_rank) FROM season_clubs GROUP BY division ORDER BY division",
    )
    .fetch_all(&db.pool)
    .await
    .expect("tiebreak draw");
    let ranks: Vec<i16> = (1..=20).collect();
    assert_eq!(draws, vec![(1, ranks.clone()), (2, ranks)]);
    db.finish().await;
}
