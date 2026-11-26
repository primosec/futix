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
    domain::{
        account::Role,
        attributes::Attributes,
        card::{Card, DETAILED, Foot, GOALKEEPING},
        player::{Player, Positions},
        position::Position,
        rating::Rating,
    },
    import::{
        brasileirao::{self, SquadReport},
        ea::ImportedPlayer,
    },
    services::catalog,
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::{TestDb, database, send, signed_up};

const NOW: &str = "2026-11-04T13:00:00Z";
const SERIE_A: &str = "Brasileirão Série A";
const SERIE_B: &str = "Brasileirão Série B";
const SERIE_C: &str = "Brasileirão Série C";
const POSITIONS: [&str; 16] = [
    "GOL", "LD", "ZAG", "ZAG", "LE", "VOL", "MC", "MC", "MEI", "PD", "PE", "ATA", "ATA", "GOL",
    "ZAG", "MC",
];
const MOVED_STAR: u32 = 190_871;

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

fn squad_player(id: u32, name: Option<&str>, position: &str, rating: u8) -> Value {
    let attributes: serde_json::Map<String, Value> = DETAILED
        .iter()
        .map(|attribute| ((*attribute).to_owned(), json!(rating)))
        .collect();
    let goalkeeping = (position == "GOL").then(|| {
        GOALKEEPING
            .iter()
            .map(|attribute| ((*attribute).to_owned(), json!(rating)))
            .collect::<serde_json::Map<String, Value>>()
    });
    json!({
        "id": id,
        "nome": name,
        "idade": 26,
        "ger": rating,
        "potencial": rating + 4,
        "posicoes": [position],
        "nacionalidade": "Brazil",
        "altura_cm": 180,
        "peso_kg": 76,
        "pe": "right",
        "pe_ruim": 3,
        "dribles": 3,
        "atributos": attributes,
        "goleiro": goalkeeping,
    })
}

