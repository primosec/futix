use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

pub const FIXED_BUDGET: &str = "fixed_budget";
pub const TICKETS: &str = "tickets";
pub const SPONSORSHIP: &str = "sponsorship";
pub const EXPENSES: &str = "expenses";
pub const PURCHASE: &str = "purchase";
pub const SALE: &str = "sale";
pub const CARRY_OVER: &str = "carry_over";
pub const LEAGUE_PRIZE: &str = "league_prize";
pub const CUP_PRIZE: &str = "cup_prize";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewEntry {
    pub club_id: Uuid,
    pub kind: &'static str,
    pub amount: i64,
    pub match_id: Option<Uuid>,
    pub lot_id: Option<Uuid>,
    pub offer_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRow {
    pub kind: String,
    pub amount: i64,
    pub match_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

pub async fn post(
    connection: &mut PgConnection,
    league_id: Uuid,
    season_id: Uuid,
    entries: &[NewEntry],
) -> Result<u64, sqlx::Error> {
    if entries.is_empty() {
        return Ok(0);
    }
    let clubs: Vec<Uuid> = entries.iter().map(|entry| entry.club_id).collect();
    let kinds: Vec<&str> = entries.iter().map(|entry| entry.kind).collect();
    let amounts: Vec<i64> = entries.iter().map(|entry| entry.amount).collect();
    let matches: Vec<Option<Uuid>> = entries.iter().map(|entry| entry.match_id).collect();
    let lots: Vec<Option<Uuid>> = entries.iter().map(|entry| entry.lot_id).collect();
    let offers: Vec<Option<Uuid>> = entries.iter().map(|entry| entry.offer_id).collect();
    let result = sqlx::query!(
        r#"
        WITH posted AS (
            INSERT INTO ledger_entries (
                league_id, season_id, club_id, kind, amount, match_id, lot_id, offer_id
            )
            SELECT $1, $2, club_id, kind, amount, match_id, lot_id, offer_id
            FROM UNNEST($3::uuid[], $4::text[], $5::int8[], $6::uuid[], $7::uuid[], $8::uuid[])
                AS entry (club_id, kind, amount, match_id, lot_id, offer_id)
            RETURNING club_id, amount
        )
        UPDATE clubs c SET balance = c.balance + totals.amount
        FROM (SELECT club_id, sum(amount) AS amount FROM posted GROUP BY club_id) AS totals
        WHERE c.league_id = $1 AND c.id = totals.club_id
        "#,
        league_id,
        season_id,
        &clubs,
        &kinds as &[&str],
        &amounts,
        &matches as &[Option<Uuid>],
        &lots as &[Option<Uuid>],
        &offers as &[Option<Uuid>],
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn entries(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_id: Uuid,
    season_id: Uuid,
) -> Result<Vec<EntryRow>, sqlx::Error> {
    sqlx::query_as!(
        EntryRow,
        r#"
        SELECT kind, amount, match_id, created_at
        FROM ledger_entries
        WHERE league_id = $1 AND club_id = $2 AND season_id = $3
        ORDER BY created_at DESC, id DESC
        "#,
        league_id,
        club_id,
        season_id,
    )
    .fetch_all(executor)
    .await
}

pub async fn balance(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT balance FROM clubs WHERE league_id = $1 AND id = $2",
        league_id,
        club_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn balances(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<Vec<(Uuid, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT id, balance FROM clubs WHERE league_id = $1 ORDER BY id",
        league_id,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row.balance)).collect())
}

pub async fn clear_balances(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE clubs SET balance = 0 WHERE league_id = $1",
        league_id
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}
