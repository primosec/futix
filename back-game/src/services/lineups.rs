use chrono::{DateTime, Duration, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert,
    leagues::{self, LeaguesError},
};
use crate::{
    domain::{
        calendar::{LINEUP_LOCK_HOUR, MATCH_HOUR},
        league::LeagueStatus,
        matchday::LineupPlan,
        player::PlayerId,
        roster::Roster,
    },
    repositories::{
        lineups::{self, LineupRow},
        seasons, world,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineup {
    pub plan: LineupPlan,
    pub saved: bool,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineupInput {
    pub formation: String,
    pub tactic: String,
    pub starters: Vec<Uuid>,
    pub bench: Vec<Uuid>,
    pub fatigue_threshold: Option<u8>,
}

pub async fn get(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Lineup, LeaguesError> {
    let league = leagues::find(pool, user, league_id).await?;
    let club = world::find_club(pool, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if club.coach_id != Some(user.id) && league.status != LeagueStatus::Preparation {
        return Err(LeaguesError::NotCoach);
    }
    let mut connection = pool.acquire().await?;
    let locked = is_locked(&mut connection, league_id, club_id, now).await?;
    drop(connection);
    if let Some(row) = lineups::find(pool, league_id, club_id).await? {
        return Ok(Lineup {
            plan: convert::lineup_plan(&row)?,
            saved: true,
            locked,
        });
    }
    let squad = world::club_players(pool, league_id, &[club_id])
        .await?
        .iter()
        .map(convert::roster_player)
        .collect::<Result<Vec<_>, _>>()?;
    let plan = LineupPlan::suggested(&Roster::new(squad)).ok_or(LeaguesError::LineupUnavailable)?;
    Ok(Lineup {
        plan,
        saved: false,
        locked,
    })
}

#[tracing::instrument(skip(pool, coach, input, now), fields(coach_id = %coach.id))]
pub async fn save(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
    input: LineupInput,
    now: DateTime<Utc>,
) -> Result<Lineup, LeaguesError> {
    let league = leagues::find(pool, coach, league_id).await?;
    let plan = LineupPlan::parse(
        &input.formation,
        &input.tactic,
        input.starters.iter().copied().map(PlayerId::new).collect(),
        input.bench.iter().copied().map(PlayerId::new).collect(),
        input.fatigue_threshold,
    )?;

    let mut transaction = pool.begin().await?;
    let club = world::lock_club(&mut transaction, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if club.coach_id != Some(coach.id) {
        return Err(LeaguesError::NotCoach);
    }
    if league.status == LeagueStatus::Setup {
        return Err(LeaguesError::StillInSetup);
    }
    if is_locked(&mut transaction, league_id, club_id, now).await? {
        return Err(LeaguesError::LineupLocked);
    }
    let squad: Vec<Uuid> = world::club_players(&mut *transaction, league_id, &[club_id])
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect();
    if input
        .starters
        .iter()
        .chain(&input.bench)
        .any(|player| !squad.contains(player))
    {
        return Err(LeaguesError::PlayerNotInClub);
    }
    lineups::upsert(
        &mut transaction,
        league_id,
        &LineupRow {
            club_id,
            formation: plan.formation.code().to_owned(),
            tactic: plan.tactic.code().to_owned(),
            starters: input.starters,
            bench: input.bench,
            fatigue_threshold: i16::from(plan.fatigue_threshold),
        },
    )
    .await?;
    transaction.commit().await?;
    tracing::info!(%league_id, %club_id, "lineup saved");
    Ok(Lineup {
        plan,
        saved: true,
        locked: false,
    })
}

async fn is_locked(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, LeaguesError> {
    let Some(season) = seasons::current(&mut *connection, league_id).await? else {
        return Ok(false);
    };
    let window = Duration::hours(i64::from(MATCH_HOUR - LINEUP_LOCK_HOUR));
    Ok(lineups::locked(&mut *connection, season.id, club_id, now + window).await?)
}
