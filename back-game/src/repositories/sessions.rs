use sqlx::PgExecutor;
use uuid::Uuid;

use super::users::UserRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub id: Uuid,
    pub user: UserRow,
    pub stale: bool,
}

pub async fn insert(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    user_id: Uuid,
    valid_days: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        WITH created AS (
            INSERT INTO sessions (token_hash, user_id, expires_at)
            VALUES ($1, $2, now() + make_interval(days => $3))
            RETURNING user_id
        )
        UPDATE users SET last_seen_at = now()
        WHERE id IN (SELECT user_id FROM created)
        "#,
        token_hash,
        user_id,
        valid_days,
    )
    .execute(executor)
    .await
    .map(|_| ())
}

pub async fn find_active(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    idle_days: i32,
    touch_after_minutes: i32,
) -> Result<Option<SessionRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT
            s.id,
            u.id AS user_id,
            u.email,
            u.display_name,
            u.role,
            (s.last_seen_at < now() - make_interval(mins => $3)) AS "stale!"
        FROM sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token_hash = $1
          AND s.expires_at > now()
          AND s.last_seen_at > now() - make_interval(days => $2)
        "#,
        token_hash,
        idle_days,
        touch_after_minutes,
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| SessionRow {
        id: row.id,
        user: UserRow {
            id: row.user_id,
            email: row.email,
            display_name: row.display_name,
            role: row.role,
        },
        stale: row.stale,
    }))
}

pub async fn touch(executor: impl PgExecutor<'_>, session_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        WITH touched AS (
            UPDATE sessions SET last_seen_at = now() WHERE id = $1 RETURNING user_id
        )
        UPDATE users SET last_seen_at = now()
        WHERE id IN (SELECT user_id FROM touched)
        "#,
        session_id,
    )
    .execute(executor)
    .await
    .map(|_| ())
}

pub async fn delete(executor: impl PgExecutor<'_>, token_hash: &[u8]) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE token_hash = $1", token_hash)
        .execute(executor)
        .await
        .map(|_| ())
}

pub async fn delete_expired(
    executor: impl PgExecutor<'_>,
    idle_days: i32,
) -> Result<u64, sqlx::Error> {
    sqlx::query!(
        r#"
        DELETE FROM sessions
        WHERE expires_at <= now() OR last_seen_at <= now() - make_interval(days => $1)
        "#,
        idle_days,
    )
    .execute(executor)
    .await
    .map(|result| result.rows_affected())
}

pub async fn delete_for_user(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE user_id = $1", user_id)
        .execute(executor)
        .await
        .map(|result| result.rows_affected())
}
