use super::rating::Rating;

const WEIGHT_SCALE: u32 = 100;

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
    use super::{AttributeWeights, Attributes};
    use crate::domain::rating::Rating;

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
