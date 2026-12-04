//! `CMob` AI patrol segments, view scans, and target selection (`CMob.cpp:383-606,1239-1289`).

use crate::tables::world_tables::CLAN_TABLE;
use crate::tables::{
    HALFGRIDX, HALFGRIDY, KEFRA_BOSS, MAX_ENEMY, MAX_GRIDX, MAX_GRIDY, MAX_LEVEL, MAX_MOB, MAX_SEGMENT, MAX_USER,
    MOB_EMPTY, MOB_PEACE,
};
use crate::world::get_distance;
use crate::world::grid::MobGrid;

use super::{MobPosSoA, ServerMob};

/// Advances patrol waypoint along `SegmentListX/Y` safely (`CMob.cpp::SetSegment`).
pub fn set_segment(mobs: &mut [ServerMob], mob_idx: usize) -> i32 {
    let route_type = mobs[mob_idx].route_type;
    if route_type == 6 {
        let m = &mut mobs[mob_idx];
        m.segment_progress = 0;
        m.segment_direction = 0;
        m.segment_x = m.segment_list_x[0];
        m.segment_y = m.segment_list_y[0];
        m.wait_sec = 0;
        return 0;
    }
    if !(0..=4).contains(&route_type) {
        return 0;
    }

    let mut iterator = 0;
    for _ in 0..32 {
        let m = &mut mobs[mob_idx];
        if m.segment_direction == 0 {
            m.segment_progress += 1;
        } else {
            m.segment_progress -= 1;
        }

        if m.segment_progress == -1 {
            match m.route_type {
                0 | 3 => {
                    m.segment_progress = 0;
                    m.segment_direction = 0;
                    iterator = 2;
                    break;
                }
                1 | 2 => {
                    m.segment_progress = 0;
                    m.segment_direction = 0;
                }
                4 => {
                    m.segment_progress = 0;
                    break;
                }
                _ => break,
            }
            continue;
        }

        if m.segment_progress == MAX_SEGMENT as i32 {
            match m.route_type {
                0 => {
                    m.segment_progress = 4;
                    m.mode = MOB_PEACE;
                    m.mob.base_score.merchant = m.mob.merchant;
                    iterator = 1;
                    break;
                }
                1 => {
                    m.segment_progress = 0;
                    iterator = 2;
                    break;
                }
                2 | 3 => {
                    m.segment_progress = 4;
                    m.segment_direction = 1;
                }
                4 => {
                    m.segment_progress = -1;
                }
                _ => break,
            }
            continue;
        }

        if m.segment_progress >= 0
            && (m.segment_progress as usize) < MAX_SEGMENT
            && m.segment_list_x[m.segment_progress as usize] == 0
        {
            continue;
        }
        iterator = 0;
        break;
    }

    let m = &mut mobs[mob_idx];
    if m.segment_progress < 0 || (m.segment_progress as usize) >= MAX_SEGMENT {
        m.segment_progress = 0;
    }
    let seg = m.segment_progress as usize;
    m.segment_x = m.segment_list_x[seg];
    m.segment_y = m.segment_list_y[seg];
    m.wait_sec = 0;
    iterator
}

#[inline]
fn clan_idx(c: i8) -> Option<usize> {
    (0..9).contains(&c).then_some(c as usize)
}

#[inline]
fn enemy_candidate_ok(tmob: usize, my_clan: usize, mobs: &[ServerMob]) -> bool {
    if tmob == 0 || tmob >= MAX_MOB || tmob >= mobs.len() {
        return false;
    }
    let target = &mobs[tmob];
    if target.mob.current_score.hp <= 0 || target.mode == MOB_EMPTY {
        return false;
    }
    if tmob < MAX_USER && (target.mob.rsv & 0x10) != 0 {
        return false;
    }
    let Some(target_clan) = clan_idx(target.mob.clan) else {
        return false;
    };
    CLAN_TABLE[my_clan][target_clan] == 0
}

