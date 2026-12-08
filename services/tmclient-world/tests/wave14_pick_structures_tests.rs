//! Wave 14 unit, bug-regression, and `proptest` property tests for `ground_pick_batch`.

use proptest::prelude::*;
use tmclient_world::{
    FileTileInfo, GroundPickInput, SCENE_TYPE_DEMO, SCENE_TYPE_FIELD, TileVisWindowInput, clamp_pick_tile_window,
    compute_ground_quake_offset_y, compute_minimap_atlas_slot, compute_minimap_uv_window, compute_tile_lod_ticks,
    compute_tile_vis_window, intersect_tri_barycentric, lerp_voodoo_tile_color, pick_ground_ray_scalar,
    pick_ground_ray_soa,
};

#[test]
fn bug1_regression_pick_window_clamps_64_and_uses_2x_mask_coordinates() {
    let [min_x, min_y, max_x, max_y] = clamp_pick_tile_window(104, 104);
    assert_eq!((min_x, min_y, max_x, max_y), (40, 40, 63, 63));
    for j in min_y..max_y {
        for k in min_x..max_x {
            assert!(k + ((j + 1) << 6) + 1 < 4096);
        }
    }

    let mut tiles = Box::new([FileTileInfo::default(); 4096]);
    let mut heights = Box::new([0.0_f32; 4096]);
    for (idx, (tile, h)) in tiles.iter_mut().zip(heights.iter_mut()).enumerate() {
        let (x, y) = (idx & 63, idx >> 6);
        if (61..=63).contains(&x) && (61..=63).contains(&y) {
            tile.c_height = 50;
            *h = 5.0;
        }
    }
    let mut mask = Box::new([[127_i8; 128]; 128]);
    mask[62][62] = -120;
    mask[124][124] = 50;

    let inp = GroundPickInput {
        ray_orig: [125.2, 20.0, 125.2],
        ray_dir: [0.0, -1.0, 0.0],
        cam_focus_xz: [104.0, 104.0],
        offset_xy: [0.0, 0.0],
        vertical_angle: 0.1,
        sight_length: 12.0,
        auto_run: false,
        prev_pick_pos: [0.0, -10000.0, 0.0],
    };
    let (hit_s, ok_s) = pick_ground_ray_scalar(&inp, &tiles, &mask);
    let (hit_v, ok_v) = pick_ground_ray_soa(&inp, &heights, &mask);
    assert!(ok_s && ok_v && hit_s == hit_v);
    assert!((hit_s[0] - 125.2).abs() < 1e-4 && (hit_s[1] - 5.0).abs() < 1e-4);

    let inp_tri2 = GroundPickInput {
        ray_orig: [125.7, 20.0, 125.7],
        ..inp
    };
    assert_eq!(
        pick_ground_ray_scalar(&inp_tri2, &tiles, &mask),
        pick_ground_ray_soa(&inp_tri2, &heights, &mask)
    );
    assert_eq!(
        pick_ground_ray_soa(
            &GroundPickInput {
                ray_dir: [0.0; 3],
                ..inp
            },
            &heights,
            &mask
        ),
        (inp.prev_pick_pos, false)
    );
    let miss = GroundPickInput {
        ray_dir: [0.0, 1.0, 0.0],
        ray_orig: [125.2, 50.0, 125.2],
        ..inp
    };
    assert_eq!(
        pick_ground_ray_soa(&miss, &heights, &mask),
        ([0.0, -10000.0, 0.0], false)
    );
    assert_eq!(
        pick_ground_ray_soa(&GroundPickInput { auto_run: true, ..miss }, &heights, &mask),
        (inp.prev_pick_pos, false)
    );
    let horiz = GroundPickInput {
        ray_orig: [125.2, 5.0, 120.0],
        ray_dir: [0.0, 0.0, 1.0],
        ..inp
    };
    assert_eq!(
        pick_ground_ray_scalar(&horiz, &tiles, &mask),
        pick_ground_ray_soa(&horiz, &heights, &mask)
    );
}

