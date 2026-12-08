//! Deterministic Workload 2 (`UpdateScoreUI` / `HudAffectSoA` / `UpdateSkillBelt` / `SetCameraView`)
//! mirroring `bench_parity_legacy.cpp` 1:1.

use tmclient_common::types::BonusEffect;

use crate::camera_preset::{compute_camera_cycle, is_2nd_class};
use crate::exp_tables::{NEXT_LEVEL_G2, NEXT_LEVEL_MORTAL};
use crate::hud_score::{HudEvalInput, HudScoreSnapshot, evaluate_hud_score};
use crate::text_format::{CommaMode, STextState, format_c_int_template, write_padded_i64};
use crate::ui_types::AffectEntry;
use crate::workload::{FnvHash, Lcg, Wave6Assets, Wave6Rig};

const FACES: [i16; 8] = [1, 6, 11, 16, 21, 26, 31, 36];
const AFF_TYPES: [u8; 6] = [4, 8, 13, 29, 34, 35];

/// Runs Workload 2 across 8 HUD refresh ticks and returns the final `(pos_x, pos_y)`.
pub fn run_workload_2(
    rng: &mut Lcg,
    rig: &mut Wave6Rig,
    assets: &Wave6Assets,
    scalar_mode: bool,
    legacy_compat: bool,
    h: &mut FnvHash,
    fsum: &mut f64,
) -> (i32, i32) {
    let mut short_skills = [-1_i8; 20];
    let mut affect0_color = 0xFFFF_FFFF_u32;
    let mut camera_mode = 0_i32;
    let mut last_pos = (2100_i32, 2100_i32);

    for tick in 0..8_u32 {
        let face = FACES[rng.range(0, 7) as usize];
        rig.mob_state.mob.equip[0].index = face;
        rig.mob_state.mob.class = ((face / 10) % 4) as u8;

        let lvl = rng.range(0, 398);
        rig.mob_state.mob.current_score.level = lvl as i16;
        let is2nd = is_2nd_class(
            rig.mob_state.mob.equip[0].effects[1].value,
            rig.mob_state.mob.learned_skill[0],
        ) == 1;
        let base_exp = if is2nd {
            NEXT_LEVEL_G2[lvl as usize]
        } else {
            NEXT_LEVEL_MORTAL[lvl as usize]
        };
        let next_exp = if is2nd {
            NEXT_LEVEL_G2[lvl as usize + 1]
        } else {
            NEXT_LEVEL_MORTAL[lvl as usize + 1]
        };
        let span = if next_exp > base_exp {
            (next_exp - base_exp).min(4_000_000_000)
        } else {
            1000
        };
        rig.mob_state.exp = base_exp + (span * i64::from(rng.range(0, 100))) / 100;
        let fake_exp = rng.range(0, 50_000);

        {
            let sc = &mut rig.mob_state.mob.current_score;
            sc.max_hp = rng.range(200, 32_000);
            sc.hp = rng.range(0, sc.max_hp);
            sc.max_mp = rng.range(100, 24_000);
            sc.mp = rng.range(0, sc.max_mp);
            sc.str_stat = rng.range(10, 1500) as i16;
            sc.int_stat = rng.range(10, 1500) as i16;
            sc.dex_stat = rng.range(10, 1500) as i16;
            sc.con_stat = rng.range(10, 1500) as i16;
            for sp in &mut sc.special {
                *sp = rng.range(0, 255) as i16;
            }
            sc.damage = rng.range(50, 4500);
            sc.ac = rng.range(20, 3500);
            sc.attack_run = rng.range(0, 150) as u8;
        }
        rig.mob_state.mob.critical = rng.range(0, 220) as u8;
        for r in &mut rig.mob_state.resist {
            *r = rng.range(-20, 120) as i16;
        }

        rig.mob_state.score_bonus = rng.range(0, 50) as i16;
        rig.mob_state.special_bonus = rng.range(0, 40) as i16;
        rig.mob_state.skill_bonus = rng.range(0, 60) as i16;
        rig.mob_state.coin = rng.range(0, 950_000_000);
        let rmb_count = rng.range(0, 50_000);
        let cargo_coin = rng.range(0, 950_000_000);

        let l0_low = rng.next_u32() & 0x00FF_FFFF;
        let l0_soul = if rng.range(0, 1) != 0 { 1_u32 << 29 } else { 0 };
        rig.mob_state.mob.learned_skill[0] = l0_low | l0_soul;
        rig.mob_state.mob.learned_skill[1] = rng.next_u32() & 0x0000_0FFF;

        let wpn = assets.valid_weapons[rng.range(0, assets.valid_weapons.len() as i32 - 1) as usize];
        rig.mob_state.mob.equip[6].index = wpn;
        rig.mob_state.mob.equip[14].index = if rng.range(0, 2) == 0 {
            0
        } else {
            rng.range(2360, 2388) as i16
        };
        rig.mob_state.mob.equip[14].effects[0] = BonusEffect::from_svalue(rng.range(0, 200) as i16);
        rig.mob_state.mob.equip[15].index = if rng.range(0, 1) != 0 { 543 } else { 3197 };

        let select_short_skill = rng.range(0, 19) as i8;
        for slot in &mut short_skills {
            *slot = rng.range(-1, 95) as i8;
        }
        let weather = rng.range(0, 3);
        let pos_x = rng.range(2000, 4000);
        let pos_y = rng.range(2000, 3300);
        last_pos = (pos_x, pos_y);

        let cur_year = 24 + rng.range(0, 3);
        let cur_days = rng.range(1, 300);
        rig.us_affect.fill(0);
        rig.st_affect.fill(AffectEntry::default());
        for (us_slot, aff_slot) in rig.us_affect.iter_mut().zip(rig.st_affect.iter_mut()).take(8) {
            let ty = AFF_TYPES[rng.range(0, 5) as usize];
            *us_slot = u16::from(ty);
            aff_slot.affect_type = ty;
            aff_slot.level = rng.range(1, 200) as u8;
            aff_slot.value = rng.range(1, 100) as u16;
            aff_slot.time = if ty == 8 {
                (cur_days * 300 + rng.range(50, 9000)) as u32
            } else {
                rng.range(1, 600) as u32
            };
        }

        let un_flag = if tick.is_multiple_of(3) { 1_u32 } else { 0_u32 };
        let weapon_damage = if wpn > 0 && wpn < 6500 { 120 } else { 25 };
        let soa_ref = if scalar_mode { None } else { Some(&assets.item_soa) };
        let snap = evaluate_hud_score(
            &mut rig.mob_state,
            &assets.items,
            soa_ref,
            &assets.spells,
            &HudEvalInput {
                un_flag,
                fake_exp,
                rmb_count,
                cargo_coin,
                bet_coin: 0,
                total_kill: 0,
                select_short_skill,
                short_skills,
                orig_face_s_index: face,
                weather,
                weapon_damage,
                pos_x,
                pos_y,
                mount_dead: false,
                only_move: false,
                current_max_speed: 4.0,
                human_class: 0,
                face_mesh: 0,
                speed_up: 0,
                speed_down: 0,
                freeze: 0,
                has_mantua: true,
                mantua_skin0: 0,
                helm_index: 0,
                mounted: false,
                mount_skin_mesh_type: 0,
                mount_mesh0: 0,
                running: false,
                legacy_compat,
            },
        );

        if (un_flag & 1) == 0 {
            rig.skill_grids.update_learned(
                snap.resolved_class,
                rig.mob_state.mob.learned_skill[0],
                rig.mob_state.mob.learned_skill[1],
            );
        }
        if scalar_mode {
            rig.affect_soa
                .evaluate_scalar(&rig.us_affect, &rig.st_affect, cur_year, cur_days);
        } else {
            rig.affect_soa.load_from_aos(&rig.us_affect, &rig.st_affect);
            rig.affect_soa.evaluate_soa(cur_year, cur_days);
        }
        if let Some(col0) = rig.affect_soa.slot0_food_color {
            affect0_color = col0;
        }

        rig.skill_grids.update_belts(&short_skills, select_short_skill);
        let auto_skill_num = rng.range(0, 10);
        let is_dungeon = rng.range(0, 1) == 1;
        let cam = compute_camera_cycle(camera_mode, is_dungeon, pos_x, pos_y, 15.0);
        camera_mode = cam.new_mode;

        hash_hud_tick(
            rig,
            assets,
            &snap,
            fake_exp,
            rmb_count,
            cargo_coin,
            auto_skill_num,
            affect0_color,
            camera_mode,
            h,
        );
        *fsum += f64::from(cam.vertical_angle)
            + f64::from(cam.horizon_angle)
            + f64::from(cam.sight_length)
            + f64::from(cam.cam_height);
    }

    last_pos
}

