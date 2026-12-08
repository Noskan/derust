//! Cache-aligned Struct-of-Arrays (`Wave11UiArenaSoA`) batch stepper for 3D camera
//! orbit, mount vertical-angle ceilings, wheel zoom clamping, and earthquake tremors
//! (`client/src/core/EventTranslator.cpp:261-378`, **Wave 11**).

use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use tmclient_common::app_config::{DEMO_ACTOR_BYTES, DemoActorRecord};

use crate::key_tracker::{CameraStepInput, ESCENE_FIELD};

/// Number of simulated camera agents per seed in the Wave 11 SoA batch arena.
pub const CAMERA_BATCH_LEN: usize = 256;

/// Pre-allocated 64-byte-aligned Struct-of-Arrays workspace for Wave 11 camera & demo kernels.
#[repr(align(64))]
pub struct Wave11UiArenaSoA {
    pub vert: [f32; CAMERA_BATCH_LEN],
    pub horiz: [f32; CAMERA_BATCH_LEN],
    pub back_vert: [f32; CAMERA_BATCH_LEN],
    pub back_horiz: [f32; CAMERA_BATCH_LEN],
    pub sight: [f32; CAMERA_BATCH_LEN],
    pub want: [f32; CAMERA_BATCH_LEN],
    pub max_cam_len: [f32; CAMERA_BATCH_LEN],
    pub min_close: [f32; CAMERA_BATCH_LEN],
    pub max_vert_cap: [f32; CAMERA_BATCH_LEN],
    pub dx: [i32; CAMERA_BATCH_LEN],
    pub dy: [i32; CAMERA_BATCH_LEN],
    pub wheel: [i32; CAMERA_BATCH_LEN],
    pub set_time: [u32; CAMERA_BATCH_LEN],
    pub earth_level: [i32; CAMERA_BATCH_LEN],
    pub flags: [u8; CAMERA_BATCH_LEN],
    pub demo_buf: [u8; 32 * DEMO_ACTOR_BYTES],
    pub demo_out: [DemoActorRecord; 32],
}

