//! Workloads 2 (`CheckAffect` / `GetTimeString`), 3 (`GenerateRouteTable` / `StraightRouteTable` /
//! `OnPacketMove`), and 4 (`OnPacketAttack` HP/MP/`BigHp`) for [`crate::workload::run_seed`].

use tmclient_combat::packets::MoveStopState;
use tmclient_common::types::HeightGridInfo;
use tmclient_inventory::cp1252_fmt::MessageTableView;

use crate::attack_impact::{
    TargetHpState, apply_area_damage_hp, apply_direct_damage_hp, apply_direct_heal_hp, clamp_post_attack_req_hp_mp,
};
use crate::human_affects::{AffectEntry, HumanAffectFlags, evaluate_check_affect, format_affect_time_string};
use crate::human_move::{ActionMovePacket, HumanMoveState, apply_packet_move};
use crate::human_route::{Vec2f, generate_route_table, straight_route_table};
use crate::workload::{FnvHash, Lcg, Wave5Assets};

const ROUTE_DIRS: [u8; 8] = *b"12346789";

fn hash_affects(h: &mut FnvHash, fl: &HumanAffectFlags) {
    for v in [
        fl.poison,
        fl.haste,
        fl.assert_flag,
        fl.freeze,
        fl.slow_slash,
        fl.power_up,
        fl.speed_up,
        fl.speed_down,
        fl.shield,
        fl.cancel,
        fl.aurora,
        fl.weapon,
        fl.skill_amp,
        fl.lighten,
        fl.waste,
        fl.protector,
        fl.enchant,
        fl.shadow,
        fl.life_drain,
        fl.dodge,
        fl.hunters_vision,
        fl.over_exp,
        fl.god_cos,
        fl.mana_control,
        fl.immunity,
        fl.armor_class,
        fl.coin_armor,
        fl.elimental,
        fl.cant_move,
        fl.critical_armor,
        fl.soul,
    ] {
        h.i8(v);
    }
    h.i32(fl.skill_black);
    for v in [
        fl.cant_attk,
        fl.shield2,
        fl.avatar,
        fl.dilpunch_jewel,
        fl.armor_class,
        fl.assert_flag,
    ] {
        h.i8(v);
    }
    h.i32(i32::from(fl.enchant));
    h.i32(fl.swing_hand_effect);
    h.i8(fl.swing_magic_right);
    h.i8(fl.swing_magic_left);
}

/// Runs Workloads 2 and 3 for a single seed.
pub fn run_workloads_2_and_3(
    rng: &mut Lcg,
    h: &mut FnvHash,
    fsum: &mut f64,
    assets: &Wave5Assets,
    grid: HeightGridInfo,
    legacy_compat: bool,
) {
    let msgs = MessageTableView::new(&assets.raw_messages);
    for tick in 0..16i32 {
        let class_id = if tick % 5 == 0 {
            34
        } else if tick % 7 == 0 {
            21
        } else {
            rng.range(0, 40)
        };
        let face_mesh = if tick % 7 == 0 { 10 } else { rng.range(0, 12) as i16 };
        let mut fl = HumanAffectFlags {
            dodge: (tick & 1) as i8,
            ..HumanAffectFlags::default()
        };
        let left_idx = rng.range(0, 2) as i16;
        let right_idx = rng.range(0, 2) as i16;
        let has_shield = rng.range(0, 1) as i8;
        fl.speed_up = rng.range(0, 1) as i8;

        let mut us_aff = [0u16; 32];
        let mut st_aff = [AffectEntry::default(); 32];
        for a in 0..32 {
            let af_type = if rng.range(0, 2) == 0 { rng.range(1, 46) } else { 0 };
            let af_val = rng.range(0, 31);
            let af_time = match rng.range(0, 4) {
                0 => rng.range(1, 75),
                1 => rng.range(76, 450),
                2 => rng.range(451, 12_000),
                3 => rng.range(12_001, 30_000),
                _ => {
                    let add = rng.range(4, 6);
                    let yr = rng.range(24, 26);
                    let dy = rng.range(1, 330);
                    add * 1_000_000 + yr * 10_000 + dy
                }
            };
            let lv = rng.range(0, 200) as u16;
            us_aff[a] = ((af_type as u16) << 8) | ((af_val as u16) & 0xFF);
            st_aff[a] = AffectEntry {
                affect_type: af_type as u8,
                value: af_val as u8,
                level: lv,
                time: af_time as u32,
            };
        }
        evaluate_check_affect(
            &us_aff,
            &st_aff,
            class_id,
            face_mesh,
            left_idx,
            right_idx,
            has_shield,
            &mut fl,
            legacy_compat,
        );
        hash_affects(h, &fl);

        for slot in st_aff.iter().take(8) {
            let n_time = slot.time as i32;
            let elapsed = rng.range(0, 120);
            let s_time = if n_time >= 1_000_000 {
                n_time
            } else {
                8 * n_time - elapsed
            };
            let txt = format_affect_time_string(s_time, n_time, slot.time, 26, 340, &msgs);
            h.cstr(txt.as_bytes());
        }
    }

    for mv in 0..16i32 {
        let sx = rng.range(2020, 2220);
        let sy = rng.range(2020, 2220);
        let start_v = Vec2f {
            x: (sx as f32) + 0.5,
            y: (sy as f32) + 0.5,
        };
        let mut route_buf = [0u8; 48];
        let rlen = rng.range(1, 22) as usize;
        let (mut cx, mut cy) = (sx, sy);
        for slot in route_buf.iter_mut().take(rlen) {
            let d = ROUTE_DIRS[rng.range(0, 7) as usize];
            *slot = d;
            if matches!(d, b'6' | b'3' | b'9') {
                cx += 1;
            }
            if matches!(d, b'4' | b'1' | b'7') {
                cx -= 1;
            }
            if matches!(d, b'8' | b'9' | b'7') {
                cy += 1;
            }
            if matches!(d, b'2' | b'3' | b'1') {
                cy -= 1;
            }
        }
        let mut r_tbl = [start_v; 48];
        h.i32(generate_route_table(sx, sy, &route_buf, &mut r_tbl, legacy_compat));
        for wp in &r_tbl {
            h.i32((wp.x * 2.0) as i32);
            h.i32((wp.y * 2.0) as i32);
        }

        let tx = (sx + rng.range(-10, 10)).clamp(2010, 2240);
        let ty = (sy + rng.range(-10, 10)).clamp(2010, 2240);
        let mut st_tbl = [Vec2f::default(); 48];
        if let Some(s_max) = straight_route_table(
            start_v,
            sx,
            sy,
            tx,
            ty,
            &mut st_tbl,
            grid,
            &assets.height_patch,
            8,
            legacy_compat,
        ) {
            h.i32(1);
            h.i32(s_max);
            for wp in st_tbl.iter().take((s_max.min(47) as usize) + 1) {
                *fsum += f64::from(wp.x) + f64::from(wp.y);
                h.i32((wp.x * 16.0).round() as i32);
                h.i32((wp.y * 16.0).round() as i32);
            }
        } else {
            h.i32(0);
            h.i32(0);
        }

        let exact_start = mv % 2 == 0;
        let mut mv_state = HumanMoveState {
            progress_rate: if (mv & 1) != 0 { 0.25 } else { 0.75 },
            route_table: [start_v; 48],
            ..HumanMoveState::default()
        };
        let pos_x = if exact_start { sx } else { sx + rng.range(-3, 3) };
        let pos_y = if exact_start { sy } else { sy + rng.range(-3, 3) };
        let speed = rng.range(0, 6);
        let effect = rng.range(0, 2);
        let mut wire_r = [0u8; 24];
        if exact_start {
            wire_r[..23].copy_from_slice(&route_buf[..23]);
        }
        let act = ActionMovePacket {
            pos_x,
            pos_y,
            effect,
            speed,
            route: wire_r,
            target_x: if exact_start { cx } else { tx },
            target_y: if exact_start { cy } else { ty },
        };
        let mut ms = MoveStopState::default();
        let last_move = apply_packet_move(&mut mv_state, &act, grid, &assets.height_patch, &mut ms, legacy_compat)
            .unwrap_or_default();
        h.i32(1);
        h.i32(mv_state.max_route_index);
        h.i32(mv_state.sliding);
        h.i8(mv_state.only_move);
        h.i8(mv_state.same_height);
        h.i32((mv_state.max_speed * 10.0) as i32);
        h.i32((last_move.x * 2.0) as i32);
        h.i32((last_move.y * 2.0) as i32);
    }
}

