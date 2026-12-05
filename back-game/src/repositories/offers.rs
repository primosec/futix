use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

pub const PENDING: &str = "pending";
pub const ACCEPTED: &str = "accepted";
pub const REJECTED: &str = "rejected";
pub const CANCELLED: &str = "cancelled";
pub const EXPIRED: &str = "expired";
pub const PENDING_CONSTRAINT: &str = "uq_transfer_offers_pending";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewOffer {
    pub season_id: Uuid,
    pub player_id: Uuid,
    pub buyer_club_id: Uuid,
    pub seller_club_id: Uuid,
    pub amount: i64,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferRow {
    pub id: Uuid,
    pub season_id: Uuid,
    pub player_id: Uuid,
    pub player_name: String,
    pub buyer_club_id: Uuid,
    pub buyer_name: String,
    pub seller_club_id: Uuid,
    pub seller_name: String,
    pub amount: i64,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
}

pub async fn insert(
    connection: &mut PgConnection,
    league_id: Uuid,
    offer: &NewOffer,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        INSERT INTO transfer_offers (
            league_id, season_id, player_id, buyer_club_id, seller_club_id, amount, expires_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING id
        "#,
        league_id,
        offer.season_id,
        offer.player_id,
        offer.buyer_club_id,
        offer.seller_club_id,
        offer.amount,
        offer.expires_at,
    )
    .fetch_one(connection)
    .await
}

pub async fn find(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    offer_id: Uuid,
) -> Result<Option<OfferRow>, sqlx::Error> {
    sqlx::query_as!(
        OfferRow,
        r#"
        SELECT
            o.id, o.season_id, o.player_id, p.name AS player_name,
            o.buyer_club_id, b.name AS buyer_name, o.seller_club_id, s.name AS seller_name,
            o.amount, o.status, o.created_at, o.expires_at, o.decided_at
        FROM transfer_offers o
        JOIN players p ON p.id = o.player_id
        JOIN clubs b ON b.id = o.buyer_club_id
        JOIN clubs s ON s.id = o.seller_club_id
        WHERE o.league_id = $1 AND o.id = $2
        "#,
        league_id,
        offer_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn for_club(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_id: Uuid,
    decided_since: DateTime<Utc>,
) -> Result<Vec<OfferRow>, sqlx::Error> {
    sqlx::query_as!(
        OfferRow,
        r#"
        SELECT
            o.id, o.season_id, o.player_id, p.name AS player_name,
            o.buyer_club_id, b.name AS buyer_name, o.seller_club_id, s.name AS seller_name,
            o.amount, o.status, o.created_at, o.expires_at, o.decided_at
        FROM transfer_offers o
        JOIN players p ON p.id = o.player_id
        JOIN clubs b ON b.id = o.buyer_club_id
        JOIN clubs s ON s.id = o.seller_club_id
        WHERE o.league_id = $1
          AND (o.buyer_club_id = $2 OR o.seller_club_id = $2)
          AND (o.status = 'pending' OR o.decided_at >= $3)
        ORDER BY o.created_at DESC, o.id DESC
        "#,
        league_id,
        club_id,
        decided_since,
    )
    .fetch_all(executor)
    .await
}

pub async fn decide(
    connection: &mut PgConnection,
    offer_id: Uuid,
    status: &str,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        UPDATE transfer_offers SET status = $2, decided_at = $3
        WHERE id = $1 AND status = 'pending'
        "#,
        offer_id,
        status,
        now,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn reject_others(
    connection: &mut PgConnection,
    player_id: Uuid,
    accepted: Uuid,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        UPDATE transfer_offers SET status = 'rejected', decided_at = $3
        WHERE player_id = $1 AND id <> $2 AND status = 'pending'
        "#,
        player_id,
        accepted,
        now,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn expire_due(
    connection: &mut PgConnection,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        UPDATE transfer_offers SET status = 'expired', decided_at = $2
        WHERE league_id = $1 AND status = 'pending' AND expires_at <= $2
        "#,
        league_id,
        now,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn pending_for_ai(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    now: DateTime<Utc>,
    absent_since: DateTime<Utc>,
) -> Result<Vec<OfferRow>, sqlx::Error> {
    sqlx::query_as!(
        OfferRow,
        r#"
        SELECT
            o.id, o.season_id, o.player_id, p.name AS player_name,
            o.buyer_club_id, b.name AS buyer_name, o.seller_club_id, s.name AS seller_name,
            o.amount, o.status, o.created_at, o.expires_at, o.decided_at
        FROM transfer_offers o
        JOIN players p ON p.id = o.player_id
        JOIN clubs b ON b.id = o.buyer_club_id
        JOIN clubs s ON s.id = o.seller_club_id
        LEFT JOIN users u ON u.id = s.coach_id
        WHERE o.league_id = $1 AND o.status = 'pending' AND o.expires_at > $2
          AND (s.coach_id IS NULL OR u.last_seen_at IS NULL OR u.last_seen_at < $3)
        ORDER BY o.created_at, o.id
        "#,
        league_id,
        now,
        absent_since,
    )
    .fetch_all(executor)
    .await
}

pub async fn has_pending(
    executor: impl PgExecutor<'_>,
    player_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM transfer_offers WHERE player_id = $1 AND status = 'pending'
        ) AS "pending!"
        "#,
        player_id,
    )
    .fetch_one(executor)
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    pub club_id: Option<Uuid>,
    pub base: bool,
}

pub async fn player_owner(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    player_id: Uuid,
) -> Result<Option<Owner>, sqlx::Error> {
    sqlx::query_as!(
        Owner,
        r#"
        SELECT club_id, catalog_player_id IS NULL AS "base!"
        FROM players
        WHERE league_id = $1 AND id = $2
        "#,
        league_id,
        player_id,
    )
    .fetch_optional(executor)
    .await
}
