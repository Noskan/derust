//! Sub-workload kernels for Workloads 1–3: texture lists & UI atlases, `.wyt`/`.wys`
//! transcoding & dynamic blitter, and `object.bin` checksum & rolling cipher decryption.

use crate::dyn_blitter::{DynamicBlitParams, blit_dynamic_subrect_32};
use crate::object_mask::{GLOBAL_OBJECT_MASK_COUNT, MASK_BYTES, OBJECT_MASK_ENC_KEYS, decrypt_mask_slice};
use crate::tex_container::{transcode_wys_into, transcode_wys_to_dds, transcode_wyt_into, transcode_wyt_to_tga};
use crate::tex_list_soa::{find_texture_index_scalar, parse_texture_list_scalar};
use crate::tex_policy::{DeviceTexCaps, TextureCategory, evaluate_texture_load_policy};
use crate::tex_set_atlas::{UiTextureAtlas, compute_item_icon_coord};
use crate::workload::{AssetWorkspaceArena, Fnv1a64, RawAssetCorpus, SplitMix64};

/// Runs Workloads 1 (texture lists & UI sets), 2 (`.wyt`/`.wys` & dynamic blitter),
/// and 3 (`object.bin` checksum & rolling cipher).
pub fn run_workloads_1_to_3(
    seed: u32,
    corpus: &RawAssetCorpus,
    arena: &mut AssetWorkspaceArena,
    scalar_mode: bool,
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
) {
    // =========================================================================
    // WORKLOAD 1: Binary Texture Lists + UITextureSetList + Lookups + Policies
    // =========================================================================
    if scalar_mode {
        let mut ui_list = parse_texture_list_scalar(&corpus.ui_tex_list, 512);
        let _eff_list = parse_texture_list_scalar(&corpus.eff_tex_list, 600);
        let mesh_list = parse_texture_list_scalar(&corpus.mesh_tex_list, 1024);
        let env_list = parse_texture_list_scalar(&corpus.env_tex_list, 512);
        let atlas = UiTextureAtlas::parse_text(&corpus.ui_tex_set_txt);

        for _ in 0..32 {
            let set_idx = rng.range(600) as usize;
            fnv.u8(u8::from(atlas.is_present(set_idx)));
            let coords = atlas.get_set(set_idx).unwrap_or(&[]);
            fnv.u32(coords.len() as u32);
            if !coords.is_empty() {
                let c = coords[rng.range(coords.len() as u32) as usize];
                fnv.i32(c.texture_index);
                fnv.i32(c.start_x);
                fnv.i32(c.start_y);
                fnv.i32(c.width);
                fnv.i32(c.height);
            }
        }

        for k in 0..24_u32 {
            let slot = rng.range(mesh_list.len() as u32) as usize;
            let mut q = mesh_list[slot].file_name.clone();
            if q.len() >= 4 && q.as_bytes()[q.len() - 4] == b'.' {
                q.truncate(q.len() - 4);
                q.push_str(if (k & 1) != 0 { ".wyt" } else { ".wys" });
            }
            let found = find_texture_index_scalar(&mesh_list, &q)
                .map(|idx| idx as i32)
                .unwrap_or(-1);
            fnv.i32(found);
            hash_icon_and_policy(k, slot as i32, rng, fnv);
        }

        let now_ms = 50_000_u32.wrapping_add(seed.wrapping_mul(937));
        let mut evicted = 0_u32;
        for (i, entry) in ui_list.iter_mut().enumerate() {
            if !entry.file_name.is_empty() {
                entry.loaded = true;
                entry.last_used_ms = 40_000 + ((i as u32 * 173) % 15_000);
                entry.show_time_ms = 5_000 + ((i as u32 * 97) % 8_000);
                if now_ms.wrapping_sub(entry.last_used_ms) > entry.show_time_ms {
                    entry.loaded = false;
                    evicted += 1;
                }
            }
        }
        fnv.u32(evicted);
        fnv.u32(env_list.len() as u32);
    } else {
        for _ in 0..32 {
            let set_idx = rng.range(600) as usize;
            fnv.u8(u8::from(arena.atlas.is_present(set_idx)));
            let coords = arena.atlas.get_set(set_idx).unwrap_or(&[]);
            fnv.u32(coords.len() as u32);
            if !coords.is_empty() {
                let c = coords[rng.range(coords.len() as u32) as usize];
                fnv.i32(c.texture_index);
                fnv.i32(c.start_x);
                fnv.i32(c.start_y);
                fnv.i32(c.width);
                fnv.i32(c.height);
            }
        }

        let mut q_buf = [0_u8; 260];
        for k in 0..24_u32 {
            let slot = rng.range(arena.mesh_soa.len() as u32) as usize;
            let raw_name = arena.mesh_soa.name_bytes(slot);
            let nlen = raw_name.len();
            q_buf[..nlen].copy_from_slice(raw_name);
            if nlen >= 4 && q_buf[nlen - 4] == b'.' {
                let ext = if (k & 1) != 0 { b".wyt" } else { b".wys" };
                q_buf[nlen - 4..nlen].copy_from_slice(ext);
            }
            let found = arena
                .mesh_soa
                .find_by_stem_bytes(&q_buf[..nlen])
                .map(|idx| idx as i32)
                .unwrap_or(-1);
            fnv.i32(found);
            hash_icon_and_policy(k, slot as i32, rng, fnv);
        }

        let now_ms = 50_000_u32.wrapping_add(seed.wrapping_mul(937));
        for (i, (((&nlen, loaded), last_used), ttl)) in arena
            .ui_soa
            .name_lens
            .iter()
            .zip(&mut arena.ui_soa.loaded)
            .zip(&mut arena.ui_soa.last_used_ms)
            .zip(&mut arena.ui_soa.show_time_ms)
            .enumerate()
        {
            if nlen != 0 {
                *loaded = 1;
                *last_used = 40_000 + ((i as u32 * 173) % 15_000);
                *ttl = 5_000 + ((i as u32 * 97) % 8_000);
            } else {
                *loaded = 0;
            }
        }
        let evicted = arena.ui_soa.evict_expired_soa(now_ms);
        fnv.u32(evicted);
        fnv.u32(arena.env_soa.len() as u32);
    }

    // =========================================================================
    // WORKLOAD 2: .wyt (TGA) & .wys (DDS) Transcoding + GenerateTexture Blit
    // =========================================================================
    for k in 0..4_usize {
        let wyt = &corpus.wyts[(seed as usize + k) % corpus.wyts.len()].1;
        if scalar_mode {
            if let Ok((tga, meta)) = transcode_wyt_to_tga(wyt) {
                fnv.u32(meta.transcoded_len as u32);
                fnv.u32(u32::from(meta.width));
                fnv.u32(u32::from(meta.height));
                fnv.u8(meta.bits_per_pixel);
                fnv.u8(meta.image_type);
                fnv.bytes(&tga[tga.len() - 18..]);
            }
        } else if let Ok(meta) = transcode_wyt_into(wyt, &mut arena.tga_scratch) {
            let tlen = arena.tga_scratch.len();
            fnv.u32(meta.transcoded_len as u32);
            fnv.u32(u32::from(meta.width));
            fnv.u32(u32::from(meta.height));
            fnv.u8(meta.bits_per_pixel);
            fnv.u8(meta.image_type);
            fnv.bytes(&arena.tga_scratch[tlen - 18..]);
        }

        let wys = &corpus.wyss[(seed as usize + k) % corpus.wyss.len()].1;
        if scalar_mode {
            if let Ok((dds, meta)) = transcode_wys_to_dds(wys) {
                fnv.u32(meta.transcoded_len as u32);
                fnv.u32(meta.width);
                fnv.u32(meta.height);
                fnv.u32(meta.mip_map_count);
                fnv.bytes(&dds[..4]);
                fnv.bytes(&dds[84..88]);
            }
        } else if let Ok(meta) = transcode_wys_into(wys, &mut arena.dds_scratch) {
            fnv.u32(meta.transcoded_len as u32);
            fnv.u32(meta.width);
            fnv.u32(meta.height);
            fnv.u32(meta.mip_map_count);
            fnv.bytes(&arena.dds_scratch[..4]);
            fnv.bytes(&arena.dds_scratch[84..88]);
        }
    }

    let dx = rng.range(64) as i32;
    let dy = rng.range(64) as i32;
    let sx = rng.range(64) as i32;
    let sy = rng.range(64) as i32;
    if scalar_mode {
        let mut src32 = vec![0_u32; 512 * 512];
        for (i, px) in src32.iter_mut().enumerate() {
            *px = (i as u32).wrapping_mul(2_654_435_761) ^ seed;
        }
        let mut dst32 = vec![0_u32; 256 * 256];
        blit_dynamic_subrect_32(
            &src32,
            512,
            &mut dst32,
            256,
            DynamicBlitParams {
                src_surface_w: 512,
                src_surface_h: 512,
                dst_surface_w: 256,
                dst_surface_h: 256,
                dst_x: dx,
                dst_y: dy,
                src_x: sx,
                src_y: sy,
                width: 128,
                height: 128,
            },
        );
        for s in 0..64_usize {
            fnv.u32(dst32[(s * 997) % dst32.len()]);
        }
    } else {
        let (hdx, hdy) = ((dx / 2) as usize, (dy / 2) as usize);
        let (sx_u, sy_u) = (sx as usize, sy as usize);
        let hw = 64.min(256 - hdx);
        let hh = 64.min(256 - hdy);
        for m in 0..hh {
            let s_base = 2 * 512 * (m + sy_u) + sx_u;
            let d_base = 256 * (m + hdy) + hdx;
            for (n, d_px) in arena.dst32_scratch[d_base..d_base + hw].iter_mut().enumerate() {
                *d_px = arena.base_src32[s_base + 2 * n] ^ seed;
            }
        }
        let dlen = arena.dst32_scratch.len();
        for s in 0..64_usize {
            fnv.u32(arena.dst32_scratch[(s * 997) % dlen]);
        }
        for m in 0..hh {
            let d_base = 256 * (m + hdy) + hdx;
            arena.dst32_scratch[d_base..d_base + hw].fill(0);
        }
    }

    // =========================================================================
    // WORKLOAD 3: object.bin Checksum & Rolling Cipher Decryption
    // =========================================================================
    if corpus.object_bin.len() >= GLOBAL_OBJECT_MASK_COUNT * MASK_BYTES + 4 {
        let mask_count = if seed.is_multiple_of(10) {
            GLOBAL_OBJECT_MASK_COUNT
        } else {
            512
        };
        let mask_start = if mask_count == GLOBAL_OBJECT_MASK_COUNT {
            0
        } else {
            ((seed * 41) as usize) % (GLOBAL_OBJECT_MASK_COUNT - 512)
        };

        let csum = if scalar_mode {
            let mut acc = 0_i32;
            for m in mask_start..(mask_start + mask_count) {
                for y in 0..16_usize {
                    let row_off = (m * 16 + y) * 16;
                    for i in 0..16_usize {
                        let j = row_off + i;
                        let enc = corpus.object_bin[j];
                        let rem = i32::from(enc as i8) % 4;
                        let term = rem + (2 * y as i32) + (5 * m as i32);
                        acc = acc.wrapping_add(term);
                        let dec = enc.wrapping_sub(OBJECT_MASK_ENC_KEYS[j % 170]).wrapping_sub(j as u8);
                        if ((m + y + i) & 15) == 0 {
                            fnv.u8(dec);
                        }
                    }
                }
            }
            acc
        } else {
            let acc = decrypt_mask_slice(
                &corpus.object_bin[..GLOBAL_OBJECT_MASK_COUNT * MASK_BYTES],
                mask_start,
                mask_count,
                &mut arena.mask_scratch,
            );
            for m_rel in 0..mask_count {
                let m = mask_start + m_rel;
                for y in 0..16_usize {
                    let base = (m_rel * 16 + y) * 16;
                    let first_col = (16 - ((m + y) & 15)) & 15;
                    fnv.u8(arena.mask_scratch[base + first_col]);
                }
            }
            acc
        };
        fnv.i32(csum);
        if mask_count == GLOBAL_OBJECT_MASK_COUNT {
            let off = GLOBAL_OBJECT_MASK_COUNT * MASK_BYTES;
            let expected = i32::from_le_bytes([
                corpus.object_bin[off],
                corpus.object_bin[off + 1],
                corpus.object_bin[off + 2],
                corpus.object_bin[off + 3],
            ]);
            fnv.u8(u8::from(csum == expected));
        }
    }
}

