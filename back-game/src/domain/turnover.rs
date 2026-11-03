use rand::{Rng, RngExt};
use uuid::Uuid;

use super::{
    academy,
    condition::Condition,
    formation::Formation,
    player::{Player, PlayerError, PlayerId},
    progression::Progress,
    roster::{MIN_SQUAD, Roster, RosterPlayer},
    setup,
    team::SquadPlayer,
};

pub const SWAPPED_CLUBS: usize = 4;
pub const FIRST_DIVISION: u8 = 1;
pub const SECOND_DIVISION: u8 = 2;

const CALL_UP_FORMATION: Formation = Formation::F442;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Ai,
    Coach,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SquadTurn {
    pub retired: Vec<RosterPlayer>,
    pub released: Vec<RosterPlayer>,
    pub newcomers: Vec<PlayerId>,
}

#[must_use]
pub fn division_after(division: u8, position: usize, clubs: usize) -> u8 {
    match division {
        FIRST_DIVISION if position + SWAPPED_CLUBS > clubs => SECOND_DIVISION,
        SECOND_DIVISION if position <= SWAPPED_CLUBS => FIRST_DIVISION,
        other => other,
    }
}

pub fn turn_squad(
    roster: &mut Roster,
    manager: Manager,
    rng: &mut impl Rng,
) -> Result<SquadTurn, PlayerError> {
    let retired = roster.age_and_retire(rng);
    roster.start_season();
    let mut turn = open_squad(roster, manager, rng)?;
    turn.retired = retired;
    Ok(turn)
}

pub fn open_squad(
    roster: &mut Roster,
    manager: Manager,
    rng: &mut impl Rng,
) -> Result<SquadTurn, PlayerError> {
    let (player, progress) = academy::prospect(rng)?;
    let prospect = newcomer(player, progress, rng);
    let mut newcomers = vec![prospect.squad.id];
    let released = match manager {
        Manager::Ai => roster.promote(prospect),
        Manager::Coach => {
            roster.receive(prospect);
            Vec::new()
        }
    };

    let squad: Vec<Player> = roster
        .players()
        .iter()
        .map(|player| player.squad.player.clone())
        .collect();
    for (player, progress) in setup::call_ups(&squad, MIN_SQUAD, CALL_UP_FORMATION, rng)? {
        let called = newcomer(player, progress, rng);
        newcomers.push(called.squad.id);
        roster.receive(called);
    }
    Ok(SquadTurn {
        retired: Vec::new(),
        released,
        newcomers,
    })
}

