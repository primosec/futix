use std::{
    cmp::Reverse,
    iter::Sum,
    ops::{Add, AddAssign, Sub, SubAssign},
};

use super::rating::Rating;

pub const TICKET: Money = Money::new(100_000);
pub const HOME_TICKET_PERCENT: i64 = 80;
pub const SPONSORSHIP: Money = Money::new(20_000);
pub const WIN_BONUS: Money = Money::new(50_000);
pub const DRAW_BONUS: Money = Money::new(30_000);
pub const LOSS_BONUS: Money = Money::new(10_000);
pub const CUP_INCOME_PERCENT: i64 = 120;
pub const WEEKLY_EXPENSE: Money = Money::new(30_000);
pub const AWAY_MATCH_EXPENSE: Money = Money::new(10_000);
pub const LEAGUE_PRIZE_STEP: Money = Money::new(150_000);
pub const CUP_CHAMPION_PRIZE: Money = Money::new(4_000_000);
pub const CUP_RUNNER_UP_PRIZE: Money = Money::new(2_000_000);
pub const STRONGEST_SQUAD_BUDGET: Money = Money::new(1_000_000);
pub const WEAKEST_SQUAD_BUDGET: Money = Money::new(4_000_000);
pub const BUDGET_ROUNDING: i64 = 10_000;
pub const CARRY_OVER_PERCENT: i64 = 20;
pub const STRENGTH_PLAYERS: usize = 18;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Money(i64);

impl Money {
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub const fn new(reais: i64) -> Self {
        Self(reais)
    }

