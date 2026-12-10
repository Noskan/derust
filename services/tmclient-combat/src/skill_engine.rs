//! Safe Rust `TMFieldScene::SkillUse` manual skill execution engine (`TMFieldScene_Combat.cpp`).

use tmclient_common::combat::{get_mana_spent, is_valid_class_skill};
use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::get_hit_position;
use tmclient_common::types::{HeightGridInfo, ItemListEntry, Mob, SpellEntry};
use tmclient_common::world::get_distance;

use crate::area_targets::{NodeView, append_send_area_attack};
use crate::arena_soa::{
    CasterState, CombatArenaSoA, CombatSceneState, ENT_CASTLE_ZONE, ENT_LARGE_CLASS56, ENT_MERCHANT, ENT_MERCHANT15,
    ENT_MOUSE_OVER, ENT_PARTY, ENT_SHADOW, ENT_SUMMONS, ENT_TRADE_DESC,
};
use crate::packets::{AttackPacket, DamEntry, OPCODE_ATTACK_MULTI};
use crate::rules::{
    approach_target_coords, effective_skill_delay, fallback_ground, inc_skill_sel, skill_special_points,
};
use crate::skill_self_area::skill_use_self_or_area;

fn castle_war_blocked(caster: &CasterState, scene: &CombatSceneState, over: Option<&NodeView>, aggr: bool) -> bool {
    if scene.pk_enabled || !aggr {
        return false;
    }
    let Some(ov) = over else {
        return false;
    };
    if scene.castle_war {
        if ov.mantua == caster.mantua && ov.is_player() && ov.in_pk {
            return true;
        }
        ov.has(ENT_SUMMONS) && scene.war_guild != ov.guild && ov.guild != 0 && !ov.has(ENT_CASTLE_ZONE)
    } else {
        (caster.mantua > 0 && ov.mantua == 0 && ov.is_player() && ov.in_pk)
            || (ov.has(ENT_SUMMONS) && scene.war_guild != ov.guild && ov.guild != 0)
    }
}

