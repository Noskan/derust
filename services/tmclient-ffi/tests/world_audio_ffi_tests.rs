//! Integration tests for `world_audio_ffi` verifying `#[repr(C)]` struct sizes against
//! `client/src/world/tmclient_world_audio_ffi.h`, null/OOB safety guards, and end-to-end FFI
//! roundtrips across terrain ray-picking, world structures, RIFF/WAVE, and BGM `.bon` codecs.

use core::mem::size_of;
use std::ffi::{CStr, CString};
use std::ptr;

use tmclient_assets::bgm_codec::encode_bgm_bon_in_place;
use tmclient_ffi::world_audio_ffi::{
    TmGateProfileC, TmGateStepOutC, TmGroundPickInputC, TmHouseWaterfallOutC, TmMinimapRectC, TmTileVisWindowC,
    TmTreeFrameOutC, TmWavHeaderC, tmclient_audio_bgm_decode_bon, tmclient_audio_bgm_resolve_bon_path,
    tmclient_audio_bgm_select_channel, tmclient_audio_clamp_volume, tmclient_audio_is_any_playing,
    tmclient_audio_parse_sound_list, tmclient_audio_select_channel_lru, tmclient_audio_wav_fill_pcm,
    tmclient_audio_wav_scan, tmclient_world_gate_hit_ray, tmclient_world_gate_resolve_profile,
    tmclient_world_gate_step, tmclient_world_gate_transition, tmclient_world_ground_clamp_pick_window,
    tmclient_world_ground_lod_ticks, tmclient_world_ground_minimap_rect, tmclient_world_ground_minimap_slot,
    tmclient_world_ground_pick_ray, tmclient_world_ground_pick_tile_2m, tmclient_world_ground_quake_y,
    tmclient_world_ground_vis_window, tmclient_world_ground_voodoo_color, tmclient_world_house_roof_fade,
    tmclient_world_house_water_index, tmclient_world_house_waterfall_step, tmclient_world_house_wheel_offsets,
    tmclient_world_house_windmill_angle, tmclient_world_ship_move_to, tmclient_world_sun_evaluate,
    tmclient_world_tree_evaluate_frame, tmclient_world_tree_resolve_look, tmclient_world_tree_war_clan_swap,
};

#[test]
fn c_abi_struct_sizes_match_cpp_static_asserts() {
    assert_eq!(size_of::<TmTileVisWindowC>(), 32);
    assert_eq!(size_of::<TmMinimapRectC>(), 16);
    assert_eq!(size_of::<TmGroundPickInputC>(), 64);
    assert_eq!(size_of::<TmHouseWaterfallOutC>(), 40);
    assert_eq!(size_of::<TmGateProfileC>(), 40);
    assert_eq!(size_of::<TmGateStepOutC>(), 28);
    assert_eq!(size_of::<TmTreeFrameOutC>(), 40);
    assert_eq!(size_of::<TmWavHeaderC>(), 28);
}

