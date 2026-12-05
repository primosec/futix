use std::{net::IpAddr, time::Instant};

use secrecy::{ExposeSecret, SecretString};
use sqlx::PgPool;
use tokio::sync::AcquireError;
use uuid::Uuid;

use super::throttle::AuthThrottle;
use crate::{
    domain::account::{AccountError, DisplayName, Email, Password, Role},
    repositories::{self, invites, sessions, users},
    security::{self, SecurityError, Token},
};

pub const INVITE_VALID_DAYS: i32 = 7;
pub const SESSION_VALID_DAYS: i32 = 30;
pub const SESSION_IDLE_DAYS: i32 = 7;
pub const SESSION_TOUCH_MINUTES: i32 = 5;

#[derive(Debug, thiserror::Error)]
pub enum AccountsError {
    #[error(transparent)]
    Invalid(#[from] AccountError),
    #[error("the invite is unknown, used or expired")]
    InvalidInvite,
    #[error("the email is already registered")]
    EmailTaken,
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("too many failed attempts")]
    TooManyAttempts,
    #[error("the user is not allowed to do this")]
    Forbidden,
    #[error(transparent)]
    Security(#[from] SecurityError),
    #[error("a blocking task failed")]
    Task(#[from] tokio::task::JoinError),
    #[error("the password hashing queue is closed")]
    Hashing(#[from] AcquireError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentUser {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: Role,
}

impl CurrentUser {
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin
    }
}

impl TryFrom<users::UserRow> for CurrentUser {
    type Error = AccountError;

    fn try_from(row: users::UserRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            email: row.email,
            display_name: row.display_name,
            role: Role::parse(&row.role)?,
        })
    }
}

#[derive(Debug)]
pub struct Registration {
    pub invite: SecretString,
    pub email: Email,
    pub display_name: DisplayName,
    pub password: Password,
}

#[derive(Debug)]
pub struct SignedIn {
    pub user: CurrentUser,
    pub session: Token,
}

#[tracing::instrument(skip(pool, actor), fields(actor_id = %actor.id))]
pub async fn invite(
    pool: &PgPool,
    actor: &CurrentUser,
    role: Role,
) -> Result<Token, AccountsError> {
    if !actor.is_admin() {
        return Err(AccountsError::Forbidden);
    }
    create_invite(pool, Some(actor.id), role).await
}

#[tracing::instrument(skip(pool))]
pub async fn bootstrap_invite(pool: &PgPool, role: Role) -> Result<Token, AccountsError> {
    create_invite(pool, None, role).await
}

async fn create_invite(
    pool: &PgPool,
    created_by: Option<Uuid>,
    role: Role,
) -> Result<Token, AccountsError> {
    let token = Token::generate()?;
    let id = invites::insert(
        pool,
        &token.hash(),
        role.as_str(),
        created_by,
        INVITE_VALID_DAYS,
    )
    .await?;
    tracing::info!(invite_id = %id, role = %role, "invite created");
    Ok(token)
}

#[tracing::instrument(skip_all)]
pub async fn register(
    pool: &PgPool,
    throttle: &AuthThrottle,
    address: Option<IpAddr>,
    registration: Registration,
) -> Result<SignedIn, AccountsError> {
    if !throttle.admit_address(address, Instant::now()) {
        tracing::warn!("registration blocked after too many attempts from the address");
        return Err(AccountsError::TooManyAttempts);
    }
    let invite_hash = invite_hash(&registration.invite)?;
    if !invites::is_open(pool, &invite_hash).await? {
        return Err(AccountsError::InvalidInvite);
    }
    let password_hash = hash_password(throttle, registration.password).await?;

    let mut transaction = pool.begin().await?;
    let invite = invites::lock_open(&mut transaction, &invite_hash)
        .await?
        .ok_or(AccountsError::InvalidInvite)?;
    let row = users::insert(
        &mut *transaction,
        registration.email.as_str(),
        registration.display_name.as_str(),
        &password_hash,
        &invite.role,
    )
    .await
    .map_err(|error| {
        if repositories::violates(&error, users::EMAIL_CONSTRAINT) {
            AccountsError::EmailTaken
        } else {
            AccountsError::Database(error)
        }
    })?;
    invites::mark_used(&mut transaction, invite.id, row.id).await?;
    transaction.commit().await?;

    let user = CurrentUser::try_from(row)?;
    tracing::info!(user_id = %user.id, invite_id = %invite.id, "user registered");
    let session = open_session(pool, user.id).await?;
    Ok(SignedIn { user, session })
}

