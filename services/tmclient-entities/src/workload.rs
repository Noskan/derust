//! Deterministic 100-seed entity animation, `AniSound4.txt`, and projectile ballistics
//! workload harness supporting `scalar` AoS vs zero-allocation `soa` A/B parity
//! verification and LLVM PGO profiling.

use crate::anisound_table::{AniFrameSoundInput, AniSoundTable, lookup_frame_sound};
use crate::fauna_batch::FaunaBatchSoA;
use crate::motion_fsm::{
    MAX_BASE_MOTION, MotionPostInput, MotionRemapInput, compute_dynamic_walk_fps, compute_race_scale,
    resolve_motion_remap, resolve_post_motion,
};
use crate::projectile_soa::{
    ArrowStepInput, ArrowStepOutput, ProjectileBatchSoA, arrow_type151_effect_color, compute_arrow_lifetime_ms,
    steer_homing_target, step_arrow,
};
pub use crate::workload_prng::{Fnv1a64, SplitMix64, build_synthetic_anisound_bytes, load_or_build_anisound_corpus};
pub use crate::workload_wave12::{append_wave12_seed, run_wave12_seed};

/// Pre-indexed SoA workspace arena for zero-allocation Stage 3/4 execution.
#[derive(Debug, Clone)]
pub struct EntityWorkspaceArena {
    /// Pre-parsed `AniSound4.txt` table.
    pub ani_table: AniSoundTable,
    /// Reusable SoA projectile arena (`256` slots).
    pub proj_soa: ProjectileBatchSoA,
    /// Reusable Wave 12 SoA shade & ambient fauna arena (`128` slots).
    pub fauna_soa: FaunaBatchSoA,
}

impl EntityWorkspaceArena {
    /// Constructs a pre-allocated workspace arena from raw `AniSound4.txt` bytes.
    pub fn from_anisound_bytes(raw: &[u8]) -> Self {
        let (ani_table, _) = AniSoundTable::parse_bytes(raw).expect("valid AniSound4.txt corpus");
        Self {
            ani_table,
            proj_soa: ProjectileBatchSoA::with_capacity(256),
            fauna_soa: FaunaBatchSoA::with_capacity(128),
        }
    }
}

fn hash_arrow_output(out: &ArrowStepOutput, fnv: &mut Fnv1a64, fsum: &mut f64) {
    for &c in &out.current_pos {
        fnv.f32_q(c);
        *fsum += f64::from(c);
    }
    for &b in &out.beam_tail_pos {
        fnv.f32_q(b);
    }
    for &r in &out.rot_pos1 {
        fnv.f32_q(r);
        *fsum += f64::from(r);
    }
    fnv.f32_q(out.yaw_angle);
    fnv.f32_q(out.pitch_angle);
    fnv.f32_q(out.progress);
    fnv.u32(out.effect_tex_index);
    fnv.u32(out.trail_color_argb);
    fnv.u8(out.is_spiral_mode);
    fnv.u8(out.arrived);
    fnv.u8(out.beam_active);
}

