use super::rating::Rating;

const WEIGHT_SCALE: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttributeKind {
    Velocidade,
    Finalizacao,
    Passe,
    Drible,
    Defesa,
    Fisico,
    Goleiro,
}

impl AttributeKind {
    pub const ALL: [Self; 7] = [
        Self::Velocidade,
        Self::Finalizacao,
        Self::Passe,
        Self::Drible,
        Self::Defesa,
        Self::Fisico,
        Self::Goleiro,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attributes {
    pub velocidade: Rating,
    pub finalizacao: Rating,
    pub passe: Rating,
    pub drible: Rating,
    pub defesa: Rating,
    pub fisico: Rating,
    pub goleiro: Rating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttributeWeights {
    pub velocidade: u16,
    pub finalizacao: u16,
    pub passe: u16,
    pub drible: u16,
    pub defesa: u16,
    pub fisico: u16,
    pub goleiro: u16,
}

impl AttributeWeights {
    #[must_use]
    pub const fn get(&self, kind: AttributeKind) -> u16 {
        match kind {
            AttributeKind::Velocidade => self.velocidade,
            AttributeKind::Finalizacao => self.finalizacao,
            AttributeKind::Passe => self.passe,
            AttributeKind::Drible => self.drible,
            AttributeKind::Defesa => self.defesa,
            AttributeKind::Fisico => self.fisico,
            AttributeKind::Goleiro => self.goleiro,
        }
    }

    #[must_use]
    pub const fn total(&self) -> u16 {
        self.velocidade
            + self.finalizacao
            + self.passe
            + self.drible
            + self.defesa
            + self.fisico
            + self.goleiro
    }
}

impl Attributes {
    #[must_use]
    pub const fn get(&self, kind: AttributeKind) -> Rating {
        match kind {
            AttributeKind::Velocidade => self.velocidade,
            AttributeKind::Finalizacao => self.finalizacao,
            AttributeKind::Passe => self.passe,
            AttributeKind::Drible => self.drible,
            AttributeKind::Defesa => self.defesa,
            AttributeKind::Fisico => self.fisico,
            AttributeKind::Goleiro => self.goleiro,
        }
    }

    pub fn raise(&mut self, kind: AttributeKind) -> bool {
        let Ok(raised) = Rating::new(self.get(kind).value() + 1) else {
            return false;
        };
        *self.field_mut(kind) = raised;
        true
    }

    pub fn lower(&mut self, kind: AttributeKind) -> bool {
        let Some(Ok(lowered)) = self.get(kind).value().checked_sub(1).map(Rating::new) else {
            return false;
        };
        *self.field_mut(kind) = lowered;
        true
    }

    const fn field_mut(&mut self, kind: AttributeKind) -> &mut Rating {
        match kind {
            AttributeKind::Velocidade => &mut self.velocidade,
            AttributeKind::Finalizacao => &mut self.finalizacao,
            AttributeKind::Passe => &mut self.passe,
            AttributeKind::Drible => &mut self.drible,
            AttributeKind::Defesa => &mut self.defesa,
            AttributeKind::Fisico => &mut self.fisico,
            AttributeKind::Goleiro => &mut self.goleiro,
        }
    }

    #[must_use]
    pub fn weighted_overall(&self, weights: &AttributeWeights) -> Rating {
        let weighted: u32 = [
            (self.velocidade, weights.velocidade),
            (self.finalizacao, weights.finalizacao),
            (self.passe, weights.passe),
            (self.drible, weights.drible),
            (self.defesa, weights.defesa),
            (self.fisico, weights.fisico),
            (self.goleiro, weights.goleiro),
        ]
        .into_iter()
        .map(|(rating, weight)| u32::from(rating.value()) * u32::from(weight))
        .sum();

        Rating::saturating((weighted + WEIGHT_SCALE / 2) / WEIGHT_SCALE)
    }
}

#[cfg(test)]
mod tests {
    use super::{AttributeKind, AttributeWeights, Attributes};
    use crate::domain::rating::Rating;

    #[test]
    fn raise_adds_one_point_up_to_the_maximum() {
        let mut attributes = uniform(98);
        assert!(attributes.raise(AttributeKind::Passe));
        assert_eq!(attributes.get(AttributeKind::Passe).value(), 99);
        assert!(!attributes.raise(AttributeKind::Passe));
        assert_eq!(attributes.get(AttributeKind::Passe).value(), 99);
        assert_eq!(attributes.get(AttributeKind::Drible).value(), 98);
    }

    #[test]
    fn lower_removes_one_point_down_to_the_minimum() {
        let mut attributes = uniform(2);
        assert!(attributes.lower(AttributeKind::Defesa));
        assert_eq!(attributes.get(AttributeKind::Defesa).value(), 1);
        assert!(!attributes.lower(AttributeKind::Defesa));
        assert_eq!(attributes.get(AttributeKind::Defesa).value(), 1);
        assert_eq!(attributes.get(AttributeKind::Fisico).value(), 2);
    }

    fn uniform(value: u8) -> Attributes {
        let rating = Rating::new(value).expect("valid rating");
        Attributes {
            velocidade: rating,
            finalizacao: rating,
            passe: rating,
            drible: rating,
            defesa: rating,
            fisico: rating,
            goleiro: rating,
        }
    }

    const ONLY_DEFENSE: AttributeWeights = AttributeWeights {
        velocidade: 0,
        finalizacao: 0,
        passe: 0,
        drible: 0,
        defesa: 100,
        fisico: 0,
        goleiro: 0,
    };

    #[test]
    fn weighted_overall_follows_the_weights() {
        let mut attributes = uniform(50);
        attributes.defesa = Rating::new(80).expect("valid rating");
        assert_eq!(attributes.weighted_overall(&ONLY_DEFENSE).value(), 80);
    }

    #[test]
    fn weighted_overall_rounds_half_up() {
        let half = AttributeWeights {
            defesa: 150,
            ..ONLY_DEFENSE
        };
        let below_half = AttributeWeights {
            defesa: 149,
            ..ONLY_DEFENSE
        };
        assert_eq!(uniform(1).weighted_overall(&half).value(), 2);
        assert_eq!(uniform(1).weighted_overall(&below_half).value(), 1);
    }

    #[test]
    fn weighted_overall_saturates_at_the_maximum() {
        let weights = AttributeWeights {
            defesa: 120,
            ..ONLY_DEFENSE
        };
        assert_eq!(uniform(99).weighted_overall(&weights).value(), 99);
    }
}
