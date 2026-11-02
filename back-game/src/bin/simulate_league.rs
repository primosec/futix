use std::{
    cmp::{Ordering, Reverse},
    collections::BTreeMap,
    env,
    fs::File,
    io::BufReader,
    path::PathBuf,
};

use anyhow::{Context, bail};
use back_game::{
    domain::{
        condition::Condition,
        engine::{self, MatchEvent, MatchReport, Side},
        fixtures::double_round_robin,
        formation::Formation,
        player::PlayerId,
        position::Position,
        progression::Progress,
        roster::{Roster, RosterPlayer},
        tactic::Tactic,
        team::{SquadPlayer, TeamSheet},
    },
    import::ea::{self, ImportedPlayer},
    telemetry,
};
use rand::{Rng, RngExt, SeedableRng, rngs::ChaCha8Rng};
use uuid::Uuid;

const DEFAULT_LEAGUE: &str = "Premier League";
const DEFAULT_SEED: u64 = 1;
const FORMATION: Formation = Formation::F433;
const ROUNDS_PER_WEEK: usize = 6;
const LOW_CONDITION: u8 = 80;
const REGULAR_STARTER_PERCENT: u32 = 50;
const TOP_RISERS: usize = 5;
const STARTERS: usize = 11;

struct Club {
    name: String,
    roster: Roster,
    average_overall: f64,
}

struct Origin {
    name: String,
    club: usize,
    overall: u8,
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
    matches_out: u32,
    home_wins: u32,
    draws: u32,
    away_wins: u32,
    matchup_games: u32,
    matchup_wins: u32,
    matchup_draws: u32,
}

