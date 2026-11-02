use std::cmp::Reverse;

use rand::Rng;

use super::{
    career,
    condition::Condition,
    engine::{MatchEvent, MatchReport, Side},
    formation::Formation,
    player::{Player, PlayerId},
    position::Position,
    progression::{Development, Participation, Progress},
    tactic::Tactic,
    team::{MAX_BENCH, SquadPlayer, TeamSheet, TeamSheetError},
};

pub const MIN_SQUAD: usize = 15;
pub const MAX_SQUAD: usize = 26;
pub const MATCHDAY_SQUAD: usize = STARTERS + MAX_BENCH;
const STARTERS: usize = 11;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterPlayer {
    pub squad: SquadPlayer,
    pub progress: Progress,
    pub injured_for: u8,
}

impl RosterPlayer {
    #[must_use]
    pub const fn new(squad: SquadPlayer, progress: Progress) -> Self {
        Self {
            squad,
            progress,
            injured_for: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LineupError {
    #[error("only {0} players are available and eleven are needed")]
    NotEnoughPlayers(usize),
    #[error(transparent)]
    Sheet(#[from] TeamSheetError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Starter,
    Reserve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SquadError {
    #[error("the squad already has {MAX_SQUAD} players")]
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReleaseError {
    #[error("the player is not in the squad")]
    NotInSquad(PlayerId),
    #[error("the squad cannot have fewer than {MIN_SQUAD} players")]
    BelowMinimum,
    #[error("no one left in the squad plays {0:?}")]
    LastAtPosition(Position),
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

    #[must_use]
    pub const fn len(&self) -> usize {
        self.players.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.players.is_empty()
    }

    #[must_use]
    pub const fn free_places(&self) -> usize {
        MAX_SQUAD.saturating_sub(self.players.len())
    }

    pub fn sign(&mut self, player: RosterPlayer) -> Result<(), SquadError> {
        if self.free_places() == 0 {
            return Err(SquadError::Full);
        }
        self.players.push(player);
        Ok(())
    }

    pub fn remove(&mut self, id: PlayerId) -> Option<RosterPlayer> {
        let index = self
            .players
            .iter()
            .position(|player| player.squad.id == id)?;
        Some(self.players.remove(index))
    }

    #[must_use]
    pub fn upgrade_for(&self, candidate: &Player, formation: Formation, role: Role) -> Option<u8> {
        let slots = formation.slots();
        let depth = match role {
            Role::Starter => 0,
            Role::Reserve => 1,
        };
        Position::ALL
            .into_iter()
            .filter(|position| {
                slots.contains(position) && candidate.positions().contains(*position)
            })
            .filter_map(|position| {
                let needed = slots.iter().filter(|slot| **slot == position).count();
                let mut incumbents: Vec<u8> = self
                    .players
                    .iter()
                    .map(|player| player.squad.player.overall_at(position).value())
                    .collect();
                incumbents.sort_unstable_by_key(|overall| Reverse(*overall));
                let incumbent = incumbents
                    .get((needed + depth).saturating_sub(1))
                    .copied()
                    .unwrap_or(0);
                let gap = candidate
                    .overall_at(position)
                    .value()
                    .saturating_sub(incumbent);
                (gap > 0).then_some(gap)
            })
            .max()
    }

    #[must_use]
    pub fn sale_candidate(&self, min_idle_matches: u8) -> Option<usize> {
        if self.players.len() <= MIN_SQUAD {
            return None;
        }
        let matchday = self.matchday_squad();
        self.players
            .iter()
            .enumerate()
            .filter(|(_, player)| {
                !matchday.contains(&player.squad.id)
                    && !player.progress.is_academy()
                    && player.progress.idle_matches() >= min_idle_matches
            })
            .filter(|(index, _)| self.can_release(*index))
            .max_by_key(|(_, player)| player.squad.player.overall())
            .map(|(index, _)| index)
    }

    fn matchday_squad(&self) -> Vec<PlayerId> {
        let mut ranked: Vec<&RosterPlayer> = self.players.iter().collect();
        ranked.sort_by_key(|player| Reverse(player.squad.player.overall()));
        ranked
            .into_iter()
            .take(MATCHDAY_SQUAD)
            .map(|player| player.squad.id)
            .collect()
    }

    pub fn pick_short_handed(
        &self,
        formation: Formation,
        tactic: Tactic,
        injured_condition: Condition,
    ) -> Result<TeamSheet, LineupError> {
        let mut fit: Vec<SquadPlayer> = Vec::new();
        let mut injured: Vec<SquadPlayer> = Vec::new();
        for player in &self.players {
            if player.injured_for == 0 {
                fit.push(player.squad.clone());
            } else {
                injured.push(SquadPlayer {
                    condition: player.squad.condition.min(injured_condition),
                    ..player.squad.clone()
                });
            }
        }
        let best = |candidates: &[SquadPlayer], slot: Position| {
            candidates
                .iter()
                .enumerate()
                .max_by_key(|(_, candidate)| (readiness(candidate, slot), candidate.condition))
                .map(|(index, _)| index)
        };

        let mut starters = Vec::with_capacity(STARTERS);
        for slot in formation.slots() {
            let pick = if let Some(index) = best(&fit, slot) {
                fit.swap_remove(index)
            } else {
                let index =
                    best(&injured, slot).ok_or(LineupError::NotEnoughPlayers(starters.len()))?;
                injured.swap_remove(index)
            };
            starters.push(pick);
        }
        let starters: [SquadPlayer; STARTERS] = starters
            .try_into()
            .map_err(|picked: Vec<SquadPlayer>| LineupError::NotEnoughPlayers(picked.len()))?;
        let bench = fit.into_iter().take(MAX_BENCH).collect();
        Ok(TeamSheet::new(formation, tactic, starters, bench)?)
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

    pub fn settle(&mut self, sheet: &TeamSheet, report: &MatchReport, side: Side) -> Development {
        let mut development = Development::default();
        for player in &mut self.players {
            let id = player.squad.id;
            let was_injured = player.injured_for > 0;
            player.injured_for = player.injured_for.saturating_sub(1);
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

            let participation = match appearance {
                Some(_) if sheet.starters().iter().any(|starter| starter.id == id) => {
                    Participation::Starter
                }
                Some(_) => Participation::Substitute,
                None if was_injured => Participation::Injured,
                None => Participation::Unused,
            };
            development += player.progress.record_match(
                &mut player.squad.player,
                participation,
                contributions(report, side, id),
            );

            if let Some(matches_out) = injury(report, side, id) {
                player.injured_for = matches_out;
            }
        }
        development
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
            player.progress.start_season();
        }
    }

    pub fn age_and_retire(&mut self, rng: &mut impl Rng) -> Vec<RosterPlayer> {
        let (retired, active) = self
            .players
            .drain(..)
            .partition(|player| career::retires(player.squad.player.age().saturating_add(1), rng));
        self.players = active;
        for player in &mut self.players {
            player.squad.player.age_one_year();
        }
        retired
    }

    #[must_use]
    pub fn neediest_position(&self, formation: Formation) -> Option<Position> {
        let players: Vec<&Player> = self
            .players
            .iter()
            .map(|player| &player.squad.player)
            .collect();
        neediest_position(&players, formation)
    }

    pub fn receive(&mut self, player: RosterPlayer) {
        self.players.push(player);
    }

    pub fn promote(&mut self, prospect: RosterPlayer) -> Vec<RosterPlayer> {
        let keep = prospect.squad.id;
        self.receive(prospect);
        self.trim_to(MAX_SQUAD, Some(keep))
    }

    pub fn trim_to(&mut self, max: usize, keep: Option<PlayerId>) -> Vec<RosterPlayer> {
        let mut released = Vec::new();
        while self.players.len() > max {
            let candidate = self
                .release_candidate(keep)
                .or_else(|| self.release_candidate(None));
            let Some(index) = candidate else {
                break;
            };
            released.push(self.players.remove(index));
        }
        released
    }

    fn release_candidate(&self, keep: Option<PlayerId>) -> Option<usize> {
        let lowest = |spare_academy: bool| {
            self.players
                .iter()
                .enumerate()
                .filter(|(_, player)| {
                    Some(player.squad.id) != keep
                        && !(spare_academy && player.progress.is_academy())
                })
                .filter(|(index, _)| self.can_release(*index))
                .min_by_key(|(_, player)| player.squad.player.overall())
                .map(|(index, _)| index)
        };
        lowest(true).or_else(|| lowest(false))
    }

    pub fn release(&mut self, ids: &[PlayerId]) -> Result<Vec<RosterPlayer>, ReleaseError> {
        if let Some(missing) = ids
            .iter()
            .find(|id| !self.players.iter().any(|player| player.squad.id == **id))
        {
            return Err(ReleaseError::NotInSquad(*missing));
        }
        let (leaving, staying): (Vec<RosterPlayer>, Vec<RosterPlayer>) = self
            .players
            .iter()
            .cloned()
            .partition(|player| ids.contains(&player.squad.id));
        if staying.len() < MIN_SQUAD {
            return Err(ReleaseError::BelowMinimum);
        }
        if let Some(uncovered) = leaving
            .iter()
            .map(|player| player.squad.player.positions().primary())
            .find(|position| {
                !staying
                    .iter()
                    .any(|player| player.squad.player.positions().contains(*position))
            })
        {
            return Err(ReleaseError::LastAtPosition(uncovered));
        }
        self.players = staying;
        Ok(leaving)
    }

    #[must_use]
    pub fn can_release(&self, index: usize) -> bool {
        let Some(leaving) = self.players.get(index) else {
            return false;
        };
        let position = leaving.squad.player.positions().primary();
        self.players.iter().enumerate().any(|(other, player)| {
            other != index && player.squad.player.positions().contains(position)
        })
    }
}

#[must_use]
pub fn neediest_position(players: &[&Player], formation: Formation) -> Option<Position> {
    let slots = formation.slots();
    Position::ALL
        .into_iter()
        .filter(|position| slots.contains(position))
        .min_by_key(|position| {
            let needed = slots.iter().filter(|slot| *slot == position).count();
            let covering = players
                .iter()
                .filter(|player| player.positions().contains(*position))
                .count();
            i64::try_from(covering).unwrap_or(i64::MAX) - i64::try_from(needed).unwrap_or(0)
        })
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
    use rand::{SeedableRng, rngs::ChaCha8Rng};
    use uuid::Uuid;

    use super::{
        LineupError, MAX_SQUAD, MIN_SQUAD, ReleaseError, Role, Roster, RosterPlayer, SquadError,
    };
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        engine::{Appearance, MatchEvent, MatchReport, Side, TeamStats},
        formation::Formation,
        market::AI_SALE_IDLE_MATCHES,
        player::{Player, PlayerId, Positions},
        position::Position,
        progression::{ACADEMY_SEASONS, IDLE_MATCHES_PER_DROP, Participation, Progress},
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
        RosterPlayer::new(
            SquadPlayer {
                id: id(value_id),
                player: Player::new("Jogador", Positions::new(position, []), attributes, 25)
                    .expect("valid player"),
                condition: Condition::FULL,
            },
            Progress::new(Rating::new(90).expect("valid rating")),
        )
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

    fn twenty() -> Roster {
        let mut roster = roster();
        for (value_id, position) in [
            (200, Position::Ata),
            (201, Position::Mc),
            (202, Position::Zag),
            (203, Position::Md),
            (204, Position::Ld),
            (205, Position::Me),
        ] {
            roster
                .sign(roster_player(value_id, position, 65))
                .expect("room in the squad");
        }
        roster
    }

    #[test]
    fn released_players_leave_and_the_rest_stays() {
        let mut roster = twenty();
        assert_eq!(roster.len(), 20);
        let leaving = roster.release(&[id(200), id(202)]).expect("valid release");
        assert_eq!(
            leaving
                .iter()
                .map(|player| player.squad.id)
                .collect::<Vec<_>>(),
            vec![id(200), id(202)]
        );
        assert_eq!(roster.len(), 18);
        assert!(
            roster
                .players()
                .iter()
                .all(|player| player.squad.id != id(200))
        );
    }

    #[test]
    fn a_release_keeps_the_minimum_and_only_takes_players_of_the_squad() {
        let mut roster = twenty();
        assert_eq!(
            roster.release(&[id(999)]),
            Err(ReleaseError::NotInSquad(id(999)))
        );
        let six = [id(200), id(201), id(202), id(203), id(204), id(205)];
        assert_eq!(roster.release(&six), Err(ReleaseError::BelowMinimum));
        assert_eq!(roster.len(), 20);
        let five = six.get(..5).expect("five ids");
        assert!(roster.release(five).is_ok());
        assert_eq!(roster.len(), MIN_SQUAD);
    }

    #[test]
    fn a_release_never_leaves_a_position_without_cover() {
        let mut roster = twenty();
        let keepers: Vec<PlayerId> = roster
            .players()
            .iter()
            .filter(|player| player.squad.player.positions().primary() == Position::Gol)
            .map(|player| player.squad.id)
            .collect();
        assert_eq!(keepers.len(), 2);
        assert_eq!(
            roster.release(&keepers),
            Err(ReleaseError::LastAtPosition(Position::Gol))
        );
        assert_eq!(roster.len(), 20);
        assert!(roster.release(&[id(100)]).is_ok());
    }

    fn report_with(appearances: Vec<Appearance>, events: Vec<MatchEvent>) -> MatchReport {
        MatchReport {
            home: TeamStats::default(),
            away: TeamStats::default(),
            events,
            appearances,
            shootout: None,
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
    fn players_left_out_for_too_long_lose_rhythm() {
        let mut roster = roster();
        let sheet = roster
            .pick_lineup(Formation::F442, Tactic::Equilibrado)
            .expect("valid lineup");
        let before = roster.players()[13].squad.player.overall().value();
        let empty = report_with(Vec::new(), Vec::new());
        let mut declined = 0;
        for _ in 0..IDLE_MATCHES_PER_DROP {
            declined += u32::from(roster.settle(&sheet, &empty, Side::Home).declined);
        }
        assert_eq!(declined, 14);
        assert_eq!(
            roster.players()[13].squad.player.overall().value(),
            before - 1
        );
    }

    #[test]
    fn promote_keeps_the_prospect_and_releases_the_weakest_covered_player() {
        let mut roster = roster();
        for extra in 200..212 {
            roster.players.push(roster_player(extra, Position::Zag, 65));
        }
        assert_eq!(roster.players().len(), MAX_SQUAD);

        let mut prospect = roster_player(300, Position::Ata, 55);
        prospect.progress = Progress::academy(Rating::new(80).expect("valid rating"));
        let released = roster.promote(prospect);

        assert_eq!(roster.players().len(), MAX_SQUAD);
        assert!(
            roster
                .players()
                .iter()
                .any(|player| player.squad.id == id(300))
        );
        let released_ids: Vec<PlayerId> = released.iter().map(|player| player.squad.id).collect();
        assert_eq!(released_ids, vec![id(200)]);
    }

    #[test]
    fn trimming_never_leaves_a_position_uncovered() {
        let mut roster = roster();
        roster.players.push(roster_player(400, Position::Mei, 60));
        let released = roster.trim_to(14, None);
        let released_ids: Vec<PlayerId> = released.iter().map(|player| player.squad.id).collect();
        assert_eq!(released_ids, vec![id(100)]);
        let playmaker = roster
            .players()
            .iter()
            .position(|player| player.squad.id == id(400))
            .expect("the only playmaker stays");
        assert!(!roster.can_release(playmaker));
    }

    #[test]
    fn an_upgrade_is_measured_against_the_weakest_starter_of_the_position() {
        let roster = roster();
        let striker = |value| roster_player(500, Position::Ata, value).squad.player;
        assert_eq!(
            roster.upgrade_for(&striker(85), Formation::F442, Role::Starter),
            Some(5)
        );
        assert_eq!(
            roster.upgrade_for(&striker(80), Formation::F442, Role::Starter),
            None
        );
        assert_eq!(
            roster.upgrade_for(&striker(80), Formation::F442, Role::Reserve),
            Some(3)
        );
        assert_eq!(
            roster.upgrade_for(&striker(77), Formation::F442, Role::Reserve),
            None
        );
        let playmaker = roster_player(501, Position::Mei, 95).squad.player;
        assert_eq!(
            roster.upgrade_for(&playmaker, Formation::F442, Role::Reserve),
            None
        );
    }

    #[test]
    fn only_idle_players_outside_the_matchday_squad_go_up_for_sale() {
        let mut roster = roster();
        for extra in 200..208 {
            roster.players.push(roster_player(
                extra,
                Position::Zag,
                60 + u8::try_from(extra - 200).expect("small"),
            ));
        }
        assert_eq!(roster.sale_candidate(AI_SALE_IDLE_MATCHES), None);

        for player in &mut roster.players {
            for _ in 0..AI_SALE_IDLE_MATCHES {
                player
                    .progress
                    .record_match(&mut player.squad.player, Participation::Unused, 0);
            }
        }
        let index = roster
            .sale_candidate(AI_SALE_IDLE_MATCHES)
            .expect("an idle reserve");
        assert_eq!(roster.players()[index].squad.id, id(203));
    }

    #[test]
    fn signing_respects_the_squad_limit_and_players_can_leave() {
        let mut roster = roster();
        for extra in 200..212 {
            roster
                .sign(roster_player(extra, Position::Zag, 65))
                .expect("free place");
        }
        assert_eq!(roster.free_places(), 0);
        assert_eq!(
            roster.sign(roster_player(300, Position::Ata, 70)),
            Err(SquadError::Full)
        );
        let leaving = roster.remove(id(205)).expect("player in squad");
        assert_eq!(leaving.squad.id, id(205));
        assert_eq!(roster.len(), MAX_SQUAD - 1);
        assert_eq!(roster.remove(id(205)), None);
    }

    fn veteran(value_id: u128, age: u8) -> RosterPlayer {
        let mut player = roster_player(value_id, Position::Zag, 70);
        player.squad.player = Player::new(
            "Veterano",
            Positions::new(Position::Zag, []),
            *player.squad.player.attributes(),
            age,
        )
        .expect("valid player");
        player
    }

    #[test]
    fn a_new_season_ages_everyone_and_retires_the_oldest() {
        let mut roster = roster();
        roster.players.push(veteran(700, 41));
        roster.players.push(veteran(701, 30));
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        let retired = roster.age_and_retire(&mut rng);
        let retired_ids: Vec<PlayerId> = retired.iter().map(|player| player.squad.id).collect();
        assert_eq!(retired_ids, vec![id(700)]);
        assert!(
            roster
                .players()
                .iter()
                .all(|player| player.squad.player.age() == 26 || player.squad.id == id(701))
        );
        assert_eq!(
            roster
                .players()
                .iter()
                .find(|player| player.squad.id == id(701))
                .map(|player| player.squad.player.age()),
            Some(31)
        );
    }

    #[test]
    fn the_neediest_position_is_the_one_without_cover() {
        let mut roster = roster();
        assert!(roster.neediest_position(Formation::F442).is_some());
        roster.remove(id(1)).expect("right back in squad");
        assert_eq!(
            roster.neediest_position(Formation::F442),
            Some(Position::Ld)
        );
    }

    #[test]
    fn trimming_spares_players_still_in_the_academy() {
        let mut roster = roster();
        let mut prospect = roster_player(600, Position::Zag, 55);
        prospect.progress = Progress::academy(Rating::new(80).expect("valid rating"));
        roster.players.push(prospect);
        let released = roster.trim_to(14, None);
        let released_ids: Vec<PlayerId> = released.iter().map(|player| player.squad.id).collect();
        assert_eq!(released_ids, vec![id(100)]);
    }

    #[test]
    fn prospects_leave_the_academy_after_their_seasons_there() {
        let mut roster = roster();
        roster.players[13].progress = Progress::academy(Rating::new(80).expect("valid rating"));
        for _ in 1..ACADEMY_SEASONS {
            roster.start_season();
            assert!(roster.players()[13].progress.is_academy());
        }
        roster.start_season();
        assert!(
            roster
                .players()
                .iter()
                .all(|player| !player.progress.is_academy())
        );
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
