//! Left-handed Direct3D9 / `wgpu` `[0, 1]` clip-space 3D camera, isometric view presets,
//! `SetMatrixForUI` 3D preview projection, 6-plane Gribb-Hartmann frustum sphere culling,
//! and `GetPickRayVector` -> `tmclient_world::ground_pick_batch` (`0..63` clamped) terrain picking.

use core::f32::consts::{FRAC_PI_4, PI, TAU};
use tmclient_ui::camera_preset::{CameraPreset, compute_camera_cycle};
use tmclient_world::{GroundChunkSoA, ground_pick_batch::*};

/// Legacy `RenderDevice::m_fFOVY` multiplier (`fov_y_rad = 0.25 * PI = 45°`).
pub const DEFAULT_FOV_Y_FACTOR: f32 = 0.25;
/// Effective D3D9 near clip plane (`g_ClipNear * 1.4f = 0.69 * 1.4`, `RenderDevice.cpp:814`).
pub const DEFAULT_CLIP_NEAR: f32 = 0.69 * 1.4;
/// Legacy `g_ClipFar` far clip plane in meters (`TMGlobal.cpp:24`).
pub const DEFAULT_CLIP_FAR: f32 = 540.0;
/// Default maximum isometric sight distance (`TMCamera.cpp:16`).
pub const DEFAULT_MAX_CAM_LEN: f32 = 15.0;
/// Default minimum zoom distance (`TMCamera.cpp:45`).
pub const DEFAULT_MIN_CLOSE: f32 = 1.3;
/// Default vertical focus offset (`m_fSightTarget`, `TMCamera.cpp:28`).
pub const DEFAULT_SIGHT_TARGET: f32 = 3.0;
/// Default `SetMatrixForUI` camera Z distance (`RenderDevice.cpp:835`).
pub const UI_PREVIEW_DEFAULT_DIST: f32 = 50.0;

/// Column-major `4x4` identity matrix matching WGSL `mat4x4<f32>`.
#[rustfmt::skip]
pub const fn mat4_identity() -> [[f32; 4]; 4] {
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
}

/// Multiplies a WGSL column-major `4x4` matrix `m` (`m[col][row]`) by a column vector `v`.
pub fn mat4_mul_vec4(m: [[f32; 4]; 4], v: [f32; 4]) -> [f32; 4] {
    [0, 1, 2, 3].map(|r| m[0][r] * v[0] + m[1][r] * v[1] + m[2][r] * v[2] + m[3][r] * v[3])
}

/// Multiplies two WGSL column-major `4x4` matrices (`(A * B) * v = A * (B * v)`).
pub fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    b.map(|col| mat4_mul_vec4(a, col))
}

fn v3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn v3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn v3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn v3_norm_or(v: [f32; 3], fb: [f32; 3]) -> [f32; 3] {
    let len = v3_dot(v, v).sqrt();
    if len > 1e-6 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        fb
    }
}

/// Analytical left-handed view matrix (`D3DXMatrixLookAtLH`) stored in WGSL column-major layout.
pub fn look_at_lh(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let z = v3_norm_or(v3_sub(target, eye), [0.0, 0.0, 1.0]);
    let rx = v3_cross(up, z);
    let x = if v3_dot(rx, rx) > 1e-10 {
        v3_norm_or(rx, [1.0, 0.0, 0.0])
    } else {
        v3_norm_or(v3_cross([0.0, 0.0, 1.0], z), [1.0, 0.0, 0.0])
    };
    let y = v3_cross(z, x);
    [
        [x[0], y[0], z[0], 0.0],
        [x[1], y[1], z[1], 0.0],
        [x[2], y[2], z[2], 0.0],
        [-v3_dot(x, eye), -v3_dot(y, eye), -v3_dot(z, eye), 1.0],
    ]
}

