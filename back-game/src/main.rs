use std::net::SocketAddr;

use anyhow::Context;
use back_game::{
    config::{self, Config},
    db, http, scheduler,
    state::AppState,
    telemetry,
};
use tokio::{net::TcpListener, sync::watch};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    config::load_dotenv()?;
    telemetry::init()?;

    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url).await?;

    let state = AppState::new(pool.clone()).trusting(config.trusted_origins);
    let (stop, stopped) = watch::channel(false);
    let scheduler = tokio::spawn(scheduler::run(pool.clone(), state.clock.clone(), stopped));

    let listener = TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "server listening");

    axum::serve(
        listener,
        http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("server error")?;

    if stop.send(true).is_err() {
        tracing::warn!("scheduler was already stopped");
    }
    scheduler.await.context("scheduler task failed")?;
    pool.close().await;
    tracing::info!("server stopped");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
