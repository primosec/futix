use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    path_id,
    types::{FormationCode, TacticCode},
};
use crate::{
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::lineups::{self, Lineup, LineupInput},
    state::AppState,
};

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
}

#[derive(Serialize, ToSchema)]
pub(super) struct LineupResponse {
    formation: FormationCode,
    tactic: TacticCode,
    starters: Vec<Uuid>,
    bench: Vec<Uuid>,
    fatigue_threshold: u8,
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
        (status = OK, description = "The lineup is saved and used in the next matches; unavailable starters are replaced by the best fit of the position", body = LineupResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "lineup_locked (from 19:00 until the match is played), league_in_setup", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_formation, invalid_tactic, invalid_lineup, invalid_fatigue_threshold, player_not_in_club, invalid_request", body = Problem, content_type = "application/problem+json"),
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
        },
        state.clock.now(),
    )
    .await?;
    Ok(Json(lineup.into()))
}
