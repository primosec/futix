use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use super::{Ratings, catalog::CatalogPlayerRow};

pub const DOMESTIC: &str = "domestic";
pub const FOREIGN: &str = "foreign";
pub const OPEN: &str = "open";
pub const SOLD: &str = "sold";
pub const UNSOLD: &str = "unsold";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubState {
    pub id: Uuid,
    pub division: i16,
    pub coach_id: Option<Uuid>,
    pub coach_seen_at: Option<DateTime<Utc>>,
    pub balance: i64,
    pub players: i64,
    pub locked: i64,
    pub leading: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LotPlayer {
    pub id: Uuid,
    pub catalog_player_id: Option<Uuid>,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LotRow {
    pub id: Uuid,
    pub player: LotPlayer,
    pub origin: String,
    pub starting_bid: i64,
    pub increment: i64,
    pub opens_at: DateTime<Utc>,
    pub closes_at: DateTime<Utc>,
    pub leader_club_id: Option<Uuid>,
    pub leader_name: Option<String>,
    pub leader_amount: Option<i64>,
    pub seller_club_id: Option<Uuid>,
    pub seller_name: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DueLot {
    pub id: Uuid,
    pub season_id: Uuid,
    pub player_id: Uuid,
    pub leader_club_id: Option<Uuid>,
    pub leader_amount: Option<i64>,
    pub seller_club_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLot {
    pub season_id: Uuid,
    pub player_id: Uuid,
    pub seller_club_id: Option<Uuid>,
    pub origin: &'static str,
    pub starting_bid: i64,
    pub increment: i64,
    pub opens_at: DateTime<Utc>,
    pub closes_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedBid {
    pub club_id: Uuid,
    pub amount: i64,
    pub by_ai: bool,
}

pub async fn lock_league(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended($1::uuid::text, 0))",
        league_id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn club_states(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<Vec<ClubState>, sqlx::Error> {
    sqlx::query_as!(
        ClubState,
        r#"
        SELECT
            c.id, c.division, c.coach_id, u.last_seen_at AS "coach_seen_at?", c.balance,
            (SELECT count(*) FROM players p WHERE p.league_id = c.league_id AND p.club_id = c.id)
                AS "players!",
            (
                (SELECT coalesce(sum(l.leader_amount), 0) FROM auction_lots l
                 WHERE l.league_id = c.league_id AND l.leader_club_id = c.id AND l.status = 'open')
                + (SELECT coalesce(sum(o.amount), 0) FROM transfer_offers o
                   WHERE o.league_id = c.league_id AND o.buyer_club_id = c.id AND o.status = 'pending')
            )::int8 AS "locked!",
            (
                (SELECT count(*) FROM auction_lots l
                 WHERE l.league_id = c.league_id AND l.leader_club_id = c.id AND l.status = 'open')
                + (SELECT count(*) FROM transfer_offers o
                   WHERE o.league_id = c.league_id AND o.buyer_club_id = c.id AND o.status = 'pending')
            ) AS "leading!"
        FROM clubs c
        LEFT JOIN users u ON u.id = c.coach_id
        WHERE c.league_id = $1
        ORDER BY c.id
        "#,
        league_id,
    )
    .fetch_all(connection)
    .await
}

pub async fn day_opened(
    executor: impl PgExecutor<'_>,
    season_id: Uuid,
    day: NaiveDate,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM auction_days WHERE season_id = $1 AND day = $2) AS "opened!""#,
        season_id,
        day,
    )
    .fetch_one(executor)
    .await
}

pub async fn market_due(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    now: DateTime<Utc>,
    absent_since: Option<DateTime<Utc>>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT (
            EXISTS (
                SELECT 1 FROM auction_lots
                WHERE league_id = $1 AND status = 'open' AND closes_at <= $2
            )
            OR EXISTS (
                SELECT 1
                FROM transfer_offers o
                JOIN clubs s ON s.id = o.seller_club_id
                LEFT JOIN users u ON u.id = s.coach_id
                WHERE o.league_id = $1 AND o.status = 'pending'
                  AND (
                      o.expires_at <= $2
                      OR (
                          $3::timestamptz IS NOT NULL
                          AND (s.coach_id IS NULL OR u.last_seen_at IS NULL OR u.last_seen_at < $3)
                      )
                  )
            )
        ) AS "due!"
        "#,
        league_id,
        now,
        absent_since,
    )
    .fetch_one(executor)
    .await
}

pub async fn mark_day(
    connection: &mut PgConnection,
    season_id: Uuid,
    day: NaiveDate,
    lots: i16,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO auction_days (season_id, day, lots) VALUES ($1, $2, $3)",
        season_id,
        day,
        lots,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn free_agents(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<Vec<LotPlayer>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            p.id, p.catalog_player_id, p.name, p.age, p.primary_position, p.alternative_positions,
            p.velocidade, p.finalizacao, p.passe, p.drible, p.defesa, p.fisico, p.goleiro
        FROM players p
        WHERE p.league_id = $1
          AND p.club_id IS NULL
          AND p.retired_at IS NULL
          AND NOT EXISTS (
              SELECT 1 FROM auction_lots l WHERE l.player_id = p.id AND l.status = 'open'
          )
        ORDER BY p.id
        "#,
        league_id,
    )
    .fetch_all(connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| LotPlayer {
            id: row.id,
            catalog_player_id: row.catalog_player_id,
            name: row.name,
            age: row.age,
            primary_position: row.primary_position,
            alternative_positions: row.alternative_positions,
            ratings: Ratings {
                velocidade: row.velocidade,
                finalizacao: row.finalizacao,
                passe: row.passe,
                drible: row.drible,
                defesa: row.defesa,
                fisico: row.fisico,
                goleiro: row.goleiro,
            },
        })
        .collect())
}

pub async fn catalog_count(
    connection: &mut PgConnection,
    league_id: Uuid,
    lowest: i16,
    highest: i16,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "count!"
        FROM catalog_players cp
        WHERE cp.overall BETWEEN $2 AND $3
          AND NOT EXISTS (
              SELECT 1 FROM players p WHERE p.league_id = $1 AND p.catalog_player_id = cp.id
          )
        "#,
        league_id,
        lowest,
        highest,
    )
    .fetch_one(connection)
    .await
}

pub async fn catalog_pick(
    connection: &mut PgConnection,
    league_id: Uuid,
    lowest: i16,
    highest: i16,
    skip: i64,
) -> Result<Option<CatalogPlayerRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT
            cp.id, cp.name, cp.age, cp.primary_position, cp.alternative_positions,
            cp.velocidade, cp.finalizacao, cp.passe, cp.drible, cp.defesa, cp.fisico, cp.goleiro,
            cp.league, cp.team, cp.ceiling
        FROM catalog_players cp
        WHERE cp.overall BETWEEN $2 AND $3
          AND NOT EXISTS (
              SELECT 1 FROM players p WHERE p.league_id = $1 AND p.catalog_player_id = cp.id
          )
        ORDER BY cp.id
        OFFSET $4
        LIMIT 1
        "#,
        league_id,
        lowest,
        highest,
        skip,
    )
    .fetch_optional(connection)
    .await?;
    Ok(row.map(|row| CatalogPlayerRow {
        id: row.id,
        name: row.name,
        age: row.age,
        primary_position: row.primary_position,
        alternative_positions: row.alternative_positions,
        ratings: Ratings {
            velocidade: row.velocidade,
            finalizacao: row.finalizacao,
            passe: row.passe,
            drible: row.drible,
            defesa: row.defesa,
            fisico: row.fisico,
            goleiro: row.goleiro,
        },
        league: row.league,
        team: row.team,
        ceiling: row.ceiling,
    }))
}