#[allow(clippy::too_many_arguments)]
fn hash_hud_tick(
    rig: &mut Wave6Rig,
    assets: &Wave6Assets,
    snap: &HudScoreSnapshot,
    fake_exp: i32,
    rmb_count: i32,
    cargo_coin: i32,
    auto_skill_num: i32,
    affect0_color: u32,
    camera_mode: i32,
    h: &mut FnvHash,
) {
    let exp_hud = snap.exp_hud.expect("unFlag & 0x10 is 0 in Workload 2");
    let mut num = [0_u8; 64];

    h.i32(snap.max_hp);
    h.i32(snap.clamped_hp);
    h.i32(snap.hp_bar_tex);
    h.i32(snap.max_mp);
    h.i32(snap.mp);

    hash_dec_i64(h, &mut num, i64::from(snap.clamped_hp));
    hash_dec_i64(h, &mut num, i64::from(snap.mp));

    let n_exp = write_padded_i64(&mut num[..48], rig.mob_state.exp, 0, b' ');
    num[n_exp] = 0;
    rig.hud_ci_exp.comma_mode = CommaMode::Plain;
    rig.hud_ci_exp.set_text(Some(&num), 0);
    h.cstr(&rig.hud_ci_exp.primary);

    let n_next = write_padded_i64(&mut num[..48], exp_hud.next_level_exp, 0, b' ');
    num[n_next] = 0;
    rig.hud_ci_expe.comma_mode = CommaMode::Plain;
    rig.hud_ci_expe.set_text(Some(&num), 0);
    h.cstr(&rig.hud_ci_expe.primary);

    let mut fake_buf = [0_u8; 128];
    format_c_int_template(
        assets.msg(304),
        &[i64::from(fake_exp), i64::from(exp_hud.fake_exp_pct)],
        &mut fake_buf,
    );
    rig.hud_ci_fake_exp.set_text(Some(&fake_buf), 0);
    rig.hud_ci_fake_exp.set_text_color(exp_hud.fake_exp_color, 50);
    h.cstr(&rig.hud_ci_fake_exp.primary);

    hash_dec_i64(h, &mut num, i64::from(exp_hud.display_level));

    format_padded10_into(&mut rig.hud_money1, rig.mob_state.coin);
    h.cstr(&rig.hud_money1.primary);
    format_padded10_into(&mut rig.hud_money4, rmb_count);
    h.cstr(&rig.hud_money4.primary);
    format_padded10_into(&mut rig.hud_cargo_coin, cargo_coin);
    h.cstr(&rig.hud_cargo_coin.primary);

    let face_idx = rig.mob_state.mob.equip[0].index;
    if face_idx >= 40 {
        rig.hud_ci_class.set_text(Some(b"Monster"), 0);
        rig.hud_ci_class2.set_text(Some(b" "), 0);
    } else if face_idx % 10 >= 6 {
        rig.hud_ci_class
            .set_text(Some(assets.msg(121 + snap.pre_class as usize)), 0);
        rig.hud_ci_class2
            .set_text(Some(assets.msg(121 + (face_idx / 10) as usize)), 0);
    } else {
        rig.hud_ci_class
            .set_text(Some(assets.msg(121 + snap.pre_class as usize)), 0);
        rig.hud_ci_class2.set_text(Some(b" "), 0);
    }
    h.cstr(&rig.hud_ci_class.primary);
    h.cstr(&rig.hud_ci_class2.primary);

    let sc = &rig.mob_state.mob.current_score;
    hash_dec_i64(h, &mut num, i64::from(sc.str_stat));
    hash_dec_i64(h, &mut num, i64::from(sc.int_stat));
    hash_dec_i64(h, &mut num, i64::from(sc.dex_stat));
    hash_dec_i64(h, &mut num, i64::from(sc.con_stat));

    for (&sp_val, &sp_cap) in sc.special.iter().zip(snap.mastery_caps.iter()) {
        let mut p = write_padded_i64(&mut num[..16], i64::from(sp_val), 3, b' ');
        num[p] = b'/';
        p += 1;
        p += write_padded_i64(&mut num[p..32], i64::from(sp_cap), 3, b' ');
        num[p] = 0;
        h.cstr(&num);
        h.u32(0xFFFF_FFFF);
    }

    for _ in 0..3 {
        h.i32(0);
    }
    for (&b_max, &b_cur) in exp_hud.bars_max.iter().zip(exp_hud.bars_cur.iter()) {
        h.i32(b_max);
        h.i32(b_cur);
    }
    for &idx in &rig.skill_grids.sec_mortal {
        h.i16(idx);
    }
    for &idx in &rig.skill_grids.sec_sephira {
        h.i16(idx);
    }
    for (slot_idx, (&b1, &b2)) in rig
        .skill_grids
        .belt_bar1
        .iter()
        .zip(rig.skill_grids.belt_bar2.iter())
        .enumerate()
    {
        h.i16(b1);
        h.i16(b2);
        h.i32(i32::from((slot_idx as i32 + 1) <= auto_skill_num));
    }

    hash_dec_i64(h, &mut num, i64::from(sc.damage));
    hash_dec_i64(h, &mut num, i64::from(snap.skill_damage));
    hash_dec_i64(h, &mut num, i64::from(snap.speed_int));
    hash_dec_i64(h, &mut num, i64::from(sc.ac));

    let p_as = write_padded_i64(&mut num[..20], i64::from(snap.attack_speed_pct), 0, b' ');
    num[p_as] = b'%';
    num[p_as + 1] = 0;
    h.cstr(&num);

    let mut p_cr = write_padded_i64(&mut num[..16], i64::from(snap.critical_tenths / 10), 0, b' ');
    num[p_cr] = b'.';
    p_cr += 1;
    p_cr += write_padded_i64(&mut num[p_cr..32], i64::from(snap.critical_tenths % 10), 0, b' ');
    num[p_cr] = b'%';
    num[p_cr + 1] = 0;
    h.cstr(&num);

    for &rv in &snap.resists_display {
        hash_dec_i64(h, &mut num, i64::from(rv));
    }
    for slot in 0..10_usize {
        h.i32(0);
        h.cstr(b"");
        h.u32(if slot == 0 { affect0_color } else { 0xFFFF_FFFF });
        h.i32(0);
        h.cstr(b"");
    }
    h.i32(i32::from(snap.kingdom_flag_visible));
    h.i32(0);
    h.i32(camera_mode);
}

#[inline]
fn hash_dec_i64(h: &mut FnvHash, buf: &mut [u8; 64], val: i64) {
    let n = write_padded_i64(&mut buf[..48], val, 0, b' ');
    buf[n] = 0;
    h.cstr(buf);
}

#[inline]
fn format_padded10_into(st: &mut STextState, val: i32) {
    let mut buf = [0_u8; 32];
    let n = write_padded_i64(&mut buf[..24], i64::from(val), 10, b' ');
    buf[n] = 0;
    st.comma_mode = CommaMode::Plain;
    st.set_text(Some(&buf), 0);
}
