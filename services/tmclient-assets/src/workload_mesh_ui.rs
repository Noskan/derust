//! Sub-workload kernels for Workloads 4–6: `.msa` static meshes & UV scroll,
//! `.msh` skeletal skin meshes & `.bon`/`.ani` matrix-to-quaternion conversion,
//! `TMSkinMesh` costume/mantle/God2 path resolution, and `ReadRCBin` / `LoadMsgText`.

use crate::bone_ani::{parse_ani_quaternions_into, parse_bon_skeleton};
use crate::msa_parser::{parse_msa, parse_msa_into};
use crate::msa_uv_anim::step_msa_uv_scroll;
use crate::msg_text_loader::parse_msg_text;
use crate::msh_parser::{parse_msh, parse_msh_into};
use crate::rc_bin_parser::{parse_rc_bin, parse_rc_bin_into};
use crate::skin_resolver::{apply_costume_override, is_god2_exception, is_mantle_exception};
use crate::tex_list_soa::{find_texture_index_scalar, parse_texture_list_scalar};
use crate::workload::{AssetWorkspaceArena, Fnv1a64, RawAssetCorpus, SplitMix64};

/// Runs Workloads 4 (`.msa` + UV scroll), 5 (`.msh` + `.bon`/`.ani` + `TMSkinMesh`),
/// and 6 (`ReadRCBin` + `LoadMsgText`).
pub fn run_workloads_4_to_6(
    seed: u32,
    corpus: &RawAssetCorpus,
    arena: &mut AssetWorkspaceArena,
    scalar_mode: bool,
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
) {
    let scalar_mesh_list = if scalar_mode {
        Some(parse_texture_list_scalar(&corpus.mesh_tex_list, 1024))
    } else {
        None
    };

    // =========================================================================
    // WORKLOAD 4: .msa Static/Effect Mesh Parser + Vertex Expansion + UV Scroll
    // =========================================================================
    for k in 0..8_usize {
        let (path, buf) = &corpus.msas[(seed as usize + k) % corpus.msas.len()];
        let ok = if scalar_mode {
            if let Ok(m) = parse_msa(path, buf) {
                arena.msa_scratch = m;
                true
            } else {
                false
            }
        } else {
            parse_msa_into(path, buf, &mut arena.msa_scratch).is_ok()
        };
        if !ok {
            continue;
        }

        let mut q_buf = [0_u8; 64];
        for stem in &arena.msa_scratch.texture_stems {
            let tidx = if let Some(ref list) = scalar_mesh_list {
                find_texture_index_scalar(list, &format!("mesh\\{stem}.wys"))
                    .map(|i| i as i32)
                    .unwrap_or(-1)
            } else {
                let sb = stem.as_bytes();
                let plen = sb.len().min(50);
                q_buf[..5].copy_from_slice(b"mesh\\");
                q_buf[5..5 + plen].copy_from_slice(&sb[..plen]);
                q_buf[5 + plen..9 + plen].copy_from_slice(b".wys");
                arena
                    .mesh_soa
                    .find_by_stem_bytes(&q_buf[..9 + plen])
                    .map(|i| i as i32)
                    .unwrap_or(-1)
            };
            fnv.i32(tidx);
        }

        if let Some(&first_idx) = arena.msa_scratch.indices_u16.first() {
            fnv.u32(u32::from(first_idx));
        }
        let b = arena.msa_scratch.bounds;
        fnv.u32(arena.msa_scratch.dst_fvf);
        fnv.u32(arena.msa_scratch.vertex_count);
        fnv.u32(arena.msa_scratch.indices_u16.len() as u32);
        fnv.f32_q(b.min_x);
        fnv.f32_q(b.max_x);
        fnv.f32_q(b.radius);
        *fsum += f64::from(b.radius) + f64::from(b.max_x - b.min_x) * 0.01;

        if arena.msa_scratch.dst_fvf == 530 && arena.msa_scratch.vertex_count > 0 {
            const MODES: [u8; 9] = [1, 2, 3, 4, 5, 6, 7, 100, 101];
            let mode = MODES[(seed as usize + k) % 9];
            let srv_time = 1234_u32
                .wrapping_add(seed.wrapping_mul(317))
                .wrapping_add((k as u32).wrapping_mul(521));
            let mut first_frame = false;
            step_msa_uv_scroll(
                &mut arena.msa_scratch.vertices_f32,
                arena.msa_scratch.dst_fvf,
                &arena.msa_scratch.attributes,
                mode,
                srv_time,
                &mut first_frame,
            );
            fnv.f32_q(arena.msa_scratch.vertices_f32[6]);
            fnv.f32_q(arena.msa_scratch.vertices_f32[8]);
            *fsum += f64::from(arena.msa_scratch.vertices_f32[8]) * 0.001;
        }
    }

    // =========================================================================
    // WORKLOAD 5: .msh Skin Mesh + .bon/.ani Matrix->Quat + TMSkinMesh Resolver
    // =========================================================================
    for k in 0..8_usize {
        let buf = &corpus.mshs[(seed as usize + k) % corpus.mshs.len()].1;
        let ok = if scalar_mode {
            if let Ok(m) = parse_msh(buf) {
                arena.msh_scratch = m;
                true
            } else {
                false
            }
        } else {
            parse_msh_into(buf, &mut arena.msh_scratch).is_ok()
        };
        if !ok {
            continue;
        }
        let h = arena.msh_scratch.header;
        fnv.u32(h.parent_id);
        fnv.u32(h.bone_id);
        fnv.u32(h.fvf);
        fnv.u32(h.num_face_influence);
        fnv.u32(h.num_palette);
        fnv.u32(h.vertex_count);
        fnv.u32(arena.msh_scratch.num_faces);
        fnv.f32_q(arena.msh_scratch.bounds.radius);
        *fsum += f64::from(arena.msh_scratch.bounds.radius) * 0.1;
    }

    for k in 0..4_usize {
        let bon_buf = &corpus.bons[(seed as usize + k) % corpus.bons.len()].1;
        if let Ok(links) = parse_bon_skeleton(bon_buf) {
            fnv.u32(links.len() as u32);
            for l in &links {
                fnv.i32(l.effective_parent_id as i32);
                fnv.i32(l.bone_id as i32);
            }
        }
        let ani_buf = &corpus.anis[(seed as usize + k) % corpus.anis.len()].1;
        if let Ok((ticks, frames)) = parse_ani_quaternions_into(ani_buf, &mut arena.quat_scratch) {
            fnv.u32(ticks);
            fnv.u32(frames);
            let mut q_acc = 0.0_f64;
            for (m, q) in arena.quat_scratch.iter().enumerate() {
                q_acc += f64::from(q[0]) + f64::from(q[1]) + f64::from(q[2]) + f64::from(q[3]);
                if (m & 31) == 0 {
                    fnv.f32_q(q[0]);
                    fnv.f32_q(q[3]);
                }
            }
            *fsum += q_acc * 0.0001;
        }
    }

    const ANI_NAMES: [&str; 6] = [
        "mesh\\ch01",
        "mesh\\ch02",
        "mesh\\mt01",
        "mesh\\dr01",
        "mesh\\dr02",
        "mesh\\hs01",
    ];
    for k in 0..24_usize {
        let ani_name = ANI_NAMES[(seed as usize + k) % 6];
        let part_i = (k % 6) as u32;
        let look_mesh = rng.range(205);
        let look_skin = rng.range(8);
        let expand = (k & 1) as u32;
        let god2 = is_god2_exception(ani_name, part_i);

        let mut msh_s = format!("{ani_name}{:02}{:02}.msh", part_i + 1, look_mesh + 20 * expand + 1);
        let mut tex_s = format!(
            "{ani_name}{:02}{:02}.wyt",
            if god2 { 1 } else { part_i + 1 },
            (look_skin & 0xFFF) + look_mesh + 20 * expand + 1
        );
        if !god2 && is_mantle_exception(&tex_s) {
            msh_s.clear();
            msh_s.push_str("mesh\\mt010131.msh");
        }
        let cos_type = (rng.range(37) as i32) - 1;
        let mut cos_step = ((k % 6) as i32) + 1;
        if cos_type != 0 {
            apply_costume_override(cos_type, &mut cos_step, &mut tex_s, &mut msh_s);
        }
        fnv.bytes(msh_s.as_bytes());
        fnv.bytes(tex_s.as_bytes());
        fnv.i32(cos_step);
    }

    // =========================================================================
    // WORKLOAD 6: ReadRCBin (FieldScene2.bin 1354 controls) + LoadMsgText
    // =========================================================================
    for scene_bin in [
        &corpus.field_scene_bin,
        &corpus.selchar_scene_bin,
        &corpus.selserver_scene_bin,
    ] {
        let count = if scalar_mode {
            let recs = parse_rc_bin(scene_bin).unwrap_or_default();
            for r in &recs {
                fnv.i32(r.control_type);
                fnv.i32(r.id);
                fnv.i32(r.parent_id);
                fnv.i32(r.texture_set_or_obj_index);
            }
            recs.len() as u32
        } else {
            let _ = parse_rc_bin_into(scene_bin, &mut arena.rc_scratch);
            for r in &arena.rc_scratch {
                fnv.i32(r.control_type);
                fnv.i32(r.id);
                fnv.i32(r.parent_id);
                fnv.i32(r.texture_set_or_obj_index);
            }
            arena.rc_scratch.len() as u32
        };
        fnv.u32(count);
    }

    let txt = &corpus.chardesc_txts[(seed as usize) % corpus.chardesc_txts.len()];
    for line in parse_msg_text(txt) {
        fnv.u32(line.argb_color);
        fnv.bytes(&line.text_bytes);
    }
}