fn newcomer(player: Player, progress: Progress, rng: &mut impl Rng) -> RosterPlayer {
    RosterPlayer::new(
        SquadPlayer {
            id: PlayerId::new(Uuid::from_u128(rng.random())),
            player,
            condition: Condition::FULL,
        },
        progress,
    )
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};
    use uuid::Uuid;

    use super::{FIRST_DIVISION, Manager, SECOND_DIVISION, division_after, open_squad, turn_squad};
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        player::{Player, PlayerId, Positions},
        position::Position,
        progression::{ACADEMY_SEASONS, Progress},
        rating::Rating,
        roster::{MAX_SQUAD, MIN_SQUAD, Roster, RosterPlayer},
        team::SquadPlayer,
    };

    const POSITIONS: [Position; 12] = [
        Position::Gol,
        Position::Ld,
        Position::Le,
        Position::Zag,
        Position::Vol,
        Position::Mc,
        Position::Md,
        Position::Me,
        Position::Mei,
        Position::Pd,
        Position::Pe,
        Position::Ata,
    ];

    fn player(id: u128, position: Position, age: u8) -> RosterPlayer {
        let rating = Rating::new(70).expect("valid rating");
        let attributes = Attributes {
            velocidade: rating,
            finalizacao: rating,
            passe: rating,
            drible: rating,
            defesa: rating,
            fisico: rating,
            goleiro: rating,
        };
        let mut player = RosterPlayer::new(
            SquadPlayer {
                id: PlayerId::new(Uuid::from_u128(id)),
                player: Player::new("Jogador", Positions::new(position, []), attributes, age)
                    .expect("valid player"),
                condition: Condition::new(55).expect("valid condition"),
            },
            Progress::new(Rating::new(80).expect("valid rating")),
        );
        player.injured_for = 3;
        player
    }

    fn squad(size: usize, veterans: usize) -> Roster {
        Roster::new(
            (0..size)
                .map(|index| {
                    let position = POSITIONS[index % POSITIONS.len()];
                    let age = if index < veterans { 41 } else { 25 };
                    player(
                        u128::try_from(index).expect("small index") + 1,
                        position,
                        age,
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn four_go_down_and_four_come_up() {
        assert_eq!(division_after(FIRST_DIVISION, 1, 20), FIRST_DIVISION);
        assert_eq!(division_after(FIRST_DIVISION, 16, 20), FIRST_DIVISION);
        assert_eq!(division_after(FIRST_DIVISION, 17, 20), SECOND_DIVISION);
        assert_eq!(division_after(FIRST_DIVISION, 20, 20), SECOND_DIVISION);
        assert_eq!(division_after(SECOND_DIVISION, 1, 20), FIRST_DIVISION);
        assert_eq!(division_after(SECOND_DIVISION, 4, 20), FIRST_DIVISION);
        assert_eq!(division_after(SECOND_DIVISION, 5, 20), SECOND_DIVISION);
        assert_eq!(division_after(SECOND_DIVISION, 20, 20), SECOND_DIVISION);
    }

    #[test]
    fn everyone_ages_rests_heals_and_one_prospect_arrives() {
        let mut roster = squad(20, 0);
        let turn = turn_squad(
            &mut roster,
            Manager::Coach,
            &mut ChaCha8Rng::seed_from_u64(1),
        )
        .expect("turned squad");
        assert_eq!(turn.retired, Vec::new());
        assert_eq!(turn.released, Vec::new());
        assert_eq!(turn.newcomers.len(), 1);
        assert_eq!(roster.len(), 21);
        let prospect = roster
            .players()
            .iter()
            .find(|player| turn.newcomers.contains(&player.squad.id))
            .expect("the prospect joined");
        assert_eq!(prospect.progress.academy_seasons(), ACADEMY_SEASONS);
        assert!((17..=18).contains(&prospect.squad.player.age()));
        for player in roster
            .players()
            .iter()
            .filter(|player| !turn.newcomers.contains(&player.squad.id))
        {
            assert_eq!(player.squad.player.age(), 26);
            assert_eq!(player.squad.condition, Condition::FULL);
            assert_eq!(player.injured_for, 0);
        }
    }

    #[test]
    fn the_first_season_only_brings_the_prospect() {
        let mut roster = squad(20, 3);
        let turn = open_squad(
            &mut roster,
            Manager::Coach,
            &mut ChaCha8Rng::seed_from_u64(5),
        )
        .expect("opened squad");
        assert_eq!(turn.retired, Vec::new());
        assert_eq!(turn.newcomers.len(), 1);
        assert_eq!(roster.len(), 21);
        assert_eq!(
            roster
                .players()
                .iter()
                .filter(|player| player.squad.player.age() == 41)
                .count(),
            3
        );
    }

    #[test]
    fn the_ai_keeps_the_prospect_and_releases_someone_else_from_a_full_squad() {
        let mut roster = squad(MAX_SQUAD, 0);
        let turn = turn_squad(&mut roster, Manager::Ai, &mut ChaCha8Rng::seed_from_u64(2))
            .expect("turned squad");
        assert_eq!(roster.len(), MAX_SQUAD);
        assert_eq!(turn.released.len(), 1);
        let prospect = turn.newcomers.first().expect("a prospect");
        assert!(
            roster
                .players()
                .iter()
                .any(|player| player.squad.id == *prospect)
        );
    }

    #[test]
    fn a_coach_with_a_full_squad_gets_the_prospect_and_decides_who_leaves() {
        let mut roster = squad(MAX_SQUAD, 0);
        let turn = turn_squad(
            &mut roster,
            Manager::Coach,
            &mut ChaCha8Rng::seed_from_u64(3),
        )
        .expect("turned squad");
        assert_eq!(roster.len(), MAX_SQUAD + 1);
        assert_eq!(turn.released, Vec::new());
    }

    #[test]
    fn players_turning_forty_two_retire_and_the_academy_fills_the_squad_to_fifteen() {
        let mut roster = squad(MIN_SQUAD, 3);
        let turn = turn_squad(&mut roster, Manager::Ai, &mut ChaCha8Rng::seed_from_u64(4))
            .expect("turned squad");
        assert_eq!(turn.retired.len(), 3);
        assert!(
            turn.retired
                .iter()
                .all(|player| player.squad.player.age() == 41)
        );
        assert_eq!(roster.len(), MIN_SQUAD);
        assert_eq!(turn.newcomers.len(), 3);
        assert!(
            roster
                .players()
                .iter()
                .all(|player| player.squad.player.age() < 41)
        );
    }
}