#[test]
fn ground_vis_lod_minimap_and_safe_ray_pick_ffi_roundtrips() {
    assert_eq!(
        unsafe { tmclient_world_ground_vis_window(64.0, 64.0, 0.0, 0.0, -0.5, 0.0, 14.0, 0, 0x7530, ptr::null_mut()) },
        0
    );
    let mut win = TmTileVisWindowC::default();
    assert_eq!(
        unsafe { tmclient_world_ground_vis_window(64.0, 64.0, 0.0, 0.0, -0.5, 0.0, 14.0, 0, 0x7530, &mut win) },
        1
    );
    assert!(win.quad_max_x <= 63 && win.quad_max_y <= 63);

    let (mut ticks, mut corners) = ([0_i32; 2], [0_i32; 4]);
    assert_eq!(
        unsafe { tmclient_world_ground_lod_ticks(-1, 0, 10, 10, ticks.as_mut_ptr(), corners.as_mut_ptr()) },
        0
    );
    assert_eq!(
        unsafe { tmclient_world_ground_lod_ticks(63, 63, 11, 11, ticks.as_mut_ptr(), corners.as_mut_ptr()) },
        1
    );
    assert!(corners.iter().all(|&c| (0..=4095).contains(&c)));
    assert_eq!(tmclient_world_ground_quake_y(1.0, 2.0, 0.0, 0.0, 2.0, 0, 100), 0.0);
    assert_ne!(tmclient_world_ground_voodoo_color(0x0080_4020, 1.0, 0.8, 0.6), 0);

    let mut rect = TmMinimapRectC::default();
    assert_eq!(
        unsafe { tmclient_world_ground_minimap_rect(64.0, 64.0, 0.0, 0.0, 256, 256, 0.6, ptr::null_mut()) },
        0
    );
    assert_eq!(
        unsafe { tmclient_world_ground_minimap_rect(64.0, 64.0, 0.0, 0.0, 256, 256, 0.6, &mut rect) },
        1
    );
    assert_eq!((rect.width, rect.height), (38, 38));

    let (mut mxy, mut pxy) = ([0_i32; 2], [0_i32; 2]);
    assert_eq!(
        unsafe { tmclient_world_ground_minimap_slot(5, 8, 1, 1, mxy.as_mut_ptr(), pxy.as_mut_ptr()) },
        1
    );
    assert_eq!((mxy, pxy), ([5, 8], [128, 128]));

    let mut b4 = [0_i32; 4];
    assert_eq!(
        unsafe { tmclient_world_ground_clamp_pick_window(104, 104, b4.as_mut_ptr()) },
        1
    );
    assert_eq!((b4[2], b4[3]), (63, 63));

    let mut tiles = vec![0_u8; 4096 * 12];
    for chunk in tiles.as_chunks_mut::<12>().0 {
        chunk[0] = 30;
    }
    let mask = vec![30_i8; 128 * 128];
    let pinp = TmGroundPickInputC {
        ray_orig: [20.5, 25.0, 20.5],
        ray_dir: [0.0, -1.0, 0.0],
        cam_focus_xz: [20.0, 20.0],
        offset_xy: [0.0, 0.0],
        vertical_angle: -0.4,
        sight_length: 12.0,
        auto_run: 0,
        prev_pick_pos: [0.0, -10000.0, 0.0],
    };
    let mut hit = [0.0_f32; 3];
    assert_eq!(
        unsafe { tmclient_world_ground_pick_ray(ptr::null(), tiles.as_ptr(), mask.as_ptr(), hit.as_mut_ptr()) },
        0
    );
    assert_eq!(
        unsafe { tmclient_world_ground_pick_ray(&pinp, tiles.as_ptr(), mask.as_ptr(), hit.as_mut_ptr()) },
        1
    );
    assert!((hit[1] - 3.0).abs() < 1e-4);

    let (mut qv, ro1, ro2, rd) = (
        [0.0_f32; 12],
        [124.5_f32, 20.0, 124.5],
        [125.5_f32, 20.0, 125.5],
        [0.0_f32, -1.0, 0.0],
    );
    assert_eq!(
        unsafe {
            tmclient_world_ground_pick_tile_2m(
                63,
                62,
                0.0,
                0.0,
                tiles.as_ptr(),
                mask.as_ptr(),
                ro1.as_ptr(),
                rd.as_ptr(),
                qv.as_mut_ptr(),
                hit.as_mut_ptr(),
            )
        },
        0
    );
    assert_eq!(
        unsafe {
            tmclient_world_ground_pick_tile_2m(
                62,
                62,
                0.0,
                0.0,
                tiles.as_ptr(),
                mask.as_ptr(),
                ro1.as_ptr(),
                rd.as_ptr(),
                qv.as_mut_ptr(),
                hit.as_mut_ptr(),
            )
        },
        1
    );
    assert_eq!(
        unsafe {
            tmclient_world_ground_pick_tile_2m(
                62,
                62,
                0.0,
                0.0,
                tiles.as_ptr(),
                mask.as_ptr(),
                ro2.as_ptr(),
                rd.as_ptr(),
                qv.as_mut_ptr(),
                hit.as_mut_ptr(),
            )
        },
        2
    );
}

