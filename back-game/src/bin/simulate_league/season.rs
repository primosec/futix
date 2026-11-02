use std::collections::BTreeMap;

use anyhow::Context;
use back_game::{
    domain::{
        academy,
        calendar::{self, Matchday, Weekday},
        condition::Condition,
        cup::{CUP_CLUBS, CUP_STAGES, Cup},
        economy::{
            self, CUP_CHAMPION_PRIZE, CUP_RUNNER_UP_PRIZE, Competition, Money, Outcome, Venue,
        },
        engine::{self, MatchReport, Side},
        fixtures::{Round, double_round_robin},
        formation::Formation,
        player::PlayerId,
        progression::Progress,
        roster::{MAX_SQUAD, Roster, RosterPlayer},
        standings::{self, Standing},
        tactic::Tactic,
        team::{SquadPlayer, TeamSheet},
    },
    import::ea::ImportedPlayer,
};
use rand::{Rng, RngExt};
use uuid::Uuid;

use crate::metrics::{Ledger, Metrics, Prospect, SeasonSummary, correlation};

pub const FORMATION: Formation = Formation::F433;
const STARTERS: usize = 11;

pub struct Club {
    pub name: String,
    pub roster: Roster,
    pub initial_strength: f64,
    balance: Money,
    prizes_due: Money,
}

pub fn clubs_of(players: &[ImportedPlayer], league: &str, rng: &mut impl Rng) -> Vec<Club> {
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
            let players = squad
                .iter()
                .map(|imported| {
                    RosterPlayer::new(
                        SquadPlayer {
                            id: PlayerId::new(Uuid::from_u128(u128::from(imported.ea_id))),
                            player: imported.player.clone(),
                            condition: Condition::FULL,
                        },
                        Progress::rolled_for(&imported.player, rng),
                    )
                })
                .collect();
            let mut roster = Roster::new(players);
            roster.trim_to(MAX_SQUAD, None);
            Club {
                name: name.to_owned(),
                initial_strength: average_strength(strength(&roster)),
                roster,
                balance: Money::ZERO,
                prizes_due: Money::ZERO,
            }
        })
        .collect()
}

pub fn play_season(
    clubs: &mut [Club],
    season: u32,
    metrics: &mut Metrics,
    rng: &mut impl Rng,
) -> anyhow::Result<()> {
    promote_prospects(clubs, season, metrics, rng)?;
    let (strengths, ledgers) = open_books(clubs);

    let rounds = double_round_robin(clubs.len());
    let cup_stages = if clubs.len() >= CUP_CLUBS {
        CUP_STAGES
    } else {
        0
    };
    let first_half = rounds.len() / 2;
    let count = clubs.len();
    let mut state = Season {
        clubs,
        metrics,
        table: vec![Standing::default(); count],
        ledgers,
        away_this_week: vec![0; count],
        played_today: vec![false; count],
        cup: None,
        seeds: Vec::new(),
    };

    for day in calendar::season(rounds.len(), cup_stages) {
        match day.matchday {
            Matchday::League(index) => {
                let round = rounds.get(index).context("league round out of range")?;
                state.play_league_round(round, rng)?;
                if cup_stages > 0 && index + 1 == first_half {
                    state.draw_cup()?;
                }
            }
            Matchday::Cup(_) => state.play_cup_round(rng)?,
            Matchday::Rest => {}
        }
        state.end_day(day.weekday);
    }
    state.close(season, &strengths);
    Ok(())
}

fn promote_prospects(
    clubs: &mut [Club],
    season: u32,
    metrics: &mut Metrics,
    rng: &mut impl Rng,
) -> anyhow::Result<()> {
    for club in clubs.iter_mut() {
        club.roster.start_season();
        let (player, progress) = academy::prospect(rng).context("failed to create a prospect")?;
        let id = PlayerId::new(Uuid::from_u128(rng.random()));
        metrics.youth.promoted(
            id,
            Prospect {
                season,
                overall: player.overall().value(),
                ceiling: progress.ceiling().value(),
            },
        );
        let prospect = RosterPlayer::new(
            SquadPlayer {
                id,
                player,
                condition: Condition::FULL,
            },
            progress,
        );
        let released = club.roster.promote(prospect);
        metrics.youth.released(&released);
    }
    Ok(())
}