/// Executes all three entity workloads (animation FSM, `AniSound4.txt` frame triggers,
/// and projectile ballistics) for `seed`, returning `(fnv_digest, fsum)`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::workload::{EntityWorkspaceArena, build_synthetic_anisound_bytes, run_seed};
///
/// let raw = build_synthetic_anisound_bytes();
/// let mut arena = EntityWorkspaceArena::from_anisound_bytes(&raw);
/// let (d_scalar, f_scalar) = run_seed(7, &raw, &mut arena, true);
/// let (d_soa, f_soa) = run_seed(7, &raw, &mut arena, false);
/// assert_eq!(d_scalar, d_soa);
/// assert!((f_scalar - f_soa).abs() < 1e-9);
/// ```
pub fn run_seed(seed: u32, raw_anisound: &[u8], arena: &mut EntityWorkspaceArena, scalar_mode: bool) -> (u64, f64) {
    let mut rng = SplitMix64::new(u64::from(seed));
    let mut fnv = Fnv1a64::new();
    let mut fsum = 0.0_f64;

    let owned_table;
    let table = if scalar_mode {
        owned_table = AniSoundTable::parse_bytes(raw_anisound).expect("valid AniSound4").0;
        &owned_table
    } else {
        &arena.ani_table
    };

    const SKINS: [i32; 16] = [0, 1, 2, 3, 4, 5, 7, 8, 20, 21, 24, 25, 28, 31, 37, 40];
    for _ in 0..128 {
        let skin = SKINS[rng.range(SKINS.len() as u32) as usize];
        let req_motion = rng.range(MAX_BASE_MOTION as u32) as i32;
        let max_speed = (rng.range(450) as f32) * 0.1;
        let base_scale = 0.5 + (rng.range(20) as f32) * 0.1;
        let race_idx = if rng.range(4) == 0 { 25_i16 } else { 10_i16 };
        let scale = compute_race_scale(race_idx, base_scale, (rng.range(300) as i16) - 20);
        fnv.f32_q(scale);
        fnv.u32(compute_dynamic_walk_fps(max_speed, scale));

        let remap_in = MotionRemapInput {
            requested_motion: req_motion,
            requested_loop: rng.range(2) as i32,
            class_id: [0, 4, 25, 30, 33, 34, 35, 38, 60][rng.range(9) as usize],
            skin_mesh_type: skin,
            weapon_type_index: rng.range(6) as i32,
            mount_skin_mesh_type: [20, 31, 39, 40, 48, 49][rng.range(6) as usize],
            max_speed,
            scale,
            head_index: (rng.range(45) as i16) - 3,
            face_mesh: rng.range(16) as i16,
            helm_mesh: rng.range(4) as i16,
            mount_mesh0: if rng.range(3) == 0 { 7 } else { 1 },
            is_in_town: rng.range(2) as u8,
            is_party: rng.range(2) as u8,
            mantua: rng.range(3) as i8,
            mount: rng.range(2) as i8,
        };
        if let Some(rm) = resolve_motion_remap(&remap_in) {
            let base_spd = if rm.ext_class >= 0 {
                table.ext_speed(rm.ext_class as usize, skin, rm.resolved_motion)
            } else {
                table.speed(skin, rm.resolved_motion)
            };
            let mnt_spd = table.speed(remap_in.mount_skin_mesh_type, rm.resolved_motion);
            let post = resolve_post_motion(&MotionPostInput {
                resolved_motion: rm.resolved_motion,
                class_id: remap_in.class_id,
                skin_mesh_type: skin,
                weapon_type_index: remap_in.weapon_type_index,
                weapon_type_l: if rng.range(3) == 0 { 101 } else { 1 },
                mount_skin_mesh_type: remap_in.mount_skin_mesh_type,
                motion_count: rng.range(4) as i32,
                max_speed,
                scale,
                mount_scale: 1.0,
                base_table_speed: base_spd,
                mount_table_speed: mnt_spd,
                table_sound_14: table.sound(skin, 14) as i32,
                face_mesh: remap_in.face_mesh,
                mantua: remap_in.mantua,
                mount: remap_in.mount,
                freeze: rng.range(2) as i8,
                double_attack: rng.range(2) as u8,
                is_focused: rng.range(2) as u8,
                is_human_branch: rm.is_human_branch,
            });
            fnv.i32(rm.resolved_motion);
            fnv.i32(rm.pre_mantua_anim);
            fnv.u32(post.skin_fps);
            fnv.u32(post.mount_fps);
            fnv.i32(post.post_mantua_anim);
            fnv.i32(post.primary_sound_id);
            fnv.i32(post.secondary_sound_id);

            let trig = lookup_frame_sound(&AniFrameSoundInput {
                motion: rm.resolved_motion,
                frame_offset: rng.range(16),
                skin_mesh_type: skin,
                class_id: remap_in.class_id,
                walk_snd_index: [1, 4, 8, 9][rng.range(4) as usize],
                pos_x: 3400.0 + (rng.range(600) as f32),
                pos_y: 2600.0 + (rng.range(600) as f32),
                scale,
                table_base_sound: table.sound(skin, rm.resolved_motion.clamp(0, 55)) as i32,
                face_mesh: remap_in.face_mesh,
                head_mesh: remap_in.helm_mesh,
                is_focused: remap_in.is_in_town,
                hide: 0,
                in_water: u8::from(rng.range(8) == 0),
                reserved: 0,
            });
            fnv.i32(trig.unwrap_or(-1));
        }
    }

    const PROJ_TYPES: [i32; 9] = [151, 152, 153, 104, 105, 10000, 10001, 10002, 10003];
    let base_time = 10_000_u32.wrapping_add(seed.wrapping_mul(500));
    if scalar_mode {
        let mut nodes: Vec<Box<ArrowStepInput>> = Vec::with_capacity(128);
        for _ in 0..128 {
            nodes.push(Box::new(sample_arrow(&mut rng, &PROJ_TYPES, base_time, &mut fnv)));
        }
        for tick in [120_u32, 350, 720, 1400] {
            let now = base_time + tick;
            for node in &nodes {
                let mut inp = **node;
                inp.server_time_ms = now;
                let out = step_arrow(&inp);
                hash_arrow_output(&out, &mut fnv, &mut fsum);
            }
        }
    } else {
        arena.proj_soa.clear();
        for _ in 0..128 {
            let inp = sample_arrow(&mut rng, &PROJ_TYPES, base_time, &mut fnv);
            arena.proj_soa.push(&inp);
        }
        for tick in [120_u32, 350, 720, 1400] {
            let _active = arena.proj_soa.step_all(base_time + tick);
            for out in &arena.proj_soa.outputs {
                hash_arrow_output(out, &mut fnv, &mut fsum);
            }
        }
    }

    append_wave12_seed(seed, &mut arena.fauna_soa, scalar_mode, &mut fnv, &mut fsum);
    (fnv.h, fsum)
}

fn sample_arrow(rng: &mut SplitMix64, types: &[i32; 9], base_time: u32, fnv: &mut Fnv1a64) -> ArrowStepInput {
    let sx = (rng.range(2000) as f32) * 0.25;
    let sy = (rng.range(100) as f32) * 0.1;
    let sz = (rng.range(2000) as f32) * 0.25;
    let raw_target = [
        sx + ((rng.range(400) as i32 - 200) as f32) * 0.1,
        sy + ((rng.range(80) as i32 - 40) as f32) * 0.1,
        sz + ((rng.range(400) as i32 - 200) as f32) * 0.1,
    ];
    let chased = [raw_target[0] + 1.5, raw_target[1] + 0.5, raw_target[2] - 1.0];
    let target_pos = steer_homing_target(raw_target, chased, 0.75);
    let proj_type = types[rng.range(9) as usize];
    let level = rng.range(7) as i32;
    fnv.u32(arrow_type151_effect_color(level).unwrap_or(0));
    let lifetime_ms = compute_arrow_lifetime_ms(
        target_pos[0] - sx,
        target_pos[1] - sy,
        target_pos[2] - sz,
        proj_type,
        level,
    );
    let arc_height = if rng.range(3) == 0 {
        (rng.range(30) as f32) * 0.1
    } else {
        0.0
    };
    ArrowStepInput {
        start_pos: [sx, sy, sz],
        target_pos,
        arc_height,
        start_time_ms: base_time + rng.range(80),
        server_time_ms: base_time,
        lifetime_ms,
        proj_type,
        level,
    }
}
