//! `TargetType 3/4/6` grid AoE target collection for `AutoSkillUse`.

use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::{get_hit_position, get_hit_position2};
use tmclient_common::types::{HeightGridInfo, ItemListEntry, Mob, SpellEntry};
use tmclient_common::world::get_distance;

use crate::area_targets::NodeView;
use crate::arena_soa::{
    CasterState, CombatArenaSoA, CombatSceneState, ENT_CASTLE_ZONE, ENT_DIE, ENT_LARGE_CLASS56, ENT_MERCHANT,
    ENT_PARTY, ENT_SUMMONS,
};
use crate::packets::AttackPacket;

#[inline]
pub(crate) const fn is_target_centered_skill(sk: u8) -> bool {
    matches!(sk, 0 | 7 | 16 | 17 | 23 | 35 | 39 | 51 | 55)
}

#[inline]
pub(crate) const fn grid_radius_for_target_type(target_type: i32) -> i32 {
    match target_type {
        3 => 1,
        4 => 2,
        6 => 3,
        _ => -1,
    }
}

pub(crate) fn push_aoe_dam_entry(
    pkt: &mut AttackPacket,
    target_index: &mut usize,
    node_id: u32,
    over_id: Option<u32>,
    spell: &SpellEntry,
    progress: u16,
) {
    if spell.range == -1 && *target_index == 0 {
        pkt.dam[0].target_id = node_id as u16;
        pkt.dam[0].damage = -2;
        pkt.progress = progress;
        *target_index = 1;
    }
    pkt.dam[*target_index].target_id = node_id as u16;
    pkt.dam[*target_index].damage = -1;
    if over_id == Some(node_id) && *target_index != 0 && matches!(spell.target_type, 3 | 4 | 6) {
        pkt.dam.swap(0, *target_index);
    }
    *target_index += 1;
}

