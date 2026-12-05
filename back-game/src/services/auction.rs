use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Days, Duration, NaiveDate, Utc};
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
            AI_SALE_IDLE_MATCHES, AUCTION_CLOSED_FINAL_DAYS, AiBidder, Band, Bid, Capacity, Lot,
            Origin, SALE_HOURS, Wallet, ai_bidding, ai_spending_limit, ai_valuation, daily_lots,
            max_asking, minimum_increment, starting_bid,
        },
        matchday::{ABSENT_AFTER_DAYS, AI_FORMATION},
        player::{MAX_AGE, Player, PlayerId},
        roster::{MAX_SQUAD, Role, Roster, RosterPlayer},
        schedule, setup,
    },
    repositories::{
        auction::{
            self, ActiveLeague, ClubState, DOMESTIC, DueLot, FOREIGN, LotPlayer, LotRow, NewLot,
            PlacedBid, SOLD, UNSOLD,
        },
        ledger::{self, NewEntry, PURCHASE, SALE},
        offers, world,
    },
};

const SECOND_DIVISION: i16 = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AuctionTick {
    pub lots_opened: usize,
    pub lots_closed: usize,
    pub offers_expired: usize,
    pub offers_answered: usize,
}

impl AuctionTick {
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        self.lots_opened == 0
            && self.lots_closed == 0
            && self.offers_expired == 0
            && self.offers_answered == 0
    }
}

pub(super) struct Bidding {
    pub(super) states: Vec<ClubState>,
    pub(super) rosters: BTreeMap<Uuid, Roster>,
    now: DateTime<Utc>,
}

