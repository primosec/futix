pub mod auction;
pub mod cards;
pub mod catalog;
pub mod editor;
pub mod friendlies;
pub mod invites;
pub mod leagues;
pub mod ledger;
pub mod lineups;
pub mod offers;
pub mod reports;
pub mod seasons;
pub mod sessions;
pub mod titles;
pub mod users;
pub mod world;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratings {
    pub velocidade: i16,
    pub finalizacao: i16,
    pub passe: i16,
    pub drible: i16,
    pub defesa: i16,
    pub fisico: i16,
    pub goleiro: i16,
}

#[must_use]
pub fn violates(error: &sqlx::Error, constraint: &str) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.constraint() == Some(constraint))
}
