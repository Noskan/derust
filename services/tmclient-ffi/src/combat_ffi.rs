//! C ABI FFI types, rules (`GetWeaponDamage`, `SetSkillColor`, `IncSkillSel`), and movement (`MobMove*`, `MobStop`).

use std::slice;

use tmclient_combat::arena_soa::{CasterState, CombatEntity, CombatSceneState};
use tmclient_combat::movement::{mob_move, mob_move2, mob_stop};
use tmclient_combat::packets::MoveStopState;
use tmclient_combat::rules::{compute_weapon_damage, inc_skill_sel, resolve_skill_swing_color};
use tmclient_common::assets::decode_mob_bytes;
use tmclient_common::types::HeightGridInfo;

use crate::table_cache::with_cached_items;

/// C-compatible snapshot of a `TMHuman` entity inside `m_pHumanContainer`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TmCombatEntityC {
    pub id: u32,
    pub pos_x: f32,
    pub pos_y: f32,
    pub height: f32,
    pub class_id: i32,
    pub head_index: i16,
    pub face_mesh: i16,
    pub guild: u16,
    pub mantua: i8,
    pub summons: i8,
    pub die: i8,
    pub shadow: i8,
    pub party: u8,
    pub mouse_over: u8,
    pub merchant_nibble: u8,
    pub has_trade_desc: u8,
    pub in_castle_zone: u8,
    pub pad0: u8,
}

impl TmCombatEntityC {
    pub(crate) fn to_rust(self) -> CombatEntity {
        CombatEntity {
            id: self.id,
            pos: [self.pos_x, self.pos_y],
            height: self.height,
            class: self.class_id,
            head_index: self.head_index,
            face_mesh: self.face_mesh,
            guild: self.guild,
            mantua: self.mantua,
            summons: self.summons,
            die: self.die,
            shadow: self.shadow,
            party: self.party != 0,
            mouse_over: self.mouse_over != 0,
            merchant_nibble: self.merchant_nibble,
            has_trade_desc: self.has_trade_desc != 0,
            in_castle_zone: self.in_castle_zone != 0,
        }
    }
}

/// C-compatible snapshot of `m_pMyHuman` + `TMFieldScene` combat state.
#[repr(C)]
pub struct TmCombatStateC {
    pub caster_id: u32,
    pub caster_x: f32,
    pub caster_y: f32,
    pub caster_class: i32,
    pub caster_head: i16,
    pub caster_costume: i16,
    pub caster_guild: u16,
    pub caster_mantua: i8,
    pub caster_hide: i8,
    pub caster_cant_attk: i8,
    pub caster_cant_move: i8,
    pub caster_skill_black: u8,
    pub caster_party: u8,
    pub caster_moving: u8,
    pub caster_sliding: u8,
    pub caster_mount: i8,
    pub caster_dilpunch: u8,
    pub caster_jewel_glasses: u8,
    pub caster_last_move_stop: i8,
    pub caster_motion: i32,
    pub caster_progress_rate: f32,
    pub last_send_target_x: i32,
    pub last_send_target_y: i32,
    pub vec_target_x: i32,
    pub vec_target_y: i32,
    pub old_move_packet_time: u32,
    pub attack_dest_id: u32,
    pub has_move_target: u8,
    pub has_move_skill_target: u8,
    pub pk_enabled: u8,
    pub castle_war: u8,
    pub scene_id: u16,
    pub ally_guild: u16,
    pub war_guild: u16,
    pub progress: u16,
    pub portal_visible: u8,
    pub cargo_visible: u8,
    pub alt_pressed: u8,
    pub left_btn_down: u8,
    pub app_active: u8,
    pub has_ground: u8,
    pub belt3_visible: u8,
    pub auto_attack: i8,
    pub my_sanc: i32,
    pub human_speed: i32,
    pub auto_trade_target_id: u32,
    pub old_attack_time: u32,
    pub get_item_time: u32,
    pub last_set_target_time: u32,
    pub skill_last_time: [u32; 248],
    pub move_stop_next_x: i32,
    pub move_stop_next_y: i32,
    pub move_stop_cur_x: i32,
    pub move_stop_cur_y: i32,
    pub move_stop_last_x: i32,
    pub move_stop_last_y: i32,
    pub vec_my_next_x: i32,
    pub vec_my_next_y: i32,
    pub short_skills: [i8; 20],
    pub select_short_skill: i8,
    pub pad1: [u8; 3],
    pub auto_skill_num: i32,
    pub belt2_has_item: [u8; 10],
    pub belt3_has_item: [u8; 10],
    pub belt2_tex_set: [i32; 10],
    pub belt3_tex_set: [i32; 10],
    pub motion_index: i32,
    pub last_stop_opcode: u16,
    pub pad2: u16,
    pub mouse_over_idx: i32,
    pub target_idx: i32,
    pub coin: i32,
}

