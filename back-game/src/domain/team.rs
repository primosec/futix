use super::{
    condition::Condition,
    formation::Formation,
    player::{Player, PlayerId},
    tactic::Tactic,
};

pub const MAX_BENCH: usize = 7;
pub const MAX_SUBSTITUTIONS: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadPlayer {
    pub id: PlayerId,
    pub player: Player,
    pub condition: Condition,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TeamSheetError {
    #[error("the bench has {0} players and the maximum is {MAX_BENCH}")]
    BenchTooLarge(usize),
    #[error("player {0} appears more than once")]
    DuplicatePlayer(PlayerId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSheet {
    formation: Formation,
    tactic: Tactic,
    starters: [SquadPlayer; 11],
    bench: Vec<SquadPlayer>,
}

impl TeamSheet {
    pub fn new(
        formation: Formation,
        tactic: Tactic,
        starters: [SquadPlayer; 11],
        bench: Vec<SquadPlayer>,
    ) -> Result<Self, TeamSheetError> {
        if bench.len() > MAX_BENCH {
            return Err(TeamSheetError::BenchTooLarge(bench.len()));
        }

        let mut seen: Vec<PlayerId> = Vec::with_capacity(starters.len() + bench.len());
        for player in starters.iter().chain(&bench) {
            if seen.contains(&player.id) {
                return Err(TeamSheetError::DuplicatePlayer(player.id));
            }
            seen.push(player.id);
        }

        Ok(Self {
            formation,
            tactic,
            starters,
            bench,
        })
    }

    #[must_use]
    pub const fn formation(&self) -> Formation {
        self.formation
    }

    #[must_use]
    pub const fn tactic(&self) -> Tactic {
        self.tactic
    }

    #[must_use]
    pub const fn starters(&self) -> &[SquadPlayer; 11] {
        &self.starters
    }

    #[must_use]
    pub fn bench(&self) -> &[SquadPlayer] {
        &self.bench
    }
}
