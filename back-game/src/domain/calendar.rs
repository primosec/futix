use chrono_tz::Tz;

pub const LEAGUE_DAYS_PER_WEEK: usize = 6;
pub const PREPARATION_DAYS: usize = 7;
pub const GAME_TIME_ZONE: Tz = chrono_tz::America::Sao_Paulo;
pub const MATCH_HOUR: u32 = 20;
pub const LINEUP_LOCK_HOUR: u32 = 19;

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

    #[must_use]
    pub const fn days_from_monday(self) -> u32 {
        match self {
            Self::Monday => 0,
            Self::Tuesday => 1,
            Self::Wednesday => 2,
            Self::Thursday => 3,
            Self::Friday => 4,
            Self::Saturday => 5,
            Self::Sunday => 6,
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

const REST_WEEKDAYS: [Weekday; LEAGUE_DAYS_PER_WEEK] = [
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Tuesday,
    Weekday::Friday,
    Weekday::Monday,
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
    let rest = rest_days(weeks, LEAGUE_DAYS_PER_WEEK * weeks - league_rounds);
    let first_half = league_rounds / 2;

    let mut played = 0;
    let mut eligible = Vec::with_capacity(weeks);
    for week in 0..weeks {
        played += LEAGUE_WEEKDAYS
            .iter()
            .filter(|weekday| !rest.contains(&(week, **weekday)))
            .count();
        if played >= first_half {
            eligible.push(week);
        }
    }
    let cup_weeks = &eligible[eligible.len().saturating_sub(cup_stages)..];
    let extra_cup_weeks = cup_stages.saturating_sub(cup_weeks.len());

    let mut days = Vec::with_capacity(weeks * 7 + extra_cup_weeks);
    let mut round = 0;
    let mut stage = 0;
    for week in 0..weeks {
        for weekday in LEAGUE_WEEKDAYS {
            let matchday = if rest.contains(&(week, weekday)) {
                Matchday::Rest
            } else {
                round += 1;
                Matchday::League(round - 1)
            };
            days.push(Day {
                week,
                weekday,
                matchday,
            });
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

fn rest_days(weeks: usize, count: usize) -> Vec<(usize, Weekday)> {
    REST_WEEKDAYS
        .into_iter()
        .flat_map(|weekday| {
            (1..weeks)
                .chain((weeks > 0).then_some(0))
                .map(move |week| (week, weekday))
        })
        .take(count)
        .collect()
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

    fn midweek_rest(days: &[Day]) -> Vec<(usize, Weekday)> {
        days.iter()
            .filter(|day| day.weekday != Weekday::Sunday && day.matchday == Matchday::Rest)
            .map(|day| (day.week, day.weekday))
            .collect()
    }

    #[test]
    fn twenty_clubs_play_seven_weeks_from_monday_to_the_cup_final_on_sunday() {
        let days = season(38, 3);
        assert_eq!(league_rounds(&days), (0..38).collect::<Vec<_>>());
        assert_eq!(days.len(), 7 * 7);
        let first = days.first().copied().expect("a season has days");
        assert_eq!(
            (first.weekday, first.matchday),
            (Weekday::Monday, Matchday::League(0))
        );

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
    fn the_four_spare_days_are_wednesdays_of_the_second_to_fifth_weeks() {
        assert_eq!(
            midweek_rest(&season(38, 3)),
            (1..=4)
                .map(|week| (week, Weekday::Wednesday))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            midweek_rest(&season(34, 3)),
            vec![(1, Weekday::Wednesday), (2, Weekday::Wednesday)]
        );
    }

    #[test]
    fn the_cup_plays_on_the_last_three_sundays_after_the_first_half() {
        let days = season(38, 3);
        let sundays: Vec<(usize, Matchday)> = days
            .iter()
            .filter(|day| day.weekday == Weekday::Sunday)
            .map(|day| (day.week, day.matchday))
            .collect();
        assert_eq!(
            sundays.get(4..),
            Some(
                [
                    (4, Matchday::Cup(0)),
                    (5, Matchday::Cup(1)),
                    (6, Matchday::Cup(2))
                ]
                .as_slice()
            )
        );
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
    fn every_week_runs_from_monday_to_sunday() {
        let days = season(38, 3);
        for week in 0..7 {
            let in_week: Vec<Weekday> = days
                .iter()
                .filter(|day| day.week == week)
                .map(|day| day.weekday)
                .collect();
            assert_eq!(in_week.len(), 7);
            assert_eq!(in_week.first(), Some(&Weekday::Monday));
            assert_eq!(in_week.last(), Some(&Weekday::Sunday));
        }
    }

    #[test]
    fn the_preparation_week_ends_the_day_before_the_league_starts() {
        assert_eq!(
            preparation(Weekday::Monday),
            vec![
                Weekday::Monday,
                Weekday::Tuesday,
                Weekday::Wednesday,
                Weekday::Thursday,
                Weekday::Friday,
                Weekday::Saturday,
                Weekday::Sunday,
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
