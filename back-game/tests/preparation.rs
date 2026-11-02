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
use chrono::{DateTime, Datelike, Duration, Timelike, Utc, Weekday};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::{
    FakeLeague, Reply, SEEDED_LEAGUE, TestDb, database, seed_catalog, seed_league, send, signed_up,
};

const EXTRA_POSITIONS: [&str; 14] = [
    "GOL", "LD", "ZAG", "ZAG", "LE", "VOL", "MC", "MC", "MEI", "PD", "PE", "ATA", "ATA", "GOL",
];

struct League {
    id: String,
    code: String,
}

async fn grow_squad(pool: &PgPool, team: &str, first_id: i32) {
    sqlx::query(
        r"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team
        )
        SELECT
            $2 + s,
            'Reserva ' || $1 || ' ' || s,
            22,
            p.position,
            r.rating, r.rating, r.rating, r.rating, r.rating, r.rating,
            CASE WHEN p.position = 'GOL' THEN r.rating ELSE 10 END,
            r.rating, r.rating, 'Teste', $3, $1
        FROM generate_series(1, array_length($4::text[], 1)) AS s
        CROSS JOIN LATERAL (SELECT ($4::text[])[s] AS position) AS p
        CROSS JOIN LATERAL (SELECT (50 + s)::smallint AS rating) AS r
        ",
    )
    .bind(team)
    .bind(first_id)
    .bind(SEEDED_LEAGUE)
    .bind(EXTRA_POSITIONS.as_slice())
    .execute(pool)
    .await
    .expect("add reserves to a catalog team");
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
    let season: DateTime<Utc> = started.body["season_starts_at"]
        .as_str()
        .expect("season start")
        .parse()
        .expect("timestamp");
    let kickoff = season.with_timezone(&GAME_TIME_ZONE);
    assert_eq!(kickoff.weekday(), Weekday::Fri);
    assert_eq!((kickoff.hour(), kickoff.minute()), (20, 0));
    let wait = season - started_at;
    assert!(
        wait > Duration::days(6) && wait < Duration::days(14),
        "{wait}"
    );

    let ai_club = club_id(&app, &owner, &league, "A 01").await;
    assert_eq!(squad(&app, &owner, &league, &ai_club).await.len(), 26);
    assert_eq!(squad(&app, &owner, &league, &coached).await.len(), 30);
    let released = free_agents(&db.pool).await;
    assert_eq!(released.len(), 4);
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
    let four = reserves.get(4..8).expect("four reserves");
    let early = release(&app, &friend, &league, &mine, &as_refs(four)).await;
    assert_eq!(early.status, StatusCode::CONFLICT);
    assert_eq!(early.body["code"], "league_not_in_preparation");

    assert_eq!(start(&app, &owner, &league).await.status, StatusCode::OK);
    assert_eq!(free_agents(&db.pool).await, Vec::<String>::new());

    let keepers = ids_where(&players, |player| player["primary_position"] == "GOL");
    assert_eq!(keepers.len(), 4);
    let other_players = squad(&app, &friend, &league, &other).await;
    let strangers = ids_where(&other_players, |_| true);
    let too_many = ids_where(&players, |_| true);
    for (ids, status, code) in [
        (keepers.clone(), StatusCode::CONFLICT, "last_at_position"),
        (
            too_many.get(..16).expect("sixteen").to_vec(),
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
            vec![four[0].clone(), four[0].clone()],
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_players",
        ),
    ] {
        let reply = release(&app, &friend, &league, &mine, &as_refs(&ids)).await;
        assert_eq!(reply.status, status, "{}", reply.body);
        assert_eq!(reply.body["code"], code);
    }
    assert_eq!(
        release(&app, &owner, &league, &mine, &as_refs(four))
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

    let cut = release(&app, &friend, &league, &mine, &as_refs(four)).await;
    assert_eq!(cut.status, StatusCode::OK, "{}", cut.body);
    let left = cut.body["players"].as_array().expect("players");
    assert_eq!(left.len(), 26);
    assert!(
        left.iter()
            .all(|player| !four.iter().any(|id| player["id"] == id.as_str()))
    );
    assert_eq!(free_agents(&db.pool).await.len(), 4);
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
    assert_eq!(shown.body["season_starts_at"], Value::Null);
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
    assert_eq!(players.len(), 20);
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
