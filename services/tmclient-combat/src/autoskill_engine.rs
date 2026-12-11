//! Safe Rust `TMFieldScene::AutoSkillUse` tactical macro engine (`TMFieldScene_AutoSkill.cpp`).

use tmclient_common::combat::{get_mana_spent, is_valid_class_skill};
use tmclient_common::combat_mob::{get_mob_ability, get_mob_ability_soa};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::raycast::get_hit_position;
use tmclient_common::types::{HeightGridInfo, ItemListEntry, Mob, SpellEntry};
use tmclient_common::world::get_distance;

use crate::area_targets::{NodeView, append_send_area_attack};
use crate::arena_soa::{
    CasterState, CombatArenaSoA, CombatSceneState, ENT_CASTLE_ZONE, ENT_DIE, ENT_LARGE_CLASS56, ENT_MERCHANT,
    ENT_MERCHANT15, ENT_PARTY, ENT_SHADOW, ENT_SUMMONS, ENT_TRADE_DESC,
};
use crate::autoskill_self_area::autoskill_cast_self_or_area;
use crate::packets::{AttackPacket, DamEntry, OPCODE_ATTACK_MULTI};
use crate::rules::{approach_target_coords, effective_skill_delay, inc_skill_sel, skill_special_points};

fn autoskill_pk_blocked(caster: &CasterState, scene: &CombatSceneState, over: &NodeView, aggr: bool) -> bool {
    if scene.pk_enabled {
        return false;
    }
    if over.guild != 0
        && scene.war_guild != over.guild
        && aggr
        && over.is_player()
        && over.in_pk
        && (!scene.castle_war || (caster.mantua > 0 && caster.mantua == over.mantua))
    {
        return true;
    }
    if over.has(ENT_SUMMONS) {
        if scene.war_guild != over.guild
            && over.guild != 0
            && (!scene.castle_war || (caster.mantua > 0 && caster.mantua == over.mantua && !over.has(ENT_CASTLE_ZONE)))
        {
            return true;
        }
        if over.guild == 0 && (!scene.castle_war || (caster.mantua > 0 && caster.mantua == over.mantua)) {
            return true;
        }
    }
    scene.castle_war && caster.mantua == 3 && (over.is_player() || (over.mantua > 0 && over.mantua != 4)) && aggr
}

/// Evaluates `TMFieldScene::AutoSkillUse` (`TMFieldScene_AutoSkill.cpp:62-402, 1129-1177`).
///
/// Fixes Bug #14 (null `pTarget` dereference at lines `70-82` before `if (!pTarget)` at line `96`).
#[allow(clippy::too_many_arguments)]
pub fn auto_skill_use(
    arena: &CombatArenaSoA,
    party_ids: &[u32],
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    target_idx: Option<usize>,
    aim_xz: [f32; 2],
    server_time: u32,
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
    auto_skill_use_with_move(
        arena,
        party_ids,
        caster,
        scene,
        target_idx,
        aim_xz,
        server_time,
        false,
        mob,
        items,
        soa,
        spells,
        hgrid,
        hmap,
        attr_map,
        scalar_mode,
        legacy_compat,
    )
}

