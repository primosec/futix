use std::collections::BTreeMap;

use rand::{SeedableRng, rngs::ChaCha8Rng};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::{self, DataError},
};
use crate::{
    domain::{
        economy::{STRENGTH_PLAYERS, squad_strength},
        formation::Formation,
        league::{ClubMode, LeagueCode, LeagueError, LeagueName},
        player::{Player, PlayerError},
        progression::Progress,
        roster::MIN_SQUAD,
        setup::{self, Candidate, Pyramid, SetupError},
    },
    repositories::{
        self,
        catalog::{self, CatalogPlayerRow},
        leagues,
        world::{self, NewPlayer},
    },
    security::{self, SecurityError},
};

pub const MAX_MEMBERS: i64 = 40;
const CODE_ATTEMPTS: usize = 5;
const SETUP_FORMATION: Formation = Formation::F442;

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
    #[error("the source league is not supported")]
    UnsupportedLeague,
    #[error(transparent)]
    Setup(#[from] SetupError),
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
            source_league: row.source_league,
            is_owner: row.owner_id == viewer,
            members: row.members,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Club {
    pub id: Uuid,
    pub name: String,
    pub division: i16,
    pub coach: Option<String>,
    pub players: usize,
    pub strength: f64,
}

struct PlannedPlayer {
    catalog_id: Option<Uuid>,
    player: Player,
    progress: Progress,
}

struct PlannedClub {
    name: String,
    division: i16,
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
    let pyramid = setup::pyramid(source_league).ok_or(LeaguesError::UnsupportedLeague)?;
    let leagues_in_pyramid: Vec<String> =
        pyramid.leagues().into_iter().map(str::to_owned).collect();
    let rows = catalog::players_in_leagues(pool, &leagues_in_pyramid).await?;
    let mut rng = ChaCha8Rng::from_seed(security::random_bytes()?);
    let planned = plan_world(pyramid, rows, mode, &mut rng)?;

    for _ in 0..CODE_ATTEMPTS {
        let code = LeagueCode::from_random(security::random_bytes()?);
        let mut transaction = pool.begin().await?;
        let id = match leagues::insert(
            &mut transaction,
            code.as_str(),
            name.as_str(),
            mode.as_str(),
            pyramid.first,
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

fn plan_world(
    pyramid: Pyramid,
    rows: Vec<CatalogPlayerRow>,
    mode: ClubMode,
    rng: &mut ChaCha8Rng,
) -> Result<Vec<PlannedClub>, LeaguesError> {
    let mut teams: BTreeMap<(String, String), Vec<(Uuid, Player)>> = BTreeMap::new();
    for row in rows {
        let player = convert::player(
            &row.name,
            row.age,
            &row.primary_position,
            &row.alternative_positions,
            row.ratings,
        )?;
        teams
            .entry((row.league, row.team))
            .or_default()
            .push((row.id, player));
    }

    let level = |league: Option<&str>| -> Vec<Candidate> {
        league.map_or_else(Vec::new, |league| {
            teams
                .iter()
                .filter(|((name, _), _)| name == league)
                .map(|((_, team), squad)| Candidate {
                    name: team.clone(),
                    strength: squad_strength(squad.iter().map(|(_, player)| player.overall())),
                })
                .collect()
        })
    };
    let divisions = setup::split_divisions(
        level(Some(pyramid.first)),
        level(Some(pyramid.second)),
        level(pyramid.third),
    )?;

    let chosen: Vec<(String, i16)> = divisions
        .first
        .into_iter()
        .map(|club| (club.name, 1))
        .chain(divisions.second.into_iter().map(|club| (club.name, 2)))
        .collect();

    let mut by_name: BTreeMap<String, Vec<(Uuid, Player)>> = teams
        .into_iter()
        .map(|((_, team), squad)| (team, squad))
        .collect();

    match mode {
        ClubMode::Real => chosen
            .into_iter()
            .map(|(name, division)| {
                let squad = by_name.remove(&name).unwrap_or_default();
                let existing: Vec<Player> =
                    squad.iter().map(|(_, player)| player.clone()).collect();
                let mut players: Vec<PlannedPlayer> = squad
                    .into_iter()
                    .map(|(catalog_id, player)| PlannedPlayer {
                        progress: Progress::rolled_for(&player, rng),
                        catalog_id: Some(catalog_id),
                        player,
                    })
                    .collect();
                for (player, progress) in
                    setup::call_ups(&existing, MIN_SQUAD, SETUP_FORMATION, rng)?
                {
                    players.push(PlannedPlayer {
                        catalog_id: None,
                        player,
                        progress,
                    });
                }
                Ok(PlannedClub {
                    name,
                    division,
                    players,
                })
            })
            .collect(),
        ClubMode::Base => {
            let squads = setup::base_squads(chosen.len(), rng)?;
            Ok(chosen
                .into_iter()
                .zip(squads)
                .map(|((name, division), squad)| PlannedClub {
                    name,
                    division,
                    players: squad
                        .into_iter()
                        .map(|(player, progress)| PlannedPlayer {
                            catalog_id: None,
                            player,
                            progress,
                        })
                        .collect(),
                })
                .collect())
        }
    }
}

async fn insert_world(
    connection: &mut sqlx::PgConnection,
    league_id: Uuid,
    planned: &[PlannedClub],
) -> Result<(), LeaguesError> {
    let names: Vec<String> = planned.iter().map(|club| club.name.clone()).collect();
    let divisions: Vec<i16> = planned.iter().map(|club| club.division).collect();
    let ids: BTreeMap<String, Uuid> =
        world::insert_clubs(connection, league_id, &names, &divisions)
            .await?
            .into_iter()
            .map(|(id, name)| (name, id))
            .collect();

    let mut players = Vec::new();
    for club in planned {
        let Some(club_id) = ids.get(&club.name).copied() else {
            continue;
        };
        for planned_player in &club.players {
            let player = &planned_player.player;
            let (primary_position, alternative_positions) = convert::position_codes(player);
            players.push(NewPlayer {
                club_id,
                catalog_player_id: planned_player.catalog_id,
                name: player.name().to_owned(),
                age: i16::from(player.age()),
                primary_position,
                alternative_positions,
                ratings: convert::ratings(player.attributes()),
                ceiling: i16::from(planned_player.progress.ceiling().value()),
                academy_seasons: i16::from(planned_player.progress.academy_seasons()),
            });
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

pub async fn clubs(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
) -> Result<Vec<Club>, LeaguesError> {
    let league = find(pool, user, league_id).await?;
    let mut squads: BTreeMap<Uuid, Vec<Player>> = BTreeMap::new();
    for row in world::squads(pool, league.id).await? {
        let player = convert::player(
            &row.name,
            row.age,
            &row.primary_position,
            &row.alternative_positions,
            row.ratings,
        )?;
        squads.entry(row.club_id).or_default().push(player);
    }

    let mut clubs: Vec<Club> = world::clubs(pool, league.id)
        .await?
        .into_iter()
        .map(|row| {
            let squad = squads.remove(&row.id).unwrap_or_default();
            Club {
                id: row.id,
                name: row.name,
                division: row.division,
                coach: row.coach_name,
                players: squad.len(),
                strength: average_strength(&squad),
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

fn average_strength(squad: &[Player]) -> f64 {
    let total = squad_strength(squad.iter().map(Player::overall));
    let players = u32::try_from(STRENGTH_PLAYERS).unwrap_or(1);
    (f64::from(total) / f64::from(players) * 10.0).round() / 10.0
}
