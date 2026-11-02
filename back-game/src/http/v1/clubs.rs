use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    error::AppError,
    http::session::{Authenticated, JsonBody},
    services::clubs::{self, Club, Division, TeamRef},
    state::AppState,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddClubRequest {
    division: i64,
    league: String,
    team: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReplaceClubRequest {
    league: String,
    team: String,
}

#[derive(Serialize)]
pub(super) struct ClubResponse {
    id: Uuid,
    name: String,
    division: i16,
    source_league: Option<String>,
    coach: Option<String>,
    is_mine: bool,
    players: usize,
    strength: f64,
}

impl From<Club> for ClubResponse {
    fn from(club: Club) -> Self {
        Self {
            id: club.id,
            name: club.name,
            division: club.division,
            source_league: club.source_league,
            coach: club.coach,
            is_mine: club.is_mine,
            players: club.players,
            strength: club.strength,
        }
    }
}

#[derive(Serialize)]
pub(super) struct ClubListResponse {
    clubs: Vec<ClubResponse>,
}

fn uuid(raw: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(raw).map_err(|_| AppError::NotFound)
}

fn team(league: &str, team: &str) -> Result<TeamRef, AppError> {
    TeamRef::parse(league, team).ok_or(AppError::Unprocessable("invalid_team"))
}

pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
) -> Result<Json<ClubListResponse>, AppError> {
    let clubs = clubs::list(&state.db, &user, uuid(&league_id)?).await?;
    Ok(Json(ClubListResponse {
        clubs: clubs.into_iter().map(ClubResponse::from).collect(),
    }))
}

pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<ClubResponse>, AppError> {
    let club = clubs::club(&state.db, &user, uuid(&league_id)?, uuid(&club_id)?).await?;
    Ok(Json(club.into()))
}

pub(super) async fn add(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
    JsonBody(body): JsonBody<AddClubRequest>,
) -> Result<Response, AppError> {
    let league_id = uuid(&league_id)?;
    let division =
        Division::parse(body.division).ok_or(AppError::Unprocessable("invalid_division"))?;
    let source = team(&body.league, &body.team)?;
    let club = clubs::add(&state.db, &user, league_id, division, &source).await?;
    let location = HeaderValue::from_str(&format!("/v1/leagues/{league_id}/clubs/{}", club.id))
        .map_err(|error| AppError::Internal(error.into()))?;
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(ClubResponse::from(club)),
    )
        .into_response())
}

pub(super) async fn replace(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
    JsonBody(body): JsonBody<ReplaceClubRequest>,
) -> Result<Json<ClubResponse>, AppError> {
    let source = team(&body.league, &body.team)?;
    let club = clubs::replace(
        &state.db,
        &user,
        uuid(&league_id)?,
        uuid(&club_id)?,
        &source,
    )
    .await?;
    Ok(Json(club.into()))
}

pub(super) async fn claim(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<ClubResponse>, AppError> {
    let club = clubs::claim(&state.db, &user, uuid(&league_id)?, uuid(&club_id)?).await?;
    Ok(Json(club.into()))
}
