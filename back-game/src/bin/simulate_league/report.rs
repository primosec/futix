use std::{cmp::Reverse, collections::BTreeMap};

use back_game::domain::{
    economy::Money,
    market::Band,
    player::PlayerId,
    position::Position,
    roster::RosterPlayer,
    standings::{self, Standing},
};

use crate::{
    auction::Pool,
    metrics::{
        CupMetrics, FinanceMetrics, LotStats, Metrics, Signing, SquadMetrics, Totals, correlation,
    },
    season::{Club, FORMATION},
};

const REGULAR_STARTER_PERCENT: u32 = 50;
const TOP_LIST: usize = 5;
const SOLID_PROSPECT: u8 = 70;

pub struct Origin {
    pub name: String,
    pub club: usize,
    pub overall: u8,
}

pub fn origins_of(clubs: &[Club]) -> BTreeMap<PlayerId, Origin> {
    clubs
        .iter()
        .enumerate()
        .flat_map(|(club, entry)| {
            entry.roster.players().iter().map(move |player| {
                (
                    player.squad.id,
                    Origin {
                        name: player.squad.player.name().to_owned(),
                        club,
                        overall: player.squad.player.overall().value(),
                    },
                )
            })
        })
        .collect()
}

fn per_match(total: u32, matches: u32) -> String {
    if matches == 0 {
        return "0.00".to_owned();
    }
    format!("{:.2}", f64::from(total) / f64::from(matches))
}

fn share(part: u32, whole: u32) -> String {
    if whole == 0 {
        return "0.0".to_owned();
    }
    format!("{:.1}", f64::from(part) * 100.0 / f64::from(whole))
}

#[allow(
    clippy::cast_precision_loss,
    reason = "money values stay far below the largest integer an f64 holds exactly"
)]
fn millions(amount: Money, seasons: u32) -> String {
    let per_season = amount.reais() as f64 / f64::from(seasons.max(1));
    format!("{:.2}", per_season / 1_000_000.0)
}

fn club_name(clubs: &[Club], index: usize) -> &str {
    clubs.get(index).map_or("", |club| club.name.as_str())
}

pub fn log_summary(league: &str, seed: u64, seasons: u32, clubs: usize, totals: &Totals) {
    tracing::info!(
        league,
        seed,
        seasons,
        clubs,
        league_matches = totals.matches,
        "seasons simulated"
    );
    tracing::info!(
        goals = %per_match(totals.goals, totals.matches),
        chances = %per_match(totals.chances, totals.matches),
        shots_on_target = %per_match(totals.shots_on_target, totals.matches),
        "averages per league match"
    );
    tracing::info!(
        home_wins = %share(totals.home_wins, totals.matches),
        draws = %share(totals.draws, totals.matches),
        away_wins = %share(totals.away_wins, totals.matches),
        "league results in percent"
    );
    let matchup_losses = totals
        .matchup_games
        .saturating_sub(totals.matchup_wins + totals.matchup_draws);
    tracing::info!(
        games = totals.matchup_games,
        favored_wins = %share(totals.matchup_wins, totals.matchup_games),
        draws = %share(totals.matchup_draws, totals.matchup_games),
        favored_losses = %share(matchup_losses, totals.matchup_games),
        "league matches where one tactic beats the other, in percent"
    );
}

pub fn log_squads(clubs: &[Club], metrics: &Metrics, seasons: u32) {
    let squads = &metrics.squads;
    tracing::info!(
        average_starter_condition = %per_match(squads.starter_condition_total, squads.starters_fielded),
        starters_below_80_percent = %share(squads.starters_below_low, squads.starters_fielded),
        "condition at kickoff"
    );
    let club_seasons = u32::try_from(clubs.len()).unwrap_or(u32::MAX) * seasons;
    tracing::info!(
        injuries_per_club_season = %per_match(metrics.totals.injuries, club_seasons),
        average_matches_out = %per_match(metrics.totals.matches_out, metrics.totals.injuries),
        "league injuries"
    );
    log_rotation(squads);
}

