use std::cmp::Reverse;

use super::{calendar::Weekday, economy::Money, rating::Rating, roster::Role};

pub const FOREIGN_PRICE_PERCENT: i64 = 150;
pub const PRICE_ROUNDING: i64 = 10_000;
pub const AUCTION_CLOSED_FINAL_DAYS: usize = 7;
pub const AI_COMMITMENT_PERCENT: i64 = 80;
pub const AI_UPGRADE_STEP_PERCENT: i64 = 15;
pub const AI_MAX_UPGRADE: u8 = 6;
pub const AI_SALE_IDLE_MATCHES: u8 = 10;
pub const AI_STARTER_SALE_PERCENT: i64 = 150;
pub const SALE_HOURS: i64 = 24;
pub const MAX_ASKING_PERCENT: i64 = 300;

const PRICE_CURVE: [(u8, i64); 11] = [
    (50, 50_000),
    (55, 100_000),
    (60, 180_000),
    (65, 330_000),
    (70, 600_000),
    (75, 1_100_000),
    (80, 2_000_000),
    (85, 3_500_000),
    (90, 5_000_000),
    (94, 7_000_000),
    (99, 9_500_000),
];

const SATURDAY_LOTS: [Band; 10] = [
    Band::Good,
    Band::Good,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
];

const SUNDAY_LOTS: [Band; 10] = [
    Band::Good,
    Band::Good,
    Band::Good,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
    Band::Squad,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    Domestic,
    Foreign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Band {
    Star,
    Good,
    Squad,
}

impl Band {
    pub const ALL: [Self; 3] = [Self::Star, Self::Good, Self::Squad];

    #[must_use]
    pub const fn bounds(self) -> (u8, u8) {
        match self {
            Self::Star => (85, 99),
            Self::Good => (75, 84),
            Self::Squad => (65, 74),
        }
    }

    #[must_use]
    pub const fn of(overall: Rating) -> Option<Self> {
        match overall.value() {
            85.. => Some(Self::Star),
            75..=84 => Some(Self::Good),
            65..=74 => Some(Self::Squad),
            _ => None,
        }
    }
}

#[must_use]
pub const fn daily_lots(weekday: Weekday) -> &'static [Band] {
    match weekday {
        Weekday::Monday | Weekday::Wednesday | Weekday::Friday => &[Band::Good],
        Weekday::Tuesday | Weekday::Thursday => &[Band::Star],
        Weekday::Saturday => &SATURDAY_LOTS,
        Weekday::Sunday => &SUNDAY_LOTS,
    }
}

#[must_use]
pub fn starting_bid(overall: Rating, origin: Origin) -> Money {
    let domestic = curve(overall.value());
    let price = match origin {
        Origin::Domestic => domestic,
        Origin::Foreign => domestic.percent(FOREIGN_PRICE_PERCENT),
    };
    round_price(price)
}

#[must_use]
pub fn max_asking(overall: Rating) -> Money {
    starting_bid(overall, Origin::Domestic).percent(MAX_ASKING_PERCENT)
}

#[must_use]
pub const fn minimum_increment(overall: Rating) -> Money {
    Money::new(match overall.value() {
        ..=69 => 20_000,
        70..=74 => 30_000,
        75..=79 => 50_000,
        80..=84 => 100_000,
        85..=89 => 150_000,
        _ => 250_000,
    })
}

#[must_use]
pub fn ai_spending_limit(wallet: Wallet) -> Money {
    (wallet.balance().percent(AI_COMMITMENT_PERCENT) - wallet.locked()).max(Money::ZERO)
}

#[must_use]
pub fn ai_accepts_offer(overall: Rating, amount: Money, starter: bool) -> bool {
    let floor = starting_bid(overall, Origin::Domestic);
    let required = if starter {
        round_price(floor.percent(AI_STARTER_SALE_PERCENT))
    } else {
        floor
    };
    amount >= required
}

#[must_use]
pub fn ai_valuation(starting_bid: Money, role: Role, upgrade: u8) -> Money {
    if role == Role::Reserve {
        return starting_bid;
    }
    let steps = i64::from(upgrade.min(AI_MAX_UPGRADE));
    round_price(starting_bid.percent(100 + AI_UPGRADE_STEP_PERCENT * steps))
}

