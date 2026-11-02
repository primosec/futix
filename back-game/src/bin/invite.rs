use std::io::{self, Write};

use anyhow::Context;
use back_game::{
    config::{self, Config},
    db,
    domain::account::Role,
    services::accounts::{self, INVITE_VALID_DAYS},
    telemetry,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    config::load_dotenv()?;
    telemetry::init()?;

    let role = match std::env::args().nth(1) {
        Some(raw) => Role::parse(&raw).context("usage: invite [player|admin]")?,
        None => Role::Player,
    };

    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url).await?;
    let token = accounts::bootstrap_invite(&pool, role).await?;
    pool.close().await;

    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "Convite de {role} criado. Vale por {INVITE_VALID_DAYS} dias e serve para um cadastro."
    )?;
    writeln!(stdout, "Codigo do convite: {}", token.expose())?;
    Ok(())
}
