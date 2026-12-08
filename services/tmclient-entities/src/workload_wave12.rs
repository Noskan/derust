//! Deterministic 100-seed Wave 12 workload harness benchmarking `+9..+15` refine auras,
//! `TMHuman` chaos/PK colors, `TMItem` `< 6500` bounds checks, `TMShade` grid UV/fade
//! projection, and `TMButterFly` + `TMFish` kinematics in `scalar` AoS vs `soa` batch modes.

use crate::fauna_batch::FaunaBatchSoA;
use crate::fauna_soa::{
    ButterflyStepInput, FishStepInput, compute_shade_counts, compute_shade_fade_color, compute_shade_grid_origin,
    init_butterfly_amplitudes, project_shade_vertex_uv, step_butterfly, step_fish,
};
use crate::ground_item::is_valid_item_index;
use crate::human_auras::{RefineAuraInput, resolve_refine_aura};
use crate::human_lifecycle::resolve_chaos_name_color;
use crate::workload_prng::{Fnv1a64, SplitMix64};

#[derive(Clone)]
struct ScalarShadeNode {
    grid_num: i32,
    pos_x: f32,
    pos_y: f32,
    angle: f32,
    lifetime_ms: u32,
    diffuse: u32,
    vertices: Vec<[f32; 5]>,
}

impl ScalarShadeNode {
    fn new(grid_num: i32, pos_x: f32, pos_y: f32, angle: f32, lifetime_ms: u32) -> Self {
        let (g, v_cnt, _) = compute_shade_counts(grid_num);
        Self {
            grid_num: g as i32,
            pos_x,
            pos_y,
            angle,
            lifetime_ms,
            diffuse: 0xFFFF_FFFF,
            vertices: vec![[0.0; 5]; v_cnt],
        }
    }
}

/// Executes the standalone Wave 12 100-seed parity & benchmark kernel for `seed`.
///
/// Produces bit-identical `Fnv1a64` digests and `< 1e-6` `fsum` agreement between
/// `scalar_mode = true` (per-node AoS `Vec`/`Box` allocations) and `scalar_mode = false`
/// (zero-allocation [`FaunaBatchSoA`]), as well as matching the C++ `-O3` baseline driver.
///
/// # Examples
///
/// ```
/// use tmclient_entities::fauna_batch::FaunaBatchSoA;
/// use tmclient_entities::workload_wave12::run_wave12_seed;
///
/// let mut soa = FaunaBatchSoA::with_capacity(96);
/// let (d_scalar, f_scalar) = run_wave12_seed(3, &mut soa, true);
/// let (d_soa, f_soa) = run_wave12_seed(3, &mut soa, false);
/// assert_eq!(d_scalar, d_soa);
/// assert!((f_scalar - f_soa).abs() < 1e-6);
/// ```
pub fn run_wave12_seed(seed: u32, fauna_soa: &mut FaunaBatchSoA, scalar_mode: bool) -> (u64, f64) {
    let mut fnv = Fnv1a64::new();
    let mut fsum = 0.0_f64;
    append_wave12_seed(seed, fauna_soa, scalar_mode, &mut fnv, &mut fsum);
    (fnv.h, fsum)
}