    #[must_use]
    pub const fn reais(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn percent(self, percent: i64) -> Self {
        Self(self.0.saturating_mul(percent) / 100)
    }

    #[must_use]
    pub const fn times(self, factor: i64) -> Self {
        Self(self.0.saturating_mul(factor))
    }
}

impl Add for Money {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl Sub for Money {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, Add::add)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Competition {
    League,
    Cup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Venue {
    Home,
    Away,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Draw,
    Loss,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MatchIncome {
    pub tickets: Money,
    pub sponsorship: Money,
}

impl MatchIncome {
    #[must_use]
    pub fn total(self) -> Money {
        self.tickets + self.sponsorship
    }
}

#[must_use]
pub fn match_income(competition: Competition, venue: Venue, outcome: Outcome) -> MatchIncome {
    let scale = match competition {
        Competition::League => 100,
        Competition::Cup => CUP_INCOME_PERCENT,
    };
    let ticket_share = match venue {
        Venue::Home => HOME_TICKET_PERCENT,
        Venue::Away => 100 - HOME_TICKET_PERCENT,
    };
    let bonus = match outcome {
        Outcome::Win => WIN_BONUS,
        Outcome::Draw => DRAW_BONUS,
        Outcome::Loss => LOSS_BONUS,
    };
    MatchIncome {
        tickets: TICKET.percent(scale).percent(ticket_share),
        sponsorship: (SPONSORSHIP + bonus).percent(scale),
    }
}

#[must_use]
pub fn weekly_expenses(away_matches: u32) -> Money {
    WEEKLY_EXPENSE + AWAY_MATCH_EXPENSE.times(i64::from(away_matches))
}

#[must_use]
pub fn league_prize(position: usize, clubs: usize) -> Money {
    if position == 0 || position > clubs {
        return Money::ZERO;
    }
    let steps = i64::try_from(clubs + 1 - position).unwrap_or(0);
    LEAGUE_PRIZE_STEP.times(steps)
}

#[must_use]
pub fn squad_strength(overalls: impl IntoIterator<Item = Rating>) -> u32 {
    let mut values: Vec<u32> = overalls
        .into_iter()
        .map(|rating| u32::from(rating.value()))
        .collect();
    values.sort_unstable_by_key(|value| Reverse(*value));
    values.into_iter().take(STRENGTH_PLAYERS).sum()
}

#[must_use]
pub fn fixed_budgets(strengths: &[u32]) -> Vec<Money> {
    let (Some(&weakest), Some(&strongest)) = (strengths.iter().min(), strengths.iter().max())
    else {
        return Vec::new();
    };
    let span = WEAKEST_SQUAD_BUDGET - STRONGEST_SQUAD_BUDGET;
    let range = i64::from(strongest - weakest);
    strengths
        .iter()
        .map(|strength| {
            if range == 0 {
                return round_budget(STRONGEST_SQUAD_BUDGET + span.percent(50));
            }
            let above_weakest = i64::from(strength - weakest);
            round_budget(WEAKEST_SQUAD_BUDGET - Money::new(span.reais() * above_weakest / range))
        })
        .collect()
}

#[must_use]
pub fn carried_over(previous: Money) -> Money {
    if previous > Money::ZERO {
        previous.percent(CARRY_OVER_PERCENT)
    } else {
        previous
    }
}

#[must_use]
pub fn opening_balance(previous: Money, fixed_budget: Money, prizes: Money) -> Money {
    fixed_budget + carried_over(previous) + prizes
}

const fn round_budget(amount: Money) -> Money {
    let half = BUDGET_ROUNDING / 2;
    Money::new((amount.reais() + half) / BUDGET_ROUNDING * BUDGET_ROUNDING)
}

#[cfg(test)]
mod tests {
    use super::{
        Competition, Money, Outcome, Venue, carried_over, fixed_budgets, league_prize,
        match_income, opening_balance, squad_strength, weekly_expenses,
    };
    use crate::domain::rating::Rating;

    fn mil(thousands: i64) -> Money {
        Money::new(thousands * 1_000)
    }

    #[test]
    fn league_tickets_split_eighty_twenty_and_sponsorship_follows_the_result() {
        let home_win = match_income(Competition::League, Venue::Home, Outcome::Win);
        assert_eq!(home_win.tickets, mil(80));
        assert_eq!(home_win.sponsorship, mil(70));
        let away_draw = match_income(Competition::League, Venue::Away, Outcome::Draw);
        assert_eq!(away_draw.tickets, mil(20));
        assert_eq!(away_draw.sponsorship, mil(50));
        let away_loss = match_income(Competition::League, Venue::Away, Outcome::Loss);
        assert_eq!(away_loss.total(), mil(50));
    }

    #[test]
    fn cup_matches_pay_twenty_percent_more() {
        let home_win = match_income(Competition::Cup, Venue::Home, Outcome::Win);
        assert_eq!(home_win.tickets, mil(96));
        assert_eq!(home_win.sponsorship, mil(84));
        let away_loss = match_income(Competition::Cup, Venue::Away, Outcome::Loss);
        assert_eq!(away_loss.tickets, mil(24));
        assert_eq!(away_loss.sponsorship, mil(36));
    }

    #[test]
    fn weekly_expenses_add_each_away_match() {
        assert_eq!(weekly_expenses(0), mil(30));
        assert_eq!(weekly_expenses(3), mil(60));
    }

    #[test]
    fn league_prize_pays_every_position_in_steps_of_150_thousand() {
        assert_eq!(league_prize(1, 20), mil(3_000));
        assert_eq!(league_prize(5, 20), mil(2_400));
        assert_eq!(league_prize(20, 20), mil(150));
        assert_eq!(league_prize(0, 20), Money::ZERO);
        assert_eq!(league_prize(21, 20), Money::ZERO);
        let total: Money = (1..=20).map(|position| league_prize(position, 20)).sum();
        assert_eq!(total, mil(31_500));
    }

    #[test]
    fn strength_sums_the_eighteen_best_overalls() {
        let ratings = (50..80).map(|value| Rating::new(value).expect("valid rating"));
        assert_eq!(squad_strength(ratings), (62..80).sum::<u32>());
    }

    #[test]
    fn weaker_squads_get_a_bigger_fixed_budget() {
        let budgets = fixed_budgets(&[1_400, 1_300, 1_200, 1_250]);
        assert_eq!(
            budgets,
            vec![mil(1_000), mil(2_500), mil(4_000), mil(3_250)]
        );
    }

    #[test]
    fn equal_squads_get_the_same_budget() {
        assert_eq!(fixed_budgets(&[1_200; 3]), vec![mil(2_500); 3]);
        assert_eq!(fixed_budgets(&[]), Vec::new());
    }

    #[test]
    fn opening_balance_keeps_twenty_percent_of_savings_and_all_of_a_debt() {
        assert_eq!(
            opening_balance(mil(5_000), mil(2_000), mil(1_500)),
            mil(4_500)
        );
        assert_eq!(opening_balance(mil(-800), mil(2_000), mil(150)), mil(1_350));
        assert_eq!(
            opening_balance(Money::ZERO, mil(2_000), Money::ZERO),
            mil(2_000)
        );
    }

    #[test]
    fn only_a_fifth_of_savings_is_carried_and_a_debt_is_carried_whole() {
        assert_eq!(carried_over(mil(5_000)), mil(1_000));
        assert_eq!(carried_over(Money::new(1_234_567)), Money::new(246_913));
        assert_eq!(carried_over(mil(-800)), mil(-800));
        assert_eq!(carried_over(Money::ZERO), Money::ZERO);
    }
}
