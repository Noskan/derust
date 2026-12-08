//! Pure `TMHuman::GetRoute` (`TMHuman_Combat.cpp:1122-1345`) client movement & collision-avoidance
//! planner and `MSG_Action` (`0x36C` / `0x366`, `52` bytes) packet synthesizer.
//!
//! Clamps `nStartRouteIndex` and `nRouteLen` to `0..=47` to eliminate out-of-bounds reads
//! past `TMVector2 vecRouteTable[48]` when `strlen(cRouteBuffer) == 46`.

use tmclient_combat::packets::{MoveStopState, OPCODE_ACTION, OPCODE_ACTION_STOP, encode_msg_action};
use tmclient_common::route::get_route;
use tmclient_common::types::HeightGridInfo;

use crate::human_move::ActionMovePacket;
use crate::human_route::{IVec2, Vec2f, generate_route_table};

/// Occupied destination tile (`m_vecRouteBuffer[47]`) of a living visible entity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OccupiedTile {
    pub x: i32,
    pub y: i32,
    pub alive: bool,
}

/// Mutable state mutated by [`plan_get_route`].
pub struct GetRouteState<'a> {
    pub entity_id: u16,
    pub is_my_human: bool,
    pub scene_type: i32, // 1=SelectServer, 2=SelChar, 3=Field, 4=Demo
    pub pos: Vec2f,
    pub max_speed: f32,
    pub my_human_speed: i32,
    pub progress_rate: f32,
    pub last_route_index: i32,
    pub route_bytes: &'a mut [u8; 48],
    pub route_table: &'a mut [Vec2f; 48],
    pub cur_target_pos: IVec2,
    pub last_send_target_pos: &'a mut IVec2,
    pub last_move_stop: &'a mut i8,
    pub old_move_packet_time: &'a mut u32,
    pub vec_my_next: &'a mut IVec2,
    pub move_stop: &'a mut MoveStopState,
    pub last_stop_opcode: &'a mut u16,
}

/// Result of a [`plan_get_route`] invocation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GetRouteOutcome {
    /// Optional `52`-byte `MSG_Action` wire packet to send to the server (`SendOneMessage`).
    pub wire_packet: Option<[u8; 52]>,
    /// Whether `g_pCurrentScene->OnPacketEvent(MSG_Action_Opcode, &dst)` should fire.
    pub scene_action_event: Option<ActionMovePacket>,
    /// Whether `this->OnPacketEvent(MSG_Action_Opcode, &stAction)` should fire on the entity.
    pub self_action_event: Option<ActionMovePacket>,
}

/// Pure port of `TMHuman::GetRoute` (`TMHuman_Combat.cpp:1122-1345`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn plan_get_route<F>(
    st: &mut GetRouteState<'_>,
    vec_target: IVec2,
    b_stop: i32,
    server_time: u32,
    has_recent_quit_or_teleport_6s: bool,
    height_grid: HeightGridInfo,
    height_buf: &[i8],
    occupied_tiles: &[OccupiedTile],
    mut ground_get_mask: F,
    legacy_compat: bool,
) -> GetRouteOutcome
where
    F: FnMut(i32, i32) -> i32,
{
    plan_get_route_dyn(
        st,
        vec_target,
        b_stop,
        server_time,
        has_recent_quit_or_teleport_6s,
        height_grid,
        height_buf,
        occupied_tiles,
        &mut ground_get_mask,
        legacy_compat,
    )
}