/// Appends Wave 12 entity aura, lifecycle, item, shadow, and fauna steps into `(fnv, fsum)`.
pub fn append_wave12_seed(
    seed: u32,
    fauna_soa: &mut FaunaBatchSoA,
    scalar_mode: bool,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
) {
    let mut rng = SplitMix64::new(u64::from(seed) ^ 0x5741_5645_3132);
    const LEGENDS: [u8; 13] = [0, 4, 5, 6, 7, 8, 9, 10, 11, 12, 116, 120, 125];

    for _ in 0..64 {
        let sanc = rng.range(16) as u8;
        let leg = LEGENDS[rng.range(13) as usize];
        let col_eff = if rng.range(4) == 0 {
            116 + (rng.range(10) as u8)
        } else {
            0
        };
        let is_mnt = rng.range(2) as u8;
        let hid = u8::from(rng.range(16) == 0);
        let aura = resolve_refine_aura(&RefineAuraInput {
            sanc_level: sanc,
            legend_type: leg,
            color_effect: col_eff,
            is_mount: is_mnt,
            god_cos: 0,
            is_shadow_or_hidden: hid,
            reserved: [0; 2],
        });
        fnv.i32(aura.effect_tex_index);

        let chaos = rng.range(160) as u8;
        fnv.u32(resolve_chaos_name_color(chaos, 100).color_argb);

        let item_idx = (rng.range(6505) as i16) - 2;
        fnv.u8(u8::from(is_valid_item_index(item_idx)));
    }

    let base_time = 20_000_u32.wrapping_add(seed.wrapping_mul(500));
    const TICKS: [u32; 4] = [150, 550, 1150, 1850];

    if scalar_mode {
        let mut shades: Vec<Box<ScalarShadeNode>> = Vec::with_capacity(96);
        for _ in 0..96 {
            let g = 2 + (rng.range(5) as i32);
            let px = 64.0 + (rng.range(1000) as f32) * 0.05;
            let py = 64.0 + (rng.range(1000) as f32) * 0.05;
            let ang = (rng.range(628) as f32) * 0.01;
            shades.push(Box::new(ScalarShadeNode::new(g, px, py, ang, 2000)));
        }

        let mut flies: Vec<Box<ButterflyStepInput>> = Vec::with_capacity(96);
        for _ in 0..96 {
            flies.push(Box::new(sample_butterfly(&mut rng, base_time)));
        }

        let mut fishes: Vec<Box<FishStepInput>> = Vec::with_capacity(96);
        for _ in 0..96 {
            fishes.push(Box::new(sample_fish(&mut rng, base_time)));
        }

        for tick in TICKS {
            let now = base_time + tick;
            for sh in &mut shades {
                let g = sh.grid_num;
                let stride = (g + 1) as usize;
                let (nx, ny) = compute_shade_grid_origin(sh.pos_x, sh.pos_y, g);
                let (_, diff) = compute_shade_fade_color(tick, sh.lifetime_ms, [255; 4], true, false, 0, true);
                sh.diffuse = diff;
                for (vi, v_slot) in sh.vertices.iter_mut().enumerate() {
                    let x = (vi % stride) as i32;
                    let y = (vi / stride) as i32;
                    let vx = ((x + nx) as f32) * 2.0;
                    let vz = ((y + ny) as f32) * 2.0;
                    let (tu, tv) = project_shade_vertex_uv(sh.pos_x, sh.pos_y, vx, vz, g, sh.angle);
                    *v_slot = [vx, 0.05, vz, tu, tv];
                }
                let first_tu = sh.vertices[0][3];
                let last_tv = sh.vertices[sh.vertices.len() - 1][4];
                fnv.f32_q(first_tu);
                fnv.f32_q(last_tv);
                fnv.u32(sh.diffuse);
                *fsum += f64::from(first_tu) + f64::from(last_tv);
            }

            for fly in &flies {
                let mut inp = **fly;
                inp.server_time_ms = now;
                let out = step_butterfly(&inp);
                fnv.f32_q(out.pos_x);
                fnv.f32_q(out.height);
                fnv.f32_q(out.pos_y);
                *fsum += f64::from(out.pos_x) + f64::from(out.height) + f64::from(out.pos_y);
            }

            for fish in &fishes {
                let mut inp = **fish;
                inp.server_time_ms = now;
                let out = step_fish(&inp);
                fnv.f32_q(out.pos_x);
                fnv.f32_q(out.pos_y);
                fnv.f32_q(out.angle_rad);
                *fsum += f64::from(out.pos_x) + f64::from(out.pos_y) + f64::from(out.angle_rad);
            }
        }
    } else {
        fauna_soa.clear();
        for _ in 0..96 {
            let g = 2 + (rng.range(5) as i32);
            let px = 64.0 + (rng.range(1000) as f32) * 0.05;
            let py = 64.0 + (rng.range(1000) as f32) * 0.05;
            let ang = (rng.range(628) as f32) * 0.01;
            fauna_soa.push_shade(g, px, py, ang, 2000);
        }
        for _ in 0..96 {
            let b = sample_butterfly(&mut rng, base_time);
            fauna_soa.push_butterfly(&b);
        }
        for _ in 0..96 {
            let f = sample_fish(&mut rng, base_time);
            fauna_soa.push_fish(&f);
        }

        for tick in TICKS {
            let now = base_time + tick;
            fauna_soa.step_shades(tick);
            for sh_out in &fauna_soa.shade_outputs {
                fnv.f32_q(sh_out.first_tu);
                fnv.f32_q(sh_out.last_tv);
                fnv.u32(sh_out.diffuse_argb);
                *fsum += f64::from(sh_out.first_tu) + f64::from(sh_out.last_tv);
            }

            fauna_soa.step_butterflies(now);
            for fly_out in &fauna_soa.fly_outputs {
                fnv.f32_q(fly_out.pos_x);
                fnv.f32_q(fly_out.height);
                fnv.f32_q(fly_out.pos_y);
                *fsum += f64::from(fly_out.pos_x) + f64::from(fly_out.height) + f64::from(fly_out.pos_y);
            }

            fauna_soa.step_fishes(now);
            for fish_out in &fauna_soa.fish_outputs {
                fnv.f32_q(fish_out.pos_x);
                fnv.f32_q(fish_out.pos_y);
                fnv.f32_q(fish_out.angle_rad);
                *fsum += f64::from(fish_out.pos_x) + f64::from(fish_out.pos_y) + f64::from(fish_out.angle_rad);
            }
        }
    }
}

fn sample_butterfly(rng: &mut SplitMix64, base_time: u32) -> ButterflyStepInput {
    let r = rng.range(100) as i32;
    let motion_type = rng.range(4) as i32;
    let has_owner = rng.range(2) as u8;
    let (circle_speed, particle_h, particle_v) = init_butterfly_amplitudes(r);
    let anchor_xyz = [
        2100.0 + (rng.range(400) as f32) * 0.25,
        2.0 + (rng.range(40) as f32) * 0.1,
        2100.0 + (rng.range(400) as f32) * 0.25,
    ];
    ButterflyStepInput {
        server_time_ms: base_time,
        start_time_ms: base_time + rng.range(50),
        motion_type,
        circle_speed,
        particle_h,
        particle_v,
        anchor_xyz,
        has_owner,
        flip_dir_type3: 0,
        reserved: [0; 2],
    }
}

fn sample_fish(rng: &mut SplitMix64, base_time: u32) -> FishStepInput {
    let motion_type = rng.range(3) as i32;
    let mesh0 = rng.range(3) as i16;
    let phase_seed = rng.range(100);
    let scale = (rng.range(10) as f32) * 0.1 + 1.0;
    let circle_speed = (rng.range(10) as f32) * 0.1 + 0.7;
    let particle_h = (rng.range(7) as f32) * 0.5 + 3.0;
    let start_xyz = [
        1800.0 + (rng.range(400) as f32) * 0.25,
        0.5,
        1800.0 + (rng.range(400) as f32) * 0.25,
    ];
    FishStepInput {
        server_time_ms: base_time,
        start_time_ms: base_time + rng.range(50),
        phase_seed,
        motion_type,
        scale,
        circle_speed,
        particle_h,
        start_xyz,
        mesh0,
        reserved: 0,
    }
}
