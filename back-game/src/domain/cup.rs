use super::engine::Side;

pub const CUP_CLUBS: usize = 8;
pub const CUP_STAGES: usize = 3;
const BRACKET: [usize; CUP_CLUBS] = [0, 7, 3, 4, 1, 6, 2, 5];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CupStage {
    QuarterFinal,
    SemiFinal,
    Final,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tie<T> {
    pub home: T,
    pub away: T,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CupError {
    #[error("the cup already has a champion")]
    Finished,
    #[error("the round has {expected} ties and {got} results were given")]
    WrongResultCount { expected: usize, got: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seeded<T> {
    seed: usize,
    club: T,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cup<T> {
    alive: Vec<Seeded<T>>,
    runner_up: Option<T>,
}

impl<T: Copy> Cup<T> {
    #[must_use]
    pub fn new(standings: [T; CUP_CLUBS]) -> Self {
        let alive = BRACKET
            .into_iter()
            .filter_map(|seed| standings.get(seed).map(|club| Seeded { seed, club: *club }))
            .collect();
        Self {
            alive,
            runner_up: None,
        }
    }

    #[must_use]
    pub const fn stage(&self) -> Option<CupStage> {
        match self.alive.len() {
            8 => Some(CupStage::QuarterFinal),
            4 => Some(CupStage::SemiFinal),
            2 => Some(CupStage::Final),
            _ => None,
        }
    }

    #[must_use]
    pub fn ties(&self) -> Vec<Tie<T>> {
        if self.stage().is_none() {
            return Vec::new();
        }
        pairs(&self.alive)
            .map(|(home, away)| Tie {
                home: home.club,
                away: away.club,
            })
            .collect()
    }

    pub fn advance(&mut self, winners: &[Side]) -> Result<(), CupError> {
        let Some(stage) = self.stage() else {
            return Err(CupError::Finished);
        };
        let expected = self.alive.len() / 2;
        if winners.len() != expected {
            return Err(CupError::WrongResultCount {
                expected,
                got: winners.len(),
            });
        }

        let mut next = Vec::with_capacity(expected);
        for ((home, away), winner) in pairs(&self.alive).zip(winners) {
            let (through, out) = match winner {
                Side::Home => (home, away),
                Side::Away => (away, home),
            };
            if stage == CupStage::Final {
                self.runner_up = Some(out.club);
            }
            next.push(through);
        }
        self.alive = next;
        Ok(())
    }

    #[must_use]
    pub fn champion(&self) -> Option<T> {
        match self.alive.as_slice() {
            [winner] => Some(winner.club),
            _ => None,
        }
    }

    #[must_use]
    pub const fn runner_up(&self) -> Option<T> {
        self.runner_up
    }
}

fn pairs<T: Copy>(alive: &[Seeded<T>]) -> impl Iterator<Item = (Seeded<T>, Seeded<T>)> + '_ {
    let (pairs, _) = alive.as_chunks::<2>();
    pairs.iter().map(|[first, second]| {
        if second.seed < first.seed {
            (*second, *first)
        } else {
            (*first, *second)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{Cup, CupError, CupStage, Tie};
    use crate::domain::engine::Side;

    fn cup() -> Cup<char> {
        Cup::new(['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H'])
    }

    fn tie(home: char, away: char) -> Tie<char> {
        Tie { home, away }
    }

    #[test]
    fn quarter_finals_pair_first_with_eighth_and_so_on() {
        let cup = cup();
        assert_eq!(cup.stage(), Some(CupStage::QuarterFinal));
        assert_eq!(
            cup.ties(),
            vec![tie('A', 'H'), tie('D', 'E'), tie('B', 'G'), tie('C', 'F')]
        );
    }

    #[test]
    fn semi_finals_cross_the_bracket_and_the_better_seed_plays_at_home() {
        let mut cup = cup();
        cup.advance(&[Side::Away, Side::Home, Side::Home, Side::Away])
            .expect("four results");
        assert_eq!(cup.stage(), Some(CupStage::SemiFinal));
        assert_eq!(cup.ties(), vec![tie('D', 'H'), tie('B', 'F')]);
    }

    #[test]
    fn the_final_names_a_champion_and_a_runner_up() {
        let mut cup = cup();
        cup.advance(&[Side::Home; 4]).expect("four results");
        cup.advance(&[Side::Home, Side::Away]).expect("two results");
        assert_eq!(cup.stage(), Some(CupStage::Final));
        assert_eq!(cup.ties(), vec![tie('A', 'C')]);
        cup.advance(&[Side::Away]).expect("one result");
        assert_eq!(cup.stage(), None);
        assert_eq!(cup.champion(), Some('C'));
        assert_eq!(cup.runner_up(), Some('A'));
        assert_eq!(cup.ties(), Vec::new());
    }

    #[test]
    fn results_must_match_the_ties() {
        let mut cup = cup();
        assert_eq!(
            cup.advance(&[Side::Home; 3]),
            Err(CupError::WrongResultCount {
                expected: 4,
                got: 3
            })
        );
        cup.advance(&[Side::Home; 4]).expect("four results");
        cup.advance(&[Side::Home; 2]).expect("two results");
        cup.advance(&[Side::Home]).expect("one result");
        assert_eq!(cup.advance(&[Side::Home]), Err(CupError::Finished));
    }
}