impl TmCombatStateC {
    pub(crate) fn to_rust(&self) -> (CasterState, CombatSceneState) {
        let caster = CasterState {
            id: self.caster_id,
            pos: [self.caster_x, self.caster_y],
            class: self.caster_class,
            head_index: self.caster_head,
            costume: self.caster_costume,
            guild: self.caster_guild,
            mantua: self.caster_mantua,
            hide: self.caster_hide,
            cant_attk: self.caster_cant_attk,
            cant_move: self.caster_cant_move,
            skill_black: self.caster_skill_black != 0,
            party: self.caster_party != 0,
            moving: self.caster_moving != 0,
            sliding: self.caster_sliding != 0,
            mount: self.caster_mount,
            dilpunch_jewel: self.caster_dilpunch != 0,
            jewel_glasses: self.caster_jewel_glasses != 0,
            motion: self.caster_motion,
            progress_rate: self.caster_progress_rate,
            last_move_stop: self.caster_last_move_stop,
            last_send_target_pos: [self.last_send_target_x, self.last_send_target_y],
            vec_target_pos: [self.vec_target_x, self.vec_target_y],
            old_move_packet_time: self.old_move_packet_time,
            attack_dest_id: self.attack_dest_id,
            has_move_target: self.has_move_target != 0,
            has_move_skill_target: self.has_move_skill_target != 0,
        };
        let b2_has = core::array::from_fn(|i| self.belt2_has_item[i] != 0);
        let b3_has = core::array::from_fn(|i| self.belt3_has_item[i] != 0);
        let scene = CombatSceneState {
            scene_id: self.scene_id,
            pk_enabled: self.pk_enabled != 0,
            castle_war: self.castle_war != 0,
            ally_guild: self.ally_guild,
            war_guild: self.war_guild,
            portal_visible: self.portal_visible != 0,
            cargo_visible: self.cargo_visible != 0,
            alt_pressed: self.alt_pressed != 0,
            left_btn_down: self.left_btn_down != 0,
            app_active: self.app_active != 0,
            has_ground: self.has_ground != 0,
            my_sanc: self.my_sanc,
            human_speed: self.human_speed,
            auto_trade_target_id: self.auto_trade_target_id,
            progress: self.progress,
            old_attack_time: self.old_attack_time,
            get_item_time: self.get_item_time,
            last_set_target_time: self.last_set_target_time,
            skill_last_time: self.skill_last_time,
            move_stop: MoveStopState {
                next_x: self.move_stop_next_x,
                next_y: self.move_stop_next_y,
                current_x: self.move_stop_cur_x,
                current_y: self.move_stop_cur_y,
                last_x: self.move_stop_last_x,
                last_y: self.move_stop_last_y,
            },
            vec_my_next: [self.vec_my_next_x, self.vec_my_next_y],
            short_skills: self.short_skills,
            select_short_skill: self.select_short_skill,
            auto_attack: self.auto_attack,
            auto_skill_num: self.auto_skill_num,
            belt2_has_item: b2_has,
            belt2_tex_set: self.belt2_tex_set,
            belt3_has_item: b3_has,
            belt3_tex_set: self.belt3_tex_set,
            belt3_visible: self.belt3_visible != 0,
            motion_index: self.motion_index,
            last_stop_opcode: self.last_stop_opcode,
            mouse_over_idx: (self.mouse_over_idx >= 0).then_some(self.mouse_over_idx as usize),
            target_idx: (self.target_idx >= 0).then_some(self.target_idx as usize),
            coin: self.coin,
            ..CombatSceneState::default()
        };
        (caster, scene)
    }

    pub(crate) fn write_back(&mut self, caster: &CasterState, scene: &CombatSceneState) {
        self.caster_moving = u8::from(caster.moving);
        self.caster_last_move_stop = caster.last_move_stop;
        self.last_send_target_x = caster.last_send_target_pos[0];
        self.last_send_target_y = caster.last_send_target_pos[1];
        self.vec_target_x = caster.vec_target_pos[0];
        self.vec_target_y = caster.vec_target_pos[1];
        self.old_move_packet_time = caster.old_move_packet_time;
        self.attack_dest_id = caster.attack_dest_id;
        self.has_move_target = u8::from(caster.has_move_target);
        self.has_move_skill_target = u8::from(caster.has_move_skill_target);
        self.progress = scene.progress;
        self.old_attack_time = scene.old_attack_time;
        self.last_set_target_time = scene.last_set_target_time;
        self.skill_last_time = scene.skill_last_time;
        self.move_stop_next_x = scene.move_stop.next_x;
        self.move_stop_next_y = scene.move_stop.next_y;
        self.move_stop_cur_x = scene.move_stop.current_x;
        self.move_stop_cur_y = scene.move_stop.current_y;
        self.move_stop_last_x = scene.move_stop.last_x;
        self.move_stop_last_y = scene.move_stop.last_y;
        self.vec_my_next_x = scene.vec_my_next[0];
        self.vec_my_next_y = scene.vec_my_next[1];
        self.select_short_skill = scene.select_short_skill;
        self.belt2_tex_set = scene.belt2_tex_set;
        self.belt3_tex_set = scene.belt3_tex_set;
        self.motion_index = scene.motion_index;
        self.last_stop_opcode = scene.last_stop_opcode;
        self.mouse_over_idx = scene.mouse_over_idx.map_or(-1, |i| i as i32);
        self.target_idx = scene.target_idx.map_or(-1, |i| i as i32);
    }
}

