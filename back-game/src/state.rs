use sqlx::PgPool;

#[derive(Debug, Clone)]
pub struct AppState {
    pub db: PgPool,
}

impl AppState {
    #[must_use]
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}
