use std::{cmp::Ordering, collections::BTreeMap, ops::AddAssign};

use back_game::domain::{
    cup::CUP_CLUBS,
    economy::Money,
    engine::{MatchEvent, MatchReport, Side},
    market::{Band, Bid, Origin},
    player::PlayerId,
    position::Position,
    progression::Development,
    roster::RosterPlayer,
    standings::Standing,
    tactic::Tactic,
    team::TeamSheet,
};

use crate::season::FORMATION;

pub const LOW_CONDITION: u8 = 80;

#[derive(Debug, Default)]
pub struct Metrics {
    pub totals: Totals,
    pub squads: SquadMetrics,
    pub cup: CupMetrics,
    pub finance: FinanceMetrics,
    pub development: DevelopmentMetrics,
    pub youth: YouthMetrics,
    pub market: MarketMetrics,
    pub career: CareerMetrics,
    pub seasons: Vec<SeasonSummary>,
    pub table: Vec<Standing>,
}

impl Metrics {
    pub fn new(clubs: usize) -> Self {
        Self {
            table: vec![Standing::default(); clubs],
            ..Self::default()
        }
    }
}

#[derive(Debug, Default)]
pub struct Totals {
    pub matches: u32,
    pub goals: u32,
    pub chances: u32,
    pub shots_on_target: u32,
    pub injuries: u32,
    pub matches_out: u32,
    pub home_wins: u32,
    pub draws: u32,
    pub away_wins: u32,
    pub matchup_games: u32,
    pub matchup_wins: u32,
    pub matchup_draws: u32,
}

impl Totals {
    pub fn record(&mut self, report: &MatchReport, home_tactic: Tactic, away_tactic: Tactic) {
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
pub struct SquadMetrics {
    pub starters_fielded: u32,
    pub starter_condition_total: u32,
    pub starters_below_low: u32,
    pub club_matches: BTreeMap<usize, u32>,
    pub starts: BTreeMap<(usize, Position, PlayerId), u32>,
}

impl SquadMetrics {
    pub fn record_lineup(&mut self, club: usize, sheet: &TeamSheet) {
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

    pub fn starts_of(&self, player: PlayerId) -> u32 {
        self.starts
            .iter()
            .filter(|((_, _, id), _)| *id == player)
            .map(|(_, count)| *count)
            .sum()
    }
}

#[derive(Debug, Default)]
pub struct CupMetrics {
    pub ties: u32,
    pub shootouts: u32,
    pub home_through: u32,
    pub champion_seeds: [u32; CUP_CLUBS],
}

impl CupMetrics {
    pub fn record_tie(&mut self, report: &MatchReport) {
        self.ties += 1;
        if report.shootout.is_some() {
            self.shootouts += 1;
        }
        if report.winner() == Some(Side::Home) {
            self.home_through += 1;
        }
    }

    pub fn record_champion(&mut self, seed: usize) {
        if let Some(count) = self.champion_seeds.get_mut(seed) {
            *count += 1;
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Ledger {
    pub opening: Money,
    pub fixed_budget: Money,
    pub tickets: Money,
    pub sponsorship: Money,
    pub expenses: Money,
    pub league_prize: Money,
    pub cup_prize: Money,
    pub purchases: Money,
    pub sales: Money,
    pub signings: u32,
    pub signings_at_80: u32,
    pub players_sold: u32,
    pub dispensed: u32,
}

impl Ledger {
    pub fn season_money(&self) -> Money {
        self.fixed_budget + self.tickets + self.sponsorship + self.league_prize + self.cup_prize
            - self.expenses
    }
}

impl AddAssign for Ledger {
    fn add_assign(&mut self, other: Self) {
        self.opening += other.opening;
        self.fixed_budget += other.fixed_budget;
        self.tickets += other.tickets;
        self.sponsorship += other.sponsorship;
        self.expenses += other.expenses;
        self.league_prize += other.league_prize;
        self.cup_prize += other.cup_prize;
        self.purchases += other.purchases;
        self.sales += other.sales;
        self.signings += other.signings;
        self.signings_at_80 += other.signings_at_80;
        self.players_sold += other.players_sold;
        self.dispensed += other.dispensed;
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LotStats {
    pub offered: u32,
    pub sold: u32,
    pub paid: Money,
    pub asked: Money,
}

impl LotStats {
    pub fn record(&mut self, starting_bid: Money, winner: Option<Bid<usize>>) {
        self.offered += 1;
        if let Some(bid) = winner {
            self.sold += 1;
            self.paid += bid.amount;
            self.asked += starting_bid;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Signing {
    pub season: u32,
    pub club: usize,
    pub seller: Option<usize>,
    pub name: String,
    pub overall: u8,
    pub origin: Origin,
    pub price: Money,
}

#[derive(Debug, Default)]
pub struct MarketMetrics {
    pub by_band: BTreeMap<Band, LotStats>,
    pub idle_sales: LotStats,
    pub dispensed: u32,
    pub signings: Vec<Signing>,
}

#[derive(Debug, Default)]
pub struct FinanceMetrics {
    pub by_rank: Vec<Ledger>,
    pub seasons: u32,
}

impl FinanceMetrics {
    pub fn record_season(&mut self, ranked: impl IntoIterator<Item = Ledger>) {
        for (rank, ledger) in ranked.into_iter().enumerate() {
            if self.by_rank.len() <= rank {
                self.by_rank.resize(rank + 1, Ledger::default());
            }
            if let Some(total) = self.by_rank.get_mut(rank) {
                *total += ledger;
            }
        }
        self.seasons += 1;
    }
}

#[derive(Debug, Default)]
pub struct DevelopmentMetrics {
    pub improved: u32,
    pub declined: u32,
}

impl DevelopmentMetrics {
    pub fn record(&mut self, development: Development) {
        self.improved += u32::from(development.improved);
        self.declined += u32::from(development.declined);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Prospect {
    pub season: u32,
    pub overall: u8,
    pub ceiling: u8,
}

#[derive(Debug, Default)]
pub struct YouthMetrics {
    pub prospects: BTreeMap<PlayerId, Prospect>,
    pub released_prospects: u32,
    pub released_others: u32,
}

impl YouthMetrics {
    pub fn promoted(&mut self, id: PlayerId, prospect: Prospect) {
        self.prospects.insert(id, prospect);
    }

    pub fn released(&mut self, released: &[RosterPlayer]) {
        for player in released {
            if self.prospects.contains_key(&player.squad.id) {
                self.released_prospects += 1;
            } else {
                self.released_others += 1;
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SeasonSummary {
    pub season: u32,
    pub champion: usize,
    pub champion_points: u32,
    pub cup_champion: Option<usize>,
    pub weakest_strength: f64,
    pub strongest_strength: f64,
    pub correlation: f64,
}

pub fn correlation(pairs: &[(f64, f64)]) -> f64 {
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

#[derive(Debug, Default)]
pub struct CareerMetrics {
    pub retired: u32,
    pub retired_age_total: u32,
    pub pool_retired: u32,
    pub called_up: u32,
}

impl CareerMetrics {
    pub fn record_retired(&mut self, retired: &[RosterPlayer]) {
        for player in retired {
            self.retired += 1;
            self.retired_age_total += u32::from(player.squad.player.age());
        }
    }
}
