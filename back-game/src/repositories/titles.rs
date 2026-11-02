use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewTitle {
    pub competition: &'static str,
    pub division: i16,
    pub club_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleRow {
    pub season: i16,
    pub competition: String,
    pub division: i16,
    pub club_id: Uuid,
    pub club_name: String,
    pub coach_id: Option<Uuid>,
    pub coach_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrophyRow {
    pub league_id: Uuid,
    pub league_name: String,
    pub season: i16,
    pub competition: String,
    pub division: i16,
    pub club_name: String,
}

pub async fn record(
    connection: &mut PgConnection,
    league_id: Uuid,
    season_id: Uuid,
    titles: &[NewTitle],
) -> Result<u64, sqlx::Error> {
    let competitions: Vec<&str> = titles.iter().map(|title| title.competition).collect();
    let divisions: Vec<i16> = titles.iter().map(|title| title.division).collect();
    let clubs: Vec<Uuid> = titles.iter().map(|title| title.club_id).collect();
    let result = sqlx::query!(
        r#"
        INSERT INTO titles (league_id, season_id, competition, division, club_id, club_name, coach_id)
        SELECT $1, $2, t.competition, t.division, c.id, c.name, c.coach_id
        FROM UNNEST($3::text[], $4::int2[], $5::uuid[]) AS t (competition, division, club_id)
        JOIN clubs c ON c.league_id = $1 AND c.id = t.club_id
        ON CONFLICT ON CONSTRAINT uq_titles_season DO NOTHING
        "#,
        league_id,
        season_id,
        &competitions as &[&str],
        &divisions,
        &clubs,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn of_league(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<Vec<TitleRow>, sqlx::Error> {
    sqlx::query_as!(
        TitleRow,
        r#"
        SELECT
            s.number AS season, t.competition, t.division, t.club_id, t.club_name,
            t.coach_id, u.display_name AS "coach_name?"
        FROM titles t
        JOIN seasons s ON s.id = t.season_id
        LEFT JOIN users u ON u.id = t.coach_id
        WHERE t.league_id = $1
        ORDER BY s.number DESC, t.competition DESC, t.division
        "#,
        league_id,
    )
    .fetch_all(executor)
    .await
}

pub async fn of_coach(
    executor: impl PgExecutor<'_>,
    coach_id: Uuid,
) -> Result<Vec<TrophyRow>, sqlx::Error> {
    sqlx::query_as!(
        TrophyRow,
        r#"
        SELECT
            t.league_id, l.name AS league_name, s.number AS season, t.competition, t.division,
            t.club_name
        FROM titles t
        JOIN seasons s ON s.id = t.season_id
        JOIN leagues l ON l.id = t.league_id
        WHERE t.coach_id = $1
        ORDER BY t.created_at DESC, t.id DESC
        "#,
        coach_id,
    )
    .fetch_all(executor)
    .await
}
