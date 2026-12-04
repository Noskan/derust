//! Deterministic B4 bot persona planning (`make_plans`).

use crate::rng::BotRng;
use crate::world::World;

const TIERS: [(i32, i32); 5] = [(1, 34), (35, 99), (100, 199), (200, 299), (300, 398)];
pub const CAMP_X: i32 = 2112;
pub const CAMP_Y: i32 = 2042;

/// Deterministic character & hunting plan for a single load bot.
#[derive(Debug, Clone)]
pub struct Plan {
    pub index: usize,
    pub account: String,
    pub password: String,
    pub numeric: String,
    pub name: String,
    pub cls: usize,
    pub level: i32,
    pub city: usize,
    pub spot: Option<usize>,
    pub buddy: Option<usize>,
    pub daredevil: bool,
}

#[inline]
fn chebyshev(x1: i32, y1: i32, x2: i32, y2: i32) -> i32 {
    (x1 - x2).abs().max((y1 - y2).abs())
}

fn choose_spot(w: &World, level: i32, daredevil: bool, rng: &mut BotRng) -> Option<usize> {
    let camp = level - 1 < w.free_exp;
    let (lo, hi) = if daredevil { (1.0, 1.6) } else { (0.25, 0.7) };
    let mut near = Vec::new();
    let mut far = Vec::new();

    for (i, s) in w.spots.iter().enumerate() {
        if w.forbidden(s.x, s.y, level - 1) {
            continue;
        }
        let ratio = f64::from(s.level) / f64::from(level.max(1));
        if ratio < lo || ratio > hi {
            continue;
        }
        let d = if camp {
            chebyshev(s.x, s.y, CAMP_X, CAMP_Y)
        } else {
            w.cities
                .iter()
                .take(4)
                .map(|c| chebyshev(s.x, s.y, c.start_x, c.start_y))
                .min()
                .unwrap_or(i32::MAX)
        };
        if d <= if camp { 250 } else { 600 } {
            near.push(i);
        } else {
            far.push(i);
        }
    }

    let pool = if !near.is_empty() { &near } else { &far };
    if !pool.is_empty() {
        return Some(pool[rng.range_usize(pool.len())]);
    }

    let target_lvl = if daredevil { level } else { level / 2 };
    let mut best = None;
    let mut best_diff = i32::MAX;
    for (i, s) in w.spots.iter().enumerate() {
        let diff = (s.level - target_lvl).abs();
        if !w.forbidden(s.x, s.y, level - 1) && diff < best_diff {
            best_diff = diff;
            best = Some(i);
        }
    }
    best
}

fn nearest_city(w: &World, x: i32, y: i32) -> usize {
    w.cities
        .iter()
        .take(4)
        .enumerate()
        .min_by_key(|(_, c)| chebyshev(x, y, c.start_x, c.start_y))
        .map_or(0, |(idx, _)| idx)
}

/// Generates deterministic plans for bots `first..first + count` from `seed`.
///
/// Each pair `(2k, 2k+1)` shares its level tier and hunting spot regardless of `count`.
#[must_use]
pub fn make_plans(w: &World, first: usize, count: usize, seed: u64) -> Vec<Plan> {
    let mut out = Vec::with_capacity(count);
    for i in first..first + count {
        let pair = (i / 2) as u64;
        let mut pair_rng = BotRng::new(
            seed.wrapping_mul(2_654_435_761)
                .wrapping_add(pair.wrapping_mul(40_503))
                .wrapping_add(17),
        );
        let mut rng = BotRng::new(
            seed.wrapping_mul(2_246_822_519)
                .wrapping_add((i as u64).wrapping_mul(3_266_489_917))
                .wrapping_add(5),
        );

        let (lo, hi) = TIERS[(pair as usize) % TIERS.len()];
        let base_level = lo + pair_rng.range_i32(hi - lo + 1);
        let cls = rng.range_usize(4);
        let level = (base_level + rng.range_i32(5) - 2).clamp(lo, hi);

        let raw_buddy = if i.is_multiple_of(2) {
            Some(i + 1)
        } else {
            i.checked_sub(1)
        };
        let buddy = raw_buddy.filter(|&b| b >= first && b < first + count);
        let daredevil = pair_rng.range_i32(10) == 0;

        let mut spot_rng = BotRng::new(seed.wrapping_mul(97).wrapping_add(pair.wrapping_mul(7_919)));
        let spot = choose_spot(w, base_level, daredevil, &mut spot_rng);
        let city = spot.map_or(0, |idx| nearest_city(w, w.spots[idx].x, w.spots[idx].y));

        out.push(Plan {
            index: i,
            account: format!("LB{i:05}"),
            password: format!("carga{i:05}"),
            numeric: "1234".to_owned(),
            name: format!("Lb{i:05}"),
            cls,
            level,
            city,
            spot,
            buddy,
            daredevil,
        });
    }
    out
}