/// Analytical left-handed `[0.0, 1.0]` depth perspective projection matrix (`D3DXMatrixPerspectiveFovLH`).
pub fn perspective_fov_lh(fov_y_rad: f32, aspect: f32, z_near: f32, z_far: f32) -> [[f32; 4]; 4] {
    let ys = 1.0 / (fov_y_rad.clamp(0.01, PI - 0.01) * 0.5).tan();
    let (xs, near) = (ys / aspect.max(1e-4), z_near.max(1e-3));
    let q = z_far.max(near + 1e-2) / (z_far.max(near + 1e-2) - near);
    [
        [xs, 0.0, 0.0, 0.0],
        [0.0, ys, 0.0, 0.0],
        [0.0, 0.0, q, 1.0],
        [0.0, 0.0, -near * q, 0.0],
    ]
}

/// Builds the `SetMatrixForUI` / `RenderForUI` 3D preview `view_proj` matrix (`RenderDevice.cpp:826-842`).
pub fn ui_preview_view_proj(aspect: f32, dist: f32, pitch: f32) -> [[f32; 4]; 4] {
    let (d, p) = (dist.abs().max(0.5), pitch.clamp(-1.55, 1.55));
    let view = look_at_lh([0.0, d * p.sin(), d * p.cos()], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let (zn, zf) = ((d * 0.2).clamp(0.1, 10.0), (d * 2.0).max(100.0));
    mat4_mul(perspective_fov_lh(0.1, aspect.max(1e-4) * 0.94, zn, zf), view)
}

/// Left-handed 3D gameplay & preview camera matching `TMCamera` and `RenderDevice`.
#[derive(Debug, Clone, PartialEq)]
pub struct Camera3D {
    pub focus_pos: [f32; 3],
    pub horizon_angle: f32,
    pub vertical_angle: f32,
    pub sight_length: f32,
    pub max_cam_len: f32,
    pub min_close: f32,
    pub cam_height: f32,
    pub camera_mode: i32,
    pub quarter_view: bool,
    pub fov_y_rad: f32,
    pub aspect: f32,
    pub z_near: f32,
    pub z_far: f32,
    explicit_pose: Option<([f32; 3], [f32; 3])>,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self::new(800.0 / 600.0)
    }
}

impl Camera3D {
    /// Creates a `Camera3D` initialized to WYD's default isometric quarter-view (`TMCamera::InitCamera`).
    pub fn new(aspect: f32) -> Self {
        Self {
            focus_pos: [0.0; 3],
            horizon_angle: 0.801_426_7,
            vertical_angle: -0.769_998_25,
            sight_length: DEFAULT_MAX_CAM_LEN,
            max_cam_len: DEFAULT_MAX_CAM_LEN,
            min_close: DEFAULT_MIN_CLOSE,
            cam_height: 0.33,
            camera_mode: 0,
            quarter_view: true,
            fov_y_rad: DEFAULT_FOV_Y_FACTOR * PI,
            aspect: aspect.max(1e-4),
            z_near: DEFAULT_CLIP_NEAR,
            z_far: DEFAULT_CLIP_FAR,
            explicit_pose: None,
        }
    }

    /// Creates a `Camera3D` positioned directly from an explicit `(eye, target)` world-space pair.
    pub fn from_look_at(eye: [f32; 3], target: [f32; 3], aspect: f32) -> Self {
        let mut cam = Self::new(aspect);
        cam.set_look_at(eye, target);
        cam
    }

    /// Overrides the camera pose with an explicit `(eye, target)` pair while syncing derived orbit angles.
    pub fn set_look_at(&mut self, eye: [f32; 3], target: [f32; 3]) {
        let d = v3_sub(target, eye);
        let dist = v3_dot(d, d).sqrt().max(1e-4);
        (self.focus_pos, self.sight_length, self.explicit_pose) = (target, dist, Some((eye, target)));
        (self.vertical_angle, self.horizon_angle) =
            ((d[1] / dist).clamp(-1.0, 1.0).asin(), d[2].atan2(d[0]).rem_euclid(TAU));
    }

