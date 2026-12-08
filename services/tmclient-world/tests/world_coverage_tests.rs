//! Wave 4 Front 2 (`tmclient-world`) unit and `proptest` coverage suite.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_world::{
    AttachSide, ChecksumMatrix, FileTileInfo, GroundChunkScalar, GroundChunkSoA, SeaRect, TrnError,
    attach_enable_flags, build_mask_data, classify_tile_type, compute_normal_in_ground, dungeon_zone_for_pos,
    get_tile_coord, get_water_height, intersect_tri_3d, is_in_water, parse_trn_bytes,
};

fn make_synthetic_trn(name: &[u8], raw_name_len_byte: u8, pos_x: u8, pos_y: u8) -> (Vec<u8>, ChecksumMatrix) {
    let mut buf = Vec::with_capacity(64 + 49_152);
    buf.push(raw_name_len_byte);
    buf.extend_from_slice(name);
    buf.push(pos_x);
    buf.push(pos_y);
    let mut tiles_raw = vec![0u8; 49_152];
    for y in 0..64usize {
        for x in 0..64usize {
            let idx = x + (y << 6);
            let t = FileTileInfo {
                c_height: (((x * 3 + y * 5) % 40) as i8) - 10,
                by_tile_coord: (idx % 45) as u8,
                by_back_tile_coord: ((idx + 7) % 45) as u8,
                c_reserved: 0,
                s_tile_index: ((x + y) % 35) as i16,
                s_back_tile_index: 2,
                dw_color: 0xFF40_80C0,
            };
            let off = idx * 12;
            tiles_raw[off..off + 12].copy_from_slice(&t.to_le_bytes());
        }
    }
    let mut matrix = ChecksumMatrix::default();
    if (pos_x as usize) < 32 && (pos_y as usize) < 64 {
        matrix.entries[pos_y as usize][pos_x as usize] =
            ChecksumMatrix::compute_tile_checksum(pos_x, pos_y, &tiles_raw);
    }
    buf.extend_from_slice(&tiles_raw);
    (buf, matrix)
}

#[test]
fn tables_bug_fixes_and_uv_fallbacks() {
    assert_eq!(get_tile_coord(0), &[[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]]);
    assert_eq!(get_tile_coord(200), get_tile_coord(0));

    // Bug #2: dungeon_zone_for_pos (10, 13) was dead zone 0 due to nY <= 12 typo
    assert_eq!(dungeon_zone_for_pos(10, 13, true), 0);
    assert_eq!(dungeon_zone_for_pos(10, 13, false), 3);
    assert_eq!(dungeon_zone_for_pos(5, 2, false), 4);
    assert_eq!(dungeon_zone_for_pos(28, 10, false), 5);
    assert_eq!(dungeon_zone_for_pos(12, 30, false), 2);
    assert_eq!(dungeon_zone_for_pos(20, 30, false), 1);
    assert_eq!(dungeon_zone_for_pos(16, 16, false), 0);

    // Bug #3: classify_tile_type impossible && chain on dirt/grass texture bands
    assert_eq!(classify_tile_type(5, 1, false), 1);
    assert_eq!(classify_tile_type(5, 0, true), 3);
    assert_eq!(classify_tile_type(5, 0, false), 0);
    assert_eq!(classify_tile_type(180, 0, false), 11);
    assert_eq!(classify_tile_type(195, 0, false), 8);
    assert_eq!(classify_tile_type(220, 0, false), 9);

    assert_eq!(attach_enable_flags(16, 16), Some([0, 1, 1, 0]));
    assert_eq!(attach_enable_flags(99, 99), None);
    for y in 0..40 {
        for x in 0..32 {
            let _ = attach_enable_flags(x, y);
        }
    }
}

#[test]
fn chunk_mutators_water_and_edge_branches() {
    let (trn, mat) = make_synthetic_trn(b"Edge", 4, 16, 16);
    let mut soa = GroundChunkSoA::default();
    let mut scl = GroundChunkScalar::default();
    soa.load_trn_bytes(&trn, Some(&mat), false).unwrap();
    scl.load_trn_bytes(&trn, Some(&mat), false).unwrap();
    soa.set_attach_enable(16, 16);
    scl.set_attach_enable(16, 16);
    soa.set_attach_enable(99, 99);
    scl.set_attach_enable(99, 99);

    let [ox, oy] = soa.offset;
    let p = [ox + 20.5, oy + 20.5];
    soa.set_color(p, 0xFF11_2233);
    scl.set_color(p, 0xFF11_2233);
    assert!(soa.get_color(p).b > 0.0);
    assert!(scl.get_color(p).b > 0.0);

    let sea = SeaRect {
        left: ox as i32 + 10,
        top: oy as i32 + 10,
        right: ox as i32 + 40,
        bottom: oy as i32 + 40,
        height: 50.0,
        wave_delta: 0.5,
    };
    soa.seas[0] = Some(sea);
    scl.seas[0] = Some(sea);
    assert_eq!(soa.is_in_water(p, -5.0), Some(50.0));
    assert_eq!(scl.is_in_water(p, -5.0), Some(50.0));
    assert_eq!(soa.get_water_height(p).0, 50.5);
    assert_eq!(scl.get_water_height(p).0, 50.5);
    assert_eq!(soa.get_water_height([ox + 90.0, oy + 90.0]).0, -100.0);
    assert_eq!(scl.get_water_height([ox + 90.0, oy + 90.0]).0, -100.0);
    // Boundary nx == 64 / negative local coords
    assert_eq!(soa.get_height([ox + 128.0, oy + 128.0]), -10000.0);
    assert_eq!(scl.get_height([ox + 128.0, oy + 128.0]), -10000.0);
    let _ = soa.get_height([ox - 0.5, oy + 4.0]);
    let _ = scl.get_height([ox - 0.5, oy + 4.0]);
}

