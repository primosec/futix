use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use rand::rngs::ChaCha8Rng;
use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::DataError,
    squads::{self, CatalogPick, PlannedPlayer},
};
use crate::{
    domain::{
        league::{ClubMode, LeagueCode, LeagueError, LeagueName, LeagueStatus},
        market::BidError,
        matchday::PlanError,
        player::PlayerError,
        roster::ReleaseError,
        setup::{self, Candidate, DIVISION_CLUBS},
    },
    repositories::{
        self,
        catalog::{self, CatalogPlayerRow},
        leagues, users,
        world::{self, NewClub},
    },
    security::{self, SecurityError},
};

pub const MAX_MEMBERS: i64 = 40;
pub const MAX_OWNED_LEAGUES: i64 = 3;
const CODE_ATTEMPTS: usize = 5;

type CatalogSquad = Vec<CatalogPick>;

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
    #[error("the source league is not in the catalog")]
    UnsupportedLeague,
    #[error("only the league owner can do this")]
    NotOwner,
    #[error("the league is no longer being set up")]
    NotInSetup,
    #[error("the club already has a coach")]
    ClubTaken,
    #[error("the user already coaches a club in this league")]
    AlreadyHasClub,
    #[error("the club has a coach and cannot be replaced")]
    ClubHasCoach,
    #[error("this team is already in the league")]
    ClubAlreadyInLeague,
    #[error("another club in the league has this name")]
    ClubNameTaken,
    #[error("the division already has its clubs")]
    DivisionFull,
    #[error("the team is not in the catalog")]
    UnknownTeam,
    #[error("both divisions need all their clubs")]
    DivisionsIncomplete,
    #[error("only the coach of the club can do this")]
    NotCoach,
    #[error(transparent)]
    Release(#[from] ReleaseError),
    #[error("the lineup cannot change until the match is played")]
    LineupLocked,
    #[error("the league is still being set up")]
    StillInSetup,
    #[error("the player is not in the club")]
    PlayerNotInClub,
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error("the club has no lineup to show")]
    LineupUnavailable,
    #[error("the auction lot is closed")]
    LotClosed,
    #[error("the market is closed")]
    MarketClosed,
    #[error("the player is on sale")]
    PlayerOnSale,
    #[error("the user already owns the most leagues allowed")]
    TooManyLeagues,
    #[error("the asking price is above the limit for the player")]
    AskingTooHigh,
    #[error("the player has no club")]
    PlayerWithoutClub,
    #[error("the club already made an offer for this player")]
    OfferExists,
    #[error("the offer is no longer open")]
    OfferClosed,
    #[error("clubs of the second division only sign base players")]
    BaseOnly,
    #[error("friendlies are only played during the preparation")]
    FriendliesClosed,
    #[error("the club already played its friendly today")]
    FriendlyPlayed,
    #[error("the opponent must be another club of the league")]
    InvalidOpponent,
    #[error(transparent)]
    Bid(#[from] BidError),
    #[error("the season could not be scheduled")]
    Schedule,
    #[error("could not find a free league code")]
    CodeExhausted,
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Player(#[from] PlayerError),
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
    pub source_league: String,
    pub status: LeagueStatus,
    pub preparation_started_at: Option<DateTime<Utc>>,
    pub season_starts_on: Option<NaiveDate>,
    pub season_number: Option<i16>,
    pub is_owner: bool,
    pub members: i64,
    pub missing_first: i64,
    pub missing_second: i64,
}

impl League {
    fn from_row(row: leagues::LeagueRow, viewer: Uuid) -> Result<Self, LeaguesError> {
        let full = i64::try_from(DIVISION_CLUBS).unwrap_or(i64::MAX);
        Ok(Self {
            id: row.id,
            code: LeagueCode::parse(&row.code)?,
            name: row.name,
            mode: ClubMode::parse(&row.mode)?,
            source_league: row.source_league,
            status: LeagueStatus::parse(&row.status)?,
            preparation_started_at: row.preparation_started_at,
            season_starts_on: row.season_starts_on,
            season_number: row.season_number,
            is_owner: row.owner_id == viewer,
            members: row.members,
            missing_first: (full - row.first_clubs).max(0),
            missing_second: (full - row.second_clubs).max(0),
        })
    }
}

struct PlannedClub {
    club: NewClub,
    players: Vec<PlannedPlayer>,
}

#[tracing::instrument(skip(pool, owner, name), fields(owner_id = %owner.id))]
pub async fn create(
    pool: &PgPool,
    owner: &CurrentUser,
    name: &LeagueName,
    mode: ClubMode,
    source_league: &str,
) -> Result<League, LeaguesError> {
    if at_league_limit(pool, owner).await? {
        return Err(LeaguesError::TooManyLeagues);
    }
    let pyramid = setup::pyramid(source_league);
    let levels: [Option<&str>; 3] = [
        Some(source_league),
        pyramid.map(|pyramid| pyramid.second),
        pyramid.and_then(|pyramid| pyramid.third),
    ];
    let names: Vec<String> = levels
        .iter()
        .flatten()
        .map(|name| (*name).to_owned())
        .collect();
    let rows = catalog::players_in_leagues(pool, &names).await?;
    if !rows.iter().any(|row| row.league == source_league) {
        return Err(LeaguesError::UnsupportedLeague);
    }
    let declared = catalog::declared_teams(pool, Some(&names)).await?;
    let mut rng = squads::rng()?;
    let planned = plan_world(levels, &rows, &declared, mode, &mut rng)?;

    for _ in 0..CODE_ATTEMPTS {
        let code = LeagueCode::from_random(security::random_bytes()?);
        let mut transaction = pool.begin().await?;
        users::lock(&mut transaction, owner.id).await?;
        if at_league_limit(&mut *transaction, owner).await? {
            return Err(LeaguesError::TooManyLeagues);
        }
        let id = match leagues::insert(
            &mut transaction,
            code.as_str(),
            name.as_str(),
            mode.as_str(),
            source_league,
            owner.id,
        )
        .await
        {
            Ok(id) => id,
            Err(error) if repositories::violates(&error, leagues::CODE_CONSTRAINT) => continue,
            Err(error) => return Err(error.into()),
        };
        leagues::add_member(&mut transaction, id, owner.id).await?;
        insert_world(&mut transaction, id, &planned).await?;
        transaction.commit().await?;
        tracing::info!(league_id = %id, clubs = planned.len(), "league created");
        return find(pool, owner, id).await;
    }
    Err(LeaguesError::CodeExhausted)
}

async fn at_league_limit(
    executor: impl PgExecutor<'_>,
    owner: &CurrentUser,
) -> Result<bool, LeaguesError> {
    if owner.is_admin() {
        return Ok(false);
    }
    Ok(leagues::owned_count(executor, owner.id).await? >= MAX_OWNED_LEAGUES)
}

fn plan_world(
    levels: [Option<&str>; 3],
    rows: &[CatalogPlayerRow],
    declared: &[(String, String)],
    mode: ClubMode,
    rng: &mut ChaCha8Rng,
) -> Result<Vec<PlannedClub>, LeaguesError> {
    let mut teams: BTreeMap<(String, String), CatalogSquad> = BTreeMap::new();
    for row in rows {
        teams
            .entry((row.league.clone(), row.team.clone()))
            .or_default()
            .push(squads::catalog_player(row)?);
    }
    for team in declared {
        teams.entry(team.clone()).or_default();
    }

    let level = |league: Option<&str>| -> Vec<Candidate> {
        league.map_or_else(Vec::new, |league| {
            teams
                .iter()
                .filter(|((name, _), _)| name == league)
                .map(|((_, team), squad)| Candidate {
                    name: team.clone(),
                    strength: squads::strength(squad.iter().map(|pick| &pick.player)),
                })
                .collect()
        })
    };
    let [first, second, third] = levels;
    let divisions = setup::split_divisions(level(first), level(second), level(third));

    let mut by_team: BTreeMap<String, ((String, String), CatalogSquad)> = teams
        .into_iter()
        .map(|((league, team), squad)| (team.clone(), ((league, team), squad)))
        .collect();
    let chosen: Vec<(String, i16)> = divisions
        .first
        .into_iter()
        .map(|club| (club.name, 1))
        .chain(divisions.second.into_iter().map(|club| (club.name, 2)))
        .collect();
    let mut base_squads = match mode {
        ClubMode::Real => Vec::new(),
        ClubMode::Base => setup::base_squads(chosen.len(), rng)?,
    }
    .into_iter();

    let mut planned = Vec::with_capacity(chosen.len());
    for (name, division) in chosen {
        let Some(((source_league, source_team), squad)) = by_team.remove(&name) else {
            continue;
        };
        let players = match mode {
            ClubMode::Real => squads::for_team(squad, rng)?,
            ClubMode::Base => squads::base(base_squads.next().unwrap_or_default()),
        };
        planned.push(PlannedClub {
            club: NewClub {
                name,
                division,
                source_league,
                source_team,
            },
            players,
        });
    }
    Ok(planned)
}

async fn insert_world(
    connection: &mut sqlx::PgConnection,
    league_id: Uuid,
    planned: &[PlannedClub],
) -> Result<(), LeaguesError> {
    let clubs: Vec<NewClub> = planned.iter().map(|entry| entry.club.clone()).collect();
    let ids: BTreeMap<String, Uuid> = world::insert_clubs(connection, league_id, &clubs)
        .await?
        .into_iter()
        .map(|(id, name)| (name, id))
        .collect();
    let mut players = Vec::new();
    for entry in planned {
        if let Some(club_id) = ids.get(&entry.club.name).copied() {
            players.extend(squads::new_players(club_id, &entry.players));
        }
    }
    world::insert_players(connection, league_id, &players).await?;
    Ok(())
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

#[tracing::instrument(skip(pool, owner), fields(owner_id = %owner.id))]
pub async fn close(
    pool: &PgPool,
    owner: &CurrentUser,
    league_id: Uuid,
) -> Result<(), LeaguesError> {
    find(pool, owner, league_id).await?;
    let mut transaction = pool.begin().await?;
    let lock = leagues::lock(&mut transaction, league_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if lock.owner_id != owner.id {
        return Err(LeaguesError::NotOwner);
    }
    if !leagues::delete(&mut transaction, league_id).await? {
        return Err(LeaguesError::NotFound);
    }
    transaction.commit().await?;
    tracing::info!(%league_id, "league closed and deleted");
    Ok(())
}

pub(super) async fn lock_setup(
    connection: &mut PgConnection,
    owner: &CurrentUser,
    league_id: Uuid,
) -> Result<(), LeaguesError> {
    let lock = leagues::lock(connection, league_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if lock.owner_id != owner.id {
        return Err(LeaguesError::NotOwner);
    }
    if LeagueStatus::parse(&lock.status)? != LeagueStatus::Setup {
        return Err(LeaguesError::NotInSetup);
    }
    Ok(())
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
