use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use super::Ratings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPlayer {
    pub club_id: Uuid,
    pub catalog_player_id: Option<Uuid>,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub ceiling: i16,
    pub academy_seasons: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubRow {
    pub id: Uuid,
    pub name: String,
    pub division: i16,
    pub coach_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadRow {
    pub club_id: Uuid,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
}

pub async fn insert_clubs(
    connection: &mut PgConnection,
    league_id: Uuid,
    names: &[String],
    divisions: &[i16],
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        INSERT INTO clubs (league_id, name, division)
        SELECT $1, name, division FROM UNNEST($2::text[], $3::int2[]) AS input (name, division)
        RETURNING id, name
        "#,
        league_id,
        names,
        divisions,
    )
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row.name)).collect())
}

pub async fn insert_players(
    connection: &mut PgConnection,
    league_id: Uuid,
    players: &[NewPlayer],
) -> Result<u64, sqlx::Error> {
    let real: Vec<&NewPlayer> = players
        .iter()
        .filter(|player| player.catalog_player_id.is_some())
        .collect();
    let base: Vec<&NewPlayer> = players
        .iter()
        .filter(|player| player.catalog_player_id.is_none())
        .collect();
    let catalog_ids: Vec<Uuid> = real
        .iter()
        .filter_map(|player| player.catalog_player_id)
        .collect();

    let mut inserted = 0;
    for (group, catalog) in [(real, Some(catalog_ids)), (base, None)] {
        if group.is_empty() {
            continue;
        }
        let columns = PlayerColumns::from(group.as_slice());
        let result = sqlx::query!(
            r#"
            INSERT INTO players (
                league_id, club_id, catalog_player_id, name, age, primary_position, alternative_positions,
                velocidade, finalizacao, passe, drible, defesa, fisico, goleiro, ceiling, academy_seasons
            )
            SELECT
                $1, club_id, catalog_player_id, name, age, primary_position,
                COALESCE(string_to_array(NULLIF(alternatives, ''), ','), '{}'),
                velocidade, finalizacao, passe, drible, defesa, fisico, goleiro, ceiling, academy_seasons
            FROM UNNEST(
                $2::uuid[], $3::uuid[], $4::text[], $5::int2[], $6::text[], $7::text[],
                $8::int2[], $9::int2[], $10::int2[], $11::int2[], $12::int2[], $13::int2[], $14::int2[],
                $15::int2[], $16::int2[]
            ) AS input (
                club_id, catalog_player_id, name, age, primary_position, alternatives,
                velocidade, finalizacao, passe, drible, defesa, fisico, goleiro, ceiling, academy_seasons
            )
            "#,
            league_id,
            &columns.club_id,
            catalog.as_deref(),
            &columns.name,
            &columns.age,
            &columns.primary_position,
            &columns.alternatives,
            &columns.velocidade,
            &columns.finalizacao,
            &columns.passe,
            &columns.drible,
            &columns.defesa,
            &columns.fisico,
            &columns.goleiro,
            &columns.ceiling,
            &columns.academy_seasons,
        )
        .execute(&mut *connection)
        .await?;
        inserted += result.rows_affected();
    }
    Ok(inserted)
}

#[derive(Debug, Default)]
struct PlayerColumns {
    club_id: Vec<Uuid>,
    name: Vec<String>,
    age: Vec<i16>,
    primary_position: Vec<String>,
    alternatives: Vec<String>,
    velocidade: Vec<i16>,
    finalizacao: Vec<i16>,
    passe: Vec<i16>,
    drible: Vec<i16>,
    defesa: Vec<i16>,
    fisico: Vec<i16>,
    goleiro: Vec<i16>,
    ceiling: Vec<i16>,
    academy_seasons: Vec<i16>,
}

impl From<&[&NewPlayer]> for PlayerColumns {
    fn from(players: &[&NewPlayer]) -> Self {
        let mut columns = Self::default();
        for player in players {
            columns.club_id.push(player.club_id);
            columns.name.push(player.name.clone());
            columns.age.push(player.age);
            columns
                .primary_position
                .push(player.primary_position.clone());
            columns
                .alternatives
                .push(player.alternative_positions.join(","));
            columns.velocidade.push(player.ratings.velocidade);
            columns.finalizacao.push(player.ratings.finalizacao);
            columns.passe.push(player.ratings.passe);
            columns.drible.push(player.ratings.drible);
            columns.defesa.push(player.ratings.defesa);
            columns.fisico.push(player.ratings.fisico);
            columns.goleiro.push(player.ratings.goleiro);
            columns.ceiling.push(player.ceiling);
            columns.academy_seasons.push(player.academy_seasons);
        }
        columns
    }
}

pub async fn clubs(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<Vec<ClubRow>, sqlx::Error> {
    sqlx::query_as!(
        ClubRow,
        r#"
        SELECT c.id, c.name, c.division, u.display_name AS "coach_name?"
        FROM clubs c
        LEFT JOIN users u ON u.id = c.coach_id
        WHERE c.league_id = $1
        ORDER BY c.division, c.name
        "#,
        league_id,
    )
    .fetch_all(executor)
    .await
}

pub async fn squads(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
) -> Result<Vec<SquadRow>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            club_id AS "club_id!", name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro
        FROM players
        WHERE league_id = $1 AND club_id IS NOT NULL
        ORDER BY club_id, id
        "#,
        league_id,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| SquadRow {
            club_id: row.club_id,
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