#[test]
fn trn_codec_errors_and_map_name_overflow_fix() {
    assert_eq!(
        ChecksumMatrix::from_cdata_bytes(&[0u8; 16]).unwrap_err(),
        TrnError::InvalidCdataLength(16)
    );
    let mut raw_cdata = vec![0u8; 8192];
    raw_cdata[0..4].copy_from_slice(&1234i32.to_le_bytes());
    let cm = ChecksumMatrix::from_cdata_bytes(&raw_cdata).unwrap();
    assert_eq!(cm.entries[0][0], 1234);

    assert!(matches!(
        parse_trn_bytes(&[], None, false),
        Err(TrnError::TruncatedTrn { actual: 0, .. })
    ));
    assert!(matches!(
        parse_trn_bytes(&[4, b'A', b'B'], None, false),
        Err(TrnError::TruncatedTrn { actual: 3, .. })
    ));

    // Bug #1: 200-byte map name safely clamped to 127 chars + NUL without buffer overflow
    let long_name = vec![b'M'; 200];
    let (trn200, mat200) = make_synthetic_trn(&long_name, 200, 16, 16);
    let parsed = parse_trn_bytes(&trn200, Some(&mat200), false).unwrap();
    assert_eq!(parsed.map_name_len, 127);
    assert_eq!(parsed.map_name[127], 0);
    assert_eq!(parsed.map_name_bytes().len(), 127);

    // Out-of-bounds chunk coords (35, 70) rejected cleanly without OOB matrix read
    let (trn_oob, mat_oob) = make_synthetic_trn(b"Bad", 3, 35, 70);
    let err_oob = parse_trn_bytes(&trn_oob, Some(&mat_oob), false).unwrap_err();
    assert!(matches!(
        err_oob,
        TrnError::ChunkCoordsOutOfBounds { pos_x: 35, pos_y: 70 }
    ));
    assert!(err_oob.to_string().contains("35"));

    // Checksum mismatch rejected cleanly
    let (trn_ok, mut mat_bad) = make_synthetic_trn(b"Armia", 5, 16, 16);
    mat_bad.entries[16][16] ^= 0x55;
    let err_cs = parse_trn_bytes(&trn_ok, Some(&mat_bad), false).unwrap_err();
    assert!(matches!(err_cs, TrnError::ChecksumMismatch { .. }));
    assert!(!err_cs.to_string().is_empty());
}

