use super::position::Position::{self, Ata, Gol, Ld, Le, Mc, Md, Me, Mei, Pd, Pe, Vol, Zag};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Formation {
    F442,
    F433,
    F4231,
    F4141,
    F4312,
    F352,
    F343,
    F532,
    F541,
}

impl Formation {
    pub const ALL: [Self; 9] = [
        Self::F442,
        Self::F433,
        Self::F4231,
        Self::F4141,
        Self::F4312,
        Self::F352,
        Self::F343,
        Self::F532,
        Self::F541,
    ];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::F442 => "4-4-2",
            Self::F433 => "4-3-3",
            Self::F4231 => "4-2-3-1",
            Self::F4141 => "4-1-4-1",
            Self::F4312 => "4-3-1-2",
            Self::F352 => "3-5-2",
            Self::F343 => "3-4-3",
            Self::F532 => "5-3-2",
            Self::F541 => "5-4-1",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|formation| formation.code() == code)
    }

    #[must_use]
    pub const fn slots(self) -> [Position; 11] {
        match self {
            Self::F442 => [Gol, Ld, Zag, Zag, Le, Md, Mc, Mc, Me, Ata, Ata],
            Self::F433 => [Gol, Ld, Zag, Zag, Le, Vol, Mc, Mc, Pd, Pe, Ata],
            Self::F4231 => [Gol, Ld, Zag, Zag, Le, Vol, Vol, Pd, Mei, Pe, Ata],
            Self::F4141 => [Gol, Ld, Zag, Zag, Le, Vol, Md, Mc, Mc, Me, Ata],
            Self::F4312 => [Gol, Ld, Zag, Zag, Le, Vol, Mc, Mc, Mei, Ata, Ata],
            Self::F352 => [Gol, Zag, Zag, Zag, Md, Vol, Vol, Mei, Me, Ata, Ata],
            Self::F343 => [Gol, Zag, Zag, Zag, Md, Mc, Mc, Me, Pd, Pe, Ata],
            Self::F532 => [Gol, Ld, Zag, Zag, Zag, Le, Vol, Mc, Mc, Ata, Ata],
            Self::F541 => [Gol, Ld, Zag, Zag, Zag, Le, Md, Mc, Mc, Me, Ata],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Formation;
    use crate::domain::position::Position;

    #[test]
    fn every_formation_has_exactly_one_goalkeeper() {
        for formation in Formation::ALL {
            let goalkeepers = formation
                .slots()
                .into_iter()
                .filter(|slot| *slot == Position::Gol)
                .count();
            assert_eq!(goalkeepers, 1, "{}", formation.code());
        }
    }

    #[test]
    fn codes_are_unique() {
        for (index, formation) in Formation::ALL.into_iter().enumerate() {
            for other in Formation::ALL.into_iter().skip(index + 1) {
                assert_ne!(formation.code(), other.code());
            }
        }
    }
}
