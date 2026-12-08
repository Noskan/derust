//! C ABI FFI entrypoints for waypoint route expansion (`GenerateRouteTable`), terrain
//! line-of-sight shortcuts (`StraightRouteTable`), remote route splicing (`ChangeRouteBuffer`),
//! `TMHuman::OnPacketMove`, and `TMHuman::GetRoute` (`Wave 5 / Frente 1`, `legacy_compat = false`).

use std::slice;

use tmclient_combat::packets::{MoveStopState, OPCODE_ACTION, encode_msg_action};
use tmclient_common::types::HeightGridInfo;
use tmclient_scene::human_get_route::{GetRouteState, OccupiedTile, plan_get_route};
use tmclient_scene::human_move::{ActionMovePacket, HumanMoveState, apply_packet_move, change_route_buffer};
use tmclient_scene::human_route::{IVec2, Vec2f, generate_route_table, straight_route_table};

/// C-compatible snapshot of `TMHuman` movement state updated by [`tmclient_scene_apply_packet_move`].
#[repr(C)]
pub struct TmHumanMoveStateC {
    pub is_dead: u8,
    pub is_my_human: u8,
    pub is_field_scene: u8,
    pub only_move: i8,
    pub same_height: i8,
    pub pad0: [u8; 3],
    pub sliding: i32,
    pub max_speed: f32,
    pub last_route_index: i32,
    pub progress_rate: f32,
    pub target_x: i32,
    pub target_y: i32,
    pub max_route_index: i32,
    pub route_bytes: [u8; 48],
    pub route_table: [Vec2f; 48],
}

/// C-compatible input/output bundle for `TMHuman::GetRoute` (`tmclient_scene_plan_get_route`).
#[repr(C)]
pub struct TmGetRouteIoC {
    pub entity_id: u16,
    pub last_stop_opcode: u16,
    pub is_my_human: u8,
    pub has_recent_quit_or_teleport_6s: u8,
    pub last_move_stop: i8,
    pub pad0: u8,
    pub scene_type: i32,
    pub pos_x: f32,
    pub pos_y: f32,
    pub max_speed: f32,
    pub my_human_speed: i32,
    pub progress_rate: f32,
    pub last_route_index: i32,
    pub cur_target_x: i32,
    pub cur_target_y: i32,
    pub last_send_target_x: i32,
    pub last_send_target_y: i32,
    pub old_move_packet_time: u32,
    pub vec_my_next_x: i32,
    pub vec_my_next_y: i32,
    pub move_stop_last_x: i32,
    pub move_stop_last_y: i32,
    pub move_stop_next_x: i32,
    pub move_stop_next_y: i32,
    pub has_wire_pkt: i32,
    pub wire_pkt52: [u8; 52],
    pub fire_scene_action: i32,
    pub fire_self_action: i32,
    pub action_pkt52: [u8; 52],
}

/// Evaluates `TMHuman::GenerateRouteTable` (`legacy_compat = false`), stopping safely at NUL or `route_cap`.
///
/// # Safety
/// `route_ptr` (`route_cap` readable bytes) and `out_table48_ptr` (`48` `TMVector2`s) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_generate_route_table(
    sx: i32,
    sy: i32,
    route_ptr: *const u8,
    route_cap: usize,
    out_table48_ptr: *mut Vec2f,
) -> i32 {
    if route_ptr.is_null() || out_table48_ptr.is_null() {
        return 0;
    }
    let rbuf = unsafe { slice::from_raw_parts(route_ptr, route_cap.min(48)) };
    let table = unsafe { &mut *out_table48_ptr.cast::<[Vec2f; 48]>() };
    generate_route_table(sx, sy, rbuf, table, false)
}

/// Evaluates `TMHuman::StraightRouteTable` (`legacy_compat = false`), returning `max_route_index > 0`
/// on clear line-of-sight or `0` when rejected.
///
/// # Safety
/// `out_table48_ptr` (`48` `TMVector2`s) and `hmap_ptr` (`h_width * h_height` bytes) must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_straight_route_table(
    pos_x: f32,
    pos_y: f32,
    sx: i32,
    sy: i32,
    target_x: i32,
    target_y: i32,
    out_table48_ptr: *mut Vec2f,
    h_pos_x: i32,
    h_pos_y: i32,
    h_width: i32,
    h_height: i32,
    hmap_ptr: *const i8,
    max_height_diff: i32,
) -> i32 {
    if out_table48_ptr.is_null() || hmap_ptr.is_null() || h_width <= 0 || h_height <= 0 {
        return 0;
    }
    let (grid, hmap) = unsafe { hgrid_and_slice(h_pos_x, h_pos_y, h_width, h_height, hmap_ptr) };
    let table = unsafe { &mut *out_table48_ptr.cast::<[Vec2f; 48]>() };
    straight_route_table(
        Vec2f { x: pos_x, y: pos_y },
        sx,
        sy,
        target_x,
        target_y,
        table,
        grid,
        hmap,
        max_height_diff,
        false,
    )
    .unwrap_or(0)
}

