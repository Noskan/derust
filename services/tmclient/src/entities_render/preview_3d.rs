//! 4-slot 3D character-selection turntable, pose, equipment look, and `+15`/Anct weapon sheen
//! resolver (`CharSelectPreview3D`) for `SetMatrixForUI` sub-viewports (**Phase 3 — Wave 18 Part B**).

#![forbid(unsafe_code)]

use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
use tmclient_assets::skin_resolver::{SkinFrameParams, compute_skin_frame_tick};
use tmclient_common::world::define_skin_mesh_type;
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_entities::anisound_triggers::{AniFrameSoundInput, lookup_frame_sound};
use tmclient_entities::human_auras::{RefineAuraInput, RefineAuraOutput, resolve_refine_aura};
use tmclient_entities::human_frame_step::{HumanFrameStepInput, clamp_route_pair, step_human_frame_move};
use tmclient_entities::human_lifecycle::compute_char_height_scale;
use tmclient_entities::motion_fsm::*;
use tmclient_scene::human_look::{ResolvedHumanEquip, mirror_dual_wield_if_wtype_41, resolve_packet_mob_item};
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_scene::select_char_fsm::{CREATE_CLASS_STATS, MAX_CHAR_SLOTS};

use super::FieldActor;
use crate::scenes::{CharSlotPreview, SelectCharScene};
use crate::widgets::{ScreenRect, UiDrawPrimitive};

/// `RenderDevice::SetMatrixForUI` projection constants (`RenderDevice.cpp:826-842`).
pub const UI_PREVIEW_FOV_Y_RAD: f32 = 0.1;
pub const UI_PREVIEW_ASPECT_SCALE: f32 = 0.94;
pub const UI_PREVIEW_Z_NEAR: f32 = 10.0;
pub const UI_PREVIEW_Z_FAR: f32 = 100.0;
pub const UI_PREVIEW_CAM_Z: f32 = 50.0;

/// Class-specific showcase attack motions (`TMSelectCharScene.cpp:1273-1287`: `TK`, `FM`, `BM`, `HT`).
pub const CLASS_SHOWCASE_MOTIONS: [i32; MAX_CHAR_SLOTS] =
    [MOTION_ATTACK02, MOTION_ATTACK06, MOTION_ATTACK05, MOTION_ATTACK05];

/// Resting unselected character yaw (`-45°` matching `TMSelectCharScene.cpp:343`).
pub const DEFAULT_REST_YAW_RAD: f32 = -FRAC_PI_4;

/// Duration (`ms`) of one selection showcase attack flourish before settling into `STAND02`.
pub const SELECTION_FLOURISH_MS: u32 = 700;

/// Ready-to-render 3D character preview descriptor for one of the 4 `SelectCharScene` slots.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlotPreview3DDescriptor {
    pub slot_index: usize,
    pub occupied: bool,
    pub selected: bool,
    pub hovered: bool,
    pub use_world_stage: bool,
    pub world_pos: [f32; 3],
    pub world_yaw_rad: f32,
    pub viewport: ScreenRect,
    pub view_proj: [[f32; 4]; 4],
    pub class_index: usize,
    pub bone_ani_index: i32,
    pub motion: i32,
    pub motion_start_ms: u32,
    pub skin_ani_slot: i32,
    pub skin_fps: u32,
    pub turntable_yaw_rad: f32,
    pub char_scale: f32,
    pub focus_height_y: f32,
    pub weapon_types: [i32; 2],
    pub resolved_equip: ResolvedHumanEquip,
    pub right_weapon_sheen: RefineAuraOutput,
    pub part_sheens: [RefineAuraOutput; 8],
}

/// Stateful 4-slot 3D character-selection turntable and equipment/sheen resolver.
#[derive(Debug, Clone)]
pub struct CharSelectPreview3D {
    slots: [(f32, u32, bool, u32); MAX_CHAR_SLOTS],
    last_create_mode: bool,
    pub turntable_speed_rad_per_sec: f32,
}

impl Default for CharSelectPreview3D {
    fn default() -> Self {
        Self::new()
    }
}

