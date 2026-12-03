//! Obstacle & occupied-cell route detour helpers for `client_action` (`_MSG_Action.cpp:255-295`).

use crate::systems::client_state::ClientMessageContext;
use crate::tables::{MAX_GRIDX, MAX_GRIDY, MAX_ROUTE, MH};

fn try_route_dest(
    ctx: &ClientMessageContext<'_, '_, '_>,
    conn: usize,
    posx: i32,
    posy: i32,
    tx: i32,
    ty: i32,
    len: usize,
) -> Option<(i32, i32, [u8; MAX_ROUTE])> {
    let dist = (tx - posx).abs().max((ty - posy).abs()) as usize;
    let max_steps = len.max(dist).min(MAX_ROUTE - 1);
    for step in (1..=max_steps).rev() {
        let (mut rx, mut ry) = (tx, ty);
        let (ok, route) = ctx
            .sess
            .world
            .heights
            .compute_route(posx, posy, &mut rx, &mut ry, step as i32, MH);
        if !ok {
            break;
        }
        let occ = usize::from(ctx.sess.world.mob_grid.get(rx, ry));
        if (occ == 0 || occ == conn) && ctx.sess.world.heights.get(rx, ry) != Some(127) {
            return Some((rx, ry, route));
        }
    }
    None
}

/// Attempts `GetEmptyMobGrid` + 8-neighbor route detours when requested destination is occupied.
pub(crate) fn find_action_detour(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    conn: usize,
    posx: i32,
    posy: i32,
    reqx: i32,
    reqy: i32,
    route: &[u8; MAX_ROUTE],
) -> Option<(i32, i32, [u8; MAX_ROUTE])> {
    let len = route.iter().position(|&b| b == 0).unwrap_or(MAX_ROUTE);
    let (mut destx, mut desty) = (reqx, reqy);
    let empty_ok = if ctx.sess.world.use_soa {
        ctx.sess
            .world
            .mob_grid
            .find_empty_soa(conn as u16, &mut destx, &mut desty, ctx.sess.world.heights)
    } else {
        ctx.sess
            .world
            .mob_grid
            .find_empty(conn as u16, &mut destx, &mut desty, ctx.sess.world.heights)
    };
    if empty_ok && let Some(res) = try_route_dest(ctx, conn, posx, posy, destx, desty, len) {
        return Some(res);
    }
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let (nx, ny) = (reqx + dx, reqy + dy);
            if nx <= 0 || ny <= 0 || nx >= MAX_GRIDX as i32 - 1 || ny >= MAX_GRIDY as i32 - 1 {
                continue;
            }
            if ctx.sess.world.mob_grid.get(nx, ny) != 0
                || ctx.sess.world.heights.get(nx, ny) == Some(127)
                || (nx == destx && ny == desty)
            {
                continue;
            }
            if let Some(res) = try_route_dest(ctx, conn, posx, posy, nx, ny, len) {
                return Some(res);
            }
        }
    }
    None
}
