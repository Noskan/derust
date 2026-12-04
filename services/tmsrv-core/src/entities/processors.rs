//! `CMob` idle/patrol and battle AI tick processors (`CMob.cpp:55-306`).

use dbsrv_core::prng::W2Rng;

use crate::scores::get_mob_ability;
use crate::tables::effects::EF_RANGE;
use crate::tables::item_list::ItemList;
use crate::tables::{HALFGRIDX, HALFGRIDY, KEFRA_BOSS, MAX_SEGMENT, MAX_USER, MOB_PEACE, USER_PLAY};
use crate::world::get_distance;
use crate::world::grid::MobGrid;
use crate::world::terrain::HeightMap;

use super::ai::{get_enemy_from_view_scalar, get_enemy_from_view_soa, select_target_from_enemy_list, set_segment};
use super::movement::{get_next_pos, get_target_pos};
use super::{MobPosSoA, ServerMob, UserSessionView};

fn is_summon_owner_valid(mobs: &[ServerMob], leader: usize, summoner: usize) -> bool {
    if leader == summoner {
        return true;
    }
    mobs[leader].party_list.iter().any(|&p| p as usize == summoner)
}

/// Evaluates idle/patrol/summon-follow AI tick (`CMob::StandingByProcessor`).
pub fn standing_by_processor(
    mobs: &mut [ServerMob],
    users: &[UserSessionView],
    mob_idx: usize,
    mob_grid: &MobGrid,
    heights: &HeightMap,
    rng: &mut W2Rng,
    soa: Option<&MobPosSoA>,
) -> i32 {
    let mut rt = 0;
    let route_type = mobs[mob_idx].route_type;
    let affect0 = mobs[mob_idx].affect[0].kind;
    if route_type == 5 || affect0 == 24 {
        let face = mobs[mob_idx].mob.equip[0].index;
        let leader = mobs[mob_idx].leader;
        if leader == 0 && (affect0 == 24 || (315..=345).contains(&face)) {
            return rt | 0x100;
        }
        if leader <= 0 || leader as usize >= MAX_USER {
            return rt | 1;
        }
        if affect0 == 24 || (315..=345).contains(&face) {
            let summoner = mobs[mob_idx].summoner;
            if summoner <= 0 || summoner as usize >= MAX_USER {
                return rt | 1;
            }
            if !is_summon_owner_valid(mobs, leader as usize, summoner as usize)
                || users.get(summoner as usize).is_none_or(|u| u.mode != USER_PLAY)
            {
                return rt | 1;
            }
            let sum_x = mobs[summoner as usize].target_x;
            let sum_y = mobs[summoner as usize].target_y;
            let distance = get_distance(mobs[mob_idx].target_x, mobs[mob_idx].target_y, sum_x, sum_y);
            if distance >= 13 {
                mobs[mob_idx].next_x = sum_x;
                mobs[mob_idx].next_y = sum_y;
                return rt | 0x02;
            }
            if !(5..=12).contains(&distance) {
                return rt;
            }
            mobs[mob_idx].segment_x = sum_x;
            mobs[mob_idx].segment_y = sum_y;
            get_target_pos(mobs, mob_idx, summoner as usize, mob_grid, heights, rng, soa.is_some());
            return rt | 0x01;
        }
        return rt | 1;
    }

    if mobs[mob_idx].leader == 0 {
        let enemy = match soa {
            Some(s) => get_enemy_from_view_soa(mob_idx, mobs, s, mob_grid),
            None => get_enemy_from_view_scalar(mob_idx, mobs, mob_grid),
        };
        let m = &mobs[mob_idx];
        if enemy != 0
            && m.target_x <= m.segment_x + HALFGRIDX
            && m.target_x >= m.segment_x - HALFGRIDX
            && m.target_y >= m.segment_y - HALFGRIDY
            && m.target_y <= m.segment_y + HALFGRIDY
        {
            return enemy | 0x1000_0000;
        }
    }

    if mobs[mob_idx].route_type == 6
        && mobs[mob_idx].target_x == mobs[mob_idx].segment_x
        && mobs[mob_idx].target_y == mobs[mob_idx].segment_y
    {
        return 0;
    }

    if mobs[mob_idx].segment_x == mobs[mob_idx].target_x && mobs[mob_idx].segment_y == mobs[mob_idx].target_y {
        let m = &mut mobs[mob_idx];
        if m.segment_progress == 4 && m.route_type == 3 {
            if m.wait_sec <= 0 {
                return 0x1_0000;
            }
            m.wait_sec -= 6;
            return 0;
        }
        if m.wait_sec <= 0 || m.route_type == 6 {
            if m.segment_progress < 0 || m.segment_progress >= MAX_SEGMENT as i32 {
                m.segment_progress = 0;
            }
            let seg = m.segment_wait[m.segment_progress as usize];
            if seg > 0 {
                m.wait_sec = seg;
                return 0;
            }
        } else {
            m.wait_sec -= 6;
            if m.wait_sec > 0 {
                if (m.route_type != 0 && m.target_x != m.segment_list_x[0]) || m.target_y != m.segment_list_y[0] {
                    if (m.mob.base_score.attack_run & 0xF) != 0 {
                        return rt | 0x10;
                    }
                    return 0;
                }
                return 0;
            }
            m.wait_sec = 0;
        }
        let seg_res = set_segment(mobs, mob_idx);
        if seg_res == 1 {
            return 0;
        }
        if seg_res == 2 || seg_res == 0x10 {
            return rt | 1;
        }
    }

    get_next_pos(mobs, mob_idx, false, mob_grid, heights, rng, soa.is_some());
    if mobs[mob_idx].next_x != mobs[mob_idx].target_x || mobs[mob_idx].next_y != mobs[mob_idx].target_y {
        rt |= 1;
        rt
    } else {
        set_segment(mobs, mob_idx);
        rt
    }
}