/// Evaluates `TMFieldScene::AutoSkillUse` with optional skill-range approach (`b_moving`) for mobile CC modes.
#[allow(clippy::too_many_arguments)]
pub fn auto_skill_use_with_move(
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
    if caster.hide == 1 || scene.portal_visible || scene.alt_pressed {
        return 0;
    }
    let Some(t_idx) = target_idx.filter(|&i| i < arena.len()) else {
        return 0;
    };
    let over = NodeView::load(arena, t_idx, scalar_mode, attr_map);
    if over.has(ENT_MERCHANT)
        || over.has(ENT_SUMMONS)
        || over.has(ENT_DIE)
        || caster.is_in_town(attr_map)
        || caster.cant_attk != 0
        || (over.class == 44 && over.head_index == 219)
        || caster.skill_black
    {
        return 0;
    }

    let spec_force = i32::from((mob.learned_skill[0] & 0x2000_0000) != 0);
    if over.has(ENT_SHADOW) && over.class == 66 && !caster.jewel_glasses {
        return 0;
    }

    let sel = scene.select_short_skill.clamp(0, 19) as usize;
    let mut raw_sk = scene.short_skills[sel];
    if (raw_sk as u8) > 104 {
        raw_sk = raw_sk.wrapping_add(95);
    }
    let sk = raw_sk as u8;
    if (sk == 86 && over.is_player()) || (sk == 6 && over.class == 66) {
        return 0;
    }
    if over.is_player() && !matches!(sk, 27 | 29 | 44) {
        return 0;
    }
    if (4150..4200).contains(&caster.costume) && matches!(sk, 64 | 66 | 68 | 70 | 71) {
        return 0;
    }
    if is_valid_class_skill(i32::from(sk), mob.class, mob.learned_skill[0]) == 0 {
        return 0;
    }
    let Some(spell) = spells.get(sk as usize) else {
        return 0;
    };
    let delay = effective_skill_delay(spell.delay, scene.my_sanc, caster.dilpunch_jewel);
    if server_time < scene.old_attack_time.wrapping_add(1000)
        || server_time < scene.skill_last_time[sk as usize].wrapping_add(1000 * delay)
    {
        return 0;
    }

    let cx = caster.pos[0] as i32;
    let cy = caster.pos[1] as i32;
    if (2362..=2370).contains(&cx) && (3927..=3935).contains(&cy) {
        return 0;
    }
    let eq6_type = soa.map_or_else(
        || get_item_ability(items, &mob.equip[6], 21),
        |s| s.get_item_ability(&mob.equip[6], 21),
    );
    if sk == 79 && eq6_type != 101 {
        return 0;
    }

    let special = skill_special_points(sk, mob.current_score.level, mob);
    let mana_cost = get_mana_spent(spells, i32::from(sk), i32::from(mob.save_mana), special);

    if let Some(rv) = autoskill_cast_self_or_area(
        arena,
        party_ids,
        caster,
        scene,
        t_idx,
        &over,
        aim_xz,
        server_time,
        b_moving,
        spec_force,
        sk,
        spell,
        mana_cost,
        mob,
        items,
        soa,
        hgrid,
        hmap,
        attr_map,
        scalar_mode,
    ) {
        return rv;
    }

    if scene.auto_trade_target_id == caster.id {
        return 0;
    }
    if mana_cost > mob.current_score.mp {
        scene.chat_messages.push(30);
        return 1;
    }

    let aggr = spell.aggressive == 1;
    let my_in_pk = caster.is_in_pk_zone(attr_map);
    if aggr && (over.in_town || ((over.is_player() || over.has(ENT_PARTY)) && (!over.in_pk || !my_in_pk))) {
        return 0;
    }
    if (over.in_pk && !my_in_pk && !aggr)
        || (!over.in_pk && aggr && (over.has(ENT_SUMMONS) || over.has(ENT_PARTY)))
        || autoskill_pk_blocked(caster, scene, &over, aggr)
    {
        return 0;
    }
    if !aggr && (over.id == 0 || (over.id >= 1000 && !over.has(ENT_PARTY) && !over.has(ENT_SUMMONS))) {
        return 0;
    }
    if over.guild != 0 && aggr && (caster.guild == over.guild || scene.ally_guild == over.guild) {
        return 0;
    }
    if ((over.id == 0 || over.id >= 1000) && !over.has(ENT_PARTY) && !over.has(ENT_SUMMONS) && over.has(ENT_MERCHANT))
        || over.has(ENT_TRADE_DESC)
    {
        return 0;
    }
    if over.has(ENT_MERCHANT15)
        && aggr
        && (caster.mantua == 0 || (over.mantua > 0 && caster.mantua > 0 && over.mantua == caster.mantua))
    {
        return 0;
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
    let eff_range = if spell.range == -1 {
        (spec_force + weapon_r).max(1)
    } else {
        mob_range.max(1)
    };
    if dist > mob_range || dx != over.tx || dy != over.ty || (spell.range == -1 && dist > spec_force + weapon_r) {
        if b_moving
            && aggr
            && dist > eff_range
            && dist <= 8
            && dx == over.tx
            && dy == over.ty
            && scene.has_ground
            && caster.cant_move == 0
            && let Some(next) = approach_target_coords(sx, sy, over.tx, over.ty, eff_range)
        {
            scene.clear_target_item = true;
            scene.last_set_target_time = server_time;
            scene.vec_my_next = next;
            scene.request_approach_route = true;
            return 2;
        }
        if dist > mob_range || dx != over.tx || dy != over.ty {
            scene.try_get_item_from_ground = true;
            scene.ignore_ground_item_ret = true;
        }
        return 0;
    }

    if !scene.pk_enabled && aggr {
        if caster.mantua == 0 && over.is_player() && over.in_pk && scene.war_guild != over.guild {
            return 0;
        }
        if scene.castle_war && caster.mantua > 0 && over.mantua > 0 && caster.mantua == over.mantua {
            return 0;
        }
        if scene.war_guild != over.guild && over.is_player() && (!scene.castle_war || caster.mantua == over.mantua) {
            return 0;
        }
        if scene.castle_war && !over.has(ENT_CASTLE_ZONE) {
            let in_pos = matches!(cx >> 7, 8 | 9) && matches!(cy >> 7, 15 | 16);
            if (over.is_player() || over.has(ENT_SUMMONS)) && !in_pos {
                return 0;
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
    pkt.target_x = over.tx as u16;
    pkt.target_y = over.ty as u16;
    if sk != 0 {
        pkt.pos_x = scene.move_stop.next_x as u16;
        pkt.pos_y = scene.move_stop.next_y as u16;
        pkt.target_x = pkt.pos_x;
        pkt.target_y = pkt.pos_y;
    }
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
