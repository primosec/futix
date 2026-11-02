pub mod invites;
pub mod leagues;
pub mod sessions;
pub mod users;

#[must_use]
pub fn violates(error: &sqlx::Error, constraint: &str) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.constraint() == Some(constraint))
}
