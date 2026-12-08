//! Integration tests for `world_env_ffi` verifying `#[repr(C)]` struct sizes, null-pointer/capacity
//! guards, and end-to-end FFI roundtrips across `Field*.dat`, `TMSky`, `TMSea`, `TMRain`, and `TMSnow`.

use core::mem::size_of;
use std::ptr;

use tmclient_ffi::world_env_ffi::{
    TmFieldObjectRecordC, TmRainSplashC, TmRainStepParamsC, TmSkyFrameInputC, TmSkyFrameOutputC,
    TmSkyWeatherTransitionC, TmSnowStepParamsC, tmclient_world_blend_lamp_color, tmclient_world_parse_field_objects,
    tmclient_world_rain_eval_visibility, tmclient_world_rain_init, tmclient_world_rain_splash_y,
    tmclient_world_rain_step, tmclient_world_sea_init_mesh, tmclient_world_sea_is_fog_zone,
    tmclient_world_sea_step_vertices, tmclient_world_sea_wave_height, tmclient_world_sky_evaluate_frame,
    tmclient_world_sky_set_weather, tmclient_world_sky_star_dome_y, tmclient_world_snow_init,
    tmclient_world_snow_prepare_render, tmclient_world_snow_step, tmclient_world_verify_object_checksum,
};
use tmclient_world::{ATTR_MAP_BYTES, SCENE_TYPE_FIELD, SeaVertexAoS};

#[test]
fn c_abi_struct_sizes_match_cpp_header_static_asserts() {
    assert_eq!(size_of::<TmFieldObjectRecordC>(), 60);
    assert_eq!(size_of::<TmSkyWeatherTransitionC>(), 20);
    assert_eq!(size_of::<TmSkyFrameInputC>(), 112);
    assert_eq!(size_of::<TmSkyFrameOutputC>(), 96);
    assert_eq!(size_of::<SeaVertexAoS>(), 32);
    assert_eq!(size_of::<TmRainSplashC>(), 8);
    assert_eq!(size_of::<TmRainStepParamsC>(), 24);
    assert_eq!(size_of::<TmSnowStepParamsC>(), 24);
}

#[test]
fn field_objects_ffi_null_guards_28_byte_tail_and_checksum() {
    let mut out = [TmFieldObjectRecordC::default(); 4];
    let mut sum = -1_i32;

    // Null pointer guards
    assert_eq!(
        unsafe { tmclient_world_parse_field_objects(ptr::null(), 28, 0.0, 0.0, out.as_mut_ptr(), 4, &mut sum) },
        -1
    );
    assert_eq!(
        unsafe { tmclient_world_parse_field_objects([0u8; 28].as_ptr(), 28, 0.0, 0.0, ptr::null_mut(), 4, &mut sum) },
        -1
    );
    assert_eq!(
        unsafe { tmclient_world_parse_field_objects(ptr::null(), 0, 0.0, 0.0, out.as_mut_ptr(), 4, &mut sum) },
        0
    );
    assert_eq!(sum, 0);

    // 36-byte lamp (501) + 28-byte house (273) tail record (64 bytes total, no OOB read)
    let mut raw = Vec::with_capacity(64);
    raw.extend_from_slice(&501_u32.to_le_bytes());
    for f in [10.0_f32, 20.0, 3.0, 0.5] {
        raw.extend_from_slice(&f.to_le_bytes());
    }
    raw.extend_from_slice(&2_i32.to_le_bytes());
    raw.extend_from_slice(&4_i32.to_le_bytes());
    raw.extend_from_slice(&1.75_f32.to_le_bytes());
    raw.extend_from_slice(&2.25_f32.to_le_bytes());

    raw.extend_from_slice(&273_u32.to_le_bytes());
    for f in [30.0_f32, 40.0, 5.0, 1.0] {
        raw.extend_from_slice(&f.to_le_bytes());
    }
    raw.extend_from_slice(&1_i32.to_le_bytes());
    raw.extend_from_slice(&6_i32.to_le_bytes());

    let cnt = unsafe {
        tmclient_world_parse_field_objects(raw.as_ptr(), raw.len(), 128.0, 256.0, out.as_mut_ptr(), 4, &mut sum)
    };
    assert_eq!(cnt, 2);
    assert_eq!((out[0].scale_h, out[0].scale_v), (1.75, 2.25));
    assert_eq!((out[1].scale_h, out[1].scale_v, out[1].house_type), (1.0, 1.0, 2));

    let mut cdata = [0_i32; 64 * 32];
    cdata[(32 + 2) * 32 + 1] = sum + 2;
    let mut comp = 0_i32;
    assert_eq!(
        unsafe { tmclient_world_verify_object_checksum(ptr::null(), 1, 2, sum, &mut comp) },
        -1
    );
    assert_eq!(comp, sum + 2);
    assert_eq!(
        unsafe { tmclient_world_verify_object_checksum(cdata.as_ptr(), 1, 2, sum, &mut comp) },
        1
    );
    assert_eq!(
        unsafe { tmclient_world_verify_object_checksum(cdata.as_ptr(), 1, 2, sum + 1, ptr::null_mut()) },
        0
    );

    let (mut gcol, mut scol) = (0_u32, 0_u32);
    assert_eq!(
        unsafe { tmclient_world_blend_lamp_color(501, 0.5, 0.5, 0.5, 0.5, ptr::null_mut(), &mut scol) },
        0
    );
    assert_eq!(
        unsafe { tmclient_world_blend_lamp_color(501, 0.5, 0.5, 0.5, 0.5, &mut gcol, &mut scol) },
        1
    );
    assert_eq!(scol, 0x3333_1100);
}

