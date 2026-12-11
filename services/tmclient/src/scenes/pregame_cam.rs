//! Pre-game `UI/*CamAction*.bin` keyframe camera evaluator, 3D pedestal coordinate projector,
//! and `SelectChar` / `SelectServer` bridge helpers.

#![forbid(unsafe_code)]

use core::f32::consts::FRAC_PI_4;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_scene::item_look_soa::LookTableView;

use crate::{
    audio::AudioEngine,
    bootstrap::ClientBootstrapData,
    build_channel_ip_grid,
    camera::{Camera3D, mat4_mul_vec4},
    clock_input::UiInputSnapshot,
    entities_render::{CharSelectPreview3D, SlotPreview3DDescriptor},
    pump_widget_arena,
    scenes::{
        StrDefTable,
        select_char::{PANEL_CHAR_INFO, PANEL_CREATE_CHAR, SelectCharScene},
        select_char_layout::emit_projected_char_plaques,
        select_server::{SelectServerScene, default_select_server_rc_records},
        select_server_layout::append_char_preview_primitives,
    },
    vfs::AssetVfs,
    widgets::{ScreenRect, UiDrawPrimitive, WidgetArena},
};

/// Default character resting yaw (`-45°`, `TMSelectCharScene.cpp:343`, facing `(-1, 0, -1)` via `yaw - FRAC_PI_2`).
pub const WORLD_PEDESTAL_REST_YAW_RAD: f32 = -FRAC_PI_4;

/// Active pre-game 3D camera mode shared between [`crate::bridge_2d::SceneBridge2D`] and [`super::PregameStage3D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PregameCamMode {
    /// `TMSelectServerScene` (`m_nDemoType == 1`: `Env/Character.trn` + `UI/DemoCamAction2.bin`).
    SelectServer { elapsed_ms: u32 },
    /// `TMSelectCharScene` (`Select` camp pedestals vs `Create` upper-temple pedestals).
    SelectChar {
        elapsed_ms: u32,
        in_create_mode: bool,
        panel_open: bool,
        focused_slot: Option<usize>,
    },
}

impl Default for PregameCamMode {
    fn default() -> Self {
        Self::SelectServer { elapsed_ms: 0 }
    }
}

/// Decoded 28-byte `ST_CAMERA_TICK` keyframe from `UI/*CamAction*.bin` (`TMScene::ReadCameraPos`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CamKeyframe {
    pub tick_ms: u32,
    pub pos: [f32; 3],
    pub horizon_rad: f32,
    pub vertical_rad: f32,
}

/// Parses a `UI/*CamAction*.bin` keyframe stream (`i32 count` + `count * 28 B` records).
#[must_use]
pub fn parse_cam_action_bin(bytes: &[u8]) -> Vec<CamKeyframe> {
    if bytes.len() < 4 {
        return Vec::new();
    }
    let raw_n = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).clamp(0, 256) as usize;
    let rf = |s: &[u8], o: usize| f32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
    bytes[4..]
        .as_chunks::<28>()
        .0
        .iter()
        .take(raw_n)
        .map(|c| CamKeyframe {
            tick_ms: u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
            pos: [rf(c, 8), rf(c, 12), rf(c, 16)],
            horizon_rad: rf(c, 20),
            vertical_rad: rf(c, 24),
        })
        .collect()
}

/// Evaluates `(eye_pos, horizon_rad, vertical_rad)` along `track` at `elapsed_ms` (`TMScene::CameraAction`).
#[must_use]
pub fn eval_cam_track(track: &[CamKeyframe], elapsed_ms: u32, looping: bool) -> Option<([f32; 3], f32, f32)> {
    let (first, last) = (track.first()?, track.last()?);
    if track.len() == 1 || last.tick_ms == 0 {
        return Some((last.pos, last.horizon_rad, last.vertical_rad));
    }
    let raw_t = elapsed_ms.saturating_add(100);
    let t = if looping { raw_t % last.tick_ms.max(1) } else { raw_t };
    if t <= first.tick_ms {
        return Some((first.pos, first.horizon_rad, first.vertical_rad));
    }
    for pair in track.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t >= a.tick_ms && t < b.tick_ms {
            let r = ((t - a.tick_ms) as f32 / ((b.tick_ms - a.tick_ms).max(1) as f32)).clamp(0.0, 1.0);
            let lerp = |u: f32, v: f32| u + (v - u) * r;
            let pos = [
                lerp(a.pos[0], b.pos[0]),
                lerp(a.pos[1], b.pos[1]),
                lerp(a.pos[2], b.pos[2]),
            ];
            return Some((
                pos,
                lerp(a.horizon_rad, b.horizon_rad),
                lerp(a.vertical_rad, b.vertical_rad),
            ));
        }
    }
    Some((last.pos, last.horizon_rad, last.vertical_rad))
}

