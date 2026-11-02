use std::{cmp::Reverse, collections::BTreeMap};

use anyhow::Context;
use back_game::{
    domain::{
        calendar::Weekday,
        career,
        condition::Condition,
        economy::Money,
        market::{self, AI_SALE_IDLE_MATCHES, Band, Bid, Capacity, Lot, Origin},
        player::{Player, PlayerId},
        progression::Progress,
        roster::{MAX_SQUAD, Role, RosterPlayer},
        team::SquadPlayer,
    },
    import::ea::ImportedPlayer,
};
use rand::{Rng, RngExt, seq::SliceRandom};
use uuid::Uuid;

use crate::{
    metrics::{Ledger, MarketMetrics, Signing},
    season::{Club, FORMATION},
};

const SIGNING_LEVEL: u8 = 80;

struct Listed {
    player: RosterPlayer,
    origin: Origin,
}

#[derive(Default)]
pub struct Pool {
    bands: BTreeMap<Band, Vec<Listed>>,
}

impl Pool {
    pub fn foreign(players: &[ImportedPlayer], league: &str, rng: &mut impl Rng) -> Self {
        let mut pool = Self::default();
        for imported in players.iter().filter(|imported| imported.league != league) {
            let player = RosterPlayer::new(
                SquadPlayer {
                    id: PlayerId::new(Uuid::from_u128(u128::from(imported.ea_id))),
                    player: imported.player.clone(),
                    condition: Condition::FULL,
                },
                Progress::rolled_for(&imported.player, rng),
            );
            pool.add(player, Origin::Foreign);
        }
        pool
    }

    pub fn add_released(&mut self, released: Vec<RosterPlayer>) {
        for player in released {
            self.add(player, Origin::Domestic);
        }
    }

    pub fn age_and_retire(&mut self, rng: &mut impl Rng) -> u32 {
        let mut retired = 0;
        for listed in self.bands.values_mut() {
            listed.retain_mut(|entry| {
                let age = entry.player.squad.player.age().saturating_add(1);
                if career::retires(age, rng) {
                    retired += 1;
                    return false;
                }
                entry.player.squad.player.age_one_year();
                true
            });
        }
        retired
    }

    pub fn size(&self, band: Band) -> usize {
        self.bands.get(&band).map_or(0, Vec::len)
    }

    fn add(&mut self, player: RosterPlayer, origin: Origin) {
        if let Some(band) = Band::of(player.squad.player.overall()) {
            self.bands
                .entry(band)
                .or_default()
                .push(Listed { player, origin });
        }
    }

    fn draw(&mut self, band: Band, rng: &mut impl Rng) -> Option<Listed> {
        let listed = self.bands.get_mut(&band)?;
        if listed.is_empty() {
            return None;
        }
        let index = rng.random_range(0..listed.len());
        Some(listed.swap_remove(index))
    }
}

pub struct Market<'a> {
    pub clubs: &'a mut [Club],
    pub ledgers: &'a mut [Ledger],
    pub pool: &'a mut Pool,
    pub metrics: &'a mut MarketMetrics,
    pub season: u32,
}

