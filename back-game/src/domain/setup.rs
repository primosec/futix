use std::{cmp::Reverse, ops::RangeInclusive};

use rand::{Rng, RngExt, seq::SliceRandom};

use super::{
    academy,
    formation::Formation,
    player::{Player, PlayerError},
    position::Position,
    progression::Progress,
    rating::Rating,
    roster,
};

pub const DIVISION_CLUBS: usize = 20;
pub const LEAGUE_ROUNDS: usize = 2 * (DIVISION_CLUBS - 1);
pub const BASE_SQUAD: usize = 20;

const STARTER_BAND: RangeInclusive<u8> = 64..=72;
const RESERVE_BAND: RangeInclusive<u8> = 56..=64;
const BASE_AGES: RangeInclusive<u8> = 18..=33;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tier {
    Starter,
    Reserve,
}

const BASE_TEMPLATE: [(Position, Tier); BASE_SQUAD] = [
    (Position::Gol, Tier::Starter),
    (Position::Ld, Tier::Starter),
    (Position::Le, Tier::Starter),
    (Position::Zag, Tier::Starter),
    (Position::Zag, Tier::Starter),
    (Position::Vol, Tier::Starter),
    (Position::Mc, Tier::Starter),
    (Position::Md, Tier::Starter),
    (Position::Me, Tier::Starter),
    (Position::Mei, Tier::Starter),
    (Position::Pd, Tier::Starter),
    (Position::Pe, Tier::Starter),
    (Position::Ata, Tier::Starter),
    (Position::Ata, Tier::Starter),
    (Position::Gol, Tier::Reserve),
    (Position::Zag, Tier::Reserve),
    (Position::Vol, Tier::Reserve),
    (Position::Mc, Tier::Reserve),
    (Position::Mei, Tier::Reserve),
    (Position::Ata, Tier::Reserve),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pyramid {
    pub first: &'static str,
    pub second: &'static str,
    pub third: Option<&'static str>,
}

impl Pyramid {
    #[must_use]
    pub fn leagues(self) -> Vec<&'static str> {
        [Some(self.first), Some(self.second), self.third]
            .into_iter()
            .flatten()
            .collect()
    }
}

pub const BRASILEIRAO_A: &str = "Brasileirão Série A";
pub const BRASILEIRAO_B: &str = "Brasileirão Série B";
pub const BRASILEIRAO_C: &str = "Brasileirão Série C";

pub const PYRAMIDS: [Pyramid; 6] = [
    Pyramid {
        first: BRASILEIRAO_A,
        second: BRASILEIRAO_B,
        third: Some(BRASILEIRAO_C),
    },
    Pyramid {
        first: "Premier League",
        second: "EFL Championship",
        third: Some("EFL League One"),
    },
    Pyramid {
        first: "LALIGA EA SPORTS",
        second: "LALIGA HYPERMOTION",
        third: None,
    },
    Pyramid {
        first: "Serie A Enilive",
        second: "Serie BKT",
        third: None,
    },
    Pyramid {
        first: "Bundesliga",
        second: "Bundesliga 2",
        third: Some("3. Liga"),
    },
    Pyramid {
        first: "Ligue 1 McDonald's",
        second: "Ligue 2 BKT",
        third: None,
    },
];

