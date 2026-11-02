use std::{
    cmp::{Ordering, Reverse},
    ops::AddAssign,
};

pub const WIN_POINTS: u32 = 3;
pub const DRAW_POINTS: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Standing {
    pub won: u32,
    pub drawn: u32,
    pub lost: u32,
    pub goals_for: u32,
    pub goals_against: u32,
}

impl Standing {
    #[must_use]
    pub const fn points(&self) -> u32 {
        self.won * WIN_POINTS + self.drawn * DRAW_POINTS
    }

    #[must_use]
    pub const fn played(&self) -> u32 {
        self.won + self.drawn + self.lost
    }

    #[must_use]
    pub fn goal_difference(&self) -> i64 {
        i64::from(self.goals_for) - i64::from(self.goals_against)
    }

    pub fn record(&mut self, scored: u8, conceded: u8) {
        self.goals_for += u32::from(scored);
        self.goals_against += u32::from(conceded);
        match scored.cmp(&conceded) {
            Ordering::Greater => self.won += 1,
            Ordering::Equal => self.drawn += 1,
            Ordering::Less => self.lost += 1,
        }
    }
}

impl AddAssign for Standing {
    fn add_assign(&mut self, other: Self) {
        self.won += other.won;
        self.drawn += other.drawn;
        self.lost += other.lost;
        self.goals_for += other.goals_for;
        self.goals_against += other.goals_against;
    }
}

#[must_use]
pub fn ranking(table: &[Standing]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..table.len()).collect();
    order.sort_by_key(|index| {
        let standing = table.get(*index).copied().unwrap_or_default();
        (
            Reverse(standing.points()),
            Reverse(standing.won),
            Reverse(standing.goal_difference()),
            Reverse(standing.goals_for),
            *index,
        )
    });
    order
}

#[cfg(test)]
mod tests {
    use super::{Standing, ranking};

    fn standing(won: u32, drawn: u32, lost: u32, goals_for: u32, goals_against: u32) -> Standing {
        Standing {
            won,
            drawn,
            lost,
            goals_for,
            goals_against,
        }
    }

    #[test]
    fn records_results_and_points() {
        let mut row = Standing::default();
        row.record(2, 1);
        row.record(0, 0);
        row.record(1, 3);
        assert_eq!(row, standing(1, 1, 1, 3, 4));
        assert_eq!(row.points(), 4);
        assert_eq!(row.played(), 3);
        assert_eq!(row.goal_difference(), -1);
    }

    #[test]
    fn ties_break_by_wins_then_goal_difference_then_goals_scored() {
        let table = [
            standing(10, 4, 5, 30, 20),
            standing(11, 1, 7, 30, 25),
            standing(11, 1, 7, 31, 25),
            standing(11, 1, 7, 40, 34),
            standing(12, 1, 6, 20, 30),
        ];
        assert_eq!(ranking(&table), vec![4, 3, 2, 1, 0]);
    }

    #[test]
    fn identical_records_keep_their_order() {
        let table = [standing(5, 5, 5, 20, 20); 3];
        assert_eq!(ranking(&table), vec![0, 1, 2]);
    }

    #[test]
    fn adding_standings_sums_every_column() {
        let mut total = standing(1, 2, 3, 4, 5);
        total += standing(10, 20, 30, 40, 50);
        assert_eq!(total, standing(11, 22, 33, 44, 55));
    }
}
