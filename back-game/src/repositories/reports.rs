use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use super::seasons::MatchRow;

pub const GOAL: &str = "goal";
pub const INJURY: &str = "injury";
pub const SUBSTITUTION: &str = "substitution";
pub const TACTIC: &str = "tactic";
pub const BY_INJURY: &str = "injury";
pub const BY_ORDER: &str = "order";
pub const BY_FATIGUE: &str = "fatigue";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewEvent {
    pub match_id: Uuid,
    pub seq: i16,
    pub minute: i16,
    pub side: &'static str,
    pub kind: &'static str,
    pub player_id: Option<Uuid>,
    pub other_player_id: Option<Uuid>,
    pub reason: Option<&'static str>,
    pub tactic: Option<&'static str>,
    pub matches_out: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRow {
    pub minute: i16,
    pub side: String,
    pub kind: String,
    pub player_id: Option<Uuid>,
    pub player_name: Option<String>,
    pub other_player_id: Option<Uuid>,
    pub other_name: Option<String>,
    pub reason: Option<String>,
    pub tactic: Option<String>,
    pub matches_out: Option<i16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatsRow {
    pub home_chances: i16,
    pub away_chances: i16,
    pub home_shots_on_target: i16,
    pub away_shots_on_target: i16,
    pub home_possession: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayedLineupRow {
    pub side: String,
    pub club_id: Uuid,
    pub formation: String,
    pub tactic: String,
    pub starters: Vec<Uuid>,
    pub bench: Vec<Uuid>,
    pub picked_by: String,
}

pub async fn record_events(
    connection: &mut PgConnection,
    league_id: Uuid,
    events: &[NewEvent],
) -> Result<u64, sqlx::Error> {
    if events.is_empty() {
        return Ok(0);
    }
    let matches: Vec<Uuid> = events.iter().map(|event| event.match_id).collect();
    let seqs: Vec<i16> = events.iter().map(|event| event.seq).collect();
    let minutes: Vec<i16> = events.iter().map(|event| event.minute).collect();
    let sides: Vec<&str> = events.iter().map(|event| event.side).collect();
    let kinds: Vec<&str> = events.iter().map(|event| event.kind).collect();
    let players: Vec<Option<Uuid>> = events.iter().map(|event| event.player_id).collect();
    let others: Vec<Option<Uuid>> = events.iter().map(|event| event.other_player_id).collect();
    let reasons: Vec<Option<&str>> = events.iter().map(|event| event.reason).collect();
    let tactics: Vec<Option<&str>> = events.iter().map(|event| event.tactic).collect();
    let out: Vec<Option<i16>> = events.iter().map(|event| event.matches_out).collect();
    let result = sqlx::query!(
        r#"
        INSERT INTO match_events (
            match_id, seq, league_id, minute, side, kind, player_id, other_player_id,
            reason, tactic, matches_out
        )
        SELECT match_id, seq, $1, minute, side, kind, player_id, other_player_id,
               reason, tactic, matches_out
        FROM UNNEST(
            $2::uuid[], $3::int2[], $4::int2[], $5::text[], $6::text[], $7::uuid[], $8::uuid[],
            $9::text[], $10::text[], $11::int2[]
        ) AS e (
            match_id, seq, minute, side, kind, player_id, other_player_id,
            reason, tactic, matches_out
        )
        "#,
        league_id,
        &matches,
        &seqs,
        &minutes,
        &sides as &[&str],
        &kinds as &[&str],
        &players as &[Option<Uuid>],
        &others as &[Option<Uuid>],
        &reasons as &[Option<&str>],
        &tactics as &[Option<&str>],
        &out as &[Option<i16>],
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn find_match(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    match_id: Uuid,
) -> Result<Option<MatchRow>, sqlx::Error> {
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
        WHERE m.league_id = $1 AND m.id = $2
        "#,
        league_id,
        match_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn stats(
    executor: impl PgExecutor<'_>,
    match_id: Uuid,
) -> Result<Option<StatsRow>, sqlx::Error> {
    sqlx::query_as!(
        StatsRow,
        r#"
        SELECT
            home_chances AS "home_chances!", away_chances AS "away_chances!",
            home_shots_on_target AS "home_shots_on_target!",
            away_shots_on_target AS "away_shots_on_target!",
            home_possession AS "home_possession!"
        FROM matches
        WHERE id = $1 AND home_chances IS NOT NULL
        "#,
        match_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn events(
    executor: impl PgExecutor<'_>,
    match_id: Uuid,
) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as!(
        EventRow,
        r#"
        SELECT
            e.minute, e.side, e.kind, e.player_id, p.name AS "player_name?",
            e.other_player_id, o.name AS "other_name?", e.reason, e.tactic, e.matches_out
        FROM match_events e
        LEFT JOIN players p ON p.id = e.player_id
        LEFT JOIN players o ON o.id = e.other_player_id
        WHERE e.match_id = $1
        ORDER BY e.seq
        "#,
        match_id,
    )
    .fetch_all(executor)
    .await
}

pub async fn played_lineups(
    executor: impl PgExecutor<'_>,
    match_id: Uuid,
) -> Result<Vec<PlayedLineupRow>, sqlx::Error> {
    sqlx::query_as!(
        PlayedLineupRow,
        r#"
        SELECT side, club_id, formation, tactic, starters, bench, picked_by
        FROM match_lineups
        WHERE match_id = $1
        ORDER BY side DESC
        "#,
        match_id,
    )
    .fetch_all(executor)
    .await
}

pub async fn last_played(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT last.id AS "id!"
        FROM (
            (SELECT id, kickoff_at FROM matches
             WHERE league_id = $1 AND home_club_id = $2 AND played_at IS NOT NULL
             ORDER BY kickoff_at DESC LIMIT 1)
            UNION ALL
            (SELECT id, kickoff_at FROM matches
             WHERE league_id = $1 AND away_club_id = $2 AND played_at IS NOT NULL
             ORDER BY kickoff_at DESC LIMIT 1)
        ) AS last
        ORDER BY last.kickoff_at DESC
        LIMIT 1
        "#,
        league_id,
        club_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn player_names(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    player_ids: &[Uuid],
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT id, name FROM players WHERE league_id = $1 AND id = ANY($2)",
        league_id,
        player_ids,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row.name)).collect())
}