fn log_rotation(squads: &SquadMetrics) {
    let mut positions: Vec<Position> = FORMATION.slots().to_vec();
    positions.dedup();
    for position in positions {
        let slots = FORMATION
            .slots()
            .into_iter()
            .filter(|slot| *slot == position)
            .count();
        let mut shares = Vec::new();
        for (club, matches) in &squads.club_matches {
            let mut counts: Vec<u32> = squads
                .starts
                .iter()
                .filter(|((index, slot, _), _)| index == club && *slot == position)
                .map(|(_, count)| *count)
                .collect();
            counts.sort_unstable_by_key(|count| Reverse(*count));
            let top: u32 = counts.iter().take(slots).sum();
            let capacity = matches * u32::try_from(slots).unwrap_or(1);
            shares.push(f64::from(top) / f64::from(capacity.max(1)));
        }
        let count = f64::from(u32::try_from(shares.len()).unwrap_or(1).max(1));
        let average = shares.iter().sum::<f64>() / count * 100.0;
        tracing::info!(
            position = position.code(),
            regular_starters_share = %format!("{average:.1}"),
            "share of matches started by the usual starters"
        );
    }
}

pub fn log_development(clubs: &[Club], metrics: &Metrics, seasons: u32) {
    let club_seasons = u32::try_from(clubs.len()).unwrap_or(u32::MAX) * seasons;
    tracing::info!(
        points_gained_per_club_season = %per_match(metrics.development.improved, club_seasons),
        points_lost_for_lack_of_rhythm_per_club_season = %per_match(metrics.development.declined, club_seasons),
        "overall points gained with xp and lost without playing"
    );
}

pub fn log_youth(clubs: &[Club], metrics: &Metrics, seasons: u32) {
    let youth = &metrics.youth;
    let in_squads: Vec<(usize, &RosterPlayer)> = clubs
        .iter()
        .enumerate()
        .flat_map(|(index, club)| {
            club.roster
                .players()
                .iter()
                .map(move |player| (index, player))
        })
        .filter(|(_, player)| youth.prospects.contains_key(&player.squad.id))
        .collect();

    let mut gains = 0_i32;
    let mut solid = 0_u32;
    for (_, player) in &in_squads {
        let now = player.squad.player.overall().value();
        if let Some(prospect) = youth.prospects.get(&player.squad.id) {
            gains += i32::from(now) - i32::from(prospect.overall);
        }
        if now >= SOLID_PROSPECT {
            solid += 1;
        }
    }
    let kept = u32::try_from(in_squads.len()).unwrap_or(u32::MAX);
    tracing::info!(
        promoted = youth.prospects.len(),
        still_in_squads = kept,
        released_prospects = youth.released_prospects,
        released_other_players = youth.released_others,
        average_gain_of_kept = %format!("{:.2}", f64::from(gains) / f64::from(kept.max(1))),
        kept_at_70_or_more = solid,
        "academy prospects"
    );

    let mut best = in_squads;
    best.sort_by_key(|(_, player)| Reverse(player.squad.player.overall()));
    for (club, player) in best.into_iter().take(TOP_LIST) {
        let Some(prospect) = youth.prospects.get(&player.squad.id) else {
            continue;
        };
        tracing::info!(
            player = %player.squad.player.name(),
            club = club_name(clubs, club),
            position = player.squad.player.positions().primary().code(),
            promoted_in_season = prospect.season + 1,
            seasons_at_club = seasons.saturating_sub(prospect.season),
            from = prospect.overall,
            to = player.squad.player.overall().value(),
            ceiling = prospect.ceiling,
            "best prospect"
        );
    }
}

pub fn log_cup(clubs: &[Club], metrics: &Metrics) {
    let cup: &CupMetrics = &metrics.cup;
    if cup.ties == 0 {
        return;
    }
    tracing::info!(
        ties = cup.ties,
        penalty_shootouts = %share(cup.shootouts, cup.ties),
        better_seed_through = %share(cup.home_through, cup.ties),
        "cup ties in percent"
    );
    let titles: u32 = cup.champion_seeds.iter().sum();
    for (seed, count) in cup.champion_seeds.iter().enumerate() {
        tracing::info!(
            seed = seed + 1,
            titles = count,
            share = %share(*count, titles),
            "cup titles by first half position"
        );
    }
    let mut by_club: BTreeMap<usize, u32> = BTreeMap::new();
    for summary in &metrics.seasons {
        if let Some(champion) = summary.cup_champion {
            *by_club.entry(champion).or_default() += 1;
        }
    }
    let mut ranked: Vec<(usize, u32)> = by_club.into_iter().collect();
    ranked.sort_by_key(|(_, count)| Reverse(*count));
    for (club, count) in ranked.into_iter().take(TOP_LIST) {
        tracing::info!(club = club_name(clubs, club), titles = count, "cup winners");
    }
}

