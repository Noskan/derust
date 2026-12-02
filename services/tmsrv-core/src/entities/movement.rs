//! `CMob` waypoint & tactical movement functions (`CMob.cpp:867-1042,1164-1237`).

use dbsrv_core::prng::W2Rng;

use crate::combat::get_speed;
use crate::tables::{MAX_ROUTE, MH, SECBATTLE};
use crate::world::grid::MobGrid;
use crate::world::terrain::HeightMap;

use super::ServerMob;

#[inline]
fn find_mob_cell(mob_grid: &MobGrid, heights: &HeightMap, x: &mut i32, y: &mut i32, use_soa: bool) -> bool {
    if use_soa {
        mob_grid.find_empty_soa(0, x, y, heights)
    } else {
        mob_grid.find_empty(0, x, y, heights)
    }
}

fn resolve_route_to_dest(
    last: (i32, i32),
    mut next: (i32, i32),
    distance: i32,
    mob_grid: &MobGrid,
    heights: &HeightMap,
    use_soa: bool,
    find_initial: bool,
) -> (i32, i32, [u8; MAX_ROUTE]) {
    let mut route = [0u8; MAX_ROUTE];
    if find_initial {
        let _ = find_mob_cell(mob_grid, heights, &mut next.0, &mut next.1, use_soa);
    }

    let mut dis = distance;
    while dis >= 0 {
        let (_, r) = heights.compute_route(last.0, last.1, &mut next.0, &mut next.1, dis, MH);
        route = r;
        if mob_grid.get(next.0, next.1) == 0 {
            break;
        }
        if dis != distance {
            let _ = find_mob_cell(mob_grid, heights, &mut next.0, &mut next.1, use_soa);
            let (_, r2) = heights.compute_route(last.0, last.1, &mut next.0, &mut next.1, dis, MH);
            route = r2;
            if mob_grid.get(next.0, next.1) == 0 {
                break;
            }
        }
        dis -= 1;
    }

    if dis == -1 || route[0] == 0 {
        route[0] = 0;
        (last.0, last.1, route)
    } else {
        (next.0, next.1, route)
    }
}

/// Steps away from target `tz` along terrain (`CMob::GetTargetPosDistance`).
pub fn get_target_pos_distance(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    tz: usize,
    mob_grid: &MobGrid,
    heights: &HeightMap,
    rng: &mut W2Rng,
    use_soa: bool,
) {
    if (mobs[mob_idx].mob.base_score.attack_run & 0xF) == 0 {
        let m = &mut mobs[mob_idx];
        m.next_x = m.target_x;
        m.next_y = m.target_y;
        return;
    }

    let speed = get_speed(&mobs[mob_idx].mob.current_score);
    let distance = ((speed * SECBATTLE) / 4).min(MAX_ROUTE as i32 - 1);
    let last_x = mobs[mob_idx].target_x;
    let last_y = mobs[mob_idx].target_y;
    let tz_x = mobs[tz].target_x;
    let tz_y = mobs[tz].target_y;

    let mut next_x = last_x;
    let mut next_y = last_y;
    if tz_x > last_x {
        next_x -= 1 + (i32::from(rng.next_u16()) % 2);
    } else if tz_x < last_x {
        next_x += 1 + (i32::from(rng.next_u16()) % 2);
    }
    if tz_y > last_y {
        next_y -= 1 + (i32::from(rng.next_u16()) % 2);
    } else if tz_y < last_y {
        next_y += 1 + (i32::from(rng.next_u16()) % 2);
    }

    let (fx, fy, route) = resolve_route_to_dest(
        (last_x, last_y),
        (next_x, next_y),
        distance,
        mob_grid,
        heights,
        use_soa,
        true,
    );
    let m = &mut mobs[mob_idx];
    m.last_x = last_x;
    m.last_y = last_y;
    m.next_x = fx;
    m.next_y = fy;
    m.route = route;
}

