use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    path_id,
    types::{FormationCode, ScoreConditionCode, TacticCode},
};
use crate::{
    domain::team::SubstitutionOrder,
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::lineups::{self, Lineup, LineupInput, OrderInput},
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct OrderRequest {
    #[schema(minimum = 1, maximum = 89)]
    minute: u8,
    #[schema(value_type = ScoreConditionCode)]
    score: String,
    off: Option<Uuid>,
    on: Option<Uuid>,
    #[schema(value_type = Option<TacticCode>)]
    tactic: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct OrderResponse {
    minute: u8,
    score: ScoreConditionCode,
    off: Option<Uuid>,
    on: Option<Uuid>,
    tactic: Option<TacticCode>,
}

impl From<&SubstitutionOrder> for OrderResponse {
    fn from(order: &SubstitutionOrder) -> Self {
        Self {
            minute: order.minute,
            score: order.when.into(),
            off: order.swap.map(|swap| swap.off.as_uuid()),
            on: order.swap.map(|swap| swap.on.as_uuid()),
            tactic: order.tactic.map(TacticCode::from),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct LineupRequest {
    #[schema(value_type = FormationCode)]
    formation: String,
    #[schema(value_type = TacticCode)]
    tactic: String,
    #[schema(min_items = 11, max_items = 11)]
    starters: Vec<Uuid>,
    #[serde(default)]
    #[schema(max_items = 7)]
    bench: Vec<Uuid>,
    #[schema(minimum = 30, maximum = 80)]
    fatigue_threshold: Option<u8>,
    #[serde(default)]
    #[schema(max_items = 5)]
    orders: Vec<OrderRequest>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct LineupResponse {
    formation: FormationCode,
    tactic: TacticCode,
    starters: Vec<Uuid>,
    bench: Vec<Uuid>,
    fatigue_threshold: u8,
    orders: Vec<OrderResponse>,
    saved: bool,
    locked: bool,
}

impl From<Lineup> for LineupResponse {
    fn from(lineup: Lineup) -> Self {
        let plan = lineup.plan;
        Self {
            formation: plan.formation.into(),
            tactic: plan.tactic.into(),
            starters: plan
                .starters
                .iter()
                .map(|player| player.as_uuid())
                .collect(),
            bench: plan.bench.iter().map(|player| player.as_uuid()).collect(),
            fatigue_threshold: plan.fatigue_threshold,
            orders: plan.orders.iter().map(OrderResponse::from).collect(),
            saved: lineup.saved,
            locked: lineup.locked,
        }
    }
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/clubs/{club_id}/lineup",
    operation_id = "get_lineup",
    tag = "lineups",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    responses(
        (status = OK, description = "The saved lineup, or the AI suggestion when nothing was saved; starters follow the formation slots", body = LineupResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach sees it, except during the preparation week", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "lineup_unavailable", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<LineupResponse>, AppError> {
    let lineup = lineups::get(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&club_id)?,
        state.clock.now(),
    )
    .await?;
    Ok(Json(lineup.into()))
}

#[utoipa::path(
    put,
    path = "/leagues/{id}/clubs/{club_id}/lineup",
    operation_id = "save_lineup",
    tag = "lineups",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    request_body = LineupRequest,
    responses(
        (status = OK, description = "The lineup is saved and used in the next matches; unavailable starters are replaced by the best fit of the position. Up to 5 orders run at their minute when the score matches: a swap of a lineup player for a bench player (dropped when either is unavailable at kickoff) and a tactic change", body = LineupResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "lineup_locked (from 19:00 until the match is played), league_in_setup", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_formation, invalid_tactic, invalid_lineup, invalid_fatigue_threshold, invalid_orders, player_not_in_club, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn save(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
    JsonBody(body): JsonBody<LineupRequest>,
) -> Result<Json<LineupResponse>, AppError> {
    let lineup = lineups::save(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&club_id)?,
        LineupInput {
            formation: body.formation,
            tactic: body.tactic,
            starters: body.starters,
            bench: body.bench,
            fatigue_threshold: body.fatigue_threshold,
            orders: body
                .orders
                .into_iter()
                .map(|order| OrderInput {
                    minute: order.minute,
                    score: order.score,
                    off: order.off,
                    on: order.on,
                    tactic: order.tactic,
                })
                .collect(),
        },
        state.clock.now(),
    )
    .await?;
    Ok(Json(lineup.into()))
}
