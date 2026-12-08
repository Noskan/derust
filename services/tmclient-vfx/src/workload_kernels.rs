//! Billboard and visual-skill AoS vs. SoA execution sub-kernels used by [`crate::workload`].

use core::f32::consts::{FRAC_PI_2, PI};

use crate::billboard_soa::eval_billboard_fade_diffuse;
use crate::skill_kinematics::{
    compute_meteor_volley_schedule, resolve_magic_arrow_config, resolve_meteor_storm_config,
};
use crate::workload::{Fnv1a64, SplitMix64, VfxWorkspaceArena};

#[derive(Clone)]
struct ScalarBillboard {
    pos: [f32; 3],
    vel: [f32; 3],
    grav: f32,
    create_ms: u32,
    life_ms: u32,
    fade: i32,
    base_alpha: f32,
    color: u32,
    prog: f32,
    diff: u32,
    alive: u8,
}

#[derive(Clone)]
struct ScalarSkill {
    start: [f32; 3],
    target: [f32; 3],
    start_ms: u32,
    life_ms: u32,
    len: f32,
    mode: i32,
    out_pos: [f32; 3],
    out_ang: f32,
    state: u8,
}

/// Runs the 512-particle x 8-tick billboard sub-workload in AoS (`scalar_mode`) or SoA (`!scalar_mode`).
pub(crate) fn step_billboards_workload(
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
    arena: &mut VfxWorkspaceArena,
    scalar_mode: bool,
) {
    const BILL_COUNT: usize = 512;
    if scalar_mode {
        let mut aos: Vec<Box<ScalarBillboard>> = Vec::with_capacity(BILL_COUNT);
        for _ in 0..BILL_COUNT {
            let pos = [rng.next_f32() * 50.0, rng.next_f32() * 10.0, rng.next_f32() * 50.0];
            let vel = [rng.next_f32() - 0.5, rng.next_f32() * 3.0, rng.next_f32() - 0.5];
            let grav = -1.5 - rng.next_f32();
            let create_ms = 1000 + ((rng.next_u64() % 200) as u32);
            let life_ms = 400 + ((rng.next_u64() % 1200) as u32);
            let fade = ((rng.next_u64() % 5) as i32).max(0);
            let base_alpha = 0.3 + rng.next_f32() * 0.6;
            let color = 0xFF00_0000 | ((rng.next_u64() as u32) & 0x00FF_FFFF);
            aos.push(Box::new(ScalarBillboard {
                pos,
                vel,
                grav,
                create_ms,
                life_ms,
                fade,
                base_alpha,
                color,
                prog: 0.0,
                diff: color,
                alive: 1,
            }));
        }
        for tick in 0..8_u32 {
            let t_now = 1100 + tick * 120;
            for (idx, b) in aos.iter_mut().enumerate() {
                b.vel[1] += b.grav * 0.016;
                b.pos[0] += b.vel[0] * 0.016;
                b.pos[1] += b.vel[1] * 0.016;
                b.pos[2] += b.vel[2] * 0.016;
                let spent = if t_now < b.create_ms {
                    b.life_ms as i32
                } else {
                    (t_now - b.create_ms) as i32
                };
                if b.life_ms != 0 && (b.life_ms as i32) <= spent {
                    b.alive = 0;
                    b.prog = 1.0;
                    b.diff = 0;
                } else {
                    b.alive = 1;
                    b.prog = ((spent as f32) / (b.life_ms as f32)).clamp(0.0, 1.0);
                    let rgba = [
                        (b.color >> 24) & 0xFF,
                        (b.color >> 16) & 0xFF,
                        (b.color >> 8) & 0xFF,
                        b.color & 0xFF,
                    ];
                    b.diff = eval_billboard_fade_diffuse(
                        b.fade,
                        b.prog,
                        b.base_alpha,
                        t_now,
                        (idx % 100) as u32,
                        rgba,
                        b.color,
                    );
                }
            }
        }
        for b in &aos {
            fnv.u8(b.alive);
            fnv.u32(b.diff);
            fnv.f32_q(b.pos[1]);
            *fsum += f64::from(b.pos[0] + b.pos[1] + b.pos[2]);
        }
    } else {
        arena.billboards.clear();
        for _ in 0..BILL_COUNT {
            let pos = [rng.next_f32() * 50.0, rng.next_f32() * 10.0, rng.next_f32() * 50.0];
            let vel = [rng.next_f32() - 0.5, rng.next_f32() * 3.0, rng.next_f32() - 0.5];
            let grav = -1.5 - rng.next_f32();
            let create_ms = 1000 + ((rng.next_u64() % 200) as u32);
            let life_ms = 400 + ((rng.next_u64() % 1200) as u32);
            let fade = ((rng.next_u64() % 5) as i32).max(0);
            let base_alpha = 0.3 + rng.next_f32() * 0.6;
            let color = 0xFF00_0000 | ((rng.next_u64() as u32) & 0x00FF_FFFF);
            arena
                .billboards
                .push(pos, vel, grav, create_ms, life_ms, fade, base_alpha, color);
        }
        for tick in 0..8_u32 {
            arena.billboards.step_batch(1100 + tick * 120, 0.016);
        }
        for ((((&px, &py), &pz), &diff), &al) in arena
            .billboards
            .pos_x
            .iter()
            .zip(&arena.billboards.pos_y)
            .zip(&arena.billboards.pos_z)
            .zip(&arena.billboards.diffuse_out)
            .zip(&arena.billboards.alive_out)
        {
            fnv.u8(al);
            fnv.u32(diff);
            fnv.f32_q(py);
            *fsum += f64::from(px + py + pz);
        }
    }
}