struct OpenLot {
    id: Uuid,
    lot: Lot<Uuid>,
    origin: Origin,
    player: Player,
    base: bool,
    seller_division: Option<i16>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LotView {
    pub row: LotRow,
    pub player: Player,
    pub minimum_bid: i64,
}

pub async fn run_due(pool: &PgPool, now: DateTime<Utc>) -> Result<AuctionTick, LeaguesError> {
    let mut tick = AuctionTick::default();
    for league in auction::active_leagues(pool).await? {
        match close_due(pool, &league, now).await {
            Ok((lots, expired, answered)) => {
                tick.lots_closed += lots;
                tick.offers_expired += expired;
                tick.offers_answered += answered;
            }
            Err(error) => {
                tracing::error!(league_id = %league.id, error = %crate::telemetry::causes(&error), "closing the market failed");
            }
        }
        match open_day(pool, &league, now).await {
            Ok(opened) => tick.lots_opened += opened,
            Err(error) => {
                tracing::error!(league_id = %league.id, error = %crate::telemetry::causes(&error), "opening lots failed");
            }
        }
    }
    Ok(tick)
}

pub(super) fn market_open(league: &ActiveLeague, now: DateTime<Utc>) -> bool {
    window(league).is_some_and(|(first, last)| {
        let today = schedule::local_date(now);
        first <= today && today <= last
    })
}

fn window(league: &ActiveLeague) -> Option<(NaiveDate, NaiveDate)> {
    let first = schedule::local_date(league.preparation_started_at);
    let days = season_days().checked_sub(AUCTION_CLOSED_FINAL_DAYS + 1)?;
    let last = league
        .starts_on
        .checked_add_days(Days::new(u64::try_from(days).ok()?))?;
    Some((first, last))
}

async fn close_due(
    pool: &PgPool,
    league: &ActiveLeague,
    now: DateTime<Utc>,
) -> Result<(usize, usize, usize), LeaguesError> {
    let league_id = league.id;
    let absent_since = market_open(league, now).then(|| now - Duration::days(ABSENT_AFTER_DAYS));
    if !auction::market_due(pool, league_id, now, absent_since).await? {
        return Ok((0, 0, 0));
    }
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    let due = auction::due_lots(&mut transaction, league_id, now).await?;
    for lot in &due {
        settle(&mut transaction, league_id, lot, now).await?;
    }
    let expired = offers::expire_due(&mut transaction, league_id, now).await?;
    let answered = if market_open(league, now) {
        super::offers::answer_for_absent(&mut transaction, league_id, now).await?
    } else {
        0
    };
    transaction.commit().await?;
    if !due.is_empty() || expired > 0 || answered > 0 {
        tracing::info!(
            %league_id,
            lots = due.len(),
            offers = expired,
            answered,
            "market closed what was due"
        );
    }
    Ok((
        due.len(),
        usize::try_from(expired).map_err(|_| LeaguesError::Schedule)?,
        answered,
    ))
}

async fn settle(
    connection: &mut PgConnection,
    league_id: Uuid,
    lot: &DueLot,
    now: DateTime<Utc>,
) -> Result<(), LeaguesError> {
    let (Some(buyer), Some(amount)) = (lot.leader_club_id, lot.leader_amount) else {
        auction::close_lot(connection, lot.id, UNSOLD, now).await?;
        return Ok(());
    };
    if !auction::transfer(
        connection,
        league_id,
        lot.player_id,
        lot.seller_club_id,
        buyer,
    )
    .await?
    {
        tracing::warn!(%league_id, lot_id = %lot.id, "the player left the seller before the lot closed");
        auction::close_lot(connection, lot.id, UNSOLD, now).await?;
        return Ok(());
    }
    let mut entries = vec![NewEntry {
        club_id: buyer,
        kind: PURCHASE,
        amount: -amount,
        match_id: None,
        lot_id: Some(lot.id),
        offer_id: None,
    }];
    if let Some(seller) = lot.seller_club_id {
        entries.push(NewEntry {
            club_id: seller,
            kind: SALE,
            amount,
            match_id: None,
            lot_id: Some(lot.id),
            offer_id: None,
        });
    }
    ledger::post(connection, league_id, lot.season_id, &entries).await?;
    auction::close_lot(connection, lot.id, SOLD, now).await?;
    Ok(())
}

async fn open_day(
    pool: &PgPool,
    league: &ActiveLeague,
    now: DateTime<Utc>,
) -> Result<usize, LeaguesError> {
    if !market_open(league, now) {
        return Ok(0);
    }
    let today = schedule::local_date(now);
    let closes_at = today
        .succ_opt()
        .and_then(schedule::day_start)
        .ok_or(LeaguesError::Schedule)?;

    if auction::day_opened(pool, league.season_id, today).await? {
        return Ok(0);
    }
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league.id).await?;
    if auction::day_opened(&mut *transaction, league.season_id, today).await? {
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
            league,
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
            seller_club_id: None,
            origin: match origin {
                Origin::Domestic => DOMESTIC,
                Origin::Foreign => FOREIGN,
            },
            starting_bid: starting_bid(overall, origin).reais(),
            increment: minimum_increment(overall).reais(),
            opens_at: now,
            closes_at,
        };
        let id = auction::insert_lot(&mut transaction, league.id, &lot).await?;
        let open = OpenLot {
            id,
            lot: Lot::restore(
                Money::new(lot.starting_bid),
                Money::new(lot.increment),
                None,
                None,
            ),
            origin,
            player,
            base,
            seller_division: None,
        };
        ai_round(&mut transaction, league.id, open, &mut bidding, &mut rng).await?;
        opened += 1;
    }
    if weekday(today) == Weekday::Monday {
        opened += sell_idle_players(&mut transaction, league, &mut bidding, &mut rng).await?;
    }
    let count = i16::try_from(opened).map_err(|_| LeaguesError::Schedule)?;
    auction::mark_day(&mut transaction, league.season_id, today, count).await?;
    transaction.commit().await?;
    tracing::info!(league_id = %league.id, %today, lots = opened, "auction day opened");
    Ok(opened)
}

async fn sell_idle_players(
    connection: &mut PgConnection,
    league: &ActiveLeague,
    bidding: &mut Bidding,
    rng: &mut ChaCha8Rng,
) -> Result<usize, LeaguesError> {
    let sellers: Vec<(Uuid, i16, Option<RosterPlayer>)> = bidding
        .states
        .iter()
        .filter(|state| ai_managed(state, bidding.now))
        .map(|state| {
            let candidate = bidding.rosters.get(&state.id).and_then(|roster| {
                roster
                    .sale_candidate(AI_SALE_IDLE_MATCHES)
                    .and_then(|index| roster.players().get(index).cloned())
            });
            (state.id, state.division, candidate)
        })
        .collect();
    let mut listed = 0;
    for (seller, division, candidate) in sellers {
        let Some(player) = candidate else {
            continue;
        };
        let player_id = player.squad.id.as_uuid();
        if auction::in_open_lot(&mut *connection, league.id, player_id).await? {
            continue;
        }
        list(
            connection,
            league,
            player_id,
            player.squad.player,
            (seller, division),
            Money::ZERO,
            bidding,
            rng,
        )
        .await?;
        listed += 1;
    }
    Ok(listed)
}

