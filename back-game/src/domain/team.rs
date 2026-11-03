use super::{
    condition::Condition,
    formation::Formation,
    player::{Player, PlayerId},
    tactic::Tactic,
};

pub const MAX_BENCH: usize = 7;
pub const MAX_SUBSTITUTIONS: u8 = 4;
pub const MAX_ORDERS: usize = 5;
pub const LAST_ORDER_MINUTE: u8 = 89;
pub const DEFAULT_FATIGUE_THRESHOLD: u8 = 50;
pub const MIN_FATIGUE_THRESHOLD: u8 = 30;
pub const MAX_FATIGUE_THRESHOLD: u8 = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadPlayer {
    pub id: PlayerId,
    pub player: Player,
    pub condition: Condition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScoreCondition {
    Any,
    Winning,
    Drawing,
    Losing,
}

impl ScoreCondition {
    pub const ALL: [Self; 4] = [Self::Any, Self::Winning, Self::Drawing, Self::Losing];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Winning => "winning",
            Self::Drawing => "drawing",
            Self::Losing => "losing",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|condition| condition.code() == code)
    }

    #[must_use]
    pub const fn holds(self, own_goals: u8, rival_goals: u8) -> bool {
        match self {
            Self::Any => true,
            Self::Winning => own_goals > rival_goals,
            Self::Drawing => own_goals == rival_goals,
            Self::Losing => own_goals < rival_goals,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Swap {
    pub off: PlayerId,
    pub on: PlayerId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubstitutionOrder {
    pub minute: u8,
    pub when: ScoreCondition,
    pub swap: Option<Swap>,
    pub tactic: Option<Tactic>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TeamSheetError {
    #[error("the bench has {0} players and the maximum is {MAX_BENCH}")]
    BenchTooLarge(usize),
    #[error("player {0} appears more than once")]
    DuplicatePlayer(PlayerId),
    #[error("there are {0} substitution orders and the maximum is {MAX_ORDERS}")]
    TooManyOrders(usize),
    #[error("a substitution order must swap players, change the tactic, or both")]
    EmptyOrder,
    #[error("substitution order minute must be between 1 and {LAST_ORDER_MINUTE}, got {0}")]
    InvalidOrderMinute(u8),
    #[error("player {0} is not in this team sheet")]
    UnknownPlayer(PlayerId),
    #[error("player {0} is not on the bench")]
    NotOnBench(PlayerId),
    #[error("a substitution order must swap two different players")]
    SamePlayerSwap,
    #[error(
        "fatigue threshold must be between {MIN_FATIGUE_THRESHOLD} and {MAX_FATIGUE_THRESHOLD}, got {0}"
    )]
    InvalidFatigueThreshold(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSheet {
    formation: Formation,
    tactic: Tactic,
    starters: [SquadPlayer; 11],
    bench: Vec<SquadPlayer>,
    orders: Vec<SubstitutionOrder>,
    fatigue_threshold: u8,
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
            orders: Vec::new(),
            fatigue_threshold: DEFAULT_FATIGUE_THRESHOLD,
        })
    }

    pub fn with_orders(mut self, orders: Vec<SubstitutionOrder>) -> Result<Self, TeamSheetError> {
        if orders.len() > MAX_ORDERS {
            return Err(TeamSheetError::TooManyOrders(orders.len()));
        }
        for order in &orders {
            self.validate_order(order)?;
        }
        self.orders = orders;
        Ok(self)
    }

    pub fn with_fatigue_threshold(mut self, threshold: u8) -> Result<Self, TeamSheetError> {
        if !(MIN_FATIGUE_THRESHOLD..=MAX_FATIGUE_THRESHOLD).contains(&threshold) {
            return Err(TeamSheetError::InvalidFatigueThreshold(threshold));
        }
        self.fatigue_threshold = threshold;
        Ok(self)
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

    #[must_use]
    pub fn orders(&self) -> &[SubstitutionOrder] {
        &self.orders
    }

    #[must_use]
    pub const fn fatigue_threshold(&self) -> u8 {
        self.fatigue_threshold
    }

    fn validate_order(&self, order: &SubstitutionOrder) -> Result<(), TeamSheetError> {
        if order.swap.is_none() && order.tactic.is_none() {
            return Err(TeamSheetError::EmptyOrder);
        }
        if !(1..=LAST_ORDER_MINUTE).contains(&order.minute) {
            return Err(TeamSheetError::InvalidOrderMinute(order.minute));
        }
        let Some(swap) = order.swap else {
            return Ok(());
        };
        if swap.off == swap.on {
            return Err(TeamSheetError::SamePlayerSwap);
        }
        let in_sheet = |id| {
            self.starters
                .iter()
                .chain(&self.bench)
                .any(|player| player.id == id)
        };
        if !in_sheet(swap.off) {
            return Err(TeamSheetError::UnknownPlayer(swap.off));
        }
        if !self.bench.iter().any(|player| player.id == swap.on) {
            return Err(TeamSheetError::NotOnBench(swap.on));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{ScoreCondition, SquadPlayer, SubstitutionOrder, Swap, TeamSheet, TeamSheetError};
    use crate::domain::{
        attributes::Attributes,
        condition::Condition,
        formation::Formation,
        player::{Player, PlayerId, Positions},
        position::Position,
        rating::Rating,
        tactic::Tactic,
    };

    fn id(value: u128) -> PlayerId {
        PlayerId::new(Uuid::from_u128(value))
    }

    fn player(value: u128) -> SquadPlayer {
        let rating = Rating::new(70).expect("valid rating");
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
            id: id(value),
            player: Player::new("Jogador", Positions::new(Position::Mc, []), attributes, 25)
                .expect("valid player"),
            condition: Condition::FULL,
        }
    }

    fn sheet() -> TeamSheet {
        let starters =
            std::array::from_fn(|index| player(u128::try_from(index).expect("small index")));
        let bench = (100..103).map(player).collect();
        TeamSheet::new(Formation::F442, Tactic::Equilibrado, starters, bench).expect("valid sheet")
    }

    fn order(swap: Option<Swap>, tactic: Option<Tactic>) -> SubstitutionOrder {
        SubstitutionOrder {
            minute: 70,
            when: ScoreCondition::Losing,
            swap,
            tactic,
        }
    }

    #[test]
    fn score_conditions_compare_the_goals() {
        assert!(ScoreCondition::Any.holds(0, 3));
        assert!(ScoreCondition::Winning.holds(2, 1));
        assert!(!ScoreCondition::Winning.holds(1, 1));
        assert!(ScoreCondition::Drawing.holds(1, 1));
        assert!(ScoreCondition::Losing.holds(0, 1));
    }

    #[test]
    fn accepts_a_valid_order() {
        let swap = Swap {
            off: id(5),
            on: id(100),
        };
        let result = sheet().with_orders(vec![order(Some(swap), Some(Tactic::AtaqueTotal))]);
        assert_eq!(result.map(|sheet| sheet.orders().len()), Ok(1));
    }

    #[test]
    fn rejects_orders_that_do_nothing() {
        assert_eq!(
            sheet().with_orders(vec![order(None, None)]),
            Err(TeamSheetError::EmptyOrder)
        );
    }

    #[test]
    fn rejects_orders_outside_the_match() {
        let mut late = order(None, Some(Tactic::Retranca));
        late.minute = 90;
        assert_eq!(
            sheet().with_orders(vec![late]),
            Err(TeamSheetError::InvalidOrderMinute(90))
        );
    }

    #[test]
    fn rejects_swaps_with_unknown_or_unavailable_players() {
        let unknown = Swap {
            off: id(999),
            on: id(100),
        };
        assert_eq!(
            sheet().with_orders(vec![order(Some(unknown), None)]),
            Err(TeamSheetError::UnknownPlayer(id(999)))
        );
        let starter_coming_on = Swap {
            off: id(5),
            on: id(6),
        };
        assert_eq!(
            sheet().with_orders(vec![order(Some(starter_coming_on), None)]),
            Err(TeamSheetError::NotOnBench(id(6)))
        );
    }

    #[test]
    fn rejects_too_many_orders() {
        let orders = vec![order(None, Some(Tactic::Retranca)); 6];
        assert_eq!(
            sheet().with_orders(orders),
            Err(TeamSheetError::TooManyOrders(6))
        );
    }

    #[test]
    fn fatigue_threshold_must_be_in_range() {
        assert_eq!(sheet().fatigue_threshold(), 50);
        assert_eq!(
            sheet()
                .with_fatigue_threshold(60)
                .map(|sheet| sheet.fatigue_threshold()),
            Ok(60)
        );
        assert_eq!(
            sheet().with_fatigue_threshold(90),
            Err(TeamSheetError::InvalidFatigueThreshold(90))
        );
    }
}
