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
    domain::economy::Competition,
    repositories::seasons::{self, CUP, LEAGUE, MatchRow},
};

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
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Schedule {
    pub season: Option<Season>,
    pub matches: Vec<Match>,
}

pub async fn schedule(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    division: Option<Division>,
    club_id: Option<Uuid>,
) -> Result<Schedule, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let Some(season) = seasons::current(pool, league_id).await? else {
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
        Ok(Self {
            id: row.id,
            competition,
            division: row.division,
            round: row.round,
            slot: row.slot,
            kickoff_at: row.kickoff_at,
            home: side(row.home_club_id, row.home_name),
            away: side(row.away_club_id, row.away_name),
        })
    }
}
