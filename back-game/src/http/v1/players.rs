use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{path_id, types::PositionCode};
use crate::{
    domain::{attributes::Attributes, roster::RosterPlayer},
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::players,
    state::AppState,
};

const MAX_RELEASED: usize = 40;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReleaseRequest {
    #[schema(min_items = 1, max_items = 40)]
    players: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct RatingsResponse {
    velocidade: u8,
    finalizacao: u8,
    passe: u8,
    drible: u8,
    defesa: u8,
    fisico: u8,
    goleiro: u8,
}

impl From<&Attributes> for RatingsResponse {
    fn from(attributes: &Attributes) -> Self {
        Self {
            velocidade: attributes.velocidade.value(),
            finalizacao: attributes.finalizacao.value(),
            passe: attributes.passe.value(),
            drible: attributes.drible.value(),
            defesa: attributes.defesa.value(),
            fisico: attributes.fisico.value(),
            goleiro: attributes.goleiro.value(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct PlayerResponse {
    id: Uuid,
    name: String,
    age: u8,
    primary_position: PositionCode,
    alternative_positions: Vec<PositionCode>,
    overall: u8,
    ratings: RatingsResponse,
    #[schema(maximum = 100)]
    condition: u8,
    injured_for: u8,
    academy: bool,
}

impl From<RosterPlayer> for PlayerResponse {
    fn from(entry: RosterPlayer) -> Self {
        let player = &entry.squad.player;
        let attributes = player.attributes();
        Self {
            id: entry.squad.id.as_uuid(),
            name: player.name().to_owned(),
            age: player.age(),
            primary_position: player.positions().primary().into(),
            alternative_positions: player
                .positions()
                .alternatives()
                .iter()
                .copied()
                .map(PositionCode::from)
                .collect(),
            overall: player.overall().value(),
            ratings: RatingsResponse::from(attributes),
            condition: entry.squad.condition.value(),
            injured_for: entry.injured_for,
            academy: entry.progress.is_academy(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct PlayerListResponse {
    players: Vec<PlayerResponse>,
}

impl From<Vec<RosterPlayer>> for PlayerListResponse {
    fn from(players: Vec<RosterPlayer>) -> Self {
        Self {
            players: players.into_iter().map(PlayerResponse::from).collect(),
        }
    }
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/clubs/{club_id}/players",
    operation_id = "list_players",
    tag = "players",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    responses(
        (status = OK, description = "The squad by position, best first", body = PlayerListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<PlayerListResponse>, AppError> {
    let squad = players::squad(&state.db, &user, path_id(&league_id)?, path_id(&club_id)?).await?;
    Ok(Json(squad.into()))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/clubs/{club_id}/release",
    operation_id = "release_players",
    tag = "players",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    request_body = ReleaseRequest,
    responses(
        (status = OK, description = "The players left for the auction queue; the remaining squad", body = PlayerListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "league_in_setup, squad_too_small, last_at_position, player_on_sale", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_players, player_not_in_club, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn release(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
    JsonBody(body): JsonBody<ReleaseRequest>,
) -> Result<Json<PlayerListResponse>, AppError> {
    let unique: BTreeSet<Uuid> = body.players.iter().copied().collect();
    if body.players.is_empty()
        || body.players.len() > MAX_RELEASED
        || unique.len() != body.players.len()
    {
        return Err(AppError::Unprocessable("invalid_players"));
    }
    let squad = players::release(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&club_id)?,
        &body.players,
    )
    .await?;
    Ok(Json(squad.into()))
}