#[inline]
fn enemy_candidate_ok_soa(tmob: usize, my_clan: usize, soa: &MobPosSoA) -> bool {
    if tmob == 0 || tmob >= MAX_MOB || tmob >= soa.hp.len() {
        return false;
    }
    if soa.hp[tmob] <= 0 || soa.mode[tmob] == MOB_EMPTY {
        return false;
    }
    if tmob < MAX_USER && (soa.rsv[tmob] & 0x10) != 0 {
        return false;
    }
    let Some(target_clan) = clan_idx(soa.clan[tmob]) else {
        return false;
    };
    CLAN_TABLE[my_clan][target_clan] == 0
}

/// Scans 9×9 (or 16×16 for clans 7/8) view window for the first hostile mob (`CMob::GetEnemyFromView`).
#[must_use]
pub fn get_enemy_from_view_scalar(mob_idx: usize, mobs: &[ServerMob], mob_grid: &MobGrid) -> i32 {
    let m = &mobs[mob_idx];
    let Some(my_clan) = clan_idx(m.mob.clan) else {
        return 0;
    };
    let (size_x, size_y, off_x, off_y) = if m.mob.clan == 7 || m.mob.clan == 8 {
        (HALFGRIDX, HALFGRIDY, 6, 6)
    } else {
        (9, 9, 4, 4)
    };
    let sx1 = m.target_x - off_x;
    let sy1 = m.target_y - off_y;
    let sx2 = sx1 + size_x;
    let sy2 = sy1 + size_y;
    for y in sy1..sy2 {
        if y < 0 || y >= MAX_GRIDY as i32 {
            continue;
        }
        if let Some(row) = mob_grid.row_slice(y, sx1, sx2) {
            for (dx, &cell) in row.iter().enumerate() {
                if cell == 0 {
                    continue;
                }
                let x = sx1 + dx as i32;
                if (x != m.target_x || y != m.target_y) && enemy_candidate_ok(usize::from(cell), my_clan, mobs) {
                    return i32::from(cell);
                }
            }
        } else {
            for x in sx1..sx2 {
                if x < 0 || x >= MAX_GRIDX as i32 || (x == m.target_x && y == m.target_y) {
                    continue;
                }
                let tmob = usize::from(mob_grid.get(x, y));
                if enemy_candidate_ok(tmob, my_clan, mobs) {
                    return tmob as i32;
                }
            }
        }
    }
    0
}

/// Chunk-accelerated SoA view scan matching [`get_enemy_from_view_scalar`] identically.
#[must_use]
pub fn get_enemy_from_view_soa(mob_idx: usize, mobs: &[ServerMob], soa: &MobPosSoA, mob_grid: &MobGrid) -> i32 {
    let m = &mobs[mob_idx];
    let Some(my_clan) = clan_idx(m.mob.clan) else {
        return 0;
    };
    let (size_x, size_y, off_x, off_y) = if m.mob.clan == 7 || m.mob.clan == 8 {
        (HALFGRIDX, HALFGRIDY, 6, 6)
    } else {
        (9, 9, 4, 4)
    };
    let sx1 = m.target_x - off_x;
    let sy1 = m.target_y - off_y;
    let sx2 = sx1 + size_x;
    let sy2 = sy1 + size_y;

    if sx1 >= mob_grid.pos_x()
        && sx2 <= mob_grid.pos_x() + mob_grid.width()
        && sy1 >= mob_grid.pos_y()
        && sy2 <= mob_grid.pos_y() + mob_grid.height()
    {
        let mw = mob_grid.width() as usize;
        let lx0 = (sx1 - mob_grid.pos_x()) as usize;
        let span = (sx2 - sx1) as usize;
        let cells = mob_grid.cells();
        for y in sy1..sy2 {
            let base = ((y - mob_grid.pos_y()) as usize) * mw + lx0;
            let row = &cells[base..base + span];
            let (chunks, rem) = row.as_chunks::<8>();
            let mut dx = 0i32;
            for chunk in chunks {
                if *chunk != [0; 8] {
                    for &cell in chunk {
                        let wx = sx1 + dx;
                        if cell != 0
                            && (wx != m.target_x || y != m.target_y)
                            && enemy_candidate_ok_soa(usize::from(cell), my_clan, soa)
                        {
                            return i32::from(cell);
                        }
                        dx += 1;
                    }
                } else {
                    dx += 8;
                }
            }
            for &cell in rem {
                let wx = sx1 + dx;
                if cell != 0
                    && (wx != m.target_x || y != m.target_y)
                    && enemy_candidate_ok_soa(usize::from(cell), my_clan, soa)
                {
                    return i32::from(cell);
                }
                dx += 1;
            }
        }
        return 0;
    }

    for y in sy1..sy2 {
        if y < 0 || y >= MAX_GRIDY as i32 {
            continue;
        }
        for x in sx1..sx2 {
            if x < 0 || x >= MAX_GRIDX as i32 || (x == m.target_x && y == m.target_y) {
                continue;
            }
            let tmob = usize::from(mob_grid.get(x, y));
            if enemy_candidate_ok_soa(tmob, my_clan, soa) {
                return tmob as i32;
            }
        }
    }
    0
}