/// Computes a short random wander route (`CMob::GetRandomPos`).
pub fn get_random_pos(mob: &mut ServerMob, mob_grid: &MobGrid, heights: &HeightMap, rng: &mut W2Rng, use_soa: bool) {
    if (mob.mob.base_score.attack_run & 15) == 0 {
        mob.next_x = mob.target_x;
        mob.next_y = mob.target_y;
        return;
    }
    let speed = get_speed(&mob.mob.current_score);
    let distance = ((speed * SECBATTLE) / 4).min(MAX_ROUTE as i32 - 1);
    let last_x = mob.target_x;
    let last_y = mob.target_y;
    let next_x = last_x + (i32::from(rng.next_u16()) % 5) - 3;
    let next_y = last_y + (i32::from(rng.next_u16()) % 5) - 3;

    let (fx, fy, route) = resolve_route_to_dest(
        (last_x, last_y),
        (next_x, next_y),
        distance,
        mob_grid,
        heights,
        use_soa,
        true,
    );
    mob.last_x = last_x;
    mob.last_y = last_y;
    mob.route = route;
    if route[0] == 0 {
        mob.next_x = mob.target_x + (i32::from(rng.next_u16()) % 5) - 3;
        mob.next_y = mob.target_y + (i32::from(rng.next_u16()) % 5) - 3;
    } else {
        mob.next_x = fx;
        mob.next_y = fy;
    }
}

/// Moves toward target `tz` (`CMob::GetTargetPos`).
pub fn get_target_pos(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    tz: usize,
    mob_grid: &MobGrid,
    heights: &HeightMap,
    _rng: &mut W2Rng,
    use_soa: bool,
) {
    let face = mobs[mob_idx].mob.equip[0].index;
    if face == 219 || face == 220 {
        let m = &mut mobs[mob_idx];
        m.next_x = m.target_x;
        m.next_y = m.target_y;
        return;
    }
    let tx_target = mobs[tz].target_x - 1;
    let ty_target = mobs[tz].target_y - 1;
    if (mobs[mob_idx].mob.base_score.attack_run & 15) == 0 {
        mobs[mob_idx].next_x = tx_target;
        mobs[mob_idx].next_y = ty_target;
        return;
    }

    let speed = get_speed(&mobs[mob_idx].mob.current_score) + 2;
    let distance = ((speed * SECBATTLE) / 4).min(MAX_ROUTE as i32 - 1);
    let last_x = mobs[mob_idx].target_x;
    let last_y = mobs[mob_idx].target_y;
    let (fx, fy, route) = resolve_route_to_dest(
        (last_x, last_y),
        (tx_target, ty_target),
        distance,
        mob_grid,
        heights,
        use_soa,
        true,
    );
    let m = &mut mobs[mob_idx];
    m.last_x = last_x;
    m.last_y = last_y;
    m.next_x = fx;
    m.next_y = fy;
    m.route = route;
}

/// Advances toward current patrol `segment_x/y` (`CMob::GetNextPos`).
pub fn get_next_pos(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    battle: bool,
    mob_grid: &MobGrid,
    heights: &HeightMap,
    _rng: &mut W2Rng,
    use_soa: bool,
) {
    let m = &mobs[mob_idx];
    let face = m.mob.equip[0].index;
    if face == 219
        || face == 220
        || m.generate_index == crate::tables::KEFRA_BOSS
        || (m.mob.base_score.attack_run & 0xF) == 0
    {
        let mm = &mut mobs[mob_idx];
        mm.next_x = mm.target_x;
        mm.next_y = mm.target_y;
        return;
    }

    let speed = get_speed(&m.mob.current_score);
    let mut distance = ((speed * SECBATTLE) / 4).min(MAX_ROUTE as i32 - 1);
    if !battle {
        let base_str = i32::from(m.mob.base_score.str_stat);
        if distance > base_str {
            distance = base_str;
        }
    }

    let last_x = m.target_x;
    let last_y = m.target_y;
    let mut next_x = m.segment_x;
    let mut next_y = m.segment_y;
    let _ = find_mob_cell(mob_grid, heights, &mut next_x, &mut next_y, use_soa);
    if next_x == -1 {
        let mm = &mut mobs[mob_idx];
        mm.last_x = last_x;
        mm.last_y = last_y;
        mm.next_x = next_x;
        mm.next_y = next_y;
        return;
    }

    let (fx, fy, route) = resolve_route_to_dest(
        (last_x, last_y),
        (next_x, next_y),
        distance,
        mob_grid,
        heights,
        use_soa,
        false,
    );
    let mm = &mut mobs[mob_idx];
    mm.last_x = last_x;
    mm.last_y = last_y;
    mm.next_x = fx;
    mm.next_y = fy;
    mm.route = route;
}
