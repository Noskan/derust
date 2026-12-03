//! Spatial AOI 33×33 grid multicast and party grid broadcast (`SendFunc.cpp`).

#[path = "grid_move.rs"]
mod grid_move;

pub use grid_move::grid_multicast_move;

use crate::entities::progression::check_get_level;
use crate::entities::{get_pk_point, set_pk_point};
use crate::packets::builders::build_create_mob;
use crate::packets::{wr_i32, wr_i64, wr_u16};
use crate::tables::item_tables::CLASS_MASTER_MORTAL;
use crate::tables::{
    HALFGRIDX, HALFGRIDY, MAX_GRIDX, MAX_GRIDY, MAX_ITEM, MAX_MOB, MAX_PARTY, MAX_USER, MOB_EMPTY,
    MSG_CNF_MOB_KILL_OPCODE, MSG_CREATE_MOB_OPCODE, NN_1_QUARTERS_BONUS, NN_2_QUARTERS_BONUS, NN_3_QUARTERS_BONUS,
    NN_LEVEL_UP, USER_PLAY, VIEWGRIDX, VIEWGRIDY,
};

use super::unicast::{
    send_client_message, send_create_item, send_create_mob, send_emotion, send_etc, send_pk_info, send_score,
};
use super::{DispatchSink, DispatchWorld, user_play_ok};

#[inline]
pub(crate) fn aoi_bounds(cx: i32, cy: i32) -> (i32, i32, i32, i32) {
    let sx = (cx - HALFGRIDX).max(0);
    let sy = (cy - HALFGRIDY).max(0);
    let ex = (cx - HALFGRIDX + VIEWGRIDX).min(MAX_GRIDX as i32);
    let ey = (cy - HALFGRIDY + VIEWGRIDY).min(MAX_GRIDY as i32);
    (sx, sy, ex, ey)
}

#[inline]
fn visit_grid_mob_cell(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    x: i32,
    y: i32,
    tmob: usize,
    titem: usize,
) {
    if tmob > 0 && tmob < MAX_MOB && tmob != conn && tmob < world.mobs.len() {
        if world.mobs[tmob].mode == MOB_EMPTY {
            world.mob_grid.set(x, y, 0);
        } else {
            send_create_mob(world, sink, conn, tmob, 0);
            send_pk_info(world, sink, conn, tmob);
        }
    }
    if titem > 0 && titem < MAX_ITEM && titem < world.ground_items.len() {
        if world.ground_items[titem].mode != 0 {
            send_create_item(world, sink, conn, titem, 0);
        } else {
            world.item_grid.set(x, y, 0);
        }
    }
}

/// Sends every entity and ground item in `conn`'s 33×33 view window (`SendFunc.cpp::SendGridMob`).
pub fn send_grid_mob(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= world.mobs.len() {
        return;
    }
    let (sx1, sy1, sx2, sy2) = aoi_bounds(world.mobs[conn].target_x, world.mobs[conn].target_y);
    let use_soa = world.soa.is_some();

    for y in sy1..sy2 {
        if use_soa
            && let Some(mrow) = world.mob_grid.row_slice(y, sx1, sx2)
            && let Some(irow) = world.item_grid.row_slice(y, sx1, sx2)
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
                    let tmob = usize::from(mc[lane]);
                    let titem = usize::from(ic[lane]);
                    if tmob != 0 || titem != 0 {
                        visit_grid_mob_cell(world, sink, conn, sx1 + (ci * 8 + lane) as i32, y, tmob, titem);
                    }
                }
            }
            let base = mchunks.len() * 8;
            for (lane, (&mc, &ic)) in mrem.iter().zip(irem).enumerate() {
                let tmob = usize::from(mc);
                let titem = usize::from(ic);
                if tmob != 0 || titem != 0 {
                    visit_grid_mob_cell(world, sink, conn, sx1 + (base + lane) as i32, y, tmob, titem);
                }
            }
            continue;
        }

        for x in sx1..sx2 {
            let tmob = usize::from(world.mob_grid.get(x, y));
            let titem = usize::from(world.item_grid.get(x, y));
            if tmob != 0 || titem != 0 {
                visit_grid_mob_cell(world, sink, conn, x, y, tmob, titem);
            }
        }
    }
}