/// Exact 3D pedestal `[x, y, z]` for `slot_idx` (`0..4`) (`TMSelectCharScene.cpp:345-351, 2051-2057`).
#[must_use]
pub fn selchar_pedestal_world_pos(slot_idx: usize, in_create_mode: bool) -> [f32; 3] {
    let t = (slot_idx.min(3) as f32) * 0.333_f32;
    let ((x0, z0), (x1, z1), y) = if in_create_mode {
        ((2082.0_f32, 2077.2_f32), (2077.2_f32, 2082.0_f32), 4.09_f32)
    } else {
        ((2053.0_f32, 2048.2_f32), (2048.2_f32, 2053.0_f32), 0.10_f32)
    };
    [x0 + (x1 - x0) * t, y, z0 + (z1 - z0) * t]
}

/// Builds the standalone 3D [`Camera3D`] for `mode` and `vp_wh` (`TMCamera::m_bStandAlone == 1`).
#[must_use]
pub fn build_pregame_camera(
    mode: PregameCamMode,
    vp_wh: [u32; 2],
    demo_track: &[CamKeyframe],
    sel_track: &[CamKeyframe],
) -> Camera3D {
    let aspect = (vp_wh[0].max(1) as f32) / (vp_wh[1].max(1) as f32);
    let (eye, hor, ver) = match mode {
        PregameCamMode::SelectServer { elapsed_ms } => {
            eval_cam_track(demo_track, elapsed_ms, true).unwrap_or(([2112.55, 2.2, 2088.0], 4.71, -0.10))
        }
        PregameCamMode::SelectChar {
            elapsed_ms,
            in_create_mode,
            panel_open,
            focused_slot,
        } => {
            // `TMSelectCharScene::LookSampleHuman` (`TMSelectCharScene.cpp:1730-1790`): zoom to ~4.0 m
            // in front of `focused_slot` shifted slightly right so the selected hero stands centered on
            // the open left stage without neighboring pedestals bleeding behind the right panel.
            if panel_open && let Some(slot) = focused_slot {
                let tgt = selchar_pedestal_world_pos(slot, in_create_mode);
                let eye_y = if in_create_mode { 5.19 } else { 1.30 };
                ([tgt[0] - 2.30, eye_y, tgt[2] - 3.25], FRAC_PI_4, 0.0)
            } else if in_create_mode {
                let eye = if panel_open {
                    [2071.75, 5.5, 2070.55]
                } else {
                    [2072.0, 5.5, 2072.0]
                };
                (eye, FRAC_PI_4, -0.05)
            } else if panel_open {
                ([2043.75, 2.0, 2042.55], FRAC_PI_4, -0.04)
            } else {
                let (p, h, v) =
                    eval_cam_track(sel_track, elapsed_ms, false).unwrap_or(([2044.0, 2.0, 2044.0], FRAC_PI_4, -0.04));
                (p, h, v.min(0.32) - 0.08)
            }
        }
    };
    let cv = ver.cos();
    let dir = [hor.cos() * cv, ver.sin(), hor.sin() * cv];
    let tgt = [eye[0] + dir[0] * 18.0, eye[1] + dir[1] * 18.0, eye[2] + dir[2] * 18.0];
    Camera3D::from_look_at(eye, tgt, aspect)
}

/// Projects a 3D world point `[x, y, z]` into 2D screen coordinates `(px, py, clip_w)`.
#[must_use]
pub fn project_world_to_screen(vp_mat: [[f32; 4]; 4], vp_wh: [u32; 2], pt: [f32; 3]) -> Option<([f32; 2], f32)> {
    let c = mat4_mul_vec4(vp_mat, [pt[0], pt[1], pt[2], 1.0]);
    (c[3] > 0.1).then(|| {
        let (vw, vh) = (vp_wh[0].max(1) as f32, vp_wh[1].max(1) as f32);
        let (nx, ny) = (c[0] / c[3], c[1] / c[3]);
        ([(nx * 0.5 + 0.5) * vw, (0.5 - ny * 0.5) * vh], c[3])
    })
}

