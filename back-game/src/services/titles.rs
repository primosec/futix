use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::DataError,
    leagues::{self, LeaguesError},
};
use crate::{
    domain::economy::Competition,
    repositories::{
        seasons::{CUP, LEAGUE},
        titles::{self, TitleRow, TrophyRow},
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coach {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    pub season: i16,
    pub competition: Competition,
    pub division: i16,
    pub club_id: Uuid,
    pub club_name: String,
    pub coach: Option<Coach>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trophy {
    pub league_id: Uuid,
    pub league_name: String,
    pub season: i16,
    pub competition: Competition,
    pub division: i16,
    pub club_name: String,
}

pub async fn of_league(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
) -> Result<Vec<Title>, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    Ok(titles::of_league(pool, league_id)
        .await?
        .into_iter()
        .map(Title::try_from)
        .collect::<Result<Vec<_>, _>>()?)
}

pub async fn of_coach(pool: &PgPool, user: &CurrentUser) -> Result<Vec<Trophy>, LeaguesError> {
    Ok(titles::of_coach(pool, user.id)
        .await?
        .into_iter()
        .map(Trophy::try_from)
        .collect::<Result<Vec<_>, _>>()?)
}

fn competition(raw: String) -> Result<Competition, DataError> {
    match raw.as_str() {
        LEAGUE => Ok(Competition::League),
        CUP => Ok(Competition::Cup),
        _ => Err(DataError::UnknownCompetition(raw)),
    }
}

impl TryFrom<TitleRow> for Title {
    type Error = DataError;

    fn try_from(row: TitleRow) -> Result<Self, Self::Error> {
        Ok(Self {
            season: row.season,
            competition: competition(row.competition)?,
            division: row.division,
            club_id: row.club_id,
            club_name: row.club_name,
            coach: row
                .coach_id
                .zip(row.coach_name)
                .map(|(id, name)| Coach { id, name }),
        })
    }
}

impl TryFrom<TrophyRow> for Trophy {
    type Error = DataError;

    fn try_from(row: TrophyRow) -> Result<Self, Self::Error> {
        Ok(Self {
            league_id: row.league_id,
            league_name: row.league_name,
            season: row.season,
            competition: competition(row.competition)?,
            division: row.division,
            club_name: row.club_name,
        })
    }
}