pub async fn insert_lot(
    connection: &mut PgConnection,
    league_id: Uuid,
    lot: &NewLot,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        INSERT INTO auction_lots (
            league_id, season_id, player_id, origin, starting_bid, increment, opens_at, closes_at,
            seller_club_id
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id
        "#,
        league_id,
        lot.season_id,
        lot.player_id,
        lot.origin,
        lot.starting_bid,
        lot.increment,
        lot.opens_at,
        lot.closes_at,
        lot.seller_club_id,
    )
    .fetch_one(connection)
    .await
}

pub async fn lots(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    lot_ids: Option<&[Uuid]>,
    closed_since: DateTime<Utc>,
) -> Result<Vec<LotRow>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            l.id, l.origin, l.starting_bid, l.increment, l.opens_at, l.closes_at,
            l.leader_club_id, c.name AS "leader_name?", l.leader_amount, l.status,
            l.seller_club_id, s.name AS "seller_name?",
            p.id AS player_id, p.catalog_player_id, p.name, p.age, p.primary_position,
            p.alternative_positions, p.velocidade, p.finalizacao, p.passe, p.drible, p.defesa,
            p.fisico, p.goleiro
        FROM auction_lots l
        JOIN players p ON p.id = l.player_id
        LEFT JOIN clubs c ON c.id = l.leader_club_id
        LEFT JOIN clubs s ON s.id = l.seller_club_id
        WHERE l.league_id = $1
          AND ($2::uuid[] IS NULL OR l.id = ANY($2))
          AND ($2::uuid[] IS NOT NULL OR l.status = 'open' OR l.closed_at >= $3)
        ORDER BY l.closes_at, l.id
        "#,
        league_id,
        lot_ids,
        closed_since,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| LotRow {
            id: row.id,
            player: LotPlayer {
                id: row.player_id,
                catalog_player_id: row.catalog_player_id,
                name: row.name,
                age: row.age,
                primary_position: row.primary_position,
                alternative_positions: row.alternative_positions,
                ratings: Ratings {
                    velocidade: row.velocidade,
                    finalizacao: row.finalizacao,
                    passe: row.passe,
                    drible: row.drible,
                    defesa: row.defesa,
                    fisico: row.fisico,
                    goleiro: row.goleiro,
                },
            },
            origin: row.origin,
            starting_bid: row.starting_bid,
            increment: row.increment,
            opens_at: row.opens_at,
            closes_at: row.closes_at,
            leader_club_id: row.leader_club_id,
            leader_name: row.leader_name,
            leader_amount: row.leader_amount,
            seller_club_id: row.seller_club_id,
            seller_name: row.seller_name,
            status: row.status,
        })
        .collect())
}

