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
    extra_percent: i16,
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
    let bonus = extra_percent
        + if own.beats(rival) {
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
    use super::{REFERENCE_DANGER_RATIO, SectorNotes, notes};
    use crate::domain::{formation::Formation, tactic::Tactic};

    fn formation_notes(overall: f64, own: Tactic, rival: Tactic, extra: i16) -> SectorNotes {
        notes(
            Formation::F442
                .slots()
                .into_iter()
                .map(|slot| (slot, overall)),
            own,
            rival,
            extra,
        )
    }

    fn balanced(overall: f64) -> SectorNotes {
        formation_notes(overall, Tactic::Equilibrado, Tactic::Equilibrado, 0)
    }

    #[test]
    fn reference_ratio_matches_a_balanced_four_four_two() {
        let sectors = balanced(75.0);
        assert!((sectors.attack / sectors.defense - REFERENCE_DANGER_RATIO).abs() < 1e-9);
    }

    #[test]
    fn tactic_modifiers_change_the_sectors() {
        let parked = formation_notes(75.0, Tactic::Retranca, Tactic::Equilibrado, 0);
        assert!((parked.defense / balanced(75.0).defense - 1.15).abs() < 1e-9);
        assert!((parked.attack / balanced(75.0).attack - 0.85).abs() < 1e-9);
    }

    #[test]
    fn matchup_bonus_goes_only_to_the_winning_tactic() {
        let winner = formation_notes(75.0, Tactic::Retranca, Tactic::PosseDeBola, 0);
        let neutral = formation_notes(75.0, Tactic::Retranca, Tactic::Equilibrado, 0);
        assert!((winner.midfield / neutral.midfield - 1.08).abs() < 1e-9);

        let loser = formation_notes(75.0, Tactic::PosseDeBola, Tactic::Retranca, 0);
        let loser_neutral = formation_notes(75.0, Tactic::PosseDeBola, Tactic::Equilibrado, 0);
        assert!((loser.midfield - loser_neutral.midfield).abs() < 1e-9);
    }

    #[test]
    fn extra_percent_raises_every_sector() {
        let boosted = formation_notes(75.0, Tactic::Equilibrado, Tactic::Equilibrado, 5);
        let base = balanced(75.0);
        assert!((boosted.defense / base.defense - 1.05).abs() < 1e-9);
        assert!((boosted.midfield / base.midfield - 1.05).abs() < 1e-9);
        assert!((boosted.attack / base.attack - 1.05).abs() < 1e-9);
    }

    #[test]
    fn player_quality_moves_the_sectors_only_a_little() {
        let ratio = balanced(90.0).midfield / balanced(60.0).midfield;
        assert!(ratio > 1.1 && ratio < 1.3, "ratio {ratio}");
    }
}
