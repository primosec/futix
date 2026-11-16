use std::collections::BTreeMap;

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    leagues::{self, LeaguesError, lock_setup},
    squads::{self, PlannedPlayer},
};
use crate::{
    domain::{
        league::{ClubMode, LeagueStatus},
        player::Player,
        setup::{self, DIVISION_CLUBS},
    },
    repositories::{
        self, catalog, leagues as league_rows, lineups, seasons,
        world::{self, NewClub},
    },
};

pub const MAX_SOURCE_LENGTH: usize = 80;
const FIRST_SEASON: i16 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Club {
    pub id: Uuid,
    pub name: String,
    pub division: i16,
    pub source_league: Option<String>,
    pub coach: Option<String>,
    pub is_mine: bool,
    pub players: usize,
    pub strength: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamRef {
    pub league: String,
    pub team: String,
}

impl TeamRef {
    #[must_use]
    pub fn parse(league: &str, team: &str) -> Option<Self> {
        let valid = |text: &str| !text.is_empty() && text.chars().count() <= MAX_SOURCE_LENGTH;
        (valid(league) && valid(team)).then(|| Self {
            league: league.to_owned(),
            team: team.to_owned(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Division {
    First,
    Second,
}

impl Division {
    #[must_use]
    pub const fn parse(raw: i64) -> Option<Self> {
        match raw {
            1 => Some(Self::First),
            2 => Some(Self::Second),
            _ => None,
        }
    }

    #[must_use]
    pub const fn number(self) -> i16 {
        match self {
            Self::First => 1,
            Self::Second => 2,
        }
    }
}

pub async fn list(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
) -> Result<Vec<Club>, LeaguesError> {
    let league = leagues::find(pool, user, league_id).await?;
    let mut squads_by_club: BTreeMap<Uuid, Vec<Player>> = BTreeMap::new();
    for row in world::squads(pool, league.id).await? {
        let player = super::convert::player(
            &row.name,
            row.age,
            &row.primary_position,
            &row.alternative_positions,
            row.ratings,
        )?;
        squads_by_club.entry(row.club_id).or_default().push(player);
    }

    let mut clubs: Vec<Club> = world::clubs(pool, league.id)
        .await?
        .into_iter()
        .map(|row| {
            let squad = squads_by_club.remove(&row.id).unwrap_or_default();
            Club {
                id: row.id,
                name: row.name,
                division: row.division,
                source_league: row.source_league,
                coach: row.coach_name,
                is_mine: row.coach_id == Some(user.id),
                players: squad.len(),
                strength: squads::average_strength(&squad),
            }
        })
        .collect();
    clubs.sort_by(|a, b| {
        a.division
            .cmp(&b.division)
            .then_with(|| b.strength.total_cmp(&a.strength))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(clubs)
}

#[tracing::instrument(skip(pool, user), fields(user_id = %user.id))]
pub async fn claim(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Club, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let mut transaction = pool.begin().await?;
    let league = league_rows::lock_shared(&mut transaction, league_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let locked = world::lock_club(&mut transaction, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if locked.coach_id.is_some() {
        return Err(LeaguesError::ClubTaken);
    }
    if let Some(current) = world::lock_coached_club(&mut transaction, league_id, user.id).await? {
        if !switch_window_open(&mut transaction, league_id, &league.status).await? {
            return Err(LeaguesError::AlreadyHasClub);
        }
        world::leave(&mut transaction, league_id, current).await?;
        lineups::clear(&mut transaction, league_id, current).await?;
        tracing::info!(%league_id, from = %current, to = %club_id, "coach switched clubs");
    }
    match world::claim(&mut transaction, league_id, club_id, user.id).await {
        Ok(true) => {}
        Ok(false) => return Err(LeaguesError::ClubTaken),
        Err(error) if repositories::violates(&error, world::COACH_CONSTRAINT) => {
            return Err(LeaguesError::AlreadyHasClub);
        }
        Err(error) => return Err(error.into()),
    }
    transaction.commit().await?;
    tracing::info!(%league_id, %club_id, "coach took a club");
    club(pool, user, league_id, club_id).await
}

async fn switch_window_open(
    connection: &mut PgConnection,
    league_id: Uuid,
    status: &str,
) -> Result<bool, LeaguesError> {
    if LeagueStatus::parse(status)? != LeagueStatus::Preparation {
        return Ok(false);
    }
    Ok(seasons::current(connection, league_id)
        .await?
        .is_some_and(|season| season.number > FIRST_SEASON))
}

#[tracing::instrument(skip(pool, owner), fields(owner_id = %owner.id))]
pub async fn replace(
    pool: &PgPool,
    owner: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
    source: &TeamRef,
) -> Result<Club, LeaguesError> {
    let league = leagues::find(pool, owner, league_id).await?;
    let planned = plan_squad(pool, league.mode, source).await?;

    let mut transaction = pool.begin().await?;
    lock_setup(&mut transaction, owner, league_id).await?;
    let locked = world::lock_club(&mut transaction, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if locked.coach_id.is_some() {
        return Err(LeaguesError::ClubHasCoach);
    }
    ensure_new_source(&mut transaction, league_id, source).await?;
    let new_club = new_club(source, locked.division);
    world::change_source(&mut transaction, club_id, &new_club)
        .await
        .map_err(club_conflict)?;
    if league.mode == ClubMode::Real {
        world::delete_squad(&mut transaction, league_id, club_id).await?;
        world::insert_players(
            &mut transaction,
            league_id,
            &squads::new_players(club_id, &planned),
        )
        .await?;
    }
    transaction.commit().await?;
    tracing::info!(%league_id, %club_id, "club replaced");
    club(pool, owner, league_id, club_id).await
}

#[tracing::instrument(skip(pool, owner), fields(owner_id = %owner.id))]
pub async fn add(
    pool: &PgPool,
    owner: &CurrentUser,
    league_id: Uuid,
    division: Division,
    source: &TeamRef,
) -> Result<Club, LeaguesError> {
    let league = leagues::find(pool, owner, league_id).await?;
    let planned = plan_squad(pool, league.mode, source).await?;

    let mut transaction = pool.begin().await?;
    lock_setup(&mut transaction, owner, league_id).await?;
    ensure_new_source(&mut transaction, league_id, source).await?;
    let in_division = world::count_division(&mut transaction, league_id, division.number()).await?;
    if in_division >= i64::try_from(DIVISION_CLUBS).unwrap_or(i64::MAX) {
        return Err(LeaguesError::DivisionFull);
    }
    let created = world::insert_clubs(
        &mut transaction,
        league_id,
        &[new_club(source, division.number())],
    )
    .await
    .map_err(club_conflict)?;
    let Some((club_id, _)) = created.into_iter().next() else {
        return Err(LeaguesError::NotFound);
    };
    world::insert_players(
        &mut transaction,
        league_id,
        &squads::new_players(club_id, &planned),
    )
    .await?;
    transaction.commit().await?;
    tracing::info!(%league_id, %club_id, "club added");
    club(pool, owner, league_id, club_id).await
}

async fn plan_squad(
    pool: &PgPool,
    mode: ClubMode,
    source: &TeamRef,
) -> Result<Vec<PlannedPlayer>, LeaguesError> {
    let rows = catalog::team_squad(pool, &source.league, &source.team).await?;
    if rows.is_empty() && !catalog::is_declared_team(pool, &source.league, &source.team).await? {
        return Err(LeaguesError::UnknownTeam);
    }
    let mut rng = squads::rng()?;
    match mode {
        ClubMode::Real => {
            let squad = rows
                .iter()
                .map(squads::catalog_player)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(squads::for_team(squad, &mut rng)?)
        }
        ClubMode::Base => Ok(squads::base(
            setup::base_squads(1, &mut rng)?
                .into_iter()
                .next()
                .unwrap_or_default(),
        )),
    }
}

async fn ensure_new_source(
    connection: &mut PgConnection,
    league_id: Uuid,
    source: &TeamRef,
) -> Result<(), LeaguesError> {
    if world::has_source(connection, league_id, &source.league, &source.team).await? {
        return Err(LeaguesError::ClubAlreadyInLeague);
    }
    Ok(())
}

fn new_club(source: &TeamRef, division: i16) -> NewClub {
    NewClub {
        name: source.team.clone(),
        division,
        source_league: source.league.clone(),
        source_team: source.team.clone(),
    }
}

fn club_conflict(error: sqlx::Error) -> LeaguesError {
    if repositories::violates(&error, world::SOURCE_CONSTRAINT) {
        LeaguesError::ClubAlreadyInLeague
    } else if repositories::violates(&error, world::NAME_CONSTRAINT) {
        LeaguesError::ClubNameTaken
    } else {
        LeaguesError::Database(error)
    }
}

pub async fn club(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Club, LeaguesError> {
    list(pool, user, league_id)
        .await?
        .into_iter()
        .find(|club| club.id == club_id)
        .ok_or(LeaguesError::NotFound)
}
