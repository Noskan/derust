//! Remote movement packet splicing (`ChangeRouteBuffer`) and `TMHuman::OnPacketMove`
//! state machine (`TMHuman_Combat.cpp:1526-1578`, `TMHuman_Packets.cpp:171-285`).
//!
//! Fixes the shadowed `szBuffer[48]` bug in `ChangeRouteBuffer` (`TMHuman_Combat.cpp:1560`)
//! and clamps `nStartRouteIndex` to `0..=47` when `m_fProgressRate > 0.5`.
//!
//! # Examples
//!
//! ```
//! use tmclient_combat::packets::MoveStopState;
//! use tmclient_common::types::HeightGridInfo;
//! use tmclient_scene::human_move::{ActionMovePacket, HumanMoveState, apply_packet_move};
//! use tmclient_scene::human_route::Vec2f;
//!
//! let flat = vec![0i8; 256 * 256];
//! let grid = HeightGridInfo { pos_x: 2000, pos_y: 2000, width: 256, height: 256 };
//! let mut st = HumanMoveState::default();
//! st.route_table.fill(Vec2f { x: 2100.5, y: 2100.5 });
//! let mut route = [0u8; 24];
//! route[..3].copy_from_slice(b"668");
//! let pkt = ActionMovePacket { pos_x: 2100, pos_y: 2100, effect: 2, speed: 5, route, target_x: 2102, target_y: 2101 };
//! let mut ms = MoveStopState::default();
//! let wp1 = apply_packet_move(&mut st, &pkt, grid, &flat, &mut ms, false);
//! assert_eq!(wp1, Some(Vec2f { x: 2101.5, y: 2100.5 }));
//! assert_eq!(st.sliding, 1);
//! ```

use tmclient_combat::packets::MoveStopState;
use tmclient_common::route::get_route;
use tmclient_common::types::HeightGridInfo;

use crate::human_route::{IVec2, Vec2f, c_strlen, generate_route_table};

/// Decoded fields of an incoming `MSG_Action` (`0x36C` / `0x366`) movement packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionMovePacket {
    pub pos_x: i32,
    pub pos_y: i32,
    pub effect: i32,
    pub speed: i32,
    pub route: [u8; 24],
    pub target_x: i32,
    pub target_y: i32,
}

/// Mutable movement state of a `TMHuman` updated by [`apply_packet_move`].
#[derive(Clone, Copy, Debug)]
pub struct HumanMoveState {
    pub is_dead: bool,
    pub is_my_human: bool,
    pub is_field_scene: bool,
    pub sliding: i32,
    pub max_speed: f32,
    pub last_route_index: i32,
    pub progress_rate: f32,
    pub only_move: i8,
    pub same_height: i8,
    pub target_pos: IVec2,
    pub max_route_index: i32,
    pub route_bytes: [u8; 48],
    pub route_table: [Vec2f; 48],
}

impl Default for HumanMoveState {
    fn default() -> Self {
        Self {
            is_dead: false,
            is_my_human: false,
            is_field_scene: true,
            sliding: 0,
            max_speed: 4.0,
            last_route_index: 0,
            progress_rate: 0.0,
            only_move: 0,
            same_height: 0,
            target_pos: IVec2::default(),
            max_route_index: 0,
            route_bytes: [0u8; 48],
            route_table: [Vec2f::default(); 48],
        }
    }
}

/// Pure port of `TMHuman::ChangeRouteBuffer` (`TMHuman_Combat.cpp:1526-1578`).
pub fn change_route_buffer(
    sx: i32,
    sy: i32,
    route_table: &mut [Vec2f; 48],
    grid: HeightGridInfo,
    height_buf: &[i8],
    legacy_compat: bool,
) -> bool {
    let mut found_idx: Option<usize> = None;
    let mut matched_prefix = [0u8; 48];

    for i in (0..=46usize).rev() {
        if route_table[i].x != route_table[i + 1].x || route_table[i].y != route_table[i + 1].y {
            let orig_tx = route_table[i].x as i32;
            let orig_ty = route_table[i].y as i32;
            let (mut tx, mut ty) = (orig_tx, orig_ty);
            let mut buf24 = [0u8; 24];
            get_route(sx, sy, &mut tx, &mut ty, &mut buf24, 12, grid, height_buf, 8);
            if tx == orig_tx && ty == orig_ty {
                found_idx = Some(i);
                if !legacy_compat {
                    matched_prefix[..24].copy_from_slice(&buf24);
                }
                break;
            }
        }
    }

    let Some(rout_count) = found_idx else {
        return false;
    };

    let mut spliced = [Vec2f::default(); 48];
    let max_idx = generate_route_table(sx, sy, &matched_prefix, &mut spliced, legacy_compat);
    if max_idx < 2 {
        return false;
    }
    let pivot = (max_idx - 2) as usize;
    if pivot >= 48 {
        return false;
    }

    let mut cur = spliced[pivot];
    for (i, slot) in spliced.iter_mut().enumerate().skip(pivot) {
        *slot = cur;
        let src_idx = i + rout_count - pivot;
        if src_idx < 48 {
            *slot = route_table[src_idx];
        }
        cur = *slot;
    }
    *route_table = spliced;
    true
}