impl Default for Wave11UiArenaSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl Wave11UiArenaSoA {
    /// Allocates a zero-initialized SoA workspace once outside the hot benchmark loop.
    ///
    /// ```
    /// use tmclient_ui::camera_batch_soa::{CAMERA_BATCH_LEN, Wave11UiArenaSoA};
    /// let arena = Wave11UiArenaSoA::new();
    /// assert_eq!(arena.vert.len(), CAMERA_BATCH_LEN);
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        const Z_ACTOR: DemoActorRecord = DemoActorRecord {
            equip: [0; 6],
            sanc: 0,
            mount: 0,
            pos: [0.0; 2],
            target: [0.0; 2],
            angle_deg: 0,
            speed: 0,
            human_ani: 0,
        };
        Self {
            vert: [0.0; CAMERA_BATCH_LEN],
            horiz: [0.0; CAMERA_BATCH_LEN],
            back_vert: [0.0; CAMERA_BATCH_LEN],
            back_horiz: [0.0; CAMERA_BATCH_LEN],
            sight: [0.0; CAMERA_BATCH_LEN],
            want: [0.0; CAMERA_BATCH_LEN],
            max_cam_len: [0.0; CAMERA_BATCH_LEN],
            min_close: [0.0; CAMERA_BATCH_LEN],
            max_vert_cap: [0.0; CAMERA_BATCH_LEN],
            dx: [0; CAMERA_BATCH_LEN],
            dy: [0; CAMERA_BATCH_LEN],
            wheel: [0; CAMERA_BATCH_LEN],
            set_time: [0; CAMERA_BATCH_LEN],
            earth_level: [0; CAMERA_BATCH_LEN],
            flags: [0; CAMERA_BATCH_LEN],
            demo_buf: [0; 32 * DEMO_ACTOR_BYTES],
            demo_out: [Z_ACTOR; 32],
        }
    }

    /// Populates all `CAMERA_BATCH_LEN` SoA lanes from deterministic 64-bit sample words.
    pub fn populate_from_words(&mut self, mut next_word: impl FnMut() -> u64, base_time: u32) {
        let it = self
            .min_close
            .iter_mut()
            .zip(self.max_vert_cap.iter_mut())
            .zip(self.flags.iter_mut().zip(self.earth_level.iter_mut()))
            .zip(self.dx.iter_mut().zip(self.dy.iter_mut()).zip(self.wheel.iter_mut()))
            .zip(self.set_time.iter_mut());
        for ((((mc, mv), (fl, el)), ((dx, dy), wh)), st) in it {
            let c = sample_camera_input(next_word(), base_time);
            *mc = (if c.mount == 1 { 2.5 } else { 1.2 }) + (c.con_stat as f32) * 0.00019;
            *mv = match c.mount_skin_mesh_type {
                39 | 40 => 0.23,
                20 if c.mount_index != 3 => 0.23,
                38 => 0.22,
                _ => 0.449,
            };
            *fl = u8::from(c.quater_view == 0) | (if c.mount != 0 { 2 } else { 0 }) | 4;
            *el = c.earth_level;
            (*dx, *dy, *wh, *st) = (c.dx, c.dy, c.wheel, c.set_time);
        }
        self.vert.fill(0.15);
        self.horiz.fill(1.2);
        self.back_vert.fill(0.15);
        self.back_horiz.fill(1.2);
        self.sight.fill(8.5);
        self.want.fill(8.5);
        self.max_cam_len.fill(18.0);
    }

    /// Advances all `CAMERA_BATCH_LEN` cameras by one frame tick across contiguous SoA lanes.
    pub fn step_soa_tick(&mut self, server_time: u32) {
        let state_it = self
            .vert
            .iter_mut()
            .zip(self.horiz.iter_mut())
            .zip(self.back_vert.iter_mut().zip(self.back_horiz.iter_mut()))
            .zip(self.sight.iter_mut().zip(self.want.iter_mut()));
        let cfg_it = self
            .max_cam_len
            .iter()
            .zip(self.min_close.iter())
            .zip(self.max_vert_cap.iter().zip(self.flags.iter()))
            .zip(self.dx.iter().zip(self.dy.iter()).zip(self.wheel.iter()))
            .zip(self.set_time.iter().zip(self.earth_level.iter()));

        for (
            (((vert, horiz), (bvert, bhoriz)), (sight, want)),
            ((((&mx, &mc), (&mv, &fl)), ((&dx, &dy), &wh)), (&st, &el)),
        ) in state_it.zip(cfg_it)
        {
            if st == 0 {
                if (fl & 1) != 0 {
                    let mut v = (*vert - (dy as f32) * 0.002).clamp(-0.985_398_2, 0.75);
                    let mut h = *horiz + (dx as f32) * 0.0049;
                    if h > TAU {
                        h -= TAU;
                    }
                    if h < 0.0 {
                        h += TAU;
                    }
                    if (fl & 2) != 0 {
                        v = v.min(mv);
                    }
                    *vert = v;
                    *horiz = h;
                }
                if (fl & 4) != 0 {
                    let mut s = *sight;
                    if (s > mc && wh < 0) || (wh > 0 && mx > s) {
                        s += (wh as f32) / 240.0;
                        *want = s;
                    }
                    if s < mc || s > mx {
                        s = s.clamp(mc, mx);
                        *want = s;
                    }
                    *sight = s;
                }
                *bhoriz = *horiz;
                *bvert = *vert;
            } else if el == 10 {
                let dt = server_time.wrapping_sub(st) as f32;
                let prog = (((((dt / 3000.0) * PI) * 0.5) + (3.0 * FRAC_PI_2)).sin() + 1.0).min(1.0);
                let om = 1.0 - prog;
                let (v, h, s) = (
                    om * 0.1 - FRAC_PI_4 * prog,
                    om * PI + FRAC_PI_4 * prog,
                    om * 3.5 + mx * prog,
                );
                (*vert, *bvert, *horiz, *bhoriz, *sight, *want) = (v, v, h, h, s, s);
            } else {
                let prog = ((server_time.wrapping_sub(st) as f32) / 1000.0).min(1.0);
                let damp = (el as f32) * (1.0 - prog);
                *vert = (((prog * PI).sin() * 12.0) * 0.01) * damp + *bvert;
                *horiz = ((prog * PI * 12.0).sin() * 0.01) * damp + *bhoriz;
            }
        }
    }
}

/// Builds a deterministic [`CameraStepInput`] from a 64-bit SplitMix64 word.
#[must_use]
pub fn sample_camera_input(r: u64, base_time: u32) -> CameraStepInput {
    CameraStepInput {
        scene_type: ESCENE_FIELD,
        play_demo: -1,
        mount: ((r & 3) == 1) as i8,
        has_my_human: 1,
        has_ground: 1,
        alt_down: ((r >> 11) & 1) as u8,
        btn1_down: ((r >> 12) & 1) as u8,
        btn2_down: 1,
        con_stat: ((r >> 13) & 511) as i32,
        mount_skin_mesh_type: [0, 20, 38, 39][((r >> 2) & 3) as usize],
        mount_index: ((r >> 4) & 7) as i16,
        pad: 0,
        quater_view: ((r >> 7) & 1) as i32,
        earth_level: if ((r >> 22) & 1) == 0 { 10 } else { 4 },
        dx: (((r >> 24) & 63) as i32) - 32,
        dy: (((r >> 30) & 63) as i32) - 32,
        wheel: ((((r >> 36) & 7) as i32) - 3) * 120,
        server_time: base_time,
        set_time: if ((r >> 8) & 7) == 0 { base_time - 200 } else { 0 },
        vertical_angle: 0.15,
        horizon_angle: 1.2,
        back_vertical_angle: 0.15,
        back_horizon_angle: 1.2,
        sight_length: 8.5,
        want_length: 8.5,
        max_cam_len: 18.0,
    }
}
