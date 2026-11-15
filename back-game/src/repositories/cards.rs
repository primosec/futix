use sqlx::PgExecutor;
use uuid::Uuid;

use super::Ratings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRow {
    pub id: Uuid,
    pub name: String,
    pub age: i16,
    pub primary_position: String,
    pub alternative_positions: Vec<String>,
    pub ratings: Ratings,
    pub condition: i16,
    pub injured_for: i16,
    pub academy_seasons: i16,
    pub retired: bool,
    pub club_id: Option<Uuid>,
    pub club_name: Option<String>,
    pub base: Option<BaseCard>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseCard {
    pub ea_overall: Option<i16>,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub card: StoredCard,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredCard {
    pub detailed: Vec<i16>,
    pub goalkeeping: Vec<i16>,
    pub weak_foot: Option<i16>,
    pub skill_moves: Option<i16>,
    pub preferred_foot: Option<String>,
    pub height_cm: Option<i16>,
    pub weight_kg: Option<i16>,
    pub play_styles: Vec<String>,
}

pub async fn find(
    executor: impl PgExecutor<'_>,
    league_id: Uuid,
    player_id: Uuid,
) -> Result<Option<CardRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"
        SELECT
            p.id AS "id!", p.name AS "name!", p.age AS "age!",
            p.primary_position AS "primary_position!",
            p.alternative_positions AS "alternative_positions!",
            p.velocidade AS "velocidade!", p.finalizacao AS "finalizacao!", p.passe AS "passe!",
            p.drible AS "drible!", p.defesa AS "defesa!", p.fisico AS "fisico!",
            p.goleiro AS "goleiro!", p.condition AS "condition!", p.injured_for AS "injured_for!",
            p.academy_seasons AS "academy_seasons!", p.retired_at IS NOT NULL AS "retired!",
            p.club_id, c.name AS "club_name?",
            cp.ea_overall AS "ea_overall?", cp.nation AS "nation?", cp.league AS "ea_league?",
            cp.team AS "ea_team?", cp.detailed AS "detailed?", cp.goalkeeping AS "goalkeeping?",
            cp.weak_foot, cp.skill_moves, cp.preferred_foot, cp.height_cm, cp.weight_kg,
            cp.play_styles AS "play_styles?"
        FROM players p
        LEFT JOIN clubs c ON c.id = p.club_id
        LEFT JOIN catalog_players cp ON cp.id = p.catalog_player_id
        WHERE p.league_id = $1 AND p.id = $2
        "#,
        league_id,
        player_id,
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| {
        let base = match (row.nation, row.ea_league, row.ea_team) {
            (Some(nation), Some(league), Some(team)) => Some(BaseCard {
                ea_overall: row.ea_overall,
                nation,
                league,
                team,
                card: StoredCard {
                    detailed: row.detailed.unwrap_or_default(),
                    goalkeeping: row.goalkeeping.unwrap_or_default(),
                    weak_foot: row.weak_foot,
                    skill_moves: row.skill_moves,
                    preferred_foot: row.preferred_foot,
                    height_cm: row.height_cm,
                    weight_kg: row.weight_kg,
                    play_styles: row.play_styles.unwrap_or_default(),
                },
            }),
            _ => None,
        };
        CardRow {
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
            condition: row.condition,
            injured_for: row.injured_for,
            academy_seasons: row.academy_seasons,
            retired: row.retired,
            club_id: row.club_id,
            club_name: row.club_name,
            base,
        }
    }))
}
