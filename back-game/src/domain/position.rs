use super::attributes::AttributeWeights;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Position {
    Gol,
    Ld,
    Le,
    Zag,
    Vol,
    Mc,
    Md,
    Me,
    Mei,
    Pd,
    Pe,
    Ata,
}

const fn weights(
    velocidade: u16,
    finalizacao: u16,
    passe: u16,
    drible: u16,
    defesa: u16,
    fisico: u16,
    goleiro: u16,
) -> AttributeWeights {
    AttributeWeights {
        velocidade,
        finalizacao,
        passe,
        drible,
        defesa,
        fisico,
        goleiro,
    }
}

impl Position {
    pub const ALL: [Self; 12] = [
        Self::Gol,
        Self::Ld,
        Self::Le,
        Self::Zag,
        Self::Vol,
        Self::Mc,
        Self::Md,
        Self::Me,
        Self::Mei,
        Self::Pd,
        Self::Pe,
        Self::Ata,
    ];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Gol => "GOL",
            Self::Ld => "LD",
            Self::Le => "LE",
            Self::Zag => "ZAG",
            Self::Vol => "VOL",
            Self::Mc => "MC",
            Self::Md => "MD",
            Self::Me => "ME",
            Self::Mei => "MEI",
            Self::Pd => "PD",
            Self::Pe => "PE",
            Self::Ata => "ATA",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|position| position.code() == code)
    }

    #[must_use]
    pub const fn overall_weights(self) -> AttributeWeights {
        match self {
            Self::Gol => weights(2, 0, 5, 0, 0, 0, 95),
            Self::Ld | Self::Le => weights(15, 0, 13, 13, 58, 5, 0),
            Self::Zag => weights(1, 0, 4, 4, 74, 18, 0),
            Self::Vol => weights(1, 0, 23, 17, 53, 12, 0),
            Self::Mc => weights(1, 5, 37, 37, 16, 6, 0),
            Self::Md | Self::Me => weights(11, 9, 36, 40, 0, 6, 0),
            Self::Mei => weights(6, 17, 31, 43, 2, 3, 0),
            Self::Pd | Self::Pe => weights(10, 19, 25, 44, 0, 3, 0),
            Self::Ata => weights(4, 62, 0, 22, 0, 12, 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Position;

    #[test]
    fn codes_round_trip() {
        for position in Position::ALL {
            assert_eq!(Position::from_code(position.code()), Some(position));
        }
    }

    #[test]
    fn unknown_code_is_rejected() {
        assert_eq!(Position::from_code("XYZ"), None);
    }

    #[test]
    fn weights_stay_close_to_a_weighted_average() {
        for position in Position::ALL {
            let total = position.overall_weights().total();
            assert!(
                (100..=106).contains(&total),
                "{} weights sum to {total}",
                position.code()
            );
        }
    }
}
