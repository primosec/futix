use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Days, Duration, Utc};
use rand::{RngExt, rngs::ChaCha8Rng, seq::SliceRandom};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert,
    leagues::{self, LeaguesError},
    matchdays::season_days,
    squads,
};
use crate::{
    domain::{
        calendar::Weekday,
        economy::Money,
        market::{
            AUCTION_CLOSED_FINAL_DAYS, AiBidder, Band, Bid, Capacity, Lot, Origin, Wallet,
            ai_bidding, ai_spending_limit, ai_valuation, daily_lots, minimum_increment,
            starting_bid,
        },
        matchday::{ABSENT_AFTER_DAYS, AI_FORMATION},
        player::Player,
        progression::Progress,
        roster::{MAX_SQUAD, Role, Roster, RosterPlayer},
        schedule, setup,
    },
    repositories::{
        auction::{
            self, ActiveLeague, ClubState, DOMESTIC, FOREIGN, LotPlayer, LotRow, NewLot, PlacedBid,
            SOLD, UNSOLD,
        },
        ledger::{self, NewEntry, PURCHASE},
        world,
    },
};

const SECOND_DIVISION: i16 = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AuctionTick {
    pub lots_opened: usize,
    pub lots_closed: usize,
}

impl AuctionTick {
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        self.lots_opened == 0 && self.lots_closed == 0
    }
}

struct Bidding {
    states: Vec<ClubState>,
    rosters: BTreeMap<Uuid, Roster>,
    now: DateTime<Utc>,
}

pub async fn run_due(pool: &PgPool, now: DateTime<Utc>) -> Result<AuctionTick, LeaguesError> {
    let mut tick = AuctionTick::default();
    for league in auction::active_leagues(pool).await? {
        match close_due(pool, league.id, now).await {
            Ok(closed) => tick.lots_closed += closed,
            Err(error) => {
                tracing::error!(league_id = %league.id, error = ?error, "closing lots failed");
            }
        }
        match open_day(pool, &league, now).await {
            Ok(opened) => tick.lots_opened += opened,
            Err(error) => {
                tracing::error!(league_id = %league.id, error = ?error, "opening lots failed");
            }
        }
    }
    Ok(tick)
}

async fn close_due(
    pool: &PgPool,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<usize, LeaguesError> {
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    let due = auction::due_lots(&mut transaction, league_id, now).await?;
    for (lot_id, season_id, player_id, leader, amount) in &due {
        if let (Some(club_id), Some(amount)) = (leader, amount) {
            auction::sign(&mut transaction, league_id, *player_id, *club_id).await?;
            ledger::post(
                &mut transaction,
                league_id,
                *season_id,
                &[NewEntry {
                    club_id: *club_id,
                    kind: PURCHASE,
                    amount: -amount,
                    match_id: None,
                    lot_id: Some(*lot_id),
                }],
            )
            .await?;
            auction::close_lot(&mut transaction, *lot_id, SOLD, now).await?;
        } else {
            auction::close_lot(&mut transaction, *lot_id, UNSOLD, now).await?;
        }
    }
    transaction.commit().await?;
    if !due.is_empty() {
        tracing::info!(%league_id, lots = due.len(), "auction lots closed");
    }
    Ok(due.len())
}

async fn open_day(
    pool: &PgPool,
    league: &ActiveLeague,
    now: DateTime<Utc>,
) -> Result<usize, LeaguesError> {
    let today = schedule::local_date(now);
    let first = schedule::local_date(league.preparation_started_at);
    let auction_days = season_days().saturating_sub(AUCTION_CLOSED_FINAL_DAYS);
    let last = u64::try_from(auction_days)
        .ok()
        .and_then(|days| days.checked_sub(1))
        .and_then(|days| league.starts_on.checked_add_days(Days::new(days)))
        .ok_or(LeaguesError::Schedule)?;
    if today < first || today > last {
        return Ok(0);
    }
    let closes_at = today
        .succ_opt()
        .and_then(schedule::day_start)
        .ok_or(LeaguesError::Schedule)?;

    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league.id).await?;
    if auction::day_opened(&mut transaction, league.season_id, today).await? {
        return Ok(0);
    }
    let domestic: Vec<String> = setup::pyramid(&league.source_league).map_or_else(
        || vec![league.source_league.clone()],
        |pyramid| pyramid.leagues().into_iter().map(str::to_owned).collect(),
    );
    let mut free = Vec::new();
    for agent in auction::free_agents(&mut transaction, league.id).await? {
        let player = lot_player(&agent)?;
        free.push((agent, player));
    }
    let mut bidding = load_bidding(&mut transaction, league.id, now).await?;
    let mut rng = squads::rng()?;
    let mut opened = 0;
    for band in daily_lots(weekday(today)) {
        let Some((player_id, player, origin, base)) = draw(
            &mut transaction,
            league.id,
            *band,
            &mut free,
            &domestic,
            &mut rng,
        )
        .await?
        else {
            continue;
        };
        let overall = player.overall();
        let lot = NewLot {
            season_id: league.season_id,
            player_id,
            origin: match origin {
                Origin::Domestic => DOMESTIC,
                Origin::Foreign => FOREIGN,
            },
            starting_bid: starting_bid(overall, origin).reais(),
            increment: minimum_increment(overall).reais(),
            opens_at: now,
            closes_at,
        };
        let lot_id = auction::insert_lot(&mut transaction, league.id, &lot).await?;
        let state = Lot::restore(
            Money::new(lot.starting_bid),
            Money::new(lot.increment),
            None,
            None,
        );
        ai_round(
            &mut transaction,
            league.id,
            lot_id,
            state,
            &player,
            base,
            &mut bidding,
            &mut rng,
        )
        .await?;
        opened += 1;
    }
    let count = i16::try_from(opened).map_err(|_| LeaguesError::Schedule)?;
    auction::mark_day(&mut transaction, league.season_id, today, count).await?;
    transaction.commit().await?;
    tracing::info!(league_id = %league.id, %today, lots = opened, "auction day opened");
    Ok(opened)
}