#[allow(
    clippy::too_many_arguments,
    reason = "a listing needs the lot, the seller and the league market together"
)]
async fn list(
    connection: &mut PgConnection,
    league: &ActiveLeague,
    player_id: Uuid,
    player: Player,
    (seller, seller_division): (Uuid, i16),
    asking: Money,
    bidding: &mut Bidding,
    rng: &mut ChaCha8Rng,
) -> Result<Uuid, LeaguesError> {
    let lot = Lot::for_sale(player.overall(), seller, asking);
    let new = NewLot {
        season_id: league.season_id,
        player_id,
        seller_club_id: Some(seller),
        origin: DOMESTIC,
        starting_bid: lot.starting_bid().reais(),
        increment: minimum_increment(player.overall()).reais(),
        opens_at: bidding.now,
        closes_at: bidding.now + Duration::hours(SALE_HOURS),
    };
    let id = auction::insert_lot(connection, league.id, &new).await?;
    let base = player_is_base(connection, league.id, player_id).await?;
    let open = OpenLot {
        id,
        lot,
        origin: Origin::Domestic,
        player,
        base,
        seller_division: Some(seller_division),
    };
    ai_round(connection, league.id, open, bidding, rng).await?;
    Ok(id)
}

async fn player_is_base(
    connection: &mut PgConnection,
    league_id: Uuid,
    player_id: Uuid,
) -> Result<bool, LeaguesError> {
    Ok(offers::player_owner(connection, league_id, player_id)
        .await?
        .is_some_and(|owner| owner.base))
}

async fn draw(
    connection: &mut PgConnection,
    league: &ActiveLeague,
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
        auction::catalog_count(connection, league.id, i16::from(lowest), i16::from(highest))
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
    let Some(mut row) = auction::catalog_pick(
        connection,
        league.id,
        i16::from(lowest),
        i16::from(highest),
        pick - local,
    )
    .await?
    else {
        return Ok(None);
    };
    row.age = row
        .age
        .saturating_add(league.season_number.saturating_sub(1))
        .min(i16::from(MAX_AGE));
    let entry = squads::catalog_player(&row)?;
    let origin = if domestic.contains(&row.league) {
        Origin::Domestic
    } else {
        Origin::Foreign
    };
    let progress = entry.progress(rng);
    let player = entry.player;
    let mut planned = squads::new_players(
        Uuid::nil(),
        &[squads::PlannedPlayer {
            catalog_id: Some(entry.id),
            player: player.clone(),
            progress,
        }],
    );
    let Some(mut new_player) = planned.pop() else {
        return Ok(None);
    };
    new_player.club_id = None;
    let player_id = world::insert_free_player(connection, league.id, &new_player).await?;
    Ok(Some((player_id, player, origin, false)))
}

