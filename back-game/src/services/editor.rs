use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::{self, DataError},
};
use crate::{
    domain::{
        attributes::Attributes,
        card::{Card, CardError},
        player::{Player, PlayerError, Positions},
        position::Position,
        rating::Rating,
    },
    repositories::editor::{self, EditorRow, Filter, SummaryRow},
};

pub const MAX_ORIGIN_LENGTH: usize = 60;
pub const DEFAULT_PAGE: i64 = 50;
pub const MAX_PAGE: i64 = 100;
pub const MAX_OFFSET: i64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginField {
    Nation,
    League,
    Team,
}

#[derive(Debug, thiserror::Error)]
pub enum EditorError {
    #[error("only administrators edit the catalog")]
    Forbidden,
    #[error("catalog player not found")]
    NotFound,
    #[error("the player name must not have control characters")]
    InvalidName,
    #[error(transparent)]
    Player(#[from] PlayerError),
    #[error("invalid {0:?}")]
    InvalidOrigin(OriginField),
    #[error("the ceiling must be between the overall and {max}", max = Rating::MAX)]
    InvalidCeiling,
    #[error(transparent)]
    Card(#[from] CardError),
    #[error("players imported from the EA base are not deleted")]
    Imported,
    #[error("the player has a copy in a league")]
    InUse,
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub age: u8,
    pub positions: Positions,
    pub attributes: Attributes,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub ceiling: Option<u8>,
    pub card: Option<Card>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchFilter<'a> {
    pub name: Option<&'a str>,
    pub league: Option<&'a str>,
    pub team: Option<&'a str>,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: Uuid,
    pub name: String,
    pub age: u8,
    pub primary_position: Position,
    pub overall: u8,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub created: bool,
    pub edited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    pub total: i64,
    pub players: Vec<Summary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorPlayer {
    pub id: Uuid,
    pub ea_id: Option<i32>,
    pub player: Player,
    pub ea_overall: Option<i16>,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub ceiling: Option<u8>,
    pub card: Option<Card>,
    pub edited_at: Option<DateTime<Utc>>,
    pub leagues: i64,
}

#[tracing::instrument(skip_all, fields(actor_id = %user.id))]
pub async fn search(
    pool: &PgPool,
    user: &CurrentUser,
    filter: SearchFilter<'_>,
) -> Result<Search, EditorError> {
    ensure_admin(user)?;
    let page = editor::search(
        pool,
        Filter {
            name: filter.name,
            league: filter.league,
            team: filter.team,
            limit: filter.limit,
            offset: filter.offset,
        },
    )
    .await?;
    Ok(Search {
        total: page.total,
        players: page
            .rows
            .into_iter()
            .map(summary)
            .collect::<Result<_, _>>()?,
    })
}

#[tracing::instrument(skip_all, fields(actor_id = %user.id, catalog_player_id = %id))]
pub async fn find(
    pool: &PgPool,
    user: &CurrentUser,
    id: Uuid,
) -> Result<EditorPlayer, EditorError> {
    ensure_admin(user)?;
    load(pool, id).await
}

#[tracing::instrument(skip_all, fields(actor_id = %user.id))]
pub async fn create(
    pool: &PgPool,
    user: &CurrentUser,
    draft: Draft,
    now: DateTime<Utc>,
) -> Result<EditorPlayer, EditorError> {
    ensure_admin(user)?;
    let row = validated(draft)?;
    let id = editor::insert(pool, &row, user.id, now).await?;
    tracing::info!(catalog_player_id = %id, admin_id = %user.id, "catalog player created");
    load(pool, id).await
}

#[tracing::instrument(skip_all, fields(actor_id = %user.id, catalog_player_id = %id))]
pub async fn update(
    pool: &PgPool,
    user: &CurrentUser,
    id: Uuid,
    draft: Draft,
    now: DateTime<Utc>,
) -> Result<EditorPlayer, EditorError> {
    ensure_admin(user)?;
    let row = validated(draft)?;
    if !editor::update(pool, id, &row, user.id, now).await? {
        return Err(EditorError::NotFound);
    }
    tracing::info!(catalog_player_id = %id, admin_id = %user.id, "catalog player updated");
    load(pool, id).await
}

#[tracing::instrument(skip_all, fields(actor_id = %user.id, catalog_player_id = %id))]
pub async fn delete(pool: &PgPool, user: &CurrentUser, id: Uuid) -> Result<(), EditorError> {
    ensure_admin(user)?;
    let mut transaction = pool.begin().await?;
    let usage = editor::lock_usage(&mut transaction, id)
        .await?
        .ok_or(EditorError::NotFound)?;
    if usage.imported {
        return Err(EditorError::Imported);
    }
    if usage.leagues > 0 {
        return Err(EditorError::InUse);
    }
    editor::delete(&mut transaction, id).await?;
    transaction.commit().await?;
    tracing::info!(catalog_player_id = %id, admin_id = %user.id, "catalog player deleted");
    Ok(())
}

fn ensure_admin(user: &CurrentUser) -> Result<(), EditorError> {
    if user.is_admin() {
        Ok(())
    } else {
        Err(EditorError::Forbidden)
    }
}

async fn load(pool: &PgPool, id: Uuid) -> Result<EditorPlayer, EditorError> {
    let row = editor::find(pool, id).await?.ok_or(EditorError::NotFound)?;
    editor_player(row)
}

fn validated(draft: Draft) -> Result<editor::Draft, EditorError> {
    if draft.name.chars().any(char::is_control) {
        return Err(EditorError::InvalidName);
    }
    let player = Player::new(&draft.name, draft.positions, draft.attributes, draft.age)?;
    let overall = player.overall().value();
    if let Some(ceiling) = draft.ceiling
        && !(overall..=Rating::MAX).contains(&ceiling)
    {
        return Err(EditorError::InvalidCeiling);
    }
    if let Some(card) = &draft.card {
        card.validate()?;
    }
    let (primary_position, alternative_positions) = convert::position_codes(&player);
    Ok(editor::Draft {
        name: player.name().to_owned(),
        age: i16::from(player.age()),
        primary_position,
        alternative_positions,
        ratings: convert::ratings(player.attributes()),
        overall: i16::from(overall),
        nation: origin(OriginField::Nation, &draft.nation)?,
        league: origin(OriginField::League, &draft.league)?,
        team: origin(OriginField::Team, &draft.team)?,
        ceiling: draft.ceiling.map(i16::from),
        card: convert::stored_card(draft.card.as_ref()),
    })
}

fn origin(field: OriginField, raw: &str) -> Result<String, EditorError> {
    let value = raw.trim();
    let length = value.chars().count();
    if (1..=MAX_ORIGIN_LENGTH).contains(&length) && !value.chars().any(char::is_control) {
        Ok(value.to_owned())
    } else {
        Err(EditorError::InvalidOrigin(field))
    }
}

fn editor_player(row: EditorRow) -> Result<EditorPlayer, EditorError> {
    let player = convert::player(
        &row.name,
        row.age,
        &row.primary_position,
        &row.alternative_positions,
        row.ratings,
    )?;
    Ok(EditorPlayer {
        id: row.id,
        ea_id: row.ea_id,
        player,
        ea_overall: row.ea_overall,
        nation: row.nation,
        league: row.league,
        team: row.team,
        ceiling: row.ceiling.map(narrow).transpose()?,
        card: convert::card(row.card)?,
        edited_at: row.edited_at,
        leagues: row.leagues,
    })
}

fn summary(row: SummaryRow) -> Result<Summary, DataError> {
    Ok(Summary {
        id: row.id,
        name: row.name,
        age: narrow(row.age)?,
        primary_position: convert::position(&row.primary_position)?,
        overall: narrow(row.overall)?,
        nation: row.nation,
        league: row.league,
        team: row.team,
        created: row.created,
        edited: row.edited,
    })
}

fn narrow(value: i16) -> Result<u8, DataError> {
    u8::try_from(value).map_err(|_| DataError::OutOfRange(i64::from(value)))
}