/// Broadcasts packet around `(tx, ty)` skipping `skip`, handling `_MSG_CreateMob` & `_MSG_CNFMobKill` (`GridMulticast(tx, ty)`).
#[inline(never)]
pub fn grid_multicast_pos(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    tx: i32,
    ty: i32,
    msg: &mut [u8],
    skip: usize,
) {
    let (sx1, sy1, sx2, sy2) = aoi_bounds(tx, ty);
    let msg_type = if msg.len() >= 6 {
        i16::from_le_bytes([msg[4], msg[5]])
    } else {
        0
    };
    let use_soa = world.soa.is_some();

    if msg_type == MSG_CREATE_MOB_OPCODE && msg.len() >= 232 {
        let px = i16::from_le_bytes([msg[12], msg[13]]) as i32;
        let py = i16::from_le_bytes([msg[14], msg[15]]) as i32;
        if (896..=1150).contains(&px) && (1405..=1538).contains(&py) {
            wr_u16(msg, 34 + 2, 3505);
            msg[186 + 1] = 0;
            wr_u16(msg, 34 + 30, 3999);
            msg[186 + 15] = 0;
        }
    }

    if msg_type != MSG_CNF_MOB_KILL_OPCODE {
        let mob_limit = world.mobs.len().min(MAX_USER);
        for y in sy1..sy2 {
            if let Some(row) = world.mob_grid.row_slice(y, sx1, sx2) {
                if use_soa {
                    let (chunks, rem) = row.as_chunks::<8>();
                    for c in chunks {
                        if *c == [0; 8] {
                            continue;
                        }
                        for &cell in c {
                            let tmob = usize::from(cell);
                            if tmob > 0 && tmob != skip && tmob < mob_limit && world.mobs[tmob].mode != MOB_EMPTY {
                                let _ = sink.send_message(tmob, msg, false);
                            }
                        }
                    }
                    for &cell in rem {
                        let tmob = usize::from(cell);
                        if tmob > 0 && tmob != skip && tmob < mob_limit && world.mobs[tmob].mode != MOB_EMPTY {
                            let _ = sink.send_message(tmob, msg, false);
                        }
                    }
                } else {
                    for &cell in row {
                        let tmob = usize::from(cell);
                        if tmob > 0 && tmob != skip && tmob < mob_limit && world.mobs[tmob].mode != MOB_EMPTY {
                            let _ = sink.send_message(tmob, msg, false);
                        }
                    }
                }
                continue;
            }
            for x in sx1..sx2 {
                let tmob = usize::from(world.mob_grid.get(x, y));
                if tmob > 0 && tmob != skip && tmob < mob_limit && world.mobs[tmob].mode != MOB_EMPTY {
                    let _ = sink.send_message(tmob, msg, false);
                }
            }
        }
        return;
    }

    for y in sy1..sy2 {
        if use_soa && let Some(row) = world.mob_grid.row_slice(y, sx1, sx2) {
            let mut tmp = [0u16; VIEWGRIDX as usize];
            let span = row.len().min(tmp.len());
            tmp[..span].copy_from_slice(&row[..span]);
            let (chunks, rem) = tmp[..span].as_chunks::<8>();
            for c in chunks {
                if *c == [0; 8] {
                    continue;
                }
                for &cell in c {
                    visit_pos_cell(world, sink, usize::from(cell), skip, msg, msg_type);
                }
            }
            for &cell in rem {
                if cell != 0 {
                    visit_pos_cell(world, sink, usize::from(cell), skip, msg, msg_type);
                }
            }
            continue;
        }
        for x in sx1..sx2 {
            let tmob = usize::from(world.mob_grid.get(x, y));
            if tmob != 0 {
                visit_pos_cell(world, sink, tmob, skip, msg, msg_type);
            }
        }
    }
}

