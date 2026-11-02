mod sectors;

use rand::{Rng, RngExt};

use self::sectors::{REFERENCE_DANGER_RATIO, SectorNotes};
use super::{
    injury::{InjurySeverity, injury_chance},
    player::PlayerId,
    position::Position,
    rating::Rating,
    team::{MAX_SUBSTITUTIONS, SquadPlayer, TeamSheet},
};

const MATCH_MINUTES: u8 = 90;
const MIN_CHANCES: u8 = 20;
const MAX_CHANCES: u8 = 28;
const CHANCE_SHARE_EXPONENT: f64 = 1.5;
const DUEL_EXPONENT: f64 = 2.0;
const BASE_ON_TARGET: f64 = 0.43;
const BASE_GOAL: f64 = 0.34;
const GOAL_SKILL_EXPONENT: f64 = 1.2;
const MIN_PROBABILITY: f64 = 0.03;
const MAX_PROBABILITY: f64 = 0.90;
const ASSIST_PROBABILITY: f64 = 0.7;
const EVEN_DUEL: f64 = 0.5;
const UNMARKED_DEFENSE: f64 = 1.0;
const EMPTY_GOAL: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Home,
    Away,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Moment {
    Injury { side: Side, slot: usize },
    Chance,
}

#[derive(Debug, Clone, Copy)]
struct OnPitch<'a> {
    slot: Position,
    player: &'a SquadPlayer,
    entered_at: u8,
}

struct SideState<'a> {
    side: Side,
    sheet: &'a TeamSheet,
    pitch: Vec<Option<OnPitch<'a>>>,
    bench: Vec<&'a SquadPlayer>,
    substitutions: u8,
    stats: TeamStats,
    appearances: Vec<Appearance>,
}

impl<'a> SideState<'a> {
    fn new(side: Side, sheet: &'a TeamSheet) -> Self {
        let pitch = sheet
            .formation()
            .slots()
            .into_iter()
            .zip(sheet.starters())
            .map(|(slot, player)| {
                Some(OnPitch {
                    slot,
                    player,
                    entered_at: 0,
                })
            })
            .collect();

        Self {
            side,
            sheet,
            pitch,
            bench: sheet.bench().iter().collect(),
            substitutions: 0,
            stats: TeamStats::default(),
            appearances: Vec::new(),
        }
    }

    fn on_pitch(&self) -> impl Iterator<Item = OnPitch<'a>> + '_ {
        self.pitch.iter().flatten().copied()
    }

    fn sector_notes(&self, rival: &SideState<'_>) -> SectorNotes {
        sectors::notes(
            self.on_pitch()
                .map(|on| (on.slot, f64::from(effective_overall(on.player, on.slot)))),
            self.sheet.tactic(),
            rival.sheet.tactic(),
        )
    }

    fn goalkeeping(&self) -> f64 {
        self.on_pitch()
            .find(|on| on.slot == Position::Gol)
            .map_or(EMPTY_GOAL, |on| {
                effective(on.player.player.attributes().goleiro, on.player, on.slot)
            })
    }

    fn finish(mut self) -> (TeamStats, Vec<Appearance>) {
        let remaining: Vec<Appearance> = self
            .on_pitch()
            .map(|on| Appearance {
                player: on.player.id,
                side: self.side,
                position: on.slot,
                minutes: MATCH_MINUTES.saturating_sub(on.entered_at),
            })
            .collect();
        self.appearances.extend(remaining);
        (self.stats, self.appearances)
    }
}