pub(super) async fn load_bidding(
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

pub(super) fn ai_managed(state: &ClubState, now: DateTime<Utc>) -> bool {
    state.coach_id.is_none()
        || state
            .coach_seen_at
            .is_none_or(|seen| now - seen > Duration::days(ABSENT_AFTER_DAYS))
}

pub(super) const fn may_buy(buyer_division: i16, base: bool, seller_division: Option<i16>) -> bool {
    buyer_division != SECOND_DIVISION || base || matches!(seller_division, Some(SECOND_DIVISION))
}

async fn ai_round(
    connection: &mut PgConnection,
    league_id: Uuid,
    mut open: OpenLot,
    bidding: &mut Bidding,
    rng: &mut ChaCha8Rng,
) -> Result<(), LeaguesError> {
    let reference = starting_bid(open.player.overall(), open.origin);
    let mut bidders: Vec<AiBidder<Uuid>> = bidding
        .states
        .iter()
        .filter(|state| ai_managed(state, bidding.now))
        .filter(|state| may_buy(state.division, open.base, open.seller_division))
        .filter_map(|state| {
            let roster = bidding.rosters.get(&state.id)?;
            let (role, upgrade) = [Role::Starter, Role::Reserve]
                .into_iter()
                .find_map(|role| {
                    roster
                        .upgrade_for(&open.player, AI_FORMATION, role)
                        .map(|upgrade| (role, upgrade))
                })?;
            let wallet = Wallet::holding(Money::new(state.balance), Money::new(state.locked));
            let ceiling = ai_valuation(reference, role, upgrade).min(ai_spending_limit(wallet));
            Some(AiBidder {
                club: state.id,
                ceiling,
                capacity: capacity(state, true),
            })
        })
        .collect();
    bidders.shuffle(rng);
    let previous = open.lot.leader();
    let placed = ai_bidding(&mut open.lot, &bidders);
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
    auction::record_bids(connection, league_id, open.id, &bids).await?;
    let leader = open.lot.leader();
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
    let on_sale = auction::on_sale(&mut *connection, league_id, club).await?;
    let released: Vec<Uuid> = roster
        .trim_to(keep, None)
        .iter()
        .map(|player| player.squad.id.as_uuid())
        .filter(|id| !on_sale.contains(id))
        .collect();
    world::release_players(connection, league_id, &released).await?;
    state.players -= i64::try_from(released.len()).map_err(|_| LeaguesError::Schedule)?;
    Ok(())
}

pub(super) fn capacity(state: &ClubState, room_on_demand: bool) -> Capacity {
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

fn weekday(date: NaiveDate) -> Weekday {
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

pub(super) async fn sellable(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
    player_id: Uuid,
) -> Result<RosterPlayer, LeaguesError> {
    let on_sale = auction::on_sale(&mut *connection, league_id, club_id).await?;
    let squad = world::club_players(&mut *connection, league_id, &[club_id])
        .await?
        .iter()
        .filter(|row| !on_sale.contains(&row.id) || row.id == player_id)
        .map(convert::roster_player)
        .collect::<Result<Vec<_>, _>>()?;
    let mut roster = Roster::new(squad);
    let leaving = roster
        .release(&[PlayerId::new(player_id)])
        .map_err(|error| match error {
            crate::domain::roster::ReleaseError::NotInSquad(_) => LeaguesError::PlayerNotInClub,
            other => LeaguesError::Release(other),
        })?;
    leaving
        .into_iter()
        .next()
        .ok_or(LeaguesError::PlayerNotInClub)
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
pub async fn put_on_sale(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
    player_id: Uuid,
    asking: i64,
    now: DateTime<Utc>,
) -> Result<LotView, LeaguesError> {
    leagues::find(pool, coach, league_id).await?;
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    let club = world::lock_club(&mut transaction, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if club.coach_id != Some(coach.id) {
        return Err(LeaguesError::NotCoach);
    }
    let league = auction::active_league(&mut *transaction, league_id)
        .await?
        .filter(|league| market_open(league, now))
        .ok_or(LeaguesError::MarketClosed)?;
    if auction::in_open_lot(&mut *transaction, league_id, player_id).await? {
        return Err(LeaguesError::PlayerOnSale);
    }
    let player = sellable(&mut transaction, league_id, club_id, player_id).await?;
    if Money::new(asking) > max_asking(player.squad.player.overall()) {
        return Err(LeaguesError::AskingTooHigh);
    }
    let mut bidding = load_bidding(&mut transaction, league_id, now).await?;
    let mut rng = squads::rng()?;
    let lot_id = list(
        &mut transaction,
        &league,
        player_id,
        player.squad.player,
        (club_id, club.division),
        Money::new(asking),
        &mut bidding,
        &mut rng,
    )
    .await?;
    let listed = auction::lots(&mut *transaction, league_id, Some(&[lot_id]), now)
        .await?
        .into_iter()
        .next()
        .ok_or(LeaguesError::NotFound)?;
    transaction.commit().await?;
    tracing::info!(%league_id, %club_id, %lot_id, "player put on sale");
    view(listed)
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
    let seller_division = row.seller_club_id.and_then(|seller| {
        bidding
            .states
            .iter()
            .find(|state| state.id == seller)
            .map(|state| state.division)
    });
    if !may_buy(mine.division, base, seller_division) {
        return Err(LeaguesError::BaseOnly);
    }
    let previous = leader(&row);
    let mut lot = Lot::restore(
        Money::new(row.starting_bid),
        Money::new(row.increment),
        row.seller_club_id,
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
    let open = OpenLot {
        id: lot_id,
        lot,
        origin: if row.origin == FOREIGN {
            Origin::Foreign
        } else {
            Origin::Domestic
        },
        player: lot_player(&row.player)?,
        base,
        seller_division,
    };
    let mut rng = squads::rng()?;
    ai_round(&mut transaction, league_id, open, &mut bidding, &mut rng).await?;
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