#[test]
fn sky_sea_rain_and_snow_ffi_roundtrips_and_null_guards() {
    assert!((tmclient_world_sky_star_dome_y(0.0, 0.0) - 0.5).abs() < 1e-6);
    assert_eq!(
        unsafe { tmclient_world_sky_set_weather(0, 0, 67, 0, 1, 100, ptr::null_mut()) },
        0
    );
    let mut trans = TmSkyWeatherTransitionC::default();
    assert_eq!(
        unsafe { tmclient_world_sky_set_weather(0, 0, 67, 0, 13, 500, &mut trans) },
        1
    );
    assert_eq!((trans.state, trans.tex_index, trans.mesh_tex0), (13, 70, 67));

    assert_eq!(
        unsafe { tmclient_world_sky_evaluate_frame(ptr::null(), ptr::null_mut()) },
        0
    );
    let inp = TmSkyFrameInputC {
        state: 13,
        tex_index: 70,
        mesh_tex0: 67,
        mesh_tex1: 1,
        scale: 0.5,
        start_time: 500,
        change_time: 2000,
        server_time: 1500,
        scene_type: SCENE_TYPE_FIELD,
        ..TmSkyFrameInputC::default()
    };
    let mut fout = TmSkyFrameOutputC::default();
    assert_eq!(unsafe { tmclient_world_sky_evaluate_frame(&inp, &mut fout) }, 1);
    assert_eq!(fout.has_moon0_color, 1);
    assert_eq!(fout.step_night_billboards, 1);

    // Sea FFI
    assert_eq!(
        tmclient_world_sea_is_fog_zone(28.0 * 128.0 + 4.0, 22.0 * 128.0 + 4.0),
        1
    );
    assert!(tmclient_world_sea_wave_height(0, 0, 20, 20, 5.0, 5.0, 1000) > -1.0);
    let mut verts = [SeaVertexAoS::default(); 9];
    let mut idxs = [0_u16; 24];
    assert_eq!(
        unsafe { tmclient_world_sea_init_mesh(2, 2, ptr::null_mut(), 9, idxs.as_mut_ptr(), 24) },
        0
    );
    assert_eq!(
        unsafe { tmclient_world_sea_init_mesh(2, 2, verts.as_mut_ptr(), 9, idxs.as_mut_ptr(), 24) },
        1
    );
    assert_eq!(
        unsafe { tmclient_world_sea_step_vertices(2, 2, 200.0, 200.0, 0, 1500, verts.as_mut_ptr(), 9) },
        9
    );

    // Rain FFI
    let rands = vec![10_u32; 800];
    let mut rpos = [0.0_f32; 150];
    let mut rspd = [0.0_f32; 50];
    assert_eq!(
        unsafe { tmclient_world_rain_init(ptr::null_mut(), rspd.as_mut_ptr(), rands.as_ptr()) },
        0
    );
    assert_eq!(
        unsafe { tmclient_world_rain_init(rpos.as_mut_ptr(), rspd.as_mut_ptr(), rands.as_ptr()) },
        1
    );
    let rparams = TmRainStepParamsC {
        server_time: 1000,
        old_server_time: 0,
        cam_x: 100.0,
        cam_y: 100.0,
        cam_height: 20.0,
        has_focused_obj: 1,
    };
    let attr = vec![0_u8; ATTR_MAP_BYTES];
    let mut splashes = [TmRainSplashC::default(); 50];
    let sc = unsafe {
        tmclient_world_rain_step(
            rpos.as_mut_ptr(),
            rspd.as_ptr(),
            &rparams,
            attr.as_ptr(),
            rands.as_ptr(),
            200,
            splashes.as_mut_ptr(),
            50,
        )
    };
    assert_eq!(sc, 50);
    assert!(tmclient_world_rain_splash_y(10, 1, 5.0) > 0.5);
    let mut rvis = [0_u8; 50];
    assert_eq!(
        unsafe { tmclient_world_rain_eval_visibility(rpos.as_ptr(), 100.0, 100.0, attr.as_ptr(), rvis.as_mut_ptr()) },
        1
    );
    assert!(rvis.iter().all(|&v| v == 1));

    // Snow FFI
    let mut spos = [0.0_f32; 600];
    let mut sspd = [0.0_f32; 200];
    assert_eq!(
        unsafe { tmclient_world_snow_init(spos.as_mut_ptr(), sspd.as_mut_ptr(), rands.as_ptr()) },
        1
    );
    let sparams = TmSnowStepParamsC {
        server_time: 500,
        old_server_time: 0,
        cam_x: 50.0,
        cam_y: 50.0,
        cam_height: 20.0,
        can_respawn: 1,
    };
    assert_eq!(
        unsafe { tmclient_world_snow_step(spos.as_mut_ptr(), sspd.as_ptr(), &sparams, rands.as_ptr(), 600) },
        600
    );
    let mut svis = [0_u8; 200];
    let mut sdiff = [0_u32; 200];
    assert_eq!(
        unsafe {
            tmclient_world_snow_prepare_render(
                spos.as_ptr(),
                20.0,
                attr.as_ptr(),
                svis.as_mut_ptr(),
                sdiff.as_mut_ptr(),
            )
        },
        1
    );
    assert!(svis.iter().all(|&v| v == 1));
}
