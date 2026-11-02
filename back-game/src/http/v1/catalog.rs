use axum::{Json, extract::State};
use serde::Serialize;

use crate::{
    error::AppError,
    http::session::Authenticated,
    services::catalog::{self, AvailableLeague},
    state::AppState,
};

#[derive(Serialize)]
pub(super) struct SourceLeagueResponse {
    name: &'static str,
    second_division: &'static str,
    third_division: Option<&'static str>,
    clubs: usize,
    available: bool,
}

impl From<AvailableLeague> for SourceLeagueResponse {
    fn from(league: AvailableLeague) -> Self {
        Self {
            name: league.pyramid.first,
            second_division: league.pyramid.second,
            third_division: league.pyramid.third,
            clubs: league.clubs,
            available: league.available,
        }
    }
}

#[derive(Serialize)]
pub(super) struct SourceLeagueListResponse {
    leagues: Vec<SourceLeagueResponse>,
}

pub(super) async fn leagues(
    State(state): State<AppState>,
    Authenticated(_user): Authenticated,
) -> Result<Json<SourceLeagueListResponse>, AppError> {
    let leagues = catalog::available_leagues(&state.db).await?;
    Ok(Json(SourceLeagueListResponse {
        leagues: leagues
            .into_iter()
            .map(SourceLeagueResponse::from)
            .collect(),
    }))
}
