//! C ABI FFI entrypoints for `TMHuman` visual equipment, mount, dye/ten-color, status affects,
//! and HUD expiring-buff icon cadence (`Wave 5 / Frente 1`), delegating 100% of logic to
//! `#![forbid(unsafe_code)]` [`tmclient_scene`] in production mode (`legacy_compat = false`).

use std::slice;

use tmclient_common::types::{Item, MAX_EQUIP};
use tmclient_scene::human_affects::{
    AffectEntry, HumanAffectFlags, apply_packet_update_affect, evaluate_check_affect, step_affect_icon_blink,
};
use tmclient_scene::human_look::{
    HumanLookInfo, HumanSancInfo, ResolvedHumanEquip, mirror_dual_wield_if_wtype_41, resolve_packet_mob_item,
};
use tmclient_scene::human_look_wire::{apply_color_item, resolve_packet_equip_item};
use tmclient_scene::human_mount::{MountLook, MountSanc, MountState, apply_mount_costume};
use tmclient_scene::item_look_soa::affect_skill_type_at;

use crate::table_cache::with_cached_look_view;

/// C-compatible resolved equipment, refinement, mantle, familiar, and mount visual snapshot.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TmResolvedHumanEquipC {
    pub head_index: i16,
    pub helm_index: i16,
    pub citizen: i16,
    pub familiar: i16,
    pub costume: i16,
    pub fam_count: i16,
    pub mantua_index: i16,
    pub mantua_skin: u16,
    pub legend: i8,
    pub mantua: i8,
    pub mantua_legend: i8,
    pub mantua_sanc: i8,
    pub damage_rate: i8,
    pub mounted: i8,
    pub last_mount: i8,
    pub play_sound_276: u8,
    pub mount_dead: i32,
    pub mount_skin_mesh_type: i32,
    pub mount_index: i16,
    pub pad0: i16,
    pub mount_scale: f32,
    pub mount_hp: i32,
    pub mount_max_hp: i32,
    pub look: HumanLookInfo,
    pub sanc_info: HumanSancInfo,
    pub color_info: HumanSancInfo,
    pub mount_look: MountLook,
    pub mount_sanc: MountSanc,
    pub mount_old_sanc: MountSanc,
    pub pad1: u16,
}

impl TmResolvedHumanEquipC {
    fn from_rust(r: &ResolvedHumanEquip) -> Self {
        Self {
            head_index: r.head_index,
            helm_index: r.helm_index,
            citizen: r.citizen,
            familiar: r.familiar,
            costume: r.costume,
            fam_count: r.fam_count,
            mantua_index: r.mantua_index,
            mantua_skin: r.mantua_skin,
            legend: r.legend,
            mantua: r.mantua,
            mantua_legend: r.mantua_legend,
            mantua_sanc: r.mantua_sanc,
            damage_rate: r.damage_rate,
            mounted: r.mount.mounted,
            last_mount: r.mount.last_mount,
            play_sound_276: u8::from(r.mount.play_sound_276),
            mount_dead: r.mount_dead,
            mount_skin_mesh_type: r.mount.skin_mesh_type,
            mount_index: r.mount.mount_index,
            pad0: 0,
            mount_scale: r.mount.scale,
            mount_hp: r.mount.mount_hp,
            mount_max_hp: r.mount.mount_max_hp,
            look: r.look,
            sanc_info: r.sanc_info,
            color_info: r.color_info,
            mount_look: r.mount.look,
            mount_sanc: r.mount.sanc,
            mount_old_sanc: r.mount.old_sanc,
            pad1: 0,
        }
    }

    fn to_rust(self) -> ResolvedHumanEquip {
        ResolvedHumanEquip {
            head_index: self.head_index,
            helm_index: self.helm_index,
            citizen: self.citizen,
            legend: self.legend,
            look: self.look,
            sanc_info: self.sanc_info,
            color_info: self.color_info,
            mantua_index: self.mantua_index,
            mantua_skin: self.mantua_skin,
            mantua: self.mantua,
            mantua_legend: self.mantua_legend,
            mantua_sanc: self.mantua_sanc,
            familiar: self.familiar,
            costume: self.costume,
            fam_count: self.fam_count,
            damage_rate: self.damage_rate,
            mount: MountState {
                mounted: self.mounted,
                last_mount: self.last_mount,
                play_sound_276: self.play_sound_276 != 0,
                skin_mesh_type: self.mount_skin_mesh_type,
                mount_index: self.mount_index,
                scale: self.mount_scale,
                look: self.mount_look,
                sanc: self.mount_sanc,
                old_sanc: self.mount_old_sanc,
                mount_hp: self.mount_hp,
                mount_max_hp: self.mount_max_hp,
            },
            mount_dead: self.mount_dead,
        }
    }
}

