use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    path_id,
    types::{ClubModeName, LeagueStatusName},
};
use crate::{
    domain::league::{ClubMode, LeagueCode, LeagueName},
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::{
        leagues::{self, League},
        preparation,
    },
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateLeagueRequest {
    #[schema(min_length = 3, max_length = 40)]
    name: String,
    #[schema(value_type = ClubModeName)]
    mode: String,
    #[schema(example = "Premier League")]
    source_league: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct PreparationPreviewResponse {
    season_starts_on: NaiveDate,
    #[schema(minimum = 1, maximum = 7)]
    preparation_days: i64,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct JoinLeagueRequest {
    #[schema(example = "ABCD-2345")]
    code: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct LeagueResponse {
    id: Uuid,
    code: String,
    name: String,
    mode: ClubModeName,
    source_league: String,
    status: LeagueStatusName,
    preparation_started_at: Option<DateTime<Utc>>,
    season_starts_on: Option<NaiveDate>,
    season_number: Option<i16>,
    is_owner: bool,
    members: i64,
    missing_first: i64,
    missing_second: i64,
}

impl From<League> for LeagueResponse {
    fn from(league: League) -> Self {
        Self {
            id: league.id,
            code: league.code.as_str().to_owned(),
            name: league.name,
            mode: league.mode.into(),
            source_league: league.source_league,
            status: league.status.into(),
            preparation_started_at: league.preparation_started_at,
            season_starts_on: league.season_starts_on,
            season_number: league.season_number,
            is_owner: league.is_owner,
            members: league.members,
            missing_first: league.missing_first,
            missing_second: league.missing_second,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct LeagueListResponse {
    leagues: Vec<LeagueResponse>,
}

#[utoipa::path(
    get,
    path = "/leagues",
    operation_id = "list_leagues",
    tag = "leagues",
    security(("session" = [])),
    responses(
        (status = OK, description = "Leagues of the signed in user", body = LeagueListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
) -> Result<Json<LeagueListResponse>, AppError> {
    let leagues = leagues::list(&state.db, &user).await?;
    Ok(Json(LeagueListResponse {
        leagues: leagues.into_iter().map(LeagueResponse::from).collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/leagues",
    operation_id = "create_league",
    tag = "leagues",
    security(("session" = [])),
    request_body = CreateLeagueRequest,
    responses(
        (status = CREATED, description = "The league is created in setup, with its clubs and squads", body = LeagueResponse,
            headers(("location" = String, description = "Path of the new league"))),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "league_limit: a player owns at most 3 leagues; closing one frees the place", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_league_name, invalid_mode, unsupported_league, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    JsonBody(body): JsonBody<CreateLeagueRequest>,
) -> Result<Response, AppError> {
    let name = LeagueName::parse(&body.name)?;
    let mode = ClubMode::parse(&body.mode)?;
    let league = leagues::create(&state.db, &user, &name, mode, &body.source_league).await?;
    let location = HeaderValue::from_str(&format!("/v1/leagues/{}", league.id))
        .map_err(|error| AppError::Internal(error.into()))?;
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(LeagueResponse::from(league)),
    )
        .into_response())
}

#[utoipa::path(
    get,
    path = "/leagues/{id}",
    operation_id = "get_league",
    tag = "leagues",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "The league", body = LeagueResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found: unknown league or not a member", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(id): Path<String>,
) -> Result<Json<LeagueResponse>, AppError> {
    let league = leagues::find(&state.db, &user, path_id(&id)?).await?;
    Ok(Json(league.into()))
}

#[utoipa::path(
    delete,
    path = "/leagues/{id}",
    operation_id = "delete_league",
    tag = "leagues",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = NO_CONTENT, description = "The owner closed the league: it is deleted with its clubs, players, seasons, matches, market, ledger and titles"),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the owner closes the league", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found: unknown league or not a member", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn close(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    leagues::close(&state.db, &user, path_id(&id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/preparation",
    operation_id = "preparation_preview",
    tag = "leagues",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "When the season would start if the preparation started now: the next Monday, at most 7 days away", body = PreparationPreviewResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "league_not_in_setup", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn preparation_preview(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(id): Path<String>,
) -> Result<Json<PreparationPreviewResponse>, AppError> {
    let preview = preparation::preview(&state.db, &user, path_id(&id)?, state.clock.now()).await?;
    Ok(Json(PreparationPreviewResponse {
        season_starts_on: preview.season_starts_on,
        preparation_days: preview.preparation_days,
    }))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/preparation",
    operation_id = "start_preparation",
    tag = "leagues",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "The preparation week started: clubs without a coach keep their 26 best, and the season fixtures are drawn and scheduled from the next Monday", body = LeagueResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the league owner starts the preparation", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "league_not_in_setup, divisions_incomplete", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn start_preparation(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(id): Path<String>,
) -> Result<Json<LeagueResponse>, AppError> {
    let league = preparation::start(&state.db, &user, path_id(&id)?, state.clock.now()).await?;
    Ok(Json(league.into()))
}

#[utoipa::path(
    post,
    path = "/leagues/join",
    operation_id = "join_league",
    tag = "leagues",
    security(("session" = [])),
    request_body = JoinLeagueRequest,
    responses(
        (status = OK, description = "Joined the league", body = LeagueResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found: no league with this code", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "already_member, league_full", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_code, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn join(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    JsonBody(body): JsonBody<JoinLeagueRequest>,
) -> Result<Json<LeagueResponse>, AppError> {
    let code = LeagueCode::parse(&body.code)?;
    let league = leagues::join(&state.db, &user, &code).await?;
    Ok(Json(league.into()))
}
