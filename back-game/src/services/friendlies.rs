use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::{self, DataError},
    leagues::{self, LeaguesError},
    squads,
};
use crate::{
    domain::{
        engine::{MatchEvent, MatchReport, Side, TeamStats},
        formation::Formation,
        league::LeagueStatus,
        matchday::{self, LineupPlan, PlanError},
        player::PlayerId,
        roster::{Roster, RosterPlayer},
        schedule,
        tactic::Tactic,
    },
    repositories::{
        self,
        friendlies::{self, DAY_CONSTRAINT, FriendlyRow, NewFriendly},
        leagues as league_rows, lineups, seasons,
        world::{self, ClubLock},
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendlySide {
    pub club_id: Uuid,
    pub name: String,
    pub formation: Formation,
    pub tactic: Tactic,
    pub goals: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Friendly {
    pub id: Uuid,
    pub played_at: DateTime<Utc>,
    pub home: FriendlySide,
    pub away: FriendlySide,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalPlayer {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendlyGoal {
    pub minute: u8,
    pub side: Side,
    pub scorer: GoalPlayer,
    pub assist: Option<GoalPlayer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayedFriendly {
    pub friendly: Friendly,
    pub home_stats: TeamStats,
    pub away_stats: TeamStats,
    pub goals: Vec<FriendlyGoal>,
}

struct Contender {
    club: ClubLock,
    roster: Roster,
    plan: Option<LineupPlan>,
}

#[tracing::instrument(skip(pool, coach, now), fields(coach_id = %coach.id))]
pub async fn play(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    opponent_id: Uuid,
    now: DateTime<Utc>,
) -> Result<PlayedFriendly, LeaguesError> {
    leagues::find(pool, coach, league_id).await?;
    let mut transaction = pool.begin().await?;
    let league = league_rows::lock_shared(&mut transaction, league_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if LeagueStatus::parse(&league.status)? != LeagueStatus::Preparation {
        return Err(LeaguesError::FriendliesClosed);
    }
    let home_id = world::lock_coached_club(&mut transaction, league_id, coach.id)
        .await?
        .ok_or(LeaguesError::NotCoach)?;
    let home_club = world::find_club(&mut *transaction, league_id, home_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let away_club = world::find_club(&mut *transaction, league_id, opponent_id)
        .await?
        .filter(|club| club.id != home_id)
        .ok_or(LeaguesError::InvalidOpponent)?;
    let season = seasons::current(&mut *transaction, league_id)
        .await?
        .ok_or(LeaguesError::Schedule)?;
    let today = schedule::local_date(now);
    if friendlies::played_on(&mut *transaction, season.id, home_id, today).await? {
        return Err(LeaguesError::FriendlyPlayed);
    }

    let [mut home, away] = load_sides(&mut transaction, league_id, [home_club, away_club]).await?;
    if home.plan.is_none() {
        home.plan =
            Some(LineupPlan::suggested(&home.roster).ok_or(LeaguesError::LineupUnavailable)?);
    }
    let mut rng = squads::rng()?;
    let played = matchday::play_friendly(
        (&home.roster, home.plan.as_ref()),
        (&away.roster, away.plan.as_ref()),
        &mut rng,
    )
    .map_err(|_| LeaguesError::LineupUnavailable)?;
    let new = NewFriendly {
        season_id: season.id,
        home_club_id: home.club.id,
        away_club_id: away.club.id,
        played_on: today,
        played_at: now,
        home_formation: played.home.formation().code(),
        home_tactic: played.home.tactic().code(),
        away_formation: played.away.formation().code(),
        away_tactic: played.away.tactic().code(),
        home_goals: i16::from(played.report.home.goals),
        away_goals: i16::from(played.report.away.goals),
    };
    let id = match friendlies::insert(&mut transaction, league_id, &new).await {
        Ok(id) => id,
        Err(error) if repositories::violates(&error, DAY_CONSTRAINT) => {
            return Err(LeaguesError::FriendlyPlayed);
        }
        Err(error) => return Err(error.into()),
    };
    let names = club_names(&mut transaction, league_id).await?;
    transaction.commit().await?;
    tracing::info!(%league_id, home = %home.club.id, away = %away.club.id, "friendly played");

    let side = |club_id: Uuid, formation, tactic, goals| FriendlySide {
        club_id,
        name: names.get(&club_id).cloned().unwrap_or_default(),
        formation,
        tactic,
        goals,
    };
    Ok(PlayedFriendly {
        friendly: Friendly {
            id,
            played_at: now,
            home: side(
                home.club.id,
                played.home.formation(),
                played.home.tactic(),
                new.home_goals,
            ),
            away: side(
                away.club.id,
                played.away.formation(),
                played.away.tactic(),
                new.away_goals,
            ),
        },
        home_stats: played.report.home,
        away_stats: played.report.away,
        goals: goals(&played.report, &[&home.roster, &away.roster]),
    })
}

pub async fn list(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
) -> Result<Vec<Friendly>, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let Some(club_id) = world::coached_club(pool, league_id, user.id).await? else {
        return Ok(Vec::new());
    };
    let Some(season) = seasons::current(pool, league_id).await? else {
        return Ok(Vec::new());
    };
    Ok(friendlies::of_club(pool, league_id, season.id, club_id)
        .await?
        .into_iter()
        .map(Friendly::try_from)
        .collect::<Result<Vec<_>, _>>()?)
}

async fn load_sides(
    connection: &mut PgConnection,
    league_id: Uuid,
    clubs: [ClubLock; 2],
) -> Result<[Contender; 2], LeaguesError> {
    let ids: Vec<Uuid> = clubs.iter().map(|club| club.id).collect();
    let mut squads: BTreeMap<Uuid, Vec<RosterPlayer>> = BTreeMap::new();
    for row in world::club_players(&mut *connection, league_id, &ids).await? {
        squads
            .entry(row.club_id)
            .or_default()
            .push(convert::roster_player(&row)?);
    }
    let mut sides = Vec::with_capacity(clubs.len());
    for club in clubs {
        let plan = match club.coach_id {
            Some(_) => {
                let orders = lineups::orders(&mut *connection, league_id, &[club.id]).await?;
                lineups::find(&mut *connection, league_id, club.id)
                    .await?
                    .map(|row| convert::lineup_plan(&row, &orders))
                    .transpose()?
            }
            None => None,
        };
        sides.push(Contender {
            roster: Roster::new(squads.remove(&club.id).unwrap_or_default()),
            club,
            plan,
        });
    }
    sides.try_into().map_err(|_| LeaguesError::Schedule)
}

async fn club_names(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<BTreeMap<Uuid, String>, LeaguesError> {
    Ok(world::clubs(connection, league_id)
        .await?
        .into_iter()
        .map(|club| (club.id, club.name))
        .collect())
}

fn goals(report: &MatchReport, rosters: &[&Roster]) -> Vec<FriendlyGoal> {
    let names: BTreeMap<PlayerId, &str> = rosters
        .iter()
        .flat_map(|roster| roster.players())
        .map(|player| (player.squad.id, player.squad.player.name()))
        .collect();
    let player = |id: PlayerId| GoalPlayer {
        id: id.as_uuid(),
        name: names.get(&id).copied().unwrap_or_default().to_owned(),
    };
    report
        .events
        .iter()
        .filter_map(|event| match event {
            MatchEvent::Goal {
                minute,
                side,
                scorer,
                assist,
            } => Some(FriendlyGoal {
                minute: *minute,
                side: *side,
                scorer: player(*scorer),
                assist: assist.map(player),
            }),
            _ => None,
        })
        .collect()
}

impl TryFrom<FriendlyRow> for Friendly {
    type Error = DataError;

    fn try_from(row: FriendlyRow) -> Result<Self, Self::Error> {
        let formation = |code: &str| {
            Formation::from_code(code).ok_or(DataError::Plan(PlanError::UnknownFormation))
        };
        let tactic =
            |code: &str| Tactic::from_code(code).ok_or(DataError::Plan(PlanError::UnknownTactic));
        Ok(Self {
            id: row.id,
            played_at: row.played_at,
            home: FriendlySide {
                club_id: row.home_club_id,
                formation: formation(&row.home_formation)?,
                tactic: tactic(&row.home_tactic)?,
                name: row.home_name,
                goals: row.home_goals,
            },
            away: FriendlySide {
                club_id: row.away_club_id,
                formation: formation(&row.away_formation)?,
                tactic: tactic(&row.away_tactic)?,
                name: row.away_name,
                goals: row.away_goals,
            },
        })
    }
}
