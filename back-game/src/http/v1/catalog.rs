use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    error::{AppError, Problem},
    http::session::Authenticated,
    services::catalog::{self, CatalogTeam, SourceLeague},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub(super) struct SourceLeagueResponse {
    name: String,
    second_division: Option<&'static str>,
    third_division: Option<&'static str>,
    clubs: usize,
    missing_first: usize,
    missing_second: usize,
}

impl From<SourceLeague> for SourceLeagueResponse {
    fn from(league: SourceLeague) -> Self {
        Self {
            name: league.name,
            second_division: league.pyramid.map(|pyramid| pyramid.second),
            third_division: league.pyramid.and_then(|pyramid| pyramid.third),
            clubs: league.clubs,
            missing_first: league.missing_first,
            missing_second: league.missing_second,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct SourceLeagueListResponse {
    leagues: Vec<SourceLeagueResponse>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TeamResponse {
    name: String,
    players: usize,
    strength: f64,
}

impl From<CatalogTeam> for TeamResponse {
    fn from(team: CatalogTeam) -> Self {
        Self {
            name: team.name,
            players: team.players,
            strength: team.strength,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct TeamListResponse {
    teams: Vec<TeamResponse>,
}

#[utoipa::path(
    get,
    path = "/catalog/leagues",
    operation_id = "list_catalog_leagues",
    tag = "catalog",
    security(("session" = [])),
    responses(
        (status = OK, description = "Catalog leagues, with how many clubs each division would miss as the source league", body = SourceLeagueListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn leagues(
    State(state): State<AppState>,
    Authenticated(_user): Authenticated,
) -> Result<Json<SourceLeagueListResponse>, AppError> {
    let leagues = catalog::source_leagues(&state.db).await?;
    Ok(Json(SourceLeagueListResponse {
        leagues: leagues
            .into_iter()
            .map(SourceLeagueResponse::from)
            .collect(),
    }))
}

#[utoipa::path(
    get,
    path = "/catalog/leagues/{league}/teams",
    operation_id = "list_catalog_teams",
    tag = "catalog",
    security(("session" = [])),
    params(("league" = String, Path, description = "League name as in the catalog")),
    responses(
        (status = OK, description = "Teams of the league, strongest first", body = TeamListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn teams(
    State(state): State<AppState>,
    Authenticated(_user): Authenticated,
    Path(league): Path<String>,
) -> Result<Json<TeamListResponse>, AppError> {
    let teams = catalog::teams(&state.db, &league).await?;
    if teams.is_empty() {
        return Err(AppError::NotFound);
    }
    Ok(Json(TeamListResponse {
        teams: teams.into_iter().map(TeamResponse::from).collect(),
    }))
}
