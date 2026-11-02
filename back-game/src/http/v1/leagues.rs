use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    domain::league::{ClubMode, LeagueCode, LeagueName},
    error::AppError,
    http::session::{Authenticated, JsonBody},
    services::leagues::{self, Club, League},
    state::AppState,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateLeagueRequest {
    name: String,
    mode: String,
    source_league: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct JoinLeagueRequest {
    code: String,
}

#[derive(Serialize)]
pub(super) struct LeagueResponse {
    id: Uuid,
    code: String,
    name: String,
    mode: &'static str,
    source_league: String,
    is_owner: bool,
    members: i64,
}

impl From<League> for LeagueResponse {
    fn from(league: League) -> Self {
        Self {
            id: league.id,
            code: league.code.as_str().to_owned(),
            name: league.name,
            mode: league.mode.as_str(),
            source_league: league.source_league,
            is_owner: league.is_owner,
            members: league.members,
        }
    }
}

#[derive(Serialize)]
pub(super) struct LeagueListResponse {
    leagues: Vec<LeagueResponse>,
}

pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
) -> Result<Json<LeagueListResponse>, AppError> {
    let leagues = leagues::list(&state.db, &user).await?;
    Ok(Json(LeagueListResponse {
        leagues: leagues.into_iter().map(LeagueResponse::from).collect(),
    }))
}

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

pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(id): Path<String>,
) -> Result<Json<LeagueResponse>, AppError> {
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound)?;
    let league = leagues::find(&state.db, &user, id).await?;
    Ok(Json(league.into()))
}

pub(super) async fn join(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    JsonBody(body): JsonBody<JoinLeagueRequest>,
) -> Result<Json<LeagueResponse>, AppError> {
    let code = LeagueCode::parse(&body.code)?;
    let league = leagues::join(&state.db, &user, &code).await?;
    Ok(Json(league.into()))
}

#[derive(Serialize)]
pub(super) struct ClubResponse {
    id: Uuid,
    name: String,
    division: i16,
    coach: Option<String>,
    players: usize,
    strength: f64,
}

impl From<Club> for ClubResponse {
    fn from(club: Club) -> Self {
        Self {
            id: club.id,
            name: club.name,
            division: club.division,
            coach: club.coach,
            players: club.players,
            strength: club.strength,
        }
    }
}

#[derive(Serialize)]
pub(super) struct ClubListResponse {
    clubs: Vec<ClubResponse>,
}

pub(super) async fn clubs(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(id): Path<String>,
) -> Result<Json<ClubListResponse>, AppError> {
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound)?;
    let clubs = leagues::clubs(&state.db, &user, id).await?;
    Ok(Json(ClubListResponse {
        clubs: clubs.into_iter().map(ClubResponse::from).collect(),
    }))
}