async fn draw(
    connection: &mut PgConnection,
    league_id: Uuid,
    band: Band,
    free: &mut Vec<(LotPlayer, Player)>,
    domestic: &[String],
    rng: &mut ChaCha8Rng,
) -> Result<Option<(Uuid, Player, Origin, bool)>, LeaguesError> {
    let in_band: Vec<usize> = free
        .iter()
        .enumerate()
        .filter(|(_, (_, player))| Band::of(player.overall()) == Some(band))
        .map(|(index, _)| index)
        .collect();
    let (lowest, highest) = band.bounds();
    let catalog =
        auction::catalog_count(connection, league_id, i16::from(lowest), i16::from(highest))
            .await?;
    let local = i64::try_from(in_band.len()).map_err(|_| LeaguesError::Schedule)?;
    let total = local + catalog;
    if total == 0 {
        return Ok(None);
    }
    let pick = rng.random_range(0..total);
    if pick < local {
        let index = usize::try_from(pick)
            .ok()
            .and_then(|at| in_band.get(at).copied())
            .ok_or(LeaguesError::Schedule)?;
        let (agent, player) = free.swap_remove(index);
        return Ok(Some((
            agent.id,
            player,
            Origin::Domestic,
            agent.catalog_player_id.is_none(),
        )));
    }
    let Some(row) = auction::catalog_pick(
        connection,
        league_id,
        i16::from(lowest),
        i16::from(highest),
        pick - local,
    )
    .await?
    else {
        return Ok(None);
    };
    let (catalog_id, player) = squads::catalog_player(&row)?;
    let origin = if domestic.contains(&row.league) {
        Origin::Domestic
    } else {
        Origin::Foreign
    };
    let progress = Progress::rolled_for(&player, rng);
    let mut planned = squads::new_players(
        Uuid::nil(),
        &[squads::PlannedPlayer {
            catalog_id: Some(catalog_id),
            player: player.clone(),
            progress,
        }],
    );
    let Some(mut new_player) = planned.pop() else {
        return Ok(None);
    };
    new_player.club_id = None;
    let player_id = world::insert_free_player(connection, league_id, &new_player).await?;
    Ok(Some((player_id, player, origin, false)))
}

