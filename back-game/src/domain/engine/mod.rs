mod chance;
mod sectors;
mod shootout;
mod state;
mod substitution;

use std::{
    cmp::{Ordering, Reverse},
    collections::BinaryHeap,
};

use rand::{Rng, RngExt};

pub use self::shootout::{PenaltyKick, Shootout};
use self::{chance::Possession, state::SideState};
use super::{
    injury::injury_chance,
    player::PlayerId,
    position::Position,
    tactic::Tactic,
    team::{SquadPlayer, TeamSheet},
};

pub const HOME_ADVANTAGE_PERCENT: i16 = 8;

const MATCH_MINUTES: u8 = 90;
const MIN_CHANCES: u8 = 20;
const MAX_CHANCES: u8 = 28;
const FATIGUE_CHECK_MINUTES: [u8; 8] = [50, 55, 60, 65, 70, 75, 80, 85];
const EVEN_POSSESSION: u8 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Home,
    Away,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubstitutionReason {
    Injury,
    Order,
    Fatigue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchEvent {
    Goal {
        minute: u8,
        side: Side,
        scorer: PlayerId,
        assist: Option<PlayerId>,
    },
    Injury {
        minute: u8,
        side: Side,
        player: PlayerId,
        matches_out: u8,
    },
    Substitution {
        minute: u8,
        side: Side,
        off: PlayerId,
        on: PlayerId,
        reason: SubstitutionReason,
    },
    TacticChange {
        minute: u8,
        side: Side,
        tactic: Tactic,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TeamStats {
    pub goals: u8,
    pub chances: u8,
    pub shots_on_target: u8,
    pub possession_percent: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    pub player: PlayerId,
    pub side: Side,
    pub position: Position,
    pub minutes: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchReport {
    pub home: TeamStats,
    pub away: TeamStats,
    pub events: Vec<MatchEvent>,
    pub appearances: Vec<Appearance>,
    pub shootout: Option<Shootout>,
}

impl MatchReport {
    #[must_use]
    pub fn winner(&self) -> Option<Side> {
        match self.home.goals.cmp(&self.away.goals) {
            Ordering::Greater => Some(Side::Home),
            Ordering::Less => Some(Side::Away),
            Ordering::Equal => self.shootout.as_ref().map(|shootout| shootout.winner),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Moment {
    Injury { side: Side, player: PlayerId },
    Order { side: Side, index: usize },
    FatigueCheck,
    Chance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rules {
    knockout: bool,
    injuries: bool,
}

const LEAGUE_RULES: Rules = Rules {
    knockout: false,
    injuries: true,
};
const KNOCKOUT_RULES: Rules = Rules {
    knockout: true,
    injuries: true,
};
const FRIENDLY_RULES: Rules = Rules {
    knockout: false,
    injuries: false,
};

struct Live {
    timeline: BinaryHeap<Reverse<(u8, Moment)>>,
    events: Vec<MatchEvent>,
    possession: Possession,
    injuries: bool,
}

impl Live {
    fn schedule(&mut self, minute: u8, moment: Moment) {
        self.timeline.push(Reverse((minute, moment)));
    }

    fn schedule_injury(
        &mut self,
        side: Side,
        player: &SquadPlayer,
        entered_at: u8,
        rng: &mut impl Rng,
    ) {
        let remaining = MATCH_MINUTES.saturating_sub(entered_at);
        if !self.injuries || remaining < 2 {
            return;
        }
        let chance =
            injury_chance(player.condition) * f64::from(remaining) / f64::from(MATCH_MINUTES);
        if rng.random::<f64>() < chance {
            let minute = rng.random_range(entered_at + 1..MATCH_MINUTES);
            self.schedule(
                minute,
                Moment::Injury {
                    side,
                    player: player.id,
                },
            );
        }
    }
}

pub fn simulate(home: &TeamSheet, away: &TeamSheet, rng: &mut impl Rng) -> MatchReport {
    play(home, away, LEAGUE_RULES, rng)
}

pub fn simulate_knockout(home: &TeamSheet, away: &TeamSheet, rng: &mut impl Rng) -> MatchReport {
    play(home, away, KNOCKOUT_RULES, rng)
}

pub fn simulate_friendly(home: &TeamSheet, away: &TeamSheet, rng: &mut impl Rng) -> MatchReport {
    play(home, away, FRIENDLY_RULES, rng)
}

fn play(home: &TeamSheet, away: &TeamSheet, rules: Rules, rng: &mut impl Rng) -> MatchReport {
    let mut sides = [
        SideState::new(Side::Home, home),
        SideState::new(Side::Away, away),
    ];
    let mut live = Live {
        timeline: BinaryHeap::new(),
        events: Vec::new(),
        possession: Possession::default(),
        injuries: rules.injuries,
    };
    schedule_match(&sides, &mut live, rng);

    while let Some(Reverse((minute, moment))) = live.timeline.pop() {
        let [home_state, away_state] = &mut sides;
        match moment {
            Moment::Injury { side, player } => {
                let state = match side {
                    Side::Home => home_state,
                    Side::Away => away_state,
                };
                substitution::injure(state, player, minute, &mut live, rng);
            }
            Moment::Order { side, index } => {
                let (state, rival_goals) = match side {
                    Side::Home => (home_state, away_state.stats.goals),
                    Side::Away => (away_state, home_state.stats.goals),
                };
                substitution::execute_order(state, rival_goals, index, minute, &mut live, rng);
            }
            Moment::FatigueCheck => {
                substitution::replace_tired(home_state, minute, &mut live, rng);
                substitution::replace_tired(away_state, minute, &mut live, rng);
            }
            Moment::Chance => chance::play(home_state, away_state, minute, &mut live, rng),
        }
    }

    let [home_team, away_team] = sides;
    let shootout = (rules.knockout && home_team.stats.goals == away_team.stats.goals)
        .then(|| shootout::take(&home_team, &away_team, rng));
    let (mut home_stats, mut appearances) = home_team.finish();
    let (mut away_stats, away_appearances) = away_team.finish();
    appearances.extend(away_appearances);
    home_stats.possession_percent = percent(live.possession.home_share());
    away_stats.possession_percent = 100 - home_stats.possession_percent;

    MatchReport {
        home: home_stats,
        away: away_stats,
        events: live.events,
        appearances,
        shootout,
    }
}

fn schedule_match(sides: &[SideState<'_>; 2], live: &mut Live, rng: &mut impl Rng) {
    for state in sides {
        for on in state.on_pitch() {
            live.schedule_injury(state.side, on.player, 0, rng);
        }
        for (index, order) in state.sheet.orders().iter().enumerate() {
            live.schedule(
                order.minute,
                Moment::Order {
                    side: state.side,
                    index,
                },
            );
        }
    }

    for minute in FATIGUE_CHECK_MINUTES {
        live.schedule(minute, Moment::FatigueCheck);
    }

    let chances = rng.random_range(MIN_CHANCES..=MAX_CHANCES);
    for _ in 0..chances {
        let minute = rng.random_range(1..=MATCH_MINUTES);
        live.schedule(minute, Moment::Chance);
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is rounded and clamped to 0..=100 before the cast"
)]
fn percent(share: f64) -> u8 {
    let value = (share * 100.0).round();
    if value.is_nan() {
        EVEN_POSSESSION
    } else {
        value.clamp(0.0, 100.0) as u8
    }
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};
    use uuid::Uuid;

    use super::{
        MatchEvent, MatchReport, Side, SubstitutionReason, simulate, simulate_friendly,
        simulate_knockout,
    };
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        formation::Formation,
        player::{Player, PlayerId, Positions},
        position::Position,
        rating::Rating,
        tactic::Tactic,
        team::{
            MAX_SUBSTITUTIONS, ScoreCondition, SquadPlayer, SubstitutionOrder, Swap, TeamSheet,
        },
    };

    const BENCH_POSITIONS: [Position; 7] = [
        Position::Gol,
        Position::Zag,
        Position::Ld,
        Position::Mc,
        Position::Md,
        Position::Pd,
        Position::Ata,
    ];

    fn id(value: u128) -> PlayerId {
        PlayerId::new(Uuid::from_u128(value))
    }

    fn squad_player(value_id: u128, position: Position, value: u8, condition: u8) -> SquadPlayer {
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
        SquadPlayer {
            id: id(value_id),
            player: Player::new("Jogador", Positions::new(position, []), attributes, 25)
                .expect("valid player"),
            condition: Condition::new(condition).expect("valid condition"),
        }
    }

    fn tired_team(
        first_id: u128,
        value: u8,
        condition: u8,
        formation: Formation,
        tactic: Tactic,
    ) -> TeamSheet {
        let mut next_id = first_id;
        let mut make = |slot, condition| {
            next_id += 1;
            squad_player(next_id, slot, value, condition)
        };
        let starters = formation.slots().map(|slot| make(slot, condition));
        let bench = BENCH_POSITIONS
            .into_iter()
            .map(|slot| make(slot, 100))
            .collect();
        TeamSheet::new(formation, tactic, starters, bench).expect("valid team sheet")
    }

    fn team(first_id: u128, value: u8, formation: Formation, tactic: Tactic) -> TeamSheet {
        tired_team(first_id, value, 100, formation, tactic)
    }

    fn play(home: &TeamSheet, away: &TeamSheet, seed: u64) -> MatchReport {
        simulate(home, away, &mut ChaCha8Rng::seed_from_u64(seed))
    }

    fn substitutions(report: &MatchReport, side: Side, reason: SubstitutionReason) -> usize {
        report
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    MatchEvent::Substitution { side: sub_side, reason: sub_reason, .. }
                        if *sub_side == side && *sub_reason == reason
                )
            })
            .count()
    }

    fn all_substitutions(report: &MatchReport, side: Side) -> usize {
        [
            SubstitutionReason::Injury,
            SubstitutionReason::Order,
            SubstitutionReason::Fatigue,
        ]
        .into_iter()
        .map(|reason| substitutions(report, side, reason))
        .sum()
    }

    #[test]
    fn same_seed_gives_the_same_match() {
        let home = team(1_000, 75, Formation::F433, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F442, Tactic::Retranca);
        assert_eq!(play(&home, &away, 42), play(&home, &away, 42));
    }

    #[test]
    fn possession_adds_up_to_one_hundred() {
        let home = team(1_000, 80, Formation::F4231, Tactic::PosseDeBola);
        let away = team(2_000, 70, Formation::F532, Tactic::Retranca);
        for seed in 0..50 {
            let report = play(&home, &away, seed);
            assert_eq!(
                u16::from(report.home.possession_percent)
                    + u16::from(report.away.possession_percent),
                100
            );
        }
    }

    #[test]
    fn goals_in_events_match_the_score() {
        let home = team(1_000, 78, Formation::F433, Tactic::AtaqueTotal);
        let away = team(2_000, 72, Formation::F442, Tactic::Equilibrado);
        for seed in 0..100 {
            let report = play(&home, &away, seed);
            let goals = |side| {
                report
                    .events
                    .iter()
                    .filter(|event| matches!(event, MatchEvent::Goal { side: scored, .. } if *scored == side))
                    .count()
            };
            assert_eq!(goals(Side::Home), usize::from(report.home.goals));
            assert_eq!(goals(Side::Away), usize::from(report.away.goals));
            assert!(report.home.goals <= report.home.shots_on_target);
            assert!(report.home.shots_on_target <= report.home.chances);
        }
    }

    #[test]
    fn equal_teams_score_within_a_sane_range() {
        let home = team(1_000, 75, Formation::F442, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        let total: u32 = (0..2_000)
            .map(|seed| {
                let report = play(&home, &away, seed);
                u32::from(report.home.goals) + u32::from(report.away.goals)
            })
            .sum();
        let average = f64::from(total) / 2_000.0;
        assert!((2.0..=4.0).contains(&average), "average goals {average}");
    }

    #[test]
    fn stronger_team_wins_most_matches() {
        let strong = team(1_000, 85, Formation::F433, Tactic::Equilibrado);
        let weak = team(2_000, 65, Formation::F433, Tactic::Equilibrado);
        let wins = (0..1_000)
            .filter(|seed| {
                let report = play(&weak, &strong, *seed);
                report.away.goals > report.home.goals
            })
            .count();
        assert!(wins > 600, "strong away team won {wins} of 1000");
    }

    #[test]
    fn winning_tactic_tilts_an_even_matchup() {
        let winner = team(1_000, 75, Formation::F442, Tactic::Retranca);
        let loser = team(2_000, 75, Formation::F442, Tactic::PosseDeBola);
        let (mut wins, mut losses) = (0, 0);
        for seed in 0..2_000 {
            let at_home = play(&winner, &loser, seed);
            let away = play(&loser, &winner, seed);
            for (own, rival) in [
                (at_home.home.goals, at_home.away.goals),
                (away.away.goals, away.home.goals),
            ] {
                if own > rival {
                    wins += 1;
                } else if own < rival {
                    losses += 1;
                }
            }
        }
        assert!(wins > losses * 11 / 10, "wins {wins} losses {losses}");
    }

    #[test]
    fn home_team_wins_more_often_between_equal_teams() {
        let home = team(1_000, 75, Formation::F442, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        let (mut home_wins, mut away_wins) = (0, 0);
        for seed in 0..3_000 {
            let report = play(&home, &away, seed);
            if report.home.goals > report.away.goals {
                home_wins += 1;
            } else if report.home.goals < report.away.goals {
                away_wins += 1;
            }
        }
        assert!(
            home_wins * 10 > away_wins * 11,
            "home {home_wins} away {away_wins}"
        );
    }

    #[test]
    fn friendlies_never_injure_anyone_and_end_without_penalties() {
        let home = tired_team(1_000, 75, 45, Formation::F442, Tactic::PressaoAlta);
        let away = tired_team(2_000, 75, 45, Formation::F442, Tactic::PressaoAlta);
        let mut draws = 0;
        for seed in 0..2_000 {
            let report = simulate_friendly(&home, &away, &mut ChaCha8Rng::seed_from_u64(seed));
            assert!(
                !report
                    .events
                    .iter()
                    .any(|event| matches!(event, MatchEvent::Injury { .. }))
            );
            assert_eq!(report.shootout, None);
            if report.home.goals == report.away.goals {
                draws += 1;
            }
        }
        assert!(draws > 0);
    }

    #[test]
    fn injured_players_are_replaced_from_the_bench() {
        let home = team(1_000, 75, Formation::F442, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        let report = (0..3_000)
            .map(|seed| play(&home, &away, seed))
            .find(|report| {
                report
                    .events
                    .iter()
                    .any(|event| matches!(event, MatchEvent::Injury { .. }))
            })
            .expect("some seed produces an injury");

        let Some(MatchEvent::Injury {
            minute,
            side,
            player,
            matches_out,
        }) = report
            .events
            .iter()
            .find(|event| matches!(event, MatchEvent::Injury { .. }))
            .cloned()
        else {
            unreachable!("an injury was found above");
        };
        assert!((1..=7).contains(&matches_out));
        assert!(report.events.iter().any(|event| matches!(
            event,
            MatchEvent::Substitution { minute: sub_minute, side: sub_side, off, reason: SubstitutionReason::Injury, .. }
                if *sub_minute == minute && *sub_side == side && *off == player
        )));

        let injured_minutes = report
            .appearances
            .iter()
            .find(|appearance| appearance.player == player)
            .map(|appearance| appearance.minutes);
        assert_eq!(injured_minutes, Some(minute));
    }

    #[test]
    fn every_player_who_played_has_an_appearance() {
        let home = tired_team(1_000, 75, 55, Formation::F433, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F352, Tactic::PressaoAlta);
        for seed in 0..200 {
            let report = play(&home, &away, seed);
            let changes =
                all_substitutions(&report, Side::Home) + all_substitutions(&report, Side::Away);
            assert_eq!(report.appearances.len(), 22 + changes);
            assert!(
                report
                    .appearances
                    .iter()
                    .all(|appearance| appearance.minutes <= 90)
            );
        }
    }

    #[test]
    fn order_swaps_players_at_its_minute() {
        let base = team(1_000, 75, Formation::F442, Tactic::Equilibrado);
        let off = base.starters()[9].id;
        let on = base.bench()[6].id;
        let home = base
            .with_orders(vec![SubstitutionOrder {
                minute: 60,
                when: ScoreCondition::Any,
                swap: Some(Swap { off, on }),
                tactic: None,
            }])
            .expect("valid order");
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);

        let mut executed = 0;
        for seed in 0..100 {
            let report = play(&home, &away, seed);
            if substitutions(&report, Side::Home, SubstitutionReason::Order) == 1 {
                executed += 1;
                let minutes = |player| {
                    report
                        .appearances
                        .iter()
                        .find(|appearance| appearance.player == player)
                        .map(|appearance| appearance.minutes)
                };
                assert_eq!(minutes(off), Some(60));
                assert_eq!(minutes(on), Some(30));
            }
        }
        assert!(
            executed >= 95,
            "order executed in {executed} of 100 matches"
        );
    }

    #[test]
    fn order_respects_the_score_condition() {
        let base = team(1_000, 75, Formation::F442, Tactic::Equilibrado);
        let swap = Swap {
            off: base.starters()[9].id,
            on: base.bench()[6].id,
        };
        let order = |when| SubstitutionOrder {
            minute: 1,
            when,
            swap: Some(swap),
            tactic: None,
        };
        let winning = base
            .clone()
            .with_orders(vec![order(ScoreCondition::Winning)])
            .expect("valid order");
        let drawing = base
            .with_orders(vec![order(ScoreCondition::Drawing)])
            .expect("valid order");
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);

        let executed = |sheet: &TeamSheet| {
            (0..100)
                .filter(|seed| {
                    substitutions(
                        &play(sheet, &away, *seed),
                        Side::Home,
                        SubstitutionReason::Order,
                    ) == 1
                })
                .count()
        };
        assert_eq!(executed(&winning), 0);
        assert!(executed(&drawing) >= 95);
    }

    #[test]
    fn order_can_change_the_tactic() {
        let home = team(1_000, 75, Formation::F442, Tactic::Retranca)
            .with_orders(vec![SubstitutionOrder {
                minute: 46,
                when: ScoreCondition::Any,
                swap: None,
                tactic: Some(Tactic::AtaqueTotal),
            }])
            .expect("valid order");
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        for seed in 0..20 {
            let report = play(&home, &away, seed);
            assert!(report.events.contains(&MatchEvent::TacticChange {
                minute: 46,
                side: Side::Home,
                tactic: Tactic::AtaqueTotal,
            }));
        }
    }

    #[test]
    fn tired_players_are_replaced_for_fatigue() {
        let home = tired_team(1_000, 75, 55, Formation::F442, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        let with_fatigue_changes = (0..100)
            .filter(|seed| {
                substitutions(
                    &play(&home, &away, *seed),
                    Side::Home,
                    SubstitutionReason::Fatigue,
                ) > 0
            })
            .count();
        assert!(with_fatigue_changes >= 95, "{with_fatigue_changes} of 100");
    }

    #[test]
    fn fresh_players_are_not_replaced_for_fatigue() {
        let home = team(1_000, 75, Formation::F442, Tactic::PressaoAlta);
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        for seed in 0..100 {
            let report = play(&home, &away, seed);
            assert_eq!(
                substitutions(&report, Side::Home, SubstitutionReason::Fatigue),
                0
            );
        }
    }

    #[test]
    fn league_matches_never_go_to_penalties() {
        let home = team(1_000, 75, Formation::F442, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        for seed in 0..200 {
            assert_eq!(play(&home, &away, seed).shootout, None);
        }
    }

    #[test]
    fn knockout_matches_always_have_a_winner() {
        let home = team(1_000, 75, Formation::F442, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F442, Tactic::Equilibrado);
        let mut shootouts = 0;
        for seed in 0..500 {
            let report = simulate_knockout(&home, &away, &mut ChaCha8Rng::seed_from_u64(seed));
            assert!(report.winner().is_some());
            let drawn = report.home.goals == report.away.goals;
            assert_eq!(report.shootout.is_some(), drawn);
            let Some(shootout) = report.shootout else {
                continue;
            };
            shootouts += 1;
            let scored = |side| {
                shootout
                    .kicks
                    .iter()
                    .filter(|kick| kick.side == side && kick.scored)
                    .count()
            };
            assert_eq!(scored(Side::Home), usize::from(shootout.home));
            assert_eq!(scored(Side::Away), usize::from(shootout.away));
            assert_ne!(shootout.home, shootout.away);
            let kicks = |side| {
                shootout
                    .kicks
                    .iter()
                    .filter(|kick| kick.side == side)
                    .count()
            };
            assert!(kicks(Side::Home) >= 3 && kicks(Side::Away) >= 3);
            assert!(kicks(Side::Home).abs_diff(kicks(Side::Away)) <= 1);
        }
        assert!(shootouts > 50, "{shootouts} shootouts in 500 matches");
    }

    #[test]
    fn better_finishers_win_more_shootouts() {
        let sharp = team(1_000, 85, Formation::F442, Tactic::Retranca);
        let blunt = team(2_000, 60, Formation::F442, Tactic::Retranca);
        let (mut sharp_wins, mut blunt_wins) = (0, 0);
        for seed in 0..3_000 {
            let report = simulate_knockout(&blunt, &sharp, &mut ChaCha8Rng::seed_from_u64(seed));
            match report.shootout.map(|shootout| shootout.winner) {
                Some(Side::Away) => sharp_wins += 1,
                Some(Side::Home) => blunt_wins += 1,
                None => {}
            }
        }
        assert!(
            sharp_wins > blunt_wins,
            "sharp {sharp_wins} blunt {blunt_wins}"
        );
    }

    #[test]
    fn substitutions_never_exceed_the_limit() {
        let home = tired_team(1_000, 75, 30, Formation::F442, Tactic::PressaoAlta);
        let away = tired_team(2_000, 75, 30, Formation::F433, Tactic::PressaoAlta);
        for seed in 0..300 {
            let report = play(&home, &away, seed);
            for side in [Side::Home, Side::Away] {
                assert!(all_substitutions(&report, side) <= usize::from(MAX_SUBSTITUTIONS));
            }
        }
    }
}