/// Evaluates `TMHuman::ChangeRouteBuffer` (`legacy_compat = false`, fixing shadowed `szBuffer[48]`).
///
/// # Safety
/// `inout_table48_ptr` (`48` `TMVector2`s) and `hmap_ptr` (`h_width * h_height` bytes) must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_change_route_buffer(
    sx: i32,
    sy: i32,
    inout_table48_ptr: *mut Vec2f,
    h_pos_x: i32,
    h_pos_y: i32,
    h_width: i32,
    h_height: i32,
    hmap_ptr: *const i8,
) -> i32 {
    if inout_table48_ptr.is_null() || hmap_ptr.is_null() || h_width <= 0 || h_height <= 0 {
        return 0;
    }
    let (grid, hmap) = unsafe { hgrid_and_slice(h_pos_x, h_pos_y, h_width, h_height, hmap_ptr) };
    let table = unsafe { &mut *inout_table48_ptr.cast::<[Vec2f; 48]>() };
    i32::from(change_route_buffer(sx, sy, table, grid, hmap, false))
}

unsafe fn hgrid_and_slice<'a>(px: i32, py: i32, w: i32, h: i32, ptr: *const i8) -> (HeightGridInfo, &'a [i8]) {
    if !ptr.is_null() && w > 0 && h > 0 {
        let g = HeightGridInfo {
            pos_x: px,
            pos_y: py,
            width: w,
            height: h,
        };
        (g, unsafe { slice::from_raw_parts(ptr, (w * h) as usize) })
    } else {
        (
            HeightGridInfo {
                pos_x: 0,
                pos_y: 0,
                width: 0,
                height: 0,
            },
            &[],
        )
    }
}

/// Evaluates `TMHuman::OnPacketMove` (`legacy_compat = false`), returning `1` when `MoveTo(route_table[1])`
/// should execute or `0` when movement was skipped/dead.
///
/// # Safety
/// `inout_move`, `route24_ptr` (`24`B), `hmap_ptr`, and `inout_move_stop4_ptr` (`4` `i32`s) must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_apply_packet_move(
    inout_move: *mut TmHumanMoveStateC,
    pos_x: i32,
    pos_y: i32,
    effect: i32,
    speed: i32,
    route24_ptr: *const u8,
    target_x: i32,
    target_y: i32,
    h_pos_x: i32,
    h_pos_y: i32,
    h_width: i32,
    h_height: i32,
    hmap_ptr: *const i8,
    inout_move_stop4_ptr: *mut i32,
) -> i32 {
    if inout_move.is_null() || route24_ptr.is_null() || inout_move_stop4_ptr.is_null() {
        return 0;
    }
    let cm = unsafe { &mut *inout_move };
    let mut route = [0u8; 24];
    route.copy_from_slice(unsafe { slice::from_raw_parts(route24_ptr, 24) });
    let ms_slice = unsafe { slice::from_raw_parts_mut(inout_move_stop4_ptr, 4) };
    let mut ms = MoveStopState {
        last_x: ms_slice[0],
        last_y: ms_slice[1],
        next_x: ms_slice[2],
        next_y: ms_slice[3],
        ..MoveStopState::default()
    };
    let (grid, hmap) = unsafe { hgrid_and_slice(h_pos_x, h_pos_y, h_width, h_height, hmap_ptr) };
    let mut st = HumanMoveState {
        is_dead: cm.is_dead != 0,
        is_my_human: cm.is_my_human != 0,
        is_field_scene: cm.is_field_scene != 0,
        sliding: cm.sliding,
        max_speed: cm.max_speed,
        last_route_index: cm.last_route_index,
        progress_rate: cm.progress_rate,
        only_move: cm.only_move,
        same_height: cm.same_height,
        target_pos: IVec2 {
            x: cm.target_x,
            y: cm.target_y,
        },
        max_route_index: cm.max_route_index,
        route_bytes: cm.route_bytes,
        route_table: cm.route_table,
    };
    let pkt = ActionMovePacket {
        pos_x,
        pos_y,
        effect,
        speed,
        route,
        target_x,
        target_y,
    };
    let should_move = apply_packet_move(&mut st, &pkt, grid, hmap, &mut ms, false).is_some();
    cm.only_move = st.only_move;
    cm.same_height = st.same_height;
    cm.sliding = st.sliding;
    cm.max_speed = st.max_speed;
    cm.target_x = st.target_pos.x;
    cm.target_y = st.target_pos.y;
    cm.max_route_index = st.max_route_index;
    cm.route_bytes = st.route_bytes;
    cm.route_table = st.route_table;
    ms_slice[0] = ms.last_x;
    ms_slice[1] = ms.last_y;
    ms_slice[2] = ms.next_x;
    ms_slice[3] = ms.next_y;
    i32::from(should_move)
}

