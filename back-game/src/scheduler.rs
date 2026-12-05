use std::{sync::Arc, time::Duration};

use sqlx::PgPool;
use tokio::{
    sync::watch,
    time::{self, MissedTickBehavior},
};

use crate::{
    clock::Clock,
    services::{accounts, auction, matchdays, turnover},
};

pub const TICK: Duration = Duration::from_secs(30);
pub const PURGE_EVERY: Duration = Duration::from_hours(1);

pub async fn run(pool: PgPool, clock: Arc<dyn Clock>, mut shutdown: watch::Receiver<bool>) {
    let mut interval = time::interval(TICK);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut purge = time::interval(PURGE_EVERY);
    purge.set_missed_tick_behavior(MissedTickBehavior::Delay);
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
                    Err(error) => tracing::error!(error = %crate::telemetry::causes(&error), "auction tick failed"),
                }
                match matchdays::run_due(&pool, clock.now()).await {
                    Ok(tick) if tick.is_idle() => {}
                    Ok(tick) => tracing::info!(
                        seasons_started = tick.seasons_started,
                        days_played = tick.days_played,
                        "scheduler tick"
                    ),
                    Err(error) => tracing::error!(error = %crate::telemetry::causes(&error), "scheduler tick failed"),
                }
                match turnover::run_due(&pool, clock.now()).await {
                    Ok(0) => {}
                    Ok(seasons_turned) => tracing::info!(seasons_turned, "turnover tick"),
                    Err(error) => tracing::error!(error = %crate::telemetry::causes(&error), "turnover tick failed"),
                }
            }
            _ = purge.tick() => {
                match accounts::purge_expired(&pool).await {
                    Ok(purged) if purged.is_empty() => {}
                    Ok(purged) => tracing::info!(
                        sessions = purged.sessions,
                        invites = purged.invites,
                        "expired access purged"
                    ),
                    Err(error) => tracing::error!(error = %crate::telemetry::causes(&error), "purge failed"),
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
