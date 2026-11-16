use rand::{SeedableRng, rngs::ChaCha8Rng};
use uuid::Uuid;

use super::convert::{self, DataError};
use crate::{
    domain::{
        economy::{STRENGTH_PLAYERS, squad_strength},
        formation::Formation,
        player::{Player, PlayerError},
        progression::Progress,
        rating::Rating,
        roster::MIN_SQUAD,
        setup,
    },
    repositories::{catalog::CatalogPlayerRow, world::NewPlayer},
    security::{self, SecurityError},
};

const SETUP_FORMATION: Formation = Formation::F442;

pub struct PlannedPlayer {
    pub catalog_id: Option<Uuid>,
    pub player: Player,
    pub progress: Progress,
}

pub fn rng() -> Result<ChaCha8Rng, SecurityError> {
    Ok(ChaCha8Rng::from_seed(security::random_bytes()?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPick {
    pub id: Uuid,
    pub player: Player,
    pub ceiling: Option<Rating>,
}

impl CatalogPick {
    pub fn progress(&self, rng: &mut ChaCha8Rng) -> Progress {
        self.ceiling.map_or_else(
            || Progress::rolled_for(&self.player, rng),
            |ceiling| Progress::new(ceiling.max(self.player.overall())),
        )
    }
}

pub fn catalog_player(row: &CatalogPlayerRow) -> Result<CatalogPick, DataError> {
    let player = convert::player(
        &row.name,
        row.age,
        &row.primary_position,
        &row.alternative_positions,
        row.ratings,
    )?;
    let ceiling = row
        .ceiling
        .map(|ceiling| {
            u8::try_from(ceiling)
                .ok()
                .and_then(|value| Rating::new(value).ok())
                .ok_or(DataError::OutOfRange(i64::from(ceiling)))
        })
        .transpose()?;
    Ok(CatalogPick {
        id: row.id,
        player,
        ceiling,
    })
}

pub fn real(
    squad: Vec<CatalogPick>,
    rng: &mut ChaCha8Rng,
) -> Result<Vec<PlannedPlayer>, PlayerError> {
    let existing: Vec<Player> = squad.iter().map(|pick| pick.player.clone()).collect();
    let mut planned: Vec<PlannedPlayer> = squad
        .into_iter()
        .map(|pick| PlannedPlayer {
            progress: pick.progress(rng),
            catalog_id: Some(pick.id),
            player: pick.player,
        })
        .collect();
    for (player, progress) in setup::call_ups(&existing, MIN_SQUAD, SETUP_FORMATION, rng)? {
        planned.push(PlannedPlayer {
            catalog_id: None,
            player,
            progress,
        });
    }
    Ok(planned)
}

pub fn for_team(
    squad: Vec<CatalogPick>,
    rng: &mut ChaCha8Rng,
) -> Result<Vec<PlannedPlayer>, PlayerError> {
    if squad.is_empty() {
        let generated = setup::base_squads(1, rng)?
            .into_iter()
            .next()
            .unwrap_or_default();
        return Ok(base(generated));
    }
    real(squad, rng)
}

#[must_use]
pub fn base(squad: Vec<(Player, Progress)>) -> Vec<PlannedPlayer> {
    squad
        .into_iter()
        .map(|(player, progress)| PlannedPlayer {
            catalog_id: None,
            player,
            progress,
        })
        .collect()
}

#[must_use]
pub fn new_players(club_id: Uuid, planned: &[PlannedPlayer]) -> Vec<NewPlayer> {
    planned
        .iter()
        .map(|planned_player| {
            let player = &planned_player.player;
            let (primary_position, alternative_positions) = convert::position_codes(player);
            NewPlayer {
                club_id: Some(club_id),
                catalog_player_id: planned_player.catalog_id,
                name: player.name().to_owned(),
                age: i16::from(player.age()),
                primary_position,
                alternative_positions,
                ratings: convert::ratings(player.attributes()),
                ceiling: i16::from(planned_player.progress.ceiling().value()),
                academy_seasons: i16::from(planned_player.progress.academy_seasons()),
            }
        })
        .collect()
}

#[must_use]
pub fn strength<'a>(players: impl IntoIterator<Item = &'a Player>) -> u32 {
    squad_strength(players.into_iter().map(Player::overall))
}

#[must_use]
pub fn average_strength<'a>(players: impl IntoIterator<Item = &'a Player>) -> f64 {
    let total = strength(players);
    let players = u32::try_from(STRENGTH_PLAYERS).unwrap_or(1);
    (f64::from(total) / f64::from(players) * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};
    use uuid::Uuid;

    use super::CatalogPick;
    use crate::domain::{
        attributes::Attributes,
        player::{Player, Positions},
        position::Position,
        rating::Rating,
    };

    fn pick(ceiling: Option<u8>) -> CatalogPick {
        let rating = Rating::new(70).expect("valid rating");
        let attributes = Attributes {
            velocidade: rating,
            finalizacao: rating,
            passe: rating,
            drible: rating,
            defesa: rating,
            fisico: rating,
            goleiro: Rating::new(10).expect("valid rating"),
        };
        CatalogPick {
            id: Uuid::nil(),
            player: Player::new("Teste", Positions::new(Position::Ata, []), attributes, 20)
                .expect("valid player"),
            ceiling: ceiling.map(|value| Rating::new(value).expect("valid rating")),
        }
    }

    #[test]
    fn the_ceiling_set_in_the_editor_replaces_the_draw() {
        let mut rng = ChaCha8Rng::seed_from_u64(7);
        assert_eq!(pick(Some(93)).progress(&mut rng).ceiling().value(), 93);
        assert_eq!(pick(Some(60)).progress(&mut rng).ceiling().value(), 70);
        for _ in 0..50 {
            let drawn = pick(None).progress(&mut rng).ceiling().value();
            assert!((74..=80).contains(&drawn), "{drawn}");
        }
    }
}