#[test]
fn structures_and_audio_bgm_ffi_null_guards_and_bug_regressions() {
    assert_eq!(tmclient_world_house_water_index(1526), 1527);
    let (mut p1, mut p2) = ([0.0_f32; 2], [0.0_f32; 2]);
    assert_eq!(
        unsafe { tmclient_world_house_wheel_offsets(0.5, p1.as_mut_ptr(), p2.as_mut_ptr()) },
        1
    );
    let mut dblend = 0_u32;
    assert_eq!(
        unsafe { tmclient_world_house_roof_fade(0, 0, [10.0_f32, 10.0, 12.0, 11.0].as_ptr(), &mut dblend) },
        2
    );
    assert_eq!(dblend, 9);
    assert!(tmclient_world_house_windmill_angle(5000) > 1.5);

    let mut lp = 0_u32;
    let mut wf = TmHouseWaterfallOutC::default();
    let meta5 = [3_i32, 2005, 1, 9, 28];
    let fl7 = [10.0_f32, 10.0, 0.0, 10.0, 10.0, 10.0, 10.0];
    assert_eq!(
        unsafe { tmclient_world_house_waterfall_step(meta5.as_ptr(), 500, fl7.as_ptr(), &mut lp, &mut wf) },
        1
    );
    assert_eq!((wf.play_sound_id, lp), (6, 500));

    let mut gp = TmGateProfileC::default();
    assert_eq!(unsafe { tmclient_world_gate_resolve_profile(6500, 121, &mut gp) }, 0);
    assert_eq!(unsafe { tmclient_world_gate_resolve_profile(100, 141, &mut gp) }, 1);
    let (mut gst, mut glt) = (2_i32, 0_u32);
    assert_eq!(
        unsafe { tmclient_world_gate_transition(4, 141, 250, &mut gst, &mut glt) },
        1
    );
    let mut gstep = TmGateStepOutC::default();
    assert_eq!(
        unsafe {
            tmclient_world_gate_step(
                [4_i32, 100, 0, 1].as_ptr(),
                [250_u32, 750].as_ptr(),
                [10.0_f32, 10.0, 0.0, 12.0, 12.0].as_ptr(),
                &mut gstep,
            )
        },
        1
    );
    assert!(gstep.open_angle > 0.7 && gstep.needs_mask_stamp == 1);
    assert_eq!(
        unsafe {
            tmclient_world_gate_hit_ray(
                &gp,
                3,
                [10.0_f32, 0.0, 10.0].as_ptr(),
                0.0,
                [10.0_f32, 1.0, 5.0].as_ptr(),
                [0.0_f32, 0.0, 1.0].as_ptr(),
            )
        },
        1
    );

    let (mut m0, mut s0) = (0_u16, 0_u16);
    assert_eq!(
        unsafe { tmclient_world_tree_resolve_look(342, 0, &mut m0, &mut s0) },
        68
    );
    assert_eq!(tmclient_world_tree_war_clan_swap(1, 354, 7), 378);
    let mut tf = TmTreeFrameOutC::default();
    assert_eq!(
        unsafe {
            tmclient_world_tree_evaluate_frame(
                [365_u32, 78, 32, 8, 1050, 1000].as_ptr(),
                [0.5_f32; 9].as_ptr(),
                &mut tf,
            )
        },
        1
    );
    assert_eq!(tf.spawn_leaf, 0);

    let (mut ca, mut ma) = (3.0_f32, 0.0_f32);
    assert_eq!(
        unsafe { tmclient_world_ship_move_to(0.0, 0.0, -1.0, -1.0, &mut ca, &mut ma) },
        1
    );
    let (mut ivp, mut sdir, mut squads) = (0_i32, [0.0_f32; 3], [0.0_f32; 48]);
    assert_eq!(
        unsafe {
            tmclient_world_sun_evaluate(
                [0_i32, 0, 800, 600].as_ptr(),
                [400.0_f32, 300.0, 0.4, 1.0, 0.9].as_ptr(),
                &mut ivp,
                sdir.as_mut_ptr(),
                squads.as_mut_ptr(),
            )
        },
        1
    );
    assert_eq!(ivp, 1);

    // WAV, LRU, SoundList & BGM .bon FFI
    let wav = b"RIFF\x28\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x22\x56\x00\x00\x22\x56\x00\x00\x01\x00\x08\x00data\x04\x00\x00\x00\x0B\x16\x21\x2C";
    let mut wh = TmWavHeaderC::default();
    assert_eq!(
        unsafe { tmclient_audio_wav_scan(ptr::null(), 44, &mut wh, ptr::null_mut(), 0) },
        0
    );
    assert_eq!(
        unsafe { tmclient_audio_wav_scan(wav.as_ptr(), wav.len(), &mut wh, ptr::null_mut(), 0) },
        1
    );
    let mut pcm = [0_u8; 6];
    assert_eq!(
        unsafe { tmclient_audio_wav_fill_pcm(wav.as_ptr(), wav.len(), 44, 4, 8, pcm.as_mut_ptr(), 6, 0) },
        4
    );
    assert_eq!(pcm, [11, 22, 33, 44, 0x80, 0x80]);

    assert_eq!(tmclient_audio_clamp_volume(-99_999), -10_000);
    assert_eq!(unsafe { tmclient_audio_is_any_playing([0_u32, 2, 1].as_ptr(), 3) }, 1);
    assert_eq!(
        unsafe { tmclient_audio_select_channel_lru([1_u32, 1, 1].as_ptr(), [80_u64, 15, 40].as_ptr(), 3) },
        1
    );

    let sl = b"6 sound\\waterfall.wav 4\n";
    let (mut spaths, mut schans) = (vec![0_u8; 512 * 256], vec![1_i32; 512]);
    assert_eq!(
        unsafe { tmclient_audio_parse_sound_list(sl.as_ptr(), sl.len(), spaths.as_mut_ptr(), schans.as_mut_ptr()) },
        1
    );
    assert_eq!(schans[6], 4);

    let c_in = CString::new("music\\track_%s_13.mp3").unwrap();
    let mut bon_out = [0_u8; 64];
    assert_eq!(
        unsafe { tmclient_audio_bgm_resolve_bon_path(c_in.as_ptr(), bon_out.as_mut_ptr(), 64) },
        1
    );
    assert_eq!(
        unsafe { CStr::from_ptr(bon_out.as_ptr().cast()) }.to_str().unwrap(),
        "music\\track_%s_13.bon"
    );

    let mut bgm = b"WYD-BGM-BON-CODEC-TEST".to_vec();
    encode_bgm_bon_in_place(&mut bgm);
    assert_eq!(unsafe { tmclient_audio_bgm_decode_bon(bgm.as_mut_ptr(), bgm.len()) }, 1);
    assert_eq!(&bgm, b"WYD-BGM-BON-CODEC-TEST");

    let mut cur_ch = 4_i32;
    assert_eq!(unsafe { tmclient_audio_bgm_select_channel(0, 5, &mut cur_ch) }, 4);
    assert_eq!(cur_ch, 1);
}
