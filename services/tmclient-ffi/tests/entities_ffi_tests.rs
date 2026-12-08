//! Integration tests verifying `entities_ffi` C ABI struct layouts (`size_of`),
//! null-pointer guards, latent bug fixes, and roundtrip execution.

use core::mem::size_of;
use core::ptr;

use tmclient_entities::motion_fsm::{MOTION_ATTACK02, MOTION_ATTACK05, MOTION_RUN};
use tmclient_entities::workload::build_synthetic_anisound_bytes;
use tmclient_ffi::entities_ffi::{
    TmAniFrameSoundInput, TmArrowStepInput, TmArrowStepOutput, TmMotionPostInput, TmMotionPostOutput,
    TmMotionRemapInput, TmMotionRemapOutput, tmclient_entities_arrow_lifetime_ms,
    tmclient_entities_arrow_type151_color, tmclient_entities_compute_race_scale, tmclient_entities_compute_walk_fps,
    tmclient_entities_lookup_frame_sound, tmclient_entities_parse_anisound_table, tmclient_entities_remap_motion,
    tmclient_entities_resolve_post_motion, tmclient_entities_step_arrow, tmclient_entities_step_arrows_batch,
};

#[test]
fn c_abi_struct_sizes_match_cpp_entities_header() {
    assert_eq!(size_of::<TmMotionRemapInput>(), 44);
    assert_eq!(size_of::<TmMotionRemapOutput>(), 32);
    assert_eq!(size_of::<TmMotionPostInput>(), 60);
    assert_eq!(size_of::<TmMotionPostOutput>(), 28);
    assert_eq!(size_of::<TmAniFrameSoundInput>(), 44);
    assert_eq!(size_of::<TmArrowStepInput>(), 48);
    assert_eq!(size_of::<TmArrowStepOutput>(), 72);
}

