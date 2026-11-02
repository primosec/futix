use std::sync::Arc;

use sqlx::PgPool;

use crate::services::throttle::LoginThrottle;

#[derive(Debug, Clone)]
pub struct AppState {
    pub db: PgPool,
    pub throttle: Arc<LoginThrottle>,
}

impl AppState {
    #[must_use]
    pub fn new(db: PgPool) -> Self {
        Self {
            db,
            throttle: Arc::new(LoginThrottle::default()),
        }
    }
}
