//! Wave 8 Frente A (`field_objects`) unit, `proptest`, latent-bug regression, and real
//! WYD Global `data/global/Env/Field*.dat` + `cdata.bin` integration test suite.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

use proptest::prelude::*;
use tmclient_world::{
    BASE_OBJECT_RECORD_BYTES, ChecksumMatrix, EXT_OBJECT_RECORD_BYTES, FieldObjectError, FieldObjectSoA,
    blend_lamp_ground_color, compute_field_object_sum, compute_leaf_vattr_coords, compute_spatial_key,
    has_scale_extension, is_alpha_object, is_null_object, is_tree_object, parse_field_objects, parse_field_objects_soa,
    resolve_companion_effect_mesh, resolve_house_type, verify_field_object_checksum,
};

fn global_data_dir() -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent()?.parent()?;
    let dir = root.join("data").join("global");
    dir.join("cdata.bin").is_file().then_some(dir)
}

fn push_base_rec(buf: &mut Vec<u8>, typ: u32, xyha: [f32; 4], tex: i32, mask: i32) {
    buf.extend_from_slice(&typ.to_le_bytes());
    for f in xyha {
        buf.extend_from_slice(&f.to_le_bytes());
    }
    buf.extend_from_slice(&tex.to_le_bytes());
    buf.extend_from_slice(&mask.to_le_bytes());
}

#[test]
fn real_global_field_dat_corpus_and_cdata_checksums_match() {
    let Some(glob) = global_data_dir() else {
        return;
    };
    let cdata_bytes = fs::read(glob.join("cdata.bin")).expect("read data/global/cdata.bin");
    let orig_matrix = ChecksumMatrix::from_cdata_bytes(&cdata_bytes).expect("parse cdata.bin");
    let mut recalc_matrix = orig_matrix.clone();

    let env_dir = glob.join("Env");
    let mut entries: Vec<_> = fs::read_dir(&env_dir)
        .expect("read data/global/Env")
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("field") && n.ends_with(".dat") && n.len() == 13
        })
        .collect();
    entries.sort_by_key(|e| e.file_name());
    assert_eq!(entries.len(), 120, "expected all 120 WYD Global Field*.dat files");

    let mut matched_orig = 0_usize;
    let mut tail_28_count = 0_usize;
    let mut soa = FieldObjectSoA::default();

    for entry in &entries {
        let fname = entry.file_name().to_string_lossy().into_owned();
        let cx: i32 = fname[5..7].parse().expect("chunk X digits");
        let cy: i32 = fname[7..9].parse().expect("chunk Y digits");
        let raw = fs::read(entry.path()).expect("read Field*.dat");
        let off = [(cx as f32) * 128.0, (cy as f32) * 128.0];

        let parsed = parse_field_objects(&raw, off);
        parse_field_objects_soa(&raw, off, &mut soa);
        let fast_sum = compute_field_object_sum(&raw);

        assert_eq!(
            parsed.bytes_consumed,
            raw.len(),
            "{fname} must consume exact byte length"
        );
        assert_eq!(parsed.raw_checksum, fast_sum, "{fname} scalar vs zero-alloc checksum");
        assert_eq!(parsed.raw_checksum, soa.raw_checksum, "{fname} AoS vs SoA checksum");
        assert_eq!(
            parsed.records.len(),
            soa.obj_types.len(),
            "{fname} AoS vs SoA record count"
        );

        if let Some(last) = parsed.records.last()
            && !last.has_scale_ext
        {
            tail_28_count += 1;
            assert_eq!((last.scale_h, last.scale_v), (1.0, 1.0));
        }

        if verify_field_object_checksum(&orig_matrix, cx, cy, parsed.raw_checksum).is_ok() {
            matched_orig += 1;
        }
        recalc_matrix.entries[(cy as usize) + 32][cx as usize] = parsed.raw_checksum.wrapping_add(cx.wrapping_mul(cy));
        assert!(verify_field_object_checksum(&recalc_matrix, cx, cy, parsed.raw_checksum).is_ok());
    }

    // Matches tools/global_client_data.py:selftest (`stats["dat"] == [21, 99]`) and confirms 116 28-byte tails!
    assert_eq!(matched_orig, 99);
    assert_eq!(tail_28_count, 116);
}

