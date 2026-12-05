use std::{cmp::Ordering, collections::BTreeMap};

use chrono::{DateTime, Datelike, Days, Duration, NaiveDate, Utc, Weekday};
use rand::{SeedableRng, rngs::ChaCha8Rng};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    convert::{self, DataError},
    preparation::cut_to_squad_limit,
    seasons::rank,
};
use crate::{
    domain::{
        calendar,
        cup::{CUP_CLUBS, CUP_STAGES, Cup, CupError},
        economy::{self, CUP_CHAMPION_PRIZE, CUP_RUNNER_UP_PRIZE, Competition, Money, Venue},
        engine::{MatchEvent, MatchReport, Side, SubstitutionReason},
        league::{LeagueError, LeagueStatus},
        matchday::{self, ABSENT_AFTER_DAYS, LineupPlan, MatchdayError, Pairing, PlayedMatch},
        player::PlayerId,
        roster::{Roster, RosterPlayer},
        schedule,
        setup::LEAGUE_ROUNDS,
        team::TeamSheet,
    },
    repositories::{
        leagues,
        ledger::{self, EXPENSES, NewEntry, SPONSORSHIP, TICKETS},
        lineups::{self, PlayedLineup},
        reports::{
            self, BY_FATIGUE, BY_INJURY, BY_ORDER, GOAL, INJURY, NewEvent, SUBSTITUTION, TACTIC,
        },
        seasons::{
            self, CUP, CupMatch, DayMatch, FinalStanding, LEAGUE, MatchResult, SeasonClubRow,
        },
        titles::{self, NewTitle},
        world::{self, PlayerUpdate},
    },
    security::{self, SecurityError},
};

const FIRST_DIVISION: i16 = 1;
const DIVISIONS: [i16; 2] = [1, 2];
const HOME: &str = "home";
const AWAY: &str = "away";
const COACH: &str = "coach";
const AI: &str = "ai";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tick {
    pub seasons_started: usize,
    pub days_played: usize,
}