#[test]
fn tile_vis_window_lod_quake_voodoo_and_minimap_coverage() {
    for (dng, scene, va, cx, cz) in [
        (-1, SCENE_TYPE_DEMO, 1.2, 50.0, 50.0),
        (-1, SCENE_TYPE_FIELD, 1.5, 50.0, 50.0),
        (0, SCENE_TYPE_FIELD, -0.5, 28.0 * 128.0 + 10.0, 22.0 * 128.0 + 10.0),
        (2, SCENE_TYPE_FIELD, -0.65, 28.0 * 128.0 + 10.0, 22.0 * 128.0 + 10.0),
        (3, SCENE_TYPE_FIELD, -0.67, 28.0 * 128.0 + 10.0, 22.0 * 128.0 + 10.0),
        (4, SCENE_TYPE_FIELD, -0.8, 28.0 * 128.0 + 10.0, 22.0 * 128.0 + 10.0),
        (1, SCENE_TYPE_FIELD, -0.55, 200.0, 200.0),
    ] {
        let w = compute_tile_vis_window(&TileVisWindowInput {
            cam_pos_xz: [cx, cz],
            offset_xy: [0.0, 0.0],
            vertical_angle: va,
            horizon_angle: 0.4,
            sight_length: 12.0,
            dungeon: dng,
            scene_type: scene,
        });
        assert!(w.max_x <= 64 && w.max_y <= 64 && w.quad_max_x <= 63 && w.quad_max_y <= 63);
    }

    assert!(compute_tile_lod_ticks(64, 0, 10, 10).is_none());
    let ([tx, ty], corners) = compute_tile_lod_ticks(63, 63, 11, 11).unwrap();
    assert_eq!((tx, ty), (2, 2));
    assert!(corners.iter().all(|&c| c <= 4095));
    assert!(compute_tile_lod_ticks(63, 10, 10, 10).is_some());
    assert!(compute_tile_lod_ticks(30, 10, 10, 10).is_none());
    assert!(compute_tile_lod_ticks(30, 11, 11, 11).is_none());

    assert_eq!(compute_ground_quake_offset_y(1.0, 2.0, [0.0, 0.0], 2.0, 0, 500), 0.0);
    assert!(compute_ground_quake_offset_y(1.0, 2.0, [5.0, 5.0], 2.0, 1000, 1500).abs() <= 8.0);
    assert_ne!(lerp_voodoo_tile_color(0x0080_4020, [1.0, 0.5, 0.25]), 0);
    assert_eq!(
        compute_minimap_uv_window([192.0, 192.0], [128.0, 128.0], [256, 256], 0.6).width,
        38
    );
    assert_eq!(
        compute_minimap_uv_window([0.0, 0.0], [0.0, 0.0], [1024, 1024], 1.0).width,
        256
    );
    assert_eq!(compute_minimap_atlas_slot([10, 20], 0, 2), ([9, 21], [0, 0]));
    assert!(intersect_tri_barycentric([0.0; 3], [0.0; 3], [0.0; 3], [0.0, 5.0, 0.0], [0.0, -1.0, 0.0]).is_none());
}

proptest! {
    #[test]
    fn prop_pick_window_and_lod_indices_never_exceed_4095(
        cx in -10_000_i32..10_000,
        cy in -10_000_i32..10_000,
        nx in 0_usize..64,
        ny in 0_usize..64,
    ) {
        let [x0, y0, x1, y1] = clamp_pick_tile_window(cx, cy);
        prop_assert!(x0 <= x1 && x1 <= 63 && y0 <= y1 && y1 <= 63);
        if x0 < x1 && y0 < y1 {
            prop_assert!((x1 - 1) + (((y1 - 1) + 1) << 6) + 1 < 4096);
        }
        if let Some((_, corners)) = compute_tile_lod_ticks(nx, ny, cx, cy) {
            for c in corners {
                prop_assert!(c <= 4095);
            }
        }
    }

    #[test]
    fn prop_pick_ray_soa_matches_scalar_bit_for_bit(
        fx in 4.0_f32..124.0,
        fz in 4.0_f32..124.0,
        dx in -10.0_f32..10.0,
        dz in -10.0_f32..10.0,
        va in -0.9_f32..0.4,
    ) {
        let mut tiles = Box::new([FileTileInfo::default(); 4096]);
        let mut heights = Box::new([0.0_f32; 4096]);
        let mut mask = Box::new([[0_i8; 128]; 128]);
        for (idx, (tile, h_out)) in tiles.iter_mut().zip(heights.iter_mut()).enumerate() {
            let (x, y) = (idx & 63, idx >> 6);
            let h = (((x * 5 + y * 7) % 45) as i8) - 12;
            tile.c_height = h;
            *h_out = f32::from(h) * 0.1;
        }
        for (y, row) in mask.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = tiles[(x >> 1) + ((y >> 1) << 6)].c_height;
            }
        }
        let inp = GroundPickInput {
            ray_orig: [fx - dx, 30.0, fz - dz],
            ray_dir: [dx, -28.0, dz],
            cam_focus_xz: [fx, fz],
            offset_xy: [0.0, 0.0],
            vertical_angle: va,
            sight_length: 14.0,
            auto_run: false,
            prev_pick_pos: [0.0, -10000.0, 0.0],
        };
        prop_assert_eq!(pick_ground_ray_scalar(&inp, &tiles, &mask), pick_ground_ray_soa(&inp, &heights, &mask));
    }
}