/// Projects all 4 `SelectCharScene` 3D pedestal capsules onto `vp_wh` for 3D picking & 2D nameplates.
pub fn project_world_stage_slots(
    slots: &mut [SlotPreview3DDescriptor; 4],
    cam: &Camera3D,
    vp_wh: [u32; 2],
    in_create_mode: bool,
    hovered_slot: Option<usize>,
) {
    let vp_mat = cam.view_proj_matrix();
    for (idx, s) in slots.iter_mut().enumerate() {
        let pos = selchar_pedestal_world_pos(idx, in_create_mode);
        let top = [pos[0], pos[1] + 1.85 * s.char_scale.max(0.8), pos[2]];
        (s.use_world_stage, s.world_pos) = (true, pos);
        s.world_yaw_rad = WORLD_PEDESTAL_REST_YAW_RAD;
        s.hovered = hovered_slot == Some(idx) && s.occupied;
        if let (Some((f_xy, _)), Some((h_xy, _))) = (
            project_world_to_screen(vp_mat, vp_wh, pos),
            project_world_to_screen(vp_mat, vp_wh, top),
        ) {
            let h_px = (f_xy[1] - h_xy[1]).abs().clamp(48.0, 420.0);
            let w_px = (h_px * 0.50).clamp(44.0, 220.0);
            s.viewport = ScreenRect::new(h_xy[0] - w_px * 0.5, h_xy[1].min(f_xy[1]), w_px, h_px);
        }
    }
}

pub(crate) fn build_fresh_server_scene(
    vfs: &AssetVfs,
    boot: &ClientBootstrapData,
    rc_bytes: Option<&[u8]>,
    ui_ref: Option<&[[u8; 64]]>,
) -> SelectServerScene {
    let arena = rc_bytes
        .and_then(|b| WidgetArena::from_rc_bin(b, ui_ref).ok())
        .unwrap_or_else(|| WidgetArena::from_records(&default_select_server_rc_records(), ui_ref));
    let (day_of_month, weekday) = crate::bootstrap::current_calendar_day_and_weekday();
    let mut srv = SelectServerScene::new(arena, boot.sn_table, build_channel_ip_grid(boot), day_of_month);
    if let Ok(htm) = vfs.read("serv00.htm") {
        let g = srv.selected_group_idx.unwrap_or(0);
        srv.apply_serv_htm(g, &htm, weekday);
    }
    srv
}

pub(crate) fn selchar_cam_mode(chr: &SelectCharScene, elapsed_ms: u32) -> PregameCamMode {
    let (pid, focused_slot) = if chr.in_create_mode {
        (PANEL_CREATE_CHAR, chr.creation_class)
    } else {
        (PANEL_CHAR_INFO, chr.selected_slot)
    };
    let panel_open = chr.widgets.get(pid).is_some_and(|n| n.visible);
    PregameCamMode::SelectChar {
        elapsed_ms,
        in_create_mode: chr.in_create_mode,
        panel_open,
        focused_slot,
    }
}

