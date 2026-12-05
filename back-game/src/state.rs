use std::sync::Arc;

use sqlx::PgPool;

use crate::{
    clock::{Clock, SystemClock},
    services::throttle::AuthThrottle,
};

#[derive(Debug, Clone)]
pub struct AppState {
    pub db: PgPool,
    pub throttle: Arc<AuthThrottle>,
    pub clock: Arc<dyn Clock>,
    pub trusted_origins: Arc<[String]>,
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
            throttle: Arc::new(AuthThrottle::default()),
            clock,
            trusted_origins: Arc::from([]),
        }
    }

    #[must_use]
    pub fn trusting(mut self, origins: Vec<String>) -> Self {
        self.trusted_origins = Arc::from(origins);
        self
    }
}
