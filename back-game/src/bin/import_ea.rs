use std::{collections::BTreeMap, env, fs::File, io::BufReader, path::PathBuf};

use anyhow::Context;
use back_game::{domain::position::Position, import::ea, telemetry};

const MAX_REJECTIONS_LOGGED: usize = 20;

#[derive(Debug, Default)]
struct Deviation {
    players: u32,
    total: u32,
    max: u32,
}

fn main() -> anyhow::Result<()> {
    telemetry::init()?;

    let path = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .context("usage: import_ea <path to male_players.csv>")?;
    let file = File::open(&path).with_context(|| format!("failed to open {}", path.display()))?;
    let report =
        ea::read_players(BufReader::new(file)).context("failed to read the EA player file")?;

    tracing::info!(
        imported = report.players.len(),
        rejected = report.rejected.len(),
        "EA player file parsed"
    );
    for rejected in report.rejected.iter().take(MAX_REJECTIONS_LOGGED) {
        tracing::warn!(line = rejected.line, error = %rejected.error, "row rejected");
    }

    let mut deviations: BTreeMap<Position, Deviation> = BTreeMap::new();
    for imported in &report.players {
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
            "computed overall versus EA overall"
        );
    }

    Ok(())
}
