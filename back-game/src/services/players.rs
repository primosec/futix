use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert::{self, DataError},
    leagues::{self, LeaguesError},
};
use crate::{
    domain::{
        card::{Card, DETAILED, Foot, GOALKEEPING},
        league::LeagueStatus,
        player::{Player, PlayerId},
        roster::{Roster, RosterPlayer},
    },
    repositories::{
        auction,
        cards::{self, BaseCard},
        leagues as league_rows, reports, seasons, world,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardClub {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseOrigin {
    pub ea_overall: i16,
    pub nation: String,
    pub league: String,
    pub team: String,
    pub card: Option<Card>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeasonStats {
    pub number: i16,
    pub appearances: i64,
    pub starts: i64,
    pub goals: i64,
    pub assists: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerCard {
    pub id: Uuid,
    pub player: Player,
    pub condition: u8,
    pub injured_for: u8,
    pub academy: bool,
    pub retired: bool,
    pub club: Option<CardClub>,
    pub base: Option<BaseOrigin>,
    pub season: Option<SeasonStats>,
}

pub async fn card(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    player_id: Uuid,
) -> Result<PlayerCard, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    let row = cards::find(pool, league_id, player_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let player = convert::player(
        &row.name,
        row.age,
        &row.primary_position,
        &row.alternative_positions,
        row.ratings,
    )?;
    let season = match seasons::current(pool, league_id).await? {
        Some(season) => {
            let line = reports::season_line(pool, league_id, season.id, player_id).await?;
            Some(SeasonStats {
                number: season.number,
                appearances: line.starts + line.substitute,
                starts: line.starts,
                goals: line.goals,
                assists: line.assists,
            })
        }
        None => None,
    };
    Ok(PlayerCard {
        id: row.id,
        player,
        condition: u8::try_from(row.condition)
            .map_err(|_| DataError::OutOfRange(i64::from(row.condition)))?,
        injured_for: u8::try_from(row.injured_for)
            .map_err(|_| DataError::OutOfRange(i64::from(row.injured_for)))?,
        academy: row.academy_seasons > 0,
        retired: row.retired,
        club: row
            .club_id
            .zip(row.club_name)
            .map(|(id, name)| CardClub { id, name }),
        base: row.base.map(base_origin).transpose()?,
        season,
    })
}

fn base_origin(base: BaseCard) -> Result<BaseOrigin, DataError> {
    let ratings = |values: &[i16]| {
        values
            .iter()
            .map(|value| u8::try_from(*value).map_err(|_| DataError::OutOfRange(i64::from(*value))))
            .collect::<Result<Vec<_>, _>>()
    };
    let small =
        |value: i16| u8::try_from(value).map_err(|_| DataError::OutOfRange(i64::from(value)));
    let large =
        |value: i16| u16::try_from(value).map_err(|_| DataError::OutOfRange(i64::from(value)));
    let card = match (
        base.weak_foot,
        base.skill_moves,
        base.preferred_foot.as_deref().and_then(Foot::from_code),
        base.height_cm,
        base.weight_kg,
    ) {
        (Some(weak_foot), Some(skill_moves), Some(preferred_foot), Some(height), Some(weight))
            if base.detailed.len() == DETAILED.len() =>
        {
            Some(Card {
                detailed: ratings(&base.detailed)?,
                goalkeeping: (base.goalkeeping.len() == GOALKEEPING.len())
                    .then(|| ratings(&base.goalkeeping))
                    .transpose()?,
                weak_foot: small(weak_foot)?,
                skill_moves: small(skill_moves)?,
                preferred_foot,
                height_cm: large(height)?,
                weight_kg: large(weight)?,
                play_styles: base.play_styles,
            })
        }
        _ => None,
    };
    Ok(BaseOrigin {
        ea_overall: base.ea_overall,
        nation: base.nation,
        league: base.league,
        team: base.team,
        card,
    })
}

pub async fn squad(
    pool: &PgPool,
    user: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
) -> Result<Vec<RosterPlayer>, LeaguesError> {
    leagues::find(pool, user, league_id).await?;
    world::find_club(pool, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let players = world::club_players(pool, league_id, &[club_id])
        .await?
        .iter()
        .map(convert::roster_player)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(by_position(players))
}

#[tracing::instrument(skip(pool, coach, players), fields(coach_id = %coach.id, players = players.len()))]
pub async fn release(
    pool: &PgPool,
    coach: &CurrentUser,
    league_id: Uuid,
    club_id: Uuid,
    players: &[Uuid],
) -> Result<Vec<RosterPlayer>, LeaguesError> {
    leagues::find(pool, coach, league_id).await?;
    let mut transaction = pool.begin().await?;
    auction::lock_league(&mut transaction, league_id).await?;
    let league = league_rows::lock_shared(&mut transaction, league_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    let club = world::lock_club(&mut transaction, league_id, club_id)
        .await?
        .ok_or(LeaguesError::NotFound)?;
    if club.coach_id != Some(coach.id) {
        return Err(LeaguesError::NotCoach);
    }
    if LeagueStatus::parse(&league.status)? == LeagueStatus::Setup {
        return Err(LeaguesError::StillInSetup);
    }
    let on_sale = auction::on_sale(&mut transaction, league_id, club_id).await?;
    if players.iter().any(|player| on_sale.contains(player)) {
        return Err(LeaguesError::PlayerOnSale);
    }

    let squad = world::club_players(&mut *transaction, league_id, &[club_id])
        .await?
        .iter()
        .map(convert::roster_player)
        .collect::<Result<Vec<_>, _>>()?;
    let mut roster = Roster::new(squad);
    let ids: Vec<PlayerId> = players.iter().copied().map(PlayerId::new).collect();
    let leaving: Vec<Uuid> = roster
        .release(&ids)?
        .iter()
        .map(|player| player.squad.id.as_uuid())
        .collect();
    world::release_players(&mut transaction, league_id, &leaving).await?;
    transaction.commit().await?;
    tracing::info!(%league_id, %club_id, released = leaving.len(), "players released");
    Ok(by_position(roster.players().to_vec()))
}

fn by_position(mut players: Vec<RosterPlayer>) -> Vec<RosterPlayer> {
    players.sort_by(|a, b| {
        let (a, b) = (&a.squad.player, &b.squad.player);
        a.positions()
            .primary()
            .cmp(&b.positions().primary())
            .then_with(|| b.overall().cmp(&a.overall()))
            .then_with(|| a.name().cmp(b.name()))
    });
    players
}
