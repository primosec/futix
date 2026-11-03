use rand::{Rng, RngExt};

use super::{
    condition::Condition,
    economy::Outcome,
    engine::{self, MatchReport, Side},
    formation::Formation,
    player::PlayerId,
    position::Position,
    roster::{LineupError, Roster},
    tactic::Tactic,
    team::{
        DEFAULT_FATIGUE_THRESHOLD, LAST_ORDER_MINUTE, MAX_BENCH, MAX_FATIGUE_THRESHOLD, MAX_ORDERS,
        MIN_FATIGUE_THRESHOLD, ScoreCondition, SquadPlayer, SubstitutionOrder, Swap, TeamSheet,
    },
};

pub const AI_FORMATION: Formation = Formation::F433;
pub const ABSENT_AFTER_DAYS: i64 = 3;
const STARTERS: usize = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pairing {
    pub home: usize,
    pub away: usize,
    pub knockout: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineupPlan {
    pub formation: Formation,
    pub tactic: Tactic,
    pub starters: Vec<PlayerId>,
    pub bench: Vec<PlayerId>,
    pub fatigue_threshold: u8,
    pub orders: Vec<SubstitutionOrder>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("unknown formation")]
    UnknownFormation,
    #[error("unknown tactic")]
    UnknownTactic,
    #[error("a lineup has {STARTERS} starters, up to {MAX_BENCH} on the bench and nobody twice")]
    InvalidPlayers,
    #[error(
        "the fatigue threshold must be between {MIN_FATIGUE_THRESHOLD} and {MAX_FATIGUE_THRESHOLD}"
    )]
    InvalidFatigueThreshold,
    #[error(
        "up to {MAX_ORDERS} orders, each between minute 1 and {LAST_ORDER_MINUTE}, swapping a player of the lineup for one on the bench or changing the tactic"
    )]
    InvalidOrders,
}

impl LineupPlan {
    pub fn parse(
        formation: &str,
        tactic: &str,
        starters: Vec<PlayerId>,
        bench: Vec<PlayerId>,
        fatigue_threshold: Option<u8>,
    ) -> Result<Self, PlanError> {
        let formation = Formation::from_code(formation).ok_or(PlanError::UnknownFormation)?;
        let tactic = Tactic::from_code(tactic).ok_or(PlanError::UnknownTactic)?;
        let mut everyone: Vec<PlayerId> = starters.iter().chain(&bench).copied().collect();
        everyone.sort_unstable();
        everyone.dedup();
        if starters.len() != STARTERS
            || bench.len() > MAX_BENCH
            || everyone.len() != starters.len() + bench.len()
        {
            return Err(PlanError::InvalidPlayers);
        }
        let fatigue_threshold = fatigue_threshold.unwrap_or(DEFAULT_FATIGUE_THRESHOLD);
        if !(MIN_FATIGUE_THRESHOLD..=MAX_FATIGUE_THRESHOLD).contains(&fatigue_threshold) {
            return Err(PlanError::InvalidFatigueThreshold);
        }
        Ok(Self {
            formation,
            tactic,
            starters,
            bench,
            fatigue_threshold,
            orders: Vec::new(),
        })
    }

    pub fn with_orders(mut self, orders: Vec<SubstitutionOrder>) -> Result<Self, PlanError> {
        let valid = |order: &SubstitutionOrder| {
            (1..=LAST_ORDER_MINUTE).contains(&order.minute)
                && (order.swap.is_some() || order.tactic.is_some())
                && order.swap.is_none_or(|swap| {
                    swap.off != swap.on
                        && (self.starters.contains(&swap.off) || self.bench.contains(&swap.off))
                        && self.bench.contains(&swap.on)
                })
        };
        if orders.len() > MAX_ORDERS || !orders.iter().all(valid) {
            return Err(PlanError::InvalidOrders);
        }
        self.orders = orders;
        Ok(self)
    }

    #[must_use]
    pub fn suggested(roster: &Roster) -> Option<Self> {
        let sheet = lineup(roster, AI_FORMATION, Tactic::Equilibrado).ok()?;
        Some(Self::from(&sheet))
    }
}

