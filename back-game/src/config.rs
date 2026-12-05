use std::{env, net::SocketAddr};

use secrecy::SecretString;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("environment variable {0} is not set")]
    Missing(&'static str),
    #[error("environment variable {0} is invalid")]
    Invalid(&'static str),
    #[error("failed to load the .env file")]
    DotEnv(#[from] dotenvy::Error),
}

#[derive(Debug)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: SecretString,
    pub trusted_origins: Vec<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let bind_addr = required("APP_BIND_ADDR")?
            .parse()
            .map_err(|_| ConfigError::Invalid("APP_BIND_ADDR"))?;
        let database_url = SecretString::from(required("DATABASE_URL")?);
        let trusted_origins = match env::var("APP_TRUSTED_ORIGINS") {
            Ok(raw) => parse_origins(&raw).ok_or(ConfigError::Invalid("APP_TRUSTED_ORIGINS"))?,
            Err(env::VarError::NotPresent) => Vec::new(),
            Err(env::VarError::NotUnicode(_)) => {
                return Err(ConfigError::Invalid("APP_TRUSTED_ORIGINS"));
            }
        };
        Ok(Self {
            bind_addr,
            database_url,
            trusted_origins,
        })
    }
}

fn parse_origins(raw: &str) -> Option<Vec<String>> {
    raw.split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(|origin| {
            let host = origin
                .strip_prefix("https://")
                .or_else(|| origin.strip_prefix("http://"))?;
            let valid = !host.is_empty() && !host.contains(['/', '?', '#', ' ']);
            valid.then(|| origin.to_owned())
        })
        .collect()
}

pub fn load_dotenv() -> Result<(), ConfigError> {
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(err) if err.not_found() => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn required(name: &'static str) -> Result<String, ConfigError> {
    env::var(name).map_err(|err| match err {
        env::VarError::NotPresent => ConfigError::Missing(name),
        env::VarError::NotUnicode(_) => ConfigError::Invalid(name),
    })
}

#[cfg(test)]
mod tests {
    use super::parse_origins;

    #[test]
    fn trusted_origins_are_scheme_and_host_only() {
        assert_eq!(
            parse_origins(" https://jogo.exemplo.com, http://localhost:5173 ,"),
            Some(vec![
                "https://jogo.exemplo.com".to_owned(),
                "http://localhost:5173".to_owned()
            ])
        );
        assert_eq!(parse_origins(""), Some(Vec::new()));
        for invalid in [
            "jogo.exemplo.com",
            "https://",
            "https://a.com/",
            "ftp://a.com",
        ] {
            assert_eq!(parse_origins(invalid), None, "{invalid}");
        }
    }
}