#[test]
fn latent_bug_28_byte_tail_and_truncated_buffers_never_overread() {
    // Truncated 0..27 byte slices (where legacy C++ `pos < sz` cast to 36-byte ObjectFileItem* over-read up to 35B)
    for len in 0..BASE_OBJECT_RECORD_BYTES {
        let buf = vec![0xAB_u8; len];
        let parsed = parse_field_objects(&buf, [0.0, 0.0]);
        assert!(parsed.records.is_empty());
        assert_eq!(parsed.raw_checksum, 0);
        assert_eq!(compute_field_object_sum(&buf), 0);
    }

    // Exact 28-byte non-extended record followed by exact 36-byte extended record + 28-byte tail
    let mut stream = Vec::new();
    push_base_rec(&mut stream, 331, [12.75, 44.5, 5.25, 1.5], 3, 9);
    push_base_rec(&mut stream, 503, [64.0, 96.0, 8.0, 0.25], 1, 0);
    stream.extend_from_slice(&2.5_f32.to_le_bytes());
    stream.extend_from_slice(&3.5_f32.to_le_bytes());
    push_base_rec(&mut stream, 507, [10.0, 20.0, 1.0, 0.0], 0, 2); // 507 is NOT extended!
    assert_eq!(stream.len(), BASE_OBJECT_RECORD_BYTES * 2 + EXT_OBJECT_RECORD_BYTES);

    let parsed = parse_field_objects(&stream, [128.0, 256.0]);
    assert_eq!(parsed.records.len(), 3);
    assert!(!parsed.records[0].has_scale_ext);
    assert_eq!((parsed.records[0].scale_h, parsed.records[0].scale_v), (1.0, 1.0));
    assert!(parsed.records[1].has_scale_ext);
    assert_eq!((parsed.records[1].scale_h, parsed.records[1].scale_v), (2.5, 3.5));
    assert!(!parsed.records[2].has_scale_ext);
    assert_eq!((parsed.records[2].scale_h, parsed.records[2].scale_v), (1.0, 1.0));

    // Truncated extended record (28 base + only 4 bytes instead of 8): defaults to (1.0, 1.0) safely
    let mut trunc_ext = Vec::new();
    push_base_rec(&mut trunc_ext, 520, [4.0, 8.0, 2.0, 0.0], 0, 1);
    trunc_ext.extend_from_slice(&9.0_f32.to_le_bytes());
    let p_trunc = parse_field_objects(&trunc_ext, [0.0, 0.0]);
    assert_eq!(p_trunc.records.len(), 1);
    assert!(!p_trunc.records[0].has_scale_ext);
    assert_eq!((p_trunc.records[0].scale_h, p_trunc.records[0].scale_v), (1.0, 1.0));
    assert_eq!(p_trunc.bytes_consumed, trunc_ext.len());
}