#[tracing::instrument(skip_all)]
pub async fn login(
    pool: &PgPool,
    throttle: &AuthThrottle,
    address: Option<IpAddr>,
    email: &str,
    password: SecretString,
) -> Result<SignedIn, AccountsError> {
    let now = Instant::now();
    if !throttle.admit_address(address, now) {
        tracing::warn!("login blocked after too many attempts from the address");
        return Err(AccountsError::TooManyAttempts);
    }
    let email = Email::parse(email).map_err(|_| AccountsError::InvalidCredentials)?;
    if !throttle.admit_email(email.as_str(), now) {
        tracing::warn!("login blocked after too many attempts for the email");
        return Err(AccountsError::TooManyAttempts);
    }

    let credentials = users::credentials_by_email(pool, email.as_str()).await?;
    let hash = credentials.as_ref().map(|row| row.password_hash.clone());
    let matches = verify_password(throttle, password, hash).await?;

    match credentials {
        Some(row) if matches => {
            throttle.signed_in(email.as_str());
            let user = CurrentUser::try_from(row.user)?;
            let session = open_session(pool, user.id).await?;
            tracing::info!(user_id = %user.id, "user logged in");
            Ok(SignedIn { user, session })
        }
        _ => {
            tracing::info!("login failed");
            Err(AccountsError::InvalidCredentials)
        }
    }
}

pub async fn authenticate(
    pool: &PgPool,
    token: &str,
) -> Result<Option<CurrentUser>, AccountsError> {
    if !security::is_token_format(token) {
        return Ok(None);
    }
    let Some(session) = sessions::find_active(
        pool,
        &security::hash_token(token),
        SESSION_IDLE_DAYS,
        SESSION_TOUCH_MINUTES,
    )
    .await?
    else {
        return Ok(None);
    };
    if session.stale {
        sessions::touch(pool, session.id).await?;
    }
    Ok(Some(CurrentUser::try_from(session.user)?))
}

#[tracing::instrument(skip_all)]
pub async fn logout(pool: &PgPool, token: &str) -> Result<(), AccountsError> {
    if security::is_token_format(token) {
        sessions::delete(pool, &security::hash_token(token)).await?;
    }
    Ok(())
}

#[tracing::instrument(skip_all, fields(user_id = %user.id))]
pub async fn logout_everywhere(pool: &PgPool, user: &CurrentUser) -> Result<u64, AccountsError> {
    let ended = sessions::delete_for_user(pool, user.id).await?;
    tracing::info!(sessions = ended, "signed out everywhere");
    Ok(ended)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Purged {
    pub sessions: u64,
    pub invites: u64,
}

impl Purged {
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.sessions == 0 && self.invites == 0
    }
}

pub async fn purge_expired(pool: &PgPool) -> Result<Purged, AccountsError> {
    let sessions = sessions::delete_expired(pool, SESSION_IDLE_DAYS).await?;
    let invites = invites::delete_expired(pool).await?;
    Ok(Purged { sessions, invites })
}

async fn open_session(pool: &PgPool, user_id: Uuid) -> Result<Token, AccountsError> {
    let token = Token::generate()?;
    sessions::insert(pool, &token.hash(), user_id, SESSION_VALID_DAYS).await?;
    Ok(token)
}

fn invite_hash(invite: &SecretString) -> Result<security::TokenHash, AccountsError> {
    let raw = invite.expose_secret().trim();
    if security::is_token_format(raw) {
        Ok(security::hash_token(raw))
    } else {
        Err(AccountsError::InvalidInvite)
    }
}

async fn hash_password(
    throttle: &AuthThrottle,
    password: Password,
) -> Result<String, AccountsError> {
    let permit = throttle.hashing().await?;
    let hash = tokio::task::spawn_blocking(move || {
        let hash = security::hash_password(password.expose());
        drop(permit);
        hash
    })
    .await??;
    Ok(hash)
}

async fn verify_password(
    throttle: &AuthThrottle,
    password: SecretString,
    hash: Option<String>,
) -> Result<bool, AccountsError> {
    let permit = throttle.hashing().await?;
    let matches = tokio::task::spawn_blocking(move || {
        let matches = match &hash {
            Some(hash) => security::verify_password(password.expose_secret(), hash),
            None => security::verify_password(password.expose_secret(), security::dummy_hash()),
        };
        drop(permit);
        matches
    })
    .await?;
    Ok(matches)
}