/// Evaluates `TMHuman::SetPacketMOBItem` (`legacy_compat = false`) against cached `SceneItemLookSoA`.
///
/// # Safety
/// `item_list_bytes` (`6500 * 140`B), `equip16_bytes` (`16 * 8`B), and `out_res` must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_resolve_packet_mob_item(
    item_list_bytes: *const u8,
    equip16_bytes: *const u8,
    total_kill: u16,
    prev_mounted: i8,
    prev_mantua_index: i16,
    prev_mantua_skin: u16,
    prev_mantua_legend: i8,
    prev_mantua_sanc: i8,
    is_my_human: u8,
    out_res: *mut TmResolvedHumanEquipC,
) -> i32 {
    if item_list_bytes.is_null() || equip16_bytes.is_null() || out_res.is_null() {
        return 0;
    }
    let eq_raw = unsafe { slice::from_raw_parts(equip16_bytes, MAX_EQUIP * 8) };
    let equip: [Item; MAX_EQUIP] = core::array::from_fn(|i| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&eq_raw[i * 8..(i + 1) * 8]);
        Item::from_le_bytes(b)
    });
    let resolved = unsafe {
        with_cached_look_view(item_list_bytes, |view| {
            resolve_packet_mob_item(
                view,
                &equip,
                total_kill,
                prev_mounted,
                prev_mantua_index,
                prev_mantua_skin,
                prev_mantua_legend,
                prev_mantua_sanc,
                is_my_human != 0,
                false,
            )
        })
    };
    unsafe { *out_res = TmResolvedHumanEquipC::from_rust(&resolved) };
    1
}

/// Evaluates `TMHuman::SetPacketEquipItem` (`legacy_compat = false`), updating `inout_res` in place.
///
/// # Safety
/// `item_list_bytes` (`6500 * 140`B), `s_equip16_ptr` (`16` `u16`s), and `inout_res` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_resolve_packet_equip_item(
    item_list_bytes: *const u8,
    s_equip16_ptr: *const u16,
    total_kill: u16,
    inout_res: *mut TmResolvedHumanEquipC,
) -> i32 {
    if item_list_bytes.is_null() || s_equip16_ptr.is_null() || inout_res.is_null() {
        return 0;
    }
    let s_slice = unsafe { slice::from_raw_parts(s_equip16_ptr, MAX_EQUIP) };
    let mut s_equip = [0u16; MAX_EQUIP];
    s_equip.copy_from_slice(s_slice);
    let prev = unsafe { (*inout_res).to_rust() };
    let next = unsafe {
        with_cached_look_view(item_list_bytes, |view| {
            resolve_packet_equip_item(view, &s_equip, total_kill, &prev, false)
        })
    };
    unsafe { *inout_res = TmResolvedHumanEquipC::from_rust(&next) };
    1
}

/// Mirrors `EF_WTYPE == 41` dual-wield left-hand visuals onto right-hand slots.
///
/// # Safety
/// `item_list_bytes`, `inout_look` (`32`B `HUMAN_LOOKINFO`), and `inout_sanc` (`16`B `SANC_INFO`) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_mirror_dual_wield(
    item_list_bytes: *const u8,
    equip6_idx: i16,
    inout_look: *mut HumanLookInfo,
    inout_sanc: *mut HumanSancInfo,
) {
    if item_list_bytes.is_null() || inout_look.is_null() || inout_sanc.is_null() {
        return;
    }
    let look = unsafe { &mut *inout_look };
    let sanc = unsafe { &mut *inout_sanc };
    unsafe {
        with_cached_look_view(item_list_bytes, |view| {
            mirror_dual_wield_if_wtype_41(view, equip6_idx, look, sanc);
        });
    }
}

/// Evaluates `TMHuman::SetColorItem` (`legacy_compat = false`, fixing `Legend6 +=` and signed shift).
///
/// # Safety
/// `inout_sanc` (`16`B), `inout_color` (`16`B), and `equip2_16_ptr` (`16`B) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_apply_color_item(
    inout_sanc: *mut HumanSancInfo,
    inout_color: *mut HumanSancInfo,
    equip2_16_ptr: *const u8,
) {
    if inout_sanc.is_null() || inout_color.is_null() || equip2_16_ptr.is_null() {
        return;
    }
    let mut eq2 = [0u8; MAX_EQUIP];
    eq2.copy_from_slice(unsafe { slice::from_raw_parts(equip2_16_ptr, MAX_EQUIP) });
    apply_color_item(unsafe { &mut *inout_sanc }, unsafe { &mut *inout_color }, &eq2, false);
}

