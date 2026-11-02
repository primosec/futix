pub type Round = Vec<(usize, usize)>;

#[must_use]
pub fn double_round_robin(teams: usize) -> Vec<Round> {
    if teams < 2 {
        return Vec::new();
    }
    let slots = teams + teams % 2;
    let mut rotation: Vec<usize> = (0..slots).collect();
    let mut first_leg = Vec::with_capacity(slots - 1);

    for round in 0..slots - 1 {
        let mut matches = Vec::with_capacity(slots / 2);
        for index in 0..slots / 2 {
            let (Some(&first), Some(&second)) =
                (rotation.get(index), rotation.get(slots - 1 - index))
            else {
                continue;
            };
            if first >= teams || second >= teams {
                continue;
            }
            let pairing = if (round + index) % 2 == 0 {
                (first, second)
            } else {
                (second, first)
            };
            matches.push(pairing);
        }
        first_leg.push(matches);
        if let Some(last) = rotation.pop() {
            rotation.insert(1, last);
        }
    }

    let second_leg: Vec<Round> = first_leg
        .iter()
        .map(|round| round.iter().map(|&(home, away)| (away, home)).collect())
        .collect();
    first_leg.into_iter().chain(second_leg).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::double_round_robin;

    #[test]
    fn twenty_teams_play_thirty_eight_rounds_of_ten_matches() {
        let rounds = double_round_robin(20);
        assert_eq!(rounds.len(), 38);
        assert!(rounds.iter().all(|round| round.len() == 10));
    }

    #[test]
    fn every_ordered_pair_meets_exactly_once() {
        for teams in [2, 4, 7, 18, 20] {
            let mut seen = BTreeSet::new();
            for round in double_round_robin(teams) {
                for pairing in round {
                    assert!(
                        seen.insert(pairing),
                        "{pairing:?} repeated with {teams} teams"
                    );
                }
            }
            assert_eq!(seen.len(), teams * (teams - 1));
        }
    }

    #[test]
    fn nobody_plays_twice_in_the_same_round() {
        for round in double_round_robin(20) {
            let mut playing = BTreeSet::new();
            for (home, away) in round {
                assert!(playing.insert(home));
                assert!(playing.insert(away));
            }
        }
    }

    #[test]
    fn every_team_plays_half_its_matches_at_home() {
        let rounds = double_round_robin(20);
        for team in 0..20 {
            let home_games = rounds
                .iter()
                .flatten()
                .filter(|(home, _)| *home == team)
                .count();
            assert_eq!(home_games, 19);
        }
    }

    #[test]
    fn fewer_than_two_teams_have_no_fixtures() {
        assert_eq!(double_round_robin(0), Vec::<super::Round>::new());
        assert_eq!(double_round_robin(1), Vec::<super::Round>::new());
    }
}
