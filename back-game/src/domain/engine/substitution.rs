use rand::Rng;

use super::{
    Live, MatchEvent, SubstitutionReason,
    state::{OnPitch, SideState},
};
use crate::domain::{
    injury::InjurySeverity, player::PlayerId, position::Position, team::MAX_SUBSTITUTIONS,
};

#[derive(Debug, Clone, Copy)]
struct Change<'a> {
    slot_index: usize,
    outgoing: OnPitch<'a>,
    bench_index: usize,
    minute: u8,
    reason: SubstitutionReason,
}

pub(super) fn injure(
    state: &mut SideState<'_>,
    player: PlayerId,
    minute: u8,
    live: &mut Live,
    rng: &mut impl Rng,
) {
    let Some(slot_index) = state.slot_of(player) else {
        return;
    };
    let Some(injured) = state.leave(slot_index, minute) else {
        return;
    };

    let severity = InjurySeverity::roll(rng);
    live.events.push(MatchEvent::Injury {
        minute,
        side: state.side,
        player,
        matches_out: severity.matches_out(rng),
    });

    if state.substitutions >= MAX_SUBSTITUTIONS {
        return;
    }
    let Some(bench_index) = best_replacement(state, injured.slot, minute) else {
        return;
    };
    bring_on(
        state,
        Change {
            slot_index,
            outgoing: injured,
            bench_index,
            minute,
            reason: SubstitutionReason::Injury,
        },
        live,
        rng,
    );
}

pub(super) fn execute_order(
    state: &mut SideState<'_>,
    rival_goals: u8,
    index: usize,
    minute: u8,
    live: &mut Live,
    rng: &mut impl Rng,
) {
    let Some(order) = state.sheet.orders().get(index).copied() else {
        return;
    };
    if !order.when.holds(state.stats.goals, rival_goals) {
        return;
    }

    if let Some(tactic) = order.tactic
        && tactic != state.tactic
    {
        state.tactic = tactic;
        live.events.push(MatchEvent::TacticChange {
            minute,
            side: state.side,
            tactic,
        });
    }

    let Some(swap) = order.swap else {
        return;
    };
    if state.substitutions >= MAX_SUBSTITUTIONS {
        return;
    }
    let Some(slot_index) = state.slot_of(swap.off) else {
        return;
    };
    let Some(bench_index) = state.bench.iter().position(|player| player.id == swap.on) else {
        return;
    };
    let Some(outgoing) = state.leave(slot_index, minute) else {
        return;
    };
    bring_on(
        state,
        Change {
            slot_index,
            outgoing,
            bench_index,
            minute,
            reason: SubstitutionReason::Order,
        },
        live,
        rng,
    );
}

pub(super) fn replace_tired(
    state: &mut SideState<'_>,
    minute: u8,
    live: &mut Live,
    rng: &mut impl Rng,
) {
    let threshold = f64::from(state.sheet.fatigue_threshold());
    let mut tired: Vec<(usize, f64)> = state
        .pitch
        .iter()
        .enumerate()
        .filter_map(|(index, on)| on.map(|on| (index, on.stamina(minute, state.tactic))))
        .filter(|(_, stamina)| *stamina < threshold)
        .collect();
    tired.sort_by(|left, right| left.1.total_cmp(&right.1));

    for (slot_index, _) in tired {
        if state.substitutions >= MAX_SUBSTITUTIONS {
            break;
        }
        let Some(slot) = state
            .pitch
            .get(slot_index)
            .copied()
            .flatten()
            .map(|on| on.slot)
        else {
            continue;
        };
        let Some(bench_index) = best_replacement(state, slot, minute) else {
            continue;
        };
        let rested = state
            .bench
            .get(bench_index)
            .is_some_and(|player| f64::from(player.condition.value()) >= threshold);
        if !rested {
            continue;
        }
        let Some(outgoing) = state.leave(slot_index, minute) else {
            continue;
        };
        bring_on(
            state,
            Change {
                slot_index,
                outgoing,
                bench_index,
                minute,
                reason: SubstitutionReason::Fatigue,
            },
            live,
            rng,
        );
    }
}

fn best_replacement(state: &SideState<'_>, slot: Position, minute: u8) -> Option<usize> {
    state
        .bench
        .iter()
        .enumerate()
        .map(|(index, player)| {
            let candidate = OnPitch {
                slot,
                player,
                entered_at: minute,
            };
            (index, candidate.effective_overall(minute, state.tactic))
        })
        .max_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(index, _)| index)
}

fn bring_on<'a>(
    state: &mut SideState<'a>,
    change: Change<'a>,
    live: &mut Live,
    rng: &mut impl Rng,
) {
    if change.bench_index >= state.bench.len() {
        return;
    }
    let incoming = state.bench.remove(change.bench_index);
    if let Some(place) = state.pitch.get_mut(change.slot_index) {
        *place = Some(OnPitch {
            slot: change.outgoing.slot,
            player: incoming,
            entered_at: change.minute,
        });
    }
    state.substitutions += 1;
    live.events.push(MatchEvent::Substitution {
        minute: change.minute,
        side: state.side,
        off: change.outgoing.player.id,
        on: incoming.id,
        reason: change.reason,
    });
    live.schedule_injury(state.side, incoming, change.minute, rng);
}
