use std::sync::Arc;

use sqlx::PgPool;

use crate::{
    clock::{Clock, SystemClock},
    services::throttle::LoginThrottle,
};

#[derive(Debug, Clone)]
pub struct AppState {
    pub db: PgPool,
    pub throttle: Arc<LoginThrottle>,
    pub clock: Arc<dyn Clock>,
}

impl AppState {
    #[must_use]
    pub fn new(db: PgPool) -> Self {
        Self::with_clock(db, Arc::new(SystemClock))
    }

    #[must_use]
    pub fn with_clock(db: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            throttle: Arc::new(LoginThrottle::default()),
            clock,
        }
    }
}