impl CharSelectPreview3D {
    /// Creates a [`CharSelectPreview3D`] with default `-45°` slot angles and `0.95 rad/s` turntable rotation.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: [(DEFAULT_REST_YAW_RAD, 0, false, 0); MAX_CHAR_SLOTS],
            last_create_mode: false,
            turntable_speed_rad_per_sec: 0.95,
        }
    }

    /// Applies an interactive mouse-drag yaw delta (`rad`) to `slot_idx` (`0..4`).
    pub fn rotate_slot_by(&mut self, slot_idx: usize, delta_rad: f32) {
        if let Some(st) = self.slots.get_mut(slot_idx)
            && delta_rad.is_finite()
        {
            st.0 = (st.0 + delta_rad).rem_euclid(TAU);
        }
    }

    /// Consumes [`SelectCharScene`]'s 4-slot [`CharSlotPreview`] array and emitted
    /// [`UiDrawPrimitive::Preview3D`] sub-viewports, stepping turntable angles and resolving
    /// `ECHAR_MOTION`, `bone_ani_index`, equipment meshes, and `+9..+15`/Anct weapon sheens.
    pub fn sync_and_step(
        &mut self,
        scene: &SelectCharScene,
        prims: &[UiDrawPrimitive],
        look: LookTableView<'_>,
        ani: &AniSoundTable,
        now_ms: u32,
        dt_sec: f32,
    ) -> [SlotPreview3DDescriptor; MAX_CHAR_SLOTS] {
        let viewports = extract_slot_viewports(prims);
        let ok = dt_sec.is_finite() && dt_sec > 0.0;
        let dt = if ok { dt_sec } else { 0.0 };
        if self.last_create_mode != scene.in_create_mode {
            self.last_create_mode = scene.in_create_mode;
            for st in &mut self.slots {
                (st.1, st.2, st.3) = (0, false, now_ms);
            }
        }
        core::array::from_fn(|idx| {
            let (slot_data, sel) = if scene.in_create_mode {
                (&scene.sample_slots[idx], scene.creation_class == Some(idx))
            } else {
                let s = &scene.account.slots[idx];
                (s, scene.selected_slot == Some(idx) && s.occupied)
            };
            let st = &mut self.slots[idx];
            if sel && !st.2 {
                // `TMSelectCharScene.cpp:1273-1287`: showcase attack flourishes play only on `m_pSampleHuman`
                // in character-creation mode; existing characters stay in `STAND02` when selected.
                st.1 = if scene.in_create_mode {
                    now_ms.saturating_add(SELECTION_FLOURISH_MS)
                } else {
                    0
                };
                st.3 = now_ms;
            }
            st.2 = sel;
            if sel {
                st.0 = (st.0 + dt * self.turntable_speed_rad_per_sec).rem_euclid(TAU);
            } else {
                st.0 += (DEFAULT_REST_YAW_RAD - st.0) * (dt * 6.0).clamp(0.0, 1.0);
            }
            let in_fl = scene.in_create_mode && now_ms < st.1;
            build_slot_descriptor((idx, sel, in_fl, st.3), slot_data, st.0, viewports[idx], look, ani)
        })
    }
}

/// Resolves the character skeleton `bone_ani_index` (`0` = `ch01` male `TK`/`BM`, `1` = `ch02`
/// female `FM`/`HT`, or `define_skin_mesh_type` when `ItemList` carries an explicit class).
#[must_use]
pub fn resolve_class_bone_ani_index(class_index: usize, head_index: i16, look_table: LookTableView<'_>) -> i32 {
    let c = look_table.item_class(i32::from(head_index));
    let (s, fem) = (define_skin_mesh_type(c), i32::from(matches!(class_index % 4, 1 | 3)));
    if c > 0 { s } else { fem }
}