/// Evaluates `TMHuman::SetMountCostume`.
///
/// # Safety
/// All pointer arguments must reference valid mount look/sanc/type/scale fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_apply_mount_costume(
    index: u32,
    inout_look: *mut MountLook,
    inout_sanc: *mut MountSanc,
    inout_old_sanc: *mut MountSanc,
    inout_skin_type: *mut i32,
    inout_scale: *mut f32,
) {
    if inout_look.is_null()
        || inout_sanc.is_null()
        || inout_old_sanc.is_null()
        || inout_skin_type.is_null()
        || inout_scale.is_null()
    {
        return;
    }
    apply_mount_costume(
        index,
        unsafe { &mut *inout_look },
        unsafe { &mut *inout_sanc },
        unsafe { &mut *inout_old_sanc },
        unsafe { &mut *inout_skin_type },
        unsafe { &mut *inout_scale },
    );
}

/// Evaluates `TMHuman::CheckAffect` (`legacy_compat = false`, clearing sticky `m_DilpunchJewel`).
///
/// # Safety
/// `us_affect32_ptr` (`32` `u16`s), `st_affect32_ptr` (`32` `STRUCT_AFFECT`s), and `inout_flags` must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_check_affect(
    us_affect32_ptr: *const u16,
    st_affect32_ptr: *const AffectEntry,
    class_id: i32,
    face_mesh: i16,
    left_index: i16,
    right_index: i16,
    has_shield: i8,
    inout_flags: *mut HumanAffectFlags,
) {
    if us_affect32_ptr.is_null() || st_affect32_ptr.is_null() || inout_flags.is_null() {
        return;
    }
    let mut us = [0u16; 32];
    us.copy_from_slice(unsafe { slice::from_raw_parts(us_affect32_ptr, 32) });
    let mut st = [AffectEntry::default(); 32];
    st.copy_from_slice(unsafe { slice::from_raw_parts(st_affect32_ptr, 32) });
    evaluate_check_affect(
        &us,
        &st,
        class_id,
        face_mesh,
        left_index,
        right_index,
        has_shield,
        unsafe { &mut *inout_flags },
        false,
    );
}

/// Evaluates `TMHuman::OnPacketUpdateAffect`, returning `1` when `"day"` whisper should be sent.
///
/// # Safety
/// All affect array (`32` entries), start-time (`32` `u32`s), flags, and `inout_event_time` pointers must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_update_affect(
    inc_affect32_ptr: *const AffectEntry,
    inout_cur_affect32_ptr: *mut AffectEntry,
    inout_start_times32_ptr: *mut u32,
    inout_flags: *mut HumanAffectFlags,
    server_time: u32,
    year: i32,
    days: i32,
    inout_event_time: *mut u32,
) -> i32 {
    if inc_affect32_ptr.is_null()
        || inout_cur_affect32_ptr.is_null()
        || inout_start_times32_ptr.is_null()
        || inout_flags.is_null()
        || inout_event_time.is_null()
    {
        return 0;
    }
    let mut inc = [AffectEntry::default(); 32];
    inc.copy_from_slice(unsafe { slice::from_raw_parts(inc_affect32_ptr, 32) });
    let cur = unsafe { &mut *inout_cur_affect32_ptr.cast::<[AffectEntry; 32]>() };
    let starts = unsafe { &mut *inout_start_times32_ptr.cast::<[u32; 32]>() };
    let send_day = apply_packet_update_affect(
        &inc,
        cur,
        starts,
        unsafe { &mut *inout_flags },
        server_time,
        year,
        days,
        unsafe { &mut *inout_event_time },
    );
    i32::from(send_day)
}

/// Safely resolves `g_AffectSkillType[affect_type]` (`0` on OOB).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_scene_affect_skill_type(affect_type: i32) -> i32 {
    if affect_type < 0 {
        0
    } else {
        affect_skill_type_at(affect_type as usize)
    }
}

/// Evaluates HUD expiring-buff icon visibility and blink timer (`TMFieldScene::Affect_Main`).
///
/// # Safety
/// `inout_blink_time` and `inout_visible` must be valid mutable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_step_affect_blink(
    s_time: i32,
    n_time: i32,
    server_time: u32,
    inout_blink_time: *mut u32,
    inout_visible: *mut i32,
) {
    if inout_blink_time.is_null() || inout_visible.is_null() {
        return;
    }
    let mut vis = unsafe { *inout_visible != 0 };
    step_affect_icon_blink(s_time, n_time, server_time, unsafe { &mut *inout_blink_time }, &mut vis);
    unsafe { *inout_visible = i32::from(vis) };
}
