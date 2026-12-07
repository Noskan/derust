//! Wave 4 Front 4 (`Basedef`) and Front 2 (`TMGround`) workload drivers.

use std::fs;
use std::path::Path;

use tmclient_common::basedef_help::{
    ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView, read_item_help_into_raw,
    read_mix_help_into_raw,
};
use tmclient_common::basedef_loaders::{apply_initial_item_reprice_raw, screen_resize};
use tmclient_world::{SeaRect, get_tile_coord};

use crate::workload::{FnvHash, Lcg, MAP_FILES, Wave4Assets, Wave4Rig};

/// Runs Front 4 (`ReadItemHelpStream`, `ReadMixHelpStream`, `BASE_ScreenResize`, `BASE_InitialItemRePrice`).
pub(crate) fn run_front4_basedef(seed: u32, rng: &mut Lcg, assets: &mut Wave4Assets, h: &mut FnvHash, fsum: &mut f64) {
    const COLORS: [&str; 6] = ["FFFFFFFF", "FFFFAA00", "FF88AAFF", "FF00FF00", "FFFF5555", "FFAAAAFF"];
    let mut ih_buf = String::with_capacity(2048);
    for _ in 0..8 {
        let idx = rng.range(-2, 35);
        ih_buf.push_str(&format!("{idx}\n"));
        for line in 1..10 {
            let cidx = rng.range(0, 5) as usize;
            let val = rng.range(1, 999);
            if line % 3 == 0 {
                ih_buf.push_str("00000000_\n");
            } else {
                ih_buf.push_str(&format!("{}Bonus_{val}_pts\n", COLORS[cidx]));
            }
        }
    }
    let mut ih_raw = vec![0u8; 40 * ITEMHELP_ENTRY_BYTES];
    let ih_blocks = read_item_help_into_raw(ih_buf.as_bytes(), &mut ih_raw, 40) as i32;
    h.i32(ih_blocks);
    let ih_view = RawItemHelpView::new(&ih_raw);
    for i in 0..40usize {
        for j in 0..9usize {
            let col = ih_view.color_at(i, j);
            let txt = ih_view.help_slice(i, j);
            if col != 0 || !txt.is_empty() {
                h.i32(i as i32);
                h.i32(j as i32);
                h.u32(col);
                h.cstr(txt);
            }
        }
    }

    let mut mh_buf = String::with_capacity(2048);
    for b in 0..6 {
        let idx = rng.range(0, 31);
        let icon = rng.range(1, 400);
        mh_buf.push_str(&format!("MixItem_{b} {idx} {icon}\n"));
        for line in 1..10 {
            let cidx = rng.range(0, 5) as usize;
            mh_buf.push_str(&format!("{}Step_{line}\n", COLORS[cidx]));
        }
    }
    let mut mh_raw = vec![0u8; 32 * MIXHELP_ENTRY_BYTES];
    let mh_blocks = read_mix_help_into_raw(mh_buf.as_bytes(), &mut mh_raw, 32) as i32;
    h.i32(mh_blocks);
    let mh_view = RawMixHelpView::new(&mh_raw);
    for i in 0..32usize {
        let nm = mh_view.name_slice(i);
        let ic = mh_view.icon_at(i);
        if !nm.is_empty() || ic != 0 {
            h.i32(i as i32);
            h.i32(ic);
            h.cstr(nm);
            for j in 0..9usize {
                h.u32(mh_view.color_at(i, j));
                h.cstr(mh_view.help_slice(i, j));
            }
        }
    }

    const WIDTHS: [u32; 4] = [800, 1024, 1280, 1920];
    let sw = WIDTHS[(seed & 3) as usize];
    for k in 0..8 {
        let sz = (12 + k * 7) as f32;
        *fsum += f64::from(screen_resize(sw, sz));
    }
    apply_initial_item_reprice_raw(&mut assets.raw_items);
    h.i32(assets.items[412].price);
    h.i32(assets.items[413].price);
    h.i32(assets.items[419].price);
    h.i32(assets.items[420].price);
}

