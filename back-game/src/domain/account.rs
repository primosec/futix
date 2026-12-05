use std::fmt;

use secrecy::{ExposeSecret, SecretString};

pub const MAX_EMAIL_LENGTH: usize = 254;
pub const MIN_PASSWORD_CHARS: usize = 12;
pub const MAX_PASSWORD_CHARS: usize = 128;
pub const MIN_DISPLAY_NAME_CHARS: usize = 2;
pub const MAX_DISPLAY_NAME_CHARS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    #[error("the email address is not valid")]
    InvalidEmail,
    #[error("the password must have at least {MIN_PASSWORD_CHARS} characters")]
    PasswordTooShort,
    #[error("the password must have at most {MAX_PASSWORD_CHARS} characters")]
    PasswordTooLong,
    #[error(
        "the coach name must have between {MIN_DISPLAY_NAME_CHARS} and {MAX_DISPLAY_NAME_CHARS} characters"
    )]
    InvalidDisplayName,
    #[error("unknown role")]
    UnknownRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Email(String);

impl Email {
    pub fn parse(raw: &str) -> Result<Self, AccountError> {
        let email = raw.trim().to_lowercase();
        let well_formed = match email.split_once('@') {
            Some((local, domain)) => {
                !local.is_empty()
                    && !domain.contains('@')
                    && domain.contains('.')
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
            }
            None => false,
        };
        let clean = !email
            .chars()
            .any(|character| character.is_whitespace() || character.is_control());
        if well_formed && clean && email.len() <= MAX_EMAIL_LENGTH {
            Ok(Self(email))
        } else {
            Err(AccountError::InvalidEmail)
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone)]
pub struct Password(SecretString);

impl Password {
    pub fn parse(raw: SecretString) -> Result<Self, AccountError> {
        let length = raw.expose_secret().chars().count();
        if length < MIN_PASSWORD_CHARS {
            return Err(AccountError::PasswordTooShort);
        }
        if length > MAX_PASSWORD_CHARS {
            return Err(AccountError::PasswordTooLong);
        }
        Ok(Self(raw))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayName(String);

impl DisplayName {
    pub fn parse(raw: &str) -> Result<Self, AccountError> {
        let name = raw.trim();
        let length = name.chars().count();
        if (MIN_DISPLAY_NAME_CHARS..=MAX_DISPLAY_NAME_CHARS).contains(&length)
            && !name.chars().any(char::is_control)
        {
            Ok(Self(name.to_owned()))
        } else {
            Err(AccountError::InvalidDisplayName)
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Player,
    Admin,
}

impl Role {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Admin => "admin",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, AccountError> {
        match raw {
            "player" => Ok(Self::Player),
            "admin" => Ok(Self::Admin),
            _ => Err(AccountError::UnknownRole),
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use secrecy::SecretString;

    use super::{AccountError, DisplayName, Email, Password, Role};

    #[test]
    fn emails_are_trimmed_and_lowercased() {
        let email = Email::parse("  Tecnico.Bom@Exemplo.COM ").expect("valid email");
        assert_eq!(email.as_str(), "tecnico.bom@exemplo.com");
    }

    #[test]
    fn malformed_emails_are_rejected() {
        for raw in [
            "",
            "sem-arroba",
            "@exemplo.com",
            "nome@",
            "nome@semponto",
            "nome@.com",
            "nome@exemplo.",
            "a@b@c.com",
            "com espaco@exemplo.com",
        ] {
            assert_eq!(Email::parse(raw), Err(AccountError::InvalidEmail), "{raw}");
        }
        let long = format!("{}@exemplo.com", "a".repeat(250));
        assert_eq!(Email::parse(&long), Err(AccountError::InvalidEmail));
    }

    #[test]
    fn passwords_need_twelve_to_one_hundred_twenty_eight_characters() {
        let password = |raw: &str| Password::parse(SecretString::from(raw.to_owned()));
        for short in ["curta", "senha-boa-1"] {
            assert_eq!(
                password(short).map(|_| ()),
                Err(AccountError::PasswordTooShort)
            );
        }
        assert!(password("senha-boa-12").is_ok());
        assert!(password("ãéíõúçãéíõúç").is_ok());
        assert_eq!(
            password(&"x".repeat(129)).map(|_| ()),
            Err(AccountError::PasswordTooLong)
        );
    }

    #[test]
    fn coach_names_are_trimmed_and_bounded() {
        assert_eq!(
            DisplayName::parse("  Tite  ").map(|name| name.as_str().to_owned()),
            Ok("Tite".to_owned())
        );
        assert_eq!(
            DisplayName::parse("T"),
            Err(AccountError::InvalidDisplayName)
        );
        assert_eq!(
            DisplayName::parse(&"x".repeat(31)),
            Err(AccountError::InvalidDisplayName)
        );
        assert_eq!(
            DisplayName::parse("nome\u{7}"),
            Err(AccountError::InvalidDisplayName)
        );
    }

    #[test]
    fn roles_round_trip_through_text() {
        for role in [Role::Player, Role::Admin] {
            assert_eq!(Role::parse(role.as_str()), Ok(role));
        }
        assert_eq!(Role::parse("root"), Err(AccountError::UnknownRole));
    }
}
