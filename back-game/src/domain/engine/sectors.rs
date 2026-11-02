use crate::domain::{
    position::Position,
    tactic::{MATCHUP_BONUS_PERCENT, Tactic},
};

const REFERENCE_OVERALL: f64 = 75.0;
const QUALITY_EXPONENT: f64 = 0.5;
pub(super) const REFERENCE_DANGER_RATIO: f64 = 26.0 / 34.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SectorNotes {
    pub(super) defense: f64,
    pub(super) midfield: f64,
    pub(super) attack: f64,
}

const fn contribution(position: Position) -> (u8, u8, u8) {
    match position {
        Position::Gol => (0, 0, 0),
        Position::Zag => (10, 0, 0),
        Position::Ld | Position::Le => (7, 3, 0),
        Position::Vol => (5, 5, 0),
        Position::Mc => (0, 10, 0),
        Position::Md | Position::Me => (0, 7, 3),
        Position::Mei => (0, 5, 5),
        Position::Pd | Position::Pe => (0, 3, 7),
        Position::Ata => (0, 0, 10),
    }
}

pub(super) fn notes(
    players: impl IntoIterator<Item = (Position, f64)>,
    own: Tactic,
    rival: Tactic,
) -> SectorNotes {
    let mut defense = 0.0;
    let mut midfield = 0.0;
    let mut attack = 0.0;

    for (position, overall) in players {
        let quality = (overall / REFERENCE_OVERALL).powf(QUALITY_EXPONENT);
        let (to_defense, to_midfield, to_attack) = contribution(position);
        defense += f64::from(to_defense) * quality;
        midfield += f64::from(to_midfield) * quality;
        attack += f64::from(to_attack) * quality;
    }

    let modifiers = own.modifiers();
    let bonus = if own.beats(rival) {
        MATCHUP_BONUS_PERCENT
    } else {
        0
    };

    SectorNotes {
        defense: defense * factor(modifiers.defense + bonus),
        midfield: midfield * factor(modifiers.midfield + bonus),
        attack: attack * factor(modifiers.attack + bonus),
    }
}

fn factor(percent: i16) -> f64 {
    f64::from(100 + percent) / 100.0
}

#[cfg(test)]
mod tests {
    use super::{REFERENCE_DANGER_RATIO, notes};
    use crate::domain::{formation::Formation, tactic::Tactic};

    fn formation_notes(
        formation: Formation,
        overall: f64,
        own: Tactic,
        rival: Tactic,
    ) -> super::SectorNotes {
        notes(
            formation.slots().into_iter().map(|slot| (slot, overall)),
            own,
            rival,
        )
    }

    #[test]
    fn reference_ratio_matches_a_balanced_four_four_two() {
        let sectors = formation_notes(
            Formation::F442,
            75.0,
            Tactic::Equilibrado,
            Tactic::Equilibrado,
        );
        assert!((sectors.attack / sectors.defense - REFERENCE_DANGER_RATIO).abs() < 1e-9);
    }

    #[test]
    fn tactic_modifiers_change_the_sectors() {
        let balanced = formation_notes(
            Formation::F442,
            75.0,
            Tactic::Equilibrado,
            Tactic::Equilibrado,
        );
        let parked = formation_notes(Formation::F442, 75.0, Tactic::Retranca, Tactic::Equilibrado);
        assert!((parked.defense / balanced.defense - 1.15).abs() < 1e-9);
        assert!((parked.attack / balanced.attack - 0.85).abs() < 1e-9);
    }

    #[test]
    fn matchup_bonus_goes_only_to_the_winning_tactic() {
        let winner = formation_notes(Formation::F442, 75.0, Tactic::Retranca, Tactic::PosseDeBola);
        let neutral = formation_notes(Formation::F442, 75.0, Tactic::Retranca, Tactic::Equilibrado);
        assert!((winner.midfield / neutral.midfield - 1.08).abs() < 1e-9);

        let loser = formation_notes(Formation::F442, 75.0, Tactic::PosseDeBola, Tactic::Retranca);
        let loser_neutral = formation_notes(
            Formation::F442,
            75.0,
            Tactic::PosseDeBola,
            Tactic::Equilibrado,
        );
        assert!((loser.midfield - loser_neutral.midfield).abs() < 1e-9);
    }

    #[test]
    fn player_quality_moves_the_sectors_only_a_little() {
        let strong = formation_notes(
            Formation::F442,
            90.0,
            Tactic::Equilibrado,
            Tactic::Equilibrado,
        );
        let weak = formation_notes(
            Formation::F442,
            60.0,
            Tactic::Equilibrado,
            Tactic::Equilibrado,
        );
        let ratio = strong.midfield / weak.midfield;
        assert!(ratio > 1.1 && ratio < 1.3, "ratio {ratio}");
    }
}
