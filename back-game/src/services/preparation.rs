use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use rand::rngs::ChaCha8Rng;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::{self, DataError},
    leagues::{self, League, LeaguesError, lock_setup},
    squads,
    turnover::renew_squads,
};
use crate::{
    domain::{
        economy,
        league::LeagueStatus,
        player::Player,
        roster::{MAX_SQUAD, Roster, RosterPlayer},
        schedule,
        setup::{DIVISION_CLUBS, LEAGUE_ROUNDS},
        turnover,
    },
    repositories::{
        leagues as league_rows,
        ledger::{self, FIXED_BUDGET, NewEntry},
        seasons::{self, NewCupSlot, NewFixture, SeasonClub},
        world::{self, ClubLock, PlayerRow},
    },
};

const FIRST_DIVISION: i16 = 1;
const SECOND_DIVISION: i16 = 2;
const FIRST_SEASON: i16 = 1;

#[derive(Debug, Default)]
struct SeasonPlan {
    clubs: Vec<SeasonClub>,
    fixtures: Vec<NewFixture>,
    cup: Vec<NewCupSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preview {
    pub season_starts_on: NaiveDate,
    pub preparation_days: i64,
}

pub async fn preview(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Preview, LeaguesError> {
    let league = leagues::find(pool, user, league_id).await?;
    if league.status != LeagueStatus::Setup {
        return Err(LeaguesError::NotInSetup);
    }
    let season_starts_on = schedule::season_start(now).ok_or(LeaguesError::Schedule)?;
    Ok(Preview {
        season_starts_on,
        preparation_days: (season_starts_on - schedule::local_date(now)).num_days(),
    })
}

#[tracing::instrument(skip(pool, owner, now), fields(owner_id = %owner.id))]
pub async fn start(
    pool: &PgPool,
    owner: &CurrentUser,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<League, LeaguesError> {
    leagues::find(pool, owner, league_id).await?;
    let starts_on = schedule::season_start(now).ok_or(LeaguesError::Schedule)?;
    let mut rng = squads::rng()?;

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
    let renewed = renew_squads(
        &mut transaction,
        league_id,
        &clubs,
        turnover::open_squad,
        now,
        &mut rng,
    )
    .await?;
    if !league_rows::start_preparation(&mut transaction, league_id, now).await? {
        return Err(LeaguesError::NotInSetup);
    }

    let season = schedule_season(
        &mut transaction,
        league_id,
        FIRST_SEASON,
        starts_on,
        &clubs,
        &mut rng,
    )
    .await?;
    let entries: Vec<NewEntry> = season
        .budgets
        .iter()
        .map(|(club_id, amount)| budget_entry(*club_id, *amount))
        .collect();
    ledger::post(&mut transaction, league_id, season.id, &entries).await?;
    transaction.commit().await?;
    tracing::info!(
        %league_id,
        released = released.len() + renewed.released,
        prospects = renewed.joined,
        %starts_on,
        fixtures = season.fixtures,
        "preparation started"
    );
    leagues::find(pool, owner, league_id).await
}

pub(super) struct ScheduledSeason {
    pub(super) id: Uuid,
    pub(super) budgets: Vec<(Uuid, i64)>,
    pub(super) fixtures: usize,
}

pub(super) async fn schedule_season(
    connection: &mut PgConnection,
    league_id: Uuid,
    number: i16,
    starts_on: NaiveDate,
    clubs: &[ClubLock],
    rng: &mut ChaCha8Rng,
) -> Result<ScheduledSeason, LeaguesError> {
    let plan = plan_season(clubs, starts_on, rng)?;
    let season_id = seasons::insert(&mut *connection, league_id, number, starts_on).await?;
    seasons::insert_clubs(&mut *connection, league_id, season_id, &plan.clubs).await?;
    seasons::insert_fixtures(&mut *connection, league_id, season_id, &plan.fixtures).await?;
    seasons::insert_cup_slots(&mut *connection, league_id, season_id, &plan.cup).await?;
    let club_ids: Vec<Uuid> = clubs.iter().map(|club| club.id).collect();
    let everyone = world::club_players(&mut *connection, league_id, &club_ids).await?;
    let budgets = fixed_budgets(clubs, &everyone)?;
    seasons::record_budgets(&mut *connection, season_id, &budgets).await?;
    Ok(ScheduledSeason {
        id: season_id,
        budgets,
        fixtures: plan.fixtures.len(),
    })
}

pub(super) const fn budget_entry(club_id: Uuid, amount: i64) -> NewEntry {
    NewEntry {
        club_id,
        kind: FIXED_BUDGET,
        amount,
        match_id: None,
        lot_id: None,
        offer_id: None,
    }
}

pub(super) fn cut_to_squad_limit(rows: &[PlayerRow]) -> Result<Vec<Uuid>, DataError> {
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

fn fixed_budgets(clubs: &[ClubLock], rows: &[PlayerRow]) -> Result<Vec<(Uuid, i64)>, LeaguesError> {
    let mut players: BTreeMap<Uuid, Vec<Player>> = BTreeMap::new();
    for row in rows {
        players
            .entry(row.club_id)
            .or_default()
            .push(convert::roster_player(row)?.squad.player);
    }
    let mut budgets = Vec::with_capacity(clubs.len());
    for division in [FIRST_DIVISION, SECOND_DIVISION] {
        let members: Vec<Uuid> = clubs
            .iter()
            .filter(|club| club.division == division)
            .map(|club| club.id)
            .collect();
        let strengths: Vec<u32> = members
            .iter()
            .map(|club| squads::strength(players.get(club).into_iter().flatten()))
            .collect();
        budgets.extend(
            members
                .into_iter()
                .zip(economy::fixed_budgets(&strengths))
                .map(|(club, budget)| (club, budget.reais())),
        );
    }
    Ok(budgets)
}

fn plan_season(
    clubs: &[ClubLock],
    starts_on: NaiveDate,
    rng: &mut ChaCha8Rng,
) -> Result<SeasonPlan, LeaguesError> {
    let mut plan = SeasonPlan::default();
    for division in [FIRST_DIVISION, SECOND_DIVISION] {
        let members: Vec<Uuid> = clubs
            .iter()
            .filter(|club| club.division == division)
            .map(|club| club.id)
            .collect();
        for (club_id, place) in members
            .iter()
            .zip(schedule::draw_places(members.len(), rng))
        {
            plan.clubs.push(SeasonClub {
                club_id: *club_id,
                division,
                draw_rank: number(place)?,
            });
        }
        let fixtures = schedule::league_fixtures(members.len(), starts_on, rng)
            .ok_or(LeaguesError::Schedule)?;
        for fixture in fixtures {
            let side = |index: usize| members.get(index).copied().ok_or(LeaguesError::Schedule);
            plan.fixtures.push(NewFixture {
                division,
                round: number(fixture.round)?,
                slot: number(fixture.slot)?,
                kickoff_at: schedule::kickoff(fixture.date).ok_or(LeaguesError::Schedule)?,
                home_club_id: side(fixture.home)?,
                away_club_id: side(fixture.away)?,
            });
        }
    }
    for slot in schedule::cup_slots(LEAGUE_ROUNDS, starts_on).ok_or(LeaguesError::Schedule)? {
        plan.cup.push(NewCupSlot {
            round: number(slot.stage)?,
            slot: number(slot.slot)?,
            kickoff_at: schedule::kickoff(slot.date).ok_or(LeaguesError::Schedule)?,
        });
    }
    Ok(plan)
}

fn number(index: usize) -> Result<i16, LeaguesError> {
    index
        .checked_add(1)
        .and_then(|value| i16::try_from(value).ok())
        .ok_or(LeaguesError::Schedule)
}
