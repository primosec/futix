#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use back_game::{
    domain::{
        attributes::Attributes,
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
    db.finish().await;
}
