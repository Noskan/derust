//! `TargetType 3/4/6` grid AoE target collection for manual `SkillUse`.

use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::{get_hit_position, get_hit_position2};
use tmclient_common::types::{HeightGridInfo, ItemListEntry, Mob, SpellEntry};
use tmclient_common::world::get_distance;

use crate::area_grid::{grid_radius_for_target_type, is_target_centered_skill, push_aoe_dam_entry};
use crate::area_targets::NodeView;
use crate::arena_soa::{
    CasterState, CombatArenaSoA, CombatSceneState, ENT_CASTLE_ZONE, ENT_DIE, ENT_LARGE_CLASS56, ENT_MERCHANT,
    ENT_PARTY, ENT_SUMMONS,
};
use crate::packets::AttackPacket;
use crate::rules::approach_target_coords;

/// `SkillUse` `TargetType 3/4/6` grid AoE scan (`TMFieldScene_Combat.cpp:645-670, 738-962, 1134-1368`).
#[allow(clippy::too_many_arguments)]
pub fn collect_grid_aoe_manual(
    arena: &CombatArenaSoA,
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    over_idx: Option<usize>,
    aim_xz: [f32; 2],
    server_time: u32,
    b_moving: bool,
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
        return Err(1);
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

    let limit = arena.len().min(1000);
    for i in 0..limit {
        let n = NodeView::load(arena, i, scalar_mode, attr_map);
        if is_target_centered_skill(skill_idx) {
            let Some(ov) = over else {
                return Err(1);
            };
            sx = ov.tx;
            sy = ov.ty;
        }
        if skill_idx == 95 && over.map(|o| o.id) != Some(n.id) {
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

        let (mx, my) = if scene.move_stop.next_x != 0 {
            (scene.move_stop.next_x, scene.move_stop.next_y)
        } else {
            (caster.pos[0] as i32, caster.pos[1] as i32)
        };
        let mut dist_me = get_distance(mx, my, sx, sy);
        if skill_idx == 0 && dist_me == 2 && (sx == (caster.pos[0] as i32) || sy == (caster.pos[1] as i32)) {
            dist_me = 1;
        }
        if over.is_some_and(|ov| ov.has(ENT_LARGE_CLASS56)) {
            dist_me = (dist_me - 12).max(0);
        }

        if is_target_centered_skill(skill_idx) || matches!(skill_idx, 79 | 97) {
            if spell.range != -1 && dist_me > spec_force + spell.range {
                if matches!(skill_idx, 35 | 39 | 97) || !b_moving || !scene.has_ground {
                    return Err(0);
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
                if tx != sx || ty != sy {
                    return Err(0);
                }
                if (aim_xz[0] - caster.pos[0]).abs() == 0.0 && (aim_xz[1] - caster.pos[1]).abs() == 0.0 {
                    return Err(1);
                }
                caster.has_move_skill_target = over.is_some();
                scene.last_set_target_time = server_time;
                if caster.cant_move != 0 {
                    return Err(0);
                }
                let Some(ov) = over else {
                    return Err(0);
                };
                let Some(next) = approach_target_coords(mx, my, ov.tx, ov.ty, spec_force + spell.range) else {
                    return Err(1);
                };
                scene.vec_my_next = next;
                return Err(0);
            }
            if skill_idx == 35
                && let Some(ov) = over
                && (ov.is_player() || ov.has(ENT_PARTY))
                && aggr
                && !ov.in_pk
            {
                return Err(1);
            }
            if spell.range == -1 {
                let wr = soa.map_or_else(|| get_mob_ability(items, mob, 27), |s| get_mob_ability_soa(s, mob, 27));
                if dist_me > spec_force + wr {
                    return Err(1);
                }
            }
            let mut dtx = sx;
            let mut dty = sy;
            get_hit_position(
                caster.pos[0] as i32,
                caster.pos[1] as i32,
                &mut dtx,
                &mut dty,
                hgrid,
                hmap,
                8,
            );
            if over.is_some_and(|ov| ov.has(ENT_LARGE_CLASS56)) {
                dtx = sx;
                dty = sy;
            }
            if dtx != sx || dty != sy {
                return Err(1);
            }
        } else {
            sx = mx;
            sy = my;
        }

        let dist = get_distance(sx, sy, n.tx, n.ty);
        let mut hit_x = n.tx;
        let mut hit_y = n.ty;
        get_hit_position2(sx, sy, &mut hit_x, &mut hit_y, hgrid, hmap, 8);

        if n.in_pk && aggr {
            if n.is_player()
                && !scene.pk_enabled
                && scene.war_guild != n.guild
                && (!scene.castle_war || (caster.mantua > 0 && n.mantua == caster.mantua))
            {
                continue;
            }
            if scene.pk_enabled
                && scene.castle_war
                && caster.mantua > 0
                && over.is_some_and(|ov| ov.mantua > 0 && caster.mantua == ov.mantua)
            {
                let cx = (caster.pos[0] as i32) >> 7;
                let cy = (caster.pos[1] as i32) >> 7;
                if (cx == 8 || cx == 9) && (cy == 15 || cy == 16) {
                    return Err(1);
                }
            }
            if !scene.pk_enabled
                && n.has(ENT_SUMMONS)
                && ((scene.war_guild != n.guild && n.guild != 0) || n.guild == 0)
                && (!scene.castle_war || (caster.mantua > 0 && n.mantua == caster.mantua && !n.has(ENT_CASTLE_ZONE)))
            {
                continue;
            }
            if caster.mantua > 0
                && n.mantua > 0
                && caster.mantua == n.mantua
                && !scene.pk_enabled
                && (!scene.castle_war || !n.is_player())
            {
                continue;
            }
            if !scene.pk_enabled && scene.castle_war && !n.has(ENT_CASTLE_ZONE) && n.is_player() {
                continue;
            }
            if !scene.pk_enabled
                && scene.castle_war
                && caster.mantua == 3
                && (n.is_player() || (n.mantua > 0 && n.mantua != 4))
            {
                continue;
            }
            if n.has(ENT_PARTY) {
                continue;
            }
        }
        if (!n.is_player() && !n.has(ENT_PARTY) && !n.has(ENT_SUMMONS) && n.has(ENT_MERCHANT))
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
