#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use back_game::{
    domain::{
        attributes::Attributes,
        card::{Card, Foot},
        player::{Player, Positions},
        position::Position,
        rating::Rating,
    },
    import::ea::ImportedPlayer,
    services::catalog,
};

use common::database;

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
