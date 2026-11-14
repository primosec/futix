use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{
    path_id,
    types::{CompetitionName, FormationCode, SideName, TacticCode},
};
use crate::{
    domain::{
        economy::Competition,
        engine::{SubstitutionReason, TeamStats},
    },
    error::{AppError, Problem},
    http::session::{Authenticated, QueryParams},
    services::{
        clubs::Division,
        reports::{self, EventKind, MatchDetail, MatchEventView, PlayedLineup, PlayerRef},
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

#[derive(Serialize, ToSchema)]
pub(super) struct TeamStatsResponse {
    goals: u8,
    chances: u8,
    shots_on_target: u8,
    #[schema(maximum = 100)]
    possession_percent: u8,
}

impl From<TeamStats> for TeamStatsResponse {
    fn from(stats: TeamStats) -> Self {
        Self {
            goals: stats.goals,
            chances: stats.chances,
            shots_on_target: stats.shots_on_target,
            possession_percent: stats.possession_percent,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct MatchStatsResponse {
    home: TeamStatsResponse,
    away: TeamStatsResponse,
}

#[derive(Serialize, ToSchema)]
pub(super) struct MatchPlayerResponse {
    id: Uuid,
    name: String,
}

impl From<PlayerRef> for MatchPlayerResponse {
    fn from(player: PlayerRef) -> Self {
        Self {
            id: player.id,
            name: player.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = MatchEventKind)]
pub(super) enum EventKindName {
    Goal,
    Injury,
    Substitution,
    TacticChange,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = SubstitutionReason)]
pub(super) enum ReasonName {
    Injury,
    Order,
    Fatigue,
}

#[derive(Serialize, ToSchema)]
pub(super) struct MatchEventResponse {
    minute: i16,
    side: SideName,
    kind: EventKindName,
    player: Option<MatchPlayerResponse>,
    assist: Option<MatchPlayerResponse>,
    replacement: Option<MatchPlayerResponse>,
    reason: Option<ReasonName>,
    tactic: Option<TacticCode>,
    matches_out: Option<i16>,
}

impl From<MatchEventView> for MatchEventResponse {
    fn from(event: MatchEventView) -> Self {
        let other = event.other.map(MatchPlayerResponse::from);
        let (kind, assist, replacement) = match event.kind {
            EventKind::Goal => (EventKindName::Goal, other, None),
            EventKind::Injury => (EventKindName::Injury, None, None),
            EventKind::Substitution => (EventKindName::Substitution, None, other),
            EventKind::TacticChange => (EventKindName::TacticChange, None, None),
        };
        Self {
            minute: event.minute,
            side: event.side.into(),
            kind,
            player: event.player.map(MatchPlayerResponse::from),
            assist,
            replacement,
            reason: event.reason.map(|reason| match reason {
                SubstitutionReason::Injury => ReasonName::Injury,
                SubstitutionReason::Order => ReasonName::Order,
                SubstitutionReason::Fatigue => ReasonName::Fatigue,
            }),
            tactic: event.tactic.map(TacticCode::from),
            matches_out: event.matches_out,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = PickedBy)]
pub(super) enum PickedByName {
    Coach,
    Ai,
}

#[derive(Serialize, ToSchema)]
pub(super) struct PlayedLineupResponse {
    club_id: Uuid,
    formation: FormationCode,
    tactic: TacticCode,
    starters: Vec<MatchPlayerResponse>,
    bench: Vec<MatchPlayerResponse>,
    picked_by: PickedByName,
}

impl From<PlayedLineup> for PlayedLineupResponse {
    fn from(lineup: PlayedLineup) -> Self {
        Self {
            club_id: lineup.club_id,
            formation: lineup.formation.into(),
            tactic: lineup.tactic.into(),
            starters: lineup
                .starters
                .into_iter()
                .map(MatchPlayerResponse::from)
                .collect(),
            bench: lineup
                .bench
                .into_iter()
                .map(MatchPlayerResponse::from)
                .collect(),
            picked_by: if lineup.by_coach {
                PickedByName::Coach
            } else {
                PickedByName::Ai
            },
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct MatchDetailResponse {
    #[serde(rename = "match")]
    game: MatchResponse,
    stats: Option<MatchStatsResponse>,
    events: Vec<MatchEventResponse>,
    home_lineup: Option<PlayedLineupResponse>,
    away_lineup: Option<PlayedLineupResponse>,
}

impl From<MatchDetail> for MatchDetailResponse {
    fn from(detail: MatchDetail) -> Self {
        Self {
            game: detail.game.into(),
            stats: detail.stats.map(|(home, away)| MatchStatsResponse {
                home: home.into(),
                away: away.into(),
            }),
            events: detail
                .events
                .into_iter()
                .map(MatchEventResponse::from)
                .collect(),
            home_lineup: detail.home_lineup.map(PlayedLineupResponse::from),
            away_lineup: detail.away_lineup.map(PlayedLineupResponse::from),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct LastMatchResponse {
    last_match: Option<MatchDetailResponse>,
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/matches/{match_id}",
    operation_id = "get_match",
    tag = "matches",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("match_id" = Uuid, Path, description = "Match id"),
    ),
    responses(
        (status = OK, description = "A match with, once played, its statistics and events. A side's lineup and its tactic changes are shown only to that club's coach or when this is the club's latest played match", body = MatchDetailResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, match_id)): Path<(String, String)>,
) -> Result<Json<MatchDetailResponse>, AppError> {
    let detail =
        reports::detail(&state.db, &user, path_id(&league_id)?, path_id(&match_id)?).await?;
    Ok(Json(detail.into()))
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/clubs/{club_id}/last-match",
    operation_id = "get_last_match",
    tag = "matches",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
    ),
    responses(
        (status = OK, description = "Study of a rival: the club's latest played match, with its lineup and tactic. Empty before the club plays", body = LastMatchResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn last(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id)): Path<(String, String)>,
) -> Result<Json<LastMatchResponse>, AppError> {
    let detail =
        reports::last_match(&state.db, &user, path_id(&league_id)?, path_id(&club_id)?).await?;
    Ok(Json(LastMatchResponse {
        last_match: detail.map(MatchDetailResponse::from),
    }))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct ScorersQuery {
    #[param(value_type = Option<i16>, minimum = 1)]
    season: Option<String>,
    #[param(value_type = Option<CompetitionName>)]
    competition: Option<String>,
    #[param(value_type = Option<i16>, minimum = 1, maximum = 2)]
    division: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ScorerResponse {
    player: MatchPlayerResponse,
    club: Option<MatchClubResponse>,
    goals: i64,
    assists: i64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ScorersResponse {
    season: Option<SeasonResponse>,
    scorers: Vec<ScorerResponse>,
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/scorers",
    operation_id = "list_scorers",
    tag = "matches",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id"), ScorersQuery),
    responses(
        (status = OK, description = "Top 20 scorers of a competition in the current season, or in the season number given: the league of a division (the first by default) or the cup, with their assists. Counts the matches played since the match reports exist", body = ScorersResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_season, invalid_competition, invalid_division", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn scorers(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
    QueryParams(query): QueryParams<ScorersQuery>,
) -> Result<Json<ScorersResponse>, AppError> {
    let season = season_number(query.season.as_deref())?;
    let competition = match query.competition.as_deref() {
        None | Some("league") => Competition::League,
        Some("cup") => Competition::Cup,
        Some(_) => return Err(AppError::Unprocessable("invalid_competition")),
    };
    let division = query
        .division
        .as_deref()
        .map(|raw| {
            raw.parse::<i64>()
                .ok()
                .and_then(Division::parse)
                .ok_or(AppError::Unprocessable("invalid_division"))
        })
        .transpose()?
        .map_or(1, Division::number);
    if competition == Competition::Cup && division != 1 {
        return Err(AppError::Unprocessable("invalid_division"));
    }
    let found = reports::scorers(
        &state.db,
        &user,
        path_id(&league_id)?,
        season,
        competition,
        division,
    )
    .await?;
    Ok(Json(ScorersResponse {
        season: found.season.map(SeasonResponse::from),
        scorers: found
            .scorers
            .into_iter()
            .map(|scorer| ScorerResponse {
                player: scorer.player.into(),
                club: scorer.club.map(|club| MatchClubResponse {
                    id: club.id,
                    name: club.name,
                }),
                goals: scorer.goals,
                assists: scorer.assists,
            })
            .collect(),
    }))
}
