//! Basic melee and weapon-skill attack state machine (`TMFieldScene::MobAttack`).

use tmclient_common::checksum::DEFAULT_HIT_RATE;
use tmclient_common::combat_mob::{get_double_critical, get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::get_hit_position;
use tmclient_common::types::{HeightGridInfo, ItemListEntry, MAX_ITEMLIST, Mob};
use tmclient_common::world::get_distance;

use crate::area_targets::NodeView;
use crate::arena_soa::{
    CasterState, CombatArenaSoA, CombatSceneState, ENT_CASTLE_ZONE, ENT_LARGE_CLASS56, ENT_MERCHANT, ENT_MERCHANT15,
    ENT_MOUSE_OVER, ENT_PARTY, ENT_SHADOW, ENT_SUMMONS, ENT_TRADE_DESC,
};
use crate::packets::{AttackPacket, DamEntry, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO};
use crate::rules::approach_target_coords;

fn apply_weapon_skill(mob: &Mob, items: &[ItemListEntry], soa: Option<&ItemTableSoA>, pkt: &mut AttackPacket) {
    let w_ab = soa.map_or_else(
        || get_item_ability(items, &mob.equip[6], 21),
        |s| s.get_item_ability(&mob.equip[6], 21),
    );
    let idx = mob.equip[6].index;
    let mesh = if idx >= 0 && (idx as usize) < MAX_ITEMLIST && (idx as usize) < items.len() {
        items[idx as usize].index_mesh
    } else {
        0
    };
    match w_ab {
        101 => {
            pkt.skill_index = 151;
            pkt.skill_parm = 0;
        }
        102 => {
            pkt.skill_index = 152;
            if mesh == 871 {
                pkt.skill_parm = 0;
            } else if mesh == 872 {
                pkt.skill_parm = 1;
            }
        }
        103 => {
            pkt.skill_index = 153;
            if let Some(p) = match mesh {
                873 => Some(0),
                874 => Some(1),
                875 => Some(2),
                876 => Some(3),
                877 => Some(4),
                892 => Some(5),
                907 => Some(6),
                908 => Some(7),
                909 => Some(8),
                37 => Some(9),
                767 => Some(10),
                2814 => Some(11),
                _ => None,
            } {
                pkt.skill_parm = p;
            }
        }
        104 => {
            pkt.skill_index = 104;
            if mesh == 878 {
                pkt.skill_parm = 0;
            } else if mesh == 879 {
                pkt.skill_parm = 1;
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_class3_rule(
    arena: &CombatArenaSoA,
    caster: &CasterState,
    scene: &CombatSceneState,
    over: &NodeView,
    mob: &Mob,
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    legacy_compat: bool,
    pkt: &mut AttackPacket,
    n_size: &mut usize,
) {
    if mob.class != 3 || (mob.learned_skill[0] & 0x40) == 0 || arena.is_empty() {
        return;
    }
    let dx = (over.tx - (caster.pos[0] as i32)).signum();
    let dy = (over.ty - (caster.pos[1] as i32)).signum();
    let tx = over.tx + dx;
    let ty = over.ty + dy;

    let end = if legacy_compat {
        arena.len().saturating_sub(1)
    } else {
        arena.len()
    };
    for i in 0..end {
        let n = NodeView::load(arena, i, scalar_mode, attr_map);
        if n.id == caster.id || n.id == over.id || n.tx != tx || n.ty != ty {
            continue;
        }
        if n.is_player() {
            if (!n.in_pk && n.has(ENT_PARTY))
                || (!scene.pk_enabled && scene.war_guild != n.guild && !scene.castle_war)
                || (!scene.pk_enabled && caster.mantua > 0 && caster.mantua == n.mantua && scene.castle_war)
                || (!scene.pk_enabled
                    && scene.castle_war
                    && caster.mantua == 3
                    && (n.is_player() || (n.mantua > 0 && n.mantua != 4)))
                || (!scene.pk_enabled && scene.castle_war && n.has(ENT_CASTLE_ZONE))
            {
                continue;
            }
        } else if (!scene.pk_enabled && n.has(ENT_SUMMONS) && scene.war_guild != n.guild && n.guild != 0)
            || n.guild == 0
        {
            continue;
        }
        pkt.dam[1] = DamEntry {
            target_id: n.id as u16,
            damage: -2,
        };
        break;
    }
    if (mob.learned_skill[0] & 0x20_0000) != 0 || pkt.dam[1].damage == -2 {
        pkt.opcode = OPCODE_ATTACK_TWO;
        *n_size = 80;
    } else {
        pkt.opcode = OPCODE_ATTACK_ONE;
        *n_size = 72;
    }
}

/// Evaluates `TMFieldScene::MobAttack` (`TMFieldScene_Combat.cpp:1757-2238`).
#[allow(clippy::too_many_arguments)]
pub fn mob_attack(
    arena: &CombatArenaSoA,
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    w_param: u32,
    aim_xz: [f32; 2],
    server_time: u32,
    mob: &Mob,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    hgrid: HeightGridInfo,
    hmap: &[i8],
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    legacy_compat: bool,
) -> i32 {
    if scene.auto_trade_target_id == caster.id {
        return 0;
    }
    let over_idx = scene.mouse_over_idx.filter(|&i| i < arena.len());
    let over_view = over_idx.map(|i| NodeView::load(arena, i, scalar_mode, attr_map));
    let spec_force = i32::from((mob.learned_skill[0] & 0x2000_0000) != 0);

    if let Some(ov) = over_view {
        if (ov.class == 66 && ov.has(ENT_SHADOW) && !caster.jewel_glasses)
            || ov.has(ENT_PARTY)
            || (ov.guild != 0 && (caster.guild == ov.guild || scene.ally_guild == ov.guild))
            || (ov.is_player() && (!ov.in_pk || !caster.is_in_pk_zone(attr_map)))
            || caster.cant_attk != 0
        {
            return 0;
        }
        if !scene.pk_enabled && ov.has(ENT_SUMMONS) {
            if ov.guild != 0 && scene.war_guild != ov.guild && !scene.castle_war {
                return 0;
            }
            if ov.guild == 0 {
                if !scene.castle_war {
                    return 1;
                }
                if caster.mantua > 0 && caster.mantua == ov.mantua {
                    return 0;
                }
            }
        }
    }

    let Some(ov) = over_view.filter(|o| o.has(ENT_MOUSE_OVER)) else {
        scene.mouse_over_idx = None;
        scene.try_get_item_from_ground = true;
        return 0;
    };
    let is_user = ov.is_player();
    if ov.id >= 1000 {
        if ov.has(ENT_MERCHANT) {
            return 0;
        }
        if ov.has(ENT_MERCHANT15)
            && (caster.mantua == 0
                || caster.mantua == 3
                || (ov.mantua > 0 && caster.mantua > 0 && ov.mantua == caster.mantua))
        {
            return 0;
        }
    }
    if ov.has(ENT_TRADE_DESC) || caster.is_in_town(attr_map) || ov.in_town {
        return 0;
    }

    if (!is_user && !ov.has(ENT_PARTY) && !ov.has(ENT_SUMMONS)) || ov.in_pk {
        if caster.mantua == 0 && is_user && ov.in_pk && !scene.pk_enabled && scene.war_guild != ov.guild {
            return 0;
        }
        if !scene.pk_enabled && is_user {
            if scene.castle_war && caster.mantua == ov.mantua {
                return 0;
            }
            if !scene.castle_war && (scene.war_guild != ov.guild || caster.mantua == ov.mantua) {
                return 0;
            }
        }
        if !scene.pk_enabled
            && ov.has(ENT_SUMMONS)
            && scene.war_guild != ov.guild
            && ov.guild != 0
            && !ov.has(ENT_CASTLE_ZONE)
        {
            return 0;
        }
        if !scene.pk_enabled && scene.castle_war && caster.mantua > 0 && caster.mantua == ov.mantua {
            return 0;
        }
        let cx = caster.pos[0] as i32;
        let cy = caster.pos[1] as i32;
        let in_pos = matches!(cx >> 7, 8 | 9) && matches!(cy >> 7, 15 | 16);
        if scene.pk_enabled && scene.castle_war && caster.mantua > 0 && caster.mantua == ov.mantua && !in_pos {
            return 0;
        }
        if !scene.pk_enabled && scene.castle_war && caster.mantua == 3 && (is_user || (ov.mantua > 0 && ov.mantua != 4))
        {
            return 0;
        }
        if !scene.pk_enabled && scene.castle_war && !ov.has(ENT_CASTLE_ZONE) && is_user && !in_pos {
            return 0;
        }
        if server_time <= scene.old_attack_time.wrapping_add(1000) {
            return 1;
        }

        let mut tx = ov.tx;
        let mut ty = ov.ty;
        let mut dist = get_distance(cx, cy, tx, ty);
        if dist > 1 && caster.cant_attk == 1 {
            return 0;
        }
        let mob_range =
            spec_force + soa.map_or_else(|| get_mob_ability(items, mob, 27), |s| get_mob_ability_soa(s, mob, 27));
        get_hit_position(cx, cy, &mut tx, &mut ty, hgrid, hmap, 8);
        if ov.has(ENT_LARGE_CLASS56) {
            if (2362..=2370).contains(&cx) && (3927..=3935).contains(&cy) {
                return 0;
            }
            dist = (dist - 12).max(0);
            tx = ov.tx;
            ty = ov.ty;
        }

        scene.motion_index = (scene.motion_index + 1) % 3;
        caster.attack_dest_id = ov.id;

        if dist <= mob_range && tx == ov.tx && ty == ov.ty {
            let mut pkt = AttackPacket::new(
                OPCODE_ATTACK_ONE,
                caster.id as u16,
                scene.move_stop.next_x,
                scene.move_stop.next_y,
                -1,
            );
            pkt.motion = (scene.motion_index + 4) as i8;
            if caster.class == 33 {
                if dist < 2 {
                    pkt.motion = 4;
                } else {
                    pkt.motion = 5;
                    pkt.skill_index = 105;
                    pkt.skill_parm = 2;
                }
            }
            apply_weapon_skill(mob, items, soa, &mut pkt);
            if scene.auto_attack == 1 {
                scene.target_idx = over_idx;
            }
            pkt.dam[0] = DamEntry {
                target_id: ov.id as u16,
                damage: -2,
            };
            pkt.progress = scene.progress;
            get_double_critical(
                &DEFAULT_HIT_RATE,
                mob,
                None,
                Some(&mut scene.progress),
                &mut pkt.double_critical,
            );
            pkt.target_x = ov.tx as u16;
            pkt.target_y = ov.ty as u16;

            let mut n_size = 72usize;
            if mob.class == 3 && (mob.learned_skill[0] & 0x20_0000) != 0 {
                pkt.opcode = OPCODE_ATTACK_TWO;
                n_size = 80;
            }
            apply_class3_rule(
                arena,
                caster,
                scene,
                &ov,
                mob,
                attr_map,
                scalar_mode,
                legacy_compat,
                &mut pkt,
                &mut n_size,
            );
            if caster.moving && (pkt.skill_index == -1 || pkt.skill_index == 104 || pkt.skill_index > 150) {
                scene.move_stop.current_x = i32::from(pkt.pos_x);
                scene.move_stop.current_y = i32::from(pkt.pos_y);
                scene
                    .sent_packets
                    .push(scene.move_stop.encode_wire(caster.id as u16).to_vec());
            }
            scene.sent_packets.push(pkt.to_wire_bytes(n_size));
            scene.local_packet_events.push(u32::from(pkt.opcode));
            scene.old_attack_time = server_time;
        } else if dist >= mob_range && (w_param & 4) == 0 {
            if caster.cant_move != 0 {
                return 0;
            }
            if scene.has_ground {
                if (aim_xz[0] - caster.pos[0]).abs() == 0.0 && (aim_xz[1] - caster.pos[1]).abs() == 0.0 {
                    return 1;
                }
                scene.clear_target_item = true;
                caster.has_move_target = true;
                scene.last_set_target_time = server_time;
                let (msx, msy) = if scene.move_stop.next_x != 0 {
                    (scene.move_stop.next_x, scene.move_stop.next_y)
                } else {
                    (cx, cy)
                };
                let Some(next) = approach_target_coords(msx, msy, ov.tx, ov.ty, mob_range) else {
                    return 1;
                };
                scene.vec_my_next = next;
            }
        }
    }
    1
}
