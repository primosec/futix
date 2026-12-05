use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenInvite {
    pub id: Uuid,
    pub role: String,
}

pub async fn insert(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    role: &str,
    created_by: Option<Uuid>,
    valid_days: i32,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        INSERT INTO invites (token_hash, role, created_by, expires_at)
        VALUES ($1, $2, $3, now() + make_interval(days => $4))
        RETURNING id
        "#,
        token_hash,
        role,
        created_by,
        valid_days,
    )
    .fetch_one(executor)
    .await
}

pub async fn is_open(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM invites
            WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
        ) AS "open!"
        "#,
        token_hash,
    )
    .fetch_one(executor)
    .await
}

pub async fn lock_open(
    connection: &mut PgConnection,
    token_hash: &[u8],
) -> Result<Option<OpenInvite>, sqlx::Error> {
    sqlx::query_as!(
        OpenInvite,
        r#"
        SELECT id, role
        FROM invites
        WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
        FOR UPDATE
        "#,
        token_hash,
    )
    .fetch_optional(connection)
    .await
}

pub async fn mark_used(
    connection: &mut PgConnection,
    invite_id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        UPDATE invites SET used_at = now(), used_by = $2
        WHERE id = $1
        "#,
        invite_id,
        user_id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn delete_expired(executor: impl PgExecutor<'_>) -> Result<u64, sqlx::Error> {
    sqlx::query!("DELETE FROM invites WHERE used_at IS NULL AND expires_at <= now()")
        .execute(executor)
        .await
        .map(|result| result.rows_affected())
}
