use std::collections::BTreeMap;

use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::DataError,
    leagues::{self, LeaguesError},
    seasons::{self, Match, Score, Season},
};
use crate::{
    domain::{
        economy::Competition,
        engine::{Side, SubstitutionReason, TeamStats},
        formation::Formation,
        matchday::PlanError,
        tactic::Tactic,
    },
    repositories::{
        reports::{
            self, BY_FATIGUE, BY_INJURY, BY_ORDER, EventRow, GOAL, INJURY, PlayedLineupRow,
            SUBSTITUTION, StatsRow, TACTIC,
        },
        seasons::{CUP, LEAGUE},
        world,
    },
};

const SCORERS: i64 = 20;
const HOME: &str = "home";
const AWAY: &str = "away";
const COACH: &str = "coach";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Goal,
    Injury,
    Substitution,
    TacticChange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerRef {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchEventView {
    pub minute: i16,
    pub side: Side,
    pub kind: EventKind,
    pub player: Option<PlayerRef>,
    pub other: Option<PlayerRef>,
    pub reason: Option<SubstitutionReason>,
    pub tactic: Option<Tactic>,
    pub matches_out: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayedLineup {
    pub club_id: Uuid,
    pub formation: Formation,
    pub tactic: Tactic,
    pub starters: Vec<PlayerRef>,
    pub bench: Vec<PlayerRef>,
    pub by_coach: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scorer {
    pub player: PlayerRef,
    pub club: Option<PlayerRef>,
    pub goals: i64,
    pub assists: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scorers {
    pub season: Option<Season>,
    pub scorers: Vec<Scorer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchDetail {
    pub game: Match,
    pub stats: Option<(TeamStats, TeamStats)>,
    pub events: Vec<MatchEventView>,
    pub home_lineup: Option<PlayedLineup>,
    pub away_lineup: Option<PlayedLineup>,
}

pub async fn detail(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    match_id: Uuid,
) -> Result<MatchDetail, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    load(pool, user, league_id, match_id)
        .await?
        .ok_or(LeaguesError::NotFound)
}

pub async fn last_match(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Option<MatchDetail>, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    world::find_club(pool, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let Some(match_id) = reports::last_played(pool, league_id, club_id).await? else {
        return Ok(None);
    };
    load(pool, user, league_id, match_id).await
}

pub async fn scorers(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    season: Option<i16>,
    competition: Competition,
    division: i16,
) -> Result<Scorers, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let Some(season) = seasons::pick(pool, league_id, season).await? else {
        return Ok(Scorers::default());
    };
    let code = match competition {
        Competition::League => LEAGUE,
        Competition::Cup => CUP,
    };
    let scorers = reports::scorers(pool, league_id, season.id, code, division, SCORERS)
        .await?
        .into_iter()
        .map(|row| Scorer {
            player: PlayerRef {
                id: row.player_id,
                name: row.name,
            },
            club: row
                .club_id
                .zip(row.club_name)
                .map(|(id, name)| PlayerRef { id, name }),
            goals: row.goals,
            assists: row.assists,
        })
        .collect();
    Ok(Scorers {
        season: Some(Season {
            number: season.number,
            starts_on: season.starts_on,
        }),
        scorers,
    })
}

async fn load(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    match_id: Uuid,
) -> Result<Option<MatchDetail>, LeaguesError> {
    let Some(row) = reports::find_match(pool, league_id, match_id).await? else {
        return Ok(None);
    };
    let game = Match::try_from(row)?;
    let Some(score) = game.score else {
        return Ok(Some(MatchDetail {
            game,
            stats: None,
            events: Vec::new(),
            home_lineup: None,
            away_lineup: None,
        }));
    };

    let coached = world::coached_club(pool, league_id, user.id).await?;
    let mut open = BTreeMap::new();
    for club in [&game.home, &game.away].into_iter().flatten() {
        let visible = coached == Some(club.id)
            || reports::last_played(pool, league_id, club.id).await? == Some(match_id);
        open.insert(club.id, visible);
    }
    let side_club = |side: Side| match side {
        Side::Home => game.home.as_ref().map(|club| club.id),
        Side::Away => game.away.as_ref().map(|club| club.id),
    };
    let is_open = |side: Side| {
        side_club(side)
            .and_then(|club| open.get(&club).copied())
            .unwrap_or(false)
    };

    let stats = reports::stats(pool, match_id)
        .await?
        .map(|row| team_stats(&row, &score))
        .transpose()?;
    let events = reports::events(pool, match_id)
        .await?
        .into_iter()
        .map(MatchEventView::try_from)
        .filter(|event| {
            event.as_ref().map_or(true, |event| {
                event.kind != EventKind::TacticChange || is_open(event.side)
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let lineups = reports::played_lineups(pool, match_id).await?;
    let ids: Vec<Uuid> = lineups
        .iter()
        .flat_map(|lineup| lineup.starters.iter().chain(&lineup.bench).copied())
        .collect();
    let names: BTreeMap<Uuid, String> = reports::player_names(pool, league_id, &ids)
        .await?
        .into_iter()
        .collect();
    let lineup_of = |side: Side, code: &str| -> Result<Option<PlayedLineup>, DataError> {
        if !is_open(side) {
            return Ok(None);
        }
        lineups
            .iter()
            .find(|lineup| lineup.side == code)
            .map(|lineup| played_lineup(lineup, &names))
            .transpose()
    };
    let home_lineup = lineup_of(Side::Home, HOME)?;
    let away_lineup = lineup_of(Side::Away, AWAY)?;
    Ok(Some(MatchDetail {
        game,
        stats,
        events,
        home_lineup,
        away_lineup,
    }))
}

fn team_stats(row: &StatsRow, score: &Score) -> Result<(TeamStats, TeamStats), DataError> {
    let small =
        |value: i16| u8::try_from(value).map_err(|_| DataError::OutOfRange(i64::from(value)));
    let home_possession = small(row.home_possession)?;
    Ok((
        TeamStats {
            goals: small(score.home_goals)?,
            chances: small(row.home_chances)?,
            shots_on_target: small(row.home_shots_on_target)?,
            possession_percent: home_possession,
        },
        TeamStats {
            goals: small(score.away_goals)?,
            chances: small(row.away_chances)?,
            shots_on_target: small(row.away_shots_on_target)?,
            possession_percent: 100_u8.saturating_sub(home_possession),
        },
    ))
}

fn played_lineup(
    row: &PlayedLineupRow,
    names: &BTreeMap<Uuid, String>,
) -> Result<PlayedLineup, DataError> {
    let people = |ids: &[Uuid]| {
        ids.iter()
            .map(|id| PlayerRef {
                id: *id,
                name: names.get(id).cloned().unwrap_or_default(),
            })
            .collect()
    };
    Ok(PlayedLineup {
        club_id: row.club_id,
        formation: Formation::from_code(&row.formation)
            .ok_or(DataError::Plan(PlanError::UnknownFormation))?,
        tactic: Tactic::from_code(&row.tactic).ok_or(DataError::Plan(PlanError::UnknownTactic))?,
        starters: people(&row.starters),
        bench: people(&row.bench),
        by_coach: row.picked_by == COACH,
    })
}

impl TryFrom<EventRow> for MatchEventView {
    type Error = DataError;

    fn try_from(row: EventRow) -> Result<Self, Self::Error> {
        let side = match row.side.as_str() {
            HOME => Side::Home,
            AWAY => Side::Away,
            _ => return Err(DataError::UnknownEvent(row.side)),
        };
        let kind = match row.kind.as_str() {
            GOAL => EventKind::Goal,
            INJURY => EventKind::Injury,
            SUBSTITUTION => EventKind::Substitution,
            TACTIC => EventKind::TacticChange,
            _ => return Err(DataError::UnknownEvent(row.kind)),
        };
        let reason = row
            .reason
            .map(|reason| match reason.as_str() {
                BY_INJURY => Ok(SubstitutionReason::Injury),
                BY_ORDER => Ok(SubstitutionReason::Order),
                BY_FATIGUE => Ok(SubstitutionReason::Fatigue),
                _ => Err(DataError::UnknownEvent(reason)),
            })
            .transpose()?;
        let tactic = row
            .tactic
            .map(|code| Tactic::from_code(&code).ok_or(DataError::Plan(PlanError::UnknownTactic)))
            .transpose()?;
        let person = |id: Option<Uuid>, name: Option<String>| {
            id.map(|id| PlayerRef {
                id,
                name: name.unwrap_or_default(),
            })
        };
        Ok(Self {
            minute: row.minute,
            side,
            kind,
            player: person(row.player_id, row.player_name),
            other: person(row.other_player_id, row.other_name),
            reason,
            tactic,
            matches_out: row.matches_out,
        })
    }
}
