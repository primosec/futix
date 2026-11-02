pub type Round = Vec<(usize, usize)>;

#[must_use]
pub fn double_round_robin(teams: usize) -> Vec<Round> {
    if teams < 2 {
        return Vec::new();
    }
    let slots = teams + teams % 2;
    let pivot = slots - 1;
    let cycle = slots - 1;
    let mut first_leg = Vec::with_capacity(cycle);

    for round in 0..cycle {
        let mut matches = Vec::with_capacity(slots / 2);
        let before_the_turn = round + 2 >= cycle;
        matches.push(if (round % 2 == 0) == before_the_turn {
            (pivot, round)
        } else {
            (round, pivot)
        });
        for step in 1..slots / 2 {
            let up = (round + step) % cycle;
            let down = (round + cycle - step) % cycle;
            matches.push(if step % 2 == 1 {
                (up, down)
            } else {
                (down, up)
            });
        }
        matches.retain(|&(home, away)| home < teams && away < teams);
        first_leg.push(matches);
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

    fn longest_run(teams: usize, team: usize) -> usize {
        let venues: Vec<bool> = double_round_robin(teams)
            .iter()
            .filter_map(|round| {
                round.iter().find_map(|&(home, away)| {
                    (home == team || away == team).then_some(home == team)
                })
            })
            .collect();
        let mut longest = 0;
        let mut current = 0;
        let mut previous = None;
        for venue in venues {
            current = if previous == Some(venue) {
                current + 1
            } else {
                1
            };
            longest = longest.max(current);
            previous = Some(venue);
        }
        longest
    }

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
    fn no_team_plays_more_than_two_in_a_row_at_home_or_away() {
        for teams in [16, 18, 20] {
            let long: Vec<(usize, usize)> = (0..teams)
                .map(|team| (team, longest_run(teams, team)))
                .filter(|(_, run)| *run > 2)
                .collect();
            assert_eq!(long, Vec::new(), "{teams} teams");
        }
    }

    #[test]
    fn fewer_than_two_teams_have_no_fixtures() {
        assert_eq!(double_round_robin(0), Vec::<super::Round>::new());
        assert_eq!(double_round_robin(1), Vec::<super::Round>::new());
    }
}