/// Computes the analytical left-handed `[0, 1]` clip-space `view * proj` matrix matching
/// `RenderDevice::SetMatrixForUI` (`RenderDevice.cpp:826-842`, column-major `[[f32; 4]; 4]`).
#[must_use]
pub fn compute_set_matrix_for_ui_view_proj(vp: ScreenRect, focus_height_y: f32) -> [[f32; 4]; 4] {
    let valid_vp = vp.height > 1.0 && vp.width > 1.0;
    let raw_aspect = if valid_vp { vp.width / vp.height } else { 800.0 / 600.0 };
    let y_scale = 1.0 / (UI_PREVIEW_FOV_Y_RAD * 0.5).tan();
    let x_scale = y_scale / (raw_aspect * UI_PREVIEW_ASPECT_SCALE).max(0.1);
    let q = UI_PREVIEW_Z_FAR / (UI_PREVIEW_Z_FAR - UI_PREVIEW_Z_NEAR);
    let (ty, tz) = (-focus_height_y, UI_PREVIEW_CAM_Z);
    [
        [-x_scale, 0.0, 0.0, 0.0],
        [0.0, y_scale, 0.0, 0.0],
        [0.0, 0.0, -q, -1.0],
        [0.0, ty * y_scale, tz * q - UI_PREVIEW_Z_NEAR * q, tz],
    ]
}

pub(crate) fn eval_human_motion(
    ri: &MotionRemapInput,
    (wl, ms, mfps): (i32, f32, u32),
    foc: bool,
    ani: &AniSoundTable,
) -> Option<(MotionRemapOutput, MotionPostOutput)> {
    let rem = resolve_motion_remap(ri)?;
    let (ext, smt, slot) = (rem.ext_class, ri.skin_mesh_type, rem.skin_ani_slot);
    let bspd = if ext >= 0 {
        ani.ext_speed(ext as usize, smt, slot)
    } else {
        ani.speed(smt, slot)
    };
    let (mut pi, pre) = (MotionPostInput::default(), rem.has_pre_fps != 0);
    (pi.resolved_motion, pi.class_id, pi.skin_mesh_type) = (rem.resolved_motion, ri.class_id, smt);
    (pi.weapon_type_index, pi.weapon_type_l, pi.mount_skin_mesh_type) =
        (ri.weapon_type_index, wl, ri.mount_skin_mesh_type);
    (pi.max_speed, pi.scale, pi.mount_scale) = (ri.max_speed, ri.scale, ms);
    pi.base_table_speed = if pre { rem.pre_fps } else { bspd.max(mfps) };
    pi.mount_table_speed = ani.speed(ri.mount_skin_mesh_type, rem.mount_ani_slot).max(20);
    pi.table_sound_14 = ani.sound(smt, 14) as i32;
    (pi.face_mesh, pi.mantua, pi.mount, pi.is_focused, pi.is_human_branch) =
        (ri.face_mesh, ri.mantua, ri.mount, u8::from(foc), rem.is_human_branch);
    Some((rem, resolve_post_motion(&pi)))
}

pub(crate) fn apply_actor_motion(a: &mut FieldActor, m: [i32; 2], t: bool, ani: &AniSoundTable, now: u32) -> i32 {
    let (eq, mnt) = (&a.resolved_equip, &a.resolved_equip.mount);
    let mut ri = MotionRemapInput::default();
    (ri.requested_motion, ri.requested_loop, ri.class_id) = (m[0], m[1], a.class_id);
    (ri.skin_mesh_type, ri.weapon_type_index) = (a.skin_mesh_type, a.weapon_types[0]);
    (ri.mount_skin_mesh_type, ri.max_speed, ri.scale) = (mnt.skin_mesh_type, a.move_state.max_speed, a.scale);
    (ri.head_index, ri.face_mesh, ri.helm_mesh) = (eq.head_index, eq.look.face_mesh, eq.look.helm_mesh);
    (ri.mount_mesh0, ri.is_in_town, ri.is_party) = (mnt.look.mesh0, u8::from(t), u8::from(a.is_party));
    (ri.mantua, ri.mount) = (eq.mantua, mnt.mounted);
    let Some((rem, post)) = eval_human_motion(&ri, (a.weapon_types[1], mnt.scale, 20), a.is_local_player, ani) else {
        return a.motion;
    };
    (a.motion, a.anim_timing.0) = (rem.resolved_motion, [rem.skin_ani_slot, rem.mount_ani_slot]);
    (a.anim_timing.1, a.timers_ms[3], a.last_sfx_key) = ([post.skin_fps.max(1), post.mount_fps], now, None);
    rem.resolved_motion
}

