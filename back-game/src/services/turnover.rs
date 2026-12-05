use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Days, Utc};
use rand::{Rng, rngs::ChaCha8Rng};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    convert::{self, DataError},
    leagues::LeaguesError,
    matchdays::season_days,
    preparation::{budget_entry, schedule_season},
    squads::{self, PlannedPlayer},
};
use crate::{
    domain::{
        career::{self, FIRST_RETIREMENT_AGE},
        economy::{self, Money},
        league::LeagueStatus,
        player::{MAX_AGE, PlayerError, PlayerId},
        roster::{Roster, RosterPlayer},
        schedule,
        turnover::{self, Manager, SquadTurn},
    },
    repositories::{
        auction, catalog, leagues as league_rows,
        ledger::{self, CARRY_OVER, CUP_PRIZE, LEAGUE_PRIZE, NewEntry},
        seasons::{self, FinalRow},
        world::{self, ClubLock, NewPlayer, PlayerUpdate},
    },
};

pub(super) type SquadRenewal =
    fn(&mut Roster, Manager, &mut ChaCha8Rng) -> Result<SquadTurn, PlayerError>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Renewed {
    pub(super) retired: usize,
    pub(super) released: usize,
    pub(super) joined: usize,
}

#[derive(Debug, Default)]
struct SquadChanges {
    updates: Vec<PlayerUpdate>,
    retired: Vec<(Uuid, i16)>,
    released: Vec<Uuid>,
    joined: Vec<NewPlayer>,
}

impl SquadChanges {
    fn record(&mut self, club_id: Uuid, roster: &Roster, turn: SquadTurn) {
        let newcomers: BTreeSet<PlayerId> = turn.newcomers.into_iter().collect();
        for player in &turn.retired {
            let age = player.squad.player.age().saturating_add(1).min(MAX_AGE);
            self.retired
                .push((player.squad.id.as_uuid(), i16::from(age)));
        }
        for player in roster.players() {
            if newcomers.contains(&player.squad.id) {
                self.joined.extend(newcomer(Some(club_id), player));
            } else {
                self.updates.push(convert::player_update(player));
            }
        }
        for player in &turn.released {
            if newcomers.contains(&player.squad.id) {
                self.joined.extend(newcomer(None, player));
            } else {
                self.updates.push(convert::player_update(player));
                self.released.push(player.squad.id.as_uuid());
            }
        }
    }
}

pub async fn run_due(pool: &PgPool, now: DateTime<Utc>) -> Result<usize, LeaguesError> {
    let days = i16::try_from(season_days()).map_err(|_| LeaguesError::Schedule)?;
    let mut turned = 0;
    for league_id in seasons::finished_leagues(pool, days).await? {
        match turn(pool, league_id, now).await {
            Ok(true) => turned += 1,
            Ok(false) => {}
            Err(error) => {
                tracing::error!(%league_id, error = %crate::telemetry::causes(&error), "season turnover failed");
            }
        }
    }
    Ok(turned)
}

async fn turn(pool: &PgPool, league_id: Uuid, now: DateTime<Utc>) -> Result<bool, LeaguesError> {
    let mut rng = squads::rng()?;
    let mut transaction = pool.begin().await?;
    let Some(league) = league_rows::lock(&mut transaction, league_id).await? else {
        return Ok(false);
    };
    if LeagueStatus::parse(&league.status)? != LeagueStatus::Season {
        return Ok(false);
    }
    auction::lock_league(&mut transaction, league_id).await?;
    let Some(season) = seasons::lock_current(&mut transaction, league_id).await? else {
        return Ok(false);
    };
    let days = season_days();
    let last_day = days
        .checked_sub(1)
        .and_then(|day| u64::try_from(day).ok())
        .and_then(|day| season.starts_on.checked_add_days(Days::new(day)))
        .ok_or(LeaguesError::Schedule)?;
    let played = usize::try_from(season.days_played).map_err(|_| LeaguesError::Schedule)?;
    if played < days || schedule::local_date(now) <= last_day {
        return Ok(false);
    }
    if auction::market_busy(&mut *transaction, league_id).await? {
        tracing::warn!(%league_id, "season turnover waits for the market to close");
        return Ok(false);
    }

    let finals = seasons::final_standings(&mut *transaction, season.id).await?;
    let clubs = next_divisions(
        &world::lock_clubs(&mut transaction, league_id).await?,
        &finals,
    )?;
    let divisions: Vec<(Uuid, i16)> = clubs.iter().map(|club| (club.id, club.division)).collect();
    world::set_divisions(&mut transaction, league_id, &divisions).await?;

    let retired_outside =
        retire_free_agents(&mut transaction, league_id, season.number, now, &mut rng).await?;
    let renewed = renew_squads(
        &mut transaction,
        league_id,
        &clubs,
        turnover::turn_squad,
        now,
        &mut rng,
    )
    .await?;

    let number = season.number.checked_add(1).ok_or(LeaguesError::Schedule)?;
    let starts_on = schedule::season_start(now).ok_or(LeaguesError::Schedule)?;
    let next = schedule_season(
        &mut transaction,
        league_id,
        number,
        starts_on,
        &clubs,
        &mut rng,
    )
    .await?;
    let balances = ledger::balances(&mut *transaction, league_id).await?;
    ledger::clear_balances(&mut transaction, league_id).await?;
    let entries = opening_entries(&balances, &finals, &next.budgets);
    ledger::post(&mut transaction, league_id, next.id, &entries).await?;
    if !league_rows::open_preparation(&mut transaction, league_id, now).await? {
        return Ok(false);
    }
    transaction.commit().await?;
    tracing::info!(
        %league_id,
        season = number,
        %starts_on,
        retired = renewed.retired + retired_outside,
        released = renewed.released,
        joined = renewed.joined,
        "season turned"
    );
    Ok(true)
}

