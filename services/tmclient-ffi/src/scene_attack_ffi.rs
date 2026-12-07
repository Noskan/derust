//! C ABI FFI entrypoints for `TMFieldScene::OnPacketAttack` HP/MP/`BigHp` reducers,
//! off-screen `REQMobByID` check, punch delay LUT, and `OnPacketCNFMobKill` memo formatter
//! (`Wave 5 / Frente 1`, `legacy_compat = false`).

use std::slice;

use tmclient_combat::packets::{DamEntry, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO};
use tmclient_scene::attack_impact::{
    TargetHpState, apply_area_damage_hp, apply_area_heal_hp, apply_direct_damage_hp, apply_direct_heal_hp,
    check_offscreen_attacker_should_req_mob, clamp_post_attack_req_hp_mp, compute_punch_extra_delay_ms,
    finalize_target_hp_bounds, format_pvp_killer_memo,
};

/// C-compatible target HP/MP/`BigHp` snapshot for `OnPacketAttack` impact reducers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TmTargetHpC {
    pub hp: i16,
    pub max_hp: i16,
    pub mp: i16,
    pub max_mp: i16,
    pub big_hp: u32,
    pub max_big_hp: u32,
    pub damage_rate: i8,
    pub pad0: [u8; 3],
}

/// Checks off-screen attacker `REQMobByID` without mutating `Dam[0].TargetID` or over-reading
/// short `MSG_AttackOne` (`0x39D`) / `MSG_AttackTwo` (`0x39E`) packets.
///
/// # Safety
/// `dam_bytes_ptr` must reference at least `8 * target_count` readable bytes (`1`, `2`, or `13` `STRUCT_DAM`s).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_check_offscreen_req_mob(
    dam_bytes_ptr: *const u8,
    opcode: u16,
    my_human_id: u16,
    skill_index: i16,
) -> i32 {
    if dam_bytes_ptr.is_null() {
        return 0;
    }
    let count = match opcode {
        OPCODE_ATTACK_ONE => 1usize,
        OPCODE_ATTACK_TWO => 2usize,
        _ => 13usize,
    };
    let raw = unsafe { slice::from_raw_parts(dam_bytes_ptr, count * 8) };
    let mut dam = [DamEntry::default(); 13];
    for (i, slot) in dam.iter_mut().take(count).enumerate() {
        let off = i * 8;
        slot.target_id = u16::from_le_bytes([raw[off], raw[off + 1]]);
        slot.damage = i32::from_le_bytes([raw[off + 4], raw[off + 5], raw[off + 6], raw[off + 7]]);
    }
    i32::from(check_offscreen_attacker_should_req_mob(
        &dam,
        count,
        my_human_id,
        skill_index,
    ))
}

/// Dispatches `OnPacketAttack` HP/MP/`BigHp` reducers (`legacy_compat = false`):
/// `mode = 0` (`direct_heal`), `1` (`direct_damage`), `2` (`area_heal`), `3` (`area_damage`), `4` (`finalize_bounds`).
///
/// # Safety
/// `inout_hp`, `inout_req_hp`, and `inout_req_mp` must reference valid mutable variables.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_apply_hp_impact(
    mode: i32,
    inout_hp: *mut TmTargetHpC,
    is_my_human: u8,
    flag_local: u8,
    raw_damage: i32,
    attacker_id: u16,
    pkt_req_mp: i32,
    inout_req_hp: *mut u16,
    inout_req_mp: *mut u32,
) {
    if inout_hp.is_null() || inout_req_hp.is_null() || inout_req_mp.is_null() {
        return;
    }
    let c = unsafe { &mut *inout_hp };
    let req_hp = unsafe { &mut *inout_req_hp };
    let req_mp = unsafe { &mut *inout_req_mp };
    let mut t = TargetHpState {
        hp: c.hp,
        max_hp: c.max_hp,
        mp: c.mp,
        max_mp: c.max_mp,
        big_hp: c.big_hp,
        max_big_hp: c.max_big_hp,
        damage_rate: c.damage_rate,
    };
    let me = is_my_human != 0;
    let fl = flag_local != 0;
    match mode {
        0 => apply_direct_heal_hp(&mut t, me, fl, raw_damage, req_hp, false),
        1 => apply_direct_damage_hp(
            &mut t,
            me,
            fl,
            raw_damage,
            attacker_id,
            pkt_req_mp,
            req_hp,
            req_mp,
            false,
        ),
        2 => apply_area_heal_hp(&mut t, me, fl, raw_damage, req_hp),
        3 => apply_area_damage_hp(&mut t, me, fl, raw_damage, req_hp, false),
        4 => finalize_target_hp_bounds(&mut t, fl, req_hp),
        _ => {}
    }
    c.hp = t.hp;
    c.mp = t.mp;
    c.big_hp = t.big_hp;
}

/// Clamps `(m_nReqHP, m_nReqMP)` after `PacketAttack_ApplyTargets`, returning `1` when
/// `UpdateScoreUI(*out_ui_code)` should run.
///
/// # Safety
/// `inout_req_hp`, `inout_req_mp`, and `out_ui_code` must be valid mutable pointers.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_clamp_post_attack_req(
    flag_local: u8,
    attacker_is_me: u8,
    primary_target_is_me: u8,
    pkt_req_mp: i32,
    my_hp: i16,
    my_max_hp: i16,
    my_mp: i16,
    my_max_mp: i16,
    inout_req_hp: *mut u16,
    inout_req_mp: *mut u32,
    out_ui_code: *mut u32,
) -> i32 {
    if inout_req_hp.is_null() || inout_req_mp.is_null() {
        return 0;
    }
    if let Some(code) = clamp_post_attack_req_hp_mp(
        flag_local != 0,
        attacker_is_me != 0,
        primary_target_is_me != 0,
        pkt_req_mp,
        my_hp,
        my_max_hp,
        my_mp,
        my_max_mp,
        unsafe { &mut *inout_req_hp },
        unsafe { &mut *inout_req_mp },
    ) {
        if !out_ui_code.is_null() {
            unsafe { *out_ui_code = code };
        }
        1
    } else {
        0
    }
}

/// Computes punch animation extra delay in milliseconds (`dwDelayTable[36]`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_scene_compute_punch_delay_ms(
    n_class: i32,
    has_attacker: u8,
    attacker_skin_mesh_type: i32,
    skill_index: i16,
    motion_raw: u8,
) -> u32 {
    let skin = (has_attacker != 0).then_some(attacker_skin_mesh_type);
    compute_punch_extra_delay_ms(n_class, skin, skill_index, motion_raw)
}

/// Formats `[%02d:%02d:%02d] Killer[%s] ` safely even when `killer_name_ptr` is null (`pAttacker == nullptr`).
///
/// # Safety
/// `out_buf` must reference `out_cap` mutable bytes; `killer_name_ptr` may be null or point to `16` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_format_pvp_killer_memo(
    hour: u16,
    minute: u16,
    second: u16,
    killer_name_ptr: *const u8,
    out_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    if out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let name_opt = (!killer_name_ptr.is_null()).then(|| unsafe { slice::from_raw_parts(killer_name_ptr, 16) });
    let text = format_pvp_killer_memo(hour, minute, second, name_opt);
    let src = text.as_bytes();
    let n = src.len().min(out_cap - 1);
    let dst = unsafe { slice::from_raw_parts_mut(out_buf, out_cap) };
    dst[..n].copy_from_slice(&src[..n]);
    dst[n] = 0;
    n as i32
}
