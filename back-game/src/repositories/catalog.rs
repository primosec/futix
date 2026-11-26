use sqlx::PgExecutor;
use uuid::Uuid;

use super::Ratings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub ea_id: i32,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub overall: i16,
    pub ea_overall: i16,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub card: CardColumns,
    pub ceiling: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardColumns {
    pub detailed: Vec<i16>,
    pub goalkeeping: Vec<i16>,
    pub weak_foot: i16,
    pub skill_moves: i16,
    pub preferred_foot: String,
    pub height_cm: i16,
    pub weight_kg: i16,
    pub play_styles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPlayerRow {
    pub id: Uuid,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub league: String,
    pub team: String,
    pub ceiling: Option<i16>,
}

#[derive(Debug, Default)]
struct Columns {
    ea_id: Vec<i32>,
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
    overall: Vec<i16>,
    ea_overall: Vec<i16>,
    nation: Vec<String>,
    league: Vec<String>,
    team: Vec<String>,
    detailed: Vec<String>,
    goalkeeping: Vec<String>,
    weak_foot: Vec<i16>,
    skill_moves: Vec<i16>,
    preferred_foot: Vec<String>,
    height_cm: Vec<i16>,
    weight_kg: Vec<i16>,
    play_styles: Vec<String>,
    ceiling: Vec<Option<i16>>,
}

impl Columns {
    fn push(&mut self, entry: &CatalogEntry) {
        self.ea_id.push(entry.ea_id);
        self.name.push(entry.name.clone());
        self.age.push(entry.age);
        self.primary_position.push(entry.primary_position.clone());
        self.alternatives
            .push(entry.alternative_positions.join(","));
        self.velocidade.push(entry.ratings.velocidade);
        self.finalizacao.push(entry.ratings.finalizacao);
        self.passe.push(entry.ratings.passe);
        self.drible.push(entry.ratings.drible);
        self.defesa.push(entry.ratings.defesa);
        self.fisico.push(entry.ratings.fisico);
        self.goleiro.push(entry.ratings.goleiro);
        self.overall.push(entry.overall);
        self.ea_overall.push(entry.ea_overall);
        self.nation.push(entry.nation.clone());
        self.league.push(entry.league.clone());
        self.team.push(entry.team.clone());
        let joined = |values: &[i16]| {
            values
                .iter()
                .map(i16::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        self.detailed.push(joined(&entry.card.detailed));
        self.goalkeeping.push(joined(&entry.card.goalkeeping));
        self.weak_foot.push(entry.card.weak_foot);
        self.skill_moves.push(entry.card.skill_moves);
        self.preferred_foot.push(entry.card.preferred_foot.clone());
        self.height_cm.push(entry.card.height_cm);
        self.weight_kg.push(entry.card.weight_kg);
        self.play_styles.push(entry.card.play_styles.join(","));
        self.ceiling.push(entry.ceiling);
    }

    fn from_entries(entries: &[CatalogEntry]) -> Self {
        let mut columns = Self::default();
        for entry in entries {
            columns.push(entry);
        }
        columns
    }
}

pub async fn upsert(
    executor: impl PgExecutor<'_>,
    entries: &[CatalogEntry],
) -> Result<u64, sqlx::Error> {
    let columns = Columns::from_entries(entries);
    let result = sqlx::query!(
        r#"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team,
            detailed, goalkeeping, weak_foot, skill_moves, preferred_foot, height_cm, weight_kg,
            play_styles
        )
        SELECT
            ea_id, name, age, primary_position,
            COALESCE(string_to_array(NULLIF(alternatives, ''), ','), '{}'),
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team,
            COALESCE(string_to_array(NULLIF(detailed, ''), ',')::int2[], '{}'),
            COALESCE(string_to_array(NULLIF(goalkeeping, ''), ',')::int2[], '{}'),
            weak_foot, skill_moves, preferred_foot, height_cm, weight_kg,
            COALESCE(string_to_array(NULLIF(play_styles, ''), ','), '{}')
        FROM UNNEST(
            $1::int4[], $2::text[], $3::int2[], $4::text[], $5::text[],
            $6::int2[], $7::int2[], $8::int2[], $9::int2[], $10::int2[], $11::int2[], $12::int2[],
            $13::int2[], $14::int2[], $15::text[], $16::text[], $17::text[],
            $18::text[], $19::text[], $20::int2[], $21::int2[], $22::text[], $23::int2[],
            $24::int2[], $25::text[]
        ) AS input (
            ea_id, name, age, primary_position, alternatives,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team,
            detailed, goalkeeping, weak_foot, skill_moves, preferred_foot, height_cm, weight_kg,
            play_styles
        )
        ON CONFLICT ON CONSTRAINT uq_catalog_players_ea_id DO UPDATE SET
            name = EXCLUDED.name,
            age = EXCLUDED.age,
            primary_position = EXCLUDED.primary_position,
            alternative_positions = EXCLUDED.alternative_positions,
            velocidade = EXCLUDED.velocidade,
            finalizacao = EXCLUDED.finalizacao,
            passe = EXCLUDED.passe,
            drible = EXCLUDED.drible,
            defesa = EXCLUDED.defesa,
            fisico = EXCLUDED.fisico,
            goleiro = EXCLUDED.goleiro,
            overall = EXCLUDED.overall,
            ea_overall = EXCLUDED.ea_overall,
            nation = EXCLUDED.nation,
            league = EXCLUDED.league,
            team = EXCLUDED.team,
            detailed = EXCLUDED.detailed,
            goalkeeping = EXCLUDED.goalkeeping,
            weak_foot = EXCLUDED.weak_foot,
            skill_moves = EXCLUDED.skill_moves,
            preferred_foot = EXCLUDED.preferred_foot,
            height_cm = EXCLUDED.height_cm,
            weight_kg = EXCLUDED.weight_kg,
            play_styles = EXCLUDED.play_styles,
            imported_at = now()
        WHERE catalog_players.edited_at IS NULL AND catalog_players.source = 'ea'
        "#,
        &columns.ea_id,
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
        &columns.overall,
        &columns.ea_overall,
        &columns.nation,
        &columns.league,
        &columns.team,
        &columns.detailed,
        &columns.goalkeeping,
        &columns.weak_foot,
        &columns.skill_moves,
        &columns.preferred_foot,
        &columns.height_cm,
        &columns.weight_kg,
        &columns.play_styles,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected())
}

pub async fn upsert_brasileirao(
    executor: impl PgExecutor<'_>,
    entries: &[CatalogEntry],
) -> Result<u64, sqlx::Error> {
    let columns = Columns::from_entries(entries);
    let result = sqlx::query!(
        r#"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team,
            detailed, goalkeeping, weak_foot, skill_moves, preferred_foot, height_cm, weight_kg,
            play_styles, ceiling, source
        )
        SELECT
            ea_id, name, age, primary_position,
            COALESCE(string_to_array(NULLIF(alternatives, ''), ','), '{}'),
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team,
            COALESCE(string_to_array(NULLIF(detailed, ''), ',')::int2[], '{}'),
            COALESCE(string_to_array(NULLIF(goalkeeping, ''), ',')::int2[], '{}'),
            weak_foot, skill_moves, preferred_foot, height_cm, weight_kg,
            COALESCE(string_to_array(NULLIF(play_styles, ''), ','), '{}'),
            ceiling, 'brasileirao'
        FROM UNNEST(
            $1::int4[], $2::text[], $3::int2[], $4::text[], $5::text[],
            $6::int2[], $7::int2[], $8::int2[], $9::int2[], $10::int2[], $11::int2[], $12::int2[],
            $13::int2[], $14::int2[], $15::text[], $16::text[], $17::text[],
            $18::text[], $19::text[], $20::int2[], $21::int2[], $22::text[], $23::int2[],
            $24::int2[], $25::text[], $26::int2[]
        ) AS input (
            ea_id, name, age, primary_position, alternatives,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team,
            detailed, goalkeeping, weak_foot, skill_moves, preferred_foot, height_cm, weight_kg,
            play_styles, ceiling
        )
        ON CONFLICT ON CONSTRAINT uq_catalog_players_ea_id DO UPDATE SET
            name = EXCLUDED.name,
            age = EXCLUDED.age,
            primary_position = EXCLUDED.primary_position,
            alternative_positions = EXCLUDED.alternative_positions,
            velocidade = EXCLUDED.velocidade,
            finalizacao = EXCLUDED.finalizacao,
            passe = EXCLUDED.passe,
            drible = EXCLUDED.drible,
            defesa = EXCLUDED.defesa,
            fisico = EXCLUDED.fisico,
            goleiro = EXCLUDED.goleiro,
            overall = EXCLUDED.overall,
            ea_overall = EXCLUDED.ea_overall,
            nation = EXCLUDED.nation,
            league = EXCLUDED.league,
            team = EXCLUDED.team,
            detailed = EXCLUDED.detailed,
            goalkeeping = EXCLUDED.goalkeeping,
            weak_foot = EXCLUDED.weak_foot,
            skill_moves = EXCLUDED.skill_moves,
            preferred_foot = EXCLUDED.preferred_foot,
            height_cm = EXCLUDED.height_cm,
            weight_kg = EXCLUDED.weight_kg,
            play_styles = EXCLUDED.play_styles,
            ceiling = EXCLUDED.ceiling,
            source = 'brasileirao',
            imported_at = now()
        WHERE catalog_players.edited_at IS NULL
        "#,
        &columns.ea_id,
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
        &columns.overall,
        &columns.ea_overall,
        &columns.nation,
        &columns.league,
        &columns.team,
        &columns.detailed,
        &columns.goalkeeping,
        &columns.weak_foot,
        &columns.skill_moves,
        &columns.preferred_foot,
        &columns.height_cm,
        &columns.weight_kg,
        &columns.play_styles,
        &columns.ceiling as &[Option<i16>],
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected())
}

pub async fn upsert_teams(
    executor: impl PgExecutor<'_>,
    teams: &[(String, String)],
) -> Result<u64, sqlx::Error> {
    let leagues: Vec<String> = teams.iter().map(|(league, _)| league.clone()).collect();
    let names: Vec<String> = teams.iter().map(|(_, team)| team.clone()).collect();
    let result = sqlx::query!(
        r#"
        INSERT INTO catalog_teams (league, team, source)
        SELECT league, team, 'brasileirao' FROM UNNEST($1::text[], $2::text[]) AS input (league, team)
        ON CONFLICT ON CONSTRAINT pk_catalog_teams DO NOTHING
        "#,
        &leagues,
        &names,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected())
}

pub async fn declared_teams(
    executor: impl PgExecutor<'_>,
    leagues: Option<&[String]>,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT league, team
        FROM catalog_teams
        WHERE $1::text[] IS NULL OR league = ANY($1)
        ORDER BY league, team
        "#,
        leagues,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(|row| (row.league, row.team)).collect())
}

