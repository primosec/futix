use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::path_id;
use crate::{
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    repositories::offers::{ACCEPTED, CANCELLED, EXPIRED, OfferRow, PENDING},
    services::offers,
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct OfferRequest {
    player_id: Uuid,
    #[schema(minimum = 1)]
    amount: i64,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = OfferStatus)]
pub(super) enum OfferStatusName {
    Pending,
    Accepted,
    Rejected,
    Cancelled,
    Expired,
}

#[derive(Serialize, ToSchema)]
pub(super) struct OfferPartyResponse {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct OfferResponse {
    id: Uuid,
    player: OfferPartyResponse,
    buyer: OfferPartyResponse,
    seller: OfferPartyResponse,
    amount: i64,
    status: OfferStatusName,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    decided_at: Option<DateTime<Utc>>,
}

impl From<OfferRow> for OfferResponse {
    fn from(row: OfferRow) -> Self {
        Self {
            id: row.id,
            player: OfferPartyResponse {
                id: row.player_id,
                name: row.player_name,
            },
            buyer: OfferPartyResponse {
                id: row.buyer_club_id,
                name: row.buyer_name,
            },
            seller: OfferPartyResponse {
                id: row.seller_club_id,
                name: row.seller_name,
            },
            amount: row.amount,
            status: match row.status.as_str() {
                PENDING => OfferStatusName::Pending,
                ACCEPTED => OfferStatusName::Accepted,
                CANCELLED => OfferStatusName::Cancelled,
                EXPIRED => OfferStatusName::Expired,
                _ => OfferStatusName::Rejected,
            },
            created_at: row.created_at,
            expires_at: row.expires_at,
            decided_at: row.decided_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct OfferListResponse {
    offers: Vec<OfferResponse>,
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/offers",
    operation_id = "list_offers",
    tag = "offers",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "Offers made and received by the club of the signed in coach: pending ones and those decided in the last 24 hours, newest first", body = OfferListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
) -> Result<Json<OfferListResponse>, AppError> {
    let offers = offers::list(&state.db, &user, path_id(&league_id)?, state.clock.now()).await?;
    Ok(Json(OfferListResponse {
        offers: offers.into_iter().map(OfferResponse::from).collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/offers",
    operation_id = "make_offer",
    tag = "offers",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    request_body = OfferRequest,
    responses(
        (status = OK, description = "The offer; its money and a squad place are held while it is pending. A club run by the AI answers at once, so it may already be accepted or rejected", body = OfferResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only coaches make offers", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "market_closed, player_without_club, own_player, player_on_sale, base_players_only, squad_full, insufficient_funds, offer_exists", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn make(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
    JsonBody(body): JsonBody<OfferRequest>,
) -> Result<Json<OfferResponse>, AppError> {
    if body.amount <= 0 {
        return Err(AppError::Unprocessable("invalid_request"));
    }
    let offer = offers::make(
        &state.db,
        &user,
        path_id(&league_id)?,
        body.player_id,
        body.amount,
        state.clock.now(),
    )
    .await?;
    Ok(Json(offer.into()))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/offers/{offer_id}/accept",
    operation_id = "accept_offer",
    tag = "offers",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("offer_id" = Uuid, Path, description = "Offer id"),
    ),
    responses(
        (status = OK, description = "The player moves to the buyer and the money to the seller; other pending offers for him are rejected", body = OfferResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the selling club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "offer_closed, market_closed, player_on_sale, squad_too_small, last_at_position, insufficient_funds", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn accept(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, offer_id)): Path<(String, String)>,
) -> Result<Json<OfferResponse>, AppError> {
    let offer = offers::accept(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&offer_id)?,
        state.clock.now(),
    )
    .await?;
    Ok(Json(offer.into()))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/offers/{offer_id}/reject",
    operation_id = "reject_offer",
    tag = "offers",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("offer_id" = Uuid, Path, description = "Offer id"),
    ),
    responses(
        (status = OK, description = "The offer is rejected and the buyer gets the money and the place back", body = OfferResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the selling club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "offer_closed", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn reject(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, offer_id)): Path<(String, String)>,
) -> Result<Json<OfferResponse>, AppError> {
    let offer = offers::reject(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&offer_id)?,
        state.clock.now(),
    )
    .await?;
    Ok(Json(offer.into()))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/offers/{offer_id}/cancel",
    operation_id = "cancel_offer",
    tag = "offers",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("offer_id" = Uuid, Path, description = "Offer id"),
    ),
    responses(
        (status = OK, description = "The buyer withdraws the offer and gets the money and the place back", body = OfferResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the buying club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "offer_closed", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn cancel(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, offer_id)): Path<(String, String)>,
) -> Result<Json<OfferResponse>, AppError> {
    let offer = offers::cancel(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&offer_id)?,
        state.clock.now(),
    )
    .await?;
    Ok(Json(offer.into()))
}
