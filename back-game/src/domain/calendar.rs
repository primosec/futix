pub const LEAGUE_DAYS_PER_WEEK: usize = 6;
pub const PREPARATION_DAYS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Monday => Self::Tuesday,
            Self::Tuesday => Self::Wednesday,
            Self::Wednesday => Self::Thursday,
            Self::Thursday => Self::Friday,
            Self::Friday => Self::Saturday,
            Self::Saturday => Self::Sunday,
            Self::Sunday => Self::Monday,
        }
    }
}

#[must_use]
pub fn preparation(first_league_day: Weekday) -> Vec<Weekday> {
    std::iter::successors(Some(first_league_day), |day| Some(day.next()))
        .take(PREPARATION_DAYS)
        .collect()
}

const LEAGUE_WEEKDAYS: [Weekday; LEAGUE_DAYS_PER_WEEK] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matchday {
    League(usize),
    Cup(usize),
    Rest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub week: usize,
    pub weekday: Weekday,
    pub matchday: Matchday,
}

#[must_use]
pub fn season(league_rounds: usize, cup_stages: usize) -> Vec<Day> {
    let weeks = league_rounds.div_ceil(LEAGUE_DAYS_PER_WEEK);
    let first_week_rounds = league_rounds - LEAGUE_DAYS_PER_WEEK * weeks.saturating_sub(1);
    let first_half = league_rounds / 2;

    let eligible: Vec<usize> = (0..weeks)
        .filter(|week| first_week_rounds + LEAGUE_DAYS_PER_WEEK * week >= first_half)
        .collect();
    let cup_weeks = &eligible[eligible.len().saturating_sub(cup_stages)..];
    let extra_cup_weeks = cup_stages.saturating_sub(cup_weeks.len());

    let mut days = Vec::with_capacity(league_rounds + weeks + extra_cup_weeks);
    let mut round = 0;
    let mut stage = 0;
    for week in 0..weeks {
        let rounds_this_week = if week == 0 {
            first_week_rounds
        } else {
            LEAGUE_DAYS_PER_WEEK
        };
        for weekday in LEAGUE_WEEKDAYS
            .into_iter()
            .skip(LEAGUE_DAYS_PER_WEEK - rounds_this_week)
        {
            days.push(Day {
                week,
                weekday,
                matchday: Matchday::League(round),
            });
            round += 1;
        }
        let matchday = if cup_weeks.contains(&week) {
            stage += 1;
            Matchday::Cup(stage - 1)
        } else {
            Matchday::Rest
        };
        days.push(Day {
            week,
            weekday: Weekday::Sunday,
            matchday,
        });
    }
    for extra in 0..extra_cup_weeks {
        days.push(Day {
            week: weeks + extra,
            weekday: Weekday::Sunday,
            matchday: Matchday::Cup(stage),
        });
        stage += 1;
    }
    days
}

#[cfg(test)]
mod tests {
    use super::{Day, Matchday, Weekday, preparation, season};

    fn league_rounds(days: &[Day]) -> Vec<usize> {
        days.iter()
            .filter_map(|day| match day.matchday {
                Matchday::League(round) => Some(round),
                _ => None,
            })
            .collect()
    }

    fn cup_days(days: &[Day]) -> Vec<(usize, usize)> {
        days.iter()
            .enumerate()
            .filter_map(|(index, day)| match day.matchday {
                Matchday::Cup(stage) => Some((index, stage)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn twenty_clubs_start_on_friday_and_end_with_the_cup_final_on_sunday() {
        let days = season(38, 3);
        assert_eq!(league_rounds(&days), (0..38).collect::<Vec<_>>());
        assert_eq!(days.first().map(|day| day.weekday), Some(Weekday::Friday));
        assert_eq!(days.len(), 38 + 7);

        let last = days.last().copied().expect("a season has days");
        assert_eq!(last.weekday, Weekday::Sunday);
        assert_eq!(last.matchday, Matchday::Cup(2));
        let before_last = days
            .get(days.len() - 2)
            .copied()
            .expect("a season has days");
        assert_eq!(before_last.matchday, Matchday::League(37));
        assert_eq!(before_last.weekday, Weekday::Saturday);
    }

    #[test]
    fn the_cup_starts_only_after_the_first_half_of_the_league() {
        for rounds in [34, 38] {
            let days = season(rounds, 3);
            let cup = cup_days(&days);
            assert_eq!(
                cup.iter().map(|(_, stage)| *stage).collect::<Vec<_>>(),
                vec![0, 1, 2]
            );
            let first_cup_day = cup.first().map(|(index, _)| *index).expect("cup days");
            let played_before =
                league_rounds(days.get(..first_cup_day).expect("valid range")).len();
            assert!(played_before >= rounds / 2, "{played_before} of {rounds}");
        }
    }

    #[test]
    fn every_week_has_a_sunday_and_at_most_six_league_days() {
        let days = season(38, 3);
        for week in 0..7 {
            let in_week: Vec<&Day> = days.iter().filter(|day| day.week == week).collect();
            assert!(in_week.len() <= 7);
            assert_eq!(in_week.last().map(|day| day.weekday), Some(Weekday::Sunday));
        }
    }

    #[test]
    fn the_preparation_week_ends_the_day_before_the_league_starts() {
        assert_eq!(
            preparation(Weekday::Friday),
            vec![
                Weekday::Friday,
                Weekday::Saturday,
                Weekday::Sunday,
                Weekday::Monday,
                Weekday::Tuesday,
                Weekday::Wednesday,
                Weekday::Thursday,
            ]
        );
    }

    #[test]
    fn without_a_cup_sundays_are_rest_days() {
        let days = season(38, 0);
        assert_eq!(cup_days(&days), Vec::new());
        assert!(
            days.iter()
                .filter(|day| day.weekday == Weekday::Sunday)
                .all(|day| day.matchday == Matchday::Rest)
        );
    }

    #[test]
    fn short_leagues_play_the_remaining_cup_stages_after_the_last_round() {
        let days = season(6, 3);
        let stages: Vec<usize> = cup_days(&days)
            .into_iter()
            .map(|(_, stage)| stage)
            .collect();
        assert_eq!(stages, vec![0, 1, 2]);
        assert_eq!(league_rounds(&days).len(), 6);
    }
}
