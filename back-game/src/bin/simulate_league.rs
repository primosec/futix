use std::{
    cmp::Ordering, cmp::Reverse, collections::BTreeMap, env, fs::File, io::BufReader, path::PathBuf,
};

use anyhow::{Context, bail};
use back_game::{
    domain::{
        condition::Condition,
        engine::{self, MatchEvent, MatchReport},
        formation::Formation,
        player::PlayerId,
        position::Position,
        tactic::Tactic,
        team::{MAX_BENCH, SquadPlayer, TeamSheet},
    },
    import::ea::{self, ImportedPlayer},
    telemetry,
};
use rand::{Rng, RngExt, SeedableRng, rngs::ChaCha8Rng};
use uuid::Uuid;

const DEFAULT_LEAGUE: &str = "Premier League";
const DEFAULT_SEED: u64 = 1;
const FORMATION: Formation = Formation::F433;

struct Club {
    name: String,
    starters: [SquadPlayer; 11],
    bench: Vec<SquadPlayer>,
    average_overall: f64,
}

impl Club {
    fn sheet(&self, tactic: Tactic) -> anyhow::Result<TeamSheet> {
        TeamSheet::new(FORMATION, tactic, self.starters.clone(), self.bench.clone())
            .with_context(|| format!("invalid team sheet for {}", self.name))
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Standing {
    won: u32,
    drawn: u32,
    lost: u32,
    goals_for: u32,
    goals_against: u32,
}

impl Standing {
    const fn points(&self) -> u32 {
        self.won * 3 + self.drawn
    }

    fn goal_difference(&self) -> i64 {
        i64::from(self.goals_for) - i64::from(self.goals_against)
    }

    fn record(&mut self, scored: u8, conceded: u8) {
        self.goals_for += u32::from(scored);
        self.goals_against += u32::from(conceded);
        match scored.cmp(&conceded) {
            Ordering::Greater => self.won += 1,
            Ordering::Equal => self.drawn += 1,
            Ordering::Less => self.lost += 1,
        }
    }
}

#[derive(Debug, Default)]
struct Totals {
    matches: u32,
    goals: u32,
    chances: u32,
    shots_on_target: u32,
    injuries: u32,
    home_wins: u32,
    draws: u32,
    away_wins: u32,
    matchup_games: u32,
    matchup_wins: u32,
    matchup_draws: u32,
}

impl Totals {
    fn record(&mut self, report: &MatchReport, home_tactic: Tactic, away_tactic: Tactic) {
        let home_goals = report.home.goals;
        let away_goals = report.away.goals;
        self.matches += 1;
        self.goals += u32::from(home_goals) + u32::from(away_goals);
        self.chances += u32::from(report.home.chances) + u32::from(report.away.chances);
        self.shots_on_target +=
            u32::from(report.home.shots_on_target) + u32::from(report.away.shots_on_target);
        self.injuries += u32::try_from(
            report
                .events
                .iter()
                .filter(|event| matches!(event, MatchEvent::Injury { .. }))
                .count(),
        )
        .unwrap_or(u32::MAX);

        match home_goals.cmp(&away_goals) {
            Ordering::Greater => self.home_wins += 1,
            Ordering::Equal => self.draws += 1,
            Ordering::Less => self.away_wins += 1,
        }

        let favored_margin = if home_tactic.beats(away_tactic) {
            Some(home_goals.cmp(&away_goals))
        } else if away_tactic.beats(home_tactic) {
            Some(away_goals.cmp(&home_goals))
        } else {
            None
        };
        if let Some(margin) = favored_margin {
            self.matchup_games += 1;
            match margin {
                Ordering::Greater => self.matchup_wins += 1,
                Ordering::Equal => self.matchup_draws += 1,
                Ordering::Less => {}
            }
        }
    }
}

fn main() -> anyhow::Result<()> {
    telemetry::init()?;

    let mut args = env::args().skip(1);
    let path = args
        .next()
        .map(PathBuf::from)
        .context("usage: simulate_league <male_players.csv> [league] [seed] [seasons]")?;
    let league = args.next().unwrap_or_else(|| DEFAULT_LEAGUE.to_owned());
    let seed = args
        .next()
        .map(|value| value.parse::<u64>())
        .transpose()
        .context("the seed must be a number")?
        .unwrap_or(DEFAULT_SEED);
    let seasons = args
        .next()
        .map(|value| value.parse::<u32>())
        .transpose()
        .context("the number of seasons must be a number")?
        .unwrap_or(1)
        .max(1);

    let file = File::open(&path).with_context(|| format!("failed to open {}", path.display()))?;
    let report =
        ea::read_players(BufReader::new(file)).context("failed to read the EA player file")?;
    let clubs = clubs_of(&report.players, &league);
    if clubs.len() < 2 {
        bail!("league {league:?} has fewer than two clubs with a full team");
    }

    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut standings = vec![Standing::default(); clubs.len()];
    let mut totals = Totals::default();

    for _ in 0..seasons {
        for (home_index, home) in clubs.iter().enumerate() {
            for (away_index, away) in clubs.iter().enumerate() {
                if home_index == away_index {
                    continue;
                }
                let home_tactic = random_tactic(&mut rng);
                let away_tactic = random_tactic(&mut rng);
                let result = engine::simulate(
                    &home.sheet(home_tactic)?,
                    &away.sheet(away_tactic)?,
                    &mut rng,
                );

                if let Some(standing) = standings.get_mut(home_index) {
                    standing.record(result.home.goals, result.away.goals);
                }
                if let Some(standing) = standings.get_mut(away_index) {
                    standing.record(result.away.goals, result.home.goals);
                }
                totals.record(&result, home_tactic, away_tactic);
            }
        }
    }

    log_summary(&league, seed, seasons, clubs.len(), &totals);
    log_table(&clubs, &standings, seasons);
    Ok(())
}

fn correlation(pairs: &[(f64, f64)]) -> f64 {
    let count = f64::from(u32::try_from(pairs.len()).unwrap_or(u32::MAX));
    if count < 2.0 {
        return 0.0;
    }
    let mean_x = pairs.iter().map(|(x, _)| x).sum::<f64>() / count;
    let mean_y = pairs.iter().map(|(_, y)| y).sum::<f64>() / count;
    let covariance: f64 = pairs.iter().map(|(x, y)| (x - mean_x) * (y - mean_y)).sum();
    let spread_x: f64 = pairs.iter().map(|(x, _)| (x - mean_x).powi(2)).sum();
    let spread_y: f64 = pairs.iter().map(|(_, y)| (y - mean_y).powi(2)).sum();
    let denominator = (spread_x * spread_y).sqrt();
    if denominator <= 0.0 {
        0.0
    } else {
        covariance / denominator
    }
}

fn clubs_of(players: &[ImportedPlayer], league: &str) -> Vec<Club> {
    let mut by_team: BTreeMap<&str, Vec<&ImportedPlayer>> = BTreeMap::new();
    for imported in players.iter().filter(|imported| imported.league == league) {
        by_team
            .entry(imported.team.as_str())
            .or_default()
            .push(imported);
    }
    by_team
        .into_iter()
        .filter_map(|(name, squad)| build_club(name, &squad))
        .collect()
}

fn build_club(name: &str, squad: &[&ImportedPlayer]) -> Option<Club> {
    let mut available: Vec<SquadPlayer> = squad
        .iter()
        .map(|imported| SquadPlayer {
            id: PlayerId::new(Uuid::from_u128(u128::from(imported.ea_id))),
            player: imported.player.clone(),
            condition: Condition::FULL,
        })
        .collect();

    let mut starters = Vec::with_capacity(11);
    for slot in FORMATION.slots() {
        let index = available
            .iter()
            .enumerate()
            .max_by_key(|(_, candidate)| candidate.player.overall_at(slot))
            .map(|(index, _)| index)?;
        starters.push(available.swap_remove(index));
    }

    available.sort_by_key(|candidate| Reverse(candidate.player.overall()));
    let mut bench = Vec::with_capacity(MAX_BENCH);
    if let Some(index) = available
        .iter()
        .position(|candidate| candidate.player.positions().primary() == Position::Gol)
    {
        bench.push(available.remove(index));
    }
    let remaining = MAX_BENCH.saturating_sub(bench.len());
    bench.extend(available.into_iter().take(remaining));

    let total: u32 = starters
        .iter()
        .map(|starter| u32::from(starter.player.overall().value()))
        .sum();
    let starters: [SquadPlayer; 11] = starters.try_into().ok()?;

    Some(Club {
        name: name.to_owned(),
        starters,
        bench,
        average_overall: f64::from(total) / 11.0,
    })
}

fn random_tactic(rng: &mut impl Rng) -> Tactic {
    let index = rng.random_range(0..Tactic::ALL.len());
    Tactic::ALL
        .get(index)
        .copied()
        .unwrap_or(Tactic::Equilibrado)
}

fn per_match(total: u32, matches: u32) -> String {
    if matches == 0 {
        return "0.00".to_owned();
    }
    format!("{:.2}", f64::from(total) / f64::from(matches))
}

fn share(part: u32, whole: u32) -> String {
    if whole == 0 {
        return "0.0".to_owned();
    }
    format!("{:.1}", f64::from(part) * 100.0 / f64::from(whole))
}

fn log_summary(league: &str, seed: u64, seasons: u32, clubs: usize, totals: &Totals) {
    tracing::info!(
        league,
        seed,
        seasons,
        clubs,
        matches = totals.matches,
        "seasons simulated"
    );
    tracing::info!(
        goals = %per_match(totals.goals, totals.matches),
        chances = %per_match(totals.chances, totals.matches),
        shots_on_target = %per_match(totals.shots_on_target, totals.matches),
        injuries = %per_match(totals.injuries, totals.matches),
        "averages per match"
    );
    tracing::info!(
        home_wins = %share(totals.home_wins, totals.matches),
        draws = %share(totals.draws, totals.matches),
        away_wins = %share(totals.away_wins, totals.matches),
        "results in percent"
    );
    let matchup_losses = totals
        .matchup_games
        .saturating_sub(totals.matchup_wins + totals.matchup_draws);
    tracing::info!(
        games = totals.matchup_games,
        favored_wins = %share(totals.matchup_wins, totals.matchup_games),
        draws = %share(totals.matchup_draws, totals.matchup_games),
        favored_losses = %share(matchup_losses, totals.matchup_games),
        "matches where one tactic beats the other, in percent"
    );
}

fn log_table(clubs: &[Club], standings: &[Standing], seasons: u32) {
    let mut rows: Vec<(&Club, &Standing)> = clubs.iter().zip(standings).collect();
    rows.sort_by_key(|(_, standing)| {
        (
            Reverse(standing.points()),
            Reverse(standing.goal_difference()),
            Reverse(standing.goals_for),
        )
    });

    let seasons = f64::from(seasons);
    let pairs: Vec<(f64, f64)> = rows
        .iter()
        .map(|(club, standing)| (club.average_overall, f64::from(standing.points())))
        .collect();
    tracing::info!(
        overall_points_correlation = %format!("{:.2}", correlation(&pairs)),
        "squad strength versus points"
    );

    for (rank, (club, standing)) in rows.into_iter().enumerate() {
        tracing::info!(
            rank = rank + 1,
            club = %club.name,
            points = %format!("{:.1}", f64::from(standing.points()) / seasons),
            won = %format!("{:.1}", f64::from(standing.won) / seasons),
            drawn = %format!("{:.1}", f64::from(standing.drawn) / seasons),
            lost = %format!("{:.1}", f64::from(standing.lost) / seasons),
            goals_for = %format!("{:.1}", f64::from(standing.goals_for) / seasons),
            goals_against = %format!("{:.1}", f64::from(standing.goals_against) / seasons),
            average_overall = %format!("{:.1}", club.average_overall),
            "table per season"
        );
    }
}
