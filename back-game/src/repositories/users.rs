use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

pub const EMAIL_CONSTRAINT: &str = "uq_users_email";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialsRow {
    pub user: UserRow,
    pub password_hash: String,
}

pub async fn insert(
    executor: impl PgExecutor<'_>,
    email: &str,
    display_name: &str,
    password_hash: &str,
    role: &str,
) -> Result<UserRow, sqlx::Error> {
    sqlx::query_as!(
        UserRow,
        r#"
        INSERT INTO users (email, display_name, password_hash, role)
        VALUES ($1, $2, $3, $4)
        RETURNING id, email, display_name, role
        "#,
        email,
        display_name,
        password_hash,
        role,
    )
    .fetch_one(executor)
    .await
}

pub async fn credentials_by_email(
    executor: impl PgExecutor<'_>,
    email: &str,
) -> Result<Option<CredentialsRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT id, email, display_name, role, password_hash
        FROM users
        WHERE email = $1
        "#,
        email,
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| CredentialsRow {
        user: UserRow {
            id: row.id,
            email: row.email,
            display_name: row.display_name,
            role: row.role,
        },
        password_hash: row.password_hash,
    }))
}

pub async fn lock(connection: &mut PgConnection, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("SELECT id FROM users WHERE id = $1 FOR UPDATE", user_id)
        .fetch_optional(connection)
        .await
        .map(|_| ())
}
