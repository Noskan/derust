//! Wave 13 AoS (`scalar`) vs. Struct-of-Arrays (`soa`) execution sub-kernels for
//! [`crate::effect_mesh_soa::EffectMeshBatchSoA`] and
//! [`crate::particle_emitters_soa::ParticleEmitterBatchSoA`].

use core::f32::consts::PI;

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};
use crate::workload::{Fnv1a64, SplitMix64, VfxWorkspaceArena};

#[derive(Clone)]
struct ScalarMesh13 {
    create_ms: u32,
    cycle_ms: u32,
    life_ms: u32,
    kind: i32,
    scale_h: f32,
    scale_v: f32,
    base_angle: f32,
    rgba: [u32; 4],
    out_scale_h: f32,
    out_scale_v: f32,
    out_angle: f32,
    out_diffuse: u32,
    out_alive: u8,
}

#[derive(Clone)]
struct ScalarEmitter13 {
    pos: [f32; 3],
    vel: [f32; 3],
    acc_y: f32,
    create_ms: u32,
    life_ms: u32,
    fade_mode: i32,
    color: u32,
    base_scale: f32,
    scale_vel: f32,
    out_scale: f32,
    out_diffuse: u32,
    out_alive: u8,
}

pub(crate) fn step_wave13_meshes_workload(
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
    arena: &mut VfxWorkspaceArena,
    scalar_mode: bool,
) {
    const COUNT: usize = 384;
    if scalar_mode {
        let mut aos: Vec<Box<ScalarMesh13>> = Vec::with_capacity(COUNT);
        for idx in 0..COUNT {
            let create_ms = 1000 + ((rng.next_u64() % 250) as u32);
            let cycle_ms = 600 + ((rng.next_u64() % 900) as u32);
            let life_ms = 800 + ((rng.next_u64() % 1400) as u32);
            let kind = (idx % 5) as i32;
            let scale_h = 0.5 + rng.next_f32() * 2.0;
            let scale_v = 0.5 + rng.next_f32() * 2.0;
            let base_angle = rng.next_f32() * PI;
            let col = 0x8000_0000 | ((rng.next_u64() as u32) & 0x7FFF_FFFF);
            aos.push(Box::new(ScalarMesh13 {
                create_ms,
                cycle_ms,
                life_ms,
                kind,
                scale_h,
                scale_v,
                base_angle,
                rgba: [(col >> 24) & 0xFF, (col >> 16) & 0xFF, (col >> 8) & 0xFF, col & 0xFF],
                out_scale_h: scale_h,
                out_scale_v: scale_v,
                out_angle: base_angle,
                out_diffuse: col,
                out_alive: 1,
            }));
        }
        for tick in 0..8_u32 {
            let now = 1100 + tick * 175;
            for m in &mut aos {
                let dt = now.wrapping_sub(m.create_ms);
                if m.life_ms != 0 && dt > m.life_ms {
                    m.out_alive = 0;
                    m.out_diffuse = 0;
                    continue;
                }
                m.out_alive = 1;
                let prog = if m.kind >= 2 {
                    (dt as f32) / (m.life_ms.max(1) as f32)
                } else {
                    let c = m.cycle_ms.max(1);
                    ((dt % c) as f32) / (c as f32)
                };
                let f_alpha = match m.kind {
                    0 => {
                        m.out_scale_h = m.scale_h;
                        m.out_scale_v = m.scale_v;
                        m.out_angle = m.base_angle;
                        (prog * LEGACY_PI * 2.0).sin() * 0.2 + 0.8
                    }
                    1 => {
                        let mult = if prog >= 0.2 {
                            (((prog - 0.2) * LEGACY_PI) * 0.5).sin() + 1.5
                        } else {
                            prog * 5.0 + 0.5
                        };
                        m.out_scale_h = mult * m.scale_h;
                        m.out_scale_v = mult * m.scale_v;
                        m.out_angle = prog * LEGACY_PI;
                        (prog * LEGACY_PI).sin()
                    }
                    2 => {
                        let dif = (prog * LEGACY_PI).sin().abs();
                        let half = (prog * LEGACY_PI * 0.5).sin().abs();
                        m.out_scale_h = 0.8 * m.scale_h;
                        m.out_scale_v = m.scale_v;
                        m.out_angle = half * LEGACY_PI * 6.0 + ((m.create_ms % 10) as f32) * 0.1;
                        dif
                    }
                    3 => {
                        let orb = prog * LEGACY_PI * 2.0;
                        let sc = orb.sin() * 0.1 + 0.7;
                        m.out_scale_h = sc;
                        m.out_scale_v = sc;
                        m.out_angle = orb * 2.0;
                        (sc * LEGACY_PI).sin()
                    }
                    _ => {
                        let dif = (prog * LEGACY_PI).sin().abs();
                        let sc = dif * 0.5 + 0.5;
                        m.out_scale_h = sc;
                        m.out_scale_v = sc;
                        m.out_angle = prog * LEGACY_PI;
                        dif
                    }
                };
                m.out_diffuse = pack_argb_f32(
                    m.rgba[0] as f32 * f_alpha,
                    m.rgba[1] as f32 * f_alpha,
                    m.rgba[2] as f32 * f_alpha,
                    m.rgba[3] as f32 * f_alpha,
                );
            }
        }
        for m in &aos {
            fnv.u8(m.out_alive);
            fnv.u32(m.out_diffuse);
            fnv.f32_q(m.out_scale_h);
            fnv.f32_q(m.out_angle);
            *fsum += f64::from(m.out_scale_h + m.out_scale_v + m.out_angle);
        }
    } else {
        arena.meshes13.clear();
        for idx in 0..COUNT {
            let create_ms = 1000 + ((rng.next_u64() % 250) as u32);
            let cycle_ms = 600 + ((rng.next_u64() % 900) as u32);
            let life_ms = 800 + ((rng.next_u64() % 1400) as u32);
            let kind = (idx % 5) as i32;
            let scale_h = 0.5 + rng.next_f32() * 2.0;
            let scale_v = 0.5 + rng.next_f32() * 2.0;
            let base_angle = rng.next_f32() * PI;
            let col = 0x8000_0000 | ((rng.next_u64() as u32) & 0x7FFF_FFFF);
            arena
                .meshes13
                .push(create_ms, cycle_ms, life_ms, kind, scale_h, scale_v, base_angle, col);
        }
        for tick in 0..8_u32 {
            arena.meshes13.step_batch(1100 + tick * 175);
        }
        for ((((&al, &diff), &sh), &sv), &ang) in arena
            .meshes13
            .out_alive
            .iter()
            .zip(&arena.meshes13.out_diffuse)
            .zip(&arena.meshes13.out_scale_h)
            .zip(&arena.meshes13.out_scale_v)
            .zip(&arena.meshes13.out_angle)
        {
            fnv.u8(al);
            fnv.u32(diff);
            fnv.f32_q(sh);
            fnv.f32_q(ang);
            *fsum += f64::from(sh + sv + ang);
        }
    }
}