/// Computes `[want_angle, move_to_angle, turn_delta_angle]` facing `(dx, dz)` with WYD's `+90°`
/// skin-root convention (`TMHuman_Combat.cpp:69-80`) and shortest-arc `[-PI, PI]` delta wrapping.
#[must_use]
pub(crate) fn compute_turn_target(current_yaw: f32, dx: f32, dz: f32) -> [f32; 3] {
    let want = dx.atan2(dz) + FRAC_PI_2;
    let mut delta = want - current_yaw;
    while delta > PI {
        delta -= TAU;
    }
    while delta < -PI {
        delta += TAU;
    }
    [current_yaw + delta, current_yaw, delta]
}

pub(crate) fn step_actor_kinematics<F>(a: &mut FieldActor, now: u32, t: bool, ani: &AniSoundTable, sh: &mut F) -> bool
where
    F: FnMut(f32, f32) -> f32,
{
    // Resolve the current `(route_index, next_route_index)` BEFORE reading `route_table` so step
    // transitions never interpolate the previous segment at `progress ~= 0.0` (1-tile snapback).
    let (ri, ni, seg_moving) = if a.move_state.max_route_index > 0 {
        let unit_ms = if a.move_state.max_speed.is_finite() && a.move_state.max_speed > 0.0 {
            ((1000.0 / a.move_state.max_speed) as u32).max(1)
        } else {
            1000
        };
        let raw_idx = (now.wrapping_sub(a.timers_ms[0]) / unit_ms) as i32;
        clamp_route_pair(raw_idx, a.move_state.max_route_index)
    } else {
        (0, 0, false)
    };
    let (rc, rn) = (
        a.move_state.route_table[ri as usize],
        a.move_state.route_table[ni as usize],
    );
    if a.move_state.max_route_index > 0 && seg_moving && ri != a.move_state.last_route_index {
        let (dx, dz) = (rn.x - rc.x, rn.y - rc.y);
        if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
            a.yaw_interp = compute_turn_target(a.yaw_rad, dx, dz);
            a.timers_ms[1] = now;
        }
    }
    let (ms, eq, smt) = (&a.move_state, &a.resolved_equip, a.resolved_equip.mount.skin_mesh_type);
    let (mut fi, gh0, gh1) = (HumanFrameStepInput::default(), sh(rc.x, rc.y), sh(rn.x, rn.y));
    (fi.server_time_ms, fi.start_move_time_ms, fi.move_to_time_ms) = (now, a.timers_ms[0], a.timers_ms[1]);
    (fi.dead_time_ms, fi.char_id, fi.class_id) = (a.timers_ms[2], u32::from(a.id.0), a.class_id);
    (fi.skin_mesh_type, fi.mount_skin_mesh_type, fi.motion) = (a.skin_mesh_type, smt, a.motion);
    (fi.scene_type, fi.max_route_index, fi.will_die) = (3, ms.max_route_index, a.death_state.0);
    (fi.max_speed, fi.scale, fi.current_height) = (ms.max_speed, a.scale, a.world_pos[1]);
    (fi.current_angle, fi.want_angle, fi.move_to_angle) = (a.yaw_rad, a.yaw_interp[0], a.yaw_interp[1]);
    (fi.turn_delta_angle, fi.ground_curr_h, fi.ground_next_h) = (a.yaw_interp[2], gh0, gh1);
    (fi.route_curr, fi.route_next, fi.face_mesh) = ([rc.x, rc.y], [rn.x, rn.y], eq.look.face_mesh);
    (fi.start_tile, fi.target_tile) = ([rc.x as i32, rc.y as i32], [ms.target_pos.x, ms.target_pos.y]);
    (fi.helm_mesh, fi.die_flag, fi.same_height) = (eq.look.helm_mesh, a.death_state.1, ms.same_height);
    (fi.is_party, fi.mount) = (u8::from(a.is_party), eq.mount.mounted);
    let step = step_human_frame_move(&fi);
    if step.corpse_expired != 0 && !a.is_local_player {
        return false;
    }
    if a.move_state.max_route_index > 0 {
        (a.world_pos, a.yaw_rad) = ([step.pos_xz[0], step.smoothed_height, step.pos_xz[1]], step.new_angle);
        (a.move_state.last_route_index, a.move_state.progress_rate) = (step.route_index, step.progress_rate);
        if a.move_state.same_height == 1 && step.clear_same_height != 0 {
            a.move_state.same_height = 0;
            a.move_state.max_route_index = 0;
            let (txf, tyf) = (
                a.move_state.target_pos.x as f32 + 0.5,
                a.move_state.target_pos.y as f32 + 0.5,
            );
            (a.world_pos[0], a.world_pos[2]) = (txf, tyf);
            a.move_state
                .route_table
                .fill(tmclient_scene::human_route::Vec2f { x: txf, y: tyf });
            apply_actor_motion(a, [MOTION_STAND01, 1], t, ani, now);
        } else if step.is_moving == 0 && matches!(a.motion, MOTION_RUN | MOTION_WALK) {
            a.move_state.max_route_index = 0;
            a.move_state.sliding = 0;
            apply_actor_motion(a, [MOTION_STAND01, 1], t, ani, now);
        }
    } else {
        // `D3-12`: dead player corpses (`id < 1000`) rest on ground without sinking into terrain.
        let sink = if a.id.is_player() { 0.0 } else { step.die_sink_height };
        a.world_pos[1] = sh(a.world_pos[0], a.world_pos[2]) + sink;
        // Return one-shot combat / hit / level-up animations cleanly back to `MOTION_STAND01` once elapsed.
        if !a.move_state.is_dead
            && a.death_state.0 == 0
            && matches!(a.motion, MOTION_ATTACK01..=MOTION_STRIKE | MOTION_LEVELUP)
        {
            let fps = a.anim_timing.1[0].max(1);
            let clip_ms = (20_000 / fps).clamp(400, 1_100);
            if now.wrapping_sub(a.timers_ms[3]) >= clip_ms {
                apply_actor_motion(a, [MOTION_STAND01, 1], t, ani, now);
            }
        }
    }
    true
}

