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
    domain::{
        attributes::Attributes,
        card::{Card, DETAILED, Foot, GOALKEEPING},
        roster::RosterPlayer,
    },
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::players::{self, PlayerCard},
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

#[derive(Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = Foot)]
pub(super) enum FootName {
    Right,
    Left,
}

impl From<FootName> for Foot {
    fn from(foot: FootName) -> Self {
        match foot {
            FootName::Right => Self::Right,
            FootName::Left => Self::Left,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct CardAttributeResponse {
    name: &'static str,
    value: u8,
}

#[derive(Serialize, ToSchema)]
pub(super) struct CardDetailsResponse {
    attributes: Vec<CardAttributeResponse>,
    goalkeeping: Vec<CardAttributeResponse>,
    #[schema(minimum = 1, maximum = 5)]
    weak_foot: u8,
    #[schema(minimum = 1, maximum = 5)]
    skill_moves: u8,
    preferred_foot: FootName,
    height_cm: u16,
    weight_kg: u16,
    play_styles: Vec<String>,
}

impl From<Card> for CardDetailsResponse {
    fn from(card: Card) -> Self {
        let named = |names: &[&'static str], values: Vec<u8>| {
            names
                .iter()
                .zip(values)
                .map(|(name, value)| CardAttributeResponse { name, value })
                .collect()
        };
        Self {
            attributes: named(&DETAILED, card.detailed),
            goalkeeping: named(&GOALKEEPING, card.goalkeeping.unwrap_or_default()),
            weak_foot: card.weak_foot,
            skill_moves: card.skill_moves,
            preferred_foot: match card.preferred_foot {
                Foot::Right => FootName::Right,
                Foot::Left => FootName::Left,
            },
            height_cm: card.height_cm,
            weight_kg: card.weight_kg,
            play_styles: card.play_styles,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct BaseOriginResponse {
    ea_overall: Option<i16>,
    nation: String,
    league: String,
    team: String,
    details: Option<CardDetailsResponse>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct CardClubResponse {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct SeasonStatsResponse {
    number: i16,
    appearances: i64,
    starts: i64,
    goals: i64,
    assists: i64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct PlayerCardResponse {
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
    retired: bool,
    club: Option<CardClubResponse>,
    base: Option<BaseOriginResponse>,
    season: Option<SeasonStatsResponse>,
}

impl From<PlayerCard> for PlayerCardResponse {
    fn from(card: PlayerCard) -> Self {
        let player = &card.player;
        Self {
            id: card.id,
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
            ratings: RatingsResponse::from(player.attributes()),
            condition: card.condition,
            injured_for: card.injured_for,
            academy: card.academy,
            retired: card.retired,
            club: card.club.map(|club| CardClubResponse {
                id: club.id,
                name: club.name,
            }),
            base: card.base.map(|base| BaseOriginResponse {
                ea_overall: base.ea_overall,
                nation: base.nation,
                league: base.league,
                team: base.team,
                details: base.card.map(CardDetailsResponse::from),
            }),
            season: card.season.map(|season| SeasonStatsResponse {
                number: season.number,
                appearances: season.appearances,
                starts: season.starts,
                goals: season.goals,
                assists: season.assists,
            }),
        }
    }
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/players/{player_id}",
    operation_id = "get_player",
    tag = "players",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("player_id" = Uuid, Path, description = "Player id"),
    ),
    responses(
        (status = OK, description = "The player card: the 7 game attributes, condition, current club, the EA base data with every detailed attribute (players from the base only, as imported; they do not evolve) and the numbers of the current season. The ceiling stays hidden", body = PlayerCardResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, player_id)): Path<(String, String)>,
) -> Result<Json<PlayerCardResponse>, AppError> {
    let card = players::card(&state.db, &user, path_id(&league_id)?, path_id(&player_id)?).await?;
    Ok(Json(card.into()))
}
