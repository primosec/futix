use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use super::{Ratings, cards::StoredCard};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filter<'a> {
    pub name: Option<&'a str>,
    pub league: Option<&'a str>,
    pub team: Option<&'a str>,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryRow {
    pub id: Uuid,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub overall: i16,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub created: bool,
    pub edited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPage {
    pub total: i64,
    pub rows: Vec<SummaryRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorRow {
    pub id: Uuid,
    pub ea_id: Option<i32>,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub ea_overall: Option<i16>,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub ceiling: Option<i16>,
    pub card: StoredCard,
    pub edited_at: Option<DateTime<Utc>>,
    pub leagues: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub overall: i16,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub ceiling: Option<i16>,
    pub card: StoredCard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub imported: bool,
    pub leagues: i64,
}

pub async fn search(
    executor: impl PgExecutor<'_>,
    filter: Filter<'_>,
) -> Result<SearchPage, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            id, name, age, primary_position, overall, nation, league, team,
            ea_id IS NULL AS "created!", edited_at IS NOT NULL AS "edited!",
            count(*) OVER () AS "total!"
        FROM catalog_players
        WHERE ($1::text IS NULL OR strpos(lower(name), lower($1)) > 0)
          AND ($2::text IS NULL OR league = $2)
          AND ($3::text IS NULL OR team = $3)
        ORDER BY name, id
        LIMIT $4 OFFSET $5
        "#,
        filter.name,
        filter.league,
        filter.team,
        filter.limit,
        filter.offset,
    )
    .fetch_all(executor)
    .await?;
    Ok(SearchPage {
        total: rows.first().map_or(0, |row| row.total),
        rows: rows
            .into_iter()
            .map(|row| SummaryRow {
                id: row.id,
                name: row.name,
                age: row.age,
                primary_position: row.primary_position,
                overall: row.overall,
                nation: row.nation,
                league: row.league,
                team: row.team,
                created: row.created,
                edited: row.edited,
            })
            .collect(),
    })
}

pub async fn find(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<EditorRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT
            cp.id, cp.ea_id, cp.name, cp.age, cp.primary_position, cp.alternative_positions,
            cp.velocidade, cp.finalizacao, cp.passe, cp.drible, cp.defesa, cp.fisico, cp.goleiro,
            cp.ea_overall, cp.nation, cp.league, cp.team, cp.ceiling,
            cp.detailed, cp.goalkeeping, cp.weak_foot, cp.skill_moves, cp.preferred_foot,
            cp.height_cm, cp.weight_kg, cp.play_styles, cp.edited_at,
            (SELECT count(DISTINCT p.league_id) FROM players p WHERE p.catalog_player_id = cp.id)
                AS "leagues!"
        FROM catalog_players cp
        WHERE cp.id = $1
        "#,
        id,
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| EditorRow {
        id: row.id,
        ea_id: row.ea_id,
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
        ea_overall: row.ea_overall,
        nation: row.nation,
        league: row.league,
        team: row.team,
        ceiling: row.ceiling,
        card: StoredCard {
            detailed: row.detailed,
            goalkeeping: row.goalkeeping,
            weak_foot: row.weak_foot,
            skill_moves: row.skill_moves,
            preferred_foot: row.preferred_foot,
            height_cm: row.height_cm,
            weight_kg: row.weight_kg,
            play_styles: row.play_styles,
        },
        edited_at: row.edited_at,
        leagues: row.leagues,
    }))
}

pub async fn insert(
    executor: impl PgExecutor<'_>,
    draft: &Draft,
    editor: Uuid,
    now: DateTime<Utc>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        INSERT INTO catalog_players (
            name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro, overall,
            nation, league, team, ceiling,
            detailed, goalkeeping, weak_foot, skill_moves, preferred_foot, height_cm, weight_kg,
            play_styles, edited_at, edited_by, source
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
            $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, 'editor'
        )
        RETURNING id
        "#,
        draft.name,
        draft.age,
        draft.primary_position,
        &draft.alternative_positions,
        draft.ratings.velocidade,
        draft.ratings.finalizacao,
        draft.ratings.passe,
        draft.ratings.drible,
        draft.ratings.defesa,
        draft.ratings.fisico,
        draft.ratings.goleiro,
        draft.overall,
        draft.nation,
        draft.league,
        draft.team,
        draft.ceiling,
        &draft.card.detailed,
        &draft.card.goalkeeping,
        draft.card.weak_foot,
        draft.card.skill_moves,
        draft.card.preferred_foot,
        draft.card.height_cm,
        draft.card.weight_kg,
        &draft.card.play_styles,
        now,
        editor,
    )
    .fetch_one(executor)
    .await
}

pub async fn update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    draft: &Draft,
    editor: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        UPDATE catalog_players SET
            name = $2, age = $3, primary_position = $4, alternative_positions = $5,
            velocidade = $6, finalizacao = $7, passe = $8, drible = $9, defesa = $10,
            fisico = $11, goleiro = $12, overall = $13,
            nation = $14, league = $15, team = $16, ceiling = $17,
            detailed = $18, goalkeeping = $19, weak_foot = $20, skill_moves = $21,
            preferred_foot = $22, height_cm = $23, weight_kg = $24, play_styles = $25,
            edited_at = $26, edited_by = $27
        WHERE id = $1
        "#,
        id,
        draft.name,
        draft.age,
        draft.primary_position,
        &draft.alternative_positions,
        draft.ratings.velocidade,
        draft.ratings.finalizacao,
        draft.ratings.passe,
        draft.ratings.drible,
        draft.ratings.defesa,
        draft.ratings.fisico,
        draft.ratings.goleiro,
        draft.overall,
        draft.nation,
        draft.league,
        draft.team,
        draft.ceiling,
        &draft.card.detailed,
        &draft.card.goalkeeping,
        draft.card.weak_foot,
        draft.card.skill_moves,
        draft.card.preferred_foot,
        draft.card.height_cm,
        draft.card.weight_kg,
        &draft.card.play_styles,
        now,
        editor,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn lock_usage(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Usage>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT
            cp.ea_id IS NOT NULL AS "imported!",
            (SELECT count(DISTINCT p.league_id) FROM players p WHERE p.catalog_player_id = cp.id)
                AS "leagues!"
        FROM catalog_players cp
        WHERE cp.id = $1
        FOR UPDATE
        "#,
        id,
    )
    .fetch_optional(connection)
    .await?;
    Ok(row.map(|row| Usage {
        imported: row.imported,
        leagues: row.leagues,
    }))
}

pub async fn delete(connection: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM catalog_players WHERE id = $1", id)
        .execute(connection)
        .await?;
    Ok(())
}