/// Workload 4: 24 direct/area heal & damage impacts across player + boss (`m_MaxBigHp > 0`).
pub fn run_workload4_attacks(rng: &mut Lcg, h: &mut FnvHash, legacy_compat: bool) {
    let mut me = TargetHpState {
        hp: 9500,
        max_hp: 18_000,
        mp: 7200,
        max_mp: 14_000,
        big_hp: 0,
        max_big_hp: 0,
        damage_rate: 1,
    };
    let (mut req_hp, mut req_mp) = (9500u16, 7200u32);
    let mut boss = TargetHpState {
        hp: (280_000 / 4) as i16,
        max_hp: (400_000 / 4) as i16,
        mp: 0,
        max_mp: 0,
        big_hp: 280_000,
        max_big_hp: 400_000,
        damage_rate: 4,
    };

    for atk in 0..24i32 {
        let attacker_id: u16 = if atk % 3 == 0 { 1500 } else { 100 };
        let pkt_req_mp = rng.range(0, 400);
        let hit_me = rng.range(0, 1) == 0;
        match atk % 4 {
            0 => {
                let raw_dmg = -rng.range(50, 2500);
                let tgt = if hit_me { &mut me } else { &mut boss };
                apply_direct_heal_hp(tgt, hit_me, false, raw_dmg, &mut req_hp, legacy_compat);
            }
            1 => {
                let raw_dmg = if rng.range(0, 9) == 0 {
                    1_200_000
                } else {
                    rng.range(10, 4500)
                };
                let tgt = if hit_me { &mut me } else { &mut boss };
                apply_direct_damage_hp(
                    tgt,
                    hit_me,
                    false,
                    raw_dmg,
                    attacker_id,
                    pkt_req_mp,
                    &mut req_hp,
                    &mut req_mp,
                    legacy_compat,
                );
            }
            2 => {
                let raw_dmg = rng.range(10, 3000);
                let tgt = if hit_me { &mut me } else { &mut boss };
                apply_area_damage_hp(tgt, hit_me, false, raw_dmg, &mut req_hp, legacy_compat);
            }
            _ => {
                clamp_post_attack_req_hp_mp(
                    false,
                    attacker_id == 100,
                    true,
                    pkt_req_mp,
                    me.hp,
                    me.max_hp,
                    me.mp,
                    me.max_mp,
                    &mut req_hp,
                    &mut req_mp,
                );
            }
        }
        let tgt = if hit_me { &mut me } else { &mut boss };
        if tgt.hp < 0 {
            tgt.hp = 0;
        }
        if tgt.hp > tgt.max_hp {
            tgt.hp = tgt.max_hp;
        }
        h.i16(me.hp);
        h.i16(me.mp);
        h.u16(req_hp);
        h.u32(req_mp);
        h.i16(boss.hp);
        h.u32(boss.big_hp);
    }
}