#[test]
fn geometry_masks_seams_water_and_corner_bounds() {
    // Ray-triangle miss / parallel / backface hit
    assert!(
        intersect_tri_3d(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.2, 5.0, 0.2],
            [1.0, 0.0, 0.0]
        )
        .is_none()
    );
    assert!(
        intersect_tri_3d(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [5.0, 5.0, 5.0],
            [0.0, -1.0, 0.0]
        )
        .is_none()
    );
    assert!(
        intersect_tri_3d(
            [0.0, 2.0, 0.0],
            [0.0, 2.0, 2.0],
            [2.0, 2.0, 0.0],
            [0.2, 5.0, 0.2],
            [0.0, -1.0, 0.0]
        )
        .is_some()
    );

    // Bug #4: corner (63, 63) normal & height queries never OOB
    let tiles = Box::new([FileTileInfo::default(); 4096]);
    let n63 = compute_normal_in_ground(&tiles, 63, 63);
    assert!((n63[1] - 1.0).abs() < 1e-4);

    // Mask corners when attach_enable == [1, 1, 1, 1]
    let mask = build_mask_data(&tiles, [1, 1, 1, 1]);
    assert_eq!(mask[0][0], 127);
    assert_eq!(mask[120][0], 127);
    assert_eq!(mask[0][120], 127);
    assert_eq!(mask[120][120], 127);

    let (trn_a, mat_a) = make_synthetic_trn(b"FieldA", 6, 16, 16);
    let (trn_b, mat_b) = make_synthetic_trn(b"FieldB", 6, 17, 16);
    let mut soa_a = GroundChunkSoA::default();
    let mut soa_b = GroundChunkSoA::default();
    soa_a.load_trn_bytes(&trn_a, Some(&mat_a), false).unwrap();
    soa_b.load_trn_bytes(&trn_b, Some(&mat_b), false).unwrap();

    let mut scl_a = GroundChunkScalar::default();
    let mut scl_b = GroundChunkScalar::default();
    scl_a.load_trn_bytes(&trn_a, Some(&mat_a), false).unwrap();
    scl_b.load_trn_bytes(&trn_b, Some(&mat_b), false).unwrap();

    // Seam stitching across all 4 directions
    assert_eq!(soa_a.attach_neighbor(&mut soa_b), Some(AttachSide::Right));
    assert_eq!(soa_b.attach_neighbor(&mut soa_a), Some(AttachSide::Left));
    assert_eq!(scl_a.attach_neighbor(&mut scl_b), Some(AttachSide::Right));
    assert_eq!(scl_b.attach_neighbor(&mut scl_a), Some(AttachSide::Left));

    soa_b.set_pos(16, 17, false);
    scl_b.set_pos(16, 17, false);
    assert_eq!(soa_a.attach_neighbor(&mut soa_b), Some(AttachSide::Down));
    assert_eq!(soa_b.attach_neighbor(&mut soa_a), Some(AttachSide::Up));
    assert_eq!(scl_a.attach_neighbor(&mut scl_b), Some(AttachSide::Down));
    assert_eq!(scl_b.attach_neighbor(&mut scl_a), Some(AttachSide::Up));

    soa_b.set_pos(25, 25, false);
    assert_eq!(soa_a.attach_neighbor(&mut soa_b), None);
    scl_b.set_pos(25, 25, false);
    assert_eq!(scl_a.attach_neighbor(&mut scl_b), None);

    // Out-of-bounds spatial queries & corner (63, 63)
    let ox = soa_a.offset[0];
    let oy = soa_a.offset[1];
    assert_eq!(soa_a.get_height([ox - 10.0, oy]), -10000.0);
    assert_eq!(scl_a.get_height([ox - 10.0, oy]), -10000.0);
    assert_eq!(soa_a.get_mask([ox - 5.0, oy]), -10000);
    assert_eq!(scl_a.get_mask([ox - 5.0, oy]), -10000);
    assert_eq!(soa_a.get_color([ox - 5.0, oy]).r, 0.0);
    assert_eq!(scl_a.get_color([ox - 5.0, oy]).r, 0.0);
    assert_eq!(soa_a.get_tile_type([ox - 5.0, oy], false), 3);
    assert_eq!(scl_a.get_tile_type([ox - 5.0, oy], false), 3);
    let corner = [ox + 127.5, oy + 127.5];
    assert!((soa_a.get_height(corner) - scl_a.get_height(corner)).abs() < 1e-4);

    // Water helpers
    let seas = [
        Some(SeaRect {
            left: 10,
            top: 10,
            right: 30,
            bottom: 30,
            height: 5.0,
            wave_delta: 0.5,
        }),
        None,
    ];
    assert_eq!(is_in_water([15.0, 15.0], 2.0, &seas), Some(5.0));
    assert_eq!(is_in_water([15.0, 15.0], 6.0, &seas), None);
    assert_eq!(get_water_height([15.0, 15.0], &seas), Some(5.5));
    assert_eq!(get_water_height([90.0, 90.0], &seas), None);
}

proptest! {
    #[test]
    fn soa_and_scalar_ground_queries_match(
        rx in 0i32..1270,
        ry in 0i32..1270,
    ) {
        let (trn, mat) = make_synthetic_trn(b"PropField", 9, 16, 16);
        let mut soa = GroundChunkSoA::default();
        let mut scl = GroundChunkScalar::default();
        soa.load_trn_bytes(&trn, Some(&mat), false).unwrap();
        scl.load_trn_bytes(&trn, Some(&mat), false).unwrap();

        let pos = [soa.offset[0] + (rx as f32) * 0.1, soa.offset[1] + (ry as f32) * 0.1];
        prop_assert!((soa.get_height(pos) - scl.get_height(pos)).abs() < 1e-4);
        prop_assert_eq!(soa.get_mask(pos), scl.get_mask(pos));
        let ca = soa.get_color(pos);
        let cb = scl.get_color(pos);
        prop_assert!((ca.r - cb.r).abs() < 1e-5);
        prop_assert!((ca.g - cb.g).abs() < 1e-5);
        prop_assert!((ca.b - cb.b).abs() < 1e-5);
    }
}
