use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    clubs::Division,
    convert::DataError,
    leagues::{self, LeaguesError},
};
use crate::{
    domain::{
        economy::Competition,
        setup::LEAGUE_ROUNDS,
        standings::{Standing, Table},
    },
    repositories::seasons::{self, CUP, LEAGUE, LeagueResult, MatchRow, SeasonClubRow, SeasonRow},
};

const DIVISIONS: [i16; 2] = [1, 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Season {
    pub number: i16,
    pub starts_on: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchClub {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    pub home_goals: i16,
    pub away_goals: i16,
    pub home_penalties: Option<i16>,
    pub away_penalties: Option<i16>,
    pub played_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub id: Uuid,
    pub competition: Competition,
    pub division: i16,
    pub round: i16,
    pub slot: i16,
    pub kickoff_at: DateTime<Utc>,
    pub home: Option<MatchClub>,
    pub away: Option<MatchClub>,
    pub score: Option<Score>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Schedule {
    pub season: Option<Season>,
    pub matches: Vec<Match>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandingRow {
    pub club_id: Uuid,
    pub name: String,
    pub standing: Standing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DivisionStandings {
    pub division: i16,
    pub rows: Vec<StandingRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Standings {
    pub season: Option<Season>,
    pub divisions: Vec<DivisionStandings>,
}

pub async fn schedule(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    season: Option<i16>,
    division: Option<Division>,
    club_id: Option<Uuid>,
) -> Result<Schedule, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let Some(season) = pick(pool, league_id, season).await? else {
        return Ok(Schedule::default());
    };
    let matches = seasons::matches(
        pool,
        league_id,
        season.id,
        division.map(Division::number),
        club_id,
    )
    .await?
    .into_iter()
    .map(Match::try_from)
    .collect::<Result<Vec<_>, _>>()?;
    Ok(Schedule {
        season: Some(Season {
            number: season.number,
            starts_on: season.starts_on,
        }),
        matches,
    })
}

pub async fn standings(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    season: Option<i16>,
) -> Result<Standings, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let Some(season) = pick(pool, league_id, season).await? else {
        return Ok(Standings::default());
    };
    let clubs = seasons::season_clubs(pool, season.id).await?;
    let last_round = i16::try_from(LEAGUE_ROUNDS).map_err(|_| LeaguesError::Schedule)?;
    let results = seasons::league_results(pool, season.id, last_round).await?;
    let divisions = DIVISIONS
        .into_iter()
        .map(|division| {
            Ok(DivisionStandings {
                division,
                rows: rank(&clubs, &results, division)?,
            })
        })
        .collect::<Result<Vec<_>, DataError>>()?;
    Ok(Standings {
        season: Some(Season {
            number: season.number,
            starts_on: season.starts_on,
        }),
        divisions,
    })
}

pub(super) async fn pick(
    pool: &PgPool,
    league_id: Uuid,
    number: Option<i16>,
) -> Result<Option<SeasonRow>, LeaguesError> {
    match number {
        Some(number) => seasons::by_number(pool, league_id, number)
            .await?
            .map(Some)
            .ok_or(LeaguesError::NotFound),
        None => Ok(seasons::current(pool, league_id).await?),
    }
}

pub fn rank(
    clubs: &[SeasonClubRow],
    results: &[LeagueResult],
    division: i16,
) -> Result<Vec<StandingRow>, DataError> {
    let members: Vec<&SeasonClubRow> = clubs
        .iter()
        .filter(|club| club.division == division)
        .collect();
    let index: BTreeMap<Uuid, usize> = members
        .iter()
        .enumerate()
        .map(|(position, club)| (club.club_id, position))
        .collect();
    let places = members
        .iter()
        .map(|club| {
            usize::try_from(club.draw_rank - 1)
                .map_err(|_| DataError::OutOfRange(i64::from(club.draw_rank)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut table = Table::new(places);
    for result in results.iter().filter(|result| result.division == division) {
        let (Some(&home), Some(&away)) = (
            index.get(&result.home_club_id),
            index.get(&result.away_club_id),
        ) else {
            continue;
        };
        table.record(
            home,
            away,
            goals(result.home_goals)?,
            goals(result.away_goals)?,
        );
    }
    Ok(table
        .ranking()
        .into_iter()
        .filter_map(|position| {
            let club = members.get(position)?;
            Some(StandingRow {
                club_id: club.club_id,
                name: club.name.clone(),
                standing: table.rows().get(position).copied().unwrap_or_default(),
            })
        })
        .collect())
}

fn goals(value: i16) -> Result<u8, DataError> {
    u8::try_from(value).map_err(|_| DataError::OutOfRange(i64::from(value)))
}

impl TryFrom<MatchRow> for Match {
    type Error = DataError;

    fn try_from(row: MatchRow) -> Result<Self, Self::Error> {
        let competition = match row.competition.as_str() {
            LEAGUE => Competition::League,
            CUP => Competition::Cup,
            _ => return Err(DataError::UnknownCompetition(row.competition)),
        };
        let side = |id: Option<Uuid>, name: Option<String>| {
            id.zip(name).map(|(id, name)| MatchClub { id, name })
        };
        let score = match (row.home_goals, row.away_goals, row.played_at) {
            (Some(home_goals), Some(away_goals), Some(played_at)) => Some(Score {
                home_goals,
                away_goals,
                home_penalties: row.home_penalties,
                away_penalties: row.away_penalties,
                played_at,
            }),
            _ => None,
        };
        Ok(Self {
            id: row.id,
            competition,
            division: row.division,
            round: row.round,
            slot: row.slot,
            kickoff_at: row.kickoff_at,
            home: side(row.home_club_id, row.home_name),
            away: side(row.away_club_id, row.away_name),
            score,
        })
    }
}