fn curve(overall: u8) -> Money {
    let mut previous: Option<(u8, i64)> = None;
    for (point, price) in PRICE_CURVE {
        if overall <= point {
            let value = match previous {
                Some((low, low_price)) => {
                    let span = i64::from(point - low);
                    let offset = i64::from(overall - low);
                    low_price + (price - low_price) * offset / span
                }
                None => price,
            };
            return Money::new(value);
        }
        previous = Some((point, price));
    }
    Money::new(previous.map_or(0, |(_, price)| price))
}

const fn round_price(amount: Money) -> Money {
    let half = PRICE_ROUNDING / 2;
    Money::new((amount.reais() + half) / PRICE_ROUNDING * PRICE_ROUNDING)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BidError {
    #[error("the bid is below the minimum for this lot")]
    BelowMinimum,
    #[error("the club does not have this money available")]
    InsufficientFunds,
    #[error("the club already has the highest bid")]
    AlreadyLeading,
    #[error("the squad has no free place for another player")]
    SquadFull,
    #[error("a club cannot bid on its own player")]
    OwnPlayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bid<C> {
    pub club: C,
    pub amount: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity {
    pub available: Money,
    pub free_places: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lot<C> {
    starting_bid: Money,
    increment: Money,
    seller: Option<C>,
    leader: Option<Bid<C>>,
}

impl<C: Copy + PartialEq> Lot<C> {
    #[must_use]
    pub const fn restore(
        starting_bid: Money,
        increment: Money,
        seller: Option<C>,
        leader: Option<Bid<C>>,
    ) -> Self {
        Self {
            starting_bid,
            increment,
            seller,
            leader,
        }
    }

    #[must_use]
    pub fn new(overall: Rating, origin: Origin) -> Self {
        Self {
            starting_bid: starting_bid(overall, origin),
            increment: minimum_increment(overall),
            seller: None,
            leader: None,
        }
    }

    #[must_use]
    pub fn for_sale(overall: Rating, seller: C, asking: Money) -> Self {
        Self {
            starting_bid: starting_bid(overall, Origin::Domestic).max(asking),
            increment: minimum_increment(overall),
            seller: Some(seller),
            leader: None,
        }
    }

    #[must_use]
    pub const fn starting_bid(&self) -> Money {
        self.starting_bid
    }

    #[must_use]
    pub const fn seller(&self) -> Option<C> {
        self.seller
    }

    #[must_use]
    pub const fn leader(&self) -> Option<Bid<C>> {
        self.leader
    }

    #[must_use]
    pub fn minimum_bid(&self) -> Money {
        self.leader
            .map_or(self.starting_bid, |bid| bid.amount + self.increment)
    }

    pub fn bid(
        &mut self,
        club: C,
        amount: Money,
        capacity: Capacity,
    ) -> Result<Option<Bid<C>>, BidError> {
        if self.seller == Some(club) {
            return Err(BidError::OwnPlayer);
        }
        if self.leader.is_some_and(|bid| bid.club == club) {
            return Err(BidError::AlreadyLeading);
        }
        if amount < self.minimum_bid() {
            return Err(BidError::BelowMinimum);
        }
        if capacity.free_places == 0 {
            return Err(BidError::SquadFull);
        }
        if capacity.available < amount {
            return Err(BidError::InsufficientFunds);
        }
        Ok(self.leader.replace(Bid { club, amount }))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wallet {
    balance: Money,
    locked: Money,
}

impl Wallet {
    #[must_use]
    pub const fn new(balance: Money) -> Self {
        Self {
            balance,
            locked: Money::ZERO,
        }
    }

    #[must_use]
    pub const fn holding(balance: Money, locked: Money) -> Self {
        Self { balance, locked }
    }

    #[must_use]
    pub const fn balance(self) -> Money {
        self.balance
    }

    #[must_use]
    pub const fn locked(self) -> Money {
        self.locked
    }

    #[must_use]
    pub fn available(self) -> Money {
        self.balance - self.locked
    }

    pub fn credit(&mut self, amount: Money) {
        self.balance += amount;
    }

    pub fn debit(&mut self, amount: Money) {
        self.balance -= amount;
    }

    pub fn lock(&mut self, amount: Money) -> Result<(), BidError> {
        if self.available() < amount {
            return Err(BidError::InsufficientFunds);
        }
        self.locked += amount;
        Ok(())
    }

    pub fn release(&mut self, amount: Money) {
        self.locked = (self.locked - amount).max(Money::ZERO);
    }

    pub fn pay_locked(&mut self, amount: Money) {
        self.release(amount);
        self.debit(amount);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiBidder<C> {
    pub club: C,
    pub ceiling: Money,
    pub capacity: Capacity,
}

pub fn ai_bidding<C: Copy + PartialEq>(lot: &mut Lot<C>, bidders: &[AiBidder<C>]) -> Vec<Bid<C>> {
    let mut bidders = bidders.to_vec();
    bidders.sort_by_key(|bidder| Reverse(bidder.ceiling));
    let mut placed = Vec::new();
    loop {
        let minimum = lot.minimum_bid();
        let leader = lot.leader().map(|bid| bid.club);
        let Some(position) = bidders
            .iter()
            .position(|bidder| Some(bidder.club) != leader && bidder.ceiling >= minimum)
        else {
            break;
        };
        let Some(bidder) = bidders.get(position).copied() else {
            break;
        };
        match lot.bid(bidder.club, minimum, bidder.capacity) {
            Ok(previous) => {
                placed.push(Bid {
                    club: bidder.club,
                    amount: minimum,
                });
                if let Some(entry) = bidders.get_mut(position) {
                    entry.capacity.available -= minimum;
                    entry.capacity.free_places = entry.capacity.free_places.saturating_sub(1);
                }
                if let Some(previous) = previous
                    && let Some(entry) = bidders
                        .iter_mut()
                        .find(|bidder| bidder.club == previous.club)
                {
                    entry.capacity.available += previous.amount;
                    entry.capacity.free_places += 1;
                }
            }
            Err(_) => {
                bidders.remove(position);
            }
        }
    }
    placed
}
#[cfg(test)]
mod tests {
    use super::{
        AiBidder, Band, Bid, BidError, Capacity, Lot, Origin, Wallet, ai_accepts_offer, ai_bidding,
        ai_spending_limit, ai_valuation, daily_lots, max_asking, minimum_increment, starting_bid,
    };
    use crate::domain::{calendar::Weekday, economy::Money, rating::Rating, roster::Role};

    fn rating(value: u8) -> Rating {
        Rating::new(value).expect("valid rating")
    }

    fn mil(thousands: i64) -> Money {
        Money::new(thousands * 1_000)
    }

    fn room(available: Money) -> Capacity {
        Capacity {
            available,
            free_places: 1,
        }
    }

    #[test]
    fn starting_bids_follow_the_decided_curve() {
        for (overall, price) in [
            (70, 600),
            (75, 1_100),
            (80, 2_000),
            (85, 3_500),
            (90, 5_000),
            (94, 7_000),
        ] {
            assert_eq!(starting_bid(rating(overall), Origin::Domestic), mil(price));
        }
        assert_eq!(starting_bid(rating(82), Origin::Domestic), mil(2_600));
        assert_eq!(starting_bid(rating(40), Origin::Domestic), mil(50));
    }

    #[test]
    fn the_asking_price_goes_up_to_three_times_the_curve() {
        assert_eq!(max_asking(rating(80)), mil(6_000));
        assert_eq!(max_asking(rating(40)), mil(150));
    }

    #[test]
    fn foreign_players_cost_half_as_much_again() {
        assert_eq!(starting_bid(rating(70), Origin::Foreign), mil(900));
        assert_eq!(starting_bid(rating(80), Origin::Foreign), mil(3_000));
        assert_eq!(starting_bid(rating(94), Origin::Foreign), mil(10_500));
    }

    #[test]
    fn the_curve_never_goes_down() {
        let prices: Vec<Money> = (1..=99)
            .map(|value| starting_bid(rating(value), Origin::Domestic))
            .collect();
        assert!(prices.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn increments_grow_with_the_band() {
        assert_eq!(minimum_increment(rating(65)), mil(20));
        assert_eq!(minimum_increment(rating(72)), mil(30));
        assert_eq!(minimum_increment(rating(78)), mil(50));
        assert_eq!(minimum_increment(rating(80)), mil(100));
        assert_eq!(minimum_increment(rating(88)), mil(150));
        assert_eq!(minimum_increment(rating(91)), mil(250));
    }

    #[test]
    fn a_week_offers_two_stars_eight_good_and_fifteen_squad_players() {
        let week = [
            Weekday::Monday,
            Weekday::Tuesday,
            Weekday::Wednesday,
            Weekday::Thursday,
            Weekday::Friday,
            Weekday::Saturday,
            Weekday::Sunday,
        ];
        let lots: Vec<Band> = week
            .into_iter()
            .flat_map(|day| daily_lots(day).iter().copied())
            .collect();
        let count = |band| lots.iter().filter(|lot| **lot == band).count();
        assert_eq!(lots.len(), 25);
        assert_eq!(count(Band::Star), 2);
        assert_eq!(count(Band::Good), 8);
        assert_eq!(count(Band::Squad), 15);
        assert!(
            [Weekday::Monday, Weekday::Tuesday, Weekday::Friday]
                .into_iter()
                .all(|day| daily_lots(day).len() == 1)
        );
        assert_eq!(daily_lots(Weekday::Saturday).len(), 10);
    }

    #[test]
    fn bands_split_by_overall() {
        assert_eq!(Band::of(rating(85)), Some(Band::Star));
        assert_eq!(Band::of(rating(84)), Some(Band::Good));
        assert_eq!(Band::of(rating(75)), Some(Band::Good));
        assert_eq!(Band::of(rating(65)), Some(Band::Squad));
        assert_eq!(Band::of(rating(64)), None);
    }

    #[test]
    fn bids_must_beat_the_leader_by_the_increment() {
        let mut lot: Lot<char> = Lot::new(rating(80), Origin::Domestic);
        assert_eq!(lot.minimum_bid(), mil(2_000));
        assert_eq!(
            lot.bid('A', mil(1_990), room(mil(9_000))),
            Err(BidError::BelowMinimum)
        );
        assert_eq!(lot.bid('A', mil(2_000), room(mil(9_000))), Ok(None));
        assert_eq!(lot.minimum_bid(), mil(2_100));
        assert_eq!(
            lot.bid('A', mil(2_100), room(mil(9_000))),
            Err(BidError::AlreadyLeading)
        );
        assert_eq!(
            lot.bid('B', mil(2_100), room(mil(9_000))),
            Ok(Some(Bid {
                club: 'A',
                amount: mil(2_000)
            }))
        );
        assert_eq!(
            lot.leader(),
            Some(Bid {
                club: 'B',
                amount: mil(2_100)
            })
        );
    }

    #[test]
    fn bids_need_money_and_a_free_place() {
        let mut lot: Lot<char> = Lot::new(rating(70), Origin::Domestic);
        assert_eq!(
            lot.bid('A', mil(600), room(mil(599))),
            Err(BidError::InsufficientFunds)
        );
        let full = Capacity {
            available: mil(9_000),
            free_places: 0,
        };
        assert_eq!(lot.bid('A', mil(600), full), Err(BidError::SquadFull));
    }

    #[test]
    fn sellers_can_ask_more_but_not_bid_on_their_own_player() {
        let mut lot = Lot::for_sale(rating(75), 'S', mil(1_500));
        assert_eq!(lot.starting_bid(), mil(1_500));
        assert_eq!(lot.seller(), Some('S'));
        assert_eq!(
            lot.bid('S', mil(1_500), room(mil(9_000))),
            Err(BidError::OwnPlayer)
        );
        let cheap = Lot::for_sale(rating(75), 'S', Money::ZERO);
        assert_eq!(cheap.starting_bid(), mil(1_100));
    }

    #[test]
    fn wallets_lock_release_and_pay() {
        let mut wallet = Wallet::new(mil(3_000));
        wallet.lock(mil(2_000)).expect("enough money");
        assert_eq!(wallet.available(), mil(1_000));
        assert_eq!(wallet.lock(mil(1_500)), Err(BidError::InsufficientFunds));
        wallet.release(mil(2_000));
        assert_eq!(wallet.available(), mil(3_000));
        wallet.lock(mil(2_500)).expect("enough money");
        wallet.pay_locked(mil(2_500));
        assert_eq!(wallet.balance(), mil(500));
        assert_eq!(wallet.locked(), Money::ZERO);
        wallet.debit(mil(800));
        assert_eq!(wallet.available(), mil(-300));
    }

    #[test]
    fn the_ai_never_commits_more_than_eighty_percent() {
        let mut wallet = Wallet::new(mil(5_000));
        assert_eq!(ai_spending_limit(wallet), mil(4_000));
        wallet.lock(mil(3_000)).expect("enough money");
        assert_eq!(ai_spending_limit(wallet), mil(1_000));
        wallet.lock(mil(1_500)).expect("enough money");
        assert_eq!(ai_spending_limit(wallet), Money::ZERO);
    }

    #[test]
    fn the_ai_pays_a_premium_only_for_starters_and_up_to_a_cap() {
        assert_eq!(ai_valuation(mil(2_000), Role::Starter, 1), mil(2_300));
        assert_eq!(ai_valuation(mil(2_000), Role::Starter, 4), mil(3_200));
        assert_eq!(ai_valuation(mil(2_000), Role::Starter, 6), mil(3_800));
        assert_eq!(ai_valuation(mil(2_000), Role::Starter, 12), mil(3_800));
        assert_eq!(ai_valuation(mil(2_000), Role::Reserve, 5), mil(2_000));
    }

    fn bidder(club: char, ceiling: i64, available: i64) -> AiBidder<char> {
        AiBidder {
            club,
            ceiling: mil(ceiling),
            capacity: Capacity {
                available: mil(available),
                free_places: 1,
            },
        }
    }

    #[test]
    fn the_ai_with_the_highest_ceiling_wins_once_the_second_reaches_its_ceiling() {
        let mut lot: Lot<char> = Lot::new(rating(75), Origin::Domestic);
        let bids = ai_bidding(
            &mut lot,
            &[bidder('A', 1_200, 9_000), bidder('B', 1_500, 9_000)],
        );
        assert_eq!(
            lot.leader(),
            Some(Bid {
                club: 'B',
                amount: mil(1_200)
            })
        );
        assert_eq!(
            bids.first(),
            Some(&Bid {
                club: 'B',
                amount: mil(1_100)
            })
        );
        assert!(bids.iter().all(|bid| bid.amount <= mil(1_200)));
    }

    #[test]
    fn the_ai_answers_a_human_lead_up_to_its_ceiling() {
        let mut lot: Lot<char> = Lot::new(rating(75), Origin::Domestic);
        lot.bid('H', mil(1_300), room(mil(9_000)))
            .expect("the human bid");
        ai_bidding(&mut lot, &[bidder('A', 1_500, 9_000)]);
        assert_eq!(
            lot.leader(),
            Some(Bid {
                club: 'A',
                amount: mil(1_350)
            })
        );
        lot.bid('H', mil(1_600), room(mil(9_000)))
            .expect("the human bid again");
        assert_eq!(
            ai_bidding(&mut lot, &[bidder('A', 1_500, 9_000)]),
            Vec::new()
        );
        assert_eq!(lot.leader().map(|bid| bid.club), Some('H'));
    }

    #[test]
    fn the_ai_sells_a_reserve_at_the_curve_and_a_starter_for_half_as_much_again() {
        assert!(!ai_accepts_offer(rating(80), mil(1_990), false));
        assert!(ai_accepts_offer(rating(80), mil(2_000), false));
        assert!(!ai_accepts_offer(rating(80), mil(2_990), true));
        assert!(ai_accepts_offer(rating(80), mil(3_000), true));
    }

    #[test]
    fn an_ai_without_money_or_room_stays_out() {
        let mut lot: Lot<char> = Lot::new(rating(75), Origin::Domestic);
        let mut full = bidder('F', 3_000, 9_000);
        full.capacity.free_places = 0;
        ai_bidding(&mut lot, &[bidder('P', 3_000, 500), full]);
        assert_eq!(lot.leader(), None);
    }
}
