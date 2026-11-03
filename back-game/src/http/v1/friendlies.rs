use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    path_id,
    types::{FormationCode, TacticCode},
};
use crate::{
    domain::engine::{Side, TeamStats},
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    services::friendlies::{
        self, Friendly, FriendlyGoal, FriendlySide, GoalPlayer, PlayedFriendly,
    },
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FriendlyRequest {
    opponent_id: Uuid,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = MatchSide)]
pub(super) enum SideName {
    Home,
    Away,
}

impl From<Side> for SideName {
    fn from(side: Side) -> Self {
        match side {
            Side::Home => Self::Home,
            Side::Away => Self::Away,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct FriendlyClubResponse {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct FriendlySideResponse {
    club: FriendlyClubResponse,
    formation: FormationCode,
    tactic: TacticCode,
    goals: i16,
}

impl From<FriendlySide> for FriendlySideResponse {
    fn from(side: FriendlySide) -> Self {
        Self {
            club: FriendlyClubResponse {
                id: side.club_id,
                name: side.name,
            },
            formation: side.formation.into(),
            tactic: side.tactic.into(),
            goals: side.goals,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct FriendlyResponse {
    id: Uuid,
    played_at: DateTime<Utc>,
    home: FriendlySideResponse,
    away: FriendlySideResponse,
}

impl From<Friendly> for FriendlyResponse {
    fn from(friendly: Friendly) -> Self {
        Self {
            id: friendly.id,
            played_at: friendly.played_at,
            home: friendly.home.into(),
            away: friendly.away.into(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct FriendlyListResponse {
    friendlies: Vec<FriendlyResponse>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct FriendlyStatsResponse {
    chances: u8,
    shots_on_target: u8,
    #[schema(maximum = 100)]
    possession_percent: u8,
}

impl From<TeamStats> for FriendlyStatsResponse {
    fn from(stats: TeamStats) -> Self {
        Self {
            chances: stats.chances,
            shots_on_target: stats.shots_on_target,
            possession_percent: stats.possession_percent,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalPlayerResponse {
    id: Uuid,
    name: String,
}

impl From<GoalPlayer> for GoalPlayerResponse {
    fn from(player: GoalPlayer) -> Self {
        Self {
            id: player.id,
            name: player.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct FriendlyGoalResponse {
    minute: u8,
    side: SideName,
    scorer: GoalPlayerResponse,
    assist: Option<GoalPlayerResponse>,
}

impl From<FriendlyGoal> for FriendlyGoalResponse {
    fn from(goal: FriendlyGoal) -> Self {
        Self {
            minute: goal.minute,
            side: goal.side.into(),
            scorer: goal.scorer.into(),
            assist: goal.assist.map(GoalPlayerResponse::from),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct PlayedFriendlyResponse {
    friendly: FriendlyResponse,
    home_stats: FriendlyStatsResponse,
    away_stats: FriendlyStatsResponse,
    goals: Vec<FriendlyGoalResponse>,
}

impl From<PlayedFriendly> for PlayedFriendlyResponse {
    fn from(played: PlayedFriendly) -> Self {
        Self {
            friendly: played.friendly.into(),
            home_stats: played.home_stats.into(),
            away_stats: played.away_stats.into(),
            goals: played
                .goals
                .into_iter()
                .map(FriendlyGoalResponse::from)
                .collect(),
        }
    }
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/friendlies",
    operation_id = "list_friendlies",
    tag = "friendlies",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "Friendlies of the signed in coach's club in the current season, played or received, newest first. Empty for a member without a club", body = FriendlyListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
) -> Result<Json<FriendlyListResponse>, AppError> {
    let friendlies = friendlies::list(&state.db, &user, path_id(&league_id)?).await?;
    Ok(Json(FriendlyListResponse {
        friendlies: friendlies.into_iter().map(FriendlyResponse::from).collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/friendlies",
    operation_id = "play_friendly",
    tag = "friendlies",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    request_body = FriendlyRequest,
    responses(
        (status = OK, description = "The friendly, played at once at home with the saved lineup (or the suggested one) against the opponent's saved lineup or the AI. It does not tire, injure or give XP and does not count for the table", body = PlayedFriendlyResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only coaches play friendlies", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "friendlies_closed, friendly_already_played, lineup_unavailable", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_opponent, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn play(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
    JsonBody(body): JsonBody<FriendlyRequest>,
) -> Result<Json<PlayedFriendlyResponse>, AppError> {
    let played = friendlies::play(
        &state.db,
        &user,
        path_id(&league_id)?,
        body.opponent_id,
        state.clock.now(),
    )
    .await?;
    Ok(Json(played.into()))
}
