use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

pub const DAY_CONSTRAINT: &str = "uq_friendlies_day";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewFriendly {
    pub season_id: Uuid,
    pub home_club_id: Uuid,
    pub away_club_id: Uuid,
    pub played_on: NaiveDate,
    pub played_at: DateTime<Utc>,
    pub home_formation: &'static str,
    pub home_tactic: &'static str,
    pub away_formation: &'static str,
    pub away_tactic: &'static str,
    pub home_goals: i16,
    pub away_goals: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendlyRow {
    pub id: Uuid,
    pub played_at: DateTime<Utc>,
    pub home_club_id: Uuid,
    pub home_name: String,
    pub home_formation: String,
    pub home_tactic: String,
    pub home_goals: i16,
    pub away_club_id: Uuid,
    pub away_name: String,
    pub away_formation: String,
    pub away_tactic: String,
    pub away_goals: i16,
}

pub async fn insert(
    connection: &mut PgConnection,
    league_id: Uuid,
    friendly: &NewFriendly,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        INSERT INTO friendlies (
            league_id, season_id, home_club_id, away_club_id, played_on, played_at,
            home_formation, home_tactic, away_formation, away_tactic, home_goals, away_goals
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        RETURNING id
        "#,
        league_id,
        friendly.season_id,
        friendly.home_club_id,
        friendly.away_club_id,
        friendly.played_on,
        friendly.played_at,
        friendly.home_formation,
        friendly.home_tactic,
        friendly.away_formation,
        friendly.away_tactic,
        friendly.home_goals,
        friendly.away_goals,
    )
    .fetch_one(connection)
    .await
}

pub async fn played_on(
    executor: impl PgExecutor<'_>,
    season_id: Uuid,
    club_id: Uuid,
    day: NaiveDate,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM friendlies
            WHERE season_id = $1 AND home_club_id = $2 AND played_on = $3
        ) AS "played!"
        "#,
        season_id,
        club_id,
        day,
    )
    .fetch_one(executor)
    .await
}

pub async fn of_club(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    season_id: Uuid,
    club_id: Uuid,
) -> Result<Vec<FriendlyRow>, sqlx::Error> {
    sqlx::query_as!(
        FriendlyRow,
        r#"
        SELECT
            f.id, f.played_at,
            f.home_club_id, h.name AS home_name, f.home_formation, f.home_tactic, f.home_goals,
            f.away_club_id, a.name AS away_name, f.away_formation, f.away_tactic, f.away_goals
        FROM friendlies f
        JOIN clubs h ON h.id = f.home_club_id
        JOIN clubs a ON a.id = f.away_club_id
        WHERE f.league_id = $1
          AND f.season_id = $2
          AND (f.home_club_id = $3 OR f.away_club_id = $3)
        ORDER BY f.played_at DESC, f.id DESC
        "#,
        league_id,
        season_id,
        club_id,
    )
    .fetch_all(executor)
    .await
}
