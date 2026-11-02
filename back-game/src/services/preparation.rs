use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert,
    leagues::{self, League, LeaguesError, lock_setup},
};
use crate::{
    domain::{
        calendar,
        roster::{MAX_SQUAD, Roster, RosterPlayer},
        setup::{DIVISION_CLUBS, LEAGUE_ROUNDS},
    },
    repositories::{
        leagues as league_rows,
        world::{self, PlayerRow},
    },
};

const FIRST_DIVISION: i16 = 1;
const SECOND_DIVISION: i16 = 2;

#[tracing::instrument(skip(pool, owner, now), fields(owner_id = %owner.id))]
pub async fn start(
    pool: &PgPool,
    owner: &CurrentUser,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<League, LeaguesError> {
    leagues::find(pool, owner, league_id).await?;
    let opening = calendar::opening_weekday(LEAGUE_ROUNDS).ok_or(LeaguesError::Schedule)?;
    let season_starts_at = calendar::season_start(now, opening).ok_or(LeaguesError::Schedule)?;

    let mut transaction = pool.begin().await?;
    lock_setup(&mut transaction, owner, league_id).await?;
    let clubs = world::lock_clubs(&mut transaction, league_id).await?;
    let full = |division: i16| {
        clubs
            .iter()
            .filter(|club| club.division == division)
            .count()
            == DIVISION_CLUBS
    };
    if !(full(FIRST_DIVISION) && full(SECOND_DIVISION)) {
        return Err(LeaguesError::DivisionsIncomplete);
    }

    let without_coach: Vec<Uuid> = clubs
        .iter()
        .filter(|club| club.coach_id.is_none())
        .map(|club| club.id)
        .collect();
    let rows = world::club_players(&mut *transaction, league_id, &without_coach).await?;
    let released = cut_to_squad_limit(&rows)?;
    world::release_players(&mut transaction, league_id, &released).await?;
    if !league_rows::start_preparation(&mut transaction, league_id, now, season_starts_at).await? {
        return Err(LeaguesError::NotInSetup);
    }
    transaction.commit().await?;
    tracing::info!(
        %league_id,
        released = released.len(),
        %season_starts_at,
        "preparation started"
    );
    leagues::find(pool, owner, league_id).await
}

fn cut_to_squad_limit(rows: &[PlayerRow]) -> Result<Vec<Uuid>, LeaguesError> {
    let mut squads: BTreeMap<Uuid, Vec<RosterPlayer>> = BTreeMap::new();
    for row in rows {
        squads
            .entry(row.club_id)
            .or_default()
            .push(convert::roster_player(row)?);
    }
    Ok(squads
        .into_values()
        .flat_map(|players| Roster::new(players).trim_to(MAX_SQUAD, None))
        .map(|player| player.squad.id.as_uuid())
        .collect())
}
