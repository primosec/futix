use std::collections::BTreeMap;

use sqlx::PgPool;

use super::{
    convert::{self, DataError},
    squads,
};
use crate::{
    domain::{
        player::Player,
        setup::{self, Candidate, Pyramid},
    },
    import::ea::ImportedPlayer,
    repositories::catalog::{self, CardColumns, CatalogEntry},
};

pub const IMPORT_BATCH: usize = 1_000;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLeague {
    pub name: String,
    pub pyramid: Option<Pyramid>,
    pub clubs: usize,
    pub missing_first: usize,
    pub missing_second: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CatalogTeam {
    pub name: String,
    pub players: usize,
    pub strength: f64,
}

#[tracing::instrument(skip_all, fields(players = players.len()))]
pub async fn import(pool: &PgPool, players: &[ImportedPlayer]) -> Result<u64, CatalogError> {
    let entries = players.iter().map(entry).collect::<Result<Vec<_>, _>>()?;
    let mut transaction = pool.begin().await?;
    let mut saved = 0;
    for batch in entries.chunks(IMPORT_BATCH) {
        saved += catalog::upsert(&mut *transaction, batch).await?;
    }
    transaction.commit().await?;
    tracing::info!(saved, "catalog imported");
    Ok(saved)
}

pub async fn source_leagues(pool: &PgPool) -> Result<Vec<SourceLeague>, CatalogError> {
    let sizes = catalog::all_team_sizes(pool).await?;
    let mut teams_by_league: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (league, team, _) in &sizes {
        teams_by_league.entry(league).or_default().push(team);
    }
    let level = |league: Option<&str>| -> Vec<Candidate> {
        league
            .and_then(|league| teams_by_league.get(league))
            .map_or_else(Vec::new, |teams| {
                teams
                    .iter()
                    .map(|team| Candidate {
                        name: (*team).to_owned(),
                        strength: 0,
                    })
                    .collect()
            })
    };
    Ok(teams_by_league
        .keys()
        .map(|league| {
            let pyramid = setup::pyramid(league);
            let first = level(Some(league));
            let clubs = first.len();
            let (missing_first, missing_second) = setup::split_divisions(
                first,
                level(pyramid.map(|pyramid| pyramid.second)),
                level(pyramid.and_then(|pyramid| pyramid.third)),
            )
            .missing();
            SourceLeague {
                name: (*league).to_owned(),
                pyramid,
                clubs,
                missing_first,
                missing_second,
            }
        })
        .collect())
}

pub async fn teams(pool: &PgPool, league: &str) -> Result<Vec<CatalogTeam>, CatalogError> {
    let rows = catalog::players_in_leagues(pool, &[league.to_owned()]).await?;
    let mut by_team: BTreeMap<String, Vec<Player>> = BTreeMap::new();
    for row in &rows {
        let pick = squads::catalog_player(row)?;
        by_team
            .entry(row.team.clone())
            .or_default()
            .push(pick.player);
    }
    let mut teams: Vec<CatalogTeam> = by_team
        .into_iter()
        .map(|(name, squad)| CatalogTeam {
            players: squad.len(),
            strength: squads::average_strength(&squad),
            name,
        })
        .collect();
    teams.sort_by(|a, b| {
        b.strength
            .total_cmp(&a.strength)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(teams)
}

fn entry(imported: &ImportedPlayer) -> Result<CatalogEntry, DataError> {
    let player = &imported.player;
    let (primary_position, alternative_positions) = convert::position_codes(player);
    Ok(CatalogEntry {
        ea_id: i32::try_from(imported.ea_id)
            .map_err(|_| DataError::OutOfRange(i64::from(imported.ea_id)))?,
        name: player.name().to_owned(),
        age: i16::from(player.age()),
        primary_position,
        alternative_positions,
        ratings: convert::ratings(player.attributes()),
        overall: i16::from(player.overall().value()),
        ea_overall: i16::from(imported.ea_overall.value()),
        nation: imported.nation.clone(),
        league: imported.league.clone(),
        team: imported.team.clone(),
        card: CardColumns {
            detailed: imported
                .card
                .detailed
                .iter()
                .copied()
                .map(i16::from)
                .collect(),
            goalkeeping: imported
                .card
                .goalkeeping
                .iter()
                .flatten()
                .copied()
                .map(i16::from)
                .collect(),
            weak_foot: i16::from(imported.card.weak_foot),
            skill_moves: i16::from(imported.card.skill_moves),
            preferred_foot: imported.card.preferred_foot.code().to_owned(),
            height_cm: small(imported.card.height_cm)?,
            weight_kg: small(imported.card.weight_kg)?,
            play_styles: imported.card.play_styles.clone(),
        },
    })
}

fn small(value: u16) -> Result<i16, DataError> {
    i16::try_from(value).map_err(|_| DataError::OutOfRange(i64::from(value)))
}
