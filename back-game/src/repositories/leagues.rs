use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

pub const CODE_CONSTRAINT: &str = "uq_leagues_code";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeagueRow {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub mode: String,
    pub source_league: String,
    pub status: String,
    pub owner_id: Uuid,
    pub members: i64,
    pub first_clubs: i64,
    pub second_clubs: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupLock {
    pub owner_id: Uuid,
    pub status: String,
    pub mode: String,
}

pub async fn insert(
    connection: &mut PgConnection,
    code: &str,
    name: &str,
    mode: &str,
    source_league: &str,
    owner_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        INSERT INTO leagues (code, name, mode, source_league, owner_id)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
        code,
        name,
        mode,
        source_league,
        owner_id,
    )
    .fetch_one(connection)
    .await
}

pub async fn lock_by_code(
    connection: &mut PgConnection,
    code: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT id FROM leagues WHERE code = $1 FOR UPDATE", code,)
        .fetch_optional(connection)
        .await
}

pub async fn count_members(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM league_members WHERE league_id = $1"#,
        league_id,
    )
    .fetch_one(connection)
    .await
}

pub async fn add_member(
    connection: &mut PgConnection,
    league_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        INSERT INTO league_members (league_id, user_id)
        VALUES ($1, $2)
        ON CONFLICT ON CONSTRAINT pk_league_members DO NOTHING
        "#,
        league_id,
        user_id,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn find_for_member(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    user_id: Uuid,
) -> Result<Option<LeagueRow>, sqlx::Error> {
    sqlx::query_as!(
        LeagueRow,
        r#"
        SELECT
            l.id,
            l.code,
            l.name,
            l.mode,
            l.source_league,
            l.status,
            l.owner_id,
            (SELECT count(*) FROM league_members c WHERE c.league_id = l.id) AS "members!",
            (SELECT count(*) FROM clubs c WHERE c.league_id = l.id AND c.division = 1) AS "first_clubs!",
            (SELECT count(*) FROM clubs c WHERE c.league_id = l.id AND c.division = 2) AS "second_clubs!"
        FROM leagues l
        JOIN league_members m ON m.league_id = l.id
        WHERE l.id = $1 AND m.user_id = $2
        "#,
        league_id,
        user_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn list_for_member(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
) -> Result<Vec<LeagueRow>, sqlx::Error> {
    sqlx::query_as!(
        LeagueRow,
        r#"
        SELECT
            l.id,
            l.code,
            l.name,
            l.mode,
            l.source_league,
            l.status,
            l.owner_id,
            (SELECT count(*) FROM league_members c WHERE c.league_id = l.id) AS "members!",
            (SELECT count(*) FROM clubs c WHERE c.league_id = l.id AND c.division = 1) AS "first_clubs!",
            (SELECT count(*) FROM clubs c WHERE c.league_id = l.id AND c.division = 2) AS "second_clubs!"
        FROM leagues l
        JOIN league_members m ON m.league_id = l.id
        WHERE m.user_id = $1
        ORDER BY m.joined_at, l.id
        "#,
        user_id,
    )
    .fetch_all(executor)
    .await
}

pub async fn lock_for_setup(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<Option<SetupLock>, sqlx::Error> {
    sqlx::query_as!(
        SetupLock,
        "SELECT owner_id, status, mode FROM leagues WHERE id = $1 FOR UPDATE",
        league_id,
    )
    .fetch_optional(connection)
    .await
}
