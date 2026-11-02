use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

pub const LEAGUE: &str = "league";
pub const CUP: &str = "cup";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeasonClub {
    pub club_id: Uuid,
    pub division: i16,
    pub draw_rank: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewFixture {
    pub division: i16,
    pub round: i16,
    pub slot: i16,
    pub kickoff_at: DateTime<Utc>,
    pub home_club_id: Uuid,
    pub away_club_id: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewCupSlot {
    pub round: i16,
    pub slot: i16,
    pub kickoff_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeasonRow {
    pub id: Uuid,
    pub number: i16,
    pub starts_on: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchRow {
    pub id: Uuid,
    pub competition: String,
    pub division: i16,
    pub round: i16,
    pub slot: i16,
    pub kickoff_at: DateTime<Utc>,
    pub home_club_id: Option<Uuid>,
    pub home_name: Option<String>,
    pub away_club_id: Option<Uuid>,
    pub away_name: Option<String>,
}

pub async fn insert(
    connection: &mut PgConnection,
    league_id: Uuid,
    number: i16,
    starts_on: NaiveDate,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO seasons (league_id, number, starts_on) VALUES ($1, $2, $3) RETURNING id",
        league_id,
        number,
        starts_on,
    )
    .fetch_one(connection)
    .await
}

pub async fn insert_clubs(
    connection: &mut PgConnection,
    league_id: Uuid,
    season_id: Uuid,
    clubs: &[SeasonClub],
) -> Result<u64, sqlx::Error> {
    let ids: Vec<Uuid> = clubs.iter().map(|club| club.club_id).collect();
    let divisions: Vec<i16> = clubs.iter().map(|club| club.division).collect();
    let ranks: Vec<i16> = clubs.iter().map(|club| club.draw_rank).collect();
    let result = sqlx::query!(
        r#"
        INSERT INTO season_clubs (league_id, season_id, club_id, division, draw_rank)
        SELECT $1, $2, club_id, division, draw_rank
        FROM UNNEST($3::uuid[], $4::int2[], $5::int2[]) AS input (club_id, division, draw_rank)
        "#,
        league_id,
        season_id,
        &ids,
        &divisions,
        &ranks,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn insert_fixtures(
    connection: &mut PgConnection,
    league_id: Uuid,
    season_id: Uuid,
    fixtures: &[NewFixture],
) -> Result<u64, sqlx::Error> {
    let divisions: Vec<i16> = fixtures.iter().map(|fixture| fixture.division).collect();
    let rounds: Vec<i16> = fixtures.iter().map(|fixture| fixture.round).collect();
    let slots: Vec<i16> = fixtures.iter().map(|fixture| fixture.slot).collect();
    let kickoffs: Vec<DateTime<Utc>> = fixtures.iter().map(|fixture| fixture.kickoff_at).collect();
    let homes: Vec<Uuid> = fixtures
        .iter()
        .map(|fixture| fixture.home_club_id)
        .collect();
    let aways: Vec<Uuid> = fixtures
        .iter()
        .map(|fixture| fixture.away_club_id)
        .collect();
    let result = sqlx::query!(
        r#"
        INSERT INTO matches (
            league_id, season_id, competition, division, round, slot, kickoff_at, home_club_id, away_club_id
        )
        SELECT $1, $2, $3, division, round, slot, kickoff_at, home_club_id, away_club_id
        FROM UNNEST($4::int2[], $5::int2[], $6::int2[], $7::timestamptz[], $8::uuid[], $9::uuid[])
            AS input (division, round, slot, kickoff_at, home_club_id, away_club_id)
        "#,
        league_id,
        season_id,
        LEAGUE,
        &divisions,
        &rounds,
        &slots,
        &kickoffs,
        &homes,
        &aways,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn insert_cup_slots(
    connection: &mut PgConnection,
    league_id: Uuid,
    season_id: Uuid,
    slots: &[NewCupSlot],
) -> Result<u64, sqlx::Error> {
    let rounds: Vec<i16> = slots.iter().map(|slot| slot.round).collect();
    let numbers: Vec<i16> = slots.iter().map(|slot| slot.slot).collect();
    let kickoffs: Vec<DateTime<Utc>> = slots.iter().map(|slot| slot.kickoff_at).collect();
    let result = sqlx::query!(
        r#"
        INSERT INTO matches (league_id, season_id, competition, division, round, slot, kickoff_at)
        SELECT $1, $2, $3, 1, round, slot, kickoff_at
        FROM UNNEST($4::int2[], $5::int2[], $6::timestamptz[]) AS input (round, slot, kickoff_at)
        "#,
        league_id,
        season_id,
        CUP,
        &rounds,
        &numbers,
        &kickoffs,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn current(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<Option<SeasonRow>, sqlx::Error> {
    sqlx::query_as!(
        SeasonRow,
        r#"
        SELECT id, number, starts_on FROM seasons
        WHERE league_id = $1
        ORDER BY number DESC
        LIMIT 1
        "#,
        league_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn matches(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    season_id: Uuid,
    division: Option<i16>,
    club_id: Option<Uuid>,
) -> Result<Vec<MatchRow>, sqlx::Error> {
    sqlx::query_as!(
        MatchRow,
        r#"
        SELECT
            m.id, m.competition, m.division, m.round, m.slot, m.kickoff_at,
            m.home_club_id, h.name AS "home_name?", m.away_club_id, a.name AS "away_name?"
        FROM matches m
        LEFT JOIN clubs h ON h.id = m.home_club_id
        LEFT JOIN clubs a ON a.id = m.away_club_id
        WHERE m.league_id = $1
          AND m.season_id = $2
          AND ($3::int2 IS NULL OR m.division = $3)
          AND ($4::uuid IS NULL OR m.home_club_id = $4 OR m.away_club_id = $4)
        ORDER BY m.kickoff_at, m.division, m.round, m.slot
        "#,
        league_id,
        season_id,
        division,
        club_id,
    )
    .fetch_all(executor)
    .await
}
