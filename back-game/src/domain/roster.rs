use std::cmp::Reverse;

use super::{
    condition::Condition,
    engine::{MatchEvent, MatchReport, Side},
    formation::Formation,
    player::PlayerId,
    position::Position,
    progression::{CONTRIBUTION_XP, Progress, STARTER_XP, SUBSTITUTE_XP},
    tactic::Tactic,
    team::{MAX_BENCH, SquadPlayer, TeamSheet, TeamSheetError},
};

const STARTERS: usize = 11;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterPlayer {
    pub squad: SquadPlayer,
    pub progress: Progress,
    pub injured_for: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LineupError {
    #[error("only {0} players are available and eleven are needed")]
    NotEnoughPlayers(usize),
    #[error(transparent)]
    Sheet(#[from] TeamSheetError),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roster {
    players: Vec<RosterPlayer>,
}

impl Roster {
    #[must_use]
    pub const fn new(players: Vec<RosterPlayer>) -> Self {
        Self { players }
    }

    #[must_use]
    pub fn players(&self) -> &[RosterPlayer] {
        &self.players
    }

    pub fn pick_lineup(
        &self,
        formation: Formation,
        tactic: Tactic,
    ) -> Result<TeamSheet, LineupError> {
        let mut available: Vec<&SquadPlayer> = self
            .players
            .iter()
            .filter(|player| player.injured_for == 0)
            .map(|player| &player.squad)
            .collect();
        if available.len() < STARTERS {
            return Err(LineupError::NotEnoughPlayers(available.len()));
        }

        let mut starters = Vec::with_capacity(STARTERS);
        for slot in formation.slots() {
            let index = available
                .iter()
                .enumerate()
                .max_by_key(|(_, candidate)| (readiness(candidate, slot), candidate.condition))
                .map(|(index, _)| index)
                .ok_or(LineupError::NotEnoughPlayers(starters.len()))?;
            starters.push(available.swap_remove(index).clone());
        }

        available.sort_by_key(|candidate| {
            Reverse(readiness(candidate, candidate.player.positions().primary()))
        });
        let mut bench = Vec::with_capacity(MAX_BENCH);
        if let Some(index) = available
            .iter()
            .position(|candidate| candidate.player.positions().primary() == Position::Gol)
        {
            bench.push(available.remove(index).clone());
        }
        let remaining = MAX_BENCH.saturating_sub(bench.len());
        bench.extend(available.into_iter().take(remaining).cloned());

        let starters: [SquadPlayer; STARTERS] = starters
            .try_into()
            .map_err(|picked: Vec<SquadPlayer>| LineupError::NotEnoughPlayers(picked.len()))?;
        Ok(TeamSheet::new(formation, tactic, starters, bench)?)
    }

    pub fn settle(&mut self, sheet: &TeamSheet, report: &MatchReport, side: Side) {
        for player in &mut self.players {
            player.injured_for = player.injured_for.saturating_sub(1);
        }

        for player in &mut self.players {
            let id = player.squad.id;
            let appearance = report
                .appearances
                .iter()
                .find(|appearance| appearance.side == side && appearance.player == id);

            player.squad.condition = match appearance {
                Some(appearance) => player.squad.condition.after_match(
                    appearance.position,
                    appearance.minutes,
                    sheet.tactic(),
                ),
                None => player.squad.condition.after_rest(),
            };

            let xp = match appearance {
                Some(_) if sheet.starters().iter().any(|starter| starter.id == id) => STARTER_XP,
                Some(_) => SUBSTITUTE_XP,
                None => 0,
            } + CONTRIBUTION_XP * contributions(report, side, id);
            if xp > 0 {
                player.progress.gain(&mut player.squad.player, xp);
            }

            if let Some(matches_out) = injury(report, side, id) {
                player.injured_for = matches_out;
            }
        }
    }

    pub fn rest_day(&mut self) {
        for player in &mut self.players {
            player.squad.condition = player.squad.condition.after_rest();
        }
    }

    pub fn start_season(&mut self) {
        for player in &mut self.players {
            player.squad.condition = Condition::FULL;
            player.injured_for = 0;
        }
    }
}

fn readiness(player: &SquadPlayer, slot: Position) -> u8 {
    player
        .player
        .overall_at(slot)
        .value()
        .saturating_sub(player.condition.overall_penalty())
}

fn contributions(report: &MatchReport, side: Side, id: PlayerId) -> u16 {
    let count = report
        .events
        .iter()
        .filter(|event| {
            matches!(
                event,
                MatchEvent::Goal { side: scored, scorer, assist, .. }
                    if *scored == side && (*scorer == id || *assist == Some(id))
            )
        })
        .count();
    u16::try_from(count).unwrap_or(u16::MAX)
}

fn injury(report: &MatchReport, side: Side, id: PlayerId) -> Option<u8> {
    report.events.iter().find_map(|event| match event {
        MatchEvent::Injury {
            side: injured_side,
            player,
            matches_out,
            ..
        } if *injured_side == side && *player == id => Some(*matches_out),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{LineupError, Roster, RosterPlayer};
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        engine::{Appearance, MatchEvent, MatchReport, Side, TeamStats},
        formation::Formation,
        player::{Player, PlayerId, Positions},
        position::Position,
        progression::Progress,
        rating::Rating,
        tactic::Tactic,
        team::SquadPlayer,
    };

    fn id(value: u128) -> PlayerId {
        PlayerId::new(Uuid::from_u128(value))
    }

    fn roster_player(value_id: u128, position: Position, value: u8) -> RosterPlayer {
        let rating = Rating::new(value).expect("valid rating");
        let attributes = Attributes {
            velocidade: rating,
            finalizacao: rating,
            passe: rating,
            drible: rating,
            defesa: rating,
            fisico: rating,
            goleiro: rating,
        };
        RosterPlayer {
            squad: SquadPlayer {
                id: id(value_id),
                player: Player::new("Jogador", Positions::new(position, []), attributes, 25)
                    .expect("valid player"),
                condition: Condition::FULL,
            },
            progress: Progress::new(Rating::new(90).expect("valid rating")),
            injured_for: 0,
        }
    }

    fn roster() -> Roster {
        let mut players: Vec<RosterPlayer> = Formation::F442
            .slots()
            .into_iter()
            .enumerate()
            .map(|(index, slot)| {
                roster_player(u128::try_from(index).expect("small index"), slot, 80)
            })
            .collect();
        players.extend([
            roster_player(100, Position::Gol, 70),
            roster_player(101, Position::Ata, 77),
            roster_player(102, Position::Zag, 70),
        ]);
        Roster::new(players)
    }

    fn report_with(appearances: Vec<Appearance>, events: Vec<MatchEvent>) -> MatchReport {
        MatchReport {
            home: TeamStats::default(),
            away: TeamStats::default(),
            events,
            appearances,
        }
    }

    #[test]
    fn picks_the_best_fit_for_every_slot_and_a_goalkeeper_on_the_bench() {
        let sheet = roster()
            .pick_lineup(Formation::F442, Tactic::Equilibrado)
            .expect("valid lineup");
        let starter_ids: Vec<PlayerId> = sheet.starters().iter().map(|player| player.id).collect();
        assert!(!starter_ids.contains(&id(101)));
        assert_eq!(sheet.bench().first().map(|player| player.id), Some(id(100)));
    }

    #[test]
    fn rotates_a_tired_starter_out_when_the_reserve_is_better_rested() {
        let mut roster = roster();
        if let Some(striker) = roster
            .players
            .iter_mut()
            .find(|player| player.squad.id == id(9))
        {
            striker.squad.condition = Condition::new(55).expect("valid condition");
        }
        let sheet = roster
            .pick_lineup(Formation::F442, Tactic::Equilibrado)
            .expect("valid lineup");
        let starter_ids: Vec<PlayerId> = sheet.starters().iter().map(|player| player.id).collect();
        assert!(starter_ids.contains(&id(101)));
        assert!(!starter_ids.contains(&id(9)));
    }

    #[test]
    fn injured_players_are_left_out() {
        let mut roster = roster();
        if let Some(keeper) = roster
            .players
            .iter_mut()
            .find(|player| player.squad.id == id(0))
        {
            keeper.injured_for = 2;
        }
        let sheet = roster
            .pick_lineup(Formation::F442, Tactic::Equilibrado)
            .expect("valid lineup");
        assert_eq!(sheet.starters()[0].id, id(100));
    }

    #[test]
    fn fails_without_eleven_available_players() {
        let mut roster = roster();
        for player in roster.players.iter_mut().take(5) {
            player.injured_for = 3;
        }
        assert_eq!(
            roster.pick_lineup(Formation::F442, Tactic::Equilibrado),
            Err(LineupError::NotEnoughPlayers(9))
        );
    }

    #[test]
    fn settle_updates_condition_xp_and_injuries() {
        let mut roster = roster();
        for player in &mut roster.players {
            player.squad.condition = Condition::new(70).expect("valid condition");
        }
        let sheet = roster
            .pick_lineup(Formation::F442, Tactic::Equilibrado)
            .expect("valid lineup");
        let appearances = vec![
            Appearance {
                player: id(1),
                side: Side::Home,
                position: Position::Ld,
                minutes: 90,
            },
            Appearance {
                player: id(9),
                side: Side::Home,
                position: Position::Ata,
                minutes: 60,
            },
            Appearance {
                player: id(101),
                side: Side::Home,
                position: Position::Ata,
                minutes: 30,
            },
        ];
        let events = vec![
            MatchEvent::Goal {
                minute: 75,
                side: Side::Home,
                scorer: id(101),
                assist: Some(id(1)),
            },
            MatchEvent::Injury {
                minute: 60,
                side: Side::Home,
                player: id(9),
                matches_out: 3,
            },
        ];
        roster.settle(&sheet, &report_with(appearances, events), Side::Home);

        let find = |value| {
            roster
                .players()
                .iter()
                .find(|player| player.squad.id == id(value))
                .expect("player in roster")
        };
        assert_eq!(find(1).squad.condition.value(), 66);
        assert_eq!(find(1).progress.xp(), 3);
        assert_eq!(find(101).progress.xp(), 2);
        assert_eq!(find(9).injured_for, 3);
        assert_eq!(find(102).squad.condition.value(), 85);
        assert_eq!(find(102).progress.xp(), 0);
    }

    #[test]
    fn injuries_count_down_one_match_at_a_time() {
        let mut roster = roster();
        if let Some(player) = roster
            .players
            .iter_mut()
            .find(|player| player.squad.id == id(102))
        {
            player.injured_for = 2;
        }
        let sheet = roster
            .pick_lineup(Formation::F442, Tactic::Equilibrado)
            .expect("valid lineup");
        let empty = report_with(Vec::new(), Vec::new());
        roster.settle(&sheet, &empty, Side::Home);
        roster.settle(&sheet, &empty, Side::Home);
        let reserve = roster
            .players()
            .iter()
            .find(|player| player.squad.id == id(102))
            .expect("player in roster");
        assert_eq!(reserve.injured_for, 0);
    }

    #[test]
    fn rest_day_and_new_season_restore_condition() {
        let mut roster = roster();
        for player in &mut roster.players {
            player.squad.condition = Condition::new(60).expect("valid condition");
            player.injured_for = 4;
        }
        roster.rest_day();
        assert!(
            roster
                .players()
                .iter()
                .all(|player| player.squad.condition.value() == 75)
        );
        roster.start_season();
        assert!(roster.players().iter().all(|player| {
            player.squad.condition == Condition::FULL && player.injured_for == 0
        }));
    }
}
