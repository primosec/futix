use std::ops::AddAssign;

use rand::{Rng, RngExt};

use super::{player::Player, rating::Rating};

pub const STARTER_XP: u16 = 2;
pub const SUBSTITUTE_XP: u16 = 1;
pub const CONTRIBUTION_XP: u16 = 1;
pub const ACADEMY_XP: u16 = STARTER_XP;
pub const ACADEMY_SEASONS: u8 = 2;
pub const IDLE_MATCHES_PER_DROP: u8 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Participation {
    Starter,
    Substitute,
    Unused,
    Injured,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Development {
    pub improved: u8,
    pub declined: u8,
}

impl AddAssign for Development {
    fn add_assign(&mut self, other: Self) {
        self.improved = self.improved.saturating_add(other.improved);
        self.declined = self.declined.saturating_add(other.declined);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    ceiling: Rating,
    xp: u16,
    idle_matches: u8,
    academy_seasons: u8,
}

impl Progress {
    #[must_use]
    pub const fn new(ceiling: Rating) -> Self {
        Self {
            ceiling,
            xp: 0,
            idle_matches: 0,
            academy_seasons: 0,
        }
    }

    #[must_use]
    pub const fn academy(ceiling: Rating) -> Self {
        Self {
            academy_seasons: ACADEMY_SEASONS,
            ..Self::new(ceiling)
        }
    }

    #[must_use]
    pub const fn restore(ceiling: Rating, xp: u16, idle_matches: u8, academy_seasons: u8) -> Self {
        Self {
            ceiling,
            xp,
            idle_matches,
            academy_seasons,
        }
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

    #[must_use]
    pub const fn idle_matches(&self) -> u8 {
        self.idle_matches
    }

    #[must_use]
    pub const fn is_academy(&self) -> bool {
        self.academy_seasons > 0
    }

    #[must_use]
    pub const fn academy_seasons(&self) -> u8 {
        self.academy_seasons
    }

    pub const fn start_season(&mut self) {
        self.academy_seasons = self.academy_seasons.saturating_sub(1);
    }

    pub fn record_match(
        &mut self,
        player: &mut Player,
        participation: Participation,
        contributions: u16,
    ) -> Development {
        let academy = self.is_academy();
        let base_xp = match participation {
            Participation::Starter => STARTER_XP,
            Participation::Substitute => SUBSTITUTE_XP,
            Participation::Unused if academy => ACADEMY_XP,
            Participation::Unused | Participation::Injured => 0,
        };
        match participation {
            Participation::Starter | Participation::Substitute => self.idle_matches = 0,
            Participation::Unused if !academy => {
                self.idle_matches = self.idle_matches.saturating_add(1);
            }
            Participation::Unused | Participation::Injured => {}
        }

        let mut development = Development::default();
        let xp = base_xp.saturating_add(CONTRIBUTION_XP.saturating_mul(contributions));
        if xp > 0 {
            development.improved = self.gain(player, xp);
        }
        if self.idle_matches >= IDLE_MATCHES_PER_DROP {
            self.idle_matches = 0;
            if player.decline() {
                development.declined = 1;
            }
        }
        development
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

    use super::{
        ACADEMY_SEASONS, IDLE_MATCHES_PER_DROP, Participation, Progress, roll_ceiling,
        xp_to_improve,
    };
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
    fn players_left_out_lose_a_point_every_fifteen_matches() {
        let mut player = player(70);
        let before = player.overall().value();
        let mut progress = Progress::new(rating(80));
        let mut declined = 0;
        for _ in 0..IDLE_MATCHES_PER_DROP * 2 {
            declined += progress
                .record_match(&mut player, Participation::Unused, 0)
                .declined;
        }
        assert_eq!(declined, 2);
        assert_eq!(player.overall().value(), before - 2);
        assert_eq!(progress.idle_matches(), 0);
    }

    #[test]
    fn playing_any_minutes_resets_the_idle_count() {
        let mut player = player(70);
        let before = player.overall().value();
        let mut progress = Progress::new(rating(70));
        for _ in 0..3 {
            for _ in 1..IDLE_MATCHES_PER_DROP {
                progress.record_match(&mut player, Participation::Unused, 0);
            }
            progress.record_match(&mut player, Participation::Substitute, 0);
        }
        assert_eq!(player.overall().value(), before);
        assert_eq!(progress.idle_matches(), 0);
    }

    #[test]
    fn injured_matches_neither_count_nor_reset() {
        let mut player = player(70);
        let mut progress = Progress::new(rating(80));
        for _ in 0..5 {
            progress.record_match(&mut player, Participation::Unused, 0);
        }
        for _ in 0..7 {
            progress.record_match(&mut player, Participation::Injured, 0);
        }
        assert_eq!(progress.idle_matches(), 5);
    }

    #[test]
    fn academy_players_train_instead_of_losing_rhythm() {
        let mut player = player(60);
        let before = player.overall().value();
        let mut progress = Progress::academy(rating(80));
        for _ in 0..40 {
            progress.record_match(&mut player, Participation::Unused, 0);
        }
        assert_eq!(player.overall().value(), before + 4);
        assert_eq!(progress.idle_matches(), 0);

        for _ in 1..ACADEMY_SEASONS {
            progress.start_season();
            assert!(progress.is_academy());
        }
        progress.start_season();
        assert!(!progress.is_academy());
        for _ in 0..IDLE_MATCHES_PER_DROP {
            progress.record_match(&mut player, Participation::Unused, 0);
        }
        assert_eq!(player.overall().value(), before + 3);
    }

    #[test]
    fn match_xp_adds_contributions_to_the_base() {
        let mut player = player(60);
        let mut progress = Progress::new(rating(80));
        progress.record_match(&mut player, Participation::Starter, 2);
        assert_eq!(progress.xp(), 4);
        progress.record_match(&mut player, Participation::Substitute, 0);
        assert_eq!(progress.xp(), 5);
        progress.record_match(&mut player, Participation::Unused, 0);
        assert_eq!(progress.xp(), 5);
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
