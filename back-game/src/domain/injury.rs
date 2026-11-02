use rand::{Rng, RngExt};

use super::condition::Condition;

const BASE_CHANCE: f64 = 0.01;
const TIRED_CHANCE: f64 = 0.015;
const EXHAUSTED_CHANCE: f64 = 0.02;
const TIRED_BELOW: u8 = 80;
const EXHAUSTED_BELOW: u8 = 60;
const MINOR_SHARE: f64 = 0.6;
const MODERATE_SHARE: f64 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjurySeverity {
    Leve,
    Media,
    Grave,
}

#[must_use]
pub const fn injury_chance(condition: Condition) -> f64 {
    if condition.value() < EXHAUSTED_BELOW {
        EXHAUSTED_CHANCE
    } else if condition.value() < TIRED_BELOW {
        TIRED_CHANCE
    } else {
        BASE_CHANCE
    }
}

impl InjurySeverity {
    pub fn roll(rng: &mut impl Rng) -> Self {
        let draw: f64 = rng.random();
        if draw < MINOR_SHARE {
            Self::Leve
        } else if draw < MINOR_SHARE + MODERATE_SHARE {
            Self::Media
        } else {
            Self::Grave
        }
    }

    pub fn matches_out(self, rng: &mut impl Rng) -> u8 {
        match self {
            Self::Leve => rng.random_range(1..=2),
            Self::Media => rng.random_range(3..=4),
            Self::Grave => rng.random_range(5..=7),
        }
    }
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};

    use super::{InjurySeverity, injury_chance};
    use crate::domain::condition::Condition;

    fn condition(value: u8) -> Condition {
        Condition::new(value).expect("valid condition")
    }

    #[test]
    fn chance_grows_as_the_player_gets_tired() {
        assert!((injury_chance(condition(100)) - 0.01).abs() < f64::EPSILON);
        assert!((injury_chance(condition(79)) - 0.015).abs() < f64::EPSILON);
        assert!((injury_chance(condition(59)) - 0.02).abs() < f64::EPSILON);
    }

    #[test]
    fn matches_out_follow_the_severity() {
        let mut rng = ChaCha8Rng::seed_from_u64(7);
        for _ in 0..200 {
            assert!((1..=2).contains(&InjurySeverity::Leve.matches_out(&mut rng)));
            assert!((3..=4).contains(&InjurySeverity::Media.matches_out(&mut rng)));
            assert!((5..=7).contains(&InjurySeverity::Grave.matches_out(&mut rng)));
        }
    }

    #[test]
    fn severities_follow_the_expected_shares() {
        let mut rng = ChaCha8Rng::seed_from_u64(11);
        let rolls: Vec<InjurySeverity> = (0..10_000)
            .map(|_| InjurySeverity::roll(&mut rng))
            .collect();
        let count = |severity| {
            u32::try_from(rolls.iter().filter(|roll| **roll == severity).count())
                .expect("small count")
        };
        assert!((5_700..=6_300).contains(&count(InjurySeverity::Leve)));
        assert!((2_700..=3_300).contains(&count(InjurySeverity::Media)));
        assert!((800..=1_200).contains(&count(InjurySeverity::Grave)));
    }
}
