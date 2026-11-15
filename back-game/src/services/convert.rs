use uuid::Uuid;

use crate::{
    domain::{
        attributes::Attributes,
        card::{Card, DETAILED, Foot, GOALKEEPING},
        condition::Condition,
        matchday::{self, LineupPlan, PlanError},
        player::{Player, PlayerError, PlayerId, Positions},
        position::Position,
        progression::Progress,
        rating::Rating,
        roster::RosterPlayer,
        team::SquadPlayer,
    },
    repositories::{
        Ratings,
        cards::StoredCard,
        lineups::{LineupRow, OrderRow},
        world::{PlayerRow, PlayerUpdate},
    },
};

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("stored value {0} does not fit the field")]
    OutOfRange(i64),
    #[error("unknown stored position {0:?}")]
    UnknownPosition(String),
    #[error("unknown stored competition {0:?}")]
    UnknownCompetition(String),
    #[error("unknown stored ledger entry {0:?}")]
    UnknownEntryKind(String),
    #[error("club {0} has no final standing")]
    MissingStanding(Uuid),
    #[error("unknown stored match event value {0:?}")]
    UnknownEvent(String),
    #[error(transparent)]
    Player(#[from] PlayerError),
    #[error(transparent)]
    Plan(#[from] PlanError),
}

pub fn player(
    name: &str,
    age: i16,
    primary: &str,
    alternatives: &[String],
    ratings: Ratings,
) -> Result<Player, DataError> {
    let primary = position(primary)?;
    let alternatives = alternatives
        .iter()
        .map(|code| position(code))
        .collect::<Result<Vec<_>, _>>()?;
    let attributes = Attributes {
        velocidade: rating(ratings.velocidade)?,
        finalizacao: rating(ratings.finalizacao)?,
        passe: rating(ratings.passe)?,
        drible: rating(ratings.drible)?,
        defesa: rating(ratings.defesa)?,
        fisico: rating(ratings.fisico)?,
        goleiro: rating(ratings.goleiro)?,
    };
    let age = u8::try_from(age).map_err(|_| DataError::OutOfRange(i64::from(age)))?;
    Ok(Player::new(
        name,
        Positions::new(primary, alternatives),
        attributes,
        age,
    )?)
}

pub fn roster_player(row: &PlayerRow) -> Result<RosterPlayer, DataError> {
    let player = player(
        &row.name,
        row.age,
        &row.primary_position,
        &row.alternative_positions,
        row.ratings,
    )?;
    let condition = Condition::new(small(row.condition)?)
        .map_err(|_| DataError::OutOfRange(i64::from(row.condition)))?;
    let progress = Progress::restore(
        rating(row.ceiling)?,
        small(row.xp)?,
        small(row.idle_matches)?,
        small(row.academy_seasons)?,
    );
    Ok(RosterPlayer {
        squad: SquadPlayer {
            id: PlayerId::new(row.id),
            player,
            condition,
        },
        progress,
        injured_for: small(row.injured_for)?,
    })
}

pub fn lineup_plan(row: &LineupRow, orders: &[OrderRow]) -> Result<LineupPlan, DataError> {
    let ids = |players: &[Uuid]| players.iter().copied().map(PlayerId::new).collect();
    let orders = orders
        .iter()
        .filter(|order| order.club_id == row.club_id)
        .map(|order| {
            Ok(matchday::parse_order(
                small(order.minute)?,
                &order.score,
                order.off_id.map(PlayerId::new),
                order.on_id.map(PlayerId::new),
                order.tactic.as_deref(),
            )?)
        })
        .collect::<Result<Vec<_>, DataError>>()?;
    Ok(LineupPlan::parse(
        &row.formation,
        &row.tactic,
        ids(&row.starters),
        ids(&row.bench),
        Some(small(row.fatigue_threshold)?),
    )?
    .with_orders(orders)?)
}

#[must_use]
pub fn player_update(player: &RosterPlayer) -> PlayerUpdate {
    PlayerUpdate {
        id: player.squad.id.as_uuid(),
        age: i16::from(player.squad.player.age()),
        ratings: ratings(player.squad.player.attributes()),
        condition: i16::from(player.squad.condition.value()),
        injured_for: i16::from(player.injured_for),
        xp: i32::from(player.progress.xp()),
        idle_matches: i16::from(player.progress.idle_matches()),
        academy_seasons: i16::from(player.progress.academy_seasons()),
    }
}

#[must_use]
pub fn ratings(attributes: &Attributes) -> Ratings {
    Ratings {
        velocidade: i16::from(attributes.velocidade.value()),
        finalizacao: i16::from(attributes.finalizacao.value()),
        passe: i16::from(attributes.passe.value()),
        drible: i16::from(attributes.drible.value()),
        defesa: i16::from(attributes.defesa.value()),
        fisico: i16::from(attributes.fisico.value()),
        goleiro: i16::from(attributes.goleiro.value()),
    }
}

#[must_use]
pub fn position_codes(player: &Player) -> (String, Vec<String>) {
    let positions = player.positions();
    (
        positions.primary().code().to_owned(),
        positions
            .alternatives()
            .iter()
            .map(|position| position.code().to_owned())
            .collect(),
    )
}

pub fn card(stored: StoredCard) -> Result<Option<Card>, DataError> {
    let values = |values: &[i16]| {
        values
            .iter()
            .map(|value| small::<u8>(*value))
            .collect::<Result<Vec<_>, _>>()
    };
    let (
        Some(weak_foot),
        Some(skill_moves),
        Some(preferred_foot),
        Some(height_cm),
        Some(weight_kg),
    ) = (
        stored.weak_foot,
        stored.skill_moves,
        stored.preferred_foot.as_deref().and_then(Foot::from_code),
        stored.height_cm,
        stored.weight_kg,
    )
    else {
        return Ok(None);
    };
    if stored.detailed.len() != DETAILED.len() {
        return Ok(None);
    }
    Ok(Some(Card {
        detailed: values(&stored.detailed)?,
        goalkeeping: (stored.goalkeeping.len() == GOALKEEPING.len())
            .then(|| values(&stored.goalkeeping))
            .transpose()?,
        weak_foot: small(weak_foot)?,
        skill_moves: small(skill_moves)?,
        preferred_foot,
        height_cm: small(height_cm)?,
        weight_kg: small(weight_kg)?,
        play_styles: stored.play_styles,
    }))
}

#[must_use]
pub fn stored_card(card: Option<&Card>) -> StoredCard {
    let Some(card) = card else {
        return StoredCard::default();
    };
    let values = |values: &[u8]| values.iter().copied().map(i16::from).collect();
    StoredCard {
        detailed: values(&card.detailed),
        goalkeeping: card.goalkeeping.as_deref().map_or_else(Vec::new, values),
        weak_foot: Some(i16::from(card.weak_foot)),
        skill_moves: Some(i16::from(card.skill_moves)),
        preferred_foot: Some(card.preferred_foot.code().to_owned()),
        height_cm: i16::try_from(card.height_cm).ok(),
        weight_kg: i16::try_from(card.weight_kg).ok(),
        play_styles: card.play_styles.clone(),
    }
}

pub fn position(code: &str) -> Result<Position, DataError> {
    Position::from_code(code).ok_or_else(|| DataError::UnknownPosition(code.to_owned()))
}

fn small<T: TryFrom<i64>>(value: impl Into<i64>) -> Result<T, DataError> {
    let value = value.into();
    T::try_from(value).map_err(|_| DataError::OutOfRange(value))
}

fn rating(value: i16) -> Result<Rating, DataError> {
    u8::try_from(value)
        .ok()
        .and_then(|value| Rating::new(value).ok())
        .ok_or(DataError::OutOfRange(i64::from(value)))
}

#[cfg(test)]
mod tests {
    use super::{DataError, player, position_codes, ratings};
    use crate::repositories::Ratings;

    const RATINGS: Ratings = Ratings {
        velocidade: 80,
        finalizacao: 85,
        passe: 70,
        drible: 82,
        defesa: 30,
        fisico: 75,
        goleiro: 10,
    };

    #[test]
    fn stored_rows_round_trip_through_the_domain() {
        let stored = player("Atacante", 24, "ATA", &["PE".to_owned()], RATINGS).expect("valid row");
        assert_eq!(ratings(stored.attributes()), RATINGS);
        assert_eq!(
            position_codes(&stored),
            ("ATA".to_owned(), vec!["PE".to_owned()])
        );
    }

    #[test]
    fn broken_rows_are_reported() {
        assert!(matches!(
            player("X", 24, "XYZ", &[], RATINGS),
            Err(DataError::UnknownPosition(_))
        ));
        let broken = Ratings {
            passe: 120,
            ..RATINGS
        };
        assert!(matches!(
            player("X", 24, "ATA", &[], broken),
            Err(DataError::OutOfRange(120))
        ));
    }
}