impl Totals {
    fn record(&mut self, report: &MatchReport, home_tactic: Tactic, away_tactic: Tactic) {
        let (home_goals, away_goals) = (report.home.goals, report.away.goals);
        self.matches += 1;
        self.goals += u32::from(home_goals) + u32::from(away_goals);
        self.chances += u32::from(report.home.chances) + u32::from(report.away.chances);
        self.shots_on_target +=
            u32::from(report.home.shots_on_target) + u32::from(report.away.shots_on_target);
        for event in &report.events {
            if let MatchEvent::Injury { matches_out, .. } = event {
                self.injuries += 1;
                self.matches_out += u32::from(*matches_out);
            }
        }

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

#[derive(Debug, Default)]
struct SquadMetrics {
    starters_fielded: u32,
    starter_condition_total: u32,
    starters_below_low: u32,
    club_matches: BTreeMap<usize, u32>,
    starts: BTreeMap<(usize, Position, PlayerId), u32>,
}

impl SquadMetrics {
    fn record_lineup(&mut self, club: usize, sheet: &TeamSheet) {
        *self.club_matches.entry(club).or_default() += 1;
        for (slot, starter) in FORMATION.slots().into_iter().zip(sheet.starters()) {
            let condition = starter.condition.value();
            self.starters_fielded += 1;
            self.starter_condition_total += u32::from(condition);
            if condition < LOW_CONDITION {
                self.starters_below_low += 1;
            }
            *self.starts.entry((club, slot, starter.id)).or_default() += 1;
        }
    }

    fn starts_of(&self, player: PlayerId) -> u32 {
        self.starts
            .iter()
            .filter(|((_, _, id), _)| *id == player)
            .map(|(_, count)| *count)
            .sum()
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
    let seed = parse_or(args.next(), DEFAULT_SEED).context("the seed must be a number")?;
    let seasons = parse_or(args.next(), 1_u32)
        .context("the number of seasons must be a number")?
        .max(1);

    let file = File::open(&path).with_context(|| format!("failed to open {}", path.display()))?;
    let report =
        ea::read_players(BufReader::new(file)).context("failed to read the EA player file")?;

    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut clubs = clubs_of(&report.players, &league, &mut rng);
    if clubs.len() < 2 {
        bail!("league {league:?} has fewer than two clubs with a full team");
    }
    let origins = origins_of(&clubs);

    let mut standings = vec![Standing::default(); clubs.len()];
    let mut totals = Totals::default();
    let mut metrics = SquadMetrics::default();
    for _ in 0..seasons {
        play_season(
            &mut clubs,
            &mut standings,
            &mut totals,
            &mut metrics,
            &mut rng,
        )?;
    }

    log_summary(&league, seed, seasons, clubs.len(), &totals);
    log_squads(&clubs, &metrics, &totals, seasons);
    log_progression(&clubs, &origins, &metrics);
    log_table(&clubs, &standings, seasons);
    Ok(())
}

fn parse_or<T: std::str::FromStr>(value: Option<String>, default: T) -> Result<T, T::Err> {
    value.map_or(Ok(default), |value| value.parse())
}

fn play_season(
    clubs: &mut [Club],
    standings: &mut [Standing],
    totals: &mut Totals,
    metrics: &mut SquadMetrics,
    rng: &mut impl Rng,
) -> anyhow::Result<()> {
    for club in clubs.iter_mut() {
        club.roster.start_season();
    }

    for (round_index, round) in double_round_robin(clubs.len()).iter().enumerate() {
        let mut played = vec![false; clubs.len()];
        for &(home, away) in round {
            let home_tactic = random_tactic(rng);
            let away_tactic = random_tactic(rng);
            let home_sheet = sheet_for(clubs, home, home_tactic)?;
            let away_sheet = sheet_for(clubs, away, away_tactic)?;
            let report = engine::simulate(&home_sheet, &away_sheet, rng);

            metrics.record_lineup(home, &home_sheet);
            metrics.record_lineup(away, &away_sheet);
            for (index, sheet, side) in [
                (home, &home_sheet, Side::Home),
                (away, &away_sheet, Side::Away),
            ] {
                if let Some(club) = clubs.get_mut(index) {
                    club.roster.settle(sheet, &report, side);
                }
                if let Some(flag) = played.get_mut(index) {
                    *flag = true;
                }
            }
            if let Some(standing) = standings.get_mut(home) {
                standing.record(report.home.goals, report.away.goals);
            }
            if let Some(standing) = standings.get_mut(away) {
                standing.record(report.away.goals, report.home.goals);
            }
            totals.record(&report, home_tactic, away_tactic);
        }

        for (club, played) in clubs.iter_mut().zip(&played) {
            if !played {
                club.roster.rest_day();
            }
        }
        if (round_index + 1) % ROUNDS_PER_WEEK == 0 {
            for club in clubs.iter_mut() {
                club.roster.rest_day();
            }
        }
    }
    Ok(())
}

fn sheet_for(clubs: &[Club], index: usize, tactic: Tactic) -> anyhow::Result<TeamSheet> {
    let club = clubs.get(index).context("club index out of range")?;
    club.roster
        .pick_lineup(FORMATION, tactic)
        .with_context(|| format!("no lineup for {}", club.name))
}

fn clubs_of(players: &[ImportedPlayer], league: &str, rng: &mut impl Rng) -> Vec<Club> {
    let mut by_team: BTreeMap<&str, Vec<&ImportedPlayer>> = BTreeMap::new();
    for imported in players.iter().filter(|imported| imported.league == league) {
        by_team
            .entry(imported.team.as_str())
            .or_default()
            .push(imported);
    }

    by_team
        .into_iter()
        .filter(|(_, squad)| squad.len() >= STARTERS)
        .map(|(name, squad)| {
            let players: Vec<RosterPlayer> = squad
                .iter()
                .map(|imported| RosterPlayer {
                    squad: SquadPlayer {
                        id: PlayerId::new(Uuid::from_u128(u128::from(imported.ea_id))),
                        player: imported.player.clone(),
                        condition: Condition::FULL,
                    },
                    progress: Progress::rolled_for(&imported.player, rng),
                    injured_for: 0,
                })
                .collect();
            let mut overalls: Vec<u32> = players
                .iter()
                .map(|player| u32::from(player.squad.player.overall().value()))
                .collect();
            overalls.sort_unstable_by_key(|overall| Reverse(*overall));
            let top: u32 = overalls.iter().take(STARTERS).sum();
            Club {
                name: name.to_owned(),
                roster: Roster::new(players),
                average_overall: f64::from(top) / 11.0,
            }
        })
        .collect()
}

fn origins_of(clubs: &[Club]) -> BTreeMap<PlayerId, Origin> {
    clubs
        .iter()
        .enumerate()
        .flat_map(|(club, entry)| {
            entry.roster.players().iter().map(move |player| {
                (
                    player.squad.id,
                    Origin {
                        name: player.squad.player.name().to_owned(),
                        club,
                        overall: player.squad.player.overall().value(),
                    },
                )
            })
        })
        .collect()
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

fn log_squads(clubs: &[Club], metrics: &SquadMetrics, totals: &Totals, seasons: u32) {
    tracing::info!(
        average_starter_condition = %per_match(metrics.starter_condition_total, metrics.starters_fielded),
        starters_below_80_percent = %share(metrics.starters_below_low, metrics.starters_fielded),
        "condition at kickoff"
    );
    let club_seasons = u32::try_from(clubs.len()).unwrap_or(u32::MAX) * seasons;
    tracing::info!(
        injuries_per_club_season = %per_match(totals.injuries, club_seasons),
        average_matches_out = %per_match(totals.matches_out, totals.injuries),
        "injuries"
    );

    let mut positions: Vec<Position> = FORMATION.slots().to_vec();
    positions.dedup();
    for position in positions {
        let slots = FORMATION
            .slots()
            .into_iter()
            .filter(|slot| *slot == position)
            .count();
        let mut shares = Vec::new();
        for (club, matches) in &metrics.club_matches {
            let mut counts: Vec<u32> = metrics
                .starts
                .iter()
                .filter(|((index, slot, _), _)| index == club && *slot == position)
                .map(|(_, count)| *count)
                .collect();
            counts.sort_unstable_by_key(|count| Reverse(*count));
            let top: u32 = counts.iter().take(slots).sum();
            let capacity = matches * u32::try_from(slots).unwrap_or(1);
            shares.push(f64::from(top) / f64::from(capacity.max(1)));
        }
        let count = f64::from(u32::try_from(shares.len()).unwrap_or(1).max(1));
        let average = shares.iter().sum::<f64>() / count * 100.0;
        tracing::info!(
            position = position.code(),
            regular_starters_share = %format!("{average:.1}"),
            "share of matches started by the usual starters"
        );
    }
}

fn log_progression(clubs: &[Club], origins: &BTreeMap<PlayerId, Origin>, metrics: &SquadMetrics) {
    let mut gains: Vec<(i32, &Origin, u8, u8)> = Vec::new();
    let mut regular_total = 0_i32;
    let mut regular_count = 0_i32;

    for club in clubs {
        for player in club.roster.players() {
            let Some(origin) = origins.get(&player.squad.id) else {
                continue;
            };
            let now = player.squad.player.overall().value();
            let gain = i32::from(now) - i32::from(origin.overall);
            let matches = metrics.club_matches.get(&origin.club).copied().unwrap_or(0);
            if metrics.starts_of(player.squad.id) * 100 >= matches * REGULAR_STARTER_PERCENT {
                regular_total += gain;
                regular_count += 1;
            }
            gains.push((gain, origin, now, player.progress.ceiling().value()));
        }
    }

    tracing::info!(
        regular_starters = regular_count,
        average_overall_gain = %format!("{:.2}", f64::from(regular_total) / f64::from(regular_count.max(1))),
        "progression of players who started at least half the matches"
    );

    gains.sort_by_key(|(gain, ..)| Reverse(*gain));
    for (gain, origin, now, ceiling) in gains.into_iter().take(TOP_RISERS) {
        let club = clubs.get(origin.club).map_or("", |club| club.name.as_str());
        tracing::info!(
            player = %origin.name,
            club,
            from = origin.overall,
            to = now,
            gain,
            ceiling,
            "top riser"
        );
    }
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