pub fn simulate(home: &TeamSheet, away: &TeamSheet, rng: &mut impl Rng) -> MatchReport {
    let mut sides = [
        SideState::new(Side::Home, home),
        SideState::new(Side::Away, away),
    ];
    let mut events = Vec::new();
    let mut possession_total = 0.0;
    let mut possession_samples = 0_u32;

    for (minute, moment) in timeline(&sides, rng) {
        match moment {
            Moment::Injury { side, slot } => {
                let [home_state, away_state] = &mut sides;
                let state = match side {
                    Side::Home => home_state,
                    Side::Away => away_state,
                };
                injure(state, slot, minute, rng, &mut events);
            }
            Moment::Chance => {
                let [home_state, away_state] = &mut sides;
                let home_notes = home_state.sector_notes(away_state);
                let away_notes = away_state.sector_notes(home_state);
                possession_total += duel(home_notes.midfield, away_notes.midfield, 1.0);
                possession_samples += 1;

                let home_attacks = rng.random::<f64>()
                    < duel(
                        home_notes.midfield,
                        away_notes.midfield,
                        CHANCE_SHARE_EXPONENT,
                    );
                if home_attacks {
                    let threat = danger(&home_notes, &away_notes);
                    resolve_chance(home_state, away_state, threat, minute, rng, &mut events);
                } else {
                    let threat = danger(&away_notes, &home_notes);
                    resolve_chance(away_state, home_state, threat, minute, rng, &mut events);
                }
            }
        }
    }

    let home_possession = if possession_samples == 0 {
        EVEN_DUEL
    } else {
        possession_total / f64::from(possession_samples)
    };

    let [home_team, away_team] = sides;
    let (mut home_stats, mut appearances) = home_team.finish();
    let (mut away_stats, away_appearances) = away_team.finish();
    appearances.extend(away_appearances);
    home_stats.possession_percent = percent(home_possession);
    away_stats.possession_percent = 100 - home_stats.possession_percent;

    MatchReport {
        home: home_stats,
        away: away_stats,
        events,
        appearances,
    }
}

