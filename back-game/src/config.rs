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
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let bind_addr = required("APP_BIND_ADDR")?
            .parse()
            .map_err(|_| ConfigError::Invalid("APP_BIND_ADDR"))?;
        let database_url = SecretString::from(required("DATABASE_URL")?);
        Ok(Self {
            bind_addr,
            database_url,
        })
    }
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