/// `AutoSkillUse` `TargetType 3/4/6` grid AoE scan (`TMFieldScene_AutoSkill.cpp:497-710`).
///
/// Returns `Err(ret_val)` when an early-return gate aborts casting, or `Ok(())` after filling `pkt`.
#[allow(clippy::too_many_arguments)]
pub fn collect_grid_aoe_auto(
    arena: &CombatArenaSoA,
    caster: &CasterState,
    scene: &CombatSceneState,
    over_idx: Option<usize>,
    aim_xz: [f32; 2],
    spec_force: i32,
    skill_idx: u8,
    spell: &SpellEntry,
    mob: &Mob,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    hgrid: HeightGridInfo,
    hmap: &[i8],
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    pkt: &mut AttackPacket,
) -> Result<(), i32> {
    if arena.is_empty() {
        return Err(0);
    }
    let over = over_idx.map(|idx| NodeView::load(arena, idx, scalar_mode, attr_map));
    let mut sx = aim_xz[0] as i32;
    let mut sy = aim_xz[1] as i32;
    if sx == 0
        && sy == 0
        && let Some(ov) = over
    {
        sx = ov.tx;
        sy = ov.ty;
    }
    let my_in_pk = caster.is_in_pk_zone(attr_map);
    let aggr = spell.aggressive == 1;
    let grid_dist = grid_radius_for_target_type(spell.target_type);
    let mut target_index = 0usize;

    let limit = arena.len().min(1001);
    for i in 0..limit {
        let n = NodeView::load(arena, i, scalar_mode, attr_map);
        if is_target_centered_skill(skill_idx) && over.is_none() {
            return Err(0);
        }
        if skill_idx == 79 && over.map(|o| o.id) != Some(n.id) {
            let Some(ov) = over else {
                return Err(0);
            };
            sx = ov.tx;
            sy = ov.ty;
            continue;
        }
        if n.guild != 0 && aggr && (caster.guild == n.guild || scene.ally_guild == n.guild) {
            continue;
        }

        let (x1, y1) = if scene.move_stop.next_x != 0 {
            (scene.move_stop.next_x, scene.move_stop.next_y)
        } else {
            (caster.pos[0] as i32, caster.pos[1] as i32)
        };
        let mut dist_me = get_distance(x1, y1, sx, sy);
        if skill_idx == 0 && dist_me == 2 && (sx == (caster.pos[0] as i32) || sy == (caster.pos[1] as i32)) {
            dist_me = 1;
        }
        if let Some(ov) = over
            && ov.has(ENT_LARGE_CLASS56)
        {
            dist_me = (dist_me - 12).max(0);
        }

        if is_target_centered_skill(skill_idx) || skill_idx == 95 {
            if spell.range != -1 && dist_me > spec_force + spell.range {
                return Err(0);
            }
            if spell.range == -1 {
                let weapon_r = soa.map_or_else(|| get_mob_ability(items, mob, 27), |s| get_mob_ability_soa(s, mob, 27));
                if dist_me > spec_force + weapon_r {
                    return Err(0);
                }
            }
            let mut tx = sx;
            let mut ty = sy;
            get_hit_position(
                caster.pos[0] as i32,
                caster.pos[1] as i32,
                &mut tx,
                &mut ty,
                hgrid,
                hmap,
                8,
            );
            if over.is_some_and(|ov| ov.has(ENT_LARGE_CLASS56)) {
                tx = sx;
                ty = sy;
            }
            if tx != sx || ty != sy {
                return Err(0);
            }
        } else {
            sx = x1;
            sy = y1;
        }

        let dist = get_distance(sx, sy, n.tx, n.ty);
        let mut hit_x = n.tx;
        let mut hit_y = n.ty;
        get_hit_position2(sx, sy, &mut hit_x, &mut hit_y, hgrid, hmap, 8);

        if n.in_pk && aggr {
            if n.has(ENT_PARTY) {
                continue;
            }
            if !scene.pk_enabled {
                if n.is_player()
                    && scene.war_guild != n.guild
                    && (!scene.castle_war || (caster.mantua > 0 && n.mantua == caster.mantua))
                {
                    continue;
                }
                if n.has(ENT_SUMMONS)
                    && ((scene.war_guild != n.guild && n.guild != 0) || n.guild == 0)
                    && (!scene.castle_war
                        || (caster.mantua > 0 && n.mantua == caster.mantua && !n.has(ENT_CASTLE_ZONE)))
                {
                    continue;
                }
                if scene.castle_war && !n.has(ENT_CASTLE_ZONE) && n.is_player() {
                    continue;
                }
                if scene.castle_war && caster.mantua == 3 && (n.is_player() || (n.mantua > 0 && n.mantua != 4)) {
                    continue;
                }
            }
            if caster.mantua > 0
                && n.mantua > 0
                && caster.mantua == n.mantua
                && !scene.pk_enabled
                && (!scene.castle_war || !n.is_player())
            {
                continue;
            }
        }
        if n.id == 0
            || (n.id >= 1000 && !n.has(ENT_PARTY) && !n.has(ENT_SUMMONS) && n.has(ENT_MERCHANT))
            || n.has(ENT_DIE)
            || (n.in_pk && !my_in_pk && !aggr)
        {
            continue;
        }

        if dist <= grid_dist
            && hit_x == n.tx
            && hit_y == n.ty
            && n.id != caster.id
            && (!n.in_town || !aggr)
            && ((!n.is_player() && !n.has(ENT_PARTY) && !n.has(ENT_SUMMONS)) || (n.is_player() && (!aggr || n.in_pk)))
        {
            push_aoe_dam_entry(pkt, &mut target_index, n.id, over.map(|o| o.id), spell, scene.progress);
        }
        if (spell.target_type == 3 && target_index > 7)
            || spell.max_target <= (target_index as i32)
            || target_index >= 13
        {
            break;
        }
    }
    pkt.target_x = sx as u16;
    pkt.target_y = sy as u16;
    Ok(())
}