/// Runs Front 2 (`.trn` loading, `cdata.bin` checksum, normals, `128x128` masks, 512 spatial queries).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_front2_terrain(
    seed: u32,
    rng: &mut Lcg,
    rig: &mut Wave4Rig,
    assets: &Wave4Assets,
    trn_dir: &Path,
    scalar_mode: bool,
    legacy_compat: bool,
    h: &mut FnvHash,
    fsum: &mut f64,
) {
    let trn_bytes = fs::read(trn_dir.join(MAP_FILES[(seed & 7) as usize])).unwrap_or_default();
    if scalar_mode {
        let g = &mut rig.ground_scalar;
        g.attach_enable = [0; 4];
        g.vattr_data.fill([0; 128]);
        for _ in 0..16 {
            let vx = rng.range(2, 125) as usize;
            let vy = rng.range(2, 125) as usize;
            g.vattr_data[vy][vx] = rng.range(0, 1) as i8;
        }
        let loaded = i32::from(
            g.load_trn_bytes(&trn_bytes, Some(&assets.checksums), legacy_compat)
                .is_ok(),
        );
        h.i32(loaded);
        h.cstr(&g.map_name[..g.map_name_len]);
        h.i32(g.offset_index[0]);
        h.i32(g.offset_index[1]);
        h.i32(g.dungeon);
        for &fl in &g.attach_enable {
            h.u8(fl as u8);
        }
        let [ox, oy] = g.offset;
        g.seas = [None; 10];
        g.seas[0] = Some(SeaRect {
            left: (ox + 10.0) as i32,
            top: (oy + 10.0) as i32,
            right: (ox + 50.0) as i32,
            bottom: (oy + 50.0) as i32,
            height: 2.5,
            wave_delta: 0.25,
        });
        g.seas[1] = Some(SeaRect {
            left: (ox + 70.0) as i32,
            top: (oy + 70.0) as i32,
            right: (ox + 110.0) as i32,
            bottom: (oy + 110.0) as i32,
            height: 5.0,
            wave_delta: 0.5,
        });
        for idx in (0..4096).step_by(37) {
            let nv = g.normals[idx];
            *fsum += f64::from(nv[0]) + f64::from(nv[1]) + f64::from(nv[2]);
        }
        for my in (0..128).step_by(7) {
            for mx in (0..128).step_by(7) {
                h.u8(g.mask_data[my][mx] as u8);
            }
        }
        for c in (0..45u8).step_by(3) {
            let uv = get_tile_coord(c);
            *fsum += f64::from(uv[0][0]) + f64::from(uv[1][1]) + f64::from(uv[3][0]);
        }
        for q in 0..512 {
            let rx = rng.range(20, 1220);
            let ry = rng.range(20, 1220);
            let pos = [ox + (rx as f32) * 0.1, oy + (ry as f32) * 0.1];
            if (q & 31) == 0 {
                let col = 0xFF00_0000
                    | (((rx & 0xFF) as u32) << 16)
                    | (((ry & 0xFF) as u32) << 8)
                    | (((q * 17) & 0xFF) as u32);
                g.set_color(pos, col);
            }
            let th = g.get_height(pos);
            let mk = g.get_mask(pos);
            let col = g.get_color(pos);
            let tt = g.get_tile_type(pos, legacy_compat);
            let in_w = g.is_in_water(pos, th);
            let (gwh, _) = g.get_water_height(pos);
            *fsum += f64::from(th) + f64::from(col.r) + f64::from(col.g) + f64::from(col.b) + f64::from(gwh);
            h.i32(mk);
            h.i32(tt);
            h.i32(i32::from(in_w.is_some()));
            if let Some(wh) = in_w {
                *fsum += f64::from(wh);
            }
        }
    } else {
        let g = &mut rig.ground_soa;
        g.attach_enable = [0; 4];
        g.vattr_data.fill([0; 128]);
        for _ in 0..16 {
            let vx = rng.range(2, 125) as usize;
            let vy = rng.range(2, 125) as usize;
            g.vattr_data[vy][vx] = rng.range(0, 1) as i8;
        }
        let loaded = i32::from(
            g.load_trn_bytes(&trn_bytes, Some(&assets.checksums), legacy_compat)
                .is_ok(),
        );
        h.i32(loaded);
        h.cstr(&g.map_name[..g.map_name_len]);
        h.i32(g.offset_index[0]);
        h.i32(g.offset_index[1]);
        h.i32(g.dungeon);
        for &fl in &g.attach_enable {
            h.u8(fl as u8);
        }
        let [ox, oy] = g.offset;
        g.seas = [None; 10];
        g.seas[0] = Some(SeaRect {
            left: (ox + 10.0) as i32,
            top: (oy + 10.0) as i32,
            right: (ox + 50.0) as i32,
            bottom: (oy + 50.0) as i32,
            height: 2.5,
            wave_delta: 0.25,
        });
        g.seas[1] = Some(SeaRect {
            left: (ox + 70.0) as i32,
            top: (oy + 70.0) as i32,
            right: (ox + 110.0) as i32,
            bottom: (oy + 110.0) as i32,
            height: 5.0,
            wave_delta: 0.5,
        });
        for idx in (0..4096).step_by(37) {
            *fsum += f64::from(g.normal_x.0[idx]) + f64::from(g.normal_y.0[idx]) + f64::from(g.normal_z.0[idx]);
        }
        for my in (0..128).step_by(7) {
            for mx in (0..128).step_by(7) {
                h.u8(g.mask_data[my][mx] as u8);
            }
        }
        for c in (0..45u8).step_by(3) {
            let uv = get_tile_coord(c);
            *fsum += f64::from(uv[0][0]) + f64::from(uv[1][1]) + f64::from(uv[3][0]);
        }
        for q in 0..512 {
            let rx = rng.range(20, 1220);
            let ry = rng.range(20, 1220);
            let pos = [ox + (rx as f32) * 0.1, oy + (ry as f32) * 0.1];
            if (q & 31) == 0 {
                let col = 0xFF00_0000
                    | (((rx & 0xFF) as u32) << 16)
                    | (((ry & 0xFF) as u32) << 8)
                    | (((q * 17) & 0xFF) as u32);
                g.set_color(pos, col);
            }
            let th = g.get_height(pos);
            let mk = g.get_mask(pos);
            let col = g.get_color(pos);
            let tt = g.get_tile_type(pos, legacy_compat);
            let in_w = g.is_in_water(pos, th);
            let (gwh, _) = g.get_water_height(pos);
            *fsum += f64::from(th) + f64::from(col.r) + f64::from(col.g) + f64::from(col.b) + f64::from(gwh);
            h.i32(mk);
            h.i32(tt);
            h.i32(i32::from(in_w.is_some()));
            if let Some(wh) = in_w {
                *fsum += f64::from(wh);
            }
        }
    }
}