/// Pure port of `TMHuman::OnPacketMove` (`TMHuman_Packets.cpp:171-285`).
pub fn apply_packet_move(
    state: &mut HumanMoveState,
    pkt: &ActionMovePacket,
    grid: HeightGridInfo,
    height_buf: &[i8],
    move_stop: &mut MoveStopState,
    legacy_compat: bool,
) -> Option<Vec2f> {
    if state.is_dead {
        return None;
    }
    if pkt.effect == 2 {
        state.sliding = 1;
    }
    state.max_speed = if pkt.speed < 1 { 1.0 } else { pkt.speed as f32 };

    let raw_start = if state.progress_rate > 0.5 {
        state.last_route_index + 1
    } else {
        state.last_route_index
    };
    let start_idx = raw_start.clamp(0, 47) as usize;
    let mut nx = state.route_table[start_idx].x as i32;
    let mut ny = state.route_table[start_idx].y as i32;

    if c_strlen(&pkt.route) == 0 {
        state.only_move = 1;
    }

    if nx == pkt.pos_x && ny == pkt.pos_y && state.only_move != 1 {
        state.route_bytes[..24].copy_from_slice(&pkt.route);
        if !legacy_compat {
            state.route_bytes[24..].fill(0);
        }
        state.target_pos = IVec2 {
            x: pkt.target_x,
            y: pkt.target_y,
        };
        state.same_height = 0;
        let route_slice: &[u8] = if legacy_compat {
            &state.route_bytes
        } else {
            &state.route_bytes[..24]
        };
        state.max_route_index =
            generate_route_table(pkt.pos_x, pkt.pos_y, route_slice, &mut state.route_table, legacy_compat);
    } else {
        if (pkt.pos_x - nx).abs() > 33 || (pkt.pos_y - ny).abs() > 33 {
            nx = pkt.pos_x;
            ny = pkt.pos_y;
        }
        let (mut tx, mut ty) = (pkt.target_x, pkt.target_y);
        let mut r24 = [0u8; 24];
        get_route(nx, ny, &mut tx, &mut ty, &mut r24, 12, grid, height_buf, 8);
        if c_strlen(&r24) == 0 {
            return None;
        }
        if tx == pkt.target_x && ty == pkt.target_y {
            state.route_bytes = [0u8; 48];
            state.route_bytes[..24].copy_from_slice(&r24);
            state.target_pos = IVec2 {
                x: pkt.target_x,
                y: pkt.target_y,
            };
            state.same_height = 0;
            state.max_route_index =
                generate_route_table(nx, ny, &state.route_bytes, &mut state.route_table, legacy_compat);
        } else if state.is_field_scene && !state.is_my_human {
            let (start_x, start_y) = (nx, ny);
            nx = pkt.pos_x;
            ny = pkt.pos_y;
            tx = pkt.target_x;
            ty = pkt.target_y;
            let mut r24_b = [0u8; 24];
            get_route(nx, ny, &mut tx, &mut ty, &mut r24_b, 12, grid, height_buf, 8);
            if c_strlen(&r24_b) > 0 && tx == pkt.target_x && ty == pkt.target_y {
                state.route_bytes = [0u8; 48];
                state.route_bytes[..24].copy_from_slice(&r24_b);
                state.target_pos = IVec2 {
                    x: pkt.target_x,
                    y: pkt.target_y,
                };
                state.same_height = 0;
                state.max_route_index =
                    generate_route_table(nx, ny, &state.route_bytes, &mut state.route_table, legacy_compat);
                change_route_buffer(
                    start_x,
                    start_y,
                    &mut state.route_table,
                    grid,
                    height_buf,
                    legacy_compat,
                );
            }
        }
    }

    if state.only_move != 0 && state.is_my_human && state.is_field_scene {
        move_stop.last_x = pkt.pos_x;
        move_stop.last_y = pkt.pos_y;
        move_stop.next_x = pkt.target_x;
        move_stop.next_y = pkt.target_y;
    }

    Some(state.route_table[1])
}
