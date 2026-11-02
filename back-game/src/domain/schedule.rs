use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone, Utc, Weekday};
use rand::{Rng, seq::SliceRandom};

use super::{
    calendar::{self, Day, GAME_TIME_ZONE, MATCH_HOUR, Matchday, PREPARATION_DAYS},
    cup::{CUP_CLUBS, CUP_STAGES},
    fixtures::double_round_robin,
};

pub const START_CHOICES: u64 = 4;
const DAYS_PER_WEEK: u64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    #[error("the season starts on a Monday")]
    NotMonday,
    #[error(
        "the season starts on one of the first {START_CHOICES} Mondays after a full preparation week"
    )]
    OutOfWindow,
    #[error("the date cannot be scheduled")]
    OutOfRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fixture {
    pub round: usize,
    pub slot: usize,
    pub date: NaiveDate,
    pub home: usize,
    pub away: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CupSlot {
    pub stage: usize,
    pub slot: usize,
    pub date: NaiveDate,
}

#[must_use]
pub fn start_options(now: DateTime<Utc>) -> Vec<NaiveDate> {
    let today = now.with_timezone(&GAME_TIME_ZONE).date_naive();
    let first = u64::try_from(PREPARATION_DAYS)
        .ok()
        .and_then(|days| today.checked_add_days(Days::new(days)))
        .and_then(|earliest| {
            let wait = (7 - earliest.weekday().num_days_from_monday()) % 7;
            earliest.checked_add_days(Days::new(u64::from(wait)))
        });
    first.map_or_else(Vec::new, |first| {
        (0..START_CHOICES)
            .map_while(|week| first.checked_add_days(Days::new(week * DAYS_PER_WEEK)))
            .collect()
    })
}

pub fn season_start(
    now: DateTime<Utc>,
    chosen: Option<NaiveDate>,
) -> Result<NaiveDate, StartError> {
    let options = start_options(now);
    match chosen {
        None => options.first().copied().ok_or(StartError::OutOfRange),
        Some(date) if date.weekday() != Weekday::Mon => Err(StartError::NotMonday),
        Some(date) if options.contains(&date) => Ok(date),
        Some(_) => Err(StartError::OutOfWindow),
    }
}

#[must_use]
pub fn kickoff(date: NaiveDate) -> Option<DateTime<Utc>> {
    GAME_TIME_ZONE
        .from_local_datetime(&date.and_hms_opt(MATCH_HOUR, 0, 0)?)
        .earliest()
        .map(|local| local.with_timezone(&Utc))
}

#[must_use]
pub fn date_of(starts_on: NaiveDate, day: &Day) -> Option<NaiveDate> {
    let offset = u64::try_from(day.week)
        .ok()?
        .checked_mul(DAYS_PER_WEEK)?
        .checked_add(u64::from(day.weekday.days_from_monday()))?;
    starts_on.checked_add_days(Days::new(offset))
}

pub fn league_fixtures(
    clubs: usize,
    starts_on: NaiveDate,
    rng: &mut impl Rng,
) -> Option<Vec<Fixture>> {
    let rounds = double_round_robin(clubs);
    let mut order: Vec<usize> = (0..clubs).collect();
    order.shuffle(rng);

    let mut fixtures = Vec::with_capacity(rounds.iter().map(Vec::len).sum());
    for day in calendar::season(rounds.len(), CUP_STAGES) {
        let Matchday::League(round) = day.matchday else {
            continue;
        };
        let date = date_of(starts_on, &day)?;
        for (slot, &(home, away)) in rounds.get(round)?.iter().enumerate() {
            fixtures.push(Fixture {
                round,
                slot,
                date,
                home: *order.get(home)?,
                away: *order.get(away)?,
            });
        }
    }
    Some(fixtures)
}

#[must_use]
pub fn cup_slots(league_rounds: usize, starts_on: NaiveDate) -> Option<Vec<CupSlot>> {
    let mut slots = Vec::new();
    for day in calendar::season(league_rounds, CUP_STAGES) {
        let Matchday::Cup(stage) = day.matchday else {
            continue;
        };
        let date = date_of(starts_on, &day)?;
        let ties = CUP_CLUBS >> (stage + 1);
        slots.extend((0..ties).map(|slot| CupSlot { stage, slot, date }));
    }
    Some(slots)
}

#[must_use]
pub fn draw_places(clubs: usize, rng: &mut impl Rng) -> Vec<usize> {
    let mut places: Vec<usize> = (0..clubs).collect();
    places.shuffle(rng);
    places
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use chrono::{DateTime, NaiveDate, Utc};
    use rand::{SeedableRng, rngs::ChaCha8Rng};

    use super::{
        StartError, cup_slots, draw_places, kickoff, league_fixtures, season_start, start_options,
    };

    fn utc(raw: &str) -> DateTime<Utc> {
        raw.parse().expect("valid timestamp")
    }

    fn day(raw: &str) -> NaiveDate {
        raw.parse().expect("valid date")
    }

    fn days(raw: &[&str]) -> Vec<NaiveDate> {
        raw.iter().map(|value| day(value)).collect()
    }

    #[test]
    fn the_options_are_the_first_four_mondays_after_a_full_week() {
        assert_eq!(
            start_options(utc("2026-11-02T13:00:00Z")),
            days(&["2026-11-09", "2026-11-16", "2026-11-23", "2026-11-30"])
        );
        assert_eq!(
            start_options(utc("2026-11-03T13:00:00Z")),
            days(&["2026-11-16", "2026-11-23", "2026-11-30", "2026-12-07"])
        );
    }

    #[test]
    fn the_days_are_counted_in_brasilia_time() {
        let monday_night_in_brasilia = utc("2026-11-03T02:00:00Z");
        assert_eq!(
            start_options(monday_night_in_brasilia).first(),
            Some(&day("2026-11-09"))
        );
    }

    #[test]
    fn the_owner_picks_one_of_the_options_or_gets_the_first() {
        let now = utc("2026-11-02T13:00:00Z");
        assert_eq!(season_start(now, None), Ok(day("2026-11-09")));
        assert_eq!(
            season_start(now, Some(day("2026-11-23"))),
            Ok(day("2026-11-23"))
        );
        assert_eq!(
            season_start(now, Some(day("2026-11-10"))),
            Err(StartError::NotMonday)
        );
        assert_eq!(
            season_start(now, Some(day("2026-11-02"))),
            Err(StartError::OutOfWindow)
        );
        assert_eq!(
            season_start(now, Some(day("2026-12-07"))),
            Err(StartError::OutOfWindow)
        );
    }

    #[test]
    fn matches_kick_off_at_eight_pm_in_brasilia() {
        assert_eq!(
            kickoff(day("2026-11-09")),
            Some(utc("2026-11-09T23:00:00Z"))
        );
    }

    #[test]
    fn the_league_runs_from_the_first_monday_to_the_seventh_saturday() {
        let mut rng = ChaCha8Rng::seed_from_u64(7);
        let fixtures = league_fixtures(20, day("2026-11-09"), &mut rng).expect("fixtures");
        assert_eq!(fixtures.len(), 380);
        assert_eq!(
            fixtures.first().map(|fixture| fixture.date),
            Some(day("2026-11-09"))
        );
        assert_eq!(
            fixtures.last().map(|fixture| fixture.date),
            Some(day("2026-12-26"))
        );
        let dates: BTreeSet<NaiveDate> = fixtures.iter().map(|fixture| fixture.date).collect();
        assert_eq!(dates.len(), 38);
        for rest in ["2026-11-18", "2026-11-25", "2026-12-02", "2026-12-09"] {
            assert!(!dates.contains(&day(rest)), "{rest}");
        }

        let pairs: BTreeSet<(usize, usize)> = fixtures
            .iter()
            .map(|fixture| (fixture.home, fixture.away))
            .collect();
        assert_eq!(pairs.len(), 380);
        for date in dates {
            let playing: Vec<usize> = fixtures
                .iter()
                .filter(|fixture| fixture.date == date)
                .flat_map(|fixture| [fixture.home, fixture.away])
                .collect();
            let unique: BTreeSet<usize> = playing.iter().copied().collect();
            assert_eq!((playing.len(), unique.len()), (20, 20));
        }
    }

    #[test]
    fn the_draw_changes_who_meets_whom_each_round() {
        let opening = |seed: u64| {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            league_fixtures(20, day("2026-11-09"), &mut rng)
                .expect("fixtures")
                .into_iter()
                .filter(|fixture| fixture.round == 0)
                .map(|fixture| (fixture.home, fixture.away))
                .collect::<Vec<_>>()
        };
        assert_ne!(opening(1), opening(2));
        assert_eq!(opening(3), opening(3));
    }

    #[test]
    fn the_cup_waits_on_the_last_three_sundays() {
        let slots = cup_slots(38, day("2026-11-09")).expect("cup slots");
        let summary: Vec<(usize, usize, NaiveDate)> = slots
            .iter()
            .map(|slot| (slot.stage, slot.slot, slot.date))
            .collect();
        let mut expected: Vec<(usize, usize, NaiveDate)> =
            (0..4).map(|slot| (0, slot, day("2026-12-13"))).collect();
        expected.extend((0..2).map(|slot| (1, slot, day("2026-12-20"))));
        expected.push((2, 0, day("2026-12-27")));
        assert_eq!(summary, expected);
    }

    #[test]
    fn the_tiebreak_draw_ranks_every_club_once() {
        let mut rng = ChaCha8Rng::seed_from_u64(11);
        let mut places = draw_places(20, &mut rng);
        places.sort_unstable();
        assert_eq!(places, (0..20).collect::<Vec<_>>());
    }
}
