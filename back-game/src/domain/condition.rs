use super::{position::Position, tactic::Tactic};

const MAX_CONDITION: u8 = 100;
const PENALTY_STEP: u8 = 20;
const PENALTY_PER_STEP: u8 = 5;
const MAX_PENALTY: u8 = MAX_CONDITION / PENALTY_STEP * PENALTY_PER_STEP;
const REST_RECOVERY: u8 = 15;
const FULL_MATCH_MINUTES: u32 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Condition(u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("condition must be between 0 and {MAX_CONDITION}, got {0}")]
pub struct ConditionError(u8);

impl Condition {
    pub const FULL: Self = Self(MAX_CONDITION);
    pub const PLAYING_INJURED: Self = Self(40);

    pub const fn new(value: u8) -> Result<Self, ConditionError> {
        if value > MAX_CONDITION {
            Err(ConditionError(value))
        } else {
            Ok(Self(value))
        }
    }

    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }

    #[must_use]
    pub const fn overall_penalty(self) -> u8 {
        (MAX_CONDITION - self.0) / PENALTY_STEP * PENALTY_PER_STEP
    }

    #[must_use]
    pub fn after_match(self, position: Position, minutes: u8, tactic: Tactic) -> Self {
        let per_match = u32::from(match_cost(position) + tactic.extra_condition_cost());
        let cost = (per_match * u32::from(minutes) + FULL_MATCH_MINUTES / 2) / FULL_MATCH_MINUTES;
        Self(self.0.saturating_sub(u8::try_from(cost).unwrap_or(u8::MAX)))
    }

    #[must_use]
    pub const fn after_rest(self) -> Self {
        let recovered = self.0.saturating_add(REST_RECOVERY);
        if recovered > MAX_CONDITION {
            Self::FULL
        } else {
            Self(recovered)
        }
    }
}

#[must_use]
pub fn stamina_penalty(stamina: f64) -> u8 {
    let mut penalty = 0;
    let mut floor = f64::from(MAX_CONDITION - PENALTY_STEP);
    while stamina <= floor && penalty < MAX_PENALTY {
        penalty += PENALTY_PER_STEP;
        floor -= f64::from(PENALTY_STEP);
    }
    penalty
}

const fn match_cost(position: Position) -> u8 {
    match position {
        Position::Gol => 1,
        Position::Zag => 2,
        Position::Vol | Position::Mc | Position::Mei | Position::Ata => 3,
        Position::Ld | Position::Le | Position::Md | Position::Me | Position::Pd | Position::Pe => {
            4
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Condition, stamina_penalty};
    use crate::domain::{position::Position, tactic::Tactic};

    #[test]
    fn stamina_penalty_matches_the_condition_penalty() {
        for value in 0..=100 {
            assert_eq!(
                stamina_penalty(f64::from(value)),
                condition(value).overall_penalty(),
                "value {value}"
            );
        }
        assert_eq!(stamina_penalty(80.5), 0);
        assert_eq!(stamina_penalty(-3.0), 25);
    }

    fn condition(value: u8) -> Condition {
        Condition::new(value).expect("valid condition")
    }

    #[test]
    fn rejects_values_above_one_hundred() {
        assert!(Condition::new(101).is_err());
    }

    #[test]
    fn penalty_drops_five_points_every_twenty_percent() {
        assert_eq!(condition(100).overall_penalty(), 0);
        assert_eq!(condition(81).overall_penalty(), 0);
        assert_eq!(condition(80).overall_penalty(), 5);
        assert_eq!(condition(60).overall_penalty(), 10);
        assert_eq!(condition(0).overall_penalty(), 25);
    }

    #[test]
    fn full_match_costs_depend_on_the_position() {
        let full = Condition::FULL;
        assert_eq!(
            full.after_match(Position::Gol, 90, Tactic::Equilibrado)
                .value(),
            99
        );
        assert_eq!(
            full.after_match(Position::Zag, 90, Tactic::Equilibrado)
                .value(),
            98
        );
        assert_eq!(
            full.after_match(Position::Ata, 90, Tactic::Equilibrado)
                .value(),
            97
        );
        assert_eq!(
            full.after_match(Position::Ld, 90, Tactic::Equilibrado)
                .value(),
            96
        );
    }

    #[test]
    fn cost_is_proportional_to_minutes_played() {
        let full = Condition::FULL;
        assert_eq!(
            full.after_match(Position::Ld, 45, Tactic::Equilibrado)
                .value(),
            98
        );
        assert_eq!(
            full.after_match(Position::Ld, 0, Tactic::Equilibrado)
                .value(),
            100
        );
    }

    #[test]
    fn high_press_costs_one_extra_point() {
        let full = Condition::FULL;
        assert_eq!(
            full.after_match(Position::Ata, 90, Tactic::PressaoAlta)
                .value(),
            96
        );
    }

    #[test]
    fn rest_recovers_fifteen_points_up_to_full() {
        assert_eq!(condition(80).after_rest().value(), 95);
        assert_eq!(condition(95).after_rest(), Condition::FULL);
    }

    #[test]
    fn condition_never_goes_below_zero() {
        assert_eq!(
            condition(2)
                .after_match(Position::Ld, 90, Tactic::PressaoAlta)
                .value(),
            0
        );
    }
}