pub(crate) fn poll_actor_frame_sfx(
    a: &mut FieldActor,
    (now, ws, w): (u32, i32, bool),
    tbl: &AniSoundTable,
    out: &mut Vec<i32>,
) {
    let (lk, mnt) = (&a.resolved_equip.look, &a.resolved_equip.mount);
    let (m_on, m_sk) = (mnt.mounted > 0, mnt.skin_mesh_type);
    let (sfx_skin, m_fps) = (
        if m_on { m_sk } else { a.skin_mesh_type },
        a.anim_timing.1[1].max(a.anim_timing.1[0]),
    );
    let sp = SkinFrameParams {
        bone_ani_index: sfx_skin.clamp(0, 99),
        server_time_ms: now,
        start_time_ms: 0,
        start_offset_ms: a.timers_ms[3],
        fps: (if m_on { m_fps } else { a.anim_timing.1[0] }).max(1),
        num_ani_cut: 16,
        ani_base_index: 0,
        num_ani_frame: 28,
    };
    if let Some(t) = compute_skin_frame_tick(sp)
        && a.last_sfx_key != Some((a.motion, t.frame_offset))
    {
        a.last_sfx_key = Some((a.motion, t.frame_offset));
        let mut si = AniFrameSoundInput::default();
        let tbs = tbl.sound(a.skin_mesh_type, a.anim_timing.0[0]) as i32;
        (si.motion, si.frame_offset, si.skin_mesh_type) = (a.motion, t.frame_offset, sfx_skin);
        (si.class_id, si.walk_snd_index, si.scale) = (a.class_id, ws, a.scale);
        (si.pos_x, si.pos_y, si.table_base_sound) = (a.world_pos[0], a.world_pos[2], tbs);
        (si.face_mesh, si.head_mesh, si.is_focused) = (lk.face_mesh, lk.helm_mesh, u8::from(a.is_local_player));
        (si.hide, si.in_water) = (u8::from(a.hide), u8::from(w));
        if let Some(snd) = lookup_frame_sound(&si).filter(|&s| s > 0) {
            out.push(snd);
        }
    }
}

