use rand::{Rng, RngExt};

use super::{
    engine::{self, MatchReport, Side},
    formation::Formation,
    roster::{LineupError, Roster},
    tactic::Tactic,
    team::TeamSheet,
};

pub const AI_FORMATION: Formation = Formation::F433;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pairing {
    pub home: usize,
    pub away: usize,
    pub knockout: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MatchdayError {
    #[error("club {0} is not in the matchday")]
    UnknownClub(usize),
    #[error(transparent)]
    Lineup(#[from] LineupError),
}

pub fn ai_tactic(rng: &mut impl Rng) -> Tactic {
    let index = rng.random_range(0..Tactic::ALL.len());
    Tactic::ALL
        .get(index)
        .copied()
        .unwrap_or(Tactic::Equilibrado)
}

pub fn lineup(roster: &Roster, tactic: Tactic) -> Result<TeamSheet, LineupError> {
    roster
        .pick_lineup(AI_FORMATION, tactic)
        .or_else(|_| roster.without_injuries().pick_lineup(AI_FORMATION, tactic))
}

pub fn play_day(
    rosters: &mut [Roster],
    pairings: &[Pairing],
    rng: &mut impl Rng,
) -> Result<Vec<MatchReport>, MatchdayError> {
    let mut played = vec![false; rosters.len()];
    let mut reports = Vec::with_capacity(pairings.len());
    for pairing in pairings {
        let sheet = |index: usize, rng: &mut _| -> Result<TeamSheet, MatchdayError> {
            let roster = rosters
                .get(index)
                .ok_or(MatchdayError::UnknownClub(index))?;
            Ok(lineup(roster, ai_tactic(rng))?)
        };
        let home_sheet = sheet(pairing.home, rng)?;
        let away_sheet = sheet(pairing.away, rng)?;
        let report = if pairing.knockout {
            engine::simulate_knockout(&home_sheet, &away_sheet, rng)
        } else {
            engine::simulate(&home_sheet, &away_sheet, rng)
        };
        for (index, sheet, side) in [
            (pairing.home, &home_sheet, Side::Home),
            (pairing.away, &away_sheet, Side::Away),
        ] {
            if let Some(roster) = rosters.get_mut(index) {
                roster.settle(sheet, &report, side);
            }
            if let Some(flag) = played.get_mut(index) {
                *flag = true;
            }
        }
        reports.push(report);
    }
    for (roster, played) in rosters.iter_mut().zip(played) {
        if !played {
            roster.rest_day();
        }
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};
    use uuid::Uuid;

    use super::{MatchdayError, Pairing, play_day};
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        formation::Formation,
        player::{Player, PlayerId, Positions},
        position::Position,
        progression::Progress,
        rating::Rating,
        roster::{Roster, RosterPlayer},
        team::SquadPlayer,
    };

    fn squad(first_id: u128, overall: u8) -> Roster {
        let rating = Rating::new(overall).expect("valid rating");
        let attributes = Attributes {
            velocidade: rating,
            finalizacao: rating,
            passe: rating,
            drible: rating,
            defesa: rating,
            fisico: rating,
            goleiro: rating,
        };
        let positions = Formation::F433.slots().into_iter().chain([
            Position::Gol,
            Position::Zag,
            Position::Mc,
            Position::Ata,
        ]);
        Roster::new(
            positions
                .enumerate()
                .map(|(index, position)| {
                    RosterPlayer::new(
                        SquadPlayer {
                            id: PlayerId::new(Uuid::from_u128(
                                first_id + u128::try_from(index).expect("small index"),
                            )),
                            player: Player::new(
                                "Jogador",
                                Positions::new(position, []),
                                attributes,
                                25,
                            )
                            .expect("valid player"),
                            condition: Condition::new(70).expect("valid condition"),
                        },
                        Progress::new(Rating::new(90).expect("valid rating")),
                    )
                })
                .collect(),
        )
    }

    fn condition(roster: &Roster) -> u32 {
        roster
            .players()
            .iter()
            .map(|player| u32::from(player.squad.condition.value()))
            .sum()
    }

    #[test]
    fn every_pairing_is_played_and_the_other_clubs_rest() {
        let mut rosters = vec![squad(0, 70), squad(100, 70), squad(200, 70)];
        let resting = condition(rosters.get(2).expect("third club"));
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let reports = play_day(
            &mut rosters,
            &[Pairing {
                home: 0,
                away: 1,
                knockout: false,
            }],
            &mut rng,
        )
        .expect("a matchday");
        assert_eq!(reports.len(), 1);
        assert!(condition(rosters.get(2).expect("third club")) > resting);
        let appearances = reports
            .first()
            .map(|report| report.appearances.len())
            .unwrap_or_default();
        assert!(appearances >= 22);
    }

    #[test]
    fn knockout_matches_always_have_a_winner() {
        let mut rng = ChaCha8Rng::seed_from_u64(5);
        for _ in 0..20 {
            let mut rosters = vec![squad(0, 70), squad(100, 70)];
            let reports = play_day(
                &mut rosters,
                &[Pairing {
                    home: 0,
                    away: 1,
                    knockout: true,
                }],
                &mut rng,
            )
            .expect("a matchday");
            assert!(reports.iter().all(|report| report.winner().is_some()));
        }
    }

    #[test]
    fn a_club_without_eleven_fit_players_still_plays() {
        let mut injured = squad(0, 70);
        let mut players: Vec<RosterPlayer> = injured.players().to_vec();
        for player in players.iter_mut().take(6) {
            player.injured_for = 3;
        }
        injured = Roster::new(players);
        let mut rosters = vec![injured, squad(100, 70)];
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        let pairing = Pairing {
            home: 0,
            away: 1,
            knockout: false,
        };
        assert_eq!(
            play_day(&mut rosters, &[pairing], &mut rng).map(|reports| reports.len()),
            Ok(1)
        );
        assert_eq!(
            play_day(
                &mut rosters,
                &[Pairing {
                    home: 0,
                    away: 7,
                    knockout: false
                }],
                &mut rng
            ),
            Err(MatchdayError::UnknownClub(7))
        );
    }
}
