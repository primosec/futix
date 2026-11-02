use rand::{Rng, RngExt};

use super::{
    Live, MatchEvent,
    sectors::{REFERENCE_DANGER_RATIO, SectorNotes},
    state::{OnPitch, SideState},
};
use crate::domain::position::Position;

const CHANCE_SHARE_EXPONENT: f64 = 1.5;
const DUEL_EXPONENT: f64 = 2.0;
const BASE_ON_TARGET: f64 = 0.43;
const BASE_GOAL: f64 = 0.34;
const GOAL_SKILL_EXPONENT: f64 = 1.2;
const MIN_PROBABILITY: f64 = 0.03;
const MAX_PROBABILITY: f64 = 0.90;
const ASSIST_PROBABILITY: f64 = 0.7;
const EVEN_DUEL: f64 = 0.5;
const UNMARKED_DEFENSE: f64 = 1.0;

#[derive(Debug, Default)]
pub(super) struct Possession {
    total: f64,
    samples: u32,
}

impl Possession {
    fn record(&mut self, home_share: f64) {
        self.total += home_share;
        self.samples += 1;
    }

    pub(super) fn home_share(&self) -> f64 {
        if self.samples == 0 {
            EVEN_DUEL
        } else {
            self.total / f64::from(self.samples)
        }
    }
}

pub(super) fn play(
    home: &mut SideState<'_>,
    away: &mut SideState<'_>,
    minute: u8,
    live: &mut Live,
    rng: &mut impl Rng,
) {
    let home_notes = home.sector_notes(away, minute);
    let away_notes = away.sector_notes(home, minute);
    live.possession
        .record(duel(home_notes.midfield, away_notes.midfield, 1.0));

    let home_share = duel(
        home_notes.midfield,
        away_notes.midfield,
        CHANCE_SHARE_EXPONENT,
    );
    if rng.random::<f64>() < home_share {
        let threat = danger(&home_notes, &away_notes);
        resolve(home, away, threat, minute, live, rng);
    } else {
        let threat = danger(&away_notes, &home_notes);
        resolve(away, home, threat, minute, live, rng);
    }
}

fn resolve(
    attacking: &mut SideState<'_>,
    defending: &SideState<'_>,
    threat: f64,
    minute: u8,
    live: &mut Live,
    rng: &mut impl Rng,
) {
    let tactic = attacking.tactic;
    let shooters: Vec<(OnPitch<'_>, f64)> = attacking
        .on_pitch()
        .map(|on| {
            let finishing = on.effective(on.player.player.attributes().finalizacao, minute, tactic);
            (on, shooter_weight(on.slot) * finishing)
        })
        .collect();
    let Some(shooter) = pick_weighted(&shooters, rng) else {
        return;
    };

    let defenders: Vec<(OnPitch<'_>, f64)> = defending
        .on_pitch()
        .map(|on| (on, defender_weight(on.slot)))
        .collect();
    let marking = pick_weighted(&defenders, rng).map_or(UNMARKED_DEFENSE, |defender| {
        defender.effective(
            defender.player.player.attributes().defesa,
            minute,
            defending.tactic,
        )
    });

    let finishing = shooter.effective(
        shooter.player.player.attributes().finalizacao,
        minute,
        tactic,
    );
    attacking.stats.chances = attacking.stats.chances.saturating_add(1);

    let on_target =
        probability(BASE_ON_TARGET * threat * duel(finishing, marking, DUEL_EXPONENT) / EVEN_DUEL);
    if rng.random::<f64>() >= on_target {
        return;
    }
    attacking.stats.shots_on_target = attacking.stats.shots_on_target.saturating_add(1);

    let beats_keeper = duel(finishing, defending.goalkeeping(minute), DUEL_EXPONENT) / EVEN_DUEL;
    let goal = probability(BASE_GOAL * beats_keeper.powf(GOAL_SKILL_EXPONENT));
    if rng.random::<f64>() >= goal {
        return;
    }
    attacking.stats.goals = attacking.stats.goals.saturating_add(1);

    let assist = if rng.random::<f64>() < ASSIST_PROBABILITY {
        let passers: Vec<(OnPitch<'_>, f64)> = attacking
            .on_pitch()
            .filter(|on| on.player.id != shooter.player.id)
            .map(|on| {
                let passing = on.effective(on.player.player.attributes().passe, minute, tactic);
                (on, passer_weight(on.slot) * passing)
            })
            .collect();
        pick_weighted(&passers, rng).map(|passer| passer.player.id)
    } else {
        None
    };

    live.events.push(MatchEvent::Goal {
        minute,
        side: attacking.side,
        scorer: shooter.player.id,
        assist,
    });
}

fn danger(attacking: &SectorNotes, defending: &SectorNotes) -> f64 {
    if defending.defense <= 0.0 {
        return MAX_PROBABILITY / BASE_ON_TARGET;
    }
    attacking.attack / defending.defense / REFERENCE_DANGER_RATIO
}

fn duel(own: f64, rival: f64, exponent: f64) -> f64 {
    let own = own.max(0.0).powf(exponent);
    let rival = rival.max(0.0).powf(exponent);
    if own + rival <= 0.0 {
        EVEN_DUEL
    } else {
        own / (own + rival)
    }
}

fn probability(value: f64) -> f64 {
    if value.is_nan() {
        MIN_PROBABILITY
    } else {
        value.clamp(MIN_PROBABILITY, MAX_PROBABILITY)
    }
}

fn pick_weighted<T: Copy>(items: &[(T, f64)], rng: &mut impl Rng) -> Option<T> {
    let total: f64 = items.iter().map(|(_, weight)| weight.max(0.0)).sum();
    if total <= 0.0 {
        return None;
    }
    let mut target = rng.random::<f64>() * total;
    for (item, weight) in items {
        let weight = weight.max(0.0);
        if target < weight {
            return Some(*item);
        }
        target -= weight;
    }
    items
        .iter()
        .rev()
        .find(|(_, weight)| *weight > 0.0)
        .map(|(item, _)| *item)
}

const fn shooter_weight(position: Position) -> f64 {
    match position {
        Position::Gol => 0.0,
        Position::Zag | Position::Ld | Position::Le | Position::Vol => 1.0,
        Position::Mc => 2.0,
        Position::Md | Position::Me => 3.0,
        Position::Mei | Position::Pd | Position::Pe => 6.0,
        Position::Ata => 10.0,
    }
}

const fn defender_weight(position: Position) -> f64 {
    match position {
        Position::Gol => 0.0,
        Position::Zag => 10.0,
        Position::Vol => 6.0,
        Position::Ld | Position::Le => 5.0,
        Position::Mc => 3.0,
        Position::Md | Position::Me => 2.0,
        Position::Mei | Position::Pd | Position::Pe => 1.0,
        Position::Ata => 0.5,
    }
}

const fn passer_weight(position: Position) -> f64 {
    match position {
        Position::Gol => 0.2,
        Position::Zag => 0.5,
        Position::Vol => 1.5,
        Position::Ld | Position::Le => 2.0,
        Position::Ata => 3.0,
        Position::Mc | Position::Md | Position::Me => 4.0,
        Position::Pd | Position::Pe => 5.0,
        Position::Mei => 6.0,
    }
}
