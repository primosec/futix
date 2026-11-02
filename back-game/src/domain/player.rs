use std::fmt;

use uuid::Uuid;

use super::{attributes::Attributes, position::Position, rating::Rating};

pub const MAX_NAME_LENGTH: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(Uuid);

impl PlayerId {
    #[must_use]
    pub const fn new(id: Uuid) -> Self {
        Self(id)
    }

    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for PlayerId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}
pub const MIN_AGE: u8 = 15;
pub const MAX_AGE: u8 = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Positions {
    primary: Position,
    alternatives: Vec<Position>,
}

impl Positions {
    #[must_use]
    pub fn new(primary: Position, alternatives: impl IntoIterator<Item = Position>) -> Self {
        let mut unique = Vec::new();
        for position in alternatives {
            if position != primary && !unique.contains(&position) {
                unique.push(position);
            }
        }
        Self {
            primary,
            alternatives: unique,
        }
    }

    #[must_use]
    pub const fn primary(&self) -> Position {
        self.primary
    }

    #[must_use]
    pub fn alternatives(&self) -> &[Position] {
        &self.alternatives
    }

    #[must_use]
    pub fn contains(&self, position: Position) -> bool {
        self.primary == position || self.alternatives.contains(&position)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlayerError {
    #[error("player name must not be empty")]
    EmptyName,
    #[error("player name must have at most {MAX_NAME_LENGTH} characters")]
    NameTooLong,
    #[error("player age must be between {MIN_AGE} and {MAX_AGE}, got {0}")]
    InvalidAge(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    name: String,
    positions: Positions,
    attributes: Attributes,
    age: u8,
}

impl Player {
    pub fn new(
        name: &str,
        positions: Positions,
        attributes: Attributes,
        age: u8,
    ) -> Result<Self, PlayerError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(PlayerError::EmptyName);
        }
        if name.chars().count() > MAX_NAME_LENGTH {
            return Err(PlayerError::NameTooLong);
        }
        if !(MIN_AGE..=MAX_AGE).contains(&age) {
            return Err(PlayerError::InvalidAge(age));
        }
        Ok(Self {
            name: name.to_owned(),
            positions,
            attributes,
            age,
        })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn positions(&self) -> &Positions {
        &self.positions
    }

    #[must_use]
    pub const fn attributes(&self) -> &Attributes {
        &self.attributes
    }

    #[must_use]
    pub const fn age(&self) -> u8 {
        self.age
    }

    #[must_use]
    pub fn overall(&self) -> Rating {
        self.weighted_overall(self.positions.primary())
    }

    #[must_use]
    pub fn overall_at(&self, position: Position) -> Rating {
        if self.positions.contains(position) {
            self.weighted_overall(position)
        } else {
            Rating::saturating(u32::from(self.overall().value()) / 2)
        }
    }

    fn weighted_overall(&self, position: Position) -> Rating {
        self.attributes
            .weighted_overall(&position.overall_weights())
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_NAME_LENGTH, Player, PlayerError, Positions};
    use crate::domain::{attributes::Attributes, position::Position, rating::Rating};

    fn rating(value: u8) -> Rating {
        Rating::new(value).expect("valid rating")
    }

    fn striker_attributes() -> Attributes {
        Attributes {
            velocidade: rating(90),
            finalizacao: rating(88),
            passe: rating(75),
            drible: rating(86),
            defesa: rating(35),
            fisico: rating(78),
            goleiro: rating(10),
        }
    }

    fn striker() -> Player {
        Player::new(
            "Atacante Teste",
            Positions::new(Position::Ata, [Position::Pe]),
            striker_attributes(),
            24,
        )
        .expect("valid player")
    }

    #[test]
    fn positions_drop_duplicates_and_the_primary() {
        let positions = Positions::new(Position::Ata, [Position::Pe, Position::Ata, Position::Pe]);
        assert_eq!(positions.alternatives(), &[Position::Pe]);
        assert!(positions.contains(Position::Ata));
        assert!(!positions.contains(Position::Zag));
    }

    #[test]
    fn overall_uses_the_primary_position_weights() {
        let player = striker();
        let expected = player
            .attributes()
            .weighted_overall(&Position::Ata.overall_weights());
        assert_eq!(player.overall(), expected);
    }

    #[test]
    fn alternative_position_uses_its_own_weights() {
        let player = striker();
        let expected = player
            .attributes()
            .weighted_overall(&Position::Pe.overall_weights());
        assert_eq!(player.overall_at(Position::Pe), expected);
    }

    #[test]
    fn unlisted_position_halves_the_overall() {
        let player = striker();
        assert_eq!(
            player.overall_at(Position::Gol).value(),
            player.overall().value() / 2
        );
    }

    #[test]
    fn rejects_blank_names() {
        let result = Player::new(
            "   ",
            Positions::new(Position::Ata, []),
            striker_attributes(),
            24,
        );
        assert_eq!(result, Err(PlayerError::EmptyName));
    }

    #[test]
    fn rejects_names_that_are_too_long() {
        let name = "a".repeat(MAX_NAME_LENGTH + 1);
        let result = Player::new(
            &name,
            Positions::new(Position::Ata, []),
            striker_attributes(),
            24,
        );
        assert_eq!(result, Err(PlayerError::NameTooLong));
    }

    #[test]
    fn rejects_ages_outside_the_range() {
        let result = Player::new(
            "Jogador",
            Positions::new(Position::Ata, []),
            striker_attributes(),
            12,
        );
        assert_eq!(result, Err(PlayerError::InvalidAge(12)));
    }

    #[test]
    fn trims_the_name() {
        assert_eq!(striker().name(), "Atacante Teste");
        let player = Player::new(
            "  Nome  ",
            Positions::new(Position::Ata, []),
            striker_attributes(),
            24,
        )
        .expect("valid player");
        assert_eq!(player.name(), "Nome");
    }
}
