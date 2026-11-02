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
        market::{AUCTION_CLOSED_FINAL_DAYS, Wallet},
        player::{Player, PlayerId},
        position::Position,
        progression::Progress,
        roster::{MAX_SQUAD, MIN_SQUAD, Roster, RosterPlayer},
        standings::{Standing, Table},
        tactic::Tactic,
        team::{SquadPlayer, TeamSheet},
    },
    import::ea::ImportedPlayer,
};
use rand::{Rng, RngExt, seq::SliceRandom};
use uuid::Uuid;

use crate::{
    auction::{Market, Pool},
    metrics::{Ledger, Metrics, Prospect, SeasonSummary, correlation},
};

pub const FORMATION: Formation = Formation::F433;
const STARTERS: usize = 11;

pub struct Club {
    pub name: String,
    pub roster: Roster,
    pub initial_strength: f64,
    pub wallet: Wallet,
    prizes_due: Money,
}

pub fn clubs_of(
    players: &[ImportedPlayer],
    league: &str,
    pool: &mut Pool,
    rng: &mut impl Rng,
) -> Vec<Club> {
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
            pool.add_released(roster.trim_to(MAX_SQUAD, None));
            Club {
                name: name.to_owned(),
                initial_strength: average_strength(strength(&roster)),
                roster,
                wallet: Wallet::default(),
                prizes_due: Money::ZERO,
            }
        })
        .collect()
}

pub fn play_season(
    clubs: &mut [Club],
    pool: &mut Pool,
    season: u32,
    metrics: &mut Metrics,
    rng: &mut impl Rng,
) -> anyhow::Result<()> {
    turn_season(clubs, pool, season, metrics, rng)?;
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
        pool,
        metrics,
        number: season,
        table: drawn_table(count, rng),
        ledgers,
        away_this_week: vec![0; count],
        played_today: vec![false; count],
        cup: None,
        seeds: Vec::new(),
    };

    let days = calendar::season(rounds.len(), cup_stages);
    let first_league_day = days.first().map_or(Weekday::Monday, |day| day.weekday);
    for weekday in calendar::preparation(first_league_day) {
        state.market_day(weekday, rng)?;
        state.end_day(weekday);
    }

    let auction_days = days.len().saturating_sub(AUCTION_CLOSED_FINAL_DAYS);
    for (index, day) in days.into_iter().enumerate() {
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
        if index < auction_days {
            state.market_day(day.weekday, rng)?;
        }
        state.end_day(day.weekday);
    }
    state.close(&strengths);
    Ok(())
}

fn turn_season(
    clubs: &mut [Club],
    pool: &mut Pool,
    season: u32,
    metrics: &mut Metrics,
    rng: &mut impl Rng,
) -> anyhow::Result<()> {
    if season > 0 {
        for club in clubs.iter_mut() {
            let retired = club.roster.age_and_retire(rng);
            metrics.career.record_retired(&retired);
        }
        metrics.career.pool_retired += pool.age_and_retire(rng);
    }

    for club in clubs.iter_mut() {
        club.roster.start_season();
        let (player, progress) = academy::prospect(rng).context("failed to create a prospect")?;
        let summary = Prospect {
            season,
            overall: player.overall().value(),
            ceiling: progress.ceiling().value(),
        };
        let prospect = academy_player(player, progress, rng);
        metrics.youth.promoted(prospect.squad.id, summary);
        let released = club.roster.promote(prospect);
        metrics.youth.released(&released);
        pool.add_released(released);

        while club.roster.len() < MIN_SQUAD {
            let position = club
                .roster
                .neediest_position(FORMATION)
                .unwrap_or(Position::Mc);
            let (player, progress) =
                academy::prospect_at(position, rng).context("failed to call up a prospect")?;
            club.roster.sign(academy_player(player, progress, rng))?;
            metrics.career.called_up += 1;
        }
    }
    Ok(())
}

fn academy_player(player: Player, progress: Progress, rng: &mut impl Rng) -> RosterPlayer {
    RosterPlayer::new(
        SquadPlayer {
            id: PlayerId::new(Uuid::from_u128(rng.random())),
            player,
            condition: Condition::FULL,
        },
        progress,
    )
}

fn open_books(clubs: &mut [Club]) -> (Vec<u32>, Vec<Ledger>) {
    let strengths: Vec<u32> = clubs.iter().map(|club| strength(&club.roster)).collect();
    let budgets = economy::fixed_budgets(&strengths);
    let ledgers = clubs
        .iter_mut()
        .zip(&budgets)
        .map(|(club, budget)| {
            club.wallet = Wallet::new(economy::opening_balance(
                club.wallet.balance(),
                *budget,
                club.prizes_due,
            ));
            club.prizes_due = Money::ZERO;
            Ledger {
                opening: club.wallet.balance(),
                fixed_budget: *budget,
                ..Ledger::default()
            }
        })
        .collect();
    (strengths, ledgers)
}

struct Season<'a> {
    clubs: &'a mut [Club],
    pool: &'a mut Pool,
    metrics: &'a mut Metrics,
    number: u32,
    table: Table,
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
            self.table
                .record(home, away, report.home.goals, report.away.goals);
        }
        Ok(())
    }

    fn draw_cup(&mut self) -> anyhow::Result<()> {
        let order = self.table.ranking();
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
                club.wallet.credit(income.total());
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

    fn market_day(&mut self, weekday: Weekday, rng: &mut impl Rng) -> anyhow::Result<()> {
        Market {
            clubs: &mut *self.clubs,
            ledgers: &mut self.ledgers,
            pool: &mut *self.pool,
            metrics: &mut self.metrics.market,
            season: self.number,
        }
        .run_day(weekday, rng)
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
                club.wallet.debit(expense);
                ledger.expenses += expense;
                *away = 0;
            }
        }
    }

    fn close(mut self, strengths: &[u32]) {
        let season = self.number;
        let order = self.table.ranking();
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
        for (total, standing) in self.metrics.table.iter_mut().zip(self.table.rows()) {
            *total += *standing;
        }

        let averages: Vec<f64> = strengths
            .iter()
            .map(|value| average_strength(*value))
            .collect();
        let pairs: Vec<(f64, f64)> = averages
            .iter()
            .zip(self.table.rows())
            .map(|(strength, standing)| (*strength, f64::from(standing.points())))
            .collect();
        let champion = order.first().copied().unwrap_or_default();
        self.metrics.seasons.push(SeasonSummary {
            season,
            champion,
            champion_points: self.table.rows().get(champion).map_or(0, Standing::points),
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

fn drawn_table(clubs: usize, rng: &mut impl Rng) -> Table {
    let mut places: Vec<usize> = (0..clubs).collect();
    places.shuffle(rng);
    Table::new(places)
}