    /// Updates the viewport aspect ratio from physical pixel dimensions `(width, height)`.
    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        self.aspect = (width.max(1.0) / height.max(1.0)).max(1e-4);
    }

    /// Sets the focused actor/ground `[x, height, z]` position for isometric orbit tracking.
    pub fn set_focus_pos(&mut self, focus_xyz: [f32; 3]) {
        (self.focus_pos, self.explicit_pose) = (focus_xyz, None);
    }

    /// Applies a [`CameraPreset`] from `tmclient_ui::camera_preset` (`TMFieldScene_HUD.cpp:756` clears `quarter_view`).
    pub fn apply_preset(&mut self, p: CameraPreset) {
        self.quarter_view = false;
        (self.camera_mode, self.vertical_angle, self.horizon_angle) = (p.new_mode, p.vertical_angle, p.horizon_angle);
        (self.sight_length, self.cam_height, self.explicit_pose) = (p.sight_length, p.cam_height, None);
    }

    /// Cycles the isometric camera preset (`0 -> 1 -> 2 -> 0`, skipping `1` in dungeons).
    pub fn cycle_preset(&mut self, is_dungeon: bool) -> CameraPreset {
        let (px, pz) = (self.focus_pos[0] as i32, self.focus_pos[2] as i32);
        let p = compute_camera_cycle(self.camera_mode, is_dungeon, px, pz, self.max_cam_len);
        self.apply_preset(p);
        p
    }

    /// Switches between free rotational view (`false`) and fixed quarter-view (`true`) (`TMCamera::SetViewMode`).
    pub fn set_quarter_view(&mut self, quarter_view: bool) {
        (self.quarter_view, self.explicit_pose) = (quarter_view, None);
        let (v, h, ch, s) = if quarter_view {
            (-0.769_998_25, 0.801_426_7, 0.33, self.max_cam_len)
        } else {
            (-PI * 0.1, FRAC_PI_4, 0.0, 7.0)
        };
        (
            self.vertical_angle,
            self.horizon_angle,
            self.cam_height,
            self.sight_length,
        ) = (v, h, ch, s);
    }

    /// Applies mouse right-drag orbit (`dx_px`, `dy_px`) and wheel zoom (`EventTranslator.cpp:280-315`).
    pub fn orbit_and_zoom(&mut self, dx_px: i32, dy_px: i32, wheel_delta: i32) {
        self.explicit_pose = None;
        if !self.quarter_view {
            self.vertical_angle = (self.vertical_angle - (dy_px as f32) * 0.002).clamp(-0.985_398_2, 0.75);
            self.horizon_angle = (self.horizon_angle + (dx_px as f32) * 0.0049).rem_euclid(TAU);
        }
        if wheel_delta != 0 {
            self.sight_length =
                (self.sight_length + (wheel_delta as f32) / 240.0).clamp(self.min_close, self.max_cam_len);
        }
    }

    /// Smoothly clamps `sight_length` inward via binary search whenever the camera eye dips below
    /// `ground_height + 0.27` (`TMCamera.cpp:320-355`, `D3-07`), eliminating `+0.35 / -0.6` slope
    /// pumping and cleanly ignoring Kefra void (`<= -9999.0`).
    pub fn clamp_eye_above_ground<F>(&mut self, want_length: f32, mut sample_ground: F)
    where
        F: FnMut(f32, f32) -> f32,
    {
        if self.explicit_pose.is_some() {
            return;
        }
        let eye_clear = |cam: &Camera3D, len: f32, sample: &mut F| -> bool {
            let (cv, arm) = (cam.vertical_angle.cos(), len * 1.2);
            let ex = cam.focus_pos[0] - (cv * cam.horizon_angle.cos() * arm);
            let ez = cam.focus_pos[2] - (cv * cam.horizon_angle.sin() * arm);
            let ey = (-cam.vertical_angle.sin() * len) + DEFAULT_SIGHT_TARGET + cam.focus_pos[1] + cam.cam_height - 2.0;
            let gh = sample(ex, ez);
            if gh <= -9_999.0 {
                return true;
            }
            ey >= gh + 0.27
        };
        let target = want_length.clamp(self.min_close, self.max_cam_len);
        let desired = if self.sight_length < target {
            (self.sight_length + 0.25).min(target)
        } else {
            self.sight_length.min(self.max_cam_len)
        };
        if eye_clear(self, desired, &mut sample_ground) {
            self.sight_length = desired;
            return;
        }
        // Binary search exact obstacle clearance in `[min_close, desired]` so camera never oscillates.
        let (mut lo, mut hi) = (self.min_close, desired);
        for _ in 0..10 {
            let mid = (lo + hi) * 0.5;
            if eye_clear(self, mid, &mut sample_ground) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.sight_length = lo.clamp(self.min_close, self.max_cam_len);
    }

    /// Computes the world-space camera eye position (`TMCamera::GetCameraPos`, `TMCamera.cpp:78-80`).
    pub fn eye_pos(&self) -> [f32; 3] {
        if let Some((eye, _)) = self.explicit_pose {
            return eye;
        }
        let (cv, arm) = (self.vertical_angle.cos(), self.sight_length * 1.2);
        let ey = (-self.vertical_angle.sin() * self.sight_length)
            + DEFAULT_SIGHT_TARGET
            + self.focus_pos[1]
            + self.cam_height
            - 2.0;
        [
            self.focus_pos[0] - (cv * self.horizon_angle.cos() * arm),
            ey,
            self.focus_pos[2] - (cv * self.horizon_angle.sin() * arm),
        ]
    }

    /// Computes the normalized forward view direction (`TMCamera::GetCameraLookatDir`, `TMCamera.cpp:382-389`).
    pub fn look_dir(&self) -> [f32; 3] {
        if let Some((eye, target)) = self.explicit_pose {
            return v3_norm_or(v3_sub(target, eye), [0.0, 0.0, 1.0]);
        }
        let cv = self.vertical_angle.cos();
        [
            self.horizon_angle.cos() * cv,
            self.vertical_angle.sin(),
            self.horizon_angle.sin() * cv,
        ]
    }

    /// Computes the world-space look-at point (`eye_pos() + look_dir()`).
    pub fn look_at_pos(&self) -> [f32; 3] {
        let (e, d) = (self.eye_pos(), self.look_dir());
        [e[0] + d[0], e[1] + d[1], e[2] + d[2]]
    }

    /// Left-handed view matrix (`look_at_lh`) in WGSL column-major layout.
    pub fn view_matrix(&self) -> [[f32; 4]; 4] {
        look_at_lh(self.eye_pos(), self.look_at_pos(), [0.0, 1.0, 0.0])
    }

    /// Left-handed `[0, 1]` clip-space projection matrix (`perspective_fov_lh`) in WGSL column-major layout.
    pub fn proj_matrix(&self) -> [[f32; 4]; 4] {
        perspective_fov_lh(self.fov_y_rad, self.aspect, self.z_near, self.z_far)
    }

    /// Combined `proj * view` matrix in WGSL column-major layout.
    pub fn view_proj_matrix(&self) -> [[f32; 4]; 4] {
        mat4_mul(self.proj_matrix(), self.view_matrix())
    }

    /// `SetMatrixForUI` / `RenderForUI` 3D character & item viewport `view_proj` matrix.
    pub fn ui_preview_view_proj(aspect: f32, dist: f32, pitch: f32) -> [[f32; 4]; 4] {
        ui_preview_view_proj(aspect, dist, pitch)
    }

    /// Extracts the 6 inward-facing normalized Gribb-Hartmann `[0, 1]` clip-space frustum planes.
    pub fn frustum_planes(&self) -> [[f32; 4]; 6] {
        let vp = self.view_proj_matrix();
        let row = |r: usize| [vp[0][r], vp[1][r], vp[2][r], vp[3][r]];
        let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
        let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
        let norm = |p: [f32; 4]| {
            let inv = 1.0 / (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-8);
            [p[0] * inv, p[1] * inv, p[2] * inv, p[3] * inv]
        };
        let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
        [
            norm(add(r3, r0)),
            norm(sub(r3, r0)),
            norm(add(r3, r1)),
            norm(sub(r3, r1)),
            norm(r2),
            norm(sub(r3, r2)),
        ]
    }

    /// Returns `true` when the bounding sphere `(center, radius)` lies inside or intersects all 6 frustum planes.
    pub fn sphere_in_frustum(&self, center: [f32; 3], radius: f32) -> bool {
        let neg_r = -radius.max(0.0);
        self.frustum_planes()
            .into_iter()
            .all(|p| p[0] * center[0] + p[1] * center[1] + p[2] * center[2] + p[3] >= neg_r)
    }

    /// Projects a 3D world point to `[ndc_x, ndc_y, ndc_z]` (`ndc_z` in `0.0..=1.0` inside `[z_near, z_far]`).
    pub fn project_world_to_ndc(&self, world_pos: [f32; 3]) -> Option<[f32; 3]> {
        let c = mat4_mul_vec4(self.view_proj_matrix(), [world_pos[0], world_pos[1], world_pos[2], 1.0]);
        (c[3] > 1e-6).then(|| [c[0] / c[3], c[1] / c[3], c[2] / c[3]])
    }

    /// Projects a 3D world point to `[screen_x, screen_y, ndc_z]` in top-left pixel coordinates.
    pub fn project_world_to_screen(&self, world_pos: [f32; 3], vp_w: f32, vp_h: f32) -> Option<[f32; 3]> {
        let [nx, ny, nz] = self.project_world_to_ndc(world_pos)?;
        Some([(nx + 1.0) * 0.5 * vp_w, (1.0 - ny) * 0.5 * vp_h, nz])
    }

    /// Unprojects cursor pixel `(mouse_x, mouse_y)` into `(ray_orig, ray_dir)` (`RenderDevice::GetPickRayVector`).
    pub fn unproject_pick_ray(&self, mouse_x: f32, mouse_y: f32, vp_w: f32, vp_h: f32) -> ([f32; 3], [f32; 3]) {
        let ((w, h), proj, view) = ((vp_w.max(1.0), vp_h.max(1.0)), self.proj_matrix(), self.view_matrix());
        let vx = (((2.0 * mouse_x) / w) - 1.0) / proj[0][0].max(1e-6);
        let vy = -(((2.0 * mouse_y) / h) - 1.0) / proj[1][1].max(1e-6);
        let raw_dir = [0, 1, 2].map(|c| vx * view[c][0] + vy * view[c][1] + view[c][2]);
        (self.eye_pos(), v3_norm_or(raw_dir, [0.0, -1.0, 0.0]))
    }

    /// Intersects the cursor pick ray against `chunk` via `pick_ground_ray_soa` (`0..63` clamped 2m fallback).
    #[allow(clippy::too_many_arguments)]
    pub fn pick_ground_tile(
        &self,
        chunk: &GroundChunkSoA,
        mouse_x: f32,
        mouse_y: f32,
        vp_w: f32,
        vp_h: f32,
        auto_run: bool,
        prev_pick_pos: [f32; 3],
    ) -> ([f32; 3], bool) {
        let (ray_orig, ray_dir) = self.unproject_pick_ray(mouse_x, mouse_y, vp_w, vp_h);
        let inp = GroundPickInput {
            ray_orig,
            ray_dir,
            cam_focus_xz: [self.focus_pos[0], self.focus_pos[2]],
            offset_xy: chunk.offset,
            vertical_angle: self.vertical_angle,
            sight_length: self.sight_length,
            auto_run,
            prev_pick_pos,
        };
        pick_ground_ray_soa(&inp, &chunk.heights.0, &chunk.mask_data)
    }
}
