use std::sync::LazyLock;

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use rand::{TryRng, rngs::SysRng};
use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};

pub const TOKEN_BYTES: usize = 32;
pub const TOKEN_HEX_LENGTH: usize = TOKEN_BYTES * 2;

const HEX_DIGITS: [u8; 16] = *b"0123456789abcdef";

pub type TokenHash = [u8; 32];

#[derive(Debug, thiserror::Error)]
pub enum SecurityError {
    #[error("the operating system random generator failed")]
    Random,
    #[error("failed to hash the password")]
    Hash,
}

#[derive(Debug, Clone)]
pub struct Token(SecretString);

impl Token {
    pub fn generate() -> Result<Self, SecurityError> {
        let bytes: [u8; TOKEN_BYTES] = random_bytes()?;
        let mut hex = String::with_capacity(TOKEN_HEX_LENGTH);
        for byte in bytes {
            for nibble in [byte >> 4, byte & 0x0f] {
                if let Some(digit) = HEX_DIGITS.get(usize::from(nibble)) {
                    hex.push(char::from(*digit));
                }
            }
        }
        Ok(Self(SecretString::from(hex)))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }

    #[must_use]
    pub fn hash(&self) -> TokenHash {
        hash_token(self.expose())
    }
}

#[must_use]
pub fn is_token_format(raw: &str) -> bool {
    raw.len() == TOKEN_HEX_LENGTH && raw.bytes().all(|byte| HEX_DIGITS.contains(&byte))
}

#[must_use]
pub fn hash_token(raw: &str) -> TokenHash {
    Sha256::digest(raw.as_bytes()).into()
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N], SecurityError> {
    let mut bytes = [0_u8; N];
    SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| SecurityError::Random)?;
    Ok(bytes)
}

pub fn hash_password(password: &str) -> Result<String, SecurityError> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|_| SecurityError::Hash)
}

#[must_use]
pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    Token::generate()
        .ok()
        .and_then(|token| hash_password(token.expose()).ok())
        .unwrap_or_default()
});

#[must_use]
pub fn dummy_hash() -> &'static str {
    &DUMMY_HASH
}

#[cfg(test)]
mod tests {
    use super::{
        TOKEN_HEX_LENGTH, Token, dummy_hash, hash_password, hash_token, is_token_format,
        verify_password,
    };

    #[test]
    fn tokens_are_long_random_hex_strings() {
        let first = Token::generate().expect("random bytes");
        let second = Token::generate().expect("random bytes");
        assert_eq!(first.expose().len(), TOKEN_HEX_LENGTH);
        assert!(is_token_format(first.expose()));
        assert_ne!(first.expose(), second.expose());
        assert_eq!(first.hash(), hash_token(first.expose()));
        assert_ne!(first.hash(), second.hash());
    }

    #[test]
    fn token_format_rejects_anything_else() {
        assert!(!is_token_format("abc"));
        assert!(!is_token_format(&"G".repeat(TOKEN_HEX_LENGTH)));
        assert!(!is_token_format(&"A".repeat(TOKEN_HEX_LENGTH)));
    }

    #[test]
    fn passwords_verify_only_against_their_own_hash() {
        let hash = hash_password("senha-muito-boa").expect("hash");
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("senha-muito-boa", &hash));
        assert!(!verify_password("senha-errada-1", &hash));
        assert!(!verify_password("senha-muito-boa", "lixo"));
        assert!(!verify_password("qualquer-coisa", dummy_hash()));
    }
}
