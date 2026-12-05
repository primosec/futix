use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineupRow {
    pub club_id: Uuid,
    pub formation: String,
    pub tactic: String,
    pub starters: Vec<Uuid>,
    pub bench: Vec<Uuid>,
    pub fatigue_threshold: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoachLineupRow {
    pub lineup: LineupRow,
    pub coach_seen_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlayedLineup {
    pub match_id: Uuid,
    pub side: &'static str,
    pub club_id: Uuid,
    pub formation: &'static str,
    pub tactic: &'static str,
    pub starters: Vec<Uuid>,
    pub bench: Vec<Uuid>,
    pub picked_by: &'static str,
}

pub async fn upsert(
    connection: &mut PgConnection,
    league_id: Uuid,
    lineup: &LineupRow,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        r#"
        INSERT INTO lineups (league_id, club_id, formation, tactic, starters, bench, fatigue_threshold)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        ON CONFLICT (club_id) DO UPDATE
        SET formation = EXCLUDED.formation, tactic = EXCLUDED.tactic, starters = EXCLUDED.starters,
            bench = EXCLUDED.bench, fatigue_threshold = EXCLUDED.fatigue_threshold, updated_at = now()
        "#,
        league_id,
        lineup.club_id,
        lineup.formation,
        lineup.tactic,
        &lineup.starters,
        &lineup.bench,
        lineup.fatigue_threshold,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn find(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Option<LineupRow>, sqlx::Error> {
    sqlx::query_as!(
        LineupRow,
        r#"
        SELECT club_id, formation, tactic, starters, bench, fatigue_threshold
        FROM lineups
        WHERE league_id = $1 AND club_id = $2
        "#,
        league_id,
        club_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn of_coaches(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<Vec<CoachLineupRow>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            l.club_id, l.formation, l.tactic, l.starters, l.bench, l.fatigue_threshold,
            u.last_seen_at
        FROM lineups l
        JOIN clubs c ON c.league_id = l.league_id AND c.id = l.club_id
        JOIN users u ON u.id = c.coach_id
        WHERE l.league_id = $1
        "#,
        league_id,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| CoachLineupRow {
            lineup: LineupRow {
                club_id: row.club_id,
                formation: row.formation,
                tactic: row.tactic,
                starters: row.starters,
                bench: row.bench,
                fatigue_threshold: row.fatigue_threshold,
            },
            coach_seen_at: row.last_seen_at,
        })
        .collect())
}

pub async fn record_played(
    connection: &mut PgConnection,
    league_id: Uuid,
    lineups: &[PlayedLineup],
) -> Result<u64, sqlx::Error> {
    if lineups.is_empty() {
        return Ok(0);
    }
    let rows =
        serde_json::to_string(lineups).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    sqlx::query!(
        r#"
        INSERT INTO match_lineups (
            match_id, side, league_id, club_id, formation, tactic, starters, bench, picked_by
        )
        SELECT
            row.match_id, row.side, $1, row.club_id, row.formation, row.tactic,
            row.starters, row.bench, row.picked_by
        FROM jsonb_to_recordset($2::text::jsonb) AS row (
            match_id uuid, side text, club_id uuid, formation text, tactic text,
            starters uuid[], bench uuid[], picked_by text
        )
        "#,
        league_id,
        rows,
    )
    .execute(connection)
    .await
    .map(|result| result.rows_affected())
}

pub async fn locked(
    executor: impl PgExecutor<'_>,
    season_id: Uuid,
    club_id: Uuid,
    lock_until: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM matches
            WHERE season_id = $1
              AND (home_club_id = $2 OR away_club_id = $2)
              AND played_at IS NULL
              AND kickoff_at <= $3
        ) AS "locked!"
        "#,
        season_id,
        club_id,
        lock_until,
    )
    .fetch_one(executor)
    .await
}

pub async fn clear(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM lineups WHERE league_id = $1 AND club_id = $2",
        league_id,
        club_id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderRow {
    pub club_id: Uuid,
    pub minute: i16,
    pub score: String,
    pub off_id: Option<Uuid>,
    pub on_id: Option<Uuid>,
    pub tactic: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewOrder {
    pub minute: i16,
    pub score: &'static str,
    pub off_id: Option<Uuid>,
    pub on_id: Option<Uuid>,
    pub tactic: Option<&'static str>,
}

pub async fn clear_league(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<u64, sqlx::Error> {
    sqlx::query!("DELETE FROM lineups WHERE league_id = $1", league_id)
        .execute(connection)
        .await
        .map(|result| result.rows_affected())
}

pub async fn orders(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_ids: &[Uuid],
) -> Result<Vec<OrderRow>, sqlx::Error> {
    sqlx::query_as!(
        OrderRow,
        r#"
        SELECT club_id, minute, score, off_id, on_id, tactic
        FROM lineup_orders
        WHERE league_id = $1 AND club_id = ANY($2)
        ORDER BY club_id, seq
        "#,
        league_id,
        club_ids,
    )
    .fetch_all(executor)
    .await
}

pub async fn replace_orders(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
    orders: &[NewOrder],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM lineup_orders WHERE league_id = $1 AND club_id = $2",
        league_id,
        club_id,
    )
    .execute(&mut *connection)
    .await?;
    if orders.is_empty() {
        return Ok(());
    }
    let minutes: Vec<i16> = orders.iter().map(|order| order.minute).collect();
    let scores: Vec<&str> = orders.iter().map(|order| order.score).collect();
    let offs: Vec<Option<Uuid>> = orders.iter().map(|order| order.off_id).collect();
    let ons: Vec<Option<Uuid>> = orders.iter().map(|order| order.on_id).collect();
    let tactics: Vec<Option<&str>> = orders.iter().map(|order| order.tactic).collect();
    sqlx::query!(
        r#"
        INSERT INTO lineup_orders (club_id, seq, league_id, minute, score, off_id, on_id, tactic)
        SELECT $2, o.seq::int2, $1, o.minute, o.score, o.off_id, o.on_id, o.tactic
        FROM UNNEST($3::int2[], $4::text[], $5::uuid[], $6::uuid[], $7::text[])
            WITH ORDINALITY AS o (minute, score, off_id, on_id, tactic, seq)
        "#,
        league_id,
        club_id,
        &minutes,
        &scores as &[&str],
        &offs as &[Option<Uuid>],
        &ons as &[Option<Uuid>],
        &tactics as &[Option<&str>],
    )
    .execute(connection)
    .await
    .map(|_| ())
}