#[allow(clippy::too_many_arguments)]
fn plan_get_route_dyn(
    st: &mut GetRouteState<'_>,
    mut vec_target: IVec2,
    b_stop: i32,
    server_time: u32,
    has_recent_quit_or_teleport_6s: bool,
    height_grid: HeightGridInfo,
    height_buf: &[i8],
    occupied_tiles: &[OccupiedTile],
    ground_get_mask: &mut dyn FnMut(i32, i32) -> i32,
    legacy_compat: bool,
) -> GetRouteOutcome {
    let mut out = GetRouteOutcome::default();
    if vec_target == *st.last_send_target_pos {
        return out;
    }

    let start_idx = (if st.progress_rate > 0.5 {
        st.last_route_index + 1
    } else {
        st.last_route_index
    })
    .clamp(0, 47) as usize;
    let sx = st.route_table[start_idx].x as i32;
    let sy = st.route_table[start_idx].y as i32;

    let delay_time: u32 = if st.is_my_human {
        match st.max_speed as i32 {
            4 | 5 => 500,
            6 | 7 => 100,
            _ => 1000,
        }
    } else {
        1000
    };

    if st.is_my_human && st.scene_type == 3 && has_recent_quit_or_teleport_6s {
        return out;
    }
    if server_time.wrapping_sub(*st.old_move_packet_time) <= delay_time && b_stop == 0 {
        return out;
    }

    let max_route = if st.scene_type == 4 { 16 } else { 12 };
    let mut c_route24 = [0u8; 24];
    get_route(
        sx,
        sy,
        &mut vec_target.x,
        &mut vec_target.y,
        &mut c_route24,
        max_route,
        height_grid,
        height_buf,
        8,
    );

    let n_start2 = ground_get_mask(st.last_send_target_pos.x, st.last_send_target_pos.y);
    let n_start = ground_get_mask(sx, sy);
    let mut n_end = ground_get_mask(vec_target.x, vec_target.y);
    let mut n_height = (n_end - n_start).abs();
    let n_height2 = (n_end - n_start2).abs();

    if n_height2 > 30 && st.last_send_target_pos.x != 0 && st.last_send_target_pos.y != 0 {
        return out;
    }
    if n_height > 30 {
        c_route24.fill(0);
        get_route(
            sx,
            sy,
            &mut vec_target.x,
            &mut vec_target.y,
            &mut c_route24,
            max_route / 2,
            height_grid,
            height_buf,
            8,
        );
        n_end = ground_get_mask(vec_target.x, vec_target.y);
        n_height = (n_end - n_start).abs();
        if n_height > 30 {
            c_route24.fill(0);
            get_route(
                sx,
                sy,
                &mut vec_target.x,
                &mut vec_target.y,
                &mut c_route24,
                max_route / 4,
                height_grid,
                height_buf,
                8,
            );
        }
    }
    let mut c_route = [0u8; 48];
    c_route[..24].copy_from_slice(&c_route24);

    if (st.pos.x as i32) == vec_target.x && (st.pos.y as i32) == vec_target.y {
        if b_stop != 0 && *st.last_send_target_pos != vec_target {
            *st.last_move_stop = 1;
            if st.is_my_human && st.scene_type != 1 && st.scene_type != 4 {
                *st.last_send_target_pos = vec_target;
                let zero_route = [0u8; 24];
                let pkt = ActionMovePacket {
                    pos_x: sx,
                    pos_y: sy,
                    effect: 0,
                    speed: st.my_human_speed,
                    route: zero_route,
                    target_x: vec_target.x,
                    target_y: vec_target.y,
                };
                out.scene_action_event = Some(pkt);
                if b_stop != 2 {
                    st.move_stop.last_x = sx;
                    st.move_stop.last_y = sy;
                    st.move_stop.next_x = vec_target.x;
                    st.move_stop.next_y = vec_target.y;
                    out.wire_packet = Some(encode_msg_action(
                        st.entity_id,
                        OPCODE_ACTION,
                        sx as i16,
                        sy as i16,
                        0,
                        st.my_human_speed,
                        &zero_route,
                        vec_target.x as u16,
                        vec_target.y as u16,
                    ));
                    *st.last_stop_opcode = OPCODE_ACTION;
                }
                st.route_table.fill(Vec2f {
                    x: (sx as f32) + 0.5,
                    y: (sy as f32) + 0.5,
                });
                *st.old_move_packet_time = server_time;
            }
        }
        return out;
    }

    if c_route[0] == 0 {
        return out;
    }

    let mut tmp_table = [Vec2f::default(); 48];
    let route_len = generate_route_table(sx, sy, &c_route, &mut tmp_table, legacy_compat);
    let mut route_idx = route_len.clamp(0, 47) as usize;

    if st.scene_type != 4 {
        while route_idx > 0 {
            let tx = tmp_table[route_idx].x as i32;
            let ty = tmp_table[route_idx].y as i32;
            let occupied = occupied_tiles.iter().any(|o| o.alive && o.x == tx && o.y == ty);
            if !occupied {
                break;
            }
            route_idx -= 1;
        }
    }

    vec_target = IVec2 {
        x: tmp_table[route_idx].x as i32,
        y: tmp_table[route_idx].y as i32,
    };
    if st.is_my_human && st.scene_type == 3 {
        *st.vec_my_next = vec_target;
    }

    if (vec_target.x != sx || vec_target.y != sy) && (vec_target != st.cur_target_pos || b_stop != 0) {
        st.route_bytes.fill(0);
        st.route_bytes[..route_idx].copy_from_slice(&c_route[..route_idx]);

        let opcode = if b_stop != 0 { OPCODE_ACTION_STOP } else { OPCODE_ACTION };
        let speed = if st.is_my_human {
            st.my_human_speed
        } else {
            st.max_speed as i32
        };
        let mut wire_route = [0u8; 24];
        wire_route[..23].copy_from_slice(&st.route_bytes[..23]);

        if *st.last_send_target_pos != vec_target {
            if *st.last_move_stop == (b_stop as i8) && b_stop == 1 {
                return out;
            }
            *st.last_move_stop = b_stop as i8;
            if st.is_my_human
                && st.scene_type != 1
                && st.scene_type != 4
                && server_time.wrapping_sub(*st.old_move_packet_time) > 1000
                && b_stop != 2
            {
                st.move_stop.last_x = sx;
                st.move_stop.last_y = sy;
                st.move_stop.next_x = vec_target.x;
                st.move_stop.next_y = vec_target.y;
                out.wire_packet = Some(encode_msg_action(
                    st.entity_id,
                    opcode,
                    sx as i16,
                    sy as i16,
                    0,
                    speed,
                    &wire_route,
                    vec_target.x as u16,
                    vec_target.y as u16,
                ));
                *st.last_stop_opcode = opcode;
                *st.old_move_packet_time = server_time;
                *st.last_send_target_pos = vec_target;
            }
        }

        out.self_action_event = Some(ActionMovePacket {
            pos_x: sx,
            pos_y: sy,
            effect: 0,
            speed,
            route: wire_route,
            target_x: vec_target.x,
            target_y: vec_target.y,
        });
    }

    out
}
