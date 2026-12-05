use axum::{
    Json,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    domain::{
        account::AccountError, card::CardError, league::LeagueError, market::BidError,
        matchday::PlanError, player::PlayerError, roster::ReleaseError,
    },
    services::{
        accounts::AccountsError,
        catalog::CatalogError,
        editor::{EditorError, OriginField},
        leagues::LeaguesError,
    },
    telemetry,
};

const PROBLEM_JSON: HeaderValue = HeaderValue::from_static("application/problem+json");

#[derive(Debug, Serialize, ToSchema)]
pub struct Problem {
    #[serde(rename = "type")]
    #[schema(example = "about:blank")]
    kind: &'static str,
    #[schema(example = "Conflict")]
    title: &'static str,
    #[schema(example = 409)]
    status: u16,
    #[schema(example = "league_not_in_setup")]
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = String, required = true)]
    request_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("not found")]
    NotFound,
    #[error("service unavailable")]
    Unavailable,
    #[error("unauthorized: {0}")]
    Unauthorized(&'static str),
    #[error("forbidden")]
    Forbidden,
    #[error("cross origin request")]
    CrossOrigin,
    #[error("conflict: {0}")]
    Conflict(&'static str),
    #[error("unprocessable: {0}")]
    Unprocessable(&'static str),
    #[error("too many requests")]
    TooManyRequests,
    #[error("invalid request")]
    Rejected(StatusCode),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            Self::Forbidden | Self::CrossOrigin => StatusCode::FORBIDDEN,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Unprocessable(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            Self::Rejected(status) => *status,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Unavailable => "unavailable",
            Self::Unauthorized(code) | Self::Conflict(code) | Self::Unprocessable(code) => code,
            Self::Forbidden => "forbidden",
            Self::CrossOrigin => "cross_origin",
            Self::TooManyRequests => "too_many_requests",
            Self::Rejected(_) => "invalid_request",
            Self::Internal(_) => "internal",
        }
    }
}

impl From<AccountError> for AppError {
    fn from(error: AccountError) -> Self {
        Self::Unprocessable(match error {
            AccountError::InvalidEmail => "invalid_email",
            AccountError::PasswordTooShort => "password_too_short",
            AccountError::PasswordTooLong => "password_too_long",
            AccountError::InvalidDisplayName => "invalid_display_name",
            AccountError::UnknownRole => "invalid_role",
        })
    }
}

impl From<LeagueError> for AppError {
    fn from(error: LeagueError) -> Self {
        Self::Unprocessable(match error {
            LeagueError::InvalidCode => "invalid_code",
            LeagueError::InvalidName => "invalid_league_name",
            LeagueError::UnknownMode => "invalid_mode",
            LeagueError::UnknownStatus => "invalid_status",
        })
    }
}

impl From<AccountsError> for AppError {
    fn from(error: AccountsError) -> Self {
        match error {
            AccountsError::Invalid(invalid) => invalid.into(),
            AccountsError::InvalidInvite => Self::Unprocessable("invalid_invite"),
            AccountsError::EmailTaken => Self::Conflict("email_taken"),
            AccountsError::InvalidCredentials => Self::Unauthorized("invalid_credentials"),
            AccountsError::TooManyAttempts => Self::TooManyRequests,
            AccountsError::Forbidden => Self::Forbidden,
            AccountsError::Security(_)
            | AccountsError::Task(_)
            | AccountsError::Hashing(_)
            | AccountsError::Database(_) => Self::Internal(error.into()),
        }
    }
}

impl From<LeaguesError> for AppError {
    fn from(error: LeaguesError) -> Self {
        match error {
            LeaguesError::Invalid(invalid) => invalid.into(),
            LeaguesError::NotFound => Self::NotFound,
            LeaguesError::AlreadyMember => Self::Conflict("already_member"),
            LeaguesError::Full => Self::Conflict("league_full"),
            LeaguesError::UnsupportedLeague => Self::Unprocessable("unsupported_league"),
            LeaguesError::NotOwner | LeaguesError::NotCoach => Self::Forbidden,
            LeaguesError::NotInSetup => Self::Conflict("league_not_in_setup"),
            LeaguesError::ClubTaken => Self::Conflict("club_taken"),
            LeaguesError::AlreadyHasClub => Self::Conflict("already_has_club"),
            LeaguesError::ClubHasCoach => Self::Conflict("club_has_coach"),
            LeaguesError::ClubAlreadyInLeague => Self::Conflict("club_already_in_league"),
            LeaguesError::ClubNameTaken => Self::Conflict("club_name_taken"),
            LeaguesError::DivisionFull => Self::Conflict("division_full"),
            LeaguesError::UnknownTeam => Self::Unprocessable("unknown_team"),
            LeaguesError::DivisionsIncomplete => Self::Conflict("divisions_incomplete"),
            LeaguesError::Release(ReleaseError::NotInSquad(_)) | LeaguesError::PlayerNotInClub => {
                Self::Unprocessable("player_not_in_club")
            }
            LeaguesError::LineupLocked => Self::Conflict("lineup_locked"),
            LeaguesError::StillInSetup => Self::Conflict("league_in_setup"),
            LeaguesError::LineupUnavailable => Self::Conflict("lineup_unavailable"),
            LeaguesError::LotClosed => Self::Conflict("lot_closed"),
            LeaguesError::MarketClosed => Self::Conflict("market_closed"),
            LeaguesError::PlayerOnSale => Self::Conflict("player_on_sale"),
            LeaguesError::AskingTooHigh => Self::Unprocessable("asking_price_too_high"),
            LeaguesError::TooManyLeagues => Self::Conflict("league_limit"),
            LeaguesError::PlayerWithoutClub => Self::Conflict("player_without_club"),
            LeaguesError::OfferExists => Self::Conflict("offer_exists"),
            LeaguesError::OfferClosed => Self::Conflict("offer_closed"),
            LeaguesError::BaseOnly => Self::Conflict("base_players_only"),
            LeaguesError::FriendliesClosed => Self::Conflict("friendlies_closed"),
            LeaguesError::FriendlyPlayed => Self::Conflict("friendly_already_played"),
            LeaguesError::InvalidOpponent => Self::Unprocessable("invalid_opponent"),
            LeaguesError::Bid(BidError::BelowMinimum) => Self::Unprocessable("bid_too_low"),
            LeaguesError::Bid(BidError::InsufficientFunds) => Self::Conflict("insufficient_funds"),
            LeaguesError::Bid(BidError::AlreadyLeading) => Self::Conflict("already_leading"),
            LeaguesError::Bid(BidError::SquadFull) => Self::Conflict("squad_full"),
            LeaguesError::Bid(BidError::OwnPlayer) => Self::Conflict("own_player"),
            LeaguesError::Plan(PlanError::UnknownFormation) => {
                Self::Unprocessable("invalid_formation")
            }
            LeaguesError::Plan(PlanError::UnknownTactic) => Self::Unprocessable("invalid_tactic"),
            LeaguesError::Plan(PlanError::InvalidPlayers) => Self::Unprocessable("invalid_lineup"),
            LeaguesError::Plan(PlanError::InvalidFatigueThreshold) => {
                Self::Unprocessable("invalid_fatigue_threshold")
            }
            LeaguesError::Plan(PlanError::InvalidOrders) => Self::Unprocessable("invalid_orders"),
            LeaguesError::Release(ReleaseError::BelowMinimum) => Self::Conflict("squad_too_small"),
            LeaguesError::Release(ReleaseError::LastAtPosition(_)) => {
                Self::Conflict("last_at_position")
            }
            LeaguesError::Schedule
            | LeaguesError::CodeExhausted
            | LeaguesError::Data(_)
            | LeaguesError::Player(_)
            | LeaguesError::Security(_)
            | LeaguesError::Database(_) => Self::Internal(error.into()),
        }
    }
}

impl From<CatalogError> for AppError {
    fn from(error: CatalogError) -> Self {
        Self::Internal(error.into())
    }
}

impl From<CardError> for AppError {
    fn from(error: CardError) -> Self {
        Self::Unprocessable(match error {
            CardError::Detailed => "invalid_detailed_attributes",
            CardError::Goalkeeping => "invalid_goalkeeping_attributes",
            CardError::WeakFoot => "invalid_weak_foot",
            CardError::SkillMoves => "invalid_skill_moves",
            CardError::Height => "invalid_height",
            CardError::Weight => "invalid_weight",
            CardError::PlayStyles => "invalid_play_styles",
        })
    }
}

impl From<EditorError> for AppError {
    fn from(error: EditorError) -> Self {
        match error {
            EditorError::Forbidden => Self::Forbidden,
            EditorError::NotFound => Self::NotFound,
            EditorError::InvalidName
            | EditorError::Player(PlayerError::EmptyName | PlayerError::NameTooLong) => {
                Self::Unprocessable("invalid_name")
            }
            EditorError::Player(PlayerError::InvalidAge(_)) => Self::Unprocessable("invalid_age"),
            EditorError::InvalidOrigin(OriginField::Nation) => {
                Self::Unprocessable("invalid_nation")
            }
            EditorError::InvalidOrigin(OriginField::League) => {
                Self::Unprocessable("invalid_league")
            }
            EditorError::InvalidOrigin(OriginField::Team) => Self::Unprocessable("invalid_team"),
            EditorError::InvalidCeiling => Self::Unprocessable("invalid_ceiling"),
            EditorError::Card(card) => card.into(),
            EditorError::Imported => Self::Conflict("imported_player"),
            EditorError::InUse => Self::Conflict("player_in_use"),
            EditorError::Data(_) | EditorError::Database(_) => Self::Internal(error.into()),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        if let Self::Internal(err) = &self {
            tracing::error!(error = %telemetry::causes(err.as_ref()), "internal error");
        }

        let status = self.status();
        let body = Json(Problem {
            kind: "about:blank",
            title: status.canonical_reason().unwrap_or("Error"),
            status: status.as_u16(),
            code: self.code(),
            request_id: None,
        });

        let mut response = (status, body).into_response();
        response
            .headers_mut()
            .insert(header::CONTENT_TYPE, PROBLEM_JSON);
        response
    }
}
