//! Tactical movement and stop packet engines (`MobMove`, `MobMove2`, `MobStop`).

use tmclient_common::route::get_route;
use tmclient_common::types::HeightGridInfo;

use crate::arena_soa::{CasterState, CombatSceneState};
use crate::packets::{OPCODE_ACTION_STOP, encode_msg_action};

/// Evaluates `TMFieldScene::MobMove` (`TMFieldScene_Combat.cpp:2240-2301`).
///
/// Returns `(return_code, should_trigger_get_route)` so the C++ Humble View can invoke
/// `m_pMyHuman->GetRoute(m_vecMyNext, 0, 0)` when `should_trigger_get_route` is `true`.
pub fn mob_move(
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    vec_xyz: [f32; 3],
    server_time: u32,
) -> (i32, bool) {
    if caster.sliding || server_time < scene.get_item_time.wrapping_add(1000) {
        return (0, false);
    }
    if scene.cargo_visible || !scene.app_active {
        return (1, false);
    }
    if server_time < caster.old_move_packet_time.wrapping_add(200) || scene.auto_trade_target_id == caster.id {
        return (0, false);
    }
    if (caster.has_move_target || caster.has_move_skill_target)
        && server_time < scene.last_set_target_time.wrapping_add(1000)
    {
        return (0, false);
    }
    let mut trigger_route = false;
    if scene.has_ground {
        if vec_xyz[1] < -5000.0 {
            return (0, false);
        }
        if (vec_xyz[0] - caster.pos[0]).abs() == 0.0 && (vec_xyz[2] - caster.pos[1]).abs() == 0.0 {
            return (1, false);
        }
        scene.vec_my_next = [vec_xyz[0] as i32, vec_xyz[2] as i32];
        if caster.progress_rate >= 0.9 || caster.progress_rate == 0.0 {
            trigger_route = true;
        }
        scene.target_idx = None;
        caster.has_move_target = false;
        caster.has_move_skill_target = false;
        scene.mouse_over_idx = None;
    }
    (1, trigger_route)
}

/// Evaluates `TMFieldScene::MobMove2` (`TMFieldScene_Combat.cpp:2303-2356`).
pub fn mob_move2(
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    vec_xy: [f32; 2],
    server_time: u32,
) -> (i32, bool) {
    if caster.sliding || server_time < scene.get_item_time.wrapping_add(1000) || scene.auto_trade_target_id == caster.id
    {
        return (1, false);
    }
    if (caster.has_move_target || caster.has_move_skill_target)
        && server_time < scene.last_set_target_time.wrapping_add(1000)
    {
        return (1, false);
    }
    let mut trigger_route = false;
    if scene.has_ground {
        if (vec_xy[0] - caster.pos[0]).abs() == 0.0 && (vec_xy[1] - caster.pos[1]).abs() == 0.0 {
            return (1, false);
        }
        scene.vec_my_next = [vec_xy[0] as i32, vec_xy[1] as i32];
        if caster.progress_rate >= 0.9 || caster.progress_rate == 0.0 {
            trigger_route = true;
        }
        scene.target_idx = None;
        caster.has_move_skill_target = false;
        caster.has_move_target = false;
        scene.mouse_over_idx = None;
    }
    (1, trigger_route)
}

/// Evaluates `TMFieldScene::MobStop` (`TMFieldScene_Combat.cpp:2657-2747`).
///
/// # Examples
/// ```
/// use tmclient_combat::arena_soa::{CasterState, CombatSceneState};
/// use tmclient_combat::movement::mob_stop;
/// use tmclient_common::types::HeightGridInfo;
///
/// let mut caster = CasterState {
///     id: 100,
///     pos: [2100.0, 2100.0],
///     last_send_target_pos: [2100, 2100],
///     ..CasterState::default()
/// };
/// let mut scene = CombatSceneState::default();
/// let hgrid = HeightGridInfo { pos_x: 2000, pos_y: 2000, width: 256, height: 256 };
/// let hmap = vec![10i8; 256 * 256];
/// mob_stop(&mut caster, &mut scene, [2103.0, 2102.0], 150_000, hgrid, &hmap, |_| 0);
/// assert_eq!(scene.sent_packets.len(), 1);
/// assert_eq!(scene.move_stop.next_x, 2101);
/// ```
pub fn mob_stop<F>(
    caster: &mut CasterState,
    scene: &mut CombatSceneState,
    aim_xz: [f32; 2],
    server_time: u32,
    hgrid: HeightGridInfo,
    hmap: &[i8],
    mut ground_mask_at: F,
) where
    F: FnMut([f32; 2]) -> i32,
{
    let tx = aim_xz[0] as i32;
    let ty = aim_xz[1] as i32;
    let mut nx = caster.pos[0] as i32;
    let mut ny = caster.pos[1] as i32;
    if tx > nx {
        nx += 1;
    } else if tx < nx {
        nx -= 1;
    }
    if ty > ny {
        ny += 1;
    } else if ty < ny {
        ny -= 1;
    }

    let sx = caster.last_send_target_pos[0];
    let sy = caster.last_send_target_pos[1];
    let mut route = [0u8; 24];
    let mut ret = get_route(sx, sy, &mut nx, &mut ny, &mut route, 12, hgrid, hmap, 8);
    if ret == 0 {
        nx = sx;
        ny = sy;
    }
    let n_start = ground_mask_at([sx as f32, sy as f32]);
    let n_end = ground_mask_at([nx as f32, ny as f32]);
    if (n_end - n_start).abs() > 30 {
        ret = get_route(sx, sy, &mut nx, &mut ny, &mut route, 6, hgrid, hmap, 8);
        if ret == 0 {
            nx = sx;
            ny = sy;
        }
    }

    if ret != 0 && scene.last_stop_opcode != OPCODE_ACTION_STOP && caster.last_move_stop == 0 {
        scene.vec_my_next = [nx, ny];
        caster.vec_target_pos = [nx, ny];
        caster.last_send_target_pos = [nx, ny];
        let zeros = [0u8; 24];
        let act = encode_msg_action(
            caster.id as u16,
            OPCODE_ACTION_STOP,
            sx as i16,
            sy as i16,
            0,
            scene.human_speed,
            &zeros,
            nx as u16,
            ny as u16,
        );
        scene.move_stop.last_x = i32::from(sx as i16);
        scene.move_stop.last_y = i32::from(sy as i16);
        scene.move_stop.next_x = i32::from(nx as u16);
        scene.move_stop.next_y = i32::from(ny as u16);
        scene.sent_packets.push(act.to_vec());
        scene.last_stop_opcode = OPCODE_ACTION_STOP;
    }
    caster.last_move_stop = 0;
    caster.old_move_packet_time = server_time;
}
