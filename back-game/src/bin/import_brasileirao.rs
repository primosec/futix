use std::{collections::BTreeMap, env, fs::File, io::BufReader, path::PathBuf};

use anyhow::Context;
use back_game::{
    config::{self, Config},
    db,
    domain::position::Position,
    import::brasileirao::{self, SquadReport},
    services::catalog,
    telemetry,
};
use serde::Deserialize;

const MAX_REJECTIONS_LOGGED: usize = 20;
const INDEX_FILE: &str = "ligas.json";
const SAVE_FLAG: &str = "--save";

#[derive(Debug, Deserialize)]
struct Index {
    ligas: Vec<IndexEntry>,
}

#[derive(Debug, Deserialize)]
struct IndexEntry {
    arquivo: String,
}

#[derive(Debug, Default)]
struct Deviation {
    players: u32,
    total: u32,
    max: u32,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    config::load_dotenv()?;
    telemetry::init()?;

    let mut args = env::args_os().skip(1);
    let folder = args
        .next()
        .map(PathBuf::from)
        .context("usage: import_brasileirao <folder with ligas.json> [--save]")?;
    let save = args.any(|arg| arg == SAVE_FLAG);

    let index_path = folder.join(INDEX_FILE);
    let index: Index = serde_json::from_reader(BufReader::new(
        File::open(&index_path)
            .with_context(|| format!("failed to open {}", index_path.display()))?,
    ))
    .context("failed to read the league index")?;

    let mut report = SquadReport::default();
    for entry in index.ligas {
        let path = folder.join(&entry.arquivo);
        let file =
            File::open(&path).with_context(|| format!("failed to open {}", path.display()))?;
        let division = brasileirao::read_division(BufReader::new(file))
            .with_context(|| format!("failed to read {}", path.display()))?;
        tracing::info!(
            league = division.league(),
            level = division.level(),
            "division read"
        );
        report.add(division);
    }

    let generated = report
        .players
        .iter()
        .filter(|player| player.generated_name)
        .count();
    tracing::info!(
        players = report.players.len(),
        generated_names = generated,
        teams = report.teams.len(),
        rejected = report.rejected.len(),
        "Brasileirao squads parsed"
    );
    for rejected in report.rejected.iter().take(MAX_REJECTIONS_LOGGED) {
        tracing::warn!(id = rejected.id, team = %rejected.team, error = %rejected.error, "player rejected");
    }

    let mut deviations: BTreeMap<Position, Deviation> = BTreeMap::new();
    for player in &report.players {
        let imported = &player.imported;
        let computed = imported.player.overall().value();
        let deviation = u32::from(computed.abs_diff(imported.ea_overall.value()));
        let entry = deviations
            .entry(imported.player.positions().primary())
            .or_default();
        entry.players += 1;
        entry.total += deviation;
        entry.max = entry.max.max(deviation);
    }
    for (position, deviation) in deviations {
        tracing::info!(
            position = position.code(),
            players = deviation.players,
            mean_deviation = %format!("{:.2}", f64::from(deviation.total) / f64::from(deviation.players)),
            max_deviation = deviation.max,
            "computed overall versus source overall"
        );
    }

    if save {
        let config = Config::from_env()?;
        let pool = db::connect(&config.database_url).await?;
        let saved = catalog::import_brasileirao(&pool, &report)
            .await
            .context("failed to save the Brasileirao squads")?;
        pool.close().await;
        tracing::info!(
            players = saved.players,
            teams = saved.teams,
            "Brasileirao squads saved to the catalog"
        );
    }

    Ok(())
}
