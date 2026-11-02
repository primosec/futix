use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::path_id;
use crate::{
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::clubs::{self, Club, Division, TeamRef},
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AddClubRequest {
    #[schema(minimum = 1, maximum = 2)]
    division: i64,
    #[schema(min_length = 1, max_length = 80)]
    league: String,
    #[schema(min_length = 1, max_length = 80)]
    team: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReplaceClubRequest {
    #[schema(min_length = 1, max_length = 80)]
    league: String,
    #[schema(min_length = 1, max_length = 80)]
    team: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ClubResponse {
    id: Uuid,
    name: String,
    #[schema(minimum = 1, maximum = 2)]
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

#[derive(Serialize, ToSchema)]
pub(super) struct ClubListResponse {
    clubs: Vec<ClubResponse>,
}

fn team(league: &str, team: &str) -> Result<TeamRef, AppError> {
    TeamRef::parse(league, team).ok_or(AppError::Unprocessable("invalid_team"))
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/clubs",
    operation_id = "list_clubs",
    tag = "clubs",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "Clubs by division, strongest first", body = ClubListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
) -> Result<Json<ClubListResponse>, AppError> {
    let clubs = clubs::list(&state.db, &user, path_id(&league_id)?).await?;
    Ok(Json(ClubListResponse {
        clubs: clubs.into_iter().map(ClubResponse::from).collect(),
    }))
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/clubs/{club_id}",
    operation_id = "get_club",
    tag = "clubs",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    responses(
        (status = OK, description = "The club", body = ClubResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<ClubResponse>, AppError> {
    let club = clubs::club(&state.db, &user, path_id(&league_id)?, path_id(&club_id)?).await?;
    Ok(Json(club.into()))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/clubs",
    operation_id = "add_club",
    tag = "clubs",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    request_body = AddClubRequest,
    responses(
        (status = CREATED, description = "A catalog team joins a short division", body = ClubResponse,
            headers(("location" = String, description = "Path of the new club"))),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the league owner", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "league_not_in_setup, club_already_in_league, club_name_taken, division_full", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_division, invalid_team, unknown_team, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn add(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
    JsonBody(body): JsonBody<AddClubRequest>,
) -> Result<Response, AppError> {
    let league_id = path_id(&league_id)?;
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

#[utoipa::path(
    put,
    path = "/leagues/{id}/clubs/{club_id}",
    operation_id = "replace_club",
    tag = "clubs",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    request_body = ReplaceClubRequest,
    responses(
        (status = OK, description = "The club now comes from another catalog team", body = ClubResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the league owner", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "league_not_in_setup, club_has_coach, club_already_in_league, club_name_taken", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_team, unknown_team, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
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
        path_id(&league_id)?,
        path_id(&club_id)?,
        &source,
    )
    .await?;
    Ok(Json(club.into()))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/clubs/{club_id}/claim",
    operation_id = "claim_club",
    tag = "clubs",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    responses(
        (status = OK, description = "The signed in member now coaches the club. A coach who already has a club can only switch during the preparation after a season, and the old club goes to the AI", body = ClubResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "club_taken, already_has_club", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn claim(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<ClubResponse>, AppError> {
    let club = clubs::claim(&state.db, &user, path_id(&league_id)?, path_id(&club_id)?).await?;
    Ok(Json(club.into()))
}