pub(crate) fn step_select_char_input(
    chr: &mut SelectCharScene,
    (snap, vp_wh, now_ms): (&UiInputSnapshot, [u32; 2], u32),
    (strdef, audio): (&StrDefTable, &mut AudioEngine),
    (previews, preview_3d, hovered_slot): (
        &[SlotPreview3DDescriptor; 4],
        &mut CharSelectPreview3D,
        &mut Option<usize>,
    ),
) -> (Vec<Vec<u8>>, bool) {
    chr.layout_for_viewport(vp_wh);
    let locked_before = !chr.is_unlocked();
    let (cx, cy) = (snap.cursor_x as f32, snap.cursor_y as f32);
    let over_ui = chr.widgets.hit_test(cx, cy).is_some();
    let evs = pump_widget_arena(&mut chr.widgets, snap, now_ms, audio);
    let hit_ui = over_ui || !evs.is_empty();
    for ev in evs {
        chr.handle_widget_event(ev, now_ms, strdef);
    }
    if snap.keys_pressed.contains(&0x1B) {
        if chr
            .widgets
            .get(crate::scenes::select_char::PANEL_DELETE_PW)
            .is_some_and(|n| n.visible)
        {
            chr.handle_widget_event(crate::widgets::WidgetEvent::ButtonClicked(65_887), now_ms, strdef);
        } else if chr.in_create_mode {
            chr.handle_widget_event(crate::widgets::WidgetEvent::ButtonClicked(1_552), now_ms, strdef);
        } else if chr
            .widgets
            .get(crate::scenes::select_char::PANEL_NUMERIC_KEYPAD)
            .is_some_and(|n| n.visible)
        {
            chr.handle_widget_event(crate::widgets::WidgetEvent::ButtonClicked(66_434), now_ms, strdef);
        }
    }
    if locked_before && !chr.is_unlocked() {
        for &b in snap
            .typed_cp1252
            .iter()
            .chain(snap.keys_pressed.iter().filter(|&&k| matches!(k, 8 | 13)))
        {
            chr.on_char_cp1252(b, now_ms, strdef);
        }
    }
    // `D1-18`: block hovering or clicking hidden 3D pedestals while Delete/Keypad modals are open,
    // or non-focused pedestals while solo-focus `PANEL_CHAR_INFO` / `PANEL_CREATE_CHAR` is open!
    let modal_blocks_stage = chr
        .widgets
        .get(crate::scenes::select_char::PANEL_DELETE_PW)
        .is_some_and(|n| n.visible)
        || chr
            .widgets
            .get(crate::scenes::select_char::PANEL_NUMERIC_KEYPAD)
            .is_some_and(|n| n.visible);
    let solo_focus = if chr.in_create_mode {
        chr.widgets
            .get(crate::scenes::select_char::PANEL_CREATE_CHAR)
            .is_some_and(|n| n.visible)
            .then_some(chr.creation_class)
            .flatten()
    } else {
        chr.widgets
            .get(crate::scenes::select_char::PANEL_CHAR_INFO)
            .is_some_and(|n| n.visible)
            .then_some(chr.selected_slot)
            .flatten()
    };
    *hovered_slot = (!hit_ui && !modal_blocks_stage && chr.is_unlocked())
        .then(|| {
            previews
                .iter()
                .find(|p| p.occupied && solo_focus.is_none_or(|f| f == p.slot_index) && p.viewport.contains(cx, cy))
                .map(|p| p.slot_index)
        })
        .flatten();
    if snap.left_just_pressed
        && let Some(si) = *hovered_slot
    {
        let ok = if chr.in_create_mode {
            chr.select_creation_class(si, strdef)
        } else {
            chr.select_slot(si, strdef)
        };
        if ok {
            let _ = audio.play_sfx(57, 0.0, 0, u64::from(now_ms));
        }
    }
    if snap.right_down && snap.mouse_dx != 0 && chr.is_unlocked() {
        let rot = hovered_slot.or(if chr.in_create_mode {
            chr.creation_class
        } else {
            chr.selected_slot
        });
        if let Some(si) = rot {
            preview_3d.rotate_slot_by(si, snap.mouse_dx as f32 * 0.01);
        }
    }
    chr.tick(now_ms);
    (chr.take_outbound_packets(), chr.return_to_server_select)
}

pub(crate) fn emit_select_char_frame(
    chr: &mut SelectCharScene,
    (preview_3d, last_previews): (&mut CharSelectPreview3D, &mut [SlotPreview3DDescriptor; 4]),
    (look, ani, cam_tracks): (LookTableView<'_>, &AniSoundTable, &(Vec<CamKeyframe>, Vec<CamKeyframe>)),
    (stage_has_world, hovered_slot): (bool, Option<usize>),
    (cam_mode, vp_wh, now_ms, dt_s): (PregameCamMode, [u32; 2], u32, f32),
    (atlas, out): (&UiTextureAtlas, &mut Vec<UiDrawPrimitive>),
) {
    chr.layout_for_viewport(vp_wh);
    let mut seed = Vec::with_capacity(4);
    append_char_preview_primitives(chr, vp_wh, &mut seed);
    let dt = if dt_s > 0.0 { dt_s } else { 0.016 };
    *last_previews = preview_3d.sync_and_step(chr, &seed, look, ani, now_ms, dt);
    if stage_has_world && chr.widgets.get(1_054_274).is_some() {
        let cam = build_pregame_camera(cam_mode, vp_wh, &cam_tracks.0, &cam_tracks.1);
        project_world_stage_slots(last_previews, &cam, vp_wh, chr.in_create_mode, hovered_slot);
    }
    emit_projected_char_plaques(chr, last_previews, out);
    chr.emit_draw_primitives(atlas, out);
    for p in last_previews.iter().filter(|p| p.occupied) {
        out.push(UiDrawPrimitive::Preview3D {
            dst_rect: p.viewport,
            obj_index: p.slot_index as i32,
        });
    }
}
