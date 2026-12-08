//! C ABI FFI bindings (`tmclient_world_*`) for Wave 14 Frente 4 world structures: houses (`TMHouse`),
//! castle/dungeon gates (`TMGate`), trees (`TMTree`), ships (`TMShip`), and sun flares (`TMSun`).
//! All pointer arguments are null-checked before dereferencing and must reference valid C buffers.
#![allow(clippy::missing_safety_doc)]

use core::mem::size_of;
use std::slice;

pub use tmclient_world::GateProfile as TmGateProfileC;
use tmclient_world::{
    compute_house_dual_wheel_offsets, compute_ship_heading_and_bob, compute_sun_flare_quad, compute_windmill_angle,
    evaluate_house_roof_fade, evaluate_house_waterfall_timer, evaluate_sun_occlusion_and_alpha, evaluate_tree_frame,
    hit_test_gate_ray, resolve_gate_profile, resolve_house_water_index, resolve_tree_look, resolve_war_clan_tree_type,
    step_gate_interpolation, transition_gate_state,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TmHouseWaterfallOutC {
    pub should_spawn: i32,
    pub slot_min: i32,
    pub slot_max: i32,
    pub radius_len: f32,
    pub base_size: f32,
    pub unit_angle: f32,
    pub detail: f32,
    pub y_offset: f32,
    pub play_sound_id: i32,
    pub update_waterfall_clock: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TmGateStepOutC {
    pub state: i32,
    pub open_angle: f32,
    pub auth: i32,
    pub needs_mask_stamp: i32,
    pub orient_quadrant: i32,
    pub flame_local_height: f32,
    pub out_of_range: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TmTreeFrameOutC {
    pub alpha_ref: u32,
    pub diffuse_rgb: [f32; 3],
    pub emissive_rgb: [f32; 3],
    pub spawn_leaf: i32,
    pub leaf_height_offset: f32,
    pub leaf_color: u32,
}

const _: () = {
    assert!(size_of::<TmHouseWaterfallOutC>() == 40 && size_of::<TmGateProfileC>() == 40);
    assert!(size_of::<TmGateStepOutC>() == 28 && size_of::<TmTreeFrameOutC>() == 40);
};

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_house_water_index(obj_type: u32) -> i16 {
    resolve_house_water_index(obj_type)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_house_wheel_offsets(
    angle: f32,
    out_pos1_xy: *mut f32,
    out_pos2_xy: *mut f32,
) -> i32 {
    if out_pos1_xy.is_null() || out_pos2_xy.is_null() {
        return 0;
    }
    let (p1, p2) = compute_house_dual_wheel_offsets(angle);
    unsafe { slice::from_raw_parts_mut(out_pos1_xy, 2) }.copy_from_slice(&p1);
    unsafe { slice::from_raw_parts_mut(out_pos2_xy, 2) }.copy_from_slice(&p2);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_house_roof_fade(
    ht: i8,
    open: i32,
    pos_focus_xy4: *const f32,
    out_dest_blend: *mut u32,
) -> i32 {
    if pos_focus_xy4.is_null() {
        return 0;
    }
    let pf = unsafe { slice::from_raw_parts(pos_focus_xy4, 4) };
    let f = evaluate_house_roof_fade(ht, open != 0, [pf[0], pf[1]], [pf[2], pf[3]]);
    if !out_dest_blend.is_null() {
        unsafe { *out_dest_blend = f.dest_blend };
    }
    if !f.render_roof {
        0
    } else if f.alpha_blend {
        2
    } else {
        1
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_house_windmill_angle(server_time: u32) -> f32 {
    compute_windmill_angle(server_time)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_house_waterfall_step(
    meta5: *const i32,
    now: u32,
    floats7: *const f32,
    inout_lp: *mut u32,
    out_step: *mut TmHouseWaterfallOutC,
) -> i32 {
    if meta5.is_null() || floats7.is_null() {
        return 0;
    }
    let (Some(lp), Some(dst)) = (unsafe { inout_lp.as_mut() }, unsafe { out_step.as_mut() }) else {
        return 0;
    };
    let (m, fl) = (unsafe { slice::from_raw_parts(meta5, 5) }, unsafe {
        slice::from_raw_parts(floats7, 7)
    });
    let (pos, foc, cam, chk) = ([fl[0], fl[1]], [fl[3], fl[4]], [fl[5], fl[6]], [m[3], m[4]]);
    let tk = evaluate_house_waterfall_timer(m[0] as i8, m[1] as u32, m[2] != 0, now, *lp, pos, fl[2], foc, cam, chk);
    *lp = tk.next_last_particle;
    *dst = TmHouseWaterfallOutC {
        should_spawn: i32::from(tk.should_spawn),
        slot_min: i32::from(tk.slot_min),
        slot_max: i32::from(tk.slot_max),
        radius_len: tk.radius_len,
        base_size: tk.base_size,
        unit_angle: tk.unit_angle,
        detail: tk.detail,
        y_offset: tk.y_offset,
        play_sound_id: tk.play_sound_id,
        update_waterfall_clock: i32::from(tk.update_waterfall_clock),
    };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_gate_resolve_profile(
    item_idx: i16,
    mesh_idx: i32,
    out_profile: *mut TmGateProfileC,
) -> i32 {
    let Some(dst) = (unsafe { out_profile.as_mut() }) else {
        return 0;
    };
    let Some(p) = resolve_gate_profile(item_idx, mesh_idx) else {
        return 0;
    };
    *dst = p;
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_gate_transition(
    new_st: i32,
    right_idx: i32,
    now: u32,
    inout_st: *mut i32,
    inout_lt: *mut u32,
) -> i32 {
    let (Some(st), Some(lt)) = (unsafe { inout_st.as_mut() }, unsafe { inout_lt.as_mut() }) else {
        return 0;
    };
    let (ns, nt, snd) = transition_gate_state(*st as u8, new_st as u8, right_idx, now, *lt);
    (*st, *lt) = (i32::from(ns), nt);
    i32::from(snd)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_gate_step(
    ints4: *const i32,
    times2: *const u32,
    floats5: *const f32,
    out_step: *mut TmGateStepOutC,
) -> i32 {
    if ints4.is_null() || times2.is_null() || floats5.is_null() {
        return 0;
    }
    let Some(dst) = (unsafe { out_step.as_mut() }) else {
        return 0;
    };
    let (iv, tv, fv) = (
        unsafe { slice::from_raw_parts(ints4, 4) },
        unsafe { slice::from_raw_parts(times2, 2) },
        unsafe { slice::from_raw_parts(floats5, 5) },
    );
    let tgt = (iv[3] != 0).then_some([fv[3], fv[4]]);
    let o = step_gate_interpolation(
        iv[0] as u8,
        tv[0],
        tv[1],
        [fv[0], fv[1]],
        fv[2],
        iv[1] as i16,
        iv[2] as i16,
        tgt,
    );
    *dst = TmGateStepOutC {
        state: i32::from(o.state),
        open_angle: o.open_angle,
        auth: i32::from(o.auth),
        needs_mask_stamp: i32::from(o.needs_mask_stamp),
        orient_quadrant: o.orient_quadrant,
        flame_local_height: o.flame_local_height,
        out_of_range: i32::from(o.out_of_range),
    };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_gate_hit_ray(
    p: *const TmGateProfileC,
    st: i32,
    g3: *const f32,
    ang: f32,
    ro3: *const f32,
    rd3: *const f32,
) -> i32 {
    let Some(pr) = (unsafe { p.as_ref() }) else { return 0 };
    if g3.is_null() || ro3.is_null() || rd3.is_null() {
        return 0;
    }
    let (gv, ro, rd) = (
        unsafe { slice::from_raw_parts(g3, 3) },
        unsafe { slice::from_raw_parts(ro3, 3) },
        unsafe { slice::from_raw_parts(rd3, 3) },
    );
    i32::from(hit_test_gate_ray(
        pr,
        st as u8,
        [gv[0], gv[1], gv[2]],
        ang,
        [ro[0], ro[1], ro[2]],
        [rd[0], rd[1], rd[2]],
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_tree_resolve_look(
    obj_type: i32,
    spring: i32,
    out_m0: *mut u16,
    out_s0: *mut u16,
) -> i32 {
    let (skin_type, m0, s0) = resolve_tree_look(obj_type, spring != 0);
    if !out_m0.is_null() {
        unsafe { *out_m0 = m0 };
    }
    if !out_s0.is_null() {
        unsafe { *out_s0 = s0 };
    }
    skin_type
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_tree_war_clan_swap(is_field: i32, obj_type: u32, war_clan: i8) -> i32 {
    resolve_war_clan_tree_type(is_field != 0, obj_type, war_clan).map_or(0, |t| t as i32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_tree_evaluate_frame(
    meta6: *const u32,
    rgb9: *const f32,
    out_frame: *mut TmTreeFrameOutC,
) -> i32 {
    if meta6.is_null() || rgb9.is_null() {
        return 0;
    }
    let Some(dst) = (unsafe { out_frame.as_mut() }) else {
        return 0;
    };
    let (m, c) = (unsafe { slice::from_raw_parts(meta6, 6) }, unsafe {
        slice::from_raw_parts(rgb9, 9)
    });
    let (g, l, b) = ([c[0], c[1], c[2]], [c[3], c[4], c[5]], [c[6], c[7], c[8]]);
    let o = evaluate_tree_frame(m[0], m[1] as i32, m[2], m[3], m[4], m[5], g, l, b);
    *dst = TmTreeFrameOutC {
        alpha_ref: o.alpha_ref,
        diffuse_rgb: o.diffuse_rgb,
        emissive_rgb: o.emissive_rgb,
        spawn_leaf: i32::from(o.spawn_leaf),
        leaf_height_offset: o.leaf_height_offset,
        leaf_color: o.leaf_color,
    };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_ship_move_to(
    cx: f32,
    cy: f32,
    tx: f32,
    ty: f32,
    inout_ca: *mut f32,
    out_ma: *mut f32,
) -> i32 {
    let (Some(ca), Some(ma)) = (unsafe { inout_ca.as_mut() }, unsafe { out_ma.as_mut() }) else {
        return 0;
    };
    (*ca, *ma, _) = compute_ship_heading_and_bob([cx, cy], [tx, ty], *ca, 0, 0.0);
    1
}

/// Evaluates `TMSun::Render` (`ints4 = [hide_bg, sun_hide, vp_w, vp_h]`, `floats5 = [px, py, pz, width_ratio, def_size]`).
///
/// # Safety
/// `ints4` (`4` `i32`s), `floats5` (`5` `f32`s), `out_ivp`, `out_dir3` (`3` `f32`s), and `out_q48` (`48` `f32`s) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_sun_evaluate(
    ints4: *const i32,
    floats5: *const f32,
    out_ivp: *mut i32,
    out_dir3: *mut f32,
    out_q48: *mut f32,
) -> i32 {
    if ints4.is_null() || floats5.is_null() || out_dir3.is_null() || out_q48.is_null() {
        return 0;
    }
    let iv = unsafe { slice::from_raw_parts(ints4, 4) };
    let fv = unsafe { slice::from_raw_parts(floats5, 5) };
    let vp = [iv[2].max(0) as u32, iv[3].max(0) as u32];
    let (vis, in_vp, dir, _) = evaluate_sun_occlusion_and_alpha(iv[0] != 0, iv[1], [fv[0], fv[1], fv[2]], vp, fv[4]);
    if !out_ivp.is_null() {
        unsafe { *out_ivp = i32::from(in_vp) };
    }
    unsafe { slice::from_raw_parts_mut(out_dir3, 3) }.copy_from_slice(&dir);
    if !vis {
        return 0;
    }
    for (i, slot4) in unsafe { slice::from_raw_parts_mut(out_q48, 48) }
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let q = compute_sun_flare_quad(i, fv[3], vp, [fv[0], fv[1]], fv[4]);
        *slot4 = [q.center[0], q.center[1], q.half_extent, q.depth_z];
    }
    1
}