fn open_books(clubs: &mut [Club]) -> (Vec<u32>, Vec<Ledger>) {
    let strengths: Vec<u32> = clubs.iter().map(|club| strength(&club.roster)).collect();
    let budgets = economy::fixed_budgets(&strengths);
    let ledgers = clubs
        .iter_mut()
        .zip(&budgets)
        .map(|(club, budget)| {
            club.balance = economy::opening_balance(club.balance, *budget, club.prizes_due);
            club.prizes_due = Money::ZERO;
            Ledger {
                opening: club.balance,
                fixed_budget: *budget,
                ..Ledger::default()
            }
        })
        .collect();
    (strengths, ledgers)
}

struct Season<'a> {
    clubs: &'a mut [Club],
    metrics: &'a mut Metrics,
    table: Vec<Standing>,
    ledgers: Vec<Ledger>,
    away_this_week: Vec<u32>,
    played_today: Vec<bool>,
    cup: Option<Cup<usize>>,
    seeds: Vec<usize>,
}

impl Season<'_> {
    fn play_league_round(&mut self, round: &Round, rng: &mut impl Rng) -> anyhow::Result<()> {
        for &(home, away) in round {
            let report = self.play(home, away, Competition::League, rng)?;
            if let Some(standing) = self.table.get_mut(home) {
                standing.record(report.home.goals, report.away.goals);
            }
            if let Some(standing) = self.table.get_mut(away) {
                standing.record(report.away.goals, report.home.goals);
            }
        }
        Ok(())
    }

    fn draw_cup(&mut self) -> anyhow::Result<()> {
        let order = standings::ranking(&self.table);
        let qualified: [usize; CUP_CLUBS] = order
            .get(..CUP_CLUBS)
            .context("not enough clubs for the cup")?
            .try_into()?;
        self.seeds = qualified.to_vec();
        self.cup = Some(Cup::new(qualified));
        Ok(())
    }

    fn play_cup_round(&mut self, rng: &mut impl Rng) -> anyhow::Result<()> {
        let ties = self.cup.as_ref().map(Cup::ties).unwrap_or_default();
        let mut winners = Vec::with_capacity(ties.len());
        for tie in ties {
            let report = self.play(tie.home, tie.away, Competition::Cup, rng)?;
            self.metrics.cup.record_tie(&report);
            winners.push(report.winner().context("a cup match always has a winner")?);
        }
        if let Some(cup) = self.cup.as_mut() {
            cup.advance(&winners)?;
        }
        Ok(())
    }

    fn play(
        &mut self,
        home: usize,
        away: usize,
        competition: Competition,
        rng: &mut impl Rng,
    ) -> anyhow::Result<MatchReport> {
        let home_tactic = random_tactic(rng);
        let away_tactic = random_tactic(rng);
        let home_sheet = self.sheet(home, home_tactic)?;
        let away_sheet = self.sheet(away, away_tactic)?;
        let report = match competition {
            Competition::League => engine::simulate(&home_sheet, &away_sheet, rng),
            Competition::Cup => engine::simulate_knockout(&home_sheet, &away_sheet, rng),
        };

        self.metrics.squads.record_lineup(home, &home_sheet);
        self.metrics.squads.record_lineup(away, &away_sheet);
        if competition == Competition::League {
            self.metrics
                .totals
                .record(&report, home_tactic, away_tactic);
        }

        for (index, sheet, side, venue) in [
            (home, &home_sheet, Side::Home, Venue::Home),
            (away, &away_sheet, Side::Away, Venue::Away),
        ] {
            let income = economy::match_income(competition, venue, outcome(&report, side));
            if let Some(club) = self.clubs.get_mut(index) {
                self.metrics
                    .development
                    .record(club.roster.settle(sheet, &report, side));
                club.balance += income.total();
            }
            if let Some(ledger) = self.ledgers.get_mut(index) {
                ledger.tickets += income.tickets;
                ledger.sponsorship += income.sponsorship;
            }
            if let Some(flag) = self.played_today.get_mut(index) {
                *flag = true;
            }
        }
        if let Some(count) = self.away_this_week.get_mut(away) {
            *count += 1;
        }
        Ok(report)
    }

    fn sheet(&self, index: usize, tactic: Tactic) -> anyhow::Result<TeamSheet> {
        let club = self.clubs.get(index).context("club index out of range")?;
        club.roster
            .pick_lineup(FORMATION, tactic)
            .with_context(|| format!("no lineup for {}", club.name))
    }

    fn end_day(&mut self, weekday: Weekday) {
        for (club, played) in self.clubs.iter_mut().zip(&self.played_today) {
            if !played {
                club.roster.rest_day();
            }
        }
        self.played_today.fill(false);

        if weekday == Weekday::Sunday {
            for ((club, ledger), away) in self
                .clubs
                .iter_mut()
                .zip(&mut self.ledgers)
                .zip(&mut self.away_this_week)
            {
                let expense = economy::weekly_expenses(*away);
                club.balance -= expense;
                ledger.expenses += expense;
                *away = 0;
            }
        }
    }

    fn close(mut self, season: u32, strengths: &[u32]) {
        let order = standings::ranking(&self.table);
        let count = self.clubs.len();
        for (position, &index) in order.iter().enumerate() {
            let prize = economy::league_prize(position + 1, count);
            self.award(index, prize, Competition::League);
        }

        let mut cup_champion = None;
        if let Some(cup) = self.cup.take() {
            if let Some(champion) = cup.champion() {
                self.award(champion, CUP_CHAMPION_PRIZE, Competition::Cup);
                if let Some(seed) = self.seeds.iter().position(|club| *club == champion) {
                    self.metrics.cup.record_champion(seed);
                }
                cup_champion = Some(champion);
            }
            if let Some(runner_up) = cup.runner_up() {
                self.award(runner_up, CUP_RUNNER_UP_PRIZE, Competition::Cup);
            }
        }

        let ledgers = &self.ledgers;
        self.metrics.finance.record_season(
            order
                .iter()
                .filter_map(|index| ledgers.get(*index).copied()),
        );
        for (total, standing) in self.metrics.table.iter_mut().zip(&self.table) {
            *total += *standing;
        }

        let averages: Vec<f64> = strengths
            .iter()
            .map(|value| average_strength(*value))
            .collect();
        let pairs: Vec<(f64, f64)> = averages
            .iter()
            .zip(&self.table)
            .map(|(strength, standing)| (*strength, f64::from(standing.points())))
            .collect();
        let champion = order.first().copied().unwrap_or_default();
        self.metrics.seasons.push(SeasonSummary {
            season,
            champion,
            champion_points: self.table.get(champion).map_or(0, Standing::points),
            cup_champion,
            weakest_strength: averages.iter().copied().fold(f64::INFINITY, f64::min),
            strongest_strength: averages.iter().copied().fold(0.0, f64::max),
            correlation: correlation(&pairs),
        });
    }

    fn award(&mut self, index: usize, prize: Money, competition: Competition) {
        if let Some(club) = self.clubs.get_mut(index) {
            club.prizes_due += prize;
        }
        if let Some(ledger) = self.ledgers.get_mut(index) {
            match competition {
                Competition::League => ledger.league_prize += prize,
                Competition::Cup => ledger.cup_prize += prize,
            }
        }
    }
}

fn outcome(report: &MatchReport, side: Side) -> Outcome {
    match report.winner() {
        Some(winner) if winner == side => Outcome::Win,
        Some(_) => Outcome::Loss,
        None => Outcome::Draw,
    }
}

fn strength(roster: &Roster) -> u32 {
    economy::squad_strength(
        roster
            .players()
            .iter()
            .map(|player| player.squad.player.overall()),
    )
}

fn average_strength(strength: u32) -> f64 {
    let players = u32::try_from(economy::STRENGTH_PLAYERS).unwrap_or(1);
    f64::from(strength) / f64::from(players)
}

fn random_tactic(rng: &mut impl Rng) -> Tactic {
    let index = rng.random_range(0..Tactic::ALL.len());
    Tactic::ALL
        .get(index)
        .copied()
        .unwrap_or(Tactic::Equilibrado)
}
