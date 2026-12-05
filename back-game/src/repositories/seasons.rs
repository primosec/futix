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
    pub home_goals: Option<i16>,
    pub away_goals: Option<i16>,
    pub home_penalties: Option<i16>,
    pub away_penalties: Option<i16>,
    pub played_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeasonLock {
    pub id: Uuid,
    pub number: i16,
    pub starts_on: NaiveDate,
    pub days_played: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonClubRow {
    pub club_id: Uuid,
    pub name: String,
    pub division: i16,
    pub draw_rank: i16,
    pub cup_seed: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayMatch {
    pub id: Uuid,
    pub competition: String,
    pub home_club_id: Uuid,
    pub away_club_id: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchResult {
    pub id: Uuid,
    pub home_goals: i16,
    pub away_goals: i16,
    pub home_penalties: Option<i16>,
    pub away_penalties: Option<i16>,
    pub home_chances: i16,
    pub away_chances: i16,
    pub home_shots_on_target: i16,
    pub away_shots_on_target: i16,
    pub home_possession: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeagueResult {
    pub division: i16,
    pub home_club_id: Uuid,
    pub away_club_id: Uuid,
    pub home_goals: i16,
    pub away_goals: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CupMatch {
    pub id: Uuid,
    pub round: i16,
    pub home_club_id: Option<Uuid>,
    pub away_club_id: Option<Uuid>,
    pub home_goals: Option<i16>,
    pub away_goals: Option<i16>,
    pub home_penalties: Option<i16>,
    pub away_penalties: Option<i16>,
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

pub async fn by_number(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    number: i16,
) -> Result<Option<SeasonRow>, sqlx::Error> {
    sqlx::query_as!(
        SeasonRow,
        "SELECT id, number, starts_on FROM seasons WHERE league_id = $1 AND number = $2",
        league_id,
        number,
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
            m.home_club_id, h.name AS "home_name?", m.away_club_id, a.name AS "away_name?",
            m.home_goals, m.away_goals, m.home_penalties, m.away_penalties, m.played_at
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

pub async fn starting_leagues(
    executor: impl PgExecutor<'_>,
    today: NaiveDate,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT l.id
        FROM leagues l
        JOIN seasons s ON s.league_id = l.id
        WHERE l.status = 'preparation'
          AND s.starts_on <= $1
          AND s.number = (SELECT max(number) FROM seasons WHERE league_id = l.id)
        ORDER BY l.id
        "#,
        today,
    )
    .fetch_all(executor)
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayingLeague {
    pub id: Uuid,
    pub next_day: NaiveDate,
}

pub async fn playing_leagues(
    executor: impl PgExecutor<'_>,
    season_days: i16,
) -> Result<Vec<PlayingLeague>, sqlx::Error> {
    sqlx::query_as!(
        PlayingLeague,
        r#"
        SELECT l.id, (s.starts_on + s.days_played::int4) AS "next_day!"
        FROM leagues l
        JOIN seasons s ON s.league_id = l.id
        WHERE l.status = 'season'
          AND s.days_played < $1
          AND s.number = (SELECT max(number) FROM seasons WHERE league_id = l.id)
        ORDER BY l.id
        "#,
        season_days,
    )
    .fetch_all(executor)
    .await
}

pub async fn finished_leagues(
    executor: impl PgExecutor<'_>,
    season_days: i16,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT l.id
        FROM leagues l
        JOIN seasons s ON s.league_id = l.id
        WHERE l.status = 'season'
          AND s.days_played >= $1
          AND s.number = (SELECT max(number) FROM seasons WHERE league_id = l.id)
        ORDER BY l.id
        "#,
        season_days,
    )
    .fetch_all(executor)
    .await
}

pub async fn lock_current(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<Option<SeasonLock>, sqlx::Error> {
    sqlx::query_as!(
        SeasonLock,
        r#"
        SELECT id, number, starts_on, days_played FROM seasons
        WHERE league_id = $1
        ORDER BY number DESC
        LIMIT 1
        FOR UPDATE
        "#,
        league_id,
    )
    .fetch_optional(connection)
    .await
}

pub async fn advance_day(
    connection: &mut PgConnection,
    season_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE seasons SET days_played = days_played + 1 WHERE id = $1",
        season_id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn season_clubs(
    executor: impl PgExecutor<'_>,
    season_id: Uuid,
) -> Result<Vec<SeasonClubRow>, sqlx::Error> {
    sqlx::query_as!(
        SeasonClubRow,
        r#"
        SELECT sc.club_id, c.name, sc.division, sc.draw_rank, sc.cup_seed
        FROM season_clubs sc
        JOIN clubs c ON c.id = sc.club_id
        WHERE sc.season_id = $1
        ORDER BY sc.division, sc.draw_rank
        "#,
        season_id,
    )
    .fetch_all(executor)
    .await
}

pub async fn day_matches(
    connection: &mut PgConnection,
    season_id: Uuid,
    kickoff_at: DateTime<Utc>,
) -> Result<Vec<DayMatch>, sqlx::Error> {
    sqlx::query_as!(
        DayMatch,
        r#"
        SELECT id, competition, home_club_id AS "home_club_id!", away_club_id AS "away_club_id!"
        FROM matches
        WHERE season_id = $1 AND kickoff_at = $2 AND played_at IS NULL AND home_club_id IS NOT NULL
        ORDER BY division, competition DESC, round, slot
        "#,
        season_id,
        kickoff_at,
    )
    .fetch_all(connection)
    .await
}

pub async fn record_results(
    connection: &mut PgConnection,
    played_at: DateTime<Utc>,
    results: &[MatchResult],
) -> Result<u64, sqlx::Error> {
    let ids: Vec<Uuid> = results.iter().map(|result| result.id).collect();
    let home_goals: Vec<i16> = results.iter().map(|result| result.home_goals).collect();
    let away_goals: Vec<i16> = results.iter().map(|result| result.away_goals).collect();
    let home_penalties: Vec<Option<i16>> =
        results.iter().map(|result| result.home_penalties).collect();
    let away_penalties: Vec<Option<i16>> =
        results.iter().map(|result| result.away_penalties).collect();
    let stat = |pick: fn(&MatchResult) -> i16| results.iter().map(pick).collect::<Vec<i16>>();
    let result = sqlx::query!(
        r#"
        UPDATE matches m
        SET home_goals = r.home_goals, away_goals = r.away_goals,
            home_penalties = r.home_penalties, away_penalties = r.away_penalties, played_at = $1,
            home_chances = r.home_chances, away_chances = r.away_chances,
            home_shots_on_target = r.home_shots, away_shots_on_target = r.away_shots,
            home_possession = r.home_possession
        FROM UNNEST(
            $2::uuid[], $3::int2[], $4::int2[], $5::int2[], $6::int2[],
            $7::int2[], $8::int2[], $9::int2[], $10::int2[], $11::int2[]
        ) AS r (
            id, home_goals, away_goals, home_penalties, away_penalties,
            home_chances, away_chances, home_shots, away_shots, home_possession
        )
        WHERE m.id = r.id AND m.played_at IS NULL
        "#,
        played_at,
        &ids,
        &home_goals,
        &away_goals,
        &home_penalties as &[Option<i16>],
        &away_penalties as &[Option<i16>],
        &stat(|result| result.home_chances),
        &stat(|result| result.away_chances),
        &stat(|result| result.home_shots_on_target),
        &stat(|result| result.away_shots_on_target),
        &stat(|result| result.home_possession),
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn league_results(
    executor: impl PgExecutor<'_>,
    season_id: Uuid,
    last_round: i16,
) -> Result<Vec<LeagueResult>, sqlx::Error> {
    sqlx::query_as!(
        LeagueResult,
        r#"
        SELECT
            division, home_club_id AS "home_club_id!", away_club_id AS "away_club_id!",
            home_goals AS "home_goals!", away_goals AS "away_goals!"
        FROM matches
        WHERE season_id = $1 AND competition = 'league' AND round <= $2 AND played_at IS NOT NULL
        ORDER BY division, round, slot
        "#,
        season_id,
        last_round,
    )
    .fetch_all(executor)
    .await
}

pub async fn cup_matches(
    connection: &mut PgConnection,
    season_id: Uuid,
) -> Result<Vec<CupMatch>, sqlx::Error> {
    sqlx::query_as!(
        CupMatch,
        r#"
        SELECT
            id, round, home_club_id, away_club_id,
            home_goals, away_goals, home_penalties, away_penalties
        FROM matches
        WHERE season_id = $1 AND competition = 'cup'
        ORDER BY round, slot
        "#,
        season_id,
    )
    .fetch_all(connection)
    .await
}

pub async fn set_cup_seeds(
    connection: &mut PgConnection,
    season_id: Uuid,
    seeds: &[(Uuid, i16)],
) -> Result<u64, sqlx::Error> {
    let clubs: Vec<Uuid> = seeds.iter().map(|(club, _)| *club).collect();
    let numbers: Vec<i16> = seeds.iter().map(|(_, seed)| *seed).collect();
    let result = sqlx::query!(
        r#"
        UPDATE season_clubs sc SET cup_seed = s.seed
        FROM UNNEST($2::uuid[], $3::int2[]) AS s (club_id, seed)
        WHERE sc.season_id = $1 AND sc.club_id = s.club_id
        "#,
        season_id,
        &clubs,
        &numbers,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn fill_cup_ties(
    connection: &mut PgConnection,
    ties: &[(Uuid, Uuid, Uuid)],
) -> Result<u64, sqlx::Error> {
    let ids: Vec<Uuid> = ties.iter().map(|(id, _, _)| *id).collect();
    let homes: Vec<Uuid> = ties.iter().map(|(_, home, _)| *home).collect();
    let aways: Vec<Uuid> = ties.iter().map(|(_, _, away)| *away).collect();
    let result = sqlx::query!(
        r#"
        UPDATE matches m SET home_club_id = t.home, away_club_id = t.away
        FROM UNNEST($1::uuid[], $2::uuid[], $3::uuid[]) AS t (id, home, away)
        WHERE m.id = t.id AND m.home_club_id IS NULL
        "#,
        &ids,
        &homes,
        &aways,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinalStanding {
    pub club_id: Uuid,
    pub position: i16,
    pub league_prize: i64,
    pub cup_prize: i64,
}

pub async fn record_budgets(
    connection: &mut PgConnection,
    season_id: Uuid,
    budgets: &[(Uuid, i64)],
) -> Result<u64, sqlx::Error> {
    let clubs: Vec<Uuid> = budgets.iter().map(|(club, _)| *club).collect();
    let amounts: Vec<i64> = budgets.iter().map(|(_, amount)| *amount).collect();
    let result = sqlx::query!(
        r#"
        UPDATE season_clubs sc SET fixed_budget = b.amount
        FROM UNNEST($2::uuid[], $3::int8[]) AS b (club_id, amount)
        WHERE sc.season_id = $1 AND sc.club_id = b.club_id
        "#,
        season_id,
        &clubs,
        &amounts,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn record_final(
    connection: &mut PgConnection,
    season_id: Uuid,
    standings: &[FinalStanding],
) -> Result<u64, sqlx::Error> {
    let clubs: Vec<Uuid> = standings.iter().map(|row| row.club_id).collect();
    let positions: Vec<i16> = standings.iter().map(|row| row.position).collect();
    let league: Vec<i64> = standings.iter().map(|row| row.league_prize).collect();
    let cup: Vec<i64> = standings.iter().map(|row| row.cup_prize).collect();
    let result = sqlx::query!(
        r#"
        UPDATE season_clubs sc
        SET final_position = f.position, league_prize = f.league_prize, cup_prize = f.cup_prize
        FROM UNNEST($2::uuid[], $3::int2[], $4::int8[], $5::int8[])
            AS f (club_id, position, league_prize, cup_prize)
        WHERE sc.season_id = $1 AND sc.club_id = f.club_id
        "#,
        season_id,
        &clubs,
        &positions,
        &league,
        &cup,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn away_matches(
    connection: &mut PgConnection,
    season_id: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<(Uuid, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT away_club_id AS "club_id!", count(*) AS "matches!"
        FROM matches
        WHERE season_id = $1 AND played_at IS NOT NULL AND kickoff_at BETWEEN $2 AND $3
        GROUP BY away_club_id
        "#,
        season_id,
        from,
        to,
    )
    .fetch_all(connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.club_id, row.matches))
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinalRow {
    pub club_id: Uuid,
    pub division: i16,
    pub position: i16,
    pub league_prize: i64,
    pub cup_prize: i64,
}

pub async fn final_standings(
    executor: impl PgExecutor<'_>,
    season_id: Uuid,
) -> Result<Vec<FinalRow>, sqlx::Error> {
    sqlx::query_as!(
        FinalRow,
        r#"
        SELECT
            club_id, division, final_position AS "position!",
            league_prize AS "league_prize!", cup_prize AS "cup_prize!"
        FROM season_clubs
        WHERE season_id = $1 AND final_position IS NOT NULL
        ORDER BY division, final_position
        "#,
        season_id,
    )
    .fetch_all(executor)
    .await
}
