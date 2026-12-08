//! Self, AoE, `Skill 73` dash, and `Skill 98` branch of manual `SkillUse`.

use tmclient_common::combat::{get_mana_spent, is_valid_skill};
use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::get_hit_position;
use tmclient_common::route::get_route;
use tmclient_common::types::{HeightGridInfo, ItemListEntry, Mob, SpellEntry};
use tmclient_common::world::get_distance;

use crate::area_grid_manual::collect_grid_aoe_manual;
use crate::area_targets::{collect_cone_targets_manual, collect_party_targets};
use crate::arena_soa::{CasterState, CombatArenaSoA, CombatSceneState};
use crate::packets::{AttackPacket, DamEntry, OPCODE_ACTION2, OPCODE_ATTACK_MULTI, encode_msg_action};
use crate::rules::{inc_skill_sel, skill_special_points};

/// Evaluates `TMFieldScene::SkillUse_CastSelfOrArea` (`TMFieldScene_Combat.cpp:548-733, 1451-1578`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn skill_use_self_or_area(
    arena: &CombatArenaSoA,
    party_ids: &[u32],
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    over_idx: Option<usize>,
    aim_xz: [f32; 2],
    server_time: u32,
    b_moving: bool,
    spec_force: i32,
    sk: u8,
    spell: &SpellEntry,
    eq6_type: i32,
    mob: &Mob,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    spells: &[SpellEntry],
    hgrid: HeightGridInfo,
    hmap: &[i8],
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    legacy_compat: bool,
) -> Option<i32> {
    if server_time <= scene.old_attack_time.wrapping_add(1000) || !matches!(spell.target_type, 0 | 3 | 4 | 5 | 6) {
        return None;
    }
    let special = skill_special_points(sk, mob.current_score.level, mob);
    if get_mana_spent(spells, i32::from(sk), i32::from(mob.save_mana), special) > mob.current_score.mp {
        scene.chat_messages.push(30);
        return Some(0);
    }
    if sk == 85 && 100 * i32::from(mob.current_score.special[2]) > scene.coin {
        scene.chat_messages.push(155);
        return Some(0);
    }
    if caster.is_in_town(attr_map) && spell.aggressive == 1 {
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
        if !collect_cone_targets_manual(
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
            legacy_compat,
            &mut pkt,
        ) {
            return Some(1);
        }
    } else if matches!(spell.target_type, 3 | 4 | 6) {
        if let Err(rv) = collect_grid_aoe_manual(
            arena,
            caster,
            scene,
            over_idx,
            aim_xz,
            server_time,
            b_moving,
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
        ) {
            return Some(rv);
        }
    } else if matches!(sk, 29 | 44) {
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
    } else {
        if sk == 42 {
            scene.panel_msg_index = Some(if caster.party { 31 } else { 32 });
            return Some(1);
        }
        if sk == 73 {
            if mob.current_score.mp >= spell.mana_spent && server_time.wrapping_sub(caster.old_move_packet_time) > 1000
            {
                let mut tx = aim_xz[0] as i32;
                let mut ty = aim_xz[1] as i32;
                let mut route = [0u8; 24];
                get_route(cx, cy, &mut tx, &mut ty, &mut route, 8, hgrid, hmap, 8);
                if route[0] != 0 {
                    let zeros = [0u8; 24];
                    let act = encode_msg_action(
                        caster.id as u16,
                        OPCODE_ACTION2,
                        cx as i16,
                        cy as i16,
                        6,
                        scene.human_speed,
                        &zeros,
                        tx as u16,
                        ty as u16,
                    );
                    scene.move_stop.last_x = cx;
                    scene.move_stop.last_y = cy;
                    scene.move_stop.next_x = tx;
                    scene.move_stop.next_y = ty;
                    scene.sent_packets.push(act.to_vec());
                    inc_skill_sel(scene);
                    scene.skill_last_time[sk as usize] = server_time;
                    caster.old_move_packet_time = server_time;
                }
            }
            return Some(1);
        }
        pkt.dam[0] = DamEntry {
            target_id: caster.id as u16,
            damage: -1,
        };
        pkt.target_x = px as u16;
        pkt.target_y = py as u16;
        if matches!(sk, 56..=63 | 200 | 216) {
            scene.skill_last_time[sk as usize] = server_time;
            caster.old_move_packet_time = server_time;
        }
    }

    if sk == 98 {
        let tx = aim_xz[0] as i32;
        let ty = aim_xz[1] as i32;
        let dist = get_distance(px, py, tx, ty);
        let mut mob_r = spec_force + spell.range;
        if mob_r == -1 {
            mob_r = 1;
        }
        let wr = soa.map_or_else(|| get_mob_ability(items, mob, 27), |s| get_mob_ability_soa(s, mob, 27));
        if eq6_type < 100 && spec_force + wr > mob_r {
            mob_r = spec_force + wr;
        }
        let mut dx = tx;
        let mut dy = ty;
        get_hit_position(px, py, &mut dx, &mut dy, hgrid, hmap, 8);
        if dist > mob_r || dx != tx || dy != ty || dist > spec_force + spell.range {
            return Some(1);
        }
        pkt.dam[0] = DamEntry {
            target_id: caster.id as u16,
            damage: -1,
        };
        pkt.target_x = tx as u16;
        pkt.target_y = ty as u16;
        let ax = (i32::from(pkt.target_x)) >> 2;
        let ay = (i32::from(pkt.target_y)) >> 2;
        if (0..1024).contains(&ax) && (0..1024).contains(&ay) {
            let b = attr_map[ay as usize][ax as usize];
            if (b & 1) != 0 && (b & 0x40) == 0 {
                return Some(1);
            }
        }
    }
    if sk == 102
        && is_valid_skill(31, mob.learned_skill) == 0
        && is_valid_skill(39, mob.learned_skill) == 0
        && is_valid_skill(47, mob.learned_skill) == 0
    {
        scene.panel_msg_index = Some(357);
        return Some(1);
    }

    if (pkt.dam[0].target_id as i32) > 0 || matches!(sk, 97 | 35 | 51) {
        for slot in pkt.dam.iter_mut().skip(spell.max_target.max(0) as usize) {
            *slot = DamEntry::default();
        }
        let sz = pkt.apply_max_target(spell.max_target);
        scene.local_packet_events.push(u32::from(pkt.opcode));
        scene.sent_packets.push(pkt.to_wire_bytes(sz));
        inc_skill_sel(scene);
        scene.old_attack_time = server_time;
        scene.skill_last_time[sk as usize] = server_time;
    }
    if sk != 85 {
        return Some(1);
    }
    None
}
