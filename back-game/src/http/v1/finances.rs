use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{path_id, types::EntryKindName};
use crate::{
    error::{AppError, Problem},
    http::session::Authenticated,
    services::finances::{self, Entry, Finances, Totals},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub(super) struct TotalsResponse {
    fixed_budget: i64,
    tickets: i64,
    sponsorship: i64,
    expenses: i64,
    purchases: i64,
    sales: i64,
    carry_over: i64,
    league_prize: i64,
    cup_prize: i64,
}

impl From<Totals> for TotalsResponse {
    fn from(totals: Totals) -> Self {
        Self {
            fixed_budget: totals.fixed_budget,
            tickets: totals.tickets,
            sponsorship: totals.sponsorship,
            expenses: totals.expenses,
            purchases: totals.purchases,
            sales: totals.sales,
            carry_over: totals.carry_over,
            league_prize: totals.league_prize,
            cup_prize: totals.cup_prize,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct EntryResponse {
    kind: EntryKindName,
    amount: i64,
    match_id: Option<Uuid>,
    created_at: DateTime<Utc>,
}

impl From<Entry> for EntryResponse {
    fn from(entry: Entry) -> Self {
        Self {
            kind: entry.kind.into(),
            amount: entry.amount,
            match_id: entry.match_id,
            created_at: entry.created_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct FinancesResponse {
    balance: i64,
    locked: i64,
    available: i64,
    season_totals: TotalsResponse,
    entries: Vec<EntryResponse>,
}

impl From<Finances> for FinancesResponse {
    fn from(finances: Finances) -> Self {
        Self {
            balance: finances.balance,
            locked: finances.locked,
            available: finances.balance - finances.locked,
            season_totals: finances.season_totals.into(),
            entries: finances
                .entries
                .into_iter()
                .map(EntryResponse::from)
                .collect(),
        }
    }
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/clubs/{club_id}/finances",
    operation_id = "get_finances",
    tag = "finances",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    responses(
        (status = OK, description = "The club cofre: balance in whole reais (it may be negative), the money held by leading bids and what is available, totals of the current season by kind and its ledger, newest first", body = FinancesResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<FinancesResponse>, AppError> {
    let finances =
        finances::finances(&state.db, &user, path_id(&league_id)?, path_id(&club_id)?).await?;
    Ok(Json(finances.into()))
}