pub(crate) fn step_wave13_emitters_workload(
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
    arena: &mut VfxWorkspaceArena,
    scalar_mode: bool,
) {
    const COUNT: usize = 512;
    if scalar_mode {
        let mut aos: Vec<Box<ScalarEmitter13>> = Vec::with_capacity(COUNT);
        for idx in 0..COUNT {
            let pos = [
                rng.next_f32() * 40.0,
                2.0 + rng.next_f32() * 12.0,
                rng.next_f32() * 40.0,
            ];
            let vel = [
                (rng.next_f32() - 0.5) * 4.0,
                1.0 + rng.next_f32() * 5.0,
                (rng.next_f32() - 0.5) * 4.0,
            ];
            let acc_y = -4.9 - rng.next_f32() * 2.0;
            let create_ms = 1000 + ((rng.next_u64() % 180) as u32);
            let life_ms = 600 + ((rng.next_u64() % 1200) as u32);
            let fade_mode = ((idx % 3) + 1) as i32;
            let color = 0xFF00_0000 | ((rng.next_u64() as u32) & 0x00FF_FFFF);
            let base_scale = 0.2 + rng.next_f32() * 1.2;
            let scale_vel = 0.0005 + rng.next_f32() * 0.0015;
            aos.push(Box::new(ScalarEmitter13 {
                pos,
                vel,
                acc_y,
                create_ms,
                life_ms,
                fade_mode,
                color,
                base_scale,
                scale_vel,
                out_scale: base_scale,
                out_diffuse: color,
                out_alive: 1,
            }));
        }
        for tick in 0..8_u32 {
            let now = 1120 + tick * 140;
            for (idx, p) in aos.iter_mut().enumerate() {
                let dt = if now >= p.create_ms {
                    now - p.create_ms
                } else {
                    p.life_ms
                };
                if p.life_ms != 0 && dt >= p.life_ms {
                    p.out_alive = 0;
                    p.out_diffuse = 0;
                    continue;
                }
                p.out_alive = 1;
                p.vel[1] += p.acc_y * 0.016;
                p.pos[0] += p.vel[0] * 0.016;
                p.pos[1] += p.vel[1] * 0.016;
                p.pos[2] += p.vel[2] * 0.016;
                let prog = ((dt as f32) / (p.life_ms as f32)).clamp(0.0, 1.0);
                p.out_scale = p.base_scale + (dt as f32) * p.scale_vel;
                let (a, r, g, b) = (
                    ((p.color >> 24) & 0xFF) as f32,
                    ((p.color >> 16) & 0xFF) as f32,
                    ((p.color >> 8) & 0xFF) as f32,
                    (p.color & 0xFF) as f32,
                );
                p.out_diffuse = if p.fade_mode == 1 {
                    let w = (prog * LEGACY_PI).sin().abs();
                    pack_argb_f32(a * w, r * w, g * w, b * w)
                } else if p.fade_mode == 2 {
                    let fv = ((now + 200 * ((idx % 100) as u32)) % 5000) as f32 / 5000.0;
                    let w = 0.2 * (fv * LEGACY_PI * 2.0).sin().abs() + 0.8;
                    pack_argb_f32(a * w, r * w, g * w, b * w)
                } else {
                    pack_argb_f32(a * (prog * LEGACY_PI).sin(), r, g, b)
                };
            }
        }
        for p in &aos {
            fnv.u8(p.out_alive);
            fnv.u32(p.out_diffuse);
            fnv.f32_q(p.pos[1]);
            *fsum += f64::from(p.pos[0] + p.pos[1] + p.pos[2] + p.out_scale);
        }
    } else {
        arena.emitters13.clear();
        for idx in 0..COUNT {
            let pos = [
                rng.next_f32() * 40.0,
                2.0 + rng.next_f32() * 12.0,
                rng.next_f32() * 40.0,
            ];
            let vel = [
                (rng.next_f32() - 0.5) * 4.0,
                1.0 + rng.next_f32() * 5.0,
                (rng.next_f32() - 0.5) * 4.0,
            ];
            let acc_y = -4.9 - rng.next_f32() * 2.0;
            let create_ms = 1000 + ((rng.next_u64() % 180) as u32);
            let life_ms = 600 + ((rng.next_u64() % 1200) as u32);
            let fade_mode = ((idx % 3) + 1) as i32;
            let color = 0xFF00_0000 | ((rng.next_u64() as u32) & 0x00FF_FFFF);
            let base_scale = 0.2 + rng.next_f32() * 1.2;
            let scale_vel = 0.0005 + rng.next_f32() * 0.0015;
            arena.emitters13.push(
                pos, vel, acc_y, create_ms, life_ms, fade_mode, color, base_scale, scale_vel,
            );
        }
        for tick in 0..8_u32 {
            arena.emitters13.step_batch(1120 + tick * 140, 0.016);
        }
        for (((((&al, &diff), &px), &py), &pz), &sc) in arena
            .emitters13
            .out_alive
            .iter()
            .zip(&arena.emitters13.out_diffuse)
            .zip(&arena.emitters13.pos_x)
            .zip(&arena.emitters13.pos_y)
            .zip(&arena.emitters13.pos_z)
            .zip(&arena.emitters13.out_scale)
        {
            fnv.u8(al);
            fnv.u32(diff);
            fnv.f32_q(py);
            *fsum += f64::from(px + py + pz + sc);
        }
    }
}
