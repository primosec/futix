use std::ops::RangeInclusive;

use super::rating::Rating;

pub const DETAILED: [&str; 29] = [
    "acceleration",
    "sprint_speed",
    "positioning",
    "finishing",
    "shot_power",
    "long_shots",
    "volleys",
    "penalties",
    "vision",
    "crossing",
    "free_kick_accuracy",
    "short_passing",
    "long_passing",
    "curve",
    "dribbling",
    "agility",
    "balance",
    "reactions",
    "ball_control",
    "composure",
    "interceptions",
    "heading_accuracy",
    "defensive_awareness",
    "standing_tackle",
    "sliding_tackle",
    "jumping",
    "stamina",
    "strength",
    "aggression",
];

pub const GOALKEEPING: [&str; 5] = [
    "gk_diving",
    "gk_handling",
    "gk_kicking",
    "gk_positioning",
    "gk_reflexes",
];

pub const STARS: RangeInclusive<u8> = 1..=5;
pub const HEIGHT_CM: RangeInclusive<u16> = 140..=230;
pub const WEIGHT_KG: RangeInclusive<u16> = 40..=150;
pub const MAX_PLAY_STYLES: usize = 20;
pub const MAX_PLAY_STYLE_LENGTH: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CardError {
    #[error("the card needs each detailed attribute once, from 1 to 99")]
    Detailed,
    #[error("the goalkeeping attributes must be all five, from 1 to 99, or none")]
    Goalkeeping,
    #[error("weak foot must be between 1 and 5")]
    WeakFoot,
    #[error("skill moves must be between 1 and 5")]
    SkillMoves,
    #[error("height must be between 140 and 230 cm")]
    Height,
    #[error("weight must be between 40 and 150 kg")]
    Weight,
    #[error(
        "play styles must be at most {MAX_PLAY_STYLES} distinct names of up to {MAX_PLAY_STYLE_LENGTH} characters, without commas"
    )]
    PlayStyles,
}

impl CardError {
    #[must_use]
    pub const fn field(self) -> &'static str {
        match self {
            Self::Detailed => "detailed",
            Self::Goalkeeping => "goalkeeping",
            Self::WeakFoot => "weak_foot",
            Self::SkillMoves => "skill_moves",
            Self::Height => "height_cm",
            Self::Weight => "weight_kg",
            Self::PlayStyles => "play_styles",
        }
    }
}

