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

#[cfg(test)]
mod tests {
    use super::{DETAILED, Foot, GOALKEEPING};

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
}
