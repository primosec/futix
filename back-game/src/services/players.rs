use sqlx::PgPool;
use uuid::Uuid;

use super::{
    accounts::CurrentUser,
    convert,
    leagues::{self, LeaguesError},
};
use crate::{
    domain::{
        league::LeagueStatus,
        player::PlayerId,
        roster::{Roster, RosterPlayer},
    },
    repositories::{auction, leagues as league_rows, world},
};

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