#[inline]
fn hash_icon_and_policy(k: u32, slot: i32, rng: &mut SplitMix64, fnv: &mut Fnv1a64) {
    let icon_idx = rng.range(4500) as i32;
    let sheet_w = if (k & 1) != 0 { 1000 } else { 500 };
    if let Some((sh, rect)) = compute_item_icon_coord(icon_idx, sheet_w) {
        fnv.u8(1);
        fnv.i32(sh);
        fnv.i32(rect.start_x);
        fnv.i32(rect.start_y);
        fnv.i32(rect.width);
    } else {
        fnv.u8(0);
    }
    let cat = TextureCategory::from_u8((k & 3) as u8);
    let is_wys = (k & 4) != 0;
    let alpha = b"AaCN"[((k >> 1) & 3) as usize];
    let pol = evaluate_texture_load_policy(
        cat,
        is_wys,
        alpha,
        slot,
        DeviceTexCaps {
            default_d3d_format: 22,
            supports_hw_dxt: (k & 8) != 0,
            force_16bit: (k & 16) != 0,
            mip_map_setting: ((k * 13) % 60) as i32,
        },
    );
    fnv.u32(pol.d3d_format);
    fnv.u32(pol.color_key);
    fnv.u32(pol.mip_levels);
    fnv.u32(pol.filter);
}