fn division(league: &str, level: u8, teams: u32, base_id: u32, strength: u8) -> Value {
    let teams: Vec<Value> = (1..=teams)
        .map(|team| {
            let players: Vec<Value> = if level <= 2 {
                POSITIONS
                    .iter()
                    .zip(1..)
                    .map(|(position, slot)| {
                        let id = base_id + team * 100 + slot;
                        let name = (slot != 16).then(|| format!("Jogador {id}"));
                        let rating = strength - u8::try_from(team).expect("small team number");
                        squad_player(id, name.as_deref(), position, rating)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            json!({"id": base_id + team, "nome": format!("{league} {team:02}"), "jogadores": players})
        })
        .collect();
    json!({"liga": league, "nivel": level, "times": teams})
}

fn report() -> SquadReport {
    let mut serie_a = division(SERIE_A, 1, 20, 500_000, 82);
    serie_a["times"][0]["jogadores"][11] = squad_player(MOVED_STAR, Some("Neymar Jr"), "ATA", 81);
    let mut report = SquadReport::default();
    for file in [
        serie_a,
        division(SERIE_B, 2, 20, 600_000, 72),
        division(SERIE_C, 3, 3, 700_000, 64),
    ] {
        report
            .add(brasileirao::read_division(file.to_string().as_bytes()).expect("valid division"));
    }
    report
}

fn ea_player(ea_id: u32, team: &str) -> ImportedPlayer {
    let rating = Rating::new(87).expect("valid rating");
    ImportedPlayer {
        ea_id,
        ea_overall: rating,
        player: Player::new(
            "Neymar Jr",
            Positions::new(Position::Pe, [Position::Mei]),
            Attributes {
                velocidade: rating,
                finalizacao: rating,
                passe: rating,
                drible: rating,
                defesa: Rating::new(30).expect("valid rating"),
                fisico: rating,
                goleiro: Rating::new(10).expect("valid rating"),
            },
            33,
        )
        .expect("valid player"),
        card: Card {
            detailed: vec![80; 29],
            goalkeeping: None,
            weak_foot: 5,
            skill_moves: 5,
            preferred_foot: Foot::Right,
            height_cm: 175,
            weight_kg: 68,
            play_styles: Vec::new(),
        },
        nation: "Brazil".to_owned(),
        league: "ROSHN Saudi League".to_owned(),
        team: team.to_owned(),
    }
}

async fn star_row(pool: &PgPool) -> (String, String, String, Option<i16>) {
    sqlx::query_as("SELECT league, team, source, ceiling FROM catalog_players WHERE ea_id = $1")
        .bind(i32::try_from(MOVED_STAR).expect("small id"))
        .fetch_one(pool)
        .await
        .expect("moved star")
}

async fn get(app: &Router, session: &str, path: &str) -> Value {
    let reply = send(app, Method::GET, path, Some(session), None).await;
    assert_eq!(reply.status, StatusCode::OK, "{path}: {}", reply.body);
    reply.body
}

async fn imported() -> (TestDb, Router, String) {
    let db = database().await;
    catalog::import(&db.pool, &[ea_player(MOVED_STAR, "Al Hilal")])
        .await
        .expect("ea import");
    let report = report();
    assert_eq!(report.rejected, Vec::new());
    let saved = catalog::import_brasileirao(&db.pool, &report)
        .await
        .expect("brasileirao import");
    assert_eq!((saved.players, saved.teams), (640, 43));
    let app = db.app_at(at(NOW));
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    (db, app, owner)
}

#[tokio::test]
async fn the_imported_squads_become_the_brasileirao_of_the_catalog() {
    let (db, app, owner) = imported().await;
    assert_eq!(
        star_row(&db.pool).await,
        (
            SERIE_A.to_owned(),
            format!("{SERIE_A} 01"),
            "brasileirao".to_owned(),
            Some(85),
        )
    );
    catalog::import(&db.pool, &[ea_player(MOVED_STAR, "Al Hilal")])
        .await
        .expect("ea import again");
    assert_eq!(star_row(&db.pool).await.1, format!("{SERIE_A} 01"));
    let generated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM catalog_players WHERE source = 'brasileirao' AND name NOT LIKE 'Jogador %' AND name <> 'Neymar Jr'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("generated names");
    assert_eq!(generated, 40);

    let leagues = get(&app, &owner, "/v1/catalog/leagues").await;
    let league = |name: &str| {
        leagues["leagues"]
            .as_array()
            .expect("leagues")
            .iter()
            .find(|league| league["name"] == name)
            .cloned()
            .expect("league")
    };
    let first = league(SERIE_A);
    assert_eq!(first["second_division"], SERIE_B);
    assert_eq!(first["third_division"], SERIE_C);
    assert_eq!(
        (
            first["missing_first"].clone(),
            first["missing_second"].clone()
        ),
        (json!(0), json!(0))
    );
    assert_eq!(league(SERIE_C)["clubs"], 3);
    let third = get(
        &app,
        &owner,
        "/v1/catalog/leagues/Brasileir%C3%A3o%20S%C3%A9rie%20C/teams",
    )
    .await;
    let teams = third["teams"].as_array().expect("teams");
    assert_eq!(teams.len(), 3);
    assert!(teams.iter().all(|team| team["players"] == 0));
    db.finish().await;
}

#[tokio::test]
async fn a_brasileirao_league_uses_the_real_squads_and_base_players_below_the_serie_b() {
    let (db, app, owner) = imported().await;
    let created = send(
        &app,
        Method::POST,
        "/v1/leagues",
        Some(&owner),
        Some(json!({"name": "Liga Brasil", "mode": "real", "source_league": SERIE_A})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = created.body["id"].as_str().expect("league id").to_owned();
    let clubs = get(&app, &owner, &format!("/v1/leagues/{id}/clubs")).await;
    let clubs = clubs["clubs"].as_array().expect("clubs").clone();
    assert_eq!(clubs.len(), 40);
    for club in &clubs {
        let expected = if club["division"] == 1 {
            SERIE_A
        } else {
            SERIE_B
        };
        assert_eq!(club["source_league"], expected, "{}", club["name"]);
        assert_eq!(club["players"], 16);
    }
    let ceiling: i16 = sqlx::query_scalar(
        "SELECT p.ceiling FROM players p JOIN catalog_players cp ON cp.id = p.catalog_player_id WHERE cp.ea_id = $1",
    )
    .bind(i32::try_from(MOVED_STAR).expect("small id"))
    .fetch_one(&db.pool)
    .await
    .expect("league copy");
    assert_eq!(ceiling, 85);

    let weakest = clubs
        .iter()
        .filter(|club| club["division"] == 2)
        .min_by(|a, b| {
            a["strength"]
                .as_f64()
                .partial_cmp(&b["strength"].as_f64())
                .expect("strength")
        })
        .expect("a serie b club");
    let replaced = send(
        &app,
        Method::PUT,
        &format!(
            "/v1/leagues/{id}/clubs/{}",
            weakest["id"].as_str().expect("club id")
        ),
        Some(&owner),
        Some(json!({"league": SERIE_C, "team": format!("{SERIE_C} 02")})),
    )
    .await;
    assert_eq!(replaced.status, StatusCode::OK, "{}", replaced.body);
    assert_eq!(replaced.body["name"], format!("{SERIE_C} 02"));
    assert_eq!(replaced.body["players"], 20);
    let from_catalog: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM players WHERE club_id = $1 AND catalog_player_id IS NOT NULL",
    )
    .bind(Uuid::parse_str(weakest["id"].as_str().expect("club id")).expect("uuid"))
    .fetch_one(&db.pool)
    .await
    .expect("squad");
    assert_eq!(from_catalog, 0);

    let unknown = send(
        &app,
        Method::PUT,
        &format!(
            "/v1/leagues/{id}/clubs/{}",
            weakest["id"].as_str().expect("club id")
        ),
        Some(&owner),
        Some(json!({"league": SERIE_C, "team": "Clube Inexistente"})),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown.body["code"], "unknown_team");
    db.finish().await;
}
