//! Hermetic synthetic visual asset corpus builder for clean GitHub Actions CI runners
//! where external WYD Global graphics binaries (`build/derust-cliente`) are absent.

use crate::object_mask::{GLOBAL_OBJECT_MASK_COUNT, MASK_BYTES, OBJECT_MASK_ENC_KEYS};
use crate::tex_list_soa::TEXTURE_LIST_RECORD_SIZE;
use crate::workload::RawAssetCorpus;

/// Builds a deterministic, valid in-memory visual asset corpus covering every binary
/// and textual asset format decoded by `tmclient-assets`.
pub fn build_synthetic_fixture_corpus() -> RawAssetCorpus {
    let make_tex_bin = |count: usize, prefix: &str| -> Vec<u8> {
        let mut b = vec![0_u8; count * TEXTURE_LIST_RECORD_SIZE];
        for (idx, chunk) in b.as_chunks_mut::<TEXTURE_LIST_RECORD_SIZE>().0.iter_mut().enumerate() {
            let s = format!("{prefix}\\tex{idx:04}.wys");
            chunk[..s.len()].copy_from_slice(s.as_bytes());
            chunk[510] = b"AaCN"[idx & 3];
        }
        b
    };

    let mut obj = vec![0_u8; GLOBAL_OBJECT_MASK_COUNT * MASK_BYTES + 4];
    let mut csum = 0_i32;
    for m in 0..GLOBAL_OBJECT_MASK_COUNT {
        for y in 0..16_usize {
            for x in 0..16_usize {
                let j = (m * 16 + y) * 16 + x;
                let plain = ((m + y + x) & 3) as u8;
                let enc = plain.wrapping_add(OBJECT_MASK_ENC_KEYS[j % 170]).wrapping_add(j as u8);
                obj[j] = enc;
                csum = csum.wrapping_add((i32::from(enc as i8) % 4) + (2 * y as i32) + (5 * m as i32));
            }
        }
    }
    obj[GLOBAL_OBJECT_MASK_COUNT * MASK_BYTES..].copy_from_slice(&csum.to_le_bytes());

    let mut wyt = vec![0_u8; 64];
    wyt[..4].copy_from_slice(b"WT10");
    wyt[6] = 2;
    wyt[16..18].copy_from_slice(&32_u16.to_le_bytes());
    wyt[18..20].copy_from_slice(&32_u16.to_le_bytes());
    wyt[20] = 32;

    let mut wys = vec![0_u8; 160];
    wys[..5].copy_from_slice(b"WS10 ");
    wys[5..9].copy_from_slice(&124_u32.to_le_bytes());
    wys[13..17].copy_from_slice(&64_u32.to_le_bytes());
    wys[17..21].copy_from_slice(&64_u32.to_le_bytes());
    wys[29..33].copy_from_slice(&1_u32.to_le_bytes());
    wys[85..89].copy_from_slice(b"2z73");

    let mut msa = Vec::new();
    for v in [274_u32, 32, 1, 0, 0, 1, 0, 3] {
        msa.extend_from_slice(&v.to_le_bytes());
    }
    msa.extend_from_slice(b"tex0001.tga");
    msa.extend_from_slice(&6_u32.to_le_bytes());
    for i in [0_u16, 1, 2] {
        msa.extend_from_slice(&i.to_le_bytes());
    }
    msa.extend_from_slice(&96_u32.to_le_bytes());
    for v in 0..3_u32 {
        for f in [v as f32, 1.5, -2.0, 0.0, 1.0, 0.0, 0.25, 0.5] {
            msa.extend_from_slice(&f.to_le_bytes());
        }
    }

    let mut msh = Vec::new();
    for h in [0_u32, 1, 4376, 12, 2, 1, 3, 3] {
        msh.extend_from_slice(&h.to_le_bytes());
    }
    for i in 0..16_u32 {
        let v = if i % 5 == 0 { 1.0_f32 } else { 0.0 };
        msh.extend_from_slice(&v.to_le_bytes());
    }
    msh.extend_from_slice(&1_u32.to_le_bytes());
    for f in [-1.0_f32, 0.0, 2.0, 1.0, 2.0, -1.0, 0.5, -0.5, 3.0] {
        msh.extend_from_slice(&f.to_le_bytes());
    }
    for i in [0_u16, 1, 2] {
        msh.extend_from_slice(&i.to_le_bytes());
    }

    let mut bon = Vec::new();
    for pair in [(-1_i32, 0_u32), (0, 1)] {
        bon.extend_from_slice(&pair.0.to_le_bytes());
        bon.extend_from_slice(&pair.1.to_le_bytes());
    }

    let mut ani = Vec::new();
    for v in [2_u32, 2] {
        ani.extend_from_slice(&v.to_le_bytes());
    }
    for _ in 0..4 {
        for i in 0..16_u32 {
            let v = if i % 5 == 0 { 1.0_f32 } else { 0.0 };
            ani.extend_from_slice(&v.to_le_bytes());
        }
    }

    let mut rc = Vec::new();
    for v in [1_i32, 100, 0, 0, 0, 0, 800, 600, -1, 1, 1] {
        rc.extend_from_slice(&v.to_le_bytes());
    }

    RawAssetCorpus {
        ui_tex_list: make_tex_bin(512, "ui"),
        eff_tex_list: make_tex_bin(600, "effect"),
        mesh_tex_list: make_tex_bin(1024, "mesh"),
        env_tex_list: make_tex_bin(512, "env"),
        ui_tex_set_txt: "[Cursor]\r\nSetIndex: 0\r\nItemCount: 1\r\n0,0,0,32,32,0,0\r\n".to_owned(),
        object_bin: obj,
        bone_ani_txt: "0 2 2 mesh\\ch01\r\n".to_owned(),
        valid_index_bin: vec![0_u8; 100 * 186 * 4],
        field_scene_bin: rc.clone(),
        selchar_scene_bin: rc.clone(),
        selserver_scene_bin: rc,
        chardesc_txts: vec![b"FFFFFF Guerreiro de Kersef\r\n".to_vec()],
        wyts: vec![("UI/AutoTrade.wyt".to_owned(), wyt)],
        wyss: vec![("mesh/tex0001.wys".to_owned(), wys)],
        msas: vec![("mesh/tex0001.msa".to_owned(), msa)],
        mshs: vec![("mesh/BL010101.msh".to_owned(), msh)],
        bons: vec![("mesh/BL01.bon".to_owned(), bon)],
        anis: vec![("mesh/BL010101.ani".to_owned(), ani)],
    }
}