pub fn log_finance(finance: &FinanceMetrics) {
    let seasons = finance.seasons;
    for (rank, ledger) in finance.by_rank.iter().enumerate() {
        tracing::info!(
            rank = rank + 1,
            opening = %millions(ledger.opening, seasons),
            fixed_budget = %millions(ledger.fixed_budget, seasons),
            tickets = %millions(ledger.tickets, seasons),
            sponsorship = %millions(ledger.sponsorship, seasons),
            expenses = %millions(ledger.expenses, seasons),
            league_prize = %millions(ledger.league_prize, seasons),
            cup_prize = %millions(ledger.cup_prize, seasons),
            season_money = %millions(ledger.season_money(), seasons),
            "money per season in millions by final position"
        );
        tracing::info!(
            rank = rank + 1,
            spent = %millions(ledger.purchases, seasons),
            received = %millions(ledger.sales, seasons),
            signings = %per_match(ledger.signings, seasons),
            signings_at_80_or_more = %per_match(ledger.signings_at_80, seasons),
            players_sold = %per_match(ledger.players_sold, seasons),
            dispensed = %per_match(ledger.dispensed, seasons),
            "market per season by final position"
        );
    }
}

pub fn log_market(clubs: &[Club], metrics: &Metrics, pool: &Pool, seasons: u32) {
    let market = &metrics.market;
    for band in Band::ALL {
        let stats = market.by_band.get(&band).copied().unwrap_or_default();
        log_lots(&format!("{band:?}"), &stats);
        tracing::info!(band = ?band, left_in_pool = pool.size(band), "auction pool");
    }
    log_lots("IdleSale", &market.idle_sales);
    let club_seasons = u32::try_from(clubs.len()).unwrap_or(u32::MAX) * seasons;
    tracing::info!(
        dispensed_per_club_season = %per_match(market.dispensed, club_seasons),
        signings_per_club_season = %per_match(u32::try_from(market.signings.len()).unwrap_or(u32::MAX), club_seasons),
        "squad turnover"
    );

    let mut signings: Vec<&Signing> = market.signings.iter().collect();
    signings.sort_by_key(|signing| Reverse(signing.price));
    for signing in signings.into_iter().take(TOP_LIST) {
        tracing::info!(
            season = signing.season + 1,
            player = %signing.name,
            overall = signing.overall,
            origin = ?signing.origin,
            club = club_name(clubs, signing.club),
            seller = signing.seller.map_or("", |seller| club_name(clubs, seller)),
            price = %millions(signing.price, 1),
            "most expensive signing"
        );
    }
}

fn log_lots(kind: &str, stats: &LotStats) {
    tracing::info!(
        kind,
        offered = stats.offered,
        sold = %share(stats.sold, stats.offered),
        average_price = %millions(stats.paid, stats.sold),
        price_over_starting_bid = %ratio(stats.paid, stats.asked),
        "auction lots"
    );
}

#[allow(
    clippy::cast_precision_loss,
    reason = "money values stay far below the largest integer an f64 holds exactly"
)]
fn ratio(part: Money, whole: Money) -> String {
    if whole <= Money::ZERO {
        return "0.00".to_owned();
    }
    format!("{:.2}", part.reais() as f64 / whole.reais() as f64)
}

pub fn log_seasons(clubs: &[Club], metrics: &Metrics) {
    for summary in &metrics.seasons {
        tracing::info!(
            season = summary.season + 1,
            champion = club_name(clubs, summary.champion),
            points = summary.champion_points,
            cup = summary.cup_champion.map_or("", |club| club_name(clubs, club)),
            strongest = %format!("{:.1}", summary.strongest_strength),
            weakest = %format!("{:.1}", summary.weakest_strength),
            strength_points_correlation = %format!("{:.2}", summary.correlation),
            "season"
        );
    }
}

