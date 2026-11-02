pub const CODE_LENGTH: usize = 8;
pub const CODE_ALPHABET: [u8; 32] = *b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const MIN_NAME_CHARS: usize = 3;
pub const MAX_NAME_CHARS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LeagueError {
    #[error("the league code is not valid")]
    InvalidCode,
    #[error("the league name must have between {MIN_NAME_CHARS} and {MAX_NAME_CHARS} characters")]
    InvalidName,
    #[error("unknown club mode")]
    UnknownMode,
    #[error("unknown league status")]
    UnknownStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LeagueCode(String);

impl LeagueCode {
    pub fn parse(raw: &str) -> Result<Self, LeagueError> {
        let code: String = raw
            .trim()
            .chars()
            .filter(|character| *character != '-')
            .map(|character| character.to_ascii_uppercase())
            .collect();
        let valid =
            code.len() == CODE_LENGTH && code.bytes().all(|byte| CODE_ALPHABET.contains(&byte));
        if valid {
            Ok(Self(code))
        } else {
            Err(LeagueError::InvalidCode)
        }
    }

    #[must_use]
    pub fn from_random(bytes: [u8; CODE_LENGTH]) -> Self {
        let code = bytes
            .into_iter()
            .filter_map(|byte| {
                CODE_ALPHABET
                    .get(usize::from(byte) % CODE_ALPHABET.len())
                    .map(|symbol| char::from(*symbol))
            })
            .collect();
        Self(code)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeagueName(String);

impl LeagueName {
    pub fn parse(raw: &str) -> Result<Self, LeagueError> {
        let name = raw.trim();
        let length = name.chars().count();
        if (MIN_NAME_CHARS..=MAX_NAME_CHARS).contains(&length)
            && !name.chars().any(char::is_control)
        {
            Ok(Self(name.to_owned()))
        } else {
            Err(LeagueError::InvalidName)
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LeagueStatus {
    Setup,
    Preparation,
    Season,
}

impl LeagueStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Preparation => "preparation",
            Self::Season => "season",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, LeagueError> {
        match raw {
            "setup" => Ok(Self::Setup),
            "preparation" => Ok(Self::Preparation),
            "season" => Ok(Self::Season),
            _ => Err(LeagueError::UnknownStatus),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClubMode {
    Real,
    Base,
}

impl ClubMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Real => "real",
            Self::Base => "base",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, LeagueError> {
        match raw {
            "real" => Ok(Self::Real),
            "base" => Ok(Self::Base),
            _ => Err(LeagueError::UnknownMode),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CODE_ALPHABET, ClubMode, LeagueCode, LeagueError, LeagueName, LeagueStatus};

    #[test]
    fn codes_are_normalized_before_validation() {
        assert_eq!(
            LeagueCode::parse(" abcd-2345 ").map(|code| code.as_str().to_owned()),
            Ok("ABCD2345".to_owned())
        );
    }

    #[test]
    fn ambiguous_or_wrong_length_codes_are_rejected() {
        for raw in [
            "ABCD234",
            "ABCD23456",
            "ABCD234O",
            "ABCD2341",
            "ABCD234I",
            "ABCD 234",
        ] {
            assert_eq!(
                LeagueCode::parse(raw),
                Err(LeagueError::InvalidCode),
                "{raw}"
            );
        }
    }

    #[test]
    fn random_codes_use_only_the_alphabet() {
        let code = LeagueCode::from_random([0, 31, 32, 63, 64, 200, 255, 7]);
        assert_eq!(code.as_str().len(), 8);
        assert!(
            code.as_str()
                .bytes()
                .all(|byte| CODE_ALPHABET.contains(&byte))
        );
        assert_eq!(LeagueCode::parse(code.as_str()), Ok(code));
    }

    #[test]
    fn league_names_are_trimmed_and_bounded() {
        assert!(LeagueName::parse("  Liga dos Amigos ").is_ok());
        assert_eq!(LeagueName::parse("AB"), Err(LeagueError::InvalidName));
        assert_eq!(
            LeagueName::parse(&"x".repeat(41)),
            Err(LeagueError::InvalidName)
        );
    }

    #[test]
    fn statuses_round_trip_through_text() {
        for status in [
            LeagueStatus::Setup,
            LeagueStatus::Preparation,
            LeagueStatus::Season,
        ] {
            assert_eq!(LeagueStatus::parse(status.as_str()), Ok(status));
        }
        assert_eq!(
            LeagueStatus::parse("pausada"),
            Err(LeagueError::UnknownStatus)
        );
    }

    #[test]
    fn modes_round_trip_through_text() {
        for mode in [ClubMode::Real, ClubMode::Base] {
            assert_eq!(ClubMode::parse(mode.as_str()), Ok(mode));
        }
        assert_eq!(ClubMode::parse("misto"), Err(LeagueError::UnknownMode));
    }
}