fn next_divisions(clubs: &[ClubLock], finals: &[FinalRow]) -> Result<Vec<ClubLock>, LeaguesError> {
    let mut sizes: BTreeMap<i16, usize> = BTreeMap::new();
    for row in finals {
        *sizes.entry(row.division).or_default() += 1;
    }
    let rows: BTreeMap<Uuid, &FinalRow> = finals.iter().map(|row| (row.club_id, row)).collect();
    clubs
        .iter()
        .map(|club| {
            let row = rows
                .get(&club.id)
                .ok_or(DataError::MissingStanding(club.id))?;
            let division = u8::try_from(row.division)
                .map_err(|_| DataError::OutOfRange(i64::from(row.division)))?;
            let position = usize::try_from(row.position)
                .map_err(|_| DataError::OutOfRange(i64::from(row.position)))?;
            let size = sizes.get(&row.division).copied().unwrap_or_default();
            Ok(ClubLock {
                division: i16::from(turnover::division_after(division, position, size)),
                ..*club
            })
        })
        .collect()
}

async fn retire_free_agents(
    connection: &mut PgConnection,
    league_id: Uuid,
    years: i16,
    now: DateTime<Utc>,
    rng: &mut ChaCha8Rng,
) -> Result<usize, LeaguesError> {
    let max_age = i16::from(MAX_AGE);
    let retirees: Vec<(Uuid, i16)> = world::age_free_agents(&mut *connection, league_id, max_age)
        .await?
        .into_iter()
        .filter(|(_, age)| retires(*age, rng))
        .collect();
    world::retire_players(&mut *connection, league_id, &retirees, now).await?;
    let veterans: Vec<Uuid> = catalog::veterans(
        &mut *connection,
        league_id,
        years,
        i16::from(FIRST_RETIREMENT_AGE),
    )
    .await?
    .into_iter()
    .filter(|(_, age)| retires(*age, rng))
    .map(|(id, _)| id)
    .collect();
    world::retire_from_catalog(&mut *connection, league_id, &veterans, years, max_age, now).await?;
    Ok(retirees.len() + veterans.len())
}

fn retires(age: i16, rng: &mut impl Rng) -> bool {
    career::retires(u8::try_from(age).unwrap_or(u8::MAX), rng)
}

pub(super) async fn renew_squads(
    connection: &mut PgConnection,
    league_id: Uuid,
    clubs: &[ClubLock],
    renewal: SquadRenewal,
    now: DateTime<Utc>,
    rng: &mut ChaCha8Rng,
) -> Result<Renewed, LeaguesError> {
    let club_ids: Vec<Uuid> = clubs.iter().map(|club| club.id).collect();
    let mut squads: BTreeMap<Uuid, Vec<RosterPlayer>> = BTreeMap::new();
    for row in world::club_players(&mut *connection, league_id, &club_ids).await? {
        squads
            .entry(row.club_id)
            .or_default()
            .push(convert::roster_player(&row)?);
    }
    let mut changes = SquadChanges::default();
    for club in clubs {
        let mut roster = Roster::new(squads.remove(&club.id).unwrap_or_default());
        let manager = if club.coach_id.is_some() {
            Manager::Coach
        } else {
            Manager::Ai
        };
        let turn = renewal(&mut roster, manager, rng)?;
        changes.record(club.id, &roster, turn);
    }
    world::update_players(&mut *connection, league_id, &changes.updates).await?;
    world::retire_players(&mut *connection, league_id, &changes.retired, now).await?;
    world::release_players(&mut *connection, league_id, &changes.released).await?;
    world::insert_players(&mut *connection, league_id, &changes.joined).await?;
    Ok(Renewed {
        retired: changes.retired.len(),
        released: changes.released.len(),
        joined: changes.joined.len(),
    })
}

fn newcomer(club_id: Option<Uuid>, player: &RosterPlayer) -> Option<NewPlayer> {
    let planned = PlannedPlayer {
        catalog_id: None,
        player: player.squad.player.clone(),
        progress: player.progress,
    };
    let mut joined = squads::new_players(club_id.unwrap_or_default(), &[planned]).pop()?;
    joined.club_id = club_id;
    Some(joined)
}

fn opening_entries(
    balances: &[(Uuid, i64)],
    finals: &[FinalRow],
    budgets: &[(Uuid, i64)],
) -> Vec<NewEntry> {
    let prizes: BTreeMap<Uuid, (i64, i64)> = finals
        .iter()
        .map(|row| (row.club_id, (row.league_prize, row.cup_prize)))
        .collect();
    let budgets: BTreeMap<Uuid, i64> = budgets.iter().copied().collect();
    let mut entries = Vec::with_capacity(balances.len() * 4);
    for (club_id, balance) in balances {
        let carried = economy::carried_over(Money::new(*balance)).reais();
        let (league_prize, cup_prize) = prizes.get(club_id).copied().unwrap_or_default();
        for (kind, amount) in [
            (CARRY_OVER, carried),
            (LEAGUE_PRIZE, league_prize),
            (CUP_PRIZE, cup_prize),
        ] {
            if amount != 0 {
                entries.push(NewEntry {
                    club_id: *club_id,
                    kind,
                    amount,
                    match_id: None,
                    lot_id: None,
                    offer_id: None,
                });
            }
        }
        if let Some(budget) = budgets.get(club_id) {
            entries.push(budget_entry(*club_id, *budget));
        }
    }
    entries
}