/// Runs the 250-projectile x 8-tick skill kinematics sub-workload in AoS or SoA mode.
pub(crate) fn step_skills_workload(
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
    arena: &mut VfxWorkspaceArena,
    scalar_mode: bool,
) {
    arena.skills.clear();
    let mut scalar_list: Vec<Box<ScalarSkill>> = if scalar_mode {
        Vec::with_capacity(250)
    } else {
        Vec::new()
    };
    for idx in 0..200_i32 {
        let start = [rng.next_f32() * 100.0, 2.0, rng.next_f32() * 100.0];
        let target = [
            start[0] + 5.0 + rng.next_f32() * 20.0,
            2.0,
            start[2] + 5.0 + rng.next_f32() * 20.0,
        ];
        let stype = idx % 6;
        let cfg = resolve_magic_arrow_config(start, target, stype);
        if scalar_mode {
            scalar_list.push(Box::new(ScalarSkill {
                start,
                target,
                start_ms: 1000,
                life_ms: cfg.life_time,
                len: 0.0,
                mode: stype,
                out_pos: start,
                out_ang: 0.0,
                state: 0,
            }));
        } else {
            arena
                .skills
                .push_with_angle(start, target, 1000, cfg.life_time, 0.0, cfg.initial_angle, stype);
        }
    }
    for v_idx in 0..10_u32 {
        let tgt = [rng.next_f32() * 80.0, 1.0, rng.next_f32() * 80.0];
        let volley = compute_meteor_volley_schedule(tgt, 1000 + v_idx * 50, (v_idx & 1) != 0);
        for entry in volley {
            let mcfg = resolve_meteor_storm_config(entry.start_pos, entry.target_pos, (v_idx % 7) as i32);
            let mode = 100 + ((v_idx % 7) as i32);
            if scalar_mode {
                scalar_list.push(Box::new(ScalarSkill {
                    start: mcfg.start_pos,
                    target: entry.target_pos,
                    start_ms: entry.spawn_time,
                    life_ms: mcfg.life_time,
                    len: mcfg.length,
                    mode,
                    out_pos: mcfg.start_pos,
                    out_ang: 0.0,
                    state: 0,
                }));
            } else {
                arena.skills.push(
                    mcfg.start_pos,
                    entry.target_pos,
                    entry.spawn_time,
                    mcfg.life_time,
                    mcfg.length,
                    mode,
                );
            }
        }
    }
    if scalar_mode {
        for tick in 0..8_u32 {
            let t_now = 1050 + tick * 180;
            for sk in &mut scalar_list {
                let elapsed = t_now.wrapping_sub(sk.start_ms) as i32;
                if sk.mode >= 100 && elapsed < 0 {
                    sk.state = 0;
                    continue;
                }
                let p = (elapsed as f32) / (sk.life_ms.max(1) as f32);
                let mut ang = (sk.target[0] - sk.start[0]).atan2(sk.target[2] - sk.start[2]) - FRAC_PI_2;
                if p >= 1.0 {
                    sk.out_pos = sk.target;
                    sk.out_ang = ang;
                    sk.state = 2;
                    continue;
                }
                let inv = 1.0 - p;
                let mut pos = [
                    sk.start[0] * inv + sk.target[0] * p,
                    sk.start[1] * inv + sk.target[1] * p,
                    sk.start[2] * inv + sk.target[2] * p,
                ];
                if sk.mode == 3 {
                    pos[0] += (p * 4.0 * PI).sin();
                } else if sk.mode == 102 {
                    pos[1] += (p * PI).sin() * sk.len * 0.2;
                } else if sk.mode == 103 {
                    ang = ((t_now % 250) as f32 * PI) / 125.0;
                } else if sk.mode == 106 {
                    ang = ((t_now % 250) as f32 * PI) / 85.0;
                    let w = (p * PI * 16.0).sin();
                    pos[0] += w;
                    pos[2] += w;
                }
                sk.out_pos = pos;
                sk.out_ang = ang;
                sk.state = 1;
            }
        }
        for sk in &scalar_list {
            fnv.u8(sk.state);
            fnv.f32_q(sk.out_pos[0]);
            fnv.f32_q(sk.out_ang);
            *fsum += f64::from(sk.out_pos[0] + sk.out_pos[1] + sk.out_pos[2]);
        }
    } else {
        for tick in 0..8_u32 {
            arena.skills.step_batch(1050 + tick * 180);
        }
        for ((((&ox, &oy), &oz), &oa), &os) in arena
            .skills
            .out_x
            .iter()
            .zip(&arena.skills.out_y)
            .zip(&arena.skills.out_z)
            .zip(&arena.skills.out_angle)
            .zip(&arena.skills.out_state)
        {
            fnv.u8(os);
            fnv.f32_q(ox);
            fnv.f32_q(oa);
            *fsum += f64::from(ox + oy + oz);
        }
    }
}