pub async fn is_declared_team(
    executor: impl PgExecutor<'_>,
    league: &str,
    team: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM catalog_teams WHERE league = $1 AND team = $2) AS "exists!""#,
        league,
        team,
    )
    .fetch_one(executor)
    .await
}

pub async fn players_in_leagues(
    executor: impl PgExecutor<'_>,
    leagues: &[String],
) -> Result<Vec<CatalogPlayerRow>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            id, name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            league, team, ceiling
        FROM catalog_players
        WHERE league = ANY($1)
        ORDER BY league, team, id
        "#,
        leagues,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| CatalogPlayerRow {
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
        })
        .collect())
}

pub async fn team_squad(
    executor: impl PgExecutor<'_>,
    league: &str,
    team: &str,
) -> Result<Vec<CatalogPlayerRow>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT
            id, name, age, primary_position, alternative_positions,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            league, team, ceiling
        FROM catalog_players
        WHERE league = $1 AND team = $2
        ORDER BY id
        "#,
        league,
        team,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| CatalogPlayerRow {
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
        })
        .collect())
}

pub async fn all_team_sizes(
    executor: impl PgExecutor<'_>,
) -> Result<Vec<(String, String, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT league, team, count(*) AS "players!"
        FROM catalog_players
        GROUP BY league, team
        ORDER BY league, team
        "#,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.league, row.team, row.players))
        .collect())
}

pub async fn veterans(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    years: i16,
    first_age: i16,
) -> Result<Vec<(Uuid, i16)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"
        SELECT cp.id, (cp.age + $2)::int2 AS "age!"
        FROM catalog_players cp
        WHERE cp.age >= $3 - $2
          AND NOT EXISTS (
              SELECT 1 FROM players p WHERE p.league_id = $1 AND p.catalog_player_id = cp.id
          )
        ORDER BY cp.id
        "#,
        league_id,
        years,
        first_age,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row.age)).collect())
}
