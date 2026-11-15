#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::http::{Method, StatusCode};
use back_game::{
    domain::{
        account::Role,
        attributes::Attributes,
        card::{Card, Foot},
        player::{Player, Positions},
        position::Position,
        rating::Rating,
    },
    import::ea::ImportedPlayer,
    services::catalog,
};

use common::{database, send, signed_up};
use serde_json::json;

type CatalogRow = (
    i32,
    String,
    String,
    String,
    Option<i16>,
    Option<i16>,
    Vec<i16>,
);

fn imported(ea_id: u32, name: &str, team: &str, value: u8) -> ImportedPlayer {
    let rating = Rating::new(value).expect("valid rating");
    let attributes = Attributes {
        velocidade: rating,
        finalizacao: rating,
        passe: rating,
        drible: rating,
        defesa: rating,
        fisico: rating,
        goleiro: Rating::new(10).expect("valid rating"),
    };
    ImportedPlayer {
        ea_id,
        ea_overall: rating,
        player: Player::new(
            name,
            Positions::new(Position::Ata, [Position::Pe, Position::Mei]),
            attributes,
            27,
        )
        .expect("valid player"),
        card: Card {
            detailed: vec![value; 29],
            goalkeeping: None,
            weak_foot: 4,
            skill_moves: 5,
            preferred_foot: Foot::Left,
            height_cm: 180,
            weight_kg: 74,
            play_styles: vec!["Rapid".to_owned(), "Quick Step+".to_owned()],
        },
        nation: "Brasil".to_owned(),
        league: "Premier League".to_owned(),
        team: team.to_owned(),
    }
}

#[tokio::test]
async fn importing_twice_updates_the_catalog_instead_of_duplicating_it() {
    let db = database().await;
    let first = [
        imported(1, "Vinícius Atacante", "Time A", 85),
        imported(2, "Ødegaard Meia", "Time B", 80),
    ];
    assert_eq!(catalog::import(&db.pool, &first).await.expect("import"), 2);

    let moved = [imported(1, "Vinícius Atacante", "Time C", 86)];
    catalog::import(&db.pool, &moved).await.expect("import");

    let rows: Vec<(i32, String, String, Vec<String>, i16)> = sqlx::query_as(
        "SELECT ea_id, name, team, alternative_positions, finalizacao FROM catalog_players ORDER BY ea_id",
    )
    .fetch_all(&db.pool)
    .await
    .expect("catalog rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.first(),
        Some(&(
            1,
            "Vinícius Atacante".to_owned(),
            "Time C".to_owned(),
            vec!["PE".to_owned(), "MEI".to_owned()],
            86,
        ))
    );
    assert_eq!(rows.get(1).map(|row| row.1.as_str()), Some("Ødegaard Meia"));
    let card: (Vec<i16>, Vec<i16>, i16, String, i16, Vec<String>) = sqlx::query_as(
        "SELECT detailed, goalkeeping, skill_moves, preferred_foot, height_cm, play_styles FROM catalog_players WHERE ea_id = 1",
    )
    .fetch_one(&db.pool)
    .await
    .expect("card");
    assert_eq!(card.0, vec![86; 29]);
    assert_eq!(card.1, Vec::<i16>::new());
    assert_eq!((card.2, card.3.as_str(), card.4), (5, "left", 180));
    assert_eq!(card.5, ["Rapid", "Quick Step+"]);
    db.finish().await;
}

#[tokio::test]
async fn a_new_import_keeps_what_the_editor_changed() {
    let db = database().await;
    catalog::import(
        &db.pool,
        &[
            imported(1, "Vinícius Atacante", "Time A", 85),
            imported(2, "Ødegaard Meia", "Time B", 80),
        ],
    )
    .await
    .expect("import");
    let app = db.app_at("2026-11-04T13:00:00Z".parse().expect("valid timestamp"));
    let admin = signed_up(&db, &app, "admin@exemplo.com", Role::Admin).await;
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM catalog_players WHERE ea_id = 1")
        .fetch_one(&db.pool)
        .await
        .expect("catalog player");
    let edited = send(
        &app,
        Method::PUT,
        &format!("/v1/editor/players/{id}"),
        Some(&admin),
        Some(json!({
            "name": "Vinícius Editado",
            "age": 24,
            "primary_position": "PE",
            "ratings": {
                "velocidade": 90, "finalizacao": 84, "passe": 80, "drible": 88,
                "defesa": 30, "fisico": 70, "goleiro": 10
            },
            "nation": "Brasil",
            "league": "Brasileirão Série A",
            "team": "Time Editado",
            "ceiling": 92,
        })),
    )
    .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);

    let again = [
        imported(1, "Vinícius Atacante", "Time C", 86),
        imported(2, "Ødegaard Meia", "Time D", 81),
    ];
    assert_eq!(catalog::import(&db.pool, &again).await.expect("import"), 1);
    let rows: Vec<CatalogRow> =
        sqlx::query_as(
            "SELECT ea_id, name, league, team, ceiling, ea_overall, detailed FROM catalog_players ORDER BY ea_id",
        )
        .fetch_all(&db.pool)
        .await
        .expect("catalog rows");
    assert_eq!(
        rows.first(),
        Some(&(
            1,
            "Vinícius Editado".to_owned(),
            "Brasileirão Série A".to_owned(),
            "Time Editado".to_owned(),
            Some(92),
            Some(85),
            Vec::new(),
        ))
    );
    assert_eq!(
        rows.get(1).map(|row| (row.3.as_str(), row.5)),
        Some(("Time D", Some(81)))
    );
    db.finish().await;
}
