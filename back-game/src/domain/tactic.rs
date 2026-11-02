pub const MATCHUP_BONUS_PERCENT: i16 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tactic {
    Equilibrado,
    Retranca,
    ContraAtaque,
    PosseDeBola,
    PressaoAlta,
    AtaqueTotal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectorModifiers {
    pub defense: i16,
    pub midfield: i16,
    pub attack: i16,
}

impl Tactic {
    pub const ALL: [Self; 6] = [
        Self::Equilibrado,
        Self::Retranca,
        Self::ContraAtaque,
        Self::PosseDeBola,
        Self::PressaoAlta,
        Self::AtaqueTotal,
    ];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Equilibrado => "equilibrado",
            Self::Retranca => "retranca",
            Self::ContraAtaque => "contra-ataque",
            Self::PosseDeBola => "posse-de-bola",
            Self::PressaoAlta => "pressao-alta",
            Self::AtaqueTotal => "ataque-total",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tactic| tactic.code() == code)
    }

    #[must_use]
    pub const fn modifiers(self) -> SectorModifiers {
        let (defense, midfield, attack) = match self {
            Self::Equilibrado => (0, 0, 0),
            Self::Retranca => (15, 0, -15),
            Self::ContraAtaque => (5, -10, 5),
            Self::PosseDeBola => (-5, 15, -10),
            Self::PressaoAlta => (-10, 10, 5),
            Self::AtaqueTotal => (-15, 0, 15),
        };
        SectorModifiers {
            defense,
            midfield,
            attack,
        }
    }

    #[must_use]
    pub const fn beats(self, rival: Self) -> bool {
        matches!(
            (self, rival),
            (Self::Retranca, Self::PosseDeBola | Self::ContraAtaque)
                | (Self::ContraAtaque, Self::AtaqueTotal | Self::PressaoAlta)
                | (Self::PosseDeBola, Self::ContraAtaque | Self::AtaqueTotal)
                | (Self::PressaoAlta, Self::PosseDeBola | Self::Retranca)
                | (Self::AtaqueTotal, Self::Retranca | Self::PressaoAlta)
        )
    }

    #[must_use]
    pub const fn extra_condition_cost(self) -> u8 {
        match self {
            Self::PressaoAlta => 1,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Tactic;

    fn wins(tactic: Tactic) -> usize {
        Tactic::ALL
            .into_iter()
            .filter(|rival| tactic.beats(*rival))
            .count()
    }

    fn losses(tactic: Tactic) -> usize {
        Tactic::ALL
            .into_iter()
            .filter(|rival| rival.beats(tactic))
            .count()
    }

    #[test]
    fn every_active_tactic_beats_two_and_loses_to_two() {
        for tactic in Tactic::ALL
            .into_iter()
            .filter(|tactic| *tactic != Tactic::Equilibrado)
        {
            assert_eq!(wins(tactic), 2, "{}", tactic.code());
            assert_eq!(losses(tactic), 2, "{}", tactic.code());
        }
    }

    #[test]
    fn balanced_tactic_is_neutral() {
        assert_eq!(wins(Tactic::Equilibrado), 0);
        assert_eq!(losses(Tactic::Equilibrado), 0);
    }

    #[test]
    fn no_tactic_beats_itself_or_a_tactic_that_beats_it() {
        for tactic in Tactic::ALL {
            assert!(!tactic.beats(tactic));
            for rival in Tactic::ALL {
                assert!(!(tactic.beats(rival) && rival.beats(tactic)));
            }
        }
    }

    #[test]
    fn modifiers_net_to_zero_except_high_press() {
        for tactic in Tactic::ALL {
            let modifiers = tactic.modifiers();
            let net = modifiers.defense + modifiers.midfield + modifiers.attack;
            let expected = if tactic == Tactic::PressaoAlta { 5 } else { 0 };
            assert_eq!(net, expected, "{}", tactic.code());
        }
    }

    #[test]
    fn only_high_press_costs_extra_condition() {
        for tactic in Tactic::ALL {
            let expected = u8::from(tactic == Tactic::PressaoAlta);
            assert_eq!(tactic.extra_condition_cost(), expected);
        }
    }
}
