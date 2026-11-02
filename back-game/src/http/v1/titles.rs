use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{path_id, types::CompetitionName};
use crate::{
    error::{AppError, Problem},
    http::session::Authenticated,
    services::titles::{self, Coach, Title, Trophy},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub(super) struct TitleClubResponse {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TitleCoachResponse {
    id: Uuid,
    name: String,
}

impl From<Coach> for TitleCoachResponse {
    fn from(coach: Coach) -> Self {
        Self {
            id: coach.id,
            name: coach.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct TitleResponse {
    season: i16,
    competition: CompetitionName,
    #[schema(minimum = 1, maximum = 2)]
    division: i16,
    club: TitleClubResponse,
    coach: Option<TitleCoachResponse>,
}

impl From<Title> for TitleResponse {
    fn from(title: Title) -> Self {
        Self {
            season: title.season,
            competition: title.competition.into(),
            division: title.division,
            club: TitleClubResponse {
                id: title.club_id,
                name: title.club_name,
            },
            coach: title.coach.map(TitleCoachResponse::from),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct TitleListResponse {
    titles: Vec<TitleResponse>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TrophyLeagueResponse {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TrophyResponse {
    league: TrophyLeagueResponse,
    season: i16,
    competition: CompetitionName,
    #[schema(minimum = 1, maximum = 2)]
    division: i16,
    club_name: String,
}

impl From<Trophy> for TrophyResponse {
    fn from(trophy: Trophy) -> Self {
        Self {
            league: TrophyLeagueResponse {
                id: trophy.league_id,
                name: trophy.league_name,
            },
            season: trophy.season,
            competition: trophy.competition.into(),
            division: trophy.division,
            club_name: trophy.club_name,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct TrophyListResponse {
    trophies: Vec<TrophyResponse>,
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/titles",
    operation_id = "list_titles",
    tag = "titles",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "Champions of every finished season, newest first: both divisions and the cup, with the coach of the club when the title was won", body = TitleListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
) -> Result<Json<TitleListResponse>, AppError> {
    let titles = titles::of_league(&state.db, &user, path_id(&league_id)?).await?;
    Ok(Json(TitleListResponse {
        titles: titles.into_iter().map(TitleResponse::from).collect(),
    }))
}

#[utoipa::path(
    get,
    path = "/me/trophies",
    operation_id = "list_trophies",
    tag = "titles",
    security(("session" = [])),
    responses(
        (status = OK, description = "Trophy gallery of the signed in coach, newest first, with the club each title was won with", body = TrophyListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn trophies(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
) -> Result<Json<TrophyListResponse>, AppError> {
    let trophies = titles::of_coach(&state.db, &user).await?;
    Ok(Json(TrophyListResponse {
        trophies: trophies.into_iter().map(TrophyResponse::from).collect(),
    }))
}
