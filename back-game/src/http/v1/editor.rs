use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{
    path_id,
    players::{CardDetailsResponse, FootName, RatingsResponse},
    types::PositionCode,
};
use crate::{
    domain::{
        attributes::Attributes,
        card::{self, Card, CardError, DETAILED, GOALKEEPING},
        player::Positions,
        position::Position,
        rating::Rating,
    },
    error::{AppError, Problem},
    http::session::{Administrator, JsonBody, QueryParams},
    services::editor::{
        self, DEFAULT_PAGE, Draft, EditorPlayer, MAX_OFFSET, MAX_PAGE, SearchFilter, Summary,
    },
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RatingsRequest {
    #[schema(minimum = 1, maximum = 99)]
    velocidade: u8,
    #[schema(minimum = 1, maximum = 99)]
    finalizacao: u8,
    #[schema(minimum = 1, maximum = 99)]
    passe: u8,
    #[schema(minimum = 1, maximum = 99)]
    drible: u8,
    #[schema(minimum = 1, maximum = 99)]
    defesa: u8,
    #[schema(minimum = 1, maximum = 99)]
    fisico: u8,
    #[schema(minimum = 1, maximum = 99)]
    goleiro: u8,
}

impl TryFrom<RatingsRequest> for Attributes {
    type Error = AppError;

    fn try_from(ratings: RatingsRequest) -> Result<Self, Self::Error> {
        let rating =
            |value: u8| Rating::new(value).map_err(|_| AppError::Unprocessable("invalid_rating"));
        Ok(Self {
            velocidade: rating(ratings.velocidade)?,
            finalizacao: rating(ratings.finalizacao)?,
            passe: rating(ratings.passe)?,
            drible: rating(ratings.drible)?,
            defesa: rating(ratings.defesa)?,
            fisico: rating(ratings.fisico)?,
            goleiro: rating(ratings.goleiro)?,
        })
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CardAttributeRequest {
    name: String,
    #[schema(minimum = 1, maximum = 99)]
    value: u8,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CardDetailsRequest {
    #[schema(min_items = 29, max_items = 29)]
    attributes: Vec<CardAttributeRequest>,
    #[serde(default)]
    #[schema(max_items = 5)]
    goalkeeping: Vec<CardAttributeRequest>,
    #[schema(minimum = 1, maximum = 5)]
    weak_foot: u8,
    #[schema(minimum = 1, maximum = 5)]
    skill_moves: u8,
    preferred_foot: FootName,
    #[schema(minimum = 140, maximum = 230)]
    height_cm: u16,
    #[schema(minimum = 40, maximum = 150)]
    weight_kg: u16,
    #[serde(default)]
    #[schema(max_items = 20)]
    play_styles: Vec<String>,
}

impl TryFrom<CardDetailsRequest> for Card {
    type Error = AppError;

    fn try_from(details: CardDetailsRequest) -> Result<Self, Self::Error> {
        let named = |values: Vec<CardAttributeRequest>| -> Vec<(String, u8)> {
            values
                .into_iter()
                .map(|value| (value.name, value.value))
                .collect()
        };
        let detailed = card::ordered(&DETAILED, &named(details.attributes))
            .ok_or(AppError::from(CardError::Detailed))?;
        let goalkeeping = if details.goalkeeping.is_empty() {
            None
        } else {
            Some(
                card::ordered(&GOALKEEPING, &named(details.goalkeeping))
                    .ok_or(AppError::from(CardError::Goalkeeping))?,
            )
        };
        Ok(Self {
            detailed,
            goalkeeping,
            weak_foot: details.weak_foot,
            skill_moves: details.skill_moves,
            preferred_foot: details.preferred_foot.into(),
            height_cm: details.height_cm,
            weight_kg: details.weight_kg,
            play_styles: details.play_styles,
        })
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct EditorPlayerRequest {
    #[schema(min_length = 1, max_length = 80)]
    name: String,
    #[schema(minimum = 15, maximum = 50)]
    age: u8,
    primary_position: PositionCode,
    #[serde(default)]
    #[schema(max_items = 11)]
    alternative_positions: Vec<PositionCode>,
    ratings: RatingsRequest,
    #[schema(min_length = 1, max_length = 60)]
    nation: String,
    #[schema(min_length = 1, max_length = 60)]
    league: String,
    #[schema(min_length = 1, max_length = 60)]
    team: String,
    #[schema(minimum = 1, maximum = 99)]
    ceiling: Option<u8>,
    details: Option<CardDetailsRequest>,
}

impl TryFrom<EditorPlayerRequest> for Draft {
    type Error = AppError;

    fn try_from(request: EditorPlayerRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            name: request.name,
            age: request.age,
            positions: Positions::new(
                request.primary_position.into(),
                request
                    .alternative_positions
                    .into_iter()
                    .map(Position::from),
            ),
            attributes: request.ratings.try_into()?,
            nation: request.nation,
            league: request.league,
            team: request.team,
            ceiling: request.ceiling,
            card: request.details.map(Card::try_from).transpose()?,
        })
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct EditorPlayerResponse {
    id: Uuid,
    ea_id: Option<i32>,
    created: bool,
    name: String,
    age: u8,
    primary_position: PositionCode,
    alternative_positions: Vec<PositionCode>,
    overall: u8,
    ratings: RatingsResponse,
    ea_overall: Option<i16>,
    nation: String,
    league: String,
    team: String,
    ceiling: Option<u8>,
    details: Option<CardDetailsResponse>,
    edited_at: Option<DateTime<Utc>>,
    leagues: i64,
}

impl From<EditorPlayer> for EditorPlayerResponse {
    fn from(entry: EditorPlayer) -> Self {
        let player = &entry.player;
        Self {
            id: entry.id,
            ea_id: entry.ea_id,
            created: entry.ea_id.is_none(),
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
            ea_overall: entry.ea_overall,
            nation: entry.nation,
            league: entry.league,
            team: entry.team,
            ceiling: entry.ceiling,
            details: entry.card.map(CardDetailsResponse::from),
            edited_at: entry.edited_at,
            leagues: entry.leagues,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct EditorSummaryResponse {
    id: Uuid,
    name: String,
    age: u8,
    primary_position: PositionCode,
    overall: u8,
    nation: String,
    league: String,
    team: String,
    created: bool,
    edited: bool,
}

impl From<Summary> for EditorSummaryResponse {
    fn from(summary: Summary) -> Self {
        Self {
            id: summary.id,
            name: summary.name,
            age: summary.age,
            primary_position: summary.primary_position.into(),
            overall: summary.overall,
            nation: summary.nation,
            league: summary.league,
            team: summary.team,
            created: summary.created,
            edited: summary.edited,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct EditorSearchResponse {
    total: i64,
    players: Vec<EditorSummaryResponse>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct EditorSearchQuery {
    name: Option<String>,
    league: Option<String>,
    team: Option<String>,
    #[param(value_type = Option<i64>, minimum = 1, maximum = 100)]
    limit: Option<String>,
    #[param(value_type = Option<i64>, minimum = 0, maximum = 100_000)]
    offset: Option<String>,
}

fn bounded(
    raw: Option<&str>,
    default: i64,
    range: std::ops::RangeInclusive<i64>,
    code: &'static str,
) -> Result<i64, AppError> {
    raw.map_or(Ok(default), |raw| {
        raw.parse::<i64>()
            .ok()
            .filter(|value| range.contains(value))
            .ok_or(AppError::Unprocessable(code))
    })
}

fn filled(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|value| !value.is_empty())
}

#[utoipa::path(
    get,
    path = "/editor/players",
    operation_id = "search_catalog_players",
    tag = "editor",
    security(("session" = [])),
    params(EditorSearchQuery),
    responses(
        (status = OK, description = "Catalog players by name, with the total that match; the name matches any part, ignoring case, and league and team match exactly", body = EditorSearchResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only administrators use the editor", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_limit, invalid_offset", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn search(
    State(state): State<AppState>,
    Administrator(user): Administrator,
    QueryParams(query): QueryParams<EditorSearchQuery>,
) -> Result<Json<EditorSearchResponse>, AppError> {
    let filter = SearchFilter {
        name: filled(query.name.as_deref()),
        league: filled(query.league.as_deref()),
        team: filled(query.team.as_deref()),
        limit: bounded(
            query.limit.as_deref(),
            DEFAULT_PAGE,
            1..=MAX_PAGE,
            "invalid_limit",
        )?,
        offset: bounded(query.offset.as_deref(), 0, 0..=MAX_OFFSET, "invalid_offset")?,
    };
    let found = editor::search(&state.db, &user, filter).await?;
    Ok(Json(EditorSearchResponse {
        total: found.total,
        players: found
            .players
            .into_iter()
            .map(EditorSummaryResponse::from)
            .collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/editor/players",
    operation_id = "create_catalog_player",
    tag = "editor",
    security(("session" = [])),
    request_body = EditorPlayerRequest,
    responses(
        (status = CREATED, description = "The player created in the catalog, without an EA id; the overall comes from the attributes and the position. Leagues created from now on can use it", body = EditorPlayerResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only administrators use the editor", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_name, invalid_age, invalid_rating, invalid_nation, invalid_league, invalid_team, invalid_ceiling, invalid_detailed_attributes, invalid_goalkeeping_attributes, invalid_weak_foot, invalid_skill_moves, invalid_height, invalid_weight, invalid_play_styles, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    Administrator(user): Administrator,
    JsonBody(body): JsonBody<EditorPlayerRequest>,
) -> Result<(StatusCode, Json<EditorPlayerResponse>), AppError> {
    let draft = Draft::try_from(body)?;
    let created = editor::create(&state.db, &user, draft, state.clock.now()).await?;
    Ok((StatusCode::CREATED, Json(created.into())))
}

#[utoipa::path(
    get,
    path = "/editor/players/{player_id}",
    operation_id = "get_catalog_player",
    tag = "editor",
    security(("session" = [])),
    params(("player_id" = Uuid, Path, description = "Catalog player id")),
    responses(
        (status = OK, description = "Everything the editor changes, the ceiling included, and how many leagues already have a copy of the player", body = EditorPlayerResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only administrators use the editor", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Administrator(user): Administrator,
    Path(player_id): Path<String>,
) -> Result<Json<EditorPlayerResponse>, AppError> {
    let found = editor::find(&state.db, &user, path_id(&player_id)?).await?;
    Ok(Json(found.into()))
}

#[utoipa::path(
    put,
    path = "/editor/players/{player_id}",
    operation_id = "update_catalog_player",
    tag = "editor",
    security(("session" = [])),
    params(("player_id" = Uuid, Path, description = "Catalog player id")),
    request_body = EditorPlayerRequest,
    responses(
        (status = OK, description = "The player after the change. Imported players keep their EA id and EA overall, and a new import no longer overwrites them. Leagues that already have a copy keep their own", body = EditorPlayerResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only administrators use the editor", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_name, invalid_age, invalid_rating, invalid_nation, invalid_league, invalid_team, invalid_ceiling, invalid_detailed_attributes, invalid_goalkeeping_attributes, invalid_weak_foot, invalid_skill_moves, invalid_height, invalid_weight, invalid_play_styles, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn update(
    State(state): State<AppState>,
    Administrator(user): Administrator,
    Path(player_id): Path<String>,
    JsonBody(body): JsonBody<EditorPlayerRequest>,
) -> Result<Json<EditorPlayerResponse>, AppError> {
    let id = path_id(&player_id)?;
    let draft = Draft::try_from(body)?;
    let updated = editor::update(&state.db, &user, id, draft, state.clock.now()).await?;
    Ok(Json(updated.into()))
}

#[utoipa::path(
    delete,
    path = "/editor/players/{player_id}",
    operation_id = "delete_catalog_player",
    tag = "editor",
    security(("session" = [])),
    params(("player_id" = Uuid, Path, description = "Catalog player id")),
    responses(
        (status = NO_CONTENT, description = "The player created in the editor was removed from the catalog"),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only administrators use the editor", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "imported_player: players from the EA base are edited, not removed; player_in_use: a league already has a copy", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn delete(
    State(state): State<AppState>,
    Administrator(user): Administrator,
    Path(player_id): Path<String>,
) -> Result<StatusCode, AppError> {
    editor::delete(&state.db, &user, path_id(&player_id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}
