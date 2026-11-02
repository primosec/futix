use std::{
    cmp::{Ordering, Reverse},
    collections::BTreeMap,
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

type SortKey = (Reverse<u32>, Reverse<u32>, Reverse<i64>, Reverse<u32>);

fn sort_key(standing: Standing) -> SortKey {
    (
        Reverse(standing.points()),
        Reverse(standing.won),
        Reverse(standing.goal_difference()),
        Reverse(standing.goals_for),
    )
}

#[must_use]
pub fn ranking(table: &[Standing]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..table.len()).collect();
    order.sort_by_key(|index| {
        (
            sort_key(table.get(*index).copied().unwrap_or_default()),
            *index,
        )
    });
    order
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    rows: Vec<Standing>,
    draw_places: Vec<usize>,
    head_to_head: BTreeMap<(usize, usize), u32>,
}

impl Table {
    #[must_use]
    pub fn new(draw_places: Vec<usize>) -> Self {
        Self {
            rows: vec![Standing::default(); draw_places.len()],
            draw_places,
            head_to_head: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn rows(&self) -> &[Standing] {
        &self.rows
    }

    pub fn record(&mut self, home: usize, away: usize, home_goals: u8, away_goals: u8) {
        for (club, rival, scored, conceded) in [
            (home, away, home_goals, away_goals),
            (away, home, away_goals, home_goals),
        ] {
            if let Some(row) = self.rows.get_mut(club) {
                row.record(scored, conceded);
            }
            *self.head_to_head.entry((club, rival)).or_default() += match scored.cmp(&conceded) {
                Ordering::Greater => WIN_POINTS,
                Ordering::Equal => DRAW_POINTS,
                Ordering::Less => 0,
            };
        }
    }

    #[must_use]
    pub fn ranking(&self) -> Vec<usize> {
        let key = |club: usize| sort_key(self.rows.get(club).copied().unwrap_or_default());
        let draw = |club: usize| self.draw_places.get(club).copied().unwrap_or(club);
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        order.sort_by_key(|club| (key(*club), draw(*club)));
        for group in order.chunk_by_mut(|first, second| key(*first) == key(*second)) {
            if let &mut [first, second] = group
                && self.points_against(second, first) > self.points_against(first, second)
            {
                group.swap(0, 1);
            }
        }
        order
    }

    fn points_against(&self, club: usize, rival: usize) -> u32 {
        self.head_to_head
            .get(&(club, rival))
            .copied()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::{Standing, Table, ranking};

    #[test]
    fn head_to_head_decides_before_the_draw() {
        let mut table = Table::new(vec![0, 1, 2, 3]);
        table.record(1, 0, 1, 0);
        table.record(0, 2, 1, 0);
        table.record(1, 3, 0, 1);
        table.record(0, 3, 0, 0);
        table.record(1, 2, 0, 0);
        assert_eq!(table.rows()[0], standing(1, 1, 1, 1, 1));
        assert_eq!(table.rows()[1], table.rows()[0]);
        assert_eq!(table.ranking(), vec![3, 1, 0, 2]);
    }

    #[test]
    fn a_level_head_to_head_goes_to_the_draw() {
        let mut table = Table::new(vec![1, 0]);
        table.record(0, 1, 1, 0);
        table.record(1, 0, 1, 0);
        table.record(0, 1, 2, 2);
        table.record(1, 0, 2, 2);
        assert_eq!(table.rows()[0], table.rows()[1]);
        assert_eq!(table.ranking(), vec![1, 0]);
    }

    #[test]
    fn three_clubs_level_on_everything_follow_the_draw() {
        let mut table = Table::new(vec![2, 0, 1]);
        table.record(0, 1, 1, 0);
        table.record(1, 2, 1, 0);
        table.record(2, 0, 1, 0);
        assert_eq!(table.ranking(), vec![1, 2, 0]);
    }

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
