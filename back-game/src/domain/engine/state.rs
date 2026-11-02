use super::{
    Appearance, HOME_ADVANTAGE_PERCENT, MATCH_MINUTES, Side, TeamStats,
    sectors::{self, SectorNotes},
};
use crate::domain::{
    condition::stamina_penalty,
    player::PlayerId,
    position::Position,
    rating::Rating,
    tactic::Tactic,
    team::{SquadPlayer, TeamSheet},
};

const EMPTY_GOAL: f64 = 1.0;
const PHYSICAL_BASE: f64 = 1.25;
const PHYSICAL_WEIGHT: f64 = 0.5;
const HIGH_PRESS_EXTRA_DRAIN: f64 = 4.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct OnPitch<'a> {
    pub(super) slot: Position,
    pub(super) player: &'a SquadPlayer,
    pub(super) entered_at: u8,
}

impl OnPitch<'_> {
    pub(super) fn stamina(&self, minute: u8, tactic: Tactic) -> f64 {
        let elapsed = f64::from(minute.saturating_sub(self.entered_at));
        let fisico = f64::from(self.player.player.attributes().fisico.value());
        let mut drain =
            drain_per_match(self.slot) * (PHYSICAL_BASE - PHYSICAL_WEIGHT * fisico / 100.0);
        if tactic == Tactic::PressaoAlta {
            drain += HIGH_PRESS_EXTRA_DRAIN;
        }
        let start = f64::from(self.player.condition.value());
        (start - drain * elapsed / f64::from(MATCH_MINUTES)).max(0.0)
    }

    pub(super) fn effective(&self, rating: Rating, minute: u8, tactic: Tactic) -> f64 {
        let base = rating.value();
        let positioned = if self.player.player.positions().contains(self.slot) {
            base
        } else {
            base / 2
        };
        self.after_fatigue(positioned, minute, tactic)
    }

    pub(super) fn effective_overall(&self, minute: u8, tactic: Tactic) -> f64 {
        self.after_fatigue(
            self.player.player.overall_at(self.slot).value(),
            minute,
            tactic,
        )
    }

    fn after_fatigue(&self, value: u8, minute: u8, tactic: Tactic) -> f64 {
        let penalty = stamina_penalty(self.stamina(minute, tactic));
        f64::from(value.saturating_sub(penalty).max(Rating::MIN))
    }
}

const fn drain_per_match(slot: Position) -> f64 {
    match slot {
        Position::Gol => 10.0,
        Position::Zag => 20.0,
        Position::Vol | Position::Mc | Position::Mei | Position::Ata => 28.0,
        Position::Ld | Position::Le | Position::Md | Position::Me | Position::Pd | Position::Pe => {
            34.0
        }
    }
}

pub(super) struct SideState<'a> {
    pub(super) side: Side,
    pub(super) sheet: &'a TeamSheet,
    pub(super) tactic: Tactic,
    pub(super) pitch: Vec<Option<OnPitch<'a>>>,
    pub(super) bench: Vec<&'a SquadPlayer>,
    pub(super) substitutions: u8,
    pub(super) stats: TeamStats,
    appearances: Vec<Appearance>,
}

impl<'a> SideState<'a> {
    pub(super) fn new(side: Side, sheet: &'a TeamSheet) -> Self {
        let pitch = sheet
            .formation()
            .slots()
            .into_iter()
            .zip(sheet.starters())
            .map(|(slot, player)| {
                Some(OnPitch {
                    slot,
                    player,
                    entered_at: 0,
                })
            })
            .collect();

        Self {
            side,
            sheet,
            tactic: sheet.tactic(),
            pitch,
            bench: sheet.bench().iter().collect(),
            substitutions: 0,
            stats: TeamStats::default(),
            appearances: Vec::new(),
        }
    }

    pub(super) fn on_pitch(&self) -> impl Iterator<Item = OnPitch<'a>> + '_ {
        self.pitch.iter().flatten().copied()
    }

    pub(super) fn sector_notes(&self, rival: &SideState<'_>, minute: u8) -> SectorNotes {
        let home_bonus = if self.side == Side::Home {
            HOME_ADVANTAGE_PERCENT
        } else {
            0
        };
        sectors::notes(
            self.on_pitch()
                .map(|on| (on.slot, on.effective_overall(minute, self.tactic))),
            self.tactic,
            rival.tactic,
            home_bonus,
        )
    }

    pub(super) fn goalkeeping(&self, minute: u8) -> f64 {
        self.on_pitch()
            .find(|on| on.slot == Position::Gol)
            .map_or(EMPTY_GOAL, |on| {
                on.effective(on.player.player.attributes().goleiro, minute, self.tactic)
            })
    }

    pub(super) fn slot_of(&self, player: PlayerId) -> Option<usize> {
        self.pitch
            .iter()
            .position(|on| matches!(on, Some(on) if on.player.id == player))
    }

    pub(super) fn leave(&mut self, slot_index: usize, minute: u8) -> Option<OnPitch<'a>> {
        let leaving = self.pitch.get_mut(slot_index).and_then(Option::take)?;
        self.appearances.push(Appearance {
            player: leaving.player.id,
            side: self.side,
            position: leaving.slot,
            minutes: minute.saturating_sub(leaving.entered_at),
        });
        Some(leaving)
    }

    pub(super) fn finish(mut self) -> (TeamStats, Vec<Appearance>) {
        let remaining: Vec<Appearance> = self
            .on_pitch()
            .map(|on| Appearance {
                player: on.player.id,
                side: self.side,
                position: on.slot,
                minutes: MATCH_MINUTES.saturating_sub(on.entered_at),
            })
            .collect();
        self.appearances.extend(remaining);
        (self.stats, self.appearances)
    }
}
