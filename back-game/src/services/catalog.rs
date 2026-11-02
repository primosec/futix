use sqlx::PgPool;

use super::convert::{self, DataError};
use crate::{
    domain::setup::{self, Candidate, PYRAMIDS, Pyramid},
    import::ea::ImportedPlayer,
    repositories::catalog::{self, CatalogEntry},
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
pub struct AvailableLeague {
    pub pyramid: Pyramid,
    pub clubs: usize,
    pub available: bool,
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

pub async fn available_leagues(pool: &PgPool) -> Result<Vec<AvailableLeague>, CatalogError> {
    let leagues: Vec<String> = PYRAMIDS
        .iter()
        .flat_map(|pyramid| pyramid.leagues())
        .map(str::to_owned)
        .collect();
    let sizes = catalog::team_sizes(pool, &leagues).await?;
    Ok(PYRAMIDS
        .into_iter()
        .map(|pyramid| {
            let level = |league: Option<&str>| -> Vec<Candidate> {
                league.map_or_else(Vec::new, |league| {
                    sizes
                        .iter()
                        .filter(|(name, _, _)| name == league)
                        .map(|(_, team, _)| Candidate {
                            name: team.clone(),
                            strength: 0,
                        })
                        .collect()
                })
            };
            let first = level(Some(pyramid.first));
            let clubs = first.len();
            let available =
                setup::split_divisions(first, level(Some(pyramid.second)), level(pyramid.third))
                    .is_ok();
            AvailableLeague {
                pyramid,
                clubs,
                available,
            }
        })
        .collect())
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
    })
}