/// Evaluates `TMFieldScene::GetWeaponDamage()` safely (fixing negative `sIndex` OOB).
/// # Safety
/// `mob_ptr` (`1024`B) and `item_list_bytes` (`6500 * 140`B) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_combat_weapon_damage(mob_ptr: *const u8, item_list_bytes: *const u8) -> i32 {
    if mob_ptr.is_null() || item_list_bytes.is_null() {
        return 0;
    }
    let mob = decode_mob_bytes(unsafe { &*mob_ptr.cast::<[u8; 1024]>() }).unwrap_or_default();
    unsafe {
        with_cached_items(item_list_bytes, |items, soa| {
            compute_weapon_damage(&mob, items, Some(soa))
        })
    }
}

/// Resolves `TMFieldScene::SetSkillColor`, returning `1` when swing texture applies or `0` otherwise.
/// # Safety
/// `out_tex` and `out_hide` must be valid mutable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_combat_skill_color(
    attacker_id: u32,
    attacker_head: i16,
    skill_idx: i8,
    music_index: i32,
    out_tex: *mut u32,
    out_hide: *mut i32,
) -> i32 {
    if let Some((tex, hide)) = resolve_skill_swing_color(attacker_id, attacker_head, skill_idx, music_index) {
        if !out_tex.is_null() {
            unsafe { *out_tex = tex };
        }
        if !out_hide.is_null() {
            unsafe { *out_hide = i32::from(hide) };
        }
        1
    } else {
        0
    }
}

/// Evaluates `TMFieldScene::IncSkillSel` on `inout_state`.
/// # Safety
/// `inout_state` must point to a valid mutable [`TmCombatStateC`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_combat_inc_skill_sel(inout_state: *mut TmCombatStateC) {
    let Some(st) = (unsafe { inout_state.as_mut() }) else {
        return;
    };
    let (caster, mut scene) = st.to_rust();
    inc_skill_sel(&mut scene);
    st.write_back(&caster, &scene);
}

/// Evaluates `TMFieldScene::MobMove` (`mode2 == false`) or `MobMove2` (`mode2 == true`).
/// # Safety
/// `inout_state` and `out_trigger_route` must be valid mutable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_combat_mob_move(
    inout_state: *mut TmCombatStateC,
    vx: f32,
    vy: f32,
    vz: f32,
    server_time: u32,
    mode2: bool,
    out_trigger_route: *mut i32,
) -> i32 {
    let Some(st) = (unsafe { inout_state.as_mut() }) else {
        return 0;
    };
    let (mut caster, mut scene) = st.to_rust();
    let (ret, trig) = if mode2 {
        mob_move2(&mut caster, &mut scene, [vx, vz], server_time)
    } else {
        mob_move(&mut caster, &mut scene, [vx, vy, vz], server_time)
    };
    st.write_back(&caster, &scene);
    if !out_trigger_route.is_null() {
        unsafe { *out_trigger_route = i32::from(trig) };
    }
    ret
}

/// Evaluates `TMFieldScene::MobStop`, writing any 52-byte `MSG_Action` (`0x366`) into `out_pkt52`.
///
/// # Safety
/// Pointer arguments must reference valid `TmCombatStateC`, heightmap, ground mask, and `52`-byte output.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_combat_mob_stop(
    inout_state: *mut TmCombatStateC,
    aim_x: f32,
    aim_z: f32,
    server_time: u32,
    h_pos_x: i32,
    h_pos_y: i32,
    h_width: i32,
    h_height: i32,
    hmap_ptr: *const i8,
    ground_off_x: f32,
    ground_off_y: f32,
    ground_mask128x128: *const i8,
    out_pkt52: *mut u8,
) -> i32 {
    let Some(st) = (unsafe { inout_state.as_mut() }) else {
        return 0;
    };
    if hmap_ptr.is_null() || h_width <= 0 || h_height <= 0 {
        return 0;
    }
    let hgrid = HeightGridInfo {
        pos_x: h_pos_x,
        pos_y: h_pos_y,
        width: h_width,
        height: h_height,
    };
    let hmap = unsafe { slice::from_raw_parts(hmap_ptr, (h_width * h_height) as usize) };
    let (mut caster, mut scene) = st.to_rust();
    mob_stop(
        &mut caster,
        &mut scene,
        [aim_x, aim_z],
        server_time,
        hgrid,
        hmap,
        |pos| unsafe {
            crate::world_queries_ffi::tmclient_ground_get_mask_raw(
                ground_off_x,
                ground_off_y,
                ground_mask128x128,
                pos[0],
                pos[1],
            )
        },
    );
    st.write_back(&caster, &scene);
    if let Some(pkt) = scene.sent_packets.first()
        && pkt.len() == 52
        && !out_pkt52.is_null()
    {
        unsafe { slice::from_raw_parts_mut(out_pkt52, 52) }.copy_from_slice(pkt);
        1
    } else {
        0
    }
}
