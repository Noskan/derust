//! Self & AoE branch (`TargetType` `0, 3, 4, 5, 6`, `Skill 29`, `Skill 27`) of `AutoSkillUse`.

use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::get_hit_position;
use tmclient_common::types::{HeightGridInfo, ItemListEntry, Mob, SpellEntry};
use tmclient_common::world::get_distance;

use crate::area_grid::{collect_grid_aoe_auto, grid_radius_for_target_type, is_target_centered_skill};
use crate::area_targets::{NodeView, collect_cone_targets_auto, collect_party_targets};
use crate::arena_soa::{
    CasterState, CombatArenaSoA, CombatSceneState, ENT_DIE, ENT_LARGE_CLASS56, ENT_MERCHANT, ENT_MERCHANT15, ENT_PARTY,
    ENT_SUMMONS, ENT_TRADE_DESC,
};
use crate::packets::{AttackPacket, DamEntry, OPCODE_ATTACK_MULTI};
use crate::rules::{approach_target_coords, inc_skill_sel};

#[inline]
fn attr_at(attr_map: &[[u8; 1024]; 1024], tx: i32, ty: i32) -> u8 {
    let ax = tx / 4;
    let ay = ty / 4;
    if (0..1024).contains(&ax) && (0..1024).contains(&ay) {
        attr_map[ay as usize][ax as usize]
    } else {
        0
    }
}

#[allow(clippy::too_many_arguments)]
fn try_approach_self_or_area(
    caster: &CasterState,
    scene: &mut CombatSceneState,
    over: &NodeView,
    px: i32,
    py: i32,
    server_time: u32,
    spec_force: i32,
    sk: u8,
    spell: &SpellEntry,
    mob: &Mob,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    hgrid: HeightGridInfo,
    hmap: &[i8],
) -> Option<i32> {
    if spell.aggressive != 1
        || !matches!(spell.target_type, 3..=6)
        || !scene.has_ground
        || caster.cant_move != 0
        || scene.auto_trade_target_id == caster.id
        || over.is_player()
        || over.in_town
        || over.has(ENT_PARTY | ENT_SUMMONS | ENT_MERCHANT | ENT_DIE | ENT_TRADE_DESC)
    {
        return None;
    }
    if over.guild != 0 && (caster.guild == over.guild || scene.ally_guild == over.guild) {
        return None;
    }
    if over.has(ENT_MERCHANT15)
        && (caster.mantua == 0 || (over.mantua > 0 && caster.mantua > 0 && over.mantua == caster.mantua))
    {
        return None;
    }

    let eff_range = if spell.target_type == 5 {
        let mastery = (i32::from(mob.current_score.special[3]) / 75).min(3);
        (mastery + 2).max(1)
    } else if is_target_centered_skill(sk) || sk == 95 {
        if spell.range == -1 {
            let weapon_r = soa.map_or_else(|| get_mob_ability(items, mob, 27), |s| get_mob_ability_soa(s, mob, 27));
            (spec_force + weapon_r).max(1)
        } else {
            (spec_force + spell.range).max(1)
        }
    } else {
        grid_radius_for_target_type(spell.target_type).max(1)
    };

    let mut dist = get_distance(px, py, over.tx, over.ty);
    let mut dx = over.tx;
    let mut dy = over.ty;
    get_hit_position(px, py, &mut dx, &mut dy, hgrid, hmap, 8);
    if over.has(ENT_LARGE_CLASS56) {
        dist = (dist - 12).max(0);
        dx = over.tx;
        dy = over.ty;
    }
    if dist <= eff_range || dist > 8 || dx != over.tx || dy != over.ty {
        return None;
    }
    let next = approach_target_coords(px, py, over.tx, over.ty, eff_range)?;
    scene.clear_target_item = true;
    scene.last_set_target_time = server_time;
    scene.vec_my_next = next;
    scene.request_approach_route = true;
    Some(2)
}