/// Evaluates combat tick: target re-selection, summon tether, leash, and range (`CMob::BattleProcessor`).
pub fn battle_processor(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    mob_grid: &MobGrid,
    heights: &HeightMap,
    list: &ItemList,
    rng: &mut W2Rng,
    soa: Option<&MobPosSoA>,
) -> i32 {
    select_target_from_enemy_list(mobs, mob_idx, soa);
    let target = mobs[mob_idx].current_target;
    if target == 0 {
        mobs[mob_idx].mode = MOB_PEACE;
        return 0;
    }

    if mobs[mob_idx].route_type == 5 {
        let leader = mobs[mob_idx].leader;
        if leader <= 0 || leader as usize >= MAX_USER {
            return 32;
        }
        let summoner = mobs[mob_idx].summoner;
        if summoner <= 0 || summoner as usize >= MAX_USER {
            return 256;
        }
        if !is_summon_owner_valid(mobs, leader as usize, summoner as usize) {
            return 256;
        }
        let sx = mobs[summoner as usize].target_x;
        let sy = mobs[summoner as usize].target_y;
        if get_distance(mobs[mob_idx].target_x, mobs[mob_idx].target_y, sx, sy) >= 20 {
            mobs[mob_idx].next_x = sx;
            mobs[mob_idx].next_y = sy;
            return 2;
        }
    }

    if i32::from(mobs[mob_idx].mob.base_score.int_stat) < i32::from(rng.next_u16()) % 100 {
        return 0x01_0000;
    }

    let base_dex = i32::from(mobs[mob_idx].mob.base_score.dex_stat);
    let tx = mobs[target as usize].target_x;
    let ty = mobs[target as usize].target_y;
    let range = if mobs[mob_idx].generate_index == KEFRA_BOSS {
        25
    } else {
        get_mob_ability(&mobs[mob_idx].mob, EF_RANGE, list)
    };
    let cur_x = mobs[mob_idx].target_x;
    let cur_y = mobs[mob_idx].target_y;
    let dis = get_distance(cur_x, cur_y, tx, ty);

    let m = &mut mobs[mob_idx];
    if m.route_type != 5
        && (cur_x > m.segment_x + HALFGRIDX
            || cur_x < m.segment_x - HALFGRIDX
            || cur_y > m.segment_y + HALFGRIDY
            || cur_y < m.segment_y - HALFGRIDY)
    {
        m.current_target = 0;
        m.enemy_list.fill(0);
        m.mode = MOB_PEACE;
        get_next_pos(mobs, mob_idx, true, mob_grid, heights, rng, soa.is_some());
        let mm = &mobs[mob_idx];
        return if mm.next_x == mm.target_x && mm.next_y == mm.target_y {
            0
        } else {
            16
        };
    }

    if dis <= range {
        let roll = i32::from(rng.next_u16()) % 100;
        if range >= 4 && dis <= 4 && roll > base_dex {
            return 256;
        }
        return 4096;
    }
    1
}
