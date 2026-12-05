use chrono::{DateTime, Duration, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    auction::{Bidding, ai_managed, capacity, load_bidding, market_open, may_buy, sellable},
    leagues::{self, LeaguesError},
};
use crate::{
    domain::{
        economy::Money,
        market::{BidError, SALE_HOURS, ai_accepts_offer},
        matchday::{ABSENT_AFTER_DAYS, AI_FORMATION},
        player::PlayerId,
        tactic::Tactic,
    },
    repositories::{
        self,
        auction::{self, ClubState},
        ledger::{self, NewEntry, PURCHASE, SALE},
        offers::{self, ACCEPTED, CANCELLED, NewOffer, OfferRow, PENDING, REJECTED},
    },
};

pub async fn list(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<OfferRow>, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let mut connection = pool.acquire().await?;
    let mine = auction::club_states(&mut connection, league_id)
        .await?
        .into_iter()
        .find(|state| state.coach_id == Some(user.id));
    let Some(club) = mine else {
        return Ok(Vec::new());
    };
    Ok(offers::for_club(
        &mut *connection,
        league_id,
        club.id,
        now - Duration::days(1),
    )
    .await?)
}

#[tracing::instrument(skip(pool, coach, now), fields(coach_id = %coach.id))]
pub async fn make(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    player_id: Uuid,
    amount: i64,
    now: DateTime<Utc>,
) -> Result<OfferRow, LeaguesError> {
    leagues::find(pool, coach, league_id).await?;
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    let league = auction::active_league(&mut *transaction, league_id)
        .await?
        .filter(|league| market_open(league, now))
        .ok_or(LeaguesError::MarketClosed)?;
    let mut bidding = load_bidding(&mut transaction, league_id, now).await?;
    let buyer = coach_club(&bidding, coach)?;
    let owner = offers::player_owner(&mut *transaction, league_id, player_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let seller_id = owner.club_id.ok_or(LeaguesError::PlayerWithoutClub)?;
    if seller_id == buyer.id {
        return Err(BidError::OwnPlayer.into());
    }
    let seller = state_of(&bidding, seller_id)?;
    if auction::in_open_lot(&mut *transaction, league_id, player_id).await? {
        return Err(LeaguesError::PlayerOnSale);
    }
    if !may_buy(buyer.division, owner.base, Some(seller.division)) {
        return Err(LeaguesError::BaseOnly);
    }
    let room = capacity(&buyer, false);
    if room.free_places == 0 {
        return Err(BidError::SquadFull.into());
    }
    if room.available < Money::new(amount) {
        return Err(BidError::InsufficientFunds.into());
    }
    let offer = NewOffer {
        season_id: league.season_id,
        player_id,
        buyer_club_id: buyer.id,
        seller_club_id: seller.id,
        amount,
        expires_at: now + Duration::hours(SALE_HOURS),
    };
    let offer_id = match offers::insert(&mut transaction, league_id, &offer).await {
        Ok(id) => id,
        Err(error) if repositories::violates(&error, offers::PENDING_CONSTRAINT) => {
            return Err(LeaguesError::OfferExists);
        }
        Err(error) => return Err(error.into()),
    };
    if ai_managed(&seller, now) {
        let accepted = ai_decides(&mut transaction, &mut bidding, league_id, &offer).await?;
        if accepted {
            execute(&mut transaction, league_id, offer_id, &offer, now).await?;
        } else {
            offers::decide(&mut transaction, offer_id, REJECTED, now).await?;
        }
    }
    let row = offers::find(&mut *transaction, league_id, offer_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    transaction.commit().await?;
    tracing::info!(%league_id, %offer_id, status = %row.status, "offer made");
    Ok(row)
}

#[tracing::instrument(skip(pool, coach, now), fields(coach_id = %coach.id))]
pub async fn accept(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    offer_id: Uuid,
    now: DateTime<Utc>,
) -> Result<OfferRow, LeaguesError> {
    leagues::find(pool, coach, league_id).await?;
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    let row = open_offer(&mut transaction, league_id, offer_id, now).await?;
    let bidding = load_bidding(&mut transaction, league_id, now).await?;
    if coach_club(&bidding, coach)?.id != row.seller_club_id {
        return Err(LeaguesError::NotCoach);
    }
    auction::active_league(&mut *transaction, league_id)
        .await?
        .filter(|league| market_open(league, now))
        .ok_or(LeaguesError::MarketClosed)?;
    if auction::in_open_lot(&mut *transaction, league_id, row.player_id).await? {
        return Err(LeaguesError::PlayerOnSale);
    }
    let buyer = state_of(&bidding, row.buyer_club_id)?;
    if buyer.balance < buyer.locked {
        return Err(BidError::InsufficientFunds.into());
    }
    let offer = NewOffer {
        season_id: row.season_id,
        player_id: row.player_id,
        buyer_club_id: row.buyer_club_id,
        seller_club_id: row.seller_club_id,
        amount: row.amount,
        expires_at: row.expires_at,
    };
    execute(&mut transaction, league_id, offer_id, &offer, now).await?;
    let decided = offers::find(&mut *transaction, league_id, offer_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    transaction.commit().await?;
    tracing::info!(%league_id, %offer_id, "offer accepted");
    Ok(decided)
}

pub async fn reject(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    offer_id: Uuid,
    now: DateTime<Utc>,
) -> Result<OfferRow, LeaguesError> {
    close(pool, coach, league_id, offer_id, now, REJECTED).await
}

pub async fn cancel(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    offer_id: Uuid,
    now: DateTime<Utc>,
) -> Result<OfferRow, LeaguesError> {
    close(pool, coach, league_id, offer_id, now, CANCELLED).await
}

async fn close(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    offer_id: Uuid,
    now: DateTime<Utc>,
    status: &str,
) -> Result<OfferRow, LeaguesError> {
    leagues::find(pool, coach, league_id).await?;
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    let row = open_offer(&mut transaction, league_id, offer_id, now).await?;
    let bidding = load_bidding(&mut transaction, league_id, now).await?;
    let mine = coach_club(&bidding, coach)?.id;
    let allowed = if status == CANCELLED {
        mine == row.buyer_club_id
    } else {
        mine == row.seller_club_id
    };
    if !allowed {
        return Err(LeaguesError::NotCoach);
    }
    offers::decide(&mut transaction, offer_id, status, now).await?;
    let decided = offers::find(&mut *transaction, league_id, offer_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    transaction.commit().await?;
    tracing::info!(%league_id, %offer_id, %status, "offer closed");
    Ok(decided)
}

async fn open_offer(
    connection: &mut PgConnection,
    league_id: Uuid,
    offer_id: Uuid,
    now: DateTime<Utc>,
) -> Result<OfferRow, LeaguesError> {
    let row = offers::find(&mut *connection, league_id, offer_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if row.status != PENDING || row.expires_at <= now {
        return Err(LeaguesError::OfferClosed);
    }
    Ok(row)
}

async fn ai_decides(
    connection: &mut PgConnection,
    bidding: &mut Bidding,
    league_id: Uuid,
    offer: &NewOffer,
) -> Result<bool, LeaguesError> {
    let Ok(player) = sellable(connection, league_id, offer.seller_club_id, offer.player_id).await
    else {
        return Ok(false);
    };
    let starter = bidding
        .rosters
        .get(&offer.seller_club_id)
        .and_then(|roster| roster.pick_lineup(AI_FORMATION, Tactic::Equilibrado).ok())
        .is_some_and(|sheet| {
            sheet
                .starters()
                .iter()
                .any(|starter| starter.id == PlayerId::new(offer.player_id))
        });
    Ok(ai_accepts_offer(
        player.squad.player.overall(),
        Money::new(offer.amount),
        starter,
    ))
}

async fn execute(
    connection: &mut PgConnection,
    league_id: Uuid,
    offer_id: Uuid,
    offer: &NewOffer,
    now: DateTime<Utc>,
) -> Result<(), LeaguesError> {
    sellable(connection, league_id, offer.seller_club_id, offer.player_id).await?;
    if !auction::transfer(
        connection,
        league_id,
        offer.player_id,
        Some(offer.seller_club_id),
        offer.buyer_club_id,
    )
    .await?
    {
        return Err(LeaguesError::PlayerNotInClub);
    }
    offers::decide(connection, offer_id, ACCEPTED, now).await?;
    ledger::post(
        connection,
        league_id,
        offer.season_id,
        &[
            NewEntry {
                club_id: offer.buyer_club_id,
                kind: PURCHASE,
                amount: -offer.amount,
                match_id: None,
                lot_id: None,
                offer_id: Some(offer_id),
            },
            NewEntry {
                club_id: offer.seller_club_id,
                kind: SALE,
                amount: offer.amount,
                match_id: None,
                lot_id: None,
                offer_id: Some(offer_id),
            },
        ],
    )
    .await?;
    offers::reject_others(connection, offer.player_id, offer_id, now).await?;
    Ok(())
}

pub(super) async fn answer_for_absent(
    connection: &mut PgConnection,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<usize, LeaguesError> {
    let pending = offers::pending_for_ai(
        &mut *connection,
        league_id,
        now,
        now - Duration::days(ABSENT_AFTER_DAYS),
    )
    .await?;
    if pending.is_empty() {
        return Ok(0);
    }
    let mut bidding = load_bidding(connection, league_id, now).await?;
    let mut answered = 0;
    for row in pending {
        let still_pending = offers::find(&mut *connection, league_id, row.id)
            .await?
            .is_some_and(|current| current.status == PENDING);
        if !still_pending {
            continue;
        }
        let buyer = state_of(&bidding, row.buyer_club_id)?;
        let offer = NewOffer {
            season_id: row.season_id,
            player_id: row.player_id,
            buyer_club_id: row.buyer_club_id,
            seller_club_id: row.seller_club_id,
            amount: row.amount,
            expires_at: row.expires_at,
        };
        let accepted = buyer.balance >= buyer.locked
            && !auction::in_open_lot(&mut *connection, league_id, row.player_id).await?
            && ai_decides(connection, &mut bidding, league_id, &offer).await?;
        if accepted {
            execute(connection, league_id, row.id, &offer, now).await?;
            bidding = load_bidding(connection, league_id, now).await?;
        } else {
            offers::decide(connection, row.id, REJECTED, now).await?;
        }
        answered += 1;
    }
    Ok(answered)
}

fn coach_club(bidding: &Bidding, coach: &CurrentUser) -> Result<ClubState, LeaguesError> {
    bidding
        .states
        .iter()
        .find(|state| state.coach_id == Some(coach.id))
        .cloned()
        .ok_or(LeaguesError::NotCoach)
}

fn state_of(bidding: &Bidding, club_id: Uuid) -> Result<ClubState, LeaguesError> {
    bidding
        .states
        .iter()
        .find(|state| state.id == club_id)
        .cloned()
        .ok_or(LeaguesError::NotFound)
}