/// Selects the nearest valid enemy from `mobs[mob_idx].enemy_list` (`CMob::SelectTargetFromEnemyList`).
pub fn select_target_from_enemy_list(mobs: &mut [ServerMob], mob_idx: usize, soa: Option<&MobPosSoA>) {
    mobs[mob_idx].current_target = 0;
    let mut dists = [MAX_USER as i32; MAX_ENEMY];
    let clan = mobs[mob_idx].mob.clan;
    let tx = mobs[mob_idx].target_x;
    let ty = mobs[mob_idx].target_y;
    let mut dis = if matches!(clan, 4 | 7 | 8) { 12 } else { 6 };
    if (tx / 128) < 12 && (ty / 128) > 25 {
        dis = 8;
    }
    if mobs[mob_idx].generate_index == KEFRA_BOSS {
        dis = HALFGRIDX;
    }

    for (i, dist_slot) in dists.iter_mut().enumerate() {
        let myenemy = mobs[mob_idx].enemy_list[i] as usize;
        if myenemy == 0 || myenemy >= mobs.len() {
            continue;
        }
        let (e_mode, e_hp, e_rsv, e_lvl, e_merch, ex, ey) = if let Some(s) = soa {
            (
                s.mode[myenemy],
                s.hp[myenemy],
                s.rsv[myenemy],
                i32::from(s.level[myenemy]),
                s.merchant[myenemy],
                s.pos_x[myenemy],
                s.pos_y[myenemy],
            )
        } else {
            let em = &mobs[myenemy];
            (
                em.mode,
                em.mob.current_score.hp,
                em.mob.rsv,
                i32::from(em.mob.base_score.level),
                em.mob.merchant,
                em.target_x,
                em.target_y,
            )
        };
        if e_mode == MOB_EMPTY || e_hp <= 0 {
            mobs[mob_idx].enemy_list[i] = 0;
            continue;
        }
        if myenemy < MAX_USER && ((e_rsv & 0x10) != 0 || (e_lvl > MAX_LEVEL && (e_merch & 1) == 0)) {
            mobs[mob_idx].enemy_list[i] = 0;
            continue;
        }
        if ex >= tx - dis && ex <= tx + dis && ey >= ty - dis && ey <= ty + dis {
            let mut d = get_distance(tx, ty, ex, ey);
            if myenemy > MAX_USER {
                d += 2;
            }
            *dist_slot = d;
        } else {
            mobs[mob_idx].enemy_list[i] = 0;
        }
    }

    let mut best = MAX_USER as i32;
    let mut next_enemy = 0i16;
    for (i, &d) in dists.iter().enumerate() {
        let eid = mobs[mob_idx].enemy_list[i];
        if eid != 0 && best >= d {
            next_enemy = eid;
            best = d;
        }
    }
    mobs[mob_idx].current_target = if best == MAX_USER as i32 { 0 } else { next_enemy };
}