impl Market<'_> {
    pub fn run_day(&mut self, weekday: Weekday, rng: &mut impl Rng) -> anyhow::Result<()> {
        for band in market::daily_lots(weekday) {
            let Some(listed) = self.pool.draw(*band, rng) else {
                continue;
            };
            let mut lot = Lot::new(listed.player.squad.player.overall(), listed.origin);
            let winner = self.auction(&mut lot, &listed.player.squad.player, rng)?;
            self.metrics
                .by_band
                .entry(*band)
                .or_default()
                .record(lot.starting_bid(), winner);
            match winner {
                Some(bid) => self.deliver(bid, listed.player, listed.origin, None)?,
                None => self.pool.add(listed.player, listed.origin),
            }
        }
        if weekday == Weekday::Monday {
            self.sell_idle_players(rng)?;
        }
        Ok(())
    }

    fn sell_idle_players(&mut self, rng: &mut impl Rng) -> anyhow::Result<()> {
        for seller in 0..self.clubs.len() {
            let Some(on_sale) = self.clubs.get(seller).and_then(|club| {
                let index = club.roster.sale_candidate(AI_SALE_IDLE_MATCHES)?;
                club.roster.players().get(index).cloned()
            }) else {
                continue;
            };
            let mut lot = Lot::for_sale(on_sale.squad.player.overall(), seller, Money::ZERO);
            let winner = self.auction(&mut lot, &on_sale.squad.player, rng)?;
            self.metrics.idle_sales.record(lot.starting_bid(), winner);
            if let Some(bid) = winner {
                let player = self
                    .clubs
                    .get_mut(seller)
                    .and_then(|club| club.roster.remove(on_sale.squad.id))
                    .context("the player on sale is no longer in the squad")?;
                self.deliver(bid, player, Origin::Domestic, Some(seller))?;
            }
        }
        Ok(())
    }

    fn auction(
        &mut self,
        lot: &mut Lot<usize>,
        player: &Player,
        rng: &mut impl Rng,
    ) -> anyhow::Result<Option<Bid<usize>>> {
        let starting = lot.starting_bid();
        let mut bidders: Vec<(usize, Money)> = self
            .clubs
            .iter()
            .enumerate()
            .filter(|(index, _)| lot.seller() != Some(*index))
            .filter_map(|(index, club)| {
                let (role, upgrade) =
                    [Role::Starter, Role::Reserve]
                        .into_iter()
                        .find_map(|role| {
                            club.roster
                                .upgrade_for(player, FORMATION, role)
                                .map(|upgrade| (role, upgrade))
                        })?;
                let ceiling = market::ai_valuation(starting, role, upgrade)
                    .min(market::ai_spending_limit(club.wallet));
                (ceiling >= starting).then_some((index, ceiling))
            })
            .collect();
        bidders.shuffle(rng);
        bidders.sort_by_key(|(_, ceiling)| Reverse(*ceiling));

        loop {
            let minimum = lot.minimum_bid();
            let leader = lot.leader().map(|bid| bid.club);
            let Some(club) = bidders
                .iter()
                .find(|(club, ceiling)| Some(*club) != leader && *ceiling >= minimum)
                .map(|(club, _)| *club)
            else {
                break;
            };
            self.make_room(club);
            let entry = self.clubs.get_mut(club).context("bidder out of range")?;
            let capacity = Capacity {
                available: entry.wallet.available(),
                free_places: entry.roster.free_places(),
            };
            match lot.bid(club, minimum, capacity) {
                Ok(previous) => {
                    entry.wallet.lock(minimum)?;
                    if let Some(previous) = previous
                        && let Some(outbid) = self.clubs.get_mut(previous.club)
                    {
                        outbid.wallet.release(previous.amount);
                    }
                }
                Err(_) => bidders.retain(|(bidder, _)| *bidder != club),
            }
        }
        Ok(lot.leader())
    }

    fn make_room(&mut self, club: usize) {
        let Some(entry) = self.clubs.get_mut(club) else {
            return;
        };
        if entry.roster.free_places() > 0 {
            return;
        }
        let released = entry.roster.trim_to(MAX_SQUAD - 1, None);
        let count = u32::try_from(released.len()).unwrap_or(u32::MAX);
        self.metrics.dispensed += count;
        if let Some(ledger) = self.ledgers.get_mut(club) {
            ledger.dispensed += count;
        }
        self.pool.add_released(released);
    }

    fn deliver(
        &mut self,
        bid: Bid<usize>,
        player: RosterPlayer,
        origin: Origin,
        seller: Option<usize>,
    ) -> anyhow::Result<()> {
        let overall = player.squad.player.overall().value();
        self.metrics.signings.push(Signing {
            season: self.season,
            club: bid.club,
            seller,
            name: player.squad.player.name().to_owned(),
            overall,
            origin,
            price: bid.amount,
        });

        let buyer = self.clubs.get_mut(bid.club).context("buyer out of range")?;
        buyer.wallet.pay_locked(bid.amount);
        buyer.roster.sign(player)?;
        if let Some(ledger) = self.ledgers.get_mut(bid.club) {
            ledger.purchases += bid.amount;
            ledger.signings += 1;
            if overall >= SIGNING_LEVEL {
                ledger.signings_at_80 += 1;
            }
        }

        if let Some(seller) = seller {
            if let Some(club) = self.clubs.get_mut(seller) {
                club.wallet.credit(bid.amount);
            }
            if let Some(ledger) = self.ledgers.get_mut(seller) {
                ledger.sales += bid.amount;
                ledger.players_sold += 1;
            }
        }
        Ok(())
    }
}