fn timeline(sides: &[SideState<'_>; 2], rng: &mut impl Rng) -> Vec<(u8, Moment)> {
    let mut moments = Vec::new();

    for state in sides {
        for (slot, on) in state.pitch.iter().enumerate() {
            if let Some(on) = on
                && rng.random::<f64>() < injury_chance(on.player.condition)
            {
                let minute = rng.random_range(1..MATCH_MINUTES);
                moments.push((
                    minute,
                    Moment::Injury {
                        side: state.side,
                        slot,
                    },
                ));
            }
        }
    }

    let chances = rng.random_range(MIN_CHANCES..=MAX_CHANCES);
    for _ in 0..chances {
        moments.push((rng.random_range(1..=MATCH_MINUTES), Moment::Chance));
    }

    moments.sort_unstable();
    moments
}

fn resolve_chance(
    attacking: &mut SideState<'_>,
    defending: &SideState<'_>,
    danger: f64,
    minute: u8,
    rng: &mut impl Rng,
    events: &mut Vec<MatchEvent>,
) {
    let shooters: Vec<(OnPitch<'_>, f64)> = attacking
        .on_pitch()
        .map(|on| {
            let finishing = effective(
                on.player.player.attributes().finalizacao,
                on.player,
                on.slot,
            );
            (on, shooter_weight(on.slot) * finishing)
        })
        .collect();
    let Some(shooter) = pick_weighted(&shooters, rng) else {
        return;
    };

    let defenders: Vec<(OnPitch<'_>, f64)> = defending
        .on_pitch()
        .map(|on| (on, defender_weight(on.slot)))
        .collect();
    let marking = pick_weighted(&defenders, rng).map_or(UNMARKED_DEFENSE, |defender| {
        effective(
            defender.player.player.attributes().defesa,
            defender.player,
            defender.slot,
        )
    });

    let finishing = effective(
        shooter.player.player.attributes().finalizacao,
        shooter.player,
        shooter.slot,
    );
    attacking.stats.chances = attacking.stats.chances.saturating_add(1);

    let on_target =
        probability(BASE_ON_TARGET * danger * duel(finishing, marking, DUEL_EXPONENT) / EVEN_DUEL);
    if rng.random::<f64>() >= on_target {
        return;
    }
    attacking.stats.shots_on_target = attacking.stats.shots_on_target.saturating_add(1);

    let beats_keeper = duel(finishing, defending.goalkeeping(), DUEL_EXPONENT) / EVEN_DUEL;
    let goal = probability(BASE_GOAL * beats_keeper.powf(GOAL_SKILL_EXPONENT));
    if rng.random::<f64>() >= goal {
        return;
    }
    attacking.stats.goals = attacking.stats.goals.saturating_add(1);

    let assist = if rng.random::<f64>() < ASSIST_PROBABILITY {
        let passers: Vec<(OnPitch<'_>, f64)> = attacking
            .on_pitch()
            .filter(|on| on.player.id != shooter.player.id)
            .map(|on| {
                let passing = effective(on.player.player.attributes().passe, on.player, on.slot);
                (on, passer_weight(on.slot) * passing)
            })
            .collect();
        pick_weighted(&passers, rng).map(|passer| passer.player.id)
    } else {
        None
    };

    events.push(MatchEvent::Goal {
        minute,
        side: attacking.side,
        scorer: shooter.player.id,
        assist,
    });
}

fn injure(
    state: &mut SideState<'_>,
    slot: usize,
    minute: u8,
    rng: &mut impl Rng,
    events: &mut Vec<MatchEvent>,
) {
    let Some(injured) = state.pitch.get_mut(slot).and_then(Option::take) else {
        return;
    };

    let severity = InjurySeverity::roll(rng);
    events.push(MatchEvent::Injury {
        minute,
        side: state.side,
        player: injured.player.id,
        matches_out: severity.matches_out(rng),
    });
    state.appearances.push(Appearance {
        player: injured.player.id,
        side: state.side,
        position: injured.slot,
        minutes: minute.saturating_sub(injured.entered_at),
    });

    if state.substitutions >= MAX_SUBSTITUTIONS {
        return;
    }
    let Some(index) = best_replacement(&state.bench, injured.slot) else {
        return;
    };
    let replacement = state.bench.remove(index);
    if let Some(place) = state.pitch.get_mut(slot) {
        *place = Some(OnPitch {
            slot: injured.slot,
            player: replacement,
            entered_at: minute,
        });
    }
    state.substitutions += 1;
    events.push(MatchEvent::Substitution {
        minute,
        side: state.side,
        off: injured.player.id,
        on: replacement.id,
    });
}

fn best_replacement(bench: &[&SquadPlayer], slot: Position) -> Option<usize> {
    bench
        .iter()
        .enumerate()
        .max_by_key(|(_, player)| effective_overall(player, slot))
        .map(|(index, _)| index)
}

fn effective_overall(player: &SquadPlayer, slot: Position) -> u8 {
    player
        .player
        .overall_at(slot)
        .value()
        .saturating_sub(player.condition.overall_penalty())
        .max(Rating::MIN)
}

fn effective(rating: Rating, player: &SquadPlayer, slot: Position) -> f64 {
    let base = rating.value();
    let positioned = if player.player.positions().contains(slot) {
        base
    } else {
        base / 2
    };
    f64::from(
        positioned
            .saturating_sub(player.condition.overall_penalty())
            .max(Rating::MIN),
    )
}

fn danger(attacking: &SectorNotes, defending: &SectorNotes) -> f64 {
    if defending.defense <= 0.0 {
        return MAX_PROBABILITY / BASE_ON_TARGET;
    }
    attacking.attack / defending.defense / REFERENCE_DANGER_RATIO
}

fn duel(own: f64, rival: f64, exponent: f64) -> f64 {
    let own = own.max(0.0).powf(exponent);
    let rival = rival.max(0.0).powf(exponent);
    if own + rival <= 0.0 {
        EVEN_DUEL
    } else {
        own / (own + rival)
    }
}

fn probability(value: f64) -> f64 {
    if value.is_nan() {
        MIN_PROBABILITY
    } else {
        value.clamp(MIN_PROBABILITY, MAX_PROBABILITY)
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
        50
    } else {
        value.clamp(0.0, 100.0) as u8
    }
}

fn pick_weighted<T: Copy>(items: &[(T, f64)], rng: &mut impl Rng) -> Option<T> {
    let total: f64 = items.iter().map(|(_, weight)| weight.max(0.0)).sum();
    if total <= 0.0 {
        return None;
    }
    let mut target = rng.random::<f64>() * total;
    for (item, weight) in items {
        let weight = weight.max(0.0);
        if target < weight {
            return Some(*item);
        }
        target -= weight;
    }
    items
        .iter()
        .rev()
        .find(|(_, weight)| *weight > 0.0)
        .map(|(item, _)| *item)
}

const fn shooter_weight(position: Position) -> f64 {
    match position {
        Position::Gol => 0.0,
        Position::Zag | Position::Ld | Position::Le | Position::Vol => 1.0,
        Position::Mc => 2.0,
        Position::Md | Position::Me => 3.0,
        Position::Mei | Position::Pd | Position::Pe => 6.0,
        Position::Ata => 10.0,
    }
}

const fn defender_weight(position: Position) -> f64 {
    match position {
        Position::Gol => 0.0,
        Position::Zag => 10.0,
        Position::Vol => 6.0,
        Position::Ld | Position::Le => 5.0,
        Position::Mc => 3.0,
        Position::Md | Position::Me => 2.0,
        Position::Mei | Position::Pd | Position::Pe => 1.0,
        Position::Ata => 0.5,
    }
}

const fn passer_weight(position: Position) -> f64 {
    match position {
        Position::Gol => 0.2,
        Position::Zag => 0.5,
        Position::Vol => 1.5,
        Position::Ld | Position::Le => 2.0,
        Position::Ata => 3.0,
        Position::Mc | Position::Md | Position::Me => 4.0,
        Position::Pd | Position::Pe => 5.0,
        Position::Mei => 6.0,
    }
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};
    use uuid::Uuid;

    use super::{MatchEvent, MatchReport, Side, simulate};
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        formation::Formation,
        player::{Player, PlayerId, Positions},
        position::Position,
        rating::Rating,
        tactic::Tactic,
        team::{SquadPlayer, TeamSheet},
    };

    fn squad_player(id: u128, position: Position, value: u8) -> SquadPlayer {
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
            id: PlayerId::new(Uuid::from_u128(id)),
            player: Player::new("Jogador", Positions::new(position, []), attributes, 25)
                .expect("valid player"),
            condition: Condition::FULL,
        }
    }

    const BENCH_POSITIONS: [Position; 7] = [
        Position::Gol,
        Position::Zag,
        Position::Ld,
        Position::Mc,
        Position::Md,
        Position::Pd,
        Position::Ata,
    ];

    fn team(first_id: u128, value: u8, formation: Formation, tactic: Tactic) -> TeamSheet {
        let mut next_id = first_id;
        let mut make = |slot| {
            next_id += 1;
            squad_player(next_id, slot, value)
        };
        let starters = formation.slots().map(&mut make);
        let bench = BENCH_POSITIONS.into_iter().map(&mut make).collect();
        TeamSheet::new(formation, tactic, starters, bench).expect("valid team sheet")
    }

    fn play(home: &TeamSheet, away: &TeamSheet, seed: u64) -> MatchReport {
        simulate(home, away, &mut ChaCha8Rng::seed_from_u64(seed))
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
                let report = play(&strong, &weak, *seed);
                report.home.goals > report.away.goals
            })
            .count();
        assert!(wins > 650, "strong team won {wins} of 1000");
    }

    #[test]
    fn winning_tactic_tilts_an_even_matchup() {
        let winner = team(1_000, 75, Formation::F442, Tactic::Retranca);
        let loser = team(2_000, 75, Formation::F442, Tactic::PosseDeBola);
        let (mut wins, mut losses) = (0, 0);
        for seed in 0..2_000 {
            let report = play(&winner, &loser, seed);
            if report.home.goals > report.away.goals {
                wins += 1;
            } else if report.home.goals < report.away.goals {
                losses += 1;
            }
        }
        assert!(wins > losses, "wins {wins} losses {losses}");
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
            MatchEvent::Substitution { minute: sub_minute, side: sub_side, off, .. }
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
        let home = team(1_000, 75, Formation::F433, Tactic::Equilibrado);
        let away = team(2_000, 75, Formation::F352, Tactic::PressaoAlta);
        for seed in 0..200 {
            let report = play(&home, &away, seed);
            let substitutions = report
                .events
                .iter()
                .filter(|event| matches!(event, MatchEvent::Substitution { .. }))
                .count();
            assert_eq!(report.appearances.len(), 22 + substitutions);
            assert!(
                report
                    .appearances
                    .iter()
                    .all(|appearance| appearance.minutes <= 90)
            );
        }
    }
}