/// Evaluates `TMFieldScene::SkillUse` (`TMFieldScene_Combat.cpp:60-543, 1580-1662`).
#[allow(clippy::too_many_arguments)]
pub fn skill_use(
    arena: &CombatArenaSoA,
    party_ids: &[u32],
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    target_idx: Option<usize>,
    aim_xz: [f32; 2],
    server_time: u32,
    b_moving: bool,
    mob: &Mob,
    items: &[ItemListEntry],
    soa: Option<&ItemTableSoA>,
    spells: &[SpellEntry],
    hgrid: HeightGridInfo,
    hmap: &[i8],
    attr_map: &[[u8; 1024]; 1024],
    scalar_mode: bool,
    legacy_compat: bool,
) -> i32 {
    if scene.portal_visible || scene.alt_pressed || caster.hide == 1 || caster.cant_attk != 0 {
        return 0;
    }
    scene.clear_target_item = true;
    if caster.skill_black {
        return 0;
    }
    let spec_force = i32::from((mob.learned_skill[0] & 0x2000_0000) != 0);
    let over_idx = target_idx.or(scene.mouse_over_idx).filter(|&i| i < arena.len());
    let over_view = over_idx.map(|i| NodeView::load(arena, i, scalar_mode, attr_map));

    if let Some(ov) = over_view
        && ov.has(ENT_SHADOW)
        && ov.class == 66
        && !caster.jewel_glasses
    {
        return 0;
    }
    scene.target_idx = None;

    let sel = scene.select_short_skill.clamp(0, 19) as usize;
    let mut raw_sk = scene.short_skills[sel];
    if (raw_sk as u8) > 104 {
        raw_sk = raw_sk.wrapping_add(95);
    }
    let sk = raw_sk as u8;
    if over_view.is_some_and(|ov| sk == 6 && ov.class == 66) {
        return 0;
    }
    if (4150..4200).contains(&caster.costume) && matches!(sk, 64 | 66 | 68 | 70 | 71) {
        return 0;
    }
    if is_valid_class_skill(i32::from(sk), mob.class, mob.learned_skill[0]) == 0 {
        return 0;
    }
    let eq6_type = soa.map_or_else(
        || get_item_ability(items, &mob.equip[6], 21),
        |s| s.get_item_ability(&mob.equip[6], 21),
    );
    if ((sk == 79 || sk == 75) && eq6_type != 101) || (sk == 92 && eq6_type != 41) {
        return 0;
    }
    match sk {
        99 | 83 => return 0,
        97 => return fallback_ground(scene),
        84 => {
            scene.toggle_mix_panel = true;
            return 1;
        }
        _ => {}
    }
    if sk as usize >= spells.len() || scene.auto_trade_target_id == caster.id {
        return fallback_ground(scene);
    }
    let spell = &spells[sk as usize];
    if spell.passive == 1 {
        return fallback_ground(scene);
    }
    let aggr = spell.aggressive == 1;
    if let Some(ov) = over_view
        && aggr
        && (ov.has(ENT_PARTY)
            || (caster.guild != 0
                && scene.ally_guild != 0
                && (caster.guild == ov.guild || scene.ally_guild == ov.guild)))
    {
        return fallback_ground(scene);
    }
    if castle_war_blocked(caster, scene, over_view.as_ref(), aggr) {
        return fallback_ground(scene);
    }

    let delay = effective_skill_delay(spell.delay, scene.my_sanc, caster.dilpunch_jewel);
    if server_time < scene.skill_last_time[sk as usize].wrapping_add(1000 * delay) {
        return 0;
    }
    let cx = caster.pos[0] as i32;
    let cy = caster.pos[1] as i32;
    if (2362..=2370).contains(&cx) && (3927..=3935).contains(&cy) {
        return 0;
    }

    if let Some(rv) = skill_use_self_or_area(
        arena,
        party_ids,
        caster,
        scene,
        over_idx,
        aim_xz,
        server_time,
        b_moving,
        spec_force,
        sk,
        spell,
        eq6_type,
        mob,
        items,
        soa,
        spells,
        hgrid,
        hmap,
        attr_map,
        scalar_mode,
        legacy_compat,
    ) {
        return rv;
    }

    let over = if spell.target_type == 2 && over_view.is_none() {
        NodeView {
            id: caster.id,
            px: caster.pos[0],
            py: caster.pos[1],
            tx: cx,
            ty: cy,
            class: caster.class,
            head_index: caster.head_index,
            guild: caster.guild,
            mantua: caster.mantua,
            flags: ENT_MOUSE_OVER | if caster.party { ENT_PARTY } else { 0 },
            in_town: caster.is_in_town(attr_map),
            in_pk: caster.is_in_pk_zone(attr_map),
        }
    } else if let Some(ov) = over_view {
        if (!ov.has(ENT_MOUSE_OVER) && target_idx.is_none()) || matches!(caster.motion, 2 | 3) {
            scene.mouse_over_idx = None;
            return fallback_ground(scene);
        }
        ov
    } else {
        scene.mouse_over_idx = None;
        return fallback_ground(scene);
    };

    let special = skill_special_points(sk, mob.current_score.level, mob);
    if get_mana_spent(spells, i32::from(sk), i32::from(mob.save_mana), special) > mob.current_score.mp {
        scene.chat_messages.push(30);
        return 1;
    }
    let my_in_pk = caster.is_in_pk_zone(attr_map);
    if (over.in_pk && !my_in_pk) || ((caster.is_in_town(attr_map) || over.in_town) && aggr) {
        return 1;
    }
    if (over.is_player() || over.has(ENT_PARTY)) && aggr && (!over.in_pk || !my_in_pk) {
        return 1;
    }
    if (!over.in_pk && aggr && (over.has(ENT_SUMMONS) || over.has(ENT_PARTY)))
        || (!aggr && (over.id == 0 || (over.id >= 1000 && !over.has(ENT_PARTY) && !over.has(ENT_SUMMONS))))
        || (over.guild != 0 && aggr && (caster.guild == over.guild || scene.ally_guild == over.guild))
    {
        return 1;
    }
    if !scene.pk_enabled {
        if over.has(ENT_SUMMONS)
            && scene.war_guild != over.guild
            && over.guild != 0
            && (!scene.castle_war || (caster.mantua > 0 && caster.mantua == over.mantua && !over.has(ENT_CASTLE_ZONE)))
        {
            return 1;
        }
        if over.guild != 0
            && scene.war_guild != over.guild
            && aggr
            && over.is_player()
            && over.in_pk
            && (!scene.castle_war || (caster.mantua > 0 && caster.mantua == over.mantua))
        {
            return 1;
        }
        if scene.castle_war && caster.mantua == 3 && (over.is_player() || (over.mantua > 0 && over.mantua != 4)) && aggr
        {
            return 1;
        }
        if over.has(ENT_SUMMONS)
            && over.guild == 0
            && (!scene.castle_war || (caster.mantua > 0 && caster.mantua == over.mantua))
        {
            return 1;
        }
    }
    if ((over.id == 0 || over.id >= 1000) && !over.has(ENT_PARTY) && !over.has(ENT_SUMMONS) && over.has(ENT_MERCHANT))
        || over.has(ENT_TRADE_DESC)
        || server_time <= scene.old_attack_time.wrapping_add(1000)
    {
        return fallback_ground(scene);
    }
    if over.has(ENT_MERCHANT15)
        && aggr
        && (caster.mantua == 0 || (over.mantua > 0 && caster.mantua > 0 && over.mantua == caster.mantua))
    {
        return 1;
    }

    let (sx, sy) = if scene.move_stop.next_x != 0 {
        (scene.move_stop.next_x, scene.move_stop.next_y)
    } else {
        (cx, cy)
    };
    let mut dist = get_distance(sx, sy, over.tx, over.ty);
    let mut mob_range = spec_force + spell.range;
    let mut dx = over.tx;
    let mut dy = over.ty;
    get_hit_position(sx, sy, &mut dx, &mut dy, hgrid, hmap, 8);
    if mob_range == -1 {
        mob_range = 1;
    }
    if over.has(ENT_LARGE_CLASS56) {
        dist = (dist - 12).max(0);
        dx = over.tx;
        dy = over.ty;
    }
    let weapon_r = soa.map_or_else(|| get_mob_ability(items, mob, 27), |s| get_mob_ability_soa(s, mob, 27));
    if eq6_type < 100 && spec_force + weapon_r > mob_range {
        mob_range = spec_force + weapon_r;
    }

    if dist > mob_range || dx != over.tx || dy != over.ty {
        if b_moving && dist >= mob_range && dx == over.tx && dy == over.ty {
            if !scene.has_ground {
                return 0;
            }
            if (aim_xz[0] - caster.pos[0]).abs() == 0.0 && (aim_xz[1] - caster.pos[1]).abs() == 0.0 {
                return 1;
            }
            scene.clear_target_item = true;
            caster.has_move_skill_target = true;
            scene.last_set_target_time = server_time;
            if caster.cant_move != 0 {
                return 0;
            }
            let Some(next) = approach_target_coords(sx, sy, over.tx, over.ty, spec_force + spell.range) else {
                return 1;
            };
            scene.vec_my_next = next;
        }
        return fallback_ground(scene);
    }
    if spell.range == -1 && dist > spec_force + weapon_r {
        return 1;
    }
    if !scene.pk_enabled && aggr {
        if caster.mantua == 0 && over.is_player() && over.in_pk && scene.war_guild != over.guild {
            return 1;
        }
        if scene.castle_war && caster.mantua > 0 && over.mantua > 0 && caster.mantua == over.mantua {
            return 1;
        }
        if scene.war_guild != over.guild && over.is_player() && (!scene.castle_war || caster.mantua == over.mantua) {
            return 1;
        }
        if scene.castle_war && !over.has(ENT_CASTLE_ZONE) {
            let in_pos = matches!(cx >> 7, 8 | 9) && matches!(cy >> 7, 15 | 16);
            if (over.is_player() || over.has(ENT_SUMMONS)) && !in_pos {
                return 1;
            }
        }
    }

    let mut pkt = AttackPacket::new(
        OPCODE_ATTACK_MULTI,
        caster.id as u16,
        scene.move_stop.next_x,
        scene.move_stop.next_y,
        i16::from(sk),
    );
    let mut dam_slot = 0usize;
    if spell.range == -1 {
        pkt.dam[0] = DamEntry {
            target_id: over.id as u16,
            damage: -2,
        };
        pkt.progress = scene.progress;
        dam_slot = 1;
    }
    pkt.dam[dam_slot] = DamEntry {
        target_id: over.id as u16,
        damage: -1,
    };
    dam_slot += 1;
    if let Some(t_idx) = over_idx {
        append_send_area_attack(
            arena,
            caster,
            scene,
            t_idx,
            sk,
            attr_map,
            scalar_mode,
            legacy_compat,
            &mut pkt,
            &mut dam_slot,
        );
    }
    pkt.target_x = over.tx as u16;
    pkt.target_y = over.ty as u16;
    if sk != 0 {
        pkt.pos_x = scene.move_stop.next_x as u16;
        pkt.pos_y = scene.move_stop.next_y as u16;
        pkt.target_x = pkt.pos_x;
        pkt.target_y = pkt.pos_y;
    }
    // Weapon-range melee skills (`spell.range == -1`) write physical hit `dam[0] = -2` AND skill hit
    // `dam[1] = -1`; never truncate `dam[1]` when `spell.max_target == 1`.
    let effective_max = if spell.range == -1 {
        spell.max_target.max(dam_slot as i32)
    } else {
        spell.max_target
    };
    let sz = pkt.apply_max_target(effective_max);
    scene.sent_packets.push(pkt.to_wire_bytes(sz));
    inc_skill_sel(scene);
    scene.local_packet_events.push(u32::from(pkt.opcode));
    scene.old_attack_time = server_time;
    scene.skill_last_time[sk as usize] = server_time;
    caster.has_move_skill_target = false;
    1
}