#[test]
fn null_pointer_and_invalid_input_guards_return_error_sentinels() {
    let mut rm_out = TmMotionRemapOutput::default();
    let rm_in = TmMotionRemapInput::default();
    assert_eq!(unsafe { tmclient_entities_remap_motion(ptr::null(), &mut rm_out) }, 0);
    assert_eq!(unsafe { tmclient_entities_remap_motion(&rm_in, ptr::null_mut()) }, 0);

    let bad_rm = TmMotionRemapInput {
        requested_motion: -1,
        ..TmMotionRemapInput::default()
    };
    assert_eq!(unsafe { tmclient_entities_remap_motion(&bad_rm, &mut rm_out) }, 0);

    let mut post_out = TmMotionPostOutput::default();
    let post_in = TmMotionPostInput::default();
    assert_eq!(
        unsafe { tmclient_entities_resolve_post_motion(ptr::null(), &mut post_out) },
        0
    );
    assert_eq!(
        unsafe { tmclient_entities_resolve_post_motion(&post_in, ptr::null_mut()) },
        0
    );

    assert_eq!(
        unsafe {
            tmclient_entities_parse_anisound_table(
                ptr::null(),
                16,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        },
        -1
    );
    assert_eq!(unsafe { tmclient_entities_lookup_frame_sound(ptr::null()) }, -1);
    assert_eq!(unsafe { tmclient_entities_arrow_type151_color(3, ptr::null_mut()) }, 0);

    let arrow_in = TmArrowStepInput::default();
    let mut arrow_out = TmArrowStepOutput::default();
    assert_eq!(unsafe { tmclient_entities_step_arrow(ptr::null(), &mut arrow_out) }, 0);
    assert_eq!(unsafe { tmclient_entities_step_arrow(&arrow_in, ptr::null_mut()) }, 0);
    assert_eq!(
        unsafe { tmclient_entities_step_arrows_batch(ptr::null(), &mut arrow_out, 4, 100) },
        0
    );
    assert_eq!(
        unsafe { tmclient_entities_step_arrows_batch(&arrow_in, &mut arrow_out, 0, 100) },
        0
    );
}

#[test]
fn motion_anisound_and_arrow_ffi_roundtrip() {
    let scale = unsafe { tmclient_entities_compute_race_scale(25, 1.0, 100) };
    assert!((scale - 1.3).abs() < 1e-6);
    assert_eq!(unsafe { tmclient_entities_compute_walk_fps(10.0, 1.0) }, 12);
    assert_eq!(unsafe { tmclient_entities_compute_walk_fps(80.0, 1.0) }, 1);

    // SkinMeshType 31 attack remap (fixes *(int*)eMotion += 3 crash)
    let rm_in = TmMotionRemapInput {
        requested_motion: MOTION_ATTACK02,
        requested_loop: 1,
        skin_mesh_type: 31,
        scale: 1.0,
        ..TmMotionRemapInput::default()
    };
    let mut rm_out = TmMotionRemapOutput::default();
    assert_eq!(unsafe { tmclient_entities_remap_motion(&rm_in, &mut rm_out) }, 1);
    assert_eq!(rm_out.resolved_motion, MOTION_ATTACK05);

    let post_in = TmMotionPostInput {
        resolved_motion: MOTION_RUN,
        max_speed: 7.0,
        scale: 1.0,
        mantua: 1,
        mount: 1,
        mount_skin_mesh_type: 20,
        is_human_branch: 1,
        ..TmMotionPostInput::default()
    };
    let mut post_out = TmMotionPostOutput::default();
    assert_eq!(
        unsafe { tmclient_entities_resolve_post_motion(&post_in, &mut post_out) },
        1
    );
    assert_eq!(
        (post_out.skin_fps, post_out.mount_fps, post_out.post_mantua_anim),
        (10, 20, 3)
    );

    // AniSound4.txt FFI parser + frame sound lookup
    let raw = build_synthetic_anisound_bytes();
    let mut mob_spd = vec![0_u32; 60 * 56];
    let mut mob_ani = vec![0_u32; 60 * 56];
    let mut mob_snd = vec![0_u32; 60 * 56];
    let mut ext_spd = vec![0_u32; 4 * 2 * 56];
    let mut ext_ani = vec![0_u32; 4 * 2 * 56];
    let blocks = unsafe {
        tmclient_entities_parse_anisound_table(
            raw.as_ptr(),
            raw.len(),
            mob_spd.as_mut_ptr(),
            mob_ani.as_mut_ptr(),
            mob_snd.as_mut_ptr(),
            ext_spd.as_mut_ptr(),
            ext_ani.as_mut_ptr(),
        )
    };
    assert_eq!(blocks, 60);
    assert!(mob_spd[0] > 0 && ext_ani[56] > 0);

    let snd = unsafe {
        tmclient_entities_lookup_frame_sound(&TmAniFrameSoundInput {
            motion: MOTION_RUN,
            frame_offset: 0,
            skin_mesh_type: 31,
            walk_snd_index: 1,
            is_focused: 1,
            ..TmAniFrameSoundInput::default()
        })
    };
    assert_eq!(snd, 184);

    // Arrow lifetime, Type 151 color (level 3 safe), single step, and SoA batch step
    assert_eq!(
        unsafe { tmclient_entities_arrow_lifetime_ms(6.0, 0.0, 8.0, 151, 1) },
        500
    );
    let mut col = 0_u32;
    assert_eq!(unsafe { tmclient_entities_arrow_type151_color(3, &mut col) }, 1);
    assert_eq!(col, 0x00AA_00FF);

    let inputs = [
        TmArrowStepInput {
            start_pos: [0.0, 1.0, 0.0],
            target_pos: [10.0, 1.0, 0.0],
            arc_height: 0.0,
            start_time_ms: 100,
            server_time_ms: 350,
            lifetime_ms: 500,
            proj_type: 151,
            level: 1,
        },
        TmArrowStepInput {
            start_pos: [0.0, 1.0, 0.0],
            target_pos: [10.0, 1.0, 0.0],
            arc_height: 0.0,
            start_time_ms: 100,
            server_time_ms: 700,
            lifetime_ms: 500,
            proj_type: 151,
            level: 1,
        },
    ];
    let mut single_out = TmArrowStepOutput::default();
    assert_eq!(unsafe { tmclient_entities_step_arrow(&inputs[0], &mut single_out) }, 1);
    assert!((single_out.current_pos[0] - 5.0).abs() < 1e-5);

    let mut batch_outs = [TmArrowStepOutput::default(); 2];
    let active = unsafe { tmclient_entities_step_arrows_batch(inputs.as_ptr(), batch_outs.as_mut_ptr(), 2, 350) };
    assert_eq!(active, 2);
    assert_eq!(batch_outs[0], single_out);
}
