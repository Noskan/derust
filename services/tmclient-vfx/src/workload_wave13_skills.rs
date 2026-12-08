//! Wave 13 AoS (`scalar`) vs. Struct-of-Arrays (`soa`) skill execution sub-kernel exercising
//! [`crate::skills_aoe_buffs::Wave13SkillBatchSoA`].

use core::f32::consts::FRAC_PI_2;

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};
use crate::workload::{Fnv1a64, SplitMix64, VfxWorkspaceArena};

#[derive(Clone)]
struct ScalarSkill13 {
    kind: i32,
    sub_level: i32,
    start_ms: u32,
    life_ms: u32,
    start_pos: [f32; 3],
    target_pos: [f32; 3],
    color: u32,
    out_pos: [f32; 3],
    out_angle: f32,
    out_diffuse: u32,
    out_lightmap_ok: u8,
    out_alive: u8,
}

pub(crate) fn step_wave13_skills_workload(
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
    arena: &mut VfxWorkspaceArena,
    scalar_mode: bool,
) {
    const COUNT: usize = 256;
    if scalar_mode {
        let mut aos: Vec<Box<ScalarSkill13>> = Vec::with_capacity(COUNT);
        for idx in 0..COUNT {
            let kind = (idx % 6) as i32;
            let sub_level = ((idx % 7) as i32) - 1;
            let start_ms = 1000 + ((rng.next_u64() % 150) as u32);
            let life_ms = 700 + ((rng.next_u64() % 1300) as u32);
            let start_pos = [rng.next_f32() * 60.0, 1.5, rng.next_f32() * 60.0];
            let target_pos = [
                start_pos[0] + 4.0 + rng.next_f32() * 16.0,
                1.5,
                start_pos[2] + 4.0 + rng.next_f32() * 16.0,
            ];
            let color = 0xFF00_0000 | ((rng.next_u64() as u32) & 0x00FF_FFFF);
            aos.push(Box::new(ScalarSkill13 {
                kind,
                sub_level,
                start_ms,
                life_ms,
                start_pos,
                target_pos,
                color,
                out_pos: start_pos,
                out_angle: 0.0,
                out_diffuse: color,
                out_lightmap_ok: u8::from((0..=4).contains(&sub_level)),
                out_alive: 1,
            }));
        }
        for tick in 0..8_u32 {
            let now = 1100 + tick * 160;
            for sk in &mut aos {
                let dt = now.saturating_sub(sk.start_ms);
                let prog = (dt as f32) / (sk.life_ms.max(1) as f32);
                if prog > 1.0 || (sk.kind == 1 && sk.sub_level == 4 && prog > 0.5) {
                    sk.out_alive = 0;
                    continue;
                }
                sk.out_alive = 1;
                let (dx, dy, dz) = (
                    sk.target_pos[0] - sk.start_pos[0],
                    sk.target_pos[1] - sk.start_pos[1],
                    sk.target_pos[2] - sk.start_pos[2],
                );
                match sk.kind {
                    0 => {
                        let dif = (prog * LEGACY_PI).sin().abs();
                        sk.out_pos = [
                            sk.start_pos[0],
                            sk.start_pos[1] + if sk.sub_level == 3 { dif } else { 0.0 },
                            sk.start_pos[2],
                        ];
                        sk.out_angle = prog * LEGACY_PI * 2.0;
                        let a = if sk.sub_level == 4 { 255.0 * dif * 0.5 } else { 0.0 };
                        let w = if sk.sub_level == 4 { dif * 0.5 } else { dif };
                        sk.out_diffuse = pack_argb_f32(
                            a,
                            ((sk.color >> 16) & 0xFF) as f32 * w,
                            ((sk.color >> 8) & 0xFF) as f32 * w,
                            (sk.color & 0xFF) as f32 * w,
                        );
                    }
                    1 => {
                        let mult = if sk.sub_level == 4 { 2.0 } else { 3.0 };
                        let inv = 1.0 - prog;
                        sk.out_pos = [
                            sk.start_pos[0] * inv + (sk.target_pos[0] + dx * mult) * prog,
                            sk.start_pos[1] * inv + (sk.target_pos[1] + dy * mult) * prog,
                            sk.start_pos[2] * inv + (sk.target_pos[2] + dz * mult) * prog,
                        ];
                        sk.out_angle = dx.atan2(dz) - FRAC_PI_2;
                    }
                    2 => {
                        let dif = (prog * LEGACY_PI).sin().abs();
                        sk.out_pos = [sk.start_pos[0], sk.start_pos[1] + prog * 2.0, sk.start_pos[2]];
                        sk.out_angle = prog * LEGACY_PI;
                        sk.out_diffuse = pack_argb_f32(
                            0.0,
                            ((sk.color >> 16) & 0xFF) as f32 * dif,
                            ((sk.color >> 8) & 0xFF) as f32 * dif,
                            (sk.color & 0xFF) as f32 * dif,
                        );
                    }
                    3 => {
                        let fade = if prog > 0.7 {
                            (1.0 - (prog - 0.7) / 0.3).clamp(0.0, 1.0)
                        } else {
                            1.0
                        };
                        sk.out_diffuse =
                            pack_argb_f32(255.0 * fade, 255.0 * prog * fade, 0.0, 255.0 * (1.0 - prog) * fade);
                        sk.out_angle = prog * 14.0;
                    }
                    4 => {
                        let w = if prog >= 0.6 {
                            (((prog - 0.6) * 1.25) * LEGACY_PI).cos().max(0.0)
                        } else {
                            1.0
                        };
                        sk.out_diffuse = pack_argb_f32(85.0 * w, 17.0 * w, 51.0 * w, 102.0 * w);
                        sk.out_angle = prog * 5.0 + FRAC_PI_2;
                    }
                    _ => {
                        sk.out_pos[0] = sk.start_pos[0] + prog * 6.0;
                        sk.out_pos[2] = sk.start_pos[2] + prog * 6.0;
                        sk.out_lightmap_ok = u8::from((0..=2).contains(&sk.sub_level));
                    }
                }
            }
        }
        for sk in &aos {
            fnv.u8(sk.out_alive);
            fnv.u8(sk.out_lightmap_ok);
            fnv.u32(sk.out_diffuse);
            fnv.f32_q(sk.out_pos[0]);
            fnv.f32_q(sk.out_angle);
            *fsum += f64::from(sk.out_pos[0] + sk.out_pos[1] + sk.out_pos[2]);
        }
    } else {
        arena.skills13.clear();
        for idx in 0..COUNT {
            let kind = (idx % 6) as i32;
            let sub_level = ((idx % 7) as i32) - 1;
            let start_ms = 1000 + ((rng.next_u64() % 150) as u32);
            let life_ms = 700 + ((rng.next_u64() % 1300) as u32);
            let start_pos = [rng.next_f32() * 60.0, 1.5, rng.next_f32() * 60.0];
            let target_pos = [
                start_pos[0] + 4.0 + rng.next_f32() * 16.0,
                1.5,
                start_pos[2] + 4.0 + rng.next_f32() * 16.0,
            ];
            let color = 0xFF00_0000 | ((rng.next_u64() as u32) & 0x00FF_FFFF);
            arena
                .skills13
                .push(kind, sub_level, start_ms, life_ms, start_pos, target_pos, color);
        }
        for tick in 0..8_u32 {
            arena.skills13.step_batch(1100 + tick * 160);
        }
        for ((((((&al, &lm), &diff), &ox), &oy), &oz), &oa) in arena
            .skills13
            .out_alive
            .iter()
            .zip(&arena.skills13.out_lightmap_ok)
            .zip(&arena.skills13.out_diffuse)
            .zip(&arena.skills13.out_x)
            .zip(&arena.skills13.out_y)
            .zip(&arena.skills13.out_z)
            .zip(&arena.skills13.out_angle)
        {
            fnv.u8(al);
            fnv.u8(lm);
            fnv.u32(diff);
            fnv.f32_q(ox);
            fnv.f32_q(oa);
            *fsum += f64::from(ox + oy + oz);
        }
    }
}