fn extract_slot_viewports(primitives: &[UiDrawPrimitive]) -> [ScreenRect; MAX_CHAR_SLOTS] {
    let mut rects = core::array::from_fn(|i| ScreenRect::new(40.0 + (i as f32) * 180.0, 110.0, 156.0, 300.0));
    let mut seq = 0_usize;
    for prim in primitives {
        if let UiDrawPrimitive::Preview3D { dst_rect, obj_index } = *prim {
            if let Ok(idx) = usize::try_from(obj_index)
                && let Some(dst) = rects.get_mut(idx)
            {
                *dst = dst_rect;
            } else if let Some(dst) = rects.get_mut(seq) {
                (*dst, seq) = (dst_rect, seq + 1);
            }
        }
    }
    rects
}

fn build_slot_descriptor(
    (slot_index, selected, in_fl, motion_start_ms): (usize, bool, bool, u32),
    slot: &CharSlotPreview,
    yaw: f32,
    vp: ScreenRect,
    look: LookTableView<'_>,
    ani: &AniSoundTable,
) -> SlotPreview3DDescriptor {
    let cls_idx = slot.class_index.min(MAX_CHAR_SLOTS - 1);
    let (focus_y, mut d) = (CREATE_CLASS_STATS[cls_idx].1, SlotPreview3DDescriptor::default());
    (d.slot_index, d.viewport, d.view_proj) = (slot_index, vp, compute_set_matrix_for_ui_view_proj(vp, focus_y));
    (d.class_index, d.turntable_yaw_rad, d.focus_height_y) = (cls_idx, yaw, focus_y);
    if !slot.occupied {
        (d.bone_ani_index, d.char_scale, d.skin_fps) = (resolve_class_bone_ani_index(cls_idx, 0, look), 0.9, 30);
        return d;
    }
    let mut eq = resolve_packet_mob_item(look, &slot.equip, 0, 0, 0, 0, 0, 0, false, false);
    mirror_dual_wield_if_wtype_41(look, slot.equip[6].index, &mut eq.look, &mut eq.sanc_info);
    let bone_ani = resolve_class_bone_ani_index(cls_idx, eq.head_index, look);
    let [wr, wl] = [7, 6].map(|k| look.weapon_type(i32::from(slot.equip[k].index)));
    let char_scale = compute_char_height_scale(0, true, f32::from(slot.score.con_stat), slot.display_level());
    let sel_m = [MOTION_STAND02, CLASS_SHOWCASE_MOTIONS[cls_idx]][usize::from(in_fl)];
    let mut ri = MotionRemapInput::default();
    (ri.requested_motion, ri.requested_loop) = (if selected { sel_m } else { MOTION_STAND01 }, i32::from(!in_fl));
    (ri.class_id, ri.skin_mesh_type, ri.weapon_type_index) = (1 << cls_idx, bone_ani, wr);
    (ri.scale, ri.head_index, ri.mantua) = (char_scale, eq.head_index, eq.mantua);
    (ri.face_mesh, ri.helm_mesh) = (eq.look.face_mesh, eq.look.helm_mesh);
    let (rem, post) = eval_human_motion(&ri, (wl, 1.0, 24), false, ani).unwrap_or_default();
    let god_cos = u8::from((4150..=4200).contains(&slot.equip[12].index));
    let sheens: [RefineAuraOutput; 8] = core::array::from_fn(|i| {
        let mut a = RefineAuraInput::default();
        (a.sanc_level, a.legend_type) = (eq.sanc_info.sanc[i], eq.sanc_info.legend[i]);
        (a.color_effect, a.god_cos) = (eq.color_info.sanc[i], god_cos);
        resolve_refine_aura(&a)
    });
    (d.occupied, d.selected, d.bone_ani_index, d.char_scale) = (true, selected, bone_ani, char_scale);
    (d.motion, d.motion_start_ms, d.skin_ani_slot, d.skin_fps) = (
        rem.resolved_motion,
        motion_start_ms,
        rem.skin_ani_slot,
        post.skin_fps.max(1),
    );
    (d.weapon_types, d.resolved_equip, d.right_weapon_sheen, d.part_sheens) = ([wr, wl], eq, sheens[6], sheens);
    d
}
