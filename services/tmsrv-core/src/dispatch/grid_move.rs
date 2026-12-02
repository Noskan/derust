//! Entity grid movement AOI synchronization (`SendFunc.cpp::GridMulticast(conn, tx, ty, msg)`).

use crate::tables::{MAX_ITEM, MAX_USER, MOB_EMPTY, VIEWGRIDX};

use crate::dispatch::grid_multicast::aoi_bounds;
use crate::dispatch::unicast::{send_create_item, send_create_mob, send_pk_info, send_remove_item, send_remove_mob};
use crate::dispatch::{DispatchSink, DispatchWorld};

#[inline]
fn find_empty_mob_cell(world: &DispatchWorld<'_>, conn: usize, x: &mut i32, y: &mut i32) {
    let _ = if world.soa.is_some() {
        world.mob_grid.find_empty_soa(conn as u16, x, y, world.heights)
    } else {
        world.mob_grid.find_empty(conn as u16, x, y, world.heights)
    };
}

#[inline]
fn handle_leave_mob(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    tmob: usize,
    pos: (i32, i32),
    dst_box: (i32, i32, i32, i32),
    msg: Option<&[u8]>,
) {
    if tmob == 0 || tmob == conn {
        return;
    }
    if let Some(mbytes) = msg
        && tmob < MAX_USER
    {
        let _ = sink.send_message(tmob, mbytes, false);
    }
    let (x, y) = pos;
    let (tx1, ty1, tx2, ty2) = dst_box;
    if x < tx1 || x >= tx2 || y < ty1 || y >= ty2 {
        if tmob < MAX_USER {
            send_remove_mob(world, sink, tmob, conn, 0, 0);
        }
        if conn < MAX_USER {
            send_remove_mob(world, sink, conn, tmob, 0, 0);
        }
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn handle_enter_cell(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    x: i32,
    y: i32,
    titem: usize,
    tmob: usize,
    msg: Option<&[u8]>,
) {
    if titem > 0
        && titem < MAX_ITEM
        && titem < world.ground_items.len()
        && world.ground_items[titem].mode != 0
        && world.ground_items[titem].item.index != 0
        && conn < MAX_USER
    {
        send_create_item(world, sink, conn, titem, 0);
    }
    if tmob == 0 || tmob == conn || tmob >= world.mobs.len() {
        return;
    }
    if world.mobs[tmob].mode == MOB_EMPTY {
        world.mob_grid.set(x, y, 0);
        return;
    }
    if tmob < MAX_USER {
        if world.mobs[conn].mode == MOB_EMPTY {
            world.mob_grid.set(x, y, 0);
        } else {
            send_create_mob(world, sink, tmob, conn, 0);
            send_pk_info(world, sink, tmob, conn);
        }
    }
    if conn < MAX_USER {
        if world.mobs[tmob].mode == MOB_EMPTY {
            world.mob_grid.set(x, y, 0);
        } else {
            send_create_mob(world, sink, conn, tmob, 0);
            send_pk_info(world, sink, conn, tmob);
        }
    }
    if let Some(mbytes) = msg
        && tmob > 0
        && tmob < MAX_USER
    {
        let _ = sink.send_message(tmob, mbytes, false);
    }
}

/// Moves `conn` to `(tx, ty)`, synchronizes enter/leave AOI views, and forwards `msg` (`GridMulticast(conn, tx, ty, msg)`).
pub fn grid_multicast_move(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    tx: i32,
    ty: i32,
    msg: Option<&[u8]>,
) {
    if conn == 0 || conn >= world.mobs.len() || world.mobs[conn].target_x == 0 {
        return;
    }
    let old_x = world.mobs[conn].target_x;
    let old_y = world.mobs[conn].target_y;
    let cur = usize::from(world.mob_grid.get(old_x, old_y));
    if cur != conn && cur != 0 {
        let (mut mx, mut my) = (old_x, old_y);
        find_empty_mob_cell(world, conn, &mut mx, &mut my);
        world.mobs[conn].target_x = mx;
        world.mobs[conn].target_y = my;
    }
    let (cur_x, cur_y) = (world.mobs[conn].target_x, world.mobs[conn].target_y);
    world.mob_grid.set(cur_x, cur_y, 0);

    let dst = usize::from(world.mob_grid.get(tx, ty));
    if dst != conn && dst != 0 {
        let (mut mx, mut my) = (world.mobs[conn].target_x, world.mobs[conn].target_y);
        find_empty_mob_cell(world, conn, &mut mx, &mut my);
        world.mobs[conn].target_x = mx;
        world.mobs[conn].target_y = my;
    }
    world.mob_grid.set(tx, ty, conn as u16);

    let (sx1, sy1, sx2, sy2) = aoi_bounds(world.mobs[conn].target_x, world.mobs[conn].target_y);
    let (tx1, ty1, tx2, ty2) = aoi_bounds(tx, ty);
    let use_soa = world.soa.is_some();

    for y in sy1..sy2 {
        if use_soa && let Some(row) = world.mob_grid.row_slice(y, sx1, sx2) {
            let span = row.len().min(VIEWGRIDX as usize);
            let mut mcopy = [0u16; VIEWGRIDX as usize];
            mcopy[..span].copy_from_slice(&row[..span]);
            let (chunks, rem) = mcopy[..span].as_chunks::<8>();
            for (ci, mc) in chunks.iter().enumerate() {
                if *mc == [0; 8] {
                    continue;
                }
                for (lane, &cell) in mc.iter().enumerate() {
                    let x = sx1 + (ci * 8 + lane) as i32;
                    handle_leave_mob(world, sink, conn, usize::from(cell), (x, y), (tx1, ty1, tx2, ty2), msg);
                }
            }
            let base = chunks.len() * 8;
            for (lane, &cell) in rem.iter().enumerate() {
                let x = sx1 + (base + lane) as i32;
                handle_leave_mob(world, sink, conn, usize::from(cell), (x, y), (tx1, ty1, tx2, ty2), msg);
            }
            continue;
        }
        for x in sx1..sx2 {
            let tmob = usize::from(world.mob_grid.get(x, y));
            handle_leave_mob(world, sink, conn, tmob, (x, y), (tx1, ty1, tx2, ty2), msg);
        }
    }

    for y in sy1..sy2 {
        if use_soa && let Some(irow) = world.item_grid.row_slice(y, sx1, sx2) {
            let span = irow.len().min(VIEWGRIDX as usize);
            let mut icopy = [0u16; VIEWGRIDX as usize];
            icopy[..span].copy_from_slice(&irow[..span]);
            let (chunks, rem) = icopy[..span].as_chunks::<8>();
            for (ci, ic) in chunks.iter().enumerate() {
                if *ic == [0; 8] {
                    continue;
                }
                for (lane, &cell) in ic.iter().enumerate() {
                    let titem = usize::from(cell);
                    let x = sx1 + (ci * 8 + lane) as i32;
                    if titem != 0
                        && (x < tx1 || x >= tx2 || y < ty1 || y >= ty2)
                        && titem < MAX_ITEM
                        && titem < world.ground_items.len()
                        && world.ground_items[titem].mode != 0
                        && world.ground_items[titem].item.index != 0
                        && conn < MAX_USER
                    {
                        send_remove_item(world, sink, conn, titem, 0);
                    }
                }
            }
            let base = chunks.len() * 8;
            for (lane, &cell) in rem.iter().enumerate() {
                let titem = usize::from(cell);
                let x = sx1 + (base + lane) as i32;
                if titem != 0
                    && (x < tx1 || x >= tx2 || y < ty1 || y >= ty2)
                    && titem < MAX_ITEM
                    && titem < world.ground_items.len()
                    && world.ground_items[titem].mode != 0
                    && world.ground_items[titem].item.index != 0
                    && conn < MAX_USER
                {
                    send_remove_item(world, sink, conn, titem, 0);
                }
            }
            continue;
        }
        for x in sx1..sx2 {
            let titem = usize::from(world.item_grid.get(x, y));
            if titem != 0
                && (x < tx1 || x >= tx2 || y < ty1 || y >= ty2)
                && titem < MAX_ITEM
                && titem < world.ground_items.len()
                && world.ground_items[titem].mode != 0
                && world.ground_items[titem].item.index != 0
                && conn < MAX_USER
            {
                send_remove_item(world, sink, conn, titem, 0);
            }
        }
    }

    for y in ty1..ty2 {
        if use_soa
            && let Some(mrow) = world.mob_grid.row_slice(y, tx1, tx2)
            && let Some(irow) = world.item_grid.row_slice(y, tx1, tx2)
        {
            let span = mrow.len().min(irow.len()).min(VIEWGRIDX as usize);
            let mut mcopy = [0u16; VIEWGRIDX as usize];
            let mut icopy = [0u16; VIEWGRIDX as usize];
            mcopy[..span].copy_from_slice(&mrow[..span]);
            icopy[..span].copy_from_slice(&irow[..span]);
            let (mchunks, mrem) = mcopy[..span].as_chunks::<8>();
            let (ichunks, irem) = icopy[..span].as_chunks::<8>();
            for (ci, (mc, ic)) in mchunks.iter().zip(ichunks).enumerate() {
                if *mc == [0; 8] && *ic == [0; 8] {
                    continue;
                }
                for lane in 0..8 {
                    let x = tx1 + (ci * 8 + lane) as i32;
                    if x >= sx1 && x < sx2 && y >= sy1 && y < sy2 {
                        continue;
                    }
                    handle_enter_cell(
                        world,
                        sink,
                        conn,
                        x,
                        y,
                        usize::from(ic[lane]),
                        usize::from(mc[lane]),
                        msg,
                    );
                }
            }
            let base = mchunks.len() * 8;
            for (lane, (&mc, &ic)) in mrem.iter().zip(irem).enumerate() {
                let x = tx1 + (base + lane) as i32;
                if x >= sx1 && x < sx2 && y >= sy1 && y < sy2 {
                    continue;
                }
                handle_enter_cell(world, sink, conn, x, y, usize::from(ic), usize::from(mc), msg);
            }
            continue;
        }
        for x in tx1..tx2 {
            if x >= sx1 && x < sx2 && y >= sy1 && y < sy2 {
                continue;
            }
            let titem = usize::from(world.item_grid.get(x, y));
            let tmob = usize::from(world.mob_grid.get(x, y));
            handle_enter_cell(world, sink, conn, x, y, titem, tmob, msg);
        }
    }

    if let Some(mbytes) = msg
        && mbytes.len() >= 24
    {
        world.mobs[conn].last_time = i32::from_le_bytes([mbytes[8], mbytes[9], mbytes[10], mbytes[11]]);
        world.mobs[conn].last_x = i32::from(i16::from_le_bytes([mbytes[12], mbytes[13]]));
        world.mobs[conn].last_y = i32::from(i16::from_le_bytes([mbytes[14], mbytes[15]]));
        world.mobs[conn].last_speed = i32::from_le_bytes([mbytes[20], mbytes[21], mbytes[22], mbytes[23]]);
    }
    world.mobs[conn].target_x = tx;
    world.mobs[conn].target_y = ty;
    if let Some(soa) = world.soa.as_deref_mut() {
        soa.set_pos(conn, tx, ty);
    }
}