async fn load_bidding(
    connection: &mut PgConnection,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Bidding, LeaguesError> {
    let states = auction::club_states(connection, league_id).await?;
    let managed: Vec<Uuid> = states
        .iter()
        .filter(|state| ai_managed(state, now))
        .map(|state| state.id)
        .collect();
    let mut squads: BTreeMap<Uuid, Vec<RosterPlayer>> = BTreeMap::new();
    for row in world::club_players(&mut *connection, league_id, &managed).await? {
        squads
            .entry(row.club_id)
            .or_default()
            .push(convert::roster_player(&row)?);
    }
    Ok(Bidding {
        states,
        rosters: squads
            .into_iter()
            .map(|(club, players)| (club, Roster::new(players)))
            .collect(),
        now,
    })
}

fn ai_managed(state: &ClubState, now: DateTime<Utc>) -> bool {
    state.coach_id.is_none()
        || state
            .coach_seen_at
            .is_none_or(|seen| now - seen > Duration::days(ABSENT_AFTER_DAYS))
}

#[allow(
    clippy::too_many_arguments,
    reason = "one bidding round needs the lot, the player and the league state together"
)]
async fn ai_round(
    connection: &mut PgConnection,
    league_id: Uuid,
    lot_id: Uuid,
    mut lot: Lot<Uuid>,
    player: &Player,
    base: bool,
    bidding: &mut Bidding,
    rng: &mut ChaCha8Rng,
) -> Result<(), LeaguesError> {
    let starting = lot.starting_bid();
    let mut bidders: Vec<AiBidder<Uuid>> = bidding
        .states
        .iter()
        .filter(|state| ai_managed(state, bidding.now))
        .filter(|state| base || state.division != SECOND_DIVISION)
        .filter_map(|state| {
            let roster = bidding.rosters.get(&state.id)?;
            let (role, upgrade) = [Role::Starter, Role::Reserve]
                .into_iter()
                .find_map(|role| {
                    roster
                        .upgrade_for(player, AI_FORMATION, role)
                        .map(|upgrade| (role, upgrade))
                })?;
            let wallet = Wallet::holding(Money::new(state.balance), Money::new(state.locked));
            let ceiling = ai_valuation(starting, role, upgrade).min(ai_spending_limit(wallet));
            Some(AiBidder {
                club: state.id,
                ceiling,
                capacity: capacity(state, true),
            })
        })
        .collect();
    bidders.shuffle(rng);
    let previous = lot.leader();
    let placed = ai_bidding(&mut lot, &bidders);
    if placed.is_empty() {
        return Ok(());
    }
    let bids: Vec<PlacedBid> = placed
        .iter()
        .map(|bid| PlacedBid {
            club_id: bid.club,
            amount: bid.amount.reais(),
            by_ai: true,
        })
        .collect();
    auction::record_bids(connection, league_id, lot_id, &bids).await?;
    let leader = lot.leader();
    move_lead(&mut bidding.states, previous, leader);
    if let Some(leader) = leader {
        make_room(connection, league_id, leader.club, bidding).await?;
    }
    Ok(())
}

async fn make_room(
    connection: &mut PgConnection,
    league_id: Uuid,
    club: Uuid,
    bidding: &mut Bidding,
) -> Result<(), LeaguesError> {
    let Some(state) = bidding.states.iter_mut().find(|state| state.id == club) else {
        return Ok(());
    };
    let max = i64::try_from(MAX_SQUAD).map_err(|_| LeaguesError::Schedule)?;
    if state.players + state.leading <= max {
        return Ok(());
    }
    let Some(roster) = bidding.rosters.get_mut(&club) else {
        return Ok(());
    };
    let keep = usize::try_from(max - state.leading).map_err(|_| LeaguesError::Schedule)?;
    let released: Vec<Uuid> = roster
        .trim_to(keep, None)
        .iter()
        .map(|player| player.squad.id.as_uuid())
        .collect();
    world::release_players(connection, league_id, &released).await?;
    state.players -= i64::try_from(released.len()).map_err(|_| LeaguesError::Schedule)?;
    Ok(())
}

fn capacity(state: &ClubState, room_on_demand: bool) -> Capacity {
    let max = i64::try_from(MAX_SQUAD).unwrap_or(i64::MAX);
    let mut free = max - state.players - state.leading;
    if room_on_demand && free <= 0 && state.leading == 0 {
        free = 1;
    }
    Capacity {
        available: Money::new(state.balance - state.locked),
        free_places: usize::try_from(free.max(0)).unwrap_or_default(),
    }
}