/// Evaluates `TMHuman::GetRoute` (`legacy_compat = false`, clamping `vecRouteTable[48]` OOB).
///
/// # Safety
/// All buffer, heightmap, occupied-tile, and callback pointers must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_plan_get_route(
    inout_io: *mut TmGetRouteIoC,
    inout_route_bytes48: *mut u8,
    inout_route_table48: *mut Vec2f,
    target_x: i32,
    target_y: i32,
    b_stop: i32,
    server_time: u32,
    h_pos_x: i32,
    h_pos_y: i32,
    h_width: i32,
    h_height: i32,
    hmap_ptr: *const i8,
    occupied_xy_ptr: *const i32,
    occupied_count: usize,
    ground_ctx: *mut (),
    ground_cb: Option<unsafe extern "C" fn(*mut (), i32, i32) -> i32>,
) {
    if inout_io.is_null()
        || inout_route_bytes48.is_null()
        || inout_route_table48.is_null()
        || hmap_ptr.is_null()
        || h_width <= 0
        || h_height <= 0
    {
        return;
    }
    let io = unsafe { &mut *inout_io };
    io.has_wire_pkt = 0;
    io.fire_scene_action = 0;
    io.fire_self_action = 0;

    let rbytes = unsafe { &mut *inout_route_bytes48.cast::<[u8; 48]>() };
    let rtable = unsafe { &mut *inout_route_table48.cast::<[Vec2f; 48]>() };
    let mut last_send = IVec2 {
        x: io.last_send_target_x,
        y: io.last_send_target_y,
    };
    let mut vec_my_next = IVec2 {
        x: io.vec_my_next_x,
        y: io.vec_my_next_y,
    };
    let mut ms = MoveStopState {
        last_x: io.move_stop_last_x,
        last_y: io.move_stop_last_y,
        next_x: io.move_stop_next_x,
        next_y: io.move_stop_next_y,
        ..MoveStopState::default()
    };
    let occ_vec: Vec<OccupiedTile> = if !occupied_xy_ptr.is_null() && occupied_count > 0 {
        let pairs = unsafe { slice::from_raw_parts(occupied_xy_ptr, occupied_count * 2) };
        (0..occupied_count)
            .map(|i| OccupiedTile {
                x: pairs[i * 2],
                y: pairs[i * 2 + 1],
                alive: true,
            })
            .collect()
    } else {
        Vec::new()
    };
    let (grid, hmap) = unsafe { hgrid_and_slice(h_pos_x, h_pos_y, h_width, h_height, hmap_ptr) };
    let mut st = GetRouteState {
        entity_id: io.entity_id,
        is_my_human: io.is_my_human != 0,
        scene_type: io.scene_type,
        pos: Vec2f {
            x: io.pos_x,
            y: io.pos_y,
        },
        max_speed: io.max_speed,
        my_human_speed: io.my_human_speed,
        progress_rate: io.progress_rate,
        last_route_index: io.last_route_index,
        route_bytes: rbytes,
        route_table: rtable,
        cur_target_pos: IVec2 {
            x: io.cur_target_x,
            y: io.cur_target_y,
        },
        last_send_target_pos: &mut last_send,
        last_move_stop: &mut io.last_move_stop,
        old_move_packet_time: &mut io.old_move_packet_time,
        vec_my_next: &mut vec_my_next,
        move_stop: &mut ms,
        last_stop_opcode: &mut io.last_stop_opcode,
    };
    let out = plan_get_route(
        &mut st,
        IVec2 {
            x: target_x,
            y: target_y,
        },
        b_stop,
        server_time,
        io.has_recent_quit_or_teleport_6s != 0,
        grid,
        hmap,
        &occ_vec,
        |gx, gy| ground_cb.map_or(0, |cb| unsafe { cb(ground_ctx, gx, gy) }),
        false,
    );
    io.last_send_target_x = last_send.x;
    io.last_send_target_y = last_send.y;
    io.vec_my_next_x = vec_my_next.x;
    io.vec_my_next_y = vec_my_next.y;
    io.move_stop_last_x = ms.last_x;
    io.move_stop_last_y = ms.last_y;
    io.move_stop_next_x = ms.next_x;
    io.move_stop_next_y = ms.next_y;
    if let Some(w) = out.wire_packet {
        io.has_wire_pkt = 1;
        io.wire_pkt52 = w;
    }
    if let Some(a) = out.scene_action_event.or(out.self_action_event) {
        io.fire_scene_action = i32::from(out.scene_action_event.is_some());
        io.fire_self_action = i32::from(out.self_action_event.is_some());
        io.action_pkt52 = encode_msg_action(
            io.entity_id,
            OPCODE_ACTION,
            a.pos_x as i16,
            a.pos_y as i16,
            a.effect,
            a.speed,
            &a.route,
            a.target_x as u16,
            a.target_y as u16,
        );
    }
}