impl Tick {
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        self.seasons_started == 0 && self.days_played == 0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SchedulerError {
    #[error("the season calendar is out of range")]
    Schedule,
    #[error(transparent)]
    League(#[from] LeagueError),
    #[error(transparent)]
    Matchday(#[from] MatchdayError),
    #[error(transparent)]
    Cup(#[from] CupError),
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Security(#[from] SecurityError),
    #[error(transparent)]
    Task(#[from] tokio::task::JoinError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[must_use]
pub fn season_days() -> usize {
    calendar::season(LEAGUE_ROUNDS, CUP_STAGES).len()
}

pub async fn run_due(pool: &PgPool, now: DateTime<Utc>) -> Result<Tick, SchedulerError> {
    let mut tick = Tick::default();
    for league_id in seasons::starting_leagues(pool, schedule::local_date(now)).await? {
        match start_season(pool, league_id, now).await {
            Ok(true) => tick.seasons_started += 1,
            Ok(false) => {}
            Err(error) => {
                tracing::error!(%league_id, error = %crate::telemetry::causes(&error), "season start failed");
            }
        }
    }
    let days = i16::try_from(season_days()).map_err(|_| SchedulerError::Schedule)?;
    for league in seasons::playing_leagues(pool, days).await? {
        if schedule::kickoff(league.next_day).is_none_or(|kickoff| kickoff > now) {
            continue;
        }
        let league_id = league.id;
        loop {
            match play_next_day(pool, league_id, now).await {
                Ok(true) => tick.days_played += 1,
                Ok(false) => break,
                Err(error) => {
                    tracing::error!(%league_id, error = %crate::telemetry::causes(&error), "matchday failed");
                    break;
                }
            }
        }
    }
    Ok(tick)
}

async fn start_season(
    pool: &PgPool,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, SchedulerError> {
    let mut transaction = pool.begin().await?;
    let Some(league) = leagues::lock(&mut transaction, league_id).await? else {
        return Ok(false);
    };
    if LeagueStatus::parse(&league.status)? != LeagueStatus::Preparation {
        return Ok(false);
    }
    let Some(season) = seasons::lock_current(&mut transaction, league_id).await? else {
        return Ok(false);
    };
    if schedule::local_date(now) < season.starts_on {
        return Ok(false);
    }

    let coached: Vec<Uuid> = world::lock_clubs(&mut transaction, league_id)
        .await?
        .into_iter()
        .filter(|club| club.coach_id.is_some())
        .map(|club| club.id)
        .collect();
    let rows = world::club_players(&mut *transaction, league_id, &coached).await?;
    let released = cut_to_squad_limit(&rows)?;
    world::release_players(&mut transaction, league_id, &released).await?;
    let discarded = lineups::clear_league(&mut transaction, league_id).await?;
    leagues::start_season(&mut transaction, league_id).await?;
    transaction.commit().await?;
    tracing::info!(%league_id, released = released.len(), discarded, "season started");
    Ok(true)
}

async fn play_next_day(
    pool: &PgPool,
    league_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, SchedulerError> {
    let mut transaction = pool.begin().await?;
    let Some(season) = seasons::lock_current(&mut transaction, league_id).await? else {
        return Ok(false);
    };
    let day = u64::try_from(season.days_played).map_err(|_| SchedulerError::Schedule)?;
    if usize::try_from(day).map_err(|_| SchedulerError::Schedule)? >= season_days() {
        return Ok(false);
    }
    let date = season
        .starts_on
        .checked_add_days(Days::new(day))
        .ok_or(SchedulerError::Schedule)?;
    let kickoff = schedule::kickoff(date).ok_or(SchedulerError::Schedule)?;
    if kickoff > now {
        return Ok(false);
    }

    let clubs = seasons::season_clubs(&mut *transaction, season.id).await?;
    let matches = seasons::day_matches(&mut transaction, season.id, kickoff).await?;
    let index: BTreeMap<Uuid, usize> = clubs
        .iter()
        .enumerate()
        .map(|(position, club)| (club.club_id, position))
        .collect();
    let rosters = load_rosters(&mut transaction, league_id, &index).await?;
    let plans = coach_plans(&mut transaction, league_id, &index, kickoff).await?;
    let pairings = matches
        .iter()
        .map(|game| {
            let position = |id: &Uuid| index.get(id).copied().ok_or(SchedulerError::Schedule);
            Ok(Pairing {
                home: position(&game.home_club_id)?,
                away: position(&game.away_club_id)?,
                knockout: game.competition == CUP,
            })
        })
        .collect::<Result<Vec<_>, SchedulerError>>()?;

    let seed = security::random_bytes()?;
    let (rosters, played) = tokio::task::spawn_blocking(move || {
        let mut rosters = rosters;
        let mut rng = ChaCha8Rng::from_seed(seed);
        matchday::play_day(&mut rosters, &plans, &pairings, &mut rng)
            .map(|played| (rosters, played))
    })
    .await??;

    let results: Vec<MatchResult> = matches
        .iter()
        .zip(&played)
        .map(|(game, played)| result(game.id, &played.report))
        .collect();
    seasons::record_results(&mut transaction, now, &results).await?;
    let events: Vec<NewEvent> = matches
        .iter()
        .zip(&played)
        .flat_map(|(game, played)| report_events(game.id, &played.report))
        .collect();
    reports::record_events(&mut transaction, league_id, &events).await?;
    lineups::record_played(
        &mut transaction,
        league_id,
        &played_lineups(&matches, &played),
    )
    .await?;
    let updates: Vec<PlayerUpdate> = rosters
        .iter()
        .flat_map(|roster| roster.players().iter().map(convert::player_update))
        .collect();
    world::update_players(&mut transaction, league_id, &updates).await?;
    let mut entries = income_entries(&matches, &played);
    if date.weekday() == Weekday::Sun {
        entries.extend(weekly_expenses(&mut transaction, season.id, date, &clubs).await?);
    }
    ledger::post(&mut transaction, league_id, season.id, &entries).await?;
    let cup = refresh_cup(&mut transaction, season.id, &clubs).await?;
    if usize::try_from(day + 1).map_err(|_| SchedulerError::Schedule)? == season_days() {
        close_season(&mut transaction, league_id, season.id, &clubs, cup.as_ref()).await?;
    }
    seasons::advance_day(&mut transaction, season.id).await?;
    transaction.commit().await?;
    tracing::info!(%league_id, %date, matches = results.len(), "matchday played");
    Ok(true)
}

async fn load_rosters(
    connection: &mut PgConnection,
    league_id: Uuid,
    index: &BTreeMap<Uuid, usize>,
) -> Result<Vec<Roster>, SchedulerError> {
    let club_ids: Vec<Uuid> = index.keys().copied().collect();
    let mut squads: Vec<Vec<RosterPlayer>> = vec![Vec::new(); index.len()];
    for row in world::club_players(&mut *connection, league_id, &club_ids).await? {
        if let Some(squad) = index.get(&row.club_id).and_then(|at| squads.get_mut(*at)) {
            squad.push(convert::roster_player(&row)?);
        }
    }
    Ok(squads.into_iter().map(Roster::new).collect())
}

async fn coach_plans(
    connection: &mut PgConnection,
    league_id: Uuid,
    index: &BTreeMap<Uuid, usize>,
    kickoff: DateTime<Utc>,
) -> Result<Vec<Option<LineupPlan>>, SchedulerError> {
    let mut plans: Vec<Option<LineupPlan>> = vec![None; index.len()];
    let saved = lineups::of_coaches(&mut *connection, league_id).await?;
    let club_ids: Vec<Uuid> = saved.iter().map(|row| row.lineup.club_id).collect();
    let orders = lineups::orders(&mut *connection, league_id, &club_ids).await?;
    for row in saved {
        let present = row
            .coach_seen_at
            .is_some_and(|seen| kickoff - seen <= Duration::days(ABSENT_AFTER_DAYS));
        let slot = index
            .get(&row.lineup.club_id)
            .and_then(|at| plans.get_mut(*at));
        if let (true, Some(slot)) = (present, slot) {
            *slot = Some(convert::lineup_plan(&row.lineup, &orders)?);
        }
    }
    Ok(plans)
}

fn played_lineups(matches: &[DayMatch], played: &[PlayedMatch]) -> Vec<PlayedLineup> {
    matches
        .iter()
        .zip(played)
        .flat_map(|(game, played)| {
            [
                played_lineup(
                    game.id,
                    HOME,
                    game.home_club_id,
                    &played.home,
                    played.home_by_coach,
                ),
                played_lineup(
                    game.id,
                    AWAY,
                    game.away_club_id,
                    &played.away,
                    played.away_by_coach,
                ),
            ]
        })
        .collect()
}

fn income_entries(matches: &[DayMatch], played: &[PlayedMatch]) -> Vec<NewEntry> {
    let mut entries = Vec::with_capacity(matches.len() * 4);
    for (game, played) in matches.iter().zip(played) {
        let competition = if game.competition == CUP {
            Competition::Cup
        } else {
            Competition::League
        };
        for (club_id, venue, side) in [
            (game.home_club_id, Venue::Home, Side::Home),
            (game.away_club_id, Venue::Away, Side::Away),
        ] {
            let income =
                economy::match_income(competition, venue, matchday::outcome(&played.report, side));
            for (kind, money) in [(TICKETS, income.tickets), (SPONSORSHIP, income.sponsorship)] {
                entries.push(NewEntry {
                    club_id,
                    kind,
                    amount: money.reais(),
                    match_id: Some(game.id),
                    lot_id: None,
                    offer_id: None,
                });
            }
        }
    }
    entries
}

async fn weekly_expenses(
    connection: &mut PgConnection,
    season_id: Uuid,
    sunday: NaiveDate,
    clubs: &[SeasonClubRow],
) -> Result<Vec<NewEntry>, SchedulerError> {
    let monday = sunday
        .checked_sub_days(Days::new(6))
        .ok_or(SchedulerError::Schedule)?;
    let from = schedule::kickoff(monday).ok_or(SchedulerError::Schedule)?;
    let to = schedule::kickoff(sunday).ok_or(SchedulerError::Schedule)?;
    let away: BTreeMap<Uuid, i64> = seasons::away_matches(connection, season_id, from, to)
        .await?
        .into_iter()
        .collect();
    clubs
        .iter()
        .map(|club| {
            let matches = away.get(&club.club_id).copied().unwrap_or_default();
            let matches = u32::try_from(matches).map_err(|_| SchedulerError::Schedule)?;
            Ok(NewEntry {
                club_id: club.club_id,
                kind: EXPENSES,
                amount: -economy::weekly_expenses(matches).reais(),
                match_id: None,
                lot_id: None,
                offer_id: None,
            })
        })
        .collect()
}

async fn close_season(
    connection: &mut PgConnection,
    league_id: Uuid,
    season_id: Uuid,
    clubs: &[SeasonClubRow],
    cup: Option<&Cup<Uuid>>,
) -> Result<(), SchedulerError> {
    let last_round = i16::try_from(LEAGUE_ROUNDS).map_err(|_| SchedulerError::Schedule)?;
    let results = seasons::league_results(&mut *connection, season_id, last_round).await?;
    let champion = cup.and_then(Cup::champion);
    let runner_up = cup.and_then(Cup::runner_up);
    let mut standings = Vec::with_capacity(clubs.len());
    let mut won = Vec::with_capacity(DIVISIONS.len() + 1);
    for division in DIVISIONS {
        let ranked = rank(clubs, &results, division)?;
        let count = ranked.len();
        if let Some(first) = ranked.first() {
            won.push(NewTitle {
                competition: LEAGUE,
                division,
                club_id: first.club_id,
            });
        }
        for (position, row) in ranked.iter().enumerate() {
            let cup_prize = if Some(row.club_id) == champion {
                CUP_CHAMPION_PRIZE
            } else if Some(row.club_id) == runner_up {
                CUP_RUNNER_UP_PRIZE
            } else {
                Money::ZERO
            };
            standings.push(FinalStanding {
                club_id: row.club_id,
                position: i16::try_from(position + 1).map_err(|_| SchedulerError::Schedule)?,
                league_prize: economy::league_prize(position + 1, count).reais(),
                cup_prize: cup_prize.reais(),
            });
        }
    }
    if let Some(club_id) = champion {
        won.push(NewTitle {
            competition: CUP,
            division: FIRST_DIVISION,
            club_id,
        });
    }
    seasons::record_final(&mut *connection, season_id, &standings).await?;
    titles::record(connection, league_id, season_id, &won).await?;
    tracing::info!(%season_id, "season closed");
    Ok(())
}

fn played_lineup(
    match_id: Uuid,
    side: &'static str,
    club_id: Uuid,
    sheet: &TeamSheet,
    by_coach: bool,
) -> PlayedLineup {
    PlayedLineup {
        match_id,
        side,
        club_id,
        formation: sheet.formation().code(),
        tactic: sheet.tactic().code(),
        starters: sheet
            .starters()
            .iter()
            .map(|player| player.id.as_uuid())
            .collect(),
        bench: sheet
            .bench()
            .iter()
            .map(|player| player.id.as_uuid())
            .collect(),
        picked_by: if by_coach { COACH } else { AI },
    }
}

fn result(id: Uuid, report: &MatchReport) -> MatchResult {
    MatchResult {
        id,
        home_goals: i16::from(report.home.goals),
        away_goals: i16::from(report.away.goals),
        home_penalties: report
            .shootout
            .as_ref()
            .map(|shootout| i16::from(shootout.home)),
        away_penalties: report
            .shootout
            .as_ref()
            .map(|shootout| i16::from(shootout.away)),
        home_chances: i16::from(report.home.chances),
        away_chances: i16::from(report.away.chances),
        home_shots_on_target: i16::from(report.home.shots_on_target),
        away_shots_on_target: i16::from(report.away.shots_on_target),
        home_possession: i16::from(report.home.possession_percent),
    }
}

fn report_events(match_id: Uuid, report: &MatchReport) -> Vec<NewEvent> {
    report
        .events
        .iter()
        .zip(1_i16..)
        .map(|(event, seq)| {
            let blank = |minute: u8, side: Side, kind: &'static str| NewEvent {
                match_id,
                seq,
                minute: i16::from(minute),
                side: side_code(side),
                kind,
                player_id: None,
                other_player_id: None,
                reason: None,
                tactic: None,
                matches_out: None,
            };
            match event {
                MatchEvent::Goal {
                    minute,
                    side,
                    scorer,
                    assist,
                } => NewEvent {
                    player_id: Some(scorer.as_uuid()),
                    other_player_id: assist.map(PlayerId::as_uuid),
                    ..blank(*minute, *side, GOAL)
                },
                MatchEvent::Injury {
                    minute,
                    side,
                    player,
                    matches_out,
                } => NewEvent {
                    player_id: Some(player.as_uuid()),
                    matches_out: Some(i16::from(*matches_out)),
                    ..blank(*minute, *side, INJURY)
                },
                MatchEvent::Substitution {
                    minute,
                    side,
                    off,
                    on,
                    reason,
                } => NewEvent {
                    player_id: Some(off.as_uuid()),
                    other_player_id: Some(on.as_uuid()),
                    reason: Some(match reason {
                        SubstitutionReason::Injury => BY_INJURY,
                        SubstitutionReason::Order => BY_ORDER,
                        SubstitutionReason::Fatigue => BY_FATIGUE,
                    }),
                    ..blank(*minute, *side, SUBSTITUTION)
                },
                MatchEvent::TacticChange {
                    minute,
                    side,
                    tactic,
                } => NewEvent {
                    tactic: Some(tactic.code()),
                    ..blank(*minute, *side, TACTIC)
                },
            }
        })
        .collect()
}

const fn side_code(side: Side) -> &'static str {
    match side {
        Side::Home => HOME,
        Side::Away => AWAY,
    }
}

async fn refresh_cup(
    connection: &mut PgConnection,
    season_id: Uuid,
    clubs: &[SeasonClubRow],
) -> Result<Option<Cup<Uuid>>, SchedulerError> {
    let cup_matches = seasons::cup_matches(connection, season_id).await?;
    if cup_matches.is_empty() {
        return Ok(None);
    }
    let mut seeds: Vec<(i16, Uuid)> = clubs
        .iter()
        .filter_map(|club| club.cup_seed.map(|seed| (seed, club.club_id)))
        .collect();
    seeds.sort_unstable();
    if seeds.is_empty() {
        let first_half = LEAGUE_ROUNDS / 2;
        let last_round = i16::try_from(first_half).map_err(|_| SchedulerError::Schedule)?;
        let results = seasons::league_results(&mut *connection, season_id, last_round).await?;
        let members = clubs
            .iter()
            .filter(|club| club.division == FIRST_DIVISION)
            .count();
        let played = results
            .iter()
            .filter(|result| result.division == FIRST_DIVISION)
            .count();
        if played < members / 2 * first_half {
            return Ok(None);
        }
        seeds = rank(clubs, &results, FIRST_DIVISION)?
            .into_iter()
            .take(CUP_CLUBS)
            .zip(1..)
            .map(|(row, seed)| (seed, row.club_id))
            .collect();
        let stored: Vec<(Uuid, i16)> = seeds.iter().map(|(seed, club)| (*club, *seed)).collect();
        seasons::set_cup_seeds(connection, season_id, &stored).await?;
    }

    let qualified: [Uuid; CUP_CLUBS] = seeds
        .iter()
        .map(|(_, club)| *club)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| SchedulerError::Schedule)?;
    let mut cup = Cup::new(qualified);
    for stage in 1..=CUP_STAGES {
        let round = i16::try_from(stage).map_err(|_| SchedulerError::Schedule)?;
        let games: Vec<&CupMatch> = cup_matches
            .iter()
            .filter(|game| game.round == round)
            .collect();
        if games.iter().all(|game| game.home_club_id.is_none()) {
            let ties: Vec<(Uuid, Uuid, Uuid)> = games
                .iter()
                .zip(cup.ties())
                .map(|(game, tie)| (game.id, tie.home, tie.away))
                .collect();
            seasons::fill_cup_ties(connection, &ties).await?;
            return Ok(Some(cup));
        }
        let Some(winners) = games
            .iter()
            .map(|game| winner(game))
            .collect::<Option<Vec<Side>>>()
        else {
            return Ok(Some(cup));
        };
        cup.advance(&winners)?;
    }
    Ok(Some(cup))
}

fn winner(game: &CupMatch) -> Option<Side> {
    let side = |home: i16, away: i16| match home.cmp(&away) {
        Ordering::Greater => Some(Side::Home),
        Ordering::Less => Some(Side::Away),
        Ordering::Equal => None,
    };
    side(game.home_goals?, game.away_goals?)
        .or_else(|| side(game.home_penalties?, game.away_penalties?))
}