pub fn parse_order(
    minute: u8,
    score: &str,
    off: Option<PlayerId>,
    on: Option<PlayerId>,
    tactic: Option<&str>,
) -> Result<SubstitutionOrder, PlanError> {
    let when = ScoreCondition::from_code(score).ok_or(PlanError::InvalidOrders)?;
    let swap = match (off, on) {
        (Some(off), Some(on)) => Some(Swap { off, on }),
        (None, None) => None,
        _ => return Err(PlanError::InvalidOrders),
    };
    let tactic = tactic
        .map(|code| Tactic::from_code(code).ok_or(PlanError::InvalidOrders))
        .transpose()?;
    Ok(SubstitutionOrder {
        minute,
        when,
        swap,
        tactic,
    })
}

impl From<&TeamSheet> for LineupPlan {
    fn from(sheet: &TeamSheet) -> Self {
        Self {
            formation: sheet.formation(),
            tactic: sheet.tactic(),
            starters: sheet.starters().iter().map(|player| player.id).collect(),
            bench: sheet.bench().iter().map(|player| player.id).collect(),
            fatigue_threshold: sheet.fatigue_threshold(),
            orders: sheet.orders().to_vec(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlayedMatch {
    pub report: MatchReport,
    pub home: TeamSheet,
    pub away: TeamSheet,
    pub home_by_coach: bool,
    pub away_by_coach: bool,
}

#[derive(Debug, Clone)]
pub struct PlayedFriendly {
    pub report: MatchReport,
    pub home: TeamSheet,
    pub away: TeamSheet,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MatchdayError {
    #[error("club {0} is not in the matchday")]
    UnknownClub(usize),
    #[error(transparent)]
    Lineup(#[from] LineupError),
}

#[must_use]
pub fn outcome(report: &MatchReport, side: Side) -> Outcome {
    match report.winner() {
        Some(winner) if winner == side => Outcome::Win,
        Some(_) => Outcome::Loss,
        None => Outcome::Draw,
    }
}

pub fn ai_tactic(rng: &mut impl Rng) -> Tactic {
    let index = rng.random_range(0..Tactic::ALL.len());
    Tactic::ALL
        .get(index)
        .copied()
        .unwrap_or(Tactic::Equilibrado)
}

pub fn lineup(
    roster: &Roster,
    formation: Formation,
    tactic: Tactic,
) -> Result<TeamSheet, LineupError> {
    roster
        .pick_lineup(formation, tactic)
        .or_else(|_| roster.pick_short_handed(formation, tactic, Condition::PLAYING_INJURED))
}

pub fn coach_lineup(roster: &Roster, plan: &LineupPlan) -> Result<TeamSheet, LineupError> {
    let fit = |id: PlayerId| {
        roster
            .players()
            .iter()
            .find(|player| player.squad.id == id && player.injured_for == 0)
            .map(|player| &player.squad)
    };
    let mut chosen: Vec<SquadPlayer> = Vec::with_capacity(STARTERS);
    for (slot, wanted) in plan.formation.slots().into_iter().zip(&plan.starters) {
        let kept = fit(*wanted).filter(|player| !picked(&chosen, player.id));
        let player = match kept {
            Some(player) => player.clone(),
            None => match replacement(roster, plan, &chosen, slot) {
                Some(player) => player,
                None => return lineup(roster, plan.formation, plan.tactic),
            },
        };
        chosen.push(player);
    }
    let bench: Vec<SquadPlayer> = plan
        .bench
        .iter()
        .filter_map(|id| fit(*id))
        .filter(|player| !picked(&chosen, player.id))
        .take(MAX_BENCH)
        .cloned()
        .collect();
    let starters: [SquadPlayer; STARTERS] = chosen
        .try_into()
        .map_err(|picked: Vec<SquadPlayer>| LineupError::NotEnoughPlayers(picked.len()))?;
    let orders = playable_orders(&plan.orders, &starters, &bench);
    Ok(
        TeamSheet::new(plan.formation, plan.tactic, starters, bench)?
            .with_fatigue_threshold(plan.fatigue_threshold)?
            .with_orders(orders)?,
    )
}

fn playable_orders(
    orders: &[SubstitutionOrder],
    starters: &[SquadPlayer],
    bench: &[SquadPlayer],
) -> Vec<SubstitutionOrder> {
    let in_sheet = |id: PlayerId| starters.iter().chain(bench).any(|player| player.id == id);
    orders
        .iter()
        .map(|order| SubstitutionOrder {
            swap: order.swap.filter(|swap| {
                in_sheet(swap.off) && bench.iter().any(|player| player.id == swap.on)
            }),
            ..*order
        })
        .filter(|order| order.swap.is_some() || order.tactic.is_some())
        .collect()
}

fn picked(chosen: &[SquadPlayer], id: PlayerId) -> bool {
    chosen.iter().any(|player| player.id == id)
}

fn replacement(
    roster: &Roster,
    plan: &LineupPlan,
    chosen: &[SquadPlayer],
    slot: Position,
) -> Option<SquadPlayer> {
    roster
        .players()
        .iter()
        .filter(|player| {
            player.injured_for == 0
                && !plan.starters.contains(&player.squad.id)
                && !picked(chosen, player.squad.id)
        })
        .max_by_key(|player| {
            (
                player.squad.player.positions().contains(slot),
                player.squad.player.overall_at(slot),
            )
        })
        .map(|player| player.squad.clone())
}

pub fn play_friendly(
    home: (&Roster, Option<&LineupPlan>),
    away: (&Roster, Option<&LineupPlan>),
    rng: &mut impl Rng,
) -> Result<PlayedFriendly, LineupError> {
    let sheet = |(roster, plan): (&Roster, Option<&LineupPlan>), rng: &mut _| match plan {
        Some(plan) => coach_lineup(roster, plan),
        None => lineup(roster, AI_FORMATION, ai_tactic(rng)),
    };
    let home = sheet(home, rng)?;
    let away = sheet(away, rng)?;
    let report = engine::simulate_friendly(&home, &away, rng);
    Ok(PlayedFriendly { report, home, away })
}

pub fn play_day(
    rosters: &mut [Roster],
    plans: &[Option<LineupPlan>],
    pairings: &[Pairing],
    rng: &mut impl Rng,
) -> Result<Vec<PlayedMatch>, MatchdayError> {
    let mut played = vec![false; rosters.len()];
    let mut matches = Vec::with_capacity(pairings.len());
    for pairing in pairings {
        let sheet = |index: usize, rng: &mut _| -> Result<(TeamSheet, bool), MatchdayError> {
            let roster = rosters
                .get(index)
                .ok_or(MatchdayError::UnknownClub(index))?;
            Ok(match plans.get(index).and_then(Option::as_ref) {
                Some(plan) => (coach_lineup(roster, plan)?, true),
                None => (lineup(roster, AI_FORMATION, ai_tactic(rng))?, false),
            })
        };
        let (home, home_by_coach) = sheet(pairing.home, rng)?;
        let (away, away_by_coach) = sheet(pairing.away, rng)?;
        let report = if pairing.knockout {
            engine::simulate_knockout(&home, &away, rng)
        } else {
            engine::simulate(&home, &away, rng)
        };
        for (index, sheet, side) in [
            (pairing.home, &home, Side::Home),
            (pairing.away, &away, Side::Away),
        ] {
            if let Some(roster) = rosters.get_mut(index) {
                roster.settle(sheet, &report, side);
            }
            if let Some(flag) = played.get_mut(index) {
                *flag = true;
            }
        }
        matches.push(PlayedMatch {
            report,
            home,
            away,
            home_by_coach,
            away_by_coach,
        });
    }
    for (roster, played) in rosters.iter_mut().zip(played) {
        if !played {
            roster.rest_day();
        }
    }
    Ok(matches)
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};
    use uuid::Uuid;

    use super::{
        AI_FORMATION, LineupPlan, MatchdayError, Pairing, PlanError, coach_lineup, lineup,
        parse_order, play_day, play_friendly,
    };
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        engine::{MatchEvent, Side, SubstitutionReason},
        formation::Formation,
        player::{Player, PlayerId, Positions},
        position::Position,
        progression::Progress,
        rating::Rating,
        roster::{Roster, RosterPlayer},
        tactic::Tactic,
        team::{ScoreCondition, SquadPlayer, SubstitutionOrder, Swap},
    };

    fn order(
        minute: u8,
        swap: Option<(PlayerId, PlayerId)>,
        tactic: Option<Tactic>,
    ) -> SubstitutionOrder {
        SubstitutionOrder {
            minute,
            when: ScoreCondition::Any,
            swap: swap.map(|(off, on)| Swap { off, on }),
            tactic,
        }
    }

    fn striker_and_reserve(plan: &LineupPlan) -> (PlayerId, PlayerId) {
        (
            *plan.starters.last().expect("a striker"),
            *plan.bench.last().expect("a reserve"),
        )
    }

    fn id(value: u128) -> PlayerId {
        PlayerId::new(Uuid::from_u128(value))
    }

    fn player(value: u128, position: Position, overall: u8) -> RosterPlayer {
        let rating = Rating::new(overall).expect("valid rating");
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
                id: id(value),
                player: Player::new("Jogador", Positions::new(position, []), attributes, 25)
                    .expect("valid player"),
                condition: Condition::new(70).expect("valid condition"),
            },
            Progress::new(Rating::new(90).expect("valid rating")),
        )
    }

    fn squad(first_id: u128, overall: u8) -> Roster {
        let positions = Formation::F433.slots().into_iter().chain([
            Position::Gol,
            Position::Zag,
            Position::Mc,
            Position::Ata,
        ]);
        Roster::new(
            positions
                .zip(first_id..)
                .map(|(position, value)| player(value, position, overall))
                .collect(),
        )
    }

    fn condition(roster: &Roster) -> u32 {
        roster
            .players()
            .iter()
            .map(|player| u32::from(player.squad.condition.value()))
            .sum()
    }

    fn league_game(home: usize, away: usize) -> Pairing {
        Pairing {
            home,
            away,
            knockout: false,
        }
    }

    fn ids(sheet_ids: impl Iterator<Item = PlayerId>) -> Vec<PlayerId> {
        sheet_ids.collect()
    }

    #[test]
    fn orders_swap_a_lineup_player_for_a_bench_player_or_change_the_tactic() {
        let plan = LineupPlan::suggested(&squad(0, 72)).expect("a plan");
        let (striker, reserve) = striker_and_reserve(&plan);
        let good = vec![
            order(60, Some((striker, reserve)), Some(Tactic::AtaqueTotal)),
            order(75, None, Some(Tactic::Retranca)),
        ];
        assert_eq!(
            plan.clone()
                .with_orders(good.clone())
                .map(|plan| plan.orders),
            Ok(good)
        );
        for bad in [
            vec![order(60, None, None)],
            vec![order(0, None, Some(Tactic::Retranca))],
            vec![order(90, None, Some(Tactic::Retranca))],
            vec![order(60, Some((striker, striker)), None)],
            vec![order(60, Some((reserve, striker)), None)],
            vec![order(60, Some((id(999), reserve)), None)],
            vec![order(60, None, Some(Tactic::Retranca)); 6],
        ] {
            assert_eq!(plan.clone().with_orders(bad), Err(PlanError::InvalidOrders));
        }
        assert_eq!(
            parse_order(60, "losing", Some(striker), None, None),
            Err(PlanError::InvalidOrders)
        );
        assert_eq!(
            parse_order(60, "sometimes", None, None, Some("retranca")),
            Err(PlanError::InvalidOrders)
        );
        assert_eq!(
            parse_order(60, "losing", None, None, Some("retranca")).map(|order| order.when),
            Ok(ScoreCondition::Losing)
        );
    }

    #[test]
    fn a_swap_with_an_unavailable_player_is_dropped_and_its_tactic_still_counts() {
        let roster = squad(0, 72);
        let plan = LineupPlan::suggested(&roster).expect("a plan");
        let (striker, reserve) = striker_and_reserve(&plan);
        let plan = plan
            .with_orders(vec![order(
                60,
                Some((striker, reserve)),
                Some(Tactic::AtaqueTotal),
            )])
            .expect("valid orders");
        let mut players = roster.players().to_vec();
        players
            .iter_mut()
            .find(|player| player.squad.id == striker)
            .expect("the striker")
            .injured_for = 2;
        let sheet = coach_lineup(&Roster::new(players), &plan).expect("a sheet");
        assert_eq!(sheet.orders(), [order(60, None, Some(Tactic::AtaqueTotal))]);
    }

    #[test]
    fn a_saved_order_changes_the_tactic_and_swaps_at_its_minute() {
        let mut rosters = vec![squad(0, 72), squad(100, 72)];
        let plan = LineupPlan::suggested(&rosters[0]).expect("a plan");
        let (striker, reserve) = striker_and_reserve(&plan);
        let plan = plan
            .with_orders(vec![order(
                60,
                Some((striker, reserve)),
                Some(Tactic::AtaqueTotal),
            )])
            .expect("valid orders");
        let played = play_day(
            &mut rosters,
            &[Some(plan), None],
            &[league_game(0, 1)],
            &mut ChaCha8Rng::seed_from_u64(7),
        )
        .expect("a matchday");
        let events = &played.first().expect("a match").report.events;
        assert!(events.contains(&MatchEvent::TacticChange {
            minute: 60,
            side: Side::Home,
            tactic: Tactic::AtaqueTotal,
        }));
        assert!(events.contains(&MatchEvent::Substitution {
            minute: 60,
            side: Side::Home,
            off: striker,
            on: reserve,
            reason: SubstitutionReason::Order,
        }));
    }

    #[test]
    fn a_friendly_uses_the_coach_plan_against_the_ai_and_changes_nobody() {
        let home = squad(0, 72);
        let away = squad(100, 72);
        let plan = LineupPlan::suggested(&home).expect("a suggested plan");
        let mut rng = ChaCha8Rng::seed_from_u64(31);
        let played =
            play_friendly((&home, Some(&plan)), (&away, None), &mut rng).expect("a friendly");
        assert_eq!(played.home.formation(), plan.formation);
        assert_eq!(played.home.tactic(), plan.tactic);
        assert_eq!(played.away.formation(), AI_FORMATION);
        assert_eq!(
            ids(played.home.starters().iter().map(|player| player.id)),
            plan.starters
        );
        assert_eq!(home, squad(0, 72));
        assert_eq!(away, squad(100, 72));
    }

    #[test]
    fn every_pairing_is_played_and_the_other_clubs_rest() {
        let mut rosters = vec![squad(0, 70), squad(100, 70), squad(200, 70)];
        let resting = condition(rosters.get(2).expect("third club"));
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let played =
            play_day(&mut rosters, &[], &[league_game(0, 1)], &mut rng).expect("a matchday");
        assert_eq!(played.len(), 1);
        assert!(condition(rosters.get(2).expect("third club")) > resting);
        let game = played.first().expect("a match");
        assert!(game.report.appearances.len() >= 22);
        assert!(!game.home_by_coach && !game.away_by_coach);
    }

    #[test]
    fn knockout_matches_always_have_a_winner() {
        let mut rng = ChaCha8Rng::seed_from_u64(5);
        for _ in 0..20 {
            let mut rosters = vec![squad(0, 70), squad(100, 70)];
            let knockout = Pairing {
                home: 0,
                away: 1,
                knockout: true,
            };
            let played = play_day(&mut rosters, &[], &[knockout], &mut rng).expect("a matchday");
            assert!(played.iter().all(|game| game.report.winner().is_some()));
        }
    }

    #[test]
    fn injured_players_only_complete_a_short_team_and_play_at_forty_percent() {
        let mut players: Vec<RosterPlayer> = squad(0, 70).players().to_vec();
        for player in players.iter_mut().take(6) {
            player.injured_for = 3;
        }
        let roster = Roster::new(players);
        let sheet = lineup(&roster, Formation::F433, Tactic::Equilibrado).expect("a short lineup");
        let fit: Vec<PlayerId> = roster
            .players()
            .iter()
            .filter(|player| player.injured_for == 0)
            .map(|player| player.squad.id)
            .collect();
        let starters = ids(sheet.starters().iter().map(|player| player.id));
        assert!(fit.iter().all(|player| starters.contains(player)));
        let hurt: Vec<&SquadPlayer> = sheet
            .starters()
            .iter()
            .filter(|player| !fit.contains(&player.id))
            .collect();
        assert_eq!(hurt.len(), 2);
        assert!(
            hurt.iter()
                .all(|player| player.condition == Condition::PLAYING_INJURED)
        );

        let mut rosters = vec![roster, squad(100, 70)];
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        assert_eq!(
            play_day(&mut rosters, &[], &[league_game(0, 1)], &mut rng).map(|games| games.len()),
            Ok(1)
        );
        assert!(matches!(
            play_day(&mut rosters, &[], &[league_game(0, 7)], &mut rng),
            Err(MatchdayError::UnknownClub(7))
        ));
    }

    #[test]
    fn the_coach_lineup_is_played_as_saved() {
        let roster = squad(0, 70);
        let mut starters: Vec<PlayerId> = (0..11).map(id).collect();
        starters.swap(9, 10);
        let plan = LineupPlan::parse(
            "4-3-3",
            "retranca",
            starters.clone(),
            vec![id(11), id(12)],
            Some(60),
        )
        .expect("a valid plan");
        let sheet = coach_lineup(&roster, &plan).expect("a lineup");
        assert_eq!(
            ids(sheet.starters().iter().map(|player| player.id)),
            starters
        );
        assert_eq!(
            ids(sheet.bench().iter().map(|player| player.id)),
            vec![id(11), id(12)]
        );
        assert_eq!(sheet.tactic(), Tactic::Retranca);
        assert_eq!(sheet.fatigue_threshold(), 60);
    }

    #[test]
    fn an_injured_starter_gives_way_to_the_best_fit_of_the_position() {
        let mut players: Vec<RosterPlayer> = squad(0, 70).players().to_vec();
        players.push(player(50, Position::Zag, 60));
        players.push(player(51, Position::Zag, 75));
        if let Some(defender) = players.get_mut(2) {
            defender.injured_for = 2;
        }
        let roster = Roster::new(players);
        let plan = LineupPlan::parse(
            "4-3-3",
            "equilibrado",
            (0..11).map(id).collect(),
            vec![id(50)],
            None,
        )
        .expect("a valid plan");
        let sheet = coach_lineup(&roster, &plan).expect("a lineup");
        assert_eq!(
            sheet.starters().get(2).map(|player| player.id),
            Some(id(51))
        );
        assert_eq!(
            ids(sheet.bench().iter().map(|player| player.id)),
            vec![id(50)]
        );
    }

    #[test]
    fn a_plan_needs_known_codes_and_eleven_different_starters() {
        let eleven: Vec<PlayerId> = (0..11).map(id).collect();
        for (formation, tactic, starters, bench, threshold, error) in [
            (
                "4-4-4",
                "retranca",
                eleven.clone(),
                vec![],
                None,
                PlanError::UnknownFormation,
            ),
            (
                "4-4-2",
                "chutao",
                eleven.clone(),
                vec![],
                None,
                PlanError::UnknownTactic,
            ),
            (
                "4-4-2",
                "retranca",
                eleven[..10].to_vec(),
                vec![],
                None,
                PlanError::InvalidPlayers,
            ),
            (
                "4-4-2",
                "retranca",
                eleven.clone(),
                vec![id(0)],
                None,
                PlanError::InvalidPlayers,
            ),
            (
                "4-4-2",
                "retranca",
                eleven.clone(),
                vec![],
                Some(90),
                PlanError::InvalidFatigueThreshold,
            ),
        ] {
            assert_eq!(
                LineupPlan::parse(formation, tactic, starters, bench, threshold),
                Err(error)
            );
        }
    }
}
