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
        matchday::{self, LineupPlan},
        player::PlayerId,
        roster::Roster,
        tactic::Tactic,
    },
    repositories::{
        lineups::{self, LineupRow, NewOrder},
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
    pub orders: Vec<OrderInput>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderInput {
    pub minute: u8,
    pub score: String,
    pub off: Option<Uuid>,
    pub on: Option<Uuid>,
    pub tactic: Option<String>,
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
        let orders = lineups::orders(pool, league_id, &[club_id]).await?;
        return Ok(Lineup {
            plan: convert::lineup_plan(&row, &orders)?,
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
    let orders = input
        .orders
        .iter()
        .map(|order| {
            matchday::parse_order(
                order.minute,
                &order.score,
                order.off.map(PlayerId::new),
                order.on.map(PlayerId::new),
                order.tactic.as_deref(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let plan = LineupPlan::parse(
        &input.formation,
        &input.tactic,
        input.starters.iter().copied().map(PlayerId::new).collect(),
        input.bench.iter().copied().map(PlayerId::new).collect(),
        input.fatigue_threshold,
    )?
    .with_orders(orders)?;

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
    let stored: Vec<NewOrder> = plan
        .orders
        .iter()
        .map(|order| NewOrder {
            minute: i16::from(order.minute),
            score: order.when.code(),
            off_id: order.swap.map(|swap| swap.off.as_uuid()),
            on_id: order.swap.map(|swap| swap.on.as_uuid()),
            tactic: order.tactic.map(Tactic::code),
        })
        .collect();
    lineups::replace_orders(&mut transaction, league_id, club_id, &stored).await?;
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