pub async fn lock_lot(
    connection: &mut PgConnection,
    league_id: Uuid,
    lot_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM auction_lots WHERE league_id = $1 AND id = $2 FOR UPDATE",
        league_id,
        lot_id,
    )
    .fetch_optional(connection)
    .await
}

pub async fn due_lots(
    connection: &mut PgConnection,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<DueLot>, sqlx::Error> {
    sqlx::query_as!(
        DueLot,
        r#"
        SELECT id, season_id, player_id, leader_club_id, leader_amount, seller_club_id
        FROM auction_lots
        WHERE league_id = $1 AND status = 'open' AND closes_at <= $2
        ORDER BY closes_at, id
        FOR UPDATE
        "#,
        league_id,
        now,
    )
    .fetch_all(connection)
    .await
}

pub async fn record_bids(
    connection: &mut PgConnection,
    league_id: Uuid,
    lot_id: Uuid,
    bids: &[PlacedBid],
) -> Result<(), sqlx::Error> {
    let Some(last) = bids.last() else {
        return Ok(());
    };
    let clubs: Vec<Uuid> = bids.iter().map(|bid| bid.club_id).collect();
    let amounts: Vec<i64> = bids.iter().map(|bid| bid.amount).collect();
    let by_ai: Vec<bool> = bids.iter().map(|bid| bid.by_ai).collect();
    sqlx::query!(
        r#"
        INSERT INTO auction_bids (lot_id, league_id, club_id, amount, by_ai, placed_at)
        SELECT $1, $2, club_id, amount, by_ai, clock_timestamp()
        FROM UNNEST($3::uuid[], $4::int8[], $5::bool[]) WITH ORDINALITY
            AS bid (club_id, amount, by_ai, position)
        ORDER BY position
        "#,
        lot_id,
        league_id,
        &clubs,
        &amounts,
        &by_ai,
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!(
        "UPDATE auction_lots SET leader_club_id = $2, leader_amount = $3 WHERE id = $1",
        lot_id,
        last.club_id,
        last.amount,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn close_lot(
    connection: &mut PgConnection,
    lot_id: Uuid,
    status: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE auction_lots SET status = $2, closed_at = $3 WHERE id = $1 AND status = 'open'",
        lot_id,
        status,
        now,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn transfer(
    connection: &mut PgConnection,
    league_id: Uuid,
    player_id: Uuid,
    from: Option<Uuid>,
    to: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        UPDATE players SET club_id = $3, condition = 100, idle_matches = 0, updated_at = now()
        WHERE league_id = $1 AND id = $2 AND club_id IS NOT DISTINCT FROM $4
        "#,
        league_id,
        player_id,
        to,
        from,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn on_sale(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT player_id FROM auction_lots
        WHERE league_id = $1 AND seller_club_id = $2 AND status = 'open'
        "#,
        league_id,
        club_id,
    )
    .fetch_all(connection)
    .await
}

pub async fn market_busy(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT (
            EXISTS (SELECT 1 FROM auction_lots WHERE league_id = $1 AND status = 'open')
            OR EXISTS (SELECT 1 FROM transfer_offers WHERE league_id = $1 AND status = 'pending')
        ) AS "busy!"
        "#,
        league_id,
    )
    .fetch_one(executor)
    .await
}

pub async fn in_open_lot(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    player_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM auction_lots WHERE league_id = $1 AND player_id = $2 AND status = 'open'
        ) AS "open!"
        "#,
        league_id,
        player_id,
    )
    .fetch_one(executor)
    .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveLeague {
    pub id: Uuid,
    pub source_league: String,
    pub preparation_started_at: DateTime<Utc>,
    pub season_id: Uuid,
    pub season_number: i16,
    pub starts_on: NaiveDate,
}

pub async fn active_leagues(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<ActiveLeague>, sqlx::Error> {
    sqlx::query_as!(
        ActiveLeague,
        r#"
        SELECT
            l.id, l.source_league, l.preparation_started_at AS "preparation_started_at!",
            s.id AS season_id, s.number AS season_number, s.starts_on
        FROM leagues l
        JOIN seasons s ON s.league_id = l.id
        WHERE l.status IN ('preparation', 'season')
          AND s.number = (SELECT max(number) FROM seasons WHERE league_id = l.id)
        ORDER BY l.id
        "#,
    )
    .fetch_all(executor)
    .await
}

pub async fn locked_by(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT (
            (SELECT coalesce(sum(leader_amount), 0) FROM auction_lots
             WHERE league_id = $1 AND leader_club_id = $2 AND status = 'open')
            + (SELECT coalesce(sum(amount), 0) FROM transfer_offers
               WHERE league_id = $1 AND buyer_club_id = $2 AND status = 'pending')
        )::int8 AS "locked!"
        "#,
        league_id,
        club_id,
    )
    .fetch_one(executor)
    .await
}

pub async fn active_league(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<Option<ActiveLeague>, sqlx::Error> {
    sqlx::query_as!(
        ActiveLeague,
        r#"
        SELECT
            l.id, l.source_league, l.preparation_started_at AS "preparation_started_at!",
            s.id AS season_id, s.number AS season_number, s.starts_on
        FROM leagues l
        JOIN seasons s ON s.league_id = l.id
        WHERE l.id = $1
          AND l.status IN ('preparation', 'season')
          AND s.number = (SELECT max(number) FROM seasons WHERE league_id = l.id)
        "#,
        league_id,
    )
    .fetch_optional(executor)
    .await
}