pub fn log_progression(clubs: &[Club], origins: &BTreeMap<PlayerId, Origin>, metrics: &Metrics) {
    let squads = &metrics.squads;
    let mut gains: Vec<(i32, &Origin, u8, u8)> = Vec::new();
    let mut regular_total = 0_i32;
    let mut regular_count = 0_i32;

    for club in clubs {
        for player in club.roster.players() {
            let Some(origin) = origins.get(&player.squad.id) else {
                continue;
            };
            let now = player.squad.player.overall().value();
            let gain = i32::from(now) - i32::from(origin.overall);
            let matches = squads.club_matches.get(&origin.club).copied().unwrap_or(0);
            if squads.starts_of(player.squad.id) * 100 >= matches * REGULAR_STARTER_PERCENT {
                regular_total += gain;
                regular_count += 1;
            }
            gains.push((gain, origin, now, player.progress.ceiling().value()));
        }
    }

    tracing::info!(
        regular_starters = regular_count,
        average_overall_gain = %format!("{:.2}", f64::from(regular_total) / f64::from(regular_count.max(1))),
        "progression of players who started at least half the matches"
    );

    gains.sort_by_key(|(gain, ..)| Reverse(*gain));
    for (gain, origin, now, ceiling) in gains.into_iter().take(TOP_LIST) {
        tracing::info!(
            player = %origin.name,
            club = club_name(clubs, origin.club),
            from = origin.overall,
            to = now,
            gain,
            ceiling,
            "top riser"
        );
    }
}

pub fn log_table(clubs: &[Club], table: &[Standing], seasons: u32) {
    let order = standings::ranking(table);
    let pairs: Vec<(f64, f64)> = clubs
        .iter()
        .zip(table)
        .map(|(club, standing)| (club.initial_strength, f64::from(standing.points())))
        .collect();
    tracing::info!(
        overall_points_correlation = %format!("{:.2}", correlation(&pairs)),
        "initial squad strength versus points over every season"
    );

    let seasons = f64::from(seasons);
    for (rank, index) in order.into_iter().enumerate() {
        let (Some(club), Some(standing)) = (clubs.get(index), table.get(index)) else {
            continue;
        };
        tracing::info!(
            rank = rank + 1,
            club = %club.name,
            points = %format!("{:.1}", f64::from(standing.points()) / seasons),
            won = %format!("{:.1}", f64::from(standing.won) / seasons),
            drawn = %format!("{:.1}", f64::from(standing.drawn) / seasons),
            lost = %format!("{:.1}", f64::from(standing.lost) / seasons),
            goals_for = %format!("{:.1}", f64::from(standing.goals_for) / seasons),
            goals_against = %format!("{:.1}", f64::from(standing.goals_against) / seasons),
            initial_strength = %format!("{:.1}", club.initial_strength),
            "table per season"
        );
    }
}

pub fn average_age(clubs: &[Club]) -> f64 {
    let (total, count) = clubs
        .iter()
        .flat_map(|club| club.roster.players())
        .fold((0_u32, 0_u32), |(total, count), player| {
            (total + u32::from(player.squad.player.age()), count + 1)
        });
    f64::from(total) / f64::from(count.max(1))
}

pub fn log_career(clubs: &[Club], metrics: &Metrics, seasons: u32, initial_age: f64) {
    let career = &metrics.career;
    let club_seasons = u32::try_from(clubs.len()).unwrap_or(u32::MAX) * seasons;
    tracing::info!(
        retired_per_club_season = %per_match(career.retired, club_seasons),
        average_retirement_age = %per_match(career.retired_age_total, career.retired),
        retired_from_auction_pool = career.pool_retired,
        academy_call_ups_per_club_season = %per_match(career.called_up, club_seasons),
        initial_average_age = %format!("{initial_age:.1}"),
        final_average_age = %format!("{:.1}", average_age(clubs)),
        "ageing and retirement"
    );
}
