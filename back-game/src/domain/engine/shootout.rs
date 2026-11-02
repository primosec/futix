use std::cmp::Ordering;

use rand::{Rng, RngExt};

use super::{MATCH_MINUTES, Side, state::SideState};
use crate::domain::player::PlayerId;

const REGULATION_KICKS: u8 = 5;
const MAX_SUDDEN_DEATH_ROUNDS: u8 = 50;
const BASE_CONVERSION: f64 = 0.55;
const SKILL_CONVERSION: f64 = 0.40;
const DUEL_EXPONENT: i32 = 2;
const EVEN_DUEL: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PenaltyKick {
    pub side: Side,
    pub taker: PlayerId,
    pub scored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shootout {
    pub home: u8,
    pub away: u8,
    pub winner: Side,
    pub kicks: Vec<PenaltyKick>,
}

struct Kicking {
    side: Side,
    takers: Vec<(PlayerId, f64)>,
    keeper: f64,
    next: usize,
    taken: u8,
    scored: u8,
}

impl Kicking {
    fn new(side: &SideState<'_>, rival: &SideState<'_>) -> Self {
        let mut takers: Vec<(PlayerId, f64)> = side
            .on_pitch()
            .map(|on| {
                let finishing = on.effective(
                    on.player.player.attributes().finalizacao,
                    MATCH_MINUTES,
                    side.tactic,
                );
                (on.player.id, finishing)
            })
            .collect();
        takers.sort_by(|(_, first), (_, second)| second.total_cmp(first));
        Self {
            side: side.side,
            takers,
            keeper: rival.goalkeeping(MATCH_MINUTES),
            next: 0,
            taken: 0,
            scored: 0,
        }
    }

    fn kick(&mut self, kicks: &mut Vec<PenaltyKick>, rng: &mut impl Rng) {
        self.taken = self.taken.saturating_add(1);
        let Some(&(taker, finishing)) = self.takers.get(self.next % self.takers.len().max(1))
        else {
            return;
        };
        self.next += 1;
        let scored = rng.random::<f64>() < conversion(finishing, self.keeper);
        if scored {
            self.scored = self.scored.saturating_add(1);
        }
        kicks.push(PenaltyKick {
            side: self.side,
            taker,
            scored,
        });
    }

    const fn remaining(&self) -> u8 {
        REGULATION_KICKS.saturating_sub(self.taken)
    }
}

pub(super) fn take(home: &SideState<'_>, away: &SideState<'_>, rng: &mut impl Rng) -> Shootout {
    let mut home_kicks = Kicking::new(home, away);
    let mut away_kicks = Kicking::new(away, home);
    let mut kicks = Vec::new();

    for _ in 0..REGULATION_KICKS {
        home_kicks.kick(&mut kicks, rng);
        if decided(&home_kicks, &away_kicks) {
            break;
        }
        away_kicks.kick(&mut kicks, rng);
        if decided(&home_kicks, &away_kicks) {
            break;
        }
    }

    for _ in 0..MAX_SUDDEN_DEATH_ROUNDS {
        if home_kicks.scored != away_kicks.scored {
            break;
        }
        home_kicks.kick(&mut kicks, rng);
        away_kicks.kick(&mut kicks, rng);
    }

    let winner = match home_kicks.scored.cmp(&away_kicks.scored) {
        Ordering::Greater => Side::Home,
        Ordering::Less => Side::Away,
        Ordering::Equal => {
            if rng.random::<bool>() {
                Side::Home
            } else {
                Side::Away
            }
        }
    };
    Shootout {
        home: home_kicks.scored,
        away: away_kicks.scored,
        winner,
        kicks,
    }
}

const fn decided(home: &Kicking, away: &Kicking) -> bool {
    home.scored > away.scored + away.remaining() || away.scored > home.scored + home.remaining()
}

fn conversion(finishing: f64, keeper: f64) -> f64 {
    let own = finishing.max(0.0).powi(DUEL_EXPONENT);
    let rival = keeper.max(0.0).powi(DUEL_EXPONENT);
    let duel = if own + rival <= 0.0 {
        EVEN_DUEL
    } else {
        own / (own + rival)
    };
    BASE_CONVERSION + SKILL_CONVERSION * duel
}

#[cfg(test)]
mod tests {
    use super::{BASE_CONVERSION, SKILL_CONVERSION, conversion};

    #[test]
    fn even_duels_convert_three_penalties_in_four() {
        assert!((conversion(70.0, 70.0) - 0.75).abs() < 1e-9);
    }

    #[test]
    fn better_takers_convert_more_and_stay_inside_the_bounds() {
        assert!(conversion(90.0, 60.0) > conversion(60.0, 90.0));
        for (finishing, keeper) in [(1.0, 99.0), (99.0, 1.0), (0.0, 0.0)] {
            let value = conversion(finishing, keeper);
            assert!((BASE_CONVERSION..=BASE_CONVERSION + SKILL_CONVERSION).contains(&value));
        }
    }
}
