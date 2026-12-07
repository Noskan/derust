//! Wave 4 Front 3 (`tmclient-combat`) deterministic workload driver (`bench_parity_legacy.cpp:701-870`).

use tmclient_common::effects::EF_SANC;
use tmclient_common::types::{BonusEffect, HeightGridInfo};

use crate::arena_soa::{CasterState, CombatEntity};
use crate::autoskill_engine::auto_skill_use;
use crate::melee_move::mob_attack;
use crate::movement::mob_stop;
use crate::packets::MoveStopState;
use crate::rules::compute_weapon_damage;
use crate::skill_engine::skill_use;
use crate::workload::{FnvHash, Lcg, Wave4Assets, Wave4Rig};

/// Runs Front 3 (`GetWeaponDamage`, `CombatArenaSoA`, `AutoSkillUse`, `SkillUse`, `MobAttack`, `MobStop`).
pub(crate) fn run_front3_combat(
    seed: u32,
    rng: &mut Lcg,
    rig: &mut Wave4Rig,
    assets: &Wave4Assets,
    scalar_mode: bool,
    legacy_compat: bool,
    h: &mut FnvHash,
) {
    rig.scene.pk_enabled = rng.range(0, 1) != 0;
    rig.scene.progress = (1 + (seed % 500)) as u16;
    rig.scene.castle_war = rng.range(0, 1) != 0;
    rig.scene.last_stop_opcode = 0;
    rig.scene.ally_guild = 20;
    rig.scene.war_guild = 30;
    rig.scene.alt_pressed = false;
    rig.scene.left_btn_down = false;

    rig.caster = CasterState {
        id: 100,
        pos: [2100.0, 2100.0],
        last_send_target_pos: [2100, 2100],
        class: i32::from(rig.mob.class),
        guild: 10,
        mantua: rng.range(0, 2) as i8,
        party: (seed & 1) != 0,
        jewel_glasses: rng.range(0, 1) != 0,
        dilpunch_jewel: rng.range(0, 1) != 0,
        ..CasterState::default()
    };

    if !assets.weapon_items.is_empty() {
        let wlen = assets.weapon_items.len();
        rig.mob.equip[6].index = assets.weapon_items[(seed as usize) % wlen];
        rig.mob.equip[6].effects[0] = BonusEffect {
            effect: EF_SANC as u8,
            value: rng.range(0, 10) as u8,
        };
        rig.mob.equip[7].index = assets.weapon_items[(seed as usize + 3) % wlen];
        rig.mob.equip[7].effects[0] = BonusEffect {
            effect: EF_SANC as u8,
            value: rng.range(0, 10) as u8,
        };
    }

    let soa_opt = if scalar_mode { None } else { Some(&assets.item_soa) };
    h.i32(compute_weapon_damage(&rig.mob, &assets.items, soa_opt));

    let hgrid = HeightGridInfo {
        pos_x: 2000,
        pos_y: 2000,
        width: 256,
        height: 256,
    };
    rig.height_map.fill(10);
    for _ in 0..12 {
        let ox = rng.range(92, 108) as usize;
        let oy = rng.range(92, 108) as usize;
        if ox != 100 || oy != 100 {
            rig.height_map[oy * 256 + ox] = 127;
        }
    }
    for row in &mut rig.attr_map[520..=530] {
        for cell in &mut row[520..=530] {
            *cell = if rng.range(0, 3) == 0 { 0x40 } else { 0x00 };
        }
    }
    rig.attr_map[2100 / 4][2100 / 4] = if (seed & 2) != 0 { 0x40 } else { 0x00 };

    let mut ents = [CombatEntity::default(); 21];
    let mut party_ids = Vec::with_capacity(4);
    for (i, ent) in ents.iter_mut().enumerate() {
        if i == 20 {
            ent.id = 9999;
            ent.pos = [3500.0, 3500.0];
        } else {
            let is_player = i < 6;
            ent.id = if is_player { 200 + i as u32 } else { 1100 + i as u32 };
            let mut dx = rng.range(-5, 5);
            let dy = rng.range(-5, 5);
            if dx == 0 && dy == 0 {
                dx = 1;
            }
            ent.pos = [2100.0 + dx as f32, 2100.0 + dy as f32];
            ent.class = if i == 19 {
                56
            } else if i == 18 {
                66
            } else {
                rng.range(0, 15)
            };
            ent.shadow = i8::from(i == 18);
            ent.guild = match i % 4 {
                0 => 10,
                1 => 20,
                2 => 30,
                _ => 40,
            };
            ent.mantua = (i % 3) as i8;
            ent.summons = i8::from(i == 7);
            ent.party = (i < 3) && rig.caster.party;
            ent.mouse_over = true;
            if ent.party {
                party_ids.push(ent.id);
            }
        }
    }
    rig.arena.rebuild_from_slice(&ents, &rig.attr_map);

    rig.scene.auto_attack = 1;
    rig.scene.auto_skill_num = 6;
    rig.scene.belt3_visible = false;
    rig.scene.belt2_has_item = [true; 10];
    rig.scene.belt2_tex_set = [199; 10];
    rig.scene.belt3_has_item = [false; 10];
    let class_id = i32::from(rig.mob.class);
    for (s, slot) in rig.scene.short_skills[..10].iter_mut().enumerate() {
        let sk = 24 * class_id + ((s as i32 * 2) % 24);
        *slot = sk as i8;
    }
    rig.scene.select_short_skill = 4;

    rig.scene.move_stop = MoveStopState {
        next_x: 2100,
        next_y: 2100,
        ..MoveStopState::default()
    };
    rig.scene.old_attack_time = 0;
    rig.scene.skill_last_time = [0; 248];

    let mut sim_time = 100_000u32;
    for turn in 0..16 {
        sim_time += 12_000;
        let tidx = rng.range(0, 19) as usize;
        rig.scene.mouse_over_idx = Some(tidx);
        let aim = ents[tidx].pos;

        let ret = if (turn & 1) == 0 {
            auto_skill_use(
                &rig.arena,
                &party_ids,
                &mut rig.caster,
                &mut rig.scene,
                Some(tidx),
                aim,
                sim_time,
                &rig.mob,
                &assets.items,
                soa_opt,
                &assets.spells,
                hgrid,
                &rig.height_map,
                &rig.attr_map,
                scalar_mode,
                legacy_compat,
            )
        } else {
            skill_use(
                &rig.arena,
                &party_ids,
                &mut rig.caster,
                &mut rig.scene,
                Some(tidx),
                aim,
                sim_time,
                true,
                &rig.mob,
                &assets.items,
                soa_opt,
                &assets.spells,
                hgrid,
                &rig.height_map,
                &rig.attr_map,
                scalar_mode,
                legacy_compat,
            )
        };
        h.i32(ret);
        h.u8(rig.scene.select_short_skill as u8);
        h.i32(rig.scene.vec_my_next[0]);
        h.i32(rig.scene.vec_my_next[1]);
        h.hash_packets(&mut rig.scene.sent_packets);
    }

    for ma in 0..3usize {
        sim_time += 5_000;
        let midx = 10 + ma;
        ents[midx].pos = [2101.0, 2100.0 + (ma % 2) as f32];
        rig.arena.rebuild_from_slice(&ents, &rig.attr_map);
        rig.height_map[(100 + (ma % 2)) * 256 + 101] = 10;
        rig.scene.mouse_over_idx = Some(midx);
        let aim = ents[midx].pos;
        let mret = mob_attack(
            &rig.arena,
            &mut rig.caster,
            &mut rig.scene,
            0,
            aim,
            sim_time,
            &rig.mob,
            &assets.items,
            soa_opt,
            hgrid,
            &rig.height_map,
            &rig.attr_map,
            scalar_mode,
            legacy_compat,
        );
        h.i32(mret);
        h.u16(rig.scene.progress);
        h.i32(rig.scene.vec_my_next[0]);
        h.i32(rig.scene.vec_my_next[1]);
        h.hash_packets(&mut rig.scene.sent_packets);
    }

    rig.scene.last_stop_opcode = 0;
    rig.caster.last_move_stop = 0;
    rig.caster.last_send_target_pos = [2100, 2100];
    let g_soa = &rig.ground_soa;
    let g_scl = &rig.ground_scalar;
    mob_stop(
        &mut rig.caster,
        &mut rig.scene,
        [2103.0, 2102.0],
        sim_time,
        hgrid,
        &rig.height_map,
        |pos| {
            if scalar_mode {
                g_scl.get_mask(pos)
            } else {
                g_soa.get_mask(pos)
            }
        },
    );
    h.i32(rig.scene.move_stop.last_x);
    h.i32(rig.scene.move_stop.last_y);
    h.i32(rig.scene.move_stop.next_x);
    h.i32(rig.scene.move_stop.next_y);
    h.hash_packets(&mut rig.scene.sent_packets);

    h.u32(rig.scene.local_packet_events.len() as u32);
    for &ev in &rig.scene.local_packet_events {
        h.u32(ev);
    }
}
