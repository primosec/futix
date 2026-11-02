mod auction;
mod metrics;
mod report;
mod season;

use std::{env, fs::File, io::BufReader, path::PathBuf};

use anyhow::{Context, bail};
use back_game::{import::ea, telemetry};
use rand::{SeedableRng, rngs::ChaCha8Rng};

use crate::{auction::Pool, metrics::Metrics};

const DEFAULT_LEAGUE: &str = "Premier League";
const DEFAULT_SEED: u64 = 1;

fn main() -> anyhow::Result<()> {
    telemetry::init()?;

    let mut args = env::args().skip(1);
    let path = args
        .next()
        .map(PathBuf::from)
        .context("usage: simulate_league <male_players.csv> [league] [seed] [seasons]")?;
    let league = args.next().unwrap_or_else(|| DEFAULT_LEAGUE.to_owned());
    let seed = parse_or(args.next(), DEFAULT_SEED).context("the seed must be a number")?;
    let seasons = parse_or(args.next(), 1_u32)
        .context("the number of seasons must be a number")?
        .max(1);

    let file = File::open(&path).with_context(|| format!("failed to open {}", path.display()))?;
    let imported =
        ea::read_players(BufReader::new(file)).context("failed to read the EA player file")?;

    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut pool = Pool::foreign(&imported.players, &league, &mut rng);
    let mut clubs = season::clubs_of(&imported.players, &league, &mut pool, &mut rng);
    if clubs.len() < 2 {
        bail!("league {league:?} has fewer than two clubs with a full team");
    }
    let origins = report::origins_of(&clubs);
    let initial_age = report::average_age(&clubs);

    let mut metrics = Metrics::new(clubs.len());
    for index in 0..seasons {
        season::play_season(&mut clubs, &mut pool, index, &mut metrics, &mut rng)?;
    }

    report::log_summary(&league, seed, seasons, clubs.len(), &metrics.totals);
    report::log_squads(&clubs, &metrics, seasons);
    report::log_development(&clubs, &metrics, seasons);
    report::log_progression(&clubs, &origins, &metrics);
    report::log_youth(&clubs, &metrics, seasons);
    report::log_career(&clubs, &metrics, seasons, initial_age);
    report::log_cup(&clubs, &metrics);
    report::log_market(&clubs, &metrics, &pool, seasons);
    report::log_finance(&metrics.finance);
    report::log_seasons(&clubs, &metrics);
    report::log_table(&clubs, &metrics.table, seasons);
    Ok(())
}

fn parse_or<T: std::str::FromStr>(value: Option<String>, default: T) -> Result<T, T::Err> {
    value.map_or(Ok(default), |value| value.parse())
}