#[test]
fn scale_extension_boundaries_classifiers_and_checksum_errors() {
    for t in [0, 2, 500, 507, 510, 519, 600, 2035] {
        assert!(!has_scale_extension(t), "type {t} must not have scale extension");
    }
    for t in [501, 505, 506, 511, 518, 520, 531, 532, 599] {
        assert!(has_scale_extension(t), "type {t} must have scale extension");
    }

    assert!(is_tree_object(331) && is_tree_object(378) && !is_tree_object(345));
    assert_eq!(resolve_house_type(252), Some(0));
    assert_eq!(resolve_house_type(474), Some(1));
    assert_eq!(resolve_house_type(273), Some(2));
    assert_eq!(resolve_house_type(292), Some(3));
    assert_eq!(resolve_house_type(607), Some(4));
    assert_eq!(resolve_house_type(610), Some(5));
    assert_eq!(resolve_house_type(614), Some(6));
    assert_eq!(resolve_house_type(1750), Some(7));
    assert_eq!(resolve_house_type(1739), Some(8));
    assert_eq!(resolve_house_type(1711), Some(9));
    assert_eq!(resolve_house_type(1855), Some(11));
    assert_eq!(resolve_house_type(999), None);

    assert!(is_alpha_object(0x74E) && is_alpha_object(1901) && is_alpha_object(0x790) && !is_alpha_object(100));
    assert!(is_null_object(657) && is_null_object(658) && !is_null_object(659));
    assert_eq!(resolve_companion_effect_mesh(1528), Some(1555));
    assert_eq!(resolve_companion_effect_mesh(1540), Some(1556));
    assert_eq!(resolve_companion_effect_mesh(1541), Some(1557));
    assert_eq!(resolve_companion_effect_mesh(1542), Some(1558));
    assert_eq!(resolve_companion_effect_mesh(1543), Some(1559));
    assert_eq!(resolve_companion_effect_mesh(1597), Some(1598));
    assert_eq!(resolve_companion_effect_mesh(1500), None);

    assert!(blend_lamp_ground_color(501, [0.5, 0.5, 0.5, 0.5]).is_some());
    assert_eq!(
        blend_lamp_ground_color(503, [0.25, 0.5, 0.75, 0.5]).unwrap().1,
        0x0001_1033
    );
    assert!(blend_lamp_ground_color(504, [0.5; 4]).is_none());

    // Negative local leaf coordinates wrap cleanly into 0..128 instead of negative C `%` OOB
    let (xs, ys) = compute_leaf_vattr_coords(-1.2, 127.8);
    assert_eq!(xs, [127, 0]);
    assert_eq!(ys, [127, 0]);
    let _ = compute_spatial_key(-64.0, -96.0);

    let mut mat = ChecksumMatrix::default();
    mat.entries[32 + 4][3] = 100 + 12;
    assert_eq!(verify_field_object_checksum(&mat, 3, 4, 100), Ok(112));
    let oob = verify_field_object_checksum(&mat, 32, -1, 100).unwrap_err();
    assert!(matches!(
        oob,
        FieldObjectError::ChunkCoordsOutOfBounds {
            chunk_x: 32,
            chunk_y: -1
        }
    ));
    assert!(oob.to_string().contains("32"));
    let bad = verify_field_object_checksum(&mat, 3, 4, 99).unwrap_err();
    assert!(matches!(
        bad,
        FieldObjectError::ChecksumMismatch {
            expected: 112,
            computed: 111,
            ..
        }
    ));
    assert!(bad.to_string().contains("112"));
}

proptest! {
    #[test]
    fn arbitrary_bytes_parse_safely_and_aos_matches_soa(
        raw in proptest::collection::vec(any::<u8>(), 0..600),
        ox in -2048.0f32..4096.0f32,
        oy in -2048.0f32..4096.0f32,
    ) {
        let parsed = parse_field_objects(&raw, [ox, oy]);
        let mut soa = FieldObjectSoA::default();
        parse_field_objects_soa(&raw, [ox, oy], &mut soa);
        let fast_sum = compute_field_object_sum(&raw);

        prop_assert_eq!(parsed.raw_checksum, fast_sum);
        prop_assert_eq!(parsed.raw_checksum, soa.raw_checksum);
        prop_assert_eq!(parsed.records.len(), soa.obj_types.len());
        for (rec, (&t, &key)) in parsed.records.iter().zip(soa.obj_types.iter().zip(&soa.spatial_keys)) {
            prop_assert_eq!(rec.obj_type, t);
            prop_assert_eq!(rec.spatial_key, key);
        }
    }
}
