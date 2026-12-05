use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use super::Ratings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPlayer {
    pub club_id: Option<Uuid>,
    pub catalog_player_id: Option<Uuid>,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub ceiling: i16,
    pub academy_seasons: i16,
}

pub const NAME_CONSTRAINT: &str = "uq_clubs_league_name";
pub const SOURCE_CONSTRAINT: &str = "uq_clubs_league_source";
pub const COACH_CONSTRAINT: &str = "uq_clubs_league_coach";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewClub {
    pub name: String,
    pub division: i16,
    pub source_league: String,
    pub source_team: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubRow {
    pub id: Uuid,
    pub name: String,
    pub division: i16,
    pub source_league: Option<String>,
    pub coach_id: Option<Uuid>,
    pub coach_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClubLock {
    pub id: Uuid,
    pub division: i16,
    pub coach_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerRow {
    pub id: Uuid,
    pub club_id: Uuid,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub condition: i16,
    pub injured_for: i16,
    pub ceiling: i16,
    pub xp: i32,
    pub idle_matches: i16,
    pub academy_seasons: i16,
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
    clubs: &[NewClub],
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    let names: Vec<String> = clubs.iter().map(|club| club.name.clone()).collect();
    let divisions: Vec<i16> = clubs.iter().map(|club| club.division).collect();
    let leagues: Vec<String> = clubs
        .iter()
        .map(|club| club.source_league.clone())
        .collect();
    let teams: Vec<String> = clubs.iter().map(|club| club.source_team.clone()).collect();
    let rows = sqlx::query!(
        r#"
        INSERT INTO clubs (league_id, name, division, source_league, source_team)
        SELECT $1, name, division, source_league, source_team
        FROM UNNEST($2::text[], $3::int2[], $4::text[], $5::text[])
            AS input (name, division, source_league, source_team)
        RETURNING id, name
        "#,
        league_id,
        &names,
        &divisions,
        &leagues,
        &teams,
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
            &columns.club_id as &[Option<Uuid>],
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
    club_id: Vec<Option<Uuid>>,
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
        SELECT c.id, c.name, c.division, c.source_league, c.coach_id, u.display_name AS "coach_name?"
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

pub async fn club_players(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_ids: &[Uuid],
) -> Result<Vec<PlayerRow>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            id, club_id AS "club_id!", name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            condition, injured_for, ceiling, xp, idle_matches, academy_seasons
        FROM players
        WHERE league_id = $1 AND club_id = ANY($2)
        ORDER BY club_id, id
        "#,
        league_id,
        club_ids,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| PlayerRow {
            id: row.id,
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
            condition: row.condition,
            injured_for: row.injured_for,
            ceiling: row.ceiling,
            xp: row.xp,
            idle_matches: row.idle_matches,
            academy_seasons: row.academy_seasons,
        })
        .collect())
}

pub async fn release_players(
    connection: &mut PgConnection,
    league_id: Uuid,
    player_ids: &[Uuid],
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        UPDATE players SET club_id = NULL, updated_at = now()
        WHERE league_id = $1 AND id = ANY($2) AND club_id IS NOT NULL
        "#,
        league_id,
        player_ids,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn find_club(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Option<ClubLock>, sqlx::Error> {
    sqlx::query_as!(
        ClubLock,
        "SELECT id, division, coach_id FROM clubs WHERE league_id = $1 AND id = $2",
        league_id,
        club_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn lock_clubs(
    connection: &mut PgConnection,
    league_id: Uuid,
) -> Result<Vec<ClubLock>, sqlx::Error> {
    sqlx::query_as!(
        ClubLock,
        "SELECT id, division, coach_id FROM clubs WHERE league_id = $1 ORDER BY id FOR UPDATE",
        league_id,
    )
    .fetch_all(connection)
    .await
}

pub async fn lock_club(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Option<ClubLock>, sqlx::Error> {
    sqlx::query_as!(
        ClubLock,
        "SELECT id, division, coach_id FROM clubs WHERE league_id = $1 AND id = $2 FOR UPDATE",
        league_id,
        club_id,
    )
    .fetch_optional(connection)
    .await
}

pub async fn change_source(
    connection: &mut PgConnection,
    club_id: Uuid,
    club: &NewClub,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE clubs SET name = $2, source_league = $3, source_team = $4 WHERE id = $1",
        club_id,
        club.name,
        club.source_league,
        club.source_team,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn delete_squad(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM players WHERE league_id = $1 AND club_id = $2",
        league_id,
        club_id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn count_division(
    connection: &mut PgConnection,
    league_id: Uuid,
    division: i16,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM clubs WHERE league_id = $1 AND division = $2"#,
        league_id,
        division,
    )
    .fetch_one(connection)
    .await
}

pub async fn claim(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
    coach_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        UPDATE clubs SET coach_id = $3
        WHERE league_id = $1 AND id = $2 AND coach_id IS NULL
        "#,
        league_id,
        club_id,
        coach_id,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn has_source(
    connection: &mut PgConnection,
    league_id: Uuid,
    source_league: &str,
    source_team: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM clubs
            WHERE league_id = $1 AND source_league = $2 AND source_team = $3
        ) AS "taken!"
        "#,
        league_id,
        source_league,
        source_team,
    )
    .fetch_one(connection)
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerUpdate {
    pub id: Uuid,
    pub age: i16,
    pub ratings: Ratings,
    pub condition: i16,
    pub injured_for: i16,
    pub xp: i32,
    pub idle_matches: i16,
    pub academy_seasons: i16,
}

pub async fn update_players(
    connection: &mut PgConnection,
    league_id: Uuid,
    players: &[PlayerUpdate],
) -> Result<u64, sqlx::Error> {
    let column = |pick: fn(&PlayerUpdate) -> i16| players.iter().map(pick).collect::<Vec<i16>>();
    let ids: Vec<Uuid> = players.iter().map(|player| player.id).collect();
    let xp: Vec<i32> = players.iter().map(|player| player.xp).collect();
    let result = sqlx::query!(
        r#"
        UPDATE players p
        SET age = u.age, velocidade = u.velocidade, finalizacao = u.finalizacao, passe = u.passe,
            drible = u.drible, defesa = u.defesa, fisico = u.fisico, goleiro = u.goleiro,
            condition = u.condition, injured_for = u.injured_for, xp = u.xp,
            idle_matches = u.idle_matches, academy_seasons = u.academy_seasons, updated_at = now()
        FROM UNNEST(
            $2::uuid[], $3::int2[], $4::int2[], $5::int2[], $6::int2[], $7::int2[], $8::int2[],
            $9::int2[], $10::int2[], $11::int2[], $12::int2[], $13::int4[], $14::int2[], $15::int2[]
        ) AS u (
            id, age, velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            condition, injured_for, xp, idle_matches, academy_seasons
        )
        WHERE p.league_id = $1 AND p.id = u.id
          AND (
              p.age, p.velocidade, p.finalizacao, p.passe, p.drible, p.defesa, p.fisico,
              p.goleiro, p.condition, p.injured_for, p.xp, p.idle_matches, p.academy_seasons
          ) IS DISTINCT FROM (
              u.age, u.velocidade, u.finalizacao, u.passe, u.drible, u.defesa, u.fisico,
              u.goleiro, u.condition, u.injured_for, u.xp, u.idle_matches, u.academy_seasons
          )
        "#,
        league_id,
        &ids,
        &column(|player| player.age),
        &column(|player| player.ratings.velocidade),
        &column(|player| player.ratings.finalizacao),
        &column(|player| player.ratings.passe),
        &column(|player| player.ratings.drible),
        &column(|player| player.ratings.defesa),
        &column(|player| player.ratings.fisico),
        &column(|player| player.ratings.goleiro),
        &column(|player| player.condition),
        &column(|player| player.injured_for),
        &xp,
        &column(|player| player.idle_matches),
        &column(|player| player.academy_seasons),
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn age_free_agents(
    connection: &mut PgConnection,
    league_id: Uuid,
    max_age: i16,
) -> Result<Vec<(Uuid, i16)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        UPDATE players SET age = LEAST(age + 1, $2::int2), updated_at = now()
        WHERE league_id = $1 AND club_id IS NULL AND retired_at IS NULL
        RETURNING id, age
        "#,
        league_id,
        max_age,
    )
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row.age)).collect())
}

pub async fn retire_players(
    connection: &mut PgConnection,
    league_id: Uuid,
    retirees: &[(Uuid, i16)],
    retired_at: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let ids: Vec<Uuid> = retirees.iter().map(|(id, _)| *id).collect();
    let ages: Vec<i16> = retirees.iter().map(|(_, age)| *age).collect();
    let result = sqlx::query!(
        r#"
        UPDATE players p
        SET club_id = NULL, age = r.age, retired_at = $4, updated_at = now()
        FROM UNNEST($2::uuid[], $3::int2[]) AS r (id, age)
        WHERE p.league_id = $1 AND p.id = r.id AND p.retired_at IS NULL
        "#,
        league_id,
        &ids,
        &ages,
        retired_at,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn retire_from_catalog(
    connection: &mut PgConnection,
    league_id: Uuid,
    catalog_ids: &[Uuid],
    years: i16,
    max_age: i16,
    retired_at: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query!(
        r#"
        INSERT INTO players (
            league_id, club_id, catalog_player_id, name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro, ceiling, retired_at
        )
        SELECT
            $1, NULL, cp.id, cp.name, LEAST(cp.age + $3::int2, $4::int2), cp.primary_position,
            cp.alternative_positions,
            cp.velocidade, cp.finalizacao, cp.passe, cp.drible, cp.defesa, cp.fisico, cp.goleiro,
            cp.overall, $5
        FROM catalog_players cp
        WHERE cp.id = ANY($2)
        ON CONFLICT ON CONSTRAINT uq_players_league_catalog DO NOTHING
        "#,
        league_id,
        catalog_ids,
        years,
        max_age,
        retired_at,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn set_divisions(
    connection: &mut PgConnection,
    league_id: Uuid,
    divisions: &[(Uuid, i16)],
) -> Result<u64, sqlx::Error> {
    let clubs: Vec<Uuid> = divisions.iter().map(|(club, _)| *club).collect();
    let numbers: Vec<i16> = divisions.iter().map(|(_, division)| *division).collect();
    let result = sqlx::query!(
        r#"
        UPDATE clubs c SET division = d.division
        FROM UNNEST($2::uuid[], $3::int2[]) AS d (club_id, division)
        WHERE c.league_id = $1 AND c.id = d.club_id AND c.division <> d.division
        "#,
        league_id,
        &clubs,
        &numbers,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn coached_club(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    coach_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM clubs WHERE league_id = $1 AND coach_id = $2",
        league_id,
        coach_id,
    )
    .fetch_optional(executor)
    .await
}

pub async fn lock_coached_club(
    connection: &mut PgConnection,
    league_id: Uuid,
    coach_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM clubs WHERE league_id = $1 AND coach_id = $2 FOR UPDATE",
        league_id,
        coach_id,
    )
    .fetch_optional(connection)
    .await
}

pub async fn leave(
    connection: &mut PgConnection,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE clubs SET coach_id = NULL WHERE league_id = $1 AND id = $2",
        league_id,
        club_id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn insert_free_player(
    connection: &mut PgConnection,
    league_id: Uuid,
    player: &NewPlayer,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        r#"
        INSERT INTO players (
            league_id, club_id, catalog_player_id, name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro, ceiling, academy_seasons
        )
        VALUES ($1, NULL, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
        RETURNING id
        "#,
        league_id,
        player.catalog_player_id,
        player.name,
        player.age,
        player.primary_position,
        &player.alternative_positions,
        player.ratings.velocidade,
        player.ratings.finalizacao,
        player.ratings.passe,
        player.ratings.drible,
        player.ratings.defesa,
        player.ratings.fisico,
        player.ratings.goleiro,
        player.ceiling,
        player.academy_seasons,
    )
    .fetch_one(connection)
    .await
}
