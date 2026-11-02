use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{path_id, types::CompetitionName};
use crate::{
    error::{AppError, Problem},
    http::session::{Authenticated, QueryParams},
    services::{
        clubs::Division,
        seasons::{self, Match, MatchClub, Schedule, Season, Standings},
    },
    state::AppState,
};

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct MatchQuery {
    #[param(value_type = Option<i16>, minimum = 1)]
    season: Option<String>,
    #[param(value_type = Option<i16>, minimum = 1, maximum = 2)]
    division: Option<String>,
    #[param(value_type = Option<Uuid>)]
    club_id: Option<String>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct StandingsQuery {
    #[param(value_type = Option<i16>, minimum = 1)]
    season: Option<String>,
}

fn season_number(raw: Option<&str>) -> Result<Option<i16>, AppError> {
    raw.map(|raw| {
        raw.parse::<i16>()
            .ok()
            .filter(|number| *number >= 1)
            .ok_or(AppError::Unprocessable("invalid_season"))
    })
    .transpose()
}

#[derive(Serialize, ToSchema)]
pub(super) struct SeasonResponse {
    number: i16,
    starts_on: NaiveDate,
}

#[derive(Serialize, ToSchema)]
pub(super) struct MatchClubResponse {
    id: Uuid,
    name: String,
}

impl From<MatchClub> for MatchClubResponse {
    fn from(club: MatchClub) -> Self {
        Self {
            id: club.id,
            name: club.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct MatchResponse {
    id: Uuid,
    competition: CompetitionName,
    #[schema(minimum = 1, maximum = 2)]
    division: i16,
    round: i16,
    slot: i16,
    kickoff_at: DateTime<Utc>,
    home: Option<MatchClubResponse>,
    away: Option<MatchClubResponse>,
    score: Option<ScoreResponse>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ScoreResponse {
    home_goals: i16,
    away_goals: i16,
    home_penalties: Option<i16>,
    away_penalties: Option<i16>,
    played_at: DateTime<Utc>,
}

impl From<Match> for MatchResponse {
    fn from(game: Match) -> Self {
        Self {
            id: game.id,
            competition: game.competition.into(),
            division: game.division,
            round: game.round,
            slot: game.slot,
            kickoff_at: game.kickoff_at,
            home: game.home.map(MatchClubResponse::from),
            away: game.away.map(MatchClubResponse::from),
            score: game.score.map(|score| ScoreResponse {
                home_goals: score.home_goals,
                away_goals: score.away_goals,
                home_penalties: score.home_penalties,
                away_penalties: score.away_penalties,
                played_at: score.played_at,
            }),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct ScheduleResponse {
    season: Option<SeasonResponse>,
    matches: Vec<MatchResponse>,
}

impl From<Schedule> for ScheduleResponse {
    fn from(schedule: Schedule) -> Self {
        Self {
            season: schedule.season.map(SeasonResponse::from),
            matches: schedule
                .matches
                .into_iter()
                .map(MatchResponse::from)
                .collect(),
        }
    }
}

impl From<Season> for SeasonResponse {
    fn from(season: Season) -> Self {
        Self {
            number: season.number,
            starts_on: season.starts_on,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct StandingResponse {
    position: usize,
    club: MatchClubResponse,
    played: u32,
    won: u32,
    drawn: u32,
    lost: u32,
    goals_for: u32,
    goals_against: u32,
    goal_difference: i64,
    points: u32,
}

#[derive(Serialize, ToSchema)]
pub(super) struct DivisionStandingsResponse {
    #[schema(minimum = 1, maximum = 2)]
    division: i16,
    rows: Vec<StandingResponse>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct StandingsResponse {
    season: Option<SeasonResponse>,
    divisions: Vec<DivisionStandingsResponse>,
}

impl From<Standings> for StandingsResponse {
    fn from(standings: Standings) -> Self {
        Self {
            season: standings.season.map(SeasonResponse::from),
            divisions: standings
                .divisions
                .into_iter()
                .map(|division| DivisionStandingsResponse {
                    division: division.division,
                    rows: division
                        .rows
                        .into_iter()
                        .zip(1..)
                        .map(|(row, position)| StandingResponse {
                            position,
                            club: MatchClubResponse {
                                id: row.club_id,
                                name: row.name,
                            },
                            played: row.standing.played(),
                            won: row.standing.won,
                            drawn: row.standing.drawn,
                            lost: row.standing.lost,
                            goals_for: row.standing.goals_for,
                            goals_against: row.standing.goals_against,
                            goal_difference: row.standing.goal_difference(),
                            points: row.standing.points(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/standings",
    operation_id = "list_standings",
    tag = "matches",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id"), StandingsQuery),
    responses(
        (status = OK, description = "League tables of both divisions, ranked by points, wins, goal difference, goals scored, head to head between two clubs and the draw made when the season was scheduled. The current season unless another season number is given", body = StandingsResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_season", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn standings(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
    QueryParams(query): QueryParams<StandingsQuery>,
) -> Result<Json<StandingsResponse>, AppError> {
    let season = season_number(query.season.as_deref())?;
    let standings = seasons::standings(&state.db, &user, path_id(&league_id)?, season).await?;
    Ok(Json(standings.into()))
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/matches",
    operation_id = "list_matches",
    tag = "matches",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id"), MatchQuery),
    responses(
        (status = OK, description = "Matches of the current season, or of the season number given, by kickoff; cup matches have no clubs until the first half ends. Empty with no season while the league is being set up", body = ScheduleResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_season, invalid_division, invalid_club", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
    QueryParams(query): QueryParams<MatchQuery>,
) -> Result<Json<ScheduleResponse>, AppError> {
    let season = season_number(query.season.as_deref())?;
    let division = query
        .division
        .as_deref()
        .map(|raw| {
            raw.parse::<i64>()
                .ok()
                .and_then(Division::parse)
                .ok_or(AppError::Unprocessable("invalid_division"))
        })
        .transpose()?;
    let club_id = query
        .club_id
        .as_deref()
        .map(|raw| Uuid::parse_str(raw).map_err(|_| AppError::Unprocessable("invalid_club")))
        .transpose()?;
    let schedule = seasons::schedule(
        &state.db,
        &user,
        path_id(&league_id)?,
        season,
        division,
        club_id,
    )
    .await?;
    Ok(Json(schedule.into()))
}
