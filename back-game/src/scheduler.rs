use std::{sync::Arc, time::Duration};

use sqlx::PgPool;
use tokio::{
    sync::watch,
    time::{self, MissedTickBehavior},
};

use crate::{
    clock::Clock,
    services::{auction, matchdays, turnover},
};

pub const TICK: Duration = Duration::from_secs(30);

pub async fn run(pool: PgPool, clock: Arc<dyn Clock>, mut shutdown: watch::Receiver<bool>) {
    let mut interval = time::interval(TICK);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    tracing::info!(tick_seconds = TICK.as_secs(), "scheduler started");
    loop {
        tokio::select! {
            _ = interval.tick() => {
                match auction::run_due(&pool, clock.now()).await {
                    Ok(tick) if tick.is_idle() => {}
                    Ok(tick) => tracing::info!(
                        lots_opened = tick.lots_opened,
                        lots_closed = tick.lots_closed,
                        offers_answered = tick.offers_answered,
                        "auction tick"
                    ),
                    Err(error) => tracing::error!(error = ?error, "auction tick failed"),
                }
                match matchdays::run_due(&pool, clock.now()).await {
                    Ok(tick) if tick.is_idle() => {}
                    Ok(tick) => tracing::info!(
                        seasons_started = tick.seasons_started,
                        days_played = tick.days_played,
                        "scheduler tick"
                    ),
                    Err(error) => tracing::error!(error = ?error, "scheduler tick failed"),
                }
                match turnover::run_due(&pool, clock.now()).await {
                    Ok(0) => {}
                    Ok(seasons_turned) => tracing::info!(seasons_turned, "turnover tick"),
                    Err(error) => tracing::error!(error = ?error, "turnover tick failed"),
                }
            }
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
        }
    }
    tracing::info!("scheduler stopped");
}