fn move_lead(states: &mut [ClubState], previous: Option<Bid<Uuid>>, leader: Option<Bid<Uuid>>) {
    if let Some(previous) = previous
        && let Some(state) = states.iter_mut().find(|state| state.id == previous.club)
    {
        state.locked -= previous.amount.reais();
        state.leading -= 1;
    }
    if let Some(leader) = leader
        && let Some(state) = states.iter_mut().find(|state| state.id == leader.club)
    {
        state.locked += leader.amount.reais();
        state.leading += 1;
    }
}

fn lot_player(row: &LotPlayer) -> Result<Player, LeaguesError> {
    Ok(convert::player(
        &row.name,
        row.age,
        &row.primary_position,
        &row.alternative_positions,
        row.ratings,
    )?)
}

fn weekday(date: chrono::NaiveDate) -> Weekday {
    match date.weekday() {
        chrono::Weekday::Mon => Weekday::Monday,
        chrono::Weekday::Tue => Weekday::Tuesday,
        chrono::Weekday::Wed => Weekday::Wednesday,
        chrono::Weekday::Thu => Weekday::Thursday,
        chrono::Weekday::Fri => Weekday::Friday,
        chrono::Weekday::Sat => Weekday::Saturday,
        chrono::Weekday::Sun => Weekday::Sunday,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LotView {
    pub row: LotRow,
    pub player: Player,
    pub minimum_bid: i64,
}

pub async fn lots(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<LotView>, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    auction::lots(pool, league_id, None, now - Duration::days(1))
        .await?
        .into_iter()
        .map(view)
        .collect()
}

#[tracing::instrument(skip(pool, coach, now), fields(coach_id = %coach.id))]
pub async fn bid(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    lot_id: Uuid,
    amount: i64,
    now: DateTime<Utc>,
) -> Result<LotView, LeaguesError> {
    leagues::find(pool, coach, league_id).await?;
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    auction::lock_lot(&mut transaction, league_id, lot_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let row = auction::lots(&mut *transaction, league_id, Some(&[lot_id]), now)
        .await?
        .into_iter()
        .next()
        .ok_or(LeaguesError::NotFound)?;
    if row.status != auction::OPEN || row.closes_at <= now {
        return Err(LeaguesError::LotClosed);
    }
    let mut bidding = load_bidding(&mut transaction, league_id, now).await?;
    let mine = bidding
        .states
        .iter()
        .find(|state| state.coach_id == Some(coach.id))
        .cloned()
        .ok_or(LeaguesError::NotCoach)?;
    let base = row.player.catalog_player_id.is_none();
    if mine.division == SECOND_DIVISION && !base {
        return Err(LeaguesError::BaseOnly);
    }
    let previous = leader(&row);
    let mut lot = Lot::restore(
        Money::new(row.starting_bid),
        Money::new(row.increment),
        None,
        previous,
    );
    lot.bid(mine.id, Money::new(amount), capacity(&mine, false))?;
    auction::record_bids(
        &mut transaction,
        league_id,
        lot_id,
        &[PlacedBid {
            club_id: mine.id,
            amount,
            by_ai: false,
        }],
    )
    .await?;
    move_lead(&mut bidding.states, previous, lot.leader());
    let player = lot_player(&row.player)?;
    let mut rng = squads::rng()?;
    ai_round(
        &mut transaction,
        league_id,
        lot_id,
        lot,
        &player,
        base,
        &mut bidding,
        &mut rng,
    )
    .await?;
    let updated = auction::lots(&mut *transaction, league_id, Some(&[lot_id]), now)
        .await?
        .into_iter()
        .next()
        .ok_or(LeaguesError::NotFound)?;
    transaction.commit().await?;
    tracing::info!(%league_id, %lot_id, amount, "bid placed");
    view(updated)
}

fn leader(row: &LotRow) -> Option<Bid<Uuid>> {
    row.leader_club_id
        .zip(row.leader_amount)
        .map(|(club, amount)| Bid {
            club,
            amount: Money::new(amount),
        })
}

fn view(row: LotRow) -> Result<LotView, LeaguesError> {
    let player = lot_player(&row.player)?;
    let minimum_bid = row
        .leader_amount
        .map_or(row.starting_bid, |amount| amount + row.increment);
    Ok(LotView {
        row,
        player,
        minimum_bid,
    })
}
