use rand::{Rng, RngExt};

use super::{player::Player, rating::Rating};

pub const STARTER_XP: u16 = 2;
pub const SUBSTITUTE_XP: u16 = 1;
pub const CONTRIBUTION_XP: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    ceiling: Rating,
    xp: u16,
}

impl Progress {
    #[must_use]
    pub const fn new(ceiling: Rating) -> Self {
        Self { ceiling, xp: 0 }
    }

    pub fn rolled_for(player: &Player, rng: &mut impl Rng) -> Self {
        Self::new(roll_ceiling(player.overall(), rng))
    }

    #[must_use]
    pub const fn ceiling(&self) -> Rating {
        self.ceiling
    }

    #[must_use]
    pub const fn xp(&self) -> u16 {
        self.xp
    }

    pub fn gain(&mut self, player: &mut Player, xp: u16) -> u8 {
        self.xp = self.xp.saturating_add(xp);
        let mut improvements = 0;
        loop {
            let distance = self
                .ceiling
                .value()
                .saturating_sub(player.overall().value());
            let Some(cost) = xp_to_improve(distance) else {
                break;
            };
            if self.xp < cost || !player.improve() {
                break;
            }
            self.xp -= cost;
            improvements += 1;
        }
        improvements
    }
}

#[must_use]
pub const fn xp_to_improve(distance_to_ceiling: u8) -> Option<u16> {
    match distance_to_ceiling {
        0 => None,
        1 | 2 => Some(45),
        3 | 4 => Some(30),
        _ => Some(20),
    }
}

pub fn roll_ceiling(overall: Rating, rng: &mut impl Rng) -> Rating {
    let (low, high) = match overall.value() {
        85.. => (0, 3),
        75..=84 => (2, 6),
        65..=74 => (4, 10),
        _ => (5, 15),
    };
    let headroom: u8 = rng.random_range(low..=high);
    Rating::saturating(u32::from(overall.value()) + u32::from(headroom))
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};

    use super::{Progress, roll_ceiling, xp_to_improve};
    use crate::domain::{
        attributes::Attributes,
        player::{Player, Positions},
        position::Position,
        rating::Rating,
    };

    fn rating(value: u8) -> Rating {
        Rating::new(value).expect("valid rating")
    }

    fn player(value: u8) -> Player {
        let attributes = Attributes {
            velocidade: rating(value),
            finalizacao: rating(value),
            passe: rating(value),
            drible: rating(value),
            defesa: rating(value),
            fisico: rating(value),
            goleiro: rating(value),
        };
        Player::new("Jogador", Positions::new(Position::Zag, []), attributes, 24)
            .expect("valid player")
    }

    #[test]
    fn improving_gets_more_expensive_near_the_ceiling() {
        assert_eq!(xp_to_improve(0), None);
        assert_eq!(xp_to_improve(1), Some(45));
        assert_eq!(xp_to_improve(4), Some(30));
        assert_eq!(xp_to_improve(5), Some(20));
    }

    #[test]
    fn xp_turns_into_overall_points() {
        let mut player = player(70);
        let before = player.overall().value();
        let mut progress = Progress::new(rating(85));
        assert_eq!(progress.gain(&mut player, 19), 0);
        assert_eq!(progress.gain(&mut player, 1), 1);
        assert_eq!(player.overall().value(), before + 1);
        assert_eq!(progress.xp(), 0);
    }

    #[test]
    fn a_regular_starter_far_from_the_ceiling_gains_about_four_points_a_season() {
        let mut player = player(65);
        let mut progress = Progress::new(rating(80));
        let season_xp = 38 * 2 + 10;
        assert_eq!(progress.gain(&mut player, season_xp), 4);
    }

    #[test]
    fn the_overall_never_passes_the_ceiling() {
        let mut player = player(70);
        let mut progress = Progress::new(rating(72));
        progress.gain(&mut player, 1_000);
        assert_eq!(player.overall().value(), 72);
    }

    #[test]
    fn ceilings_follow_the_overall_bands() {
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        for _ in 0..500 {
            let star = roll_ceiling(rating(88), &mut rng).value();
            assert!((88..=91).contains(&star));
            let solid = roll_ceiling(rating(80), &mut rng).value();
            assert!((82..=86).contains(&solid));
            let prospect = roll_ceiling(rating(60), &mut rng).value();
            assert!((65..=75).contains(&prospect));
        }
    }

    #[test]
    fn ceilings_never_pass_the_rating_maximum() {
        let mut rng = ChaCha8Rng::seed_from_u64(5);
        for _ in 0..100 {
            assert!((98..=99).contains(&roll_ceiling(rating(98), &mut rng).value()));
        }
    }
}