#[must_use]
pub fn pyramid(first: &str) -> Option<Pyramid> {
    PYRAMIDS.into_iter().find(|pyramid| pyramid.first == first)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub strength: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divisions {
    pub first: Vec<Candidate>,
    pub second: Vec<Candidate>,
}

impl Divisions {
    #[must_use]
    pub fn missing(&self) -> (usize, usize) {
        (
            DIVISION_CLUBS.saturating_sub(self.first.len()),
            DIVISION_CLUBS.saturating_sub(self.second.len()),
        )
    }
}

#[must_use]
pub fn split_divisions(
    first: Vec<Candidate>,
    second: Vec<Candidate>,
    third: Vec<Candidate>,
) -> Divisions {
    let mut first = strongest_first(first);
    let mut below = second;
    if first.len() > DIVISION_CLUBS {
        below.extend(first.split_off(DIVISION_CLUBS));
    }
    let mut below = strongest_first(below);
    let promoted = DIVISION_CLUBS.saturating_sub(first.len()).min(below.len());
    first.extend(below.drain(..promoted));
    below.truncate(DIVISION_CLUBS);

    let missing = DIVISION_CLUBS.saturating_sub(below.len());
    below.extend(strongest_first(third).into_iter().take(missing));

    Divisions {
        first,
        second: below,
    }
}

fn strongest_first(mut candidates: Vec<Candidate>) -> Vec<Candidate> {
    candidates.sort_by(|a, b| {
        b.strength
            .cmp(&a.strength)
            .then_with(|| a.name.cmp(&b.name))
    });
    candidates
}

pub fn call_ups(
    existing: &[Player],
    minimum: usize,
    formation: Formation,
    rng: &mut impl Rng,
) -> Result<Vec<(Player, Progress)>, PlayerError> {
    let mut squad: Vec<Player> = existing.to_vec();
    let mut called = Vec::new();
    while squad.len() < minimum {
        let current: Vec<&Player> = squad.iter().collect();
        let position = roster::neediest_position(&current, formation).unwrap_or(Position::Mc);
        let (player, progress) = academy::prospect_at(position, rng)?;
        squad.push(player.clone());
        called.push((player, progress));
    }
    Ok(called)
}

pub fn base_squads(
    clubs: usize,
    rng: &mut impl Rng,
) -> Result<Vec<Vec<(Player, Progress)>>, PlayerError> {
    let mut squads: Vec<Vec<(Player, Progress)>> =
        (0..clubs).map(|_| Vec::with_capacity(BASE_SQUAD)).collect();
    let mut totals = vec![0_u32; clubs];
    let mut draw_order: Vec<usize> = (0..clubs).collect();
    draw_order.shuffle(rng);

    for (position, tier) in BASE_TEMPLATE {
        let band = match tier {
            Tier::Starter => STARTER_BAND,
            Tier::Reserve => RESERVE_BAND,
        };
        let mut batch = Vec::with_capacity(clubs);
        for _ in 0..clubs {
            let overall = Rating::saturating(u32::from(rng.random_range(band.clone())));
            let age = rng.random_range(BASE_AGES);
            let player = academy::generate(position, overall, age, rng)?;
            let progress = Progress::rolled_for(&player, rng);
            batch.push((player, progress));
        }
        batch.sort_by_key(|(player, _)| Reverse(player.overall()));

        let mut receivers = draw_order.clone();
        receivers.sort_by_key(|club| totals.get(*club).copied().unwrap_or_default());
        for (club, entry) in receivers.into_iter().zip(batch) {
            if let Some(total) = totals.get_mut(club) {
                *total += u32::from(entry.0.overall().value());
            }
            if let Some(squad) = squads.get_mut(club) {
                squad.push(entry);
            }
        }
    }
    Ok(squads)
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};

    use super::{
        BASE_SQUAD, Candidate, DIVISION_CLUBS, LEAGUE_ROUNDS, base_squads, call_ups, pyramid,
        split_divisions,
    };
    use crate::domain::{fixtures::double_round_robin, formation::Formation, position::Position};

    #[test]
    fn a_division_plays_every_club_home_and_away() {
        assert_eq!(double_round_robin(DIVISION_CLUBS).len(), LEAGUE_ROUNDS);
    }

    fn clubs(prefix: &str, count: u32, base: u32) -> Vec<Candidate> {
        (0..count)
            .map(|index| Candidate {
                name: format!("{prefix}{index:02}"),
                strength: base - index,
            })
            .collect()
    }

    fn names(candidates: &[Candidate]) -> Vec<&str> {
        candidates.iter().map(|club| club.name.as_str()).collect()
    }

    #[test]
    fn twenty_and_twenty_four_keep_the_twenty_strongest_below() {
        let divisions = split_divisions(clubs("A", 20, 1_500), clubs("B", 24, 1_300), Vec::new());
        assert_eq!(divisions.first.len(), DIVISION_CLUBS);
        assert_eq!(divisions.second.len(), DIVISION_CLUBS);
        assert!(names(&divisions.second).contains(&"B19"));
        assert!(!names(&divisions.second).contains(&"B20"));
    }

    #[test]
    fn short_divisions_are_completed_with_the_strongest_from_below() {
        let divisions = split_divisions(
            clubs("A", 18, 1_500),
            clubs("B", 18, 1_300),
            clubs("C", 5, 1_100),
        );
        let first = names(&divisions.first);
        assert!(first.contains(&"B00") && first.contains(&"B01"));
        assert!(!first.contains(&"B02"));
        let second = names(&divisions.second);
        assert_eq!(
            second.iter().filter(|name| name.starts_with('C')).count(),
            4
        );
        assert!(!second.contains(&"C04"));
    }

    #[test]
    fn a_crowded_first_division_sends_the_weakest_down() {
        let divisions = split_divisions(clubs("A", 22, 1_500), clubs("B", 20, 1_300), Vec::new());
        assert!(!names(&divisions.first).contains(&"A20"));
        let second = names(&divisions.second);
        assert!(second.contains(&"A20") && second.contains(&"A21"));
        assert!(!second.contains(&"B18"));
    }

    #[test]
    fn missing_clubs_are_reported_per_division() {
        let france = split_divisions(clubs("A", 18, 1_500), clubs("B", 18, 1_300), Vec::new());
        assert_eq!(france.missing(), (0, 4));
        let lonely = split_divisions(clubs("A", 12, 1_500), Vec::new(), Vec::new());
        assert_eq!(lonely.missing(), (8, 20));
    }

    #[test]
    fn short_squads_are_completed_where_cover_is_missing() {
        let mut rng = ChaCha8Rng::seed_from_u64(32);
        let keeper = crate::domain::academy::generate(
            Position::Gol,
            crate::domain::rating::Rating::new(70).expect("valid rating"),
            25,
            &mut rng,
        )
        .expect("player");
        let called = call_ups(&[keeper], 15, Formation::F442, &mut rng).expect("call ups");
        assert_eq!(called.len(), 14);
        assert!(called.iter().all(|(_, progress)| progress.is_academy()));
        let keepers = called
            .iter()
            .filter(|(player, _)| player.positions().primary() == Position::Gol)
            .count();
        assert!(keepers <= 1, "{keepers} keepers called up");
        assert_eq!(
            call_ups(&[], 0, Formation::F442, &mut rng)
                .expect("none")
                .len(),
            0
        );
    }

    #[test]
    fn known_pyramids_list_their_leagues() {
        let germany = pyramid("Bundesliga").expect("known league");
        assert_eq!(
            germany.leagues(),
            vec!["Bundesliga", "Bundesliga 2", "3. Liga"]
        );
        assert_eq!(pyramid("Eredivisie"), None);
    }

    #[test]
    fn base_squads_are_complete_and_balanced() {
        let squads = base_squads(40, &mut ChaCha8Rng::seed_from_u64(31)).expect("squads");
        assert_eq!(squads.len(), 40);
        let totals: Vec<u32> = squads
            .iter()
            .map(|squad| {
                assert_eq!(squad.len(), BASE_SQUAD);
                assert_eq!(
                    squad
                        .iter()
                        .filter(|(player, _)| player.positions().primary() == Position::Gol)
                        .count(),
                    2
                );
                squad
                    .iter()
                    .map(|(player, _)| u32::from(player.overall().value()))
                    .sum()
            })
            .collect();
        let spread = totals.iter().max().copied().unwrap_or_default()
            - totals.iter().min().copied().unwrap_or_default();
        assert!(
            spread <= 20,
            "total overall spread {spread} over {totals:?}"
        );
    }
}