#[must_use]
pub fn ordered(names: &[&str], given: &[(String, u8)]) -> Option<Vec<u8>> {
    if given.len() != names.len() {
        return None;
    }
    names
        .iter()
        .map(|name| {
            let mut matching = given.iter().filter(|(given_name, _)| given_name == name);
            match (matching.next(), matching.next()) {
                (Some((_, value)), None) => Some(*value),
                _ => None,
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foot {
    Right,
    Left,
}

impl Foot {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        [Self::Right, Self::Left]
            .into_iter()
            .find(|foot| foot.code() == code)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub detailed: Vec<u8>,
    pub goalkeeping: Option<Vec<u8>>,
    pub weak_foot: u8,
    pub skill_moves: u8,
    pub preferred_foot: Foot,
    pub height_cm: u16,
    pub weight_kg: u16,
    pub play_styles: Vec<String>,
}

impl Card {
    pub fn validate(&self) -> Result<(), CardError> {
        let ratings = |values: &[u8]| values.iter().all(|value| Rating::new(*value).is_ok());
        if self.detailed.len() != DETAILED.len() || !ratings(&self.detailed) {
            return Err(CardError::Detailed);
        }
        if self
            .goalkeeping
            .as_ref()
            .is_some_and(|values| values.len() != GOALKEEPING.len() || !ratings(values))
        {
            return Err(CardError::Goalkeeping);
        }
        if !STARS.contains(&self.weak_foot) {
            return Err(CardError::WeakFoot);
        }
        if !STARS.contains(&self.skill_moves) {
            return Err(CardError::SkillMoves);
        }
        if !HEIGHT_CM.contains(&self.height_cm) {
            return Err(CardError::Height);
        }
        if !WEIGHT_KG.contains(&self.weight_kg) {
            return Err(CardError::Weight);
        }
        let valid_style = |style: &String| {
            let length = style.chars().count();
            (1..=MAX_PLAY_STYLE_LENGTH).contains(&length)
                && style.trim() == style
                && !style.contains(',')
                && !style.chars().any(char::is_control)
        };
        let distinct = self
            .play_styles
            .iter()
            .enumerate()
            .all(|(index, style)| !self.play_styles[..index].contains(style));
        if self.play_styles.len() > MAX_PLAY_STYLES
            || !distinct
            || !self.play_styles.iter().all(valid_style)
        {
            return Err(CardError::PlayStyles);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Card, CardError, DETAILED, Foot, GOALKEEPING, ordered};

    fn card() -> Card {
        Card {
            detailed: vec![70; DETAILED.len()],
            goalkeeping: None,
            weak_foot: 3,
            skill_moves: 4,
            preferred_foot: Foot::Left,
            height_cm: 180,
            weight_kg: 75,
            play_styles: vec!["Rapid".to_owned(), "Quick Step+".to_owned()],
        }
    }

    #[test]
    fn attribute_names_are_unique() {
        let mut names: Vec<&str> = DETAILED.iter().chain(&GOALKEEPING).copied().collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before);
    }

    #[test]
    fn feet_round_trip_through_their_codes() {
        for foot in [Foot::Right, Foot::Left] {
            assert_eq!(Foot::from_code(foot.code()), Some(foot));
        }
        assert_eq!(Foot::from_code("both"), None);
    }

    #[test]
    fn a_complete_card_is_valid() {
        assert_eq!(card().validate(), Ok(()));
        let keeper = Card {
            goalkeeping: Some(vec![80; GOALKEEPING.len()]),
            ..card()
        };
        assert_eq!(keeper.validate(), Ok(()));
    }

    #[test]
    fn each_rule_of_the_card_names_its_field() {
        let cases = [
            (
                Card {
                    detailed: vec![70; 28],
                    ..card()
                },
                CardError::Detailed,
            ),
            (
                Card {
                    detailed: [vec![0], vec![70; 28]].concat(),
                    ..card()
                },
                CardError::Detailed,
            ),
            (
                Card {
                    goalkeeping: Some(vec![80; 4]),
                    ..card()
                },
                CardError::Goalkeeping,
            ),
            (
                Card {
                    goalkeeping: Some(vec![100; 5]),
                    ..card()
                },
                CardError::Goalkeeping,
            ),
            (
                Card {
                    weak_foot: 0,
                    ..card()
                },
                CardError::WeakFoot,
            ),
            (
                Card {
                    skill_moves: 6,
                    ..card()
                },
                CardError::SkillMoves,
            ),
            (
                Card {
                    height_cm: 139,
                    ..card()
                },
                CardError::Height,
            ),
            (
                Card {
                    weight_kg: 151,
                    ..card()
                },
                CardError::Weight,
            ),
            (
                Card {
                    play_styles: vec!["Rapid".to_owned(); 2],
                    ..card()
                },
                CardError::PlayStyles,
            ),
            (
                Card {
                    play_styles: vec!["Rapid, Power".to_owned()],
                    ..card()
                },
                CardError::PlayStyles,
            ),
            (
                Card {
                    play_styles: vec![" Rapid".to_owned()],
                    ..card()
                },
                CardError::PlayStyles,
            ),
            (
                Card {
                    play_styles: vec![String::new()],
                    ..card()
                },
                CardError::PlayStyles,
            ),
            (
                Card {
                    play_styles: (0..21).map(|style| style.to_string()).collect(),
                    ..card()
                },
                CardError::PlayStyles,
            ),
        ];
        for (invalid, error) in cases {
            assert_eq!(invalid.validate(), Err(error), "{}", error.field());
        }
    }

    #[test]
    fn named_values_follow_the_fixed_order() {
        let given: Vec<(String, u8)> = GOALKEEPING
            .iter()
            .rev()
            .zip(1..)
            .map(|(name, value)| ((*name).to_owned(), value))
            .collect();
        assert_eq!(ordered(&GOALKEEPING, &given), Some(vec![5, 4, 3, 2, 1]));
        assert_eq!(ordered(&GOALKEEPING, &given[1..]), None);
        let mut repeated = given.clone();
        repeated[0].0 = repeated[1].0.clone();
        assert_eq!(ordered(&GOALKEEPING, &repeated), None);
        let mut unknown = given;
        unknown[0].0 = "gk_speed".to_owned();
        assert_eq!(ordered(&GOALKEEPING, &unknown), None);
    }
}
