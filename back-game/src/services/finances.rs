use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::DataError,
    leagues::{self, LeaguesError},
};
use crate::repositories::{
    auction,
    ledger::{
        self, CARRY_OVER, CUP_PRIZE, EXPENSES, EntryRow, FIXED_BUDGET, LEAGUE_PRIZE, PURCHASE,
        SALE, SPONSORSHIP, TICKETS,
    },
    seasons, world,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    FixedBudget,
    Tickets,
    Sponsorship,
    Expenses,
    Purchase,
    Sale,
    CarryOver,
    LeaguePrize,
    CupPrize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub kind: EntryKind,
    pub amount: i64,
    pub match_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub fixed_budget: i64,
    pub tickets: i64,
    pub sponsorship: i64,
    pub expenses: i64,
    pub purchases: i64,
    pub sales: i64,
    pub carry_over: i64,
    pub league_prize: i64,
    pub cup_prize: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finances {
    pub balance: i64,
    pub locked: i64,
    pub season_totals: Totals,
    pub entries: Vec<Entry>,
}

pub async fn finances(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Finances, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let club = world::find_club(pool, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if club.coach_id != Some(user.id) {
        return Err(LeaguesError::NotCoach);
    }
    let balance = ledger::balance(pool, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let locked = auction::locked_by(pool, league_id, club_id).await?;
    let rows = match seasons::current(pool, league_id).await? {
        Some(season) => ledger::entries(pool, league_id, club_id, season.id).await?,
        None => Vec::new(),
    };
    let entries = rows
        .into_iter()
        .map(Entry::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    let season_totals = entries.iter().fold(Totals::default(), |mut totals, entry| {
        let slot = match entry.kind {
            EntryKind::FixedBudget => &mut totals.fixed_budget,
            EntryKind::Tickets => &mut totals.tickets,
            EntryKind::Sponsorship => &mut totals.sponsorship,
            EntryKind::Expenses => &mut totals.expenses,
            EntryKind::Purchase => &mut totals.purchases,
            EntryKind::Sale => &mut totals.sales,
            EntryKind::CarryOver => &mut totals.carry_over,
            EntryKind::LeaguePrize => &mut totals.league_prize,
            EntryKind::CupPrize => &mut totals.cup_prize,
        };
        *slot += entry.amount;
        totals
    });
    Ok(Finances {
        balance,
        locked,
        season_totals,
        entries,
    })
}

impl TryFrom<EntryRow> for Entry {
    type Error = DataError;

    fn try_from(row: EntryRow) -> Result<Self, Self::Error> {
        let kind = match row.kind.as_str() {
            FIXED_BUDGET => EntryKind::FixedBudget,
            TICKETS => EntryKind::Tickets,
            SPONSORSHIP => EntryKind::Sponsorship,
            EXPENSES => EntryKind::Expenses,
            PURCHASE => EntryKind::Purchase,
            SALE => EntryKind::Sale,
            CARRY_OVER => EntryKind::CarryOver,
            LEAGUE_PRIZE => EntryKind::LeaguePrize,
            CUP_PRIZE => EntryKind::CupPrize,
            _ => return Err(DataError::UnknownEntryKind(row.kind)),
        };
        Ok(Self {
            kind,
            amount: row.amount,
            match_id: row.match_id,
            created_at: row.created_at,
        })
    }
}
