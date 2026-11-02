use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{path_id, players::RatingsResponse, types::PositionCode};
use crate::{
    error::{AppError, Problem},
    http::session::{Authenticated, JsonBody},
    repositories::auction::{DOMESTIC, OPEN, SOLD},
    services::auction::{self, LotView},
    state::AppState,
};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct BidRequest {
    #[schema(minimum = 1)]
    amount: i64,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = LotOrigin)]
pub(super) enum OriginName {
    Domestic,
    Foreign,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = LotStatus)]
pub(super) enum LotStatusName {
    Open,
    Sold,
    Unsold,
}

#[derive(Serialize, ToSchema)]
pub(super) struct LotPlayerResponse {
    id: Uuid,
    name: String,
    age: u8,
    primary_position: PositionCode,
    alternative_positions: Vec<PositionCode>,
    overall: u8,
    ratings: RatingsResponse,
    base: bool,
}

#[derive(Serialize, ToSchema)]
pub(super) struct LotClubResponse {
    id: Uuid,
    name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct LotResponse {
    id: Uuid,
    player: LotPlayerResponse,
    origin: OriginName,
    starting_bid: i64,
    increment: i64,
    minimum_bid: i64,
    leader: Option<LotClubResponse>,
    leader_amount: Option<i64>,
    seller: Option<LotClubResponse>,
    status: LotStatusName,
    opens_at: DateTime<Utc>,
    closes_at: DateTime<Utc>,
}

impl From<LotView> for LotResponse {
    fn from(view: LotView) -> Self {
        let row = view.row;
        let player = view.player;
        Self {
            id: row.id,
            player: LotPlayerResponse {
                id: row.player.id,
                name: player.name().to_owned(),
                age: player.age(),
                primary_position: player.positions().primary().into(),
                alternative_positions: player
                    .positions()
                    .alternatives()
                    .iter()
                    .copied()
                    .map(PositionCode::from)
                    .collect(),
                overall: player.overall().value(),
                ratings: RatingsResponse::from(player.attributes()),
                base: row.player.catalog_player_id.is_none(),
            },
            origin: if row.origin == DOMESTIC {
                OriginName::Domestic
            } else {
                OriginName::Foreign
            },
            starting_bid: row.starting_bid,
            increment: row.increment,
            minimum_bid: view.minimum_bid,
            leader: row
                .leader_club_id
                .zip(row.leader_name)
                .map(|(id, name)| LotClubResponse { id, name }),
            leader_amount: row.leader_amount,
            seller: row
                .seller_club_id
                .zip(row.seller_name)
                .map(|(id, name)| LotClubResponse { id, name }),
            status: match row.status.as_str() {
                OPEN => LotStatusName::Open,
                SOLD => LotStatusName::Sold,
                _ => LotStatusName::Unsold,
            },
            opens_at: row.opens_at,
            closes_at: row.closes_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct LotListResponse {
    lots: Vec<LotResponse>,
}

#[utoipa::path(
    get,
    path = "/leagues/{id}/auction",
    operation_id = "list_lots",
    tag = "auction",
    security(("session" = [])),
    params(("id" = Uuid, Path, description = "League id")),
    responses(
        (status = OK, description = "Open lots of the day and lots closed in the last 24 hours, by closing time", body = LotListResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path(league_id): Path<String>,
) -> Result<Json<LotListResponse>, AppError> {
    let lots = auction::lots(&state.db, &user, path_id(&league_id)?, state.clock.now()).await?;
    Ok(Json(LotListResponse {
        lots: lots.into_iter().map(LotResponse::from).collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/auction/lots/{lot_id}/bids",
    operation_id = "place_bid",
    tag = "auction",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("lot_id" = Uuid, Path, description = "Lot id"),
    ),
    request_body = BidRequest,
    responses(
        (status = OK, description = "The lot after the bid; clubs run by the AI answer at once up to their ceiling, so the leader may already be someone else", body = LotResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only coaches bid", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "lot_closed, base_players_only, insufficient_funds, already_leading, squad_full", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "bid_too_low, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn bid(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, lot_id)): Path<(String, String)>,
    JsonBody(body): JsonBody<BidRequest>,
) -> Result<Json<LotResponse>, AppError> {
    let lot = auction::bid(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&lot_id)?,
        body.amount,
        state.clock.now(),
    )
    .await?;
    Ok(Json(lot.into()))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SaleRequest {
    #[schema(minimum = 0)]
    asking_price: Option<i64>,
}

#[utoipa::path(
    post,
    path = "/leagues/{id}/clubs/{club_id}/players/{player_id}/sale",
    operation_id = "put_on_sale",
    tag = "auction",
    security(("session" = [])),
    params(
        ("id" = Uuid, Path, description = "League id"),
        ("club_id" = Uuid, Path, description = "Club id"),
        ("player_id" = Uuid, Path, description = "Player id"),
    ),
    request_body = SaleRequest,
    responses(
        (status = OK, description = "The player is in the auction for 24 hours, starting at the national curve or the asking price if higher; with no bid he stays at the club", body = LotResponse),
        (status = UNAUTHORIZED, description = "unauthorized", body = Problem, content_type = "application/problem+json"),
        (status = FORBIDDEN, description = "forbidden: only the coach of the club", body = Problem, content_type = "application/problem+json"),
        (status = NOT_FOUND, description = "not_found", body = Problem, content_type = "application/problem+json"),
        (status = CONFLICT, description = "market_closed, player_on_sale, squad_too_small, last_at_position", body = Problem, content_type = "application/problem+json"),
        (status = UNPROCESSABLE_ENTITY, description = "player_not_in_club, invalid_price, invalid_request", body = Problem, content_type = "application/problem+json"),
    )
)]
pub(super) async fn put_on_sale(
    State(state): State<AppState>,
    Authenticated(user): Authenticated,
    Path((league_id, club_id, player_id)): Path<(String, String, String)>,
    JsonBody(body): JsonBody<SaleRequest>,
) -> Result<Json<LotResponse>, AppError> {
    let asking = body.asking_price.unwrap_or_default();
    if asking < 0 {
        return Err(AppError::Unprocessable("invalid_price"));
    }
    let lot = auction::put_on_sale(
        &state.db,
        &user,
        path_id(&league_id)?,
        path_id(&club_id)?,
        path_id(&player_id)?,
        asking,
        state.clock.now(),
    )
    .await?;
    Ok(Json(lot.into()))
}