#[inline]
fn visit_pos_cell(
    world: &mut DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    tmob: usize,
    skip: usize,
    msg: &mut [u8],
    msg_type: i16,
) {
    if tmob == 0 || tmob == skip || tmob >= MAX_USER || tmob >= world.mobs.len() || world.mobs[tmob].mode == MOB_EMPTY {
        return;
    }
    if msg_type == MSG_CNF_MOB_KILL_OPCODE && msg.len() >= 32 {
        let exp = world.mobs[tmob].mob.exp;
        let hold = world.mobs[tmob].extra.hold;
        wr_i32(msg, 12, hold);
        wr_i64(msg, 24, exp);
        let seg = check_get_level(
            &mut world.mobs[tmob],
            tmob,
            world.users,
            world.npc_gen_resists,
            world.item_list,
            world.soa.is_some(),
        );
        let new_clan = world.mobs[tmob].mob.clan;
        if let Some(soa) = world.soa.as_deref_mut() {
            soa.set_clan(tmob, new_clan);
        }
        if (1..=4).contains(&seg) {
            let str_id = match seg {
                4 => {
                    sink.on_set_circlet_sub_god(tmob);
                    NN_LEVEL_UP
                }
                3 => NN_3_QUARTERS_BONUS,
                2 => NN_2_QUARTERS_BONUS,
                _ => NN_1_QUARTERS_BONUS,
            };
            let mut txt_buf = [0u8; 128];
            let txt_src = world.lang.get_raw(str_id).unwrap_or(b"");
            let txt_len = txt_src.len().min(txt_buf.len());
            txt_buf[..txt_len].copy_from_slice(&txt_src[..txt_len]);
            send_client_message(world, sink, tmob, &txt_buf[..txt_len]);
            if seg == 4 && world.mobs[tmob].extra.class_master == CLASS_MASTER_MORTAL {
                sink.on_do_item_level(tmob);
            }
            send_score(world, sink, tmob);
            send_emotion(world, sink, tmob, 14, 3);
            if seg == 4 {
                send_etc(world, sink, tmob);
                let pk = get_pk_point(world.mobs, tmob) + 5;
                set_pk_point(world.mobs, tmob, pk);
                let (cm, _) = build_create_mob(world.mobs, tmob, world.current_time, world.br_state);
                let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
                let (ux, uy) = (world.mobs[tmob].target_x, world.mobs[tmob].target_y);
                grid_multicast_pos(world, sink, ux, uy, &mut raw, 0);
            }
        }
    }
    let _ = sink.send_message(tmob, msg, false);
}

/// Broadcasts party-visible packet to non-party members in 33×33 AOI + all online party members (`PartyGridMulticast`).
pub fn party_grid_multicast(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    tx: i32,
    ty: i32,
    msg: &[u8],
    skip: usize,
    leader_conn: usize,
) {
    let (sx1, sy1, sx2, sy2) = aoi_bounds(tx, ty);
    let use_soa = world.soa.is_some();

    for y in sy1..sy2 {
        if use_soa && let Some(row) = world.mob_grid.row_slice(y, sx1, sx2) {
            let (chunks, rem) = row.as_chunks::<8>();
            for c in chunks {
                if *c == [0; 8] {
                    continue;
                }
                for &cell in c {
                    let tm = usize::from(cell);
                    if tm > 0
                        && tm < MAX_USER
                        && tm != leader_conn
                        && tm != skip
                        && tm < world.mobs.len()
                        && (leader_conn == 0 || world.mobs[tm].leader != leader_conn as i32)
                        && world.mobs[tm].mode != MOB_EMPTY
                        && world.users[tm].mode == USER_PLAY
                        && world.users[tm].sock_active
                        && world.users[tm].party_chat == 0
                    {
                        let _ = sink.send_message(tm, msg, false);
                    }
                }
            }
            for &cell in rem {
                let tm = usize::from(cell);
                if tm > 0
                    && tm < MAX_USER
                    && tm != leader_conn
                    && tm != skip
                    && tm < world.mobs.len()
                    && (leader_conn == 0 || world.mobs[tm].leader != leader_conn as i32)
                    && world.mobs[tm].mode != MOB_EMPTY
                    && world.users[tm].mode == USER_PLAY
                    && world.users[tm].sock_active
                    && world.users[tm].party_chat == 0
                {
                    let _ = sink.send_message(tm, msg, false);
                }
            }
            continue;
        }
        for x in sx1..sx2 {
            let tm = usize::from(world.mob_grid.get(x, y));
            if tm == 0 || tm == leader_conn || tm >= world.mobs.len() {
                continue;
            }
            if (leader_conn == 0 || world.mobs[tm].leader != leader_conn as i32)
                && world.mobs[tm].mode != MOB_EMPTY
                && tm < MAX_USER
                && tm != skip
                && world.users[tm].party_chat == 0
                && world.users[tm].mode == USER_PLAY
                && world.users[tm].sock_active
            {
                let _ = sink.send_message(tm, msg, false);
            }
        }
    }

    if user_play_ok(world.users, leader_conn) && leader_conn < world.mobs.len() {
        if leader_conn != skip {
            let _ = sink.send_message(leader_conn, msg, false);
        }
        for &raw in world.mobs[leader_conn].party_list.iter().take(MAX_PARTY) {
            let pc = raw as usize;
            if raw <= 0 || pc >= MAX_USER || pc == skip || pc >= world.users.len() {
                continue;
            }
            if world.users[pc].mode != USER_PLAY || world.users[pc].party_chat != 0 || !world.users[pc].sock_active {
                continue;
            }
            if !sink.send_message(pc, msg, false) {
                sink.on_close_user(pc);
            }
        }
    }
}
