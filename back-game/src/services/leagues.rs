use sqlx::PgPool;
use uuid::Uuid;

use super::accounts::CurrentUser;
use crate::{
    domain::league::{ClubMode, LeagueCode, LeagueError, LeagueName},
    repositories::{self, leagues},
    security::{self, SecurityError},
};

pub const MAX_MEMBERS: i64 = 40;
const CODE_ATTEMPTS: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum LeaguesError {
    #[error(transparent)]
    Invalid(#[from] LeagueError),
    #[error("league not found")]
    NotFound,
    #[error("the user is already in this league")]
    AlreadyMember,
    #[error("the league is full")]
    Full,
    #[error("could not find a free league code")]
    CodeExhausted,
    #[error(transparent)]
    Security(#[from] SecurityError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct League {
    pub id: Uuid,
    pub code: LeagueCode,
    pub name: String,
    pub mode: ClubMode,
    pub is_owner: bool,
    pub members: i64,
}

impl League {
    fn from_row(row: leagues::LeagueRow, viewer: Uuid) -> Result<Self, LeaguesError> {
        Ok(Self {
            id: row.id,
            code: LeagueCode::parse(&row.code)?,
            name: row.name,
            mode: ClubMode::parse(&row.mode)?,
            is_owner: row.owner_id == viewer,
            members: row.members,
        })
    }
}

#[tracing::instrument(skip(pool, owner, name), fields(owner_id = %owner.id))]
pub async fn create(
    pool: &PgPool,
    owner: &CurrentUser,
    name: &LeagueName,
    mode: ClubMode,
) -> Result<League, LeaguesError> {
    for _ in 0..CODE_ATTEMPTS {
        let code = LeagueCode::from_random(security::random_bytes()?);
        let mut transaction = pool.begin().await?;
        let id = match leagues::insert(
            &mut transaction,
            code.as_str(),
            name.as_str(),
            mode.as_str(),
            owner.id,
        )
        .await
        {
            Ok(id) => id,
            Err(error) if repositories::violates(&error, leagues::CODE_CONSTRAINT) => continue,
            Err(error) => return Err(error.into()),
        };
        leagues::add_member(&mut transaction, id, owner.id).await?;
        transaction.commit().await?;
        tracing::info!(league_id = %id, "league created");
        return find(pool, owner, id).await;
    }
    Err(LeaguesError::CodeExhausted)
}

#[tracing::instrument(skip(pool, user, code), fields(user_id = %user.id))]
pub async fn join(
    pool: &PgPool,
    user: &CurrentUser,
    code: &LeagueCode,
) -> Result<League, LeaguesError> {
    let mut transaction = pool.begin().await?;
    let id = leagues::lock_by_code(&mut transaction, code.as_str())
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if leagues::count_members(&mut transaction, id).await? >= MAX_MEMBERS {
        return Err(LeaguesError::Full);
    }
    if !leagues::add_member(&mut transaction, id, user.id).await? {
        return Err(LeaguesError::AlreadyMember);
    }
    transaction.commit().await?;
    tracing::info!(league_id = %id, "user joined a league");
    find(pool, user, id).await
}

pub async fn find(pool: &PgPool, user: &CurrentUser, id: Uuid) -> Result<League, LeaguesError> {
    let row = leagues::find_for_member(pool, id, user.id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    League::from_row(row, user.id)
}

pub async fn list(pool: &PgPool, user: &CurrentUser) -> Result<Vec<League>, LeaguesError> {
    leagues::list_for_member(pool, user.id)
        .await?
        .into_iter()
        .map(|row| League::from_row(row, user.id))
        .collect()
}