/// Evaluates `TMFieldScene::AutoSkillUse_CastSelfOrArea` (`TMFieldScene_AutoSkill.cpp:407-467, 919-1124`).
///
/// Returns `Some(ret)` when the cast completes or aborts early, or `None` when `Skill 85` falls through.
#[allow(clippy::too_many_arguments)]
pub(crate) fn autoskill_cast_self_or_area(
    arena: &CombatArenaSoA,
    party_ids: &[u32],
    caster: &CasterState,
    scene: &mut CombatSceneState,
    t_idx: usize,
    over: &NodeView,
    aim_xz: [f32; 2],
    server_time: u32,
    b_moving: bool,
    spec_force: i32,
    sk: u8,
    spell: &SpellEntry,
    mana_cost: i32,
    mob: &Mob,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    hgrid: HeightGridInfo,
    hmap: &[i8],
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
) -> Option<i32> {
    if !matches!(spell.target_type, 0 | 3 | 4 | 5 | 6) {
        return None;
    }
    if mana_cost > mob.current_score.mp {
        scene.chat_messages.push(30);
        return Some(0);
    }
    let cx = caster.pos[0] as i32;
    let cy = caster.pos[1] as i32;
    let (px, py) = if scene.move_stop.next_x != 0 {
        (scene.move_stop.next_x, scene.move_stop.next_y)
    } else {
        (cx, cy)
    };
    let mut pkt = AttackPacket::new(OPCODE_ATTACK_MULTI, caster.id as u16, px, py, i16::from(sk));

    if spell.target_type == 5 {
        if !collect_cone_targets_auto(
            arena,
            caster,
            scene,
            aim_xz,
            mob.current_score.special[3],
            spell,
            hgrid,
            hmap,
            attr_map,
            scalar_mode,
            &mut pkt,
        ) {
            return Some(0);
        }
    } else if matches!(spell.target_type, 3 | 4 | 6)
        && let Err(rv) = collect_grid_aoe_auto(
            arena,
            caster,
            scene,
            Some(t_idx),
            aim_xz,
            spec_force,
            sk,
            spell,
            mob,
            items,
            soa,
            hgrid,
            hmap,
            attr_map,
            scalar_mode,
            &mut pkt,
        )
    {
        if b_moving
            && rv == 0
            && let Some(move_rv) = try_approach_self_or_area(
                caster,
                scene,
                over,
                px,
                py,
                server_time,
                spec_force,
                sk,
                spell,
                mob,
                items,
                soa,
                hgrid,
                hmap,
            )
        {
            return Some(move_rv);
        }
        return Some(rv);
    }

    if (pkt.dam[0].target_id as i32) > 0 || matches!(sk, 97 | 35 | 51) {
        for slot in pkt.dam.iter_mut().skip(spell.max_target.max(0) as usize) {
            *slot = DamEntry::default();
        }
        let sz = pkt.apply_max_target(spell.max_target);
        scene.sent_packets.push(pkt.to_wire_bytes(sz));
        inc_skill_sel(scene);
        scene.local_packet_events.push(u32::from(pkt.opcode));
        scene.old_attack_time = server_time;
        scene.skill_last_time[sk as usize] = server_time;
        return Some(1);
    }
    if sk == 29 {
        collect_party_targets(
            arena,
            party_ids,
            caster,
            scene,
            spec_force,
            spell,
            attr_map,
            scalar_mode,
            &mut pkt,
        );
        scene.sent_packets.push(pkt.to_wire_bytes(168));
        scene.local_packet_events.push(u32::from(pkt.opcode));
        scene.old_attack_time = server_time;
        scene.skill_last_time[sk as usize] = server_time;
        return Some(1);
    }
    if sk == 27 {
        let dist = get_distance(px, py, over.tx, over.ty);
        let mut dx = over.tx;
        let mut dy = over.ty;
        get_hit_position(px, py, &mut dx, &mut dy, hgrid, hmap, 8);
        if dist > spec_force + spell.range || dx != over.tx || dy != over.ty {
            return Some(1);
        }
        let my_a = attr_at(attr_map, px, py);
        let nd_a = attr_at(attr_map, over.tx, over.ty);
        if (my_a & 0x40) == 0 && (nd_a & 0x40) != 0 {
            return Some(1);
        }
        let mut msg = AttackPacket::new(OPCODE_ATTACK_MULTI, caster.id as u16, px, py, i16::from(sk));
        msg.dam[0] = DamEntry {
            target_id: over.id as u16,
            damage: -1,
        };
        scene.sent_packets.push(msg.to_wire_bytes(168));
        scene.local_packet_events.push(u32::from(OPCODE_ATTACK_MULTI));
        scene.old_attack_time = server_time;
        scene.skill_last_time[sk as usize] = server_time;
        return Some(1);
    }
    if sk != 85 {
        if b_moving
            && let Some(move_rv) = try_approach_self_or_area(
                caster,
                scene,
                over,
                px,
                py,
                server_time,
                spec_force,
                sk,
                spell,
                mob,
                items,
                soa,
                hgrid,
                hmap,
            )
        {
            return Some(move_rv);
        }
        return Some(0);
    }
    None
}
