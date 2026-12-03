//! Gate and world-object subcommands of `+set` (`level >= 8`) split for module cohesion (`imple.cpp:263-427`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::entities::GroundItem;
use crate::packets::MsgCreateItem;
use crate::packets::builders::build_create_item;
use crate::packets::send_packets::MsgUpdateItem;
use crate::systems::imple_state::{
    ARMIA_GATE_ITEM_INDEX, ImpleContext, ImpleSink, ParsedImpleCmd, STATE_CLOSED, STATE_LOCKED, STATE_OPEN,
    send_imple_msg,
};
use crate::tables::spawn_tables::MSG_UPDATE_ITEM_OPCODE;
use crate::tables::{ESCENE_FIELD, MAX_GUILDZONE, MAX_ITEM, MSG_CREATE_ITEM_OPCODE};

fn emit_create_item_at(ctx: &mut ImpleContext<'_, '_, '_>, sink: &mut dyn ImpleSink, gate: usize, px: i32, py: i32) {
    let gz_charge: [(i32, i32); MAX_GUILDZONE] = std::array::from_fn(|k| {
        (
            ctx.sess.world.state.guild_zones[k].charge_count,
            ctx.sess.world.state.guild_zones[k].charge_guild,
        )
    });
    let mut msg = build_create_item(
        ctx.sess.world.ground_items,
        gate,
        &gz_charge,
        ctx.sess.world.state.server_index,
    );
    msg.client_tick = ctx.sess.world.state.current_time;
    let mut raw = msg.encode(MSG_CREATE_ITEM_OPCODE);
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, px, py, &mut raw, 0));
}

pub(crate) fn find_armia_gate(ctx: &ImpleContext<'_, '_, '_>) -> Option<usize> {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.soa.as_deref()
    {
        return soa.find_item_by_sindex(ARMIA_GATE_ITEM_INDEX);
    }
    let limit = MAX_ITEM.min(ctx.sess.world.ground_items.len());
    ctx.sess.world.ground_items[..limit]
        .iter()
        .position(|g| g.item.index == ARMIA_GATE_ITEM_INDEX)
}

fn update_and_emit_gate(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    gate: usize,
    state: i32,
    delay: Option<i32>,
) {
    if gate >= ctx.sess.world.ground_items.len() {
        return;
    }
    if let Some(d) = delay {
        ctx.sess.world.ground_items[gate].delay = d;
    }
    let mut h = ctx.sess.world.ground_items[gate].height;
    let _ = sink.on_update_world_item(ctx.sess.world.ground_items, gate, state, &mut h);
    ctx.sess.world.ground_items[gate].height = h;
    let (px, py) = (
        ctx.sess.world.ground_items[gate].pos_x,
        ctx.sess.world.ground_items[gate].pos_y,
    );
    emit_create_item_at(ctx, sink, gate, px, py);
}

/// Handles `gate`, `destroygate`, `cgate`, `closearmia`, `openarmia`, `ogate`, `ngate`, and `mgate`.
pub(crate) fn handle_set_world_gate(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    let iv = &p.ival;
    match p.sval1() {
        b"gate" => {
            let mut it = Item::empty();
            it.index = iv[2] as i16;
            let gateid = sink.on_create_ground_item(iv[3] as i32, iv[4] as i32, &it, iv[5] as i32, 1);
            if gateid <= 0 || gateid >= MAX_ITEM as i32 {
                return true;
            }
            let gid = gateid as usize;
            let (g_item, g_state) = (
                ctx.sess.world.ground_items[gid].item,
                ctx.sess.world.ground_items[gid].state as u8,
            );
            let mut raw = MsgCreateItem {
                id: ESCENE_FIELD,
                client_tick: ctx.sess.world.state.current_time,
                grid_x: iv[3] as u16,
                grid_y: iv[4] as u16,
                item_id: (iv[2] as i32 + 10_000) as u16,
                item: g_item,
                rotate: iv[5] as u8,
                state: g_state,
                height: 0,
                create: 0,
                owner: 0,
            }
            .encode(MSG_CREATE_ITEM_OPCODE);
            ctx.sess
                .world
                .with_dispatch(|w| grid_multicast_pos(w, sink, iv[3] as i32, iv[4] as i32, &mut raw, 0));
            send_imple_msg(ctx, sink, conn, b"CREATE GATE");
        }
        b"destroygate" => {
            let gate = iv[2] as usize;
            if gate < ctx.sess.world.ground_items.len() {
                let (px, py) = (
                    ctx.sess.world.ground_items[gate].pos_x,
                    ctx.sess.world.ground_items[gate].pos_y,
                );
                emit_create_item_at(ctx, sink, gate, px, py);
                ctx.sess.world.ground_items[gate] = GroundItem::default();
                if let Some(soa) = ctx.soa.as_deref_mut() {
                    soa.update_item_index(gate, 0);
                }
            }
            send_imple_msg(ctx, sink, conn, b"DESTROY GATE");
        }
        b"cgate" => {
            update_and_emit_gate(ctx, sink, iv[2] as usize, STATE_LOCKED, Some(0));
            send_imple_msg(ctx, sink, conn, b"CLOSED GATE");
        }
        b"closearmia" => {
            let Some(gate) = find_armia_gate(ctx) else {
                return true;
            };
            update_and_emit_gate(ctx, sink, gate, STATE_LOCKED, None);
            send_imple_msg(ctx, sink, conn, b"CLOSED GATE");
        }
        b"openarmia" => {
            let Some(gate) = find_armia_gate(ctx) else {
                return true;
            };
            update_and_emit_gate(ctx, sink, gate, STATE_OPEN, None);
            send_imple_msg(ctx, sink, conn, b"OPEN GATE");
        }
        b"ogate" => {
            let gate = iv[2] as usize;
            if gate < ctx.sess.world.ground_items.len() {
                ctx.sess.world.ground_items[gate].delay = 1;
                let mut h = ctx.sess.world.ground_items[gate].height;
                let _ = sink.on_update_world_item(ctx.sess.world.ground_items, gate, STATE_OPEN, &mut h);
                ctx.sess.world.ground_items[gate].height = h;
                let (px, py, st) = (
                    ctx.sess.world.ground_items[gate].pos_x,
                    ctx.sess.world.ground_items[gate].pos_y,
                    ctx.sess.world.ground_items[gate].state as i16,
                );
                let mut raw = MsgUpdateItem {
                    opcode: MSG_UPDATE_ITEM_OPCODE,
                    id: ESCENE_FIELD,
                    tick: ctx.sess.world.state.current_time,
                    item_id: (iv[2] as i32) + 10_000,
                    state: st,
                    height: 0,
                }
                .encode();
                ctx.sess
                    .world
                    .with_dispatch(|w| grid_multicast_pos(w, sink, px, py, &mut raw, 0));
            }
            send_imple_msg(ctx, sink, conn, b"OPEN GATE");
        }
        b"ngate" => {
            update_and_emit_gate(ctx, sink, iv[2] as usize, STATE_CLOSED, Some(0));
            send_imple_msg(ctx, sink, conn, b"NOTHING GATE");
        }
        b"mgate" => {
            let gate = 45usize;
            if gate < ctx.sess.world.ground_items.len() {
                ctx.sess.world.ground_items[gate].delay = 0;
                let mut h = ctx.sess.world.ground_items[gate].height;
                let _ = sink.on_update_world_item(ctx.sess.world.ground_items, gate, STATE_CLOSED, &mut h);
                ctx.sess.world.ground_items[gate].height = h;
                ctx.sess.world.ground_items[gate].pos_x = iv[2] as i32;
                ctx.sess.world.ground_items[gate].pos_y = iv[3] as i32;
                emit_create_item_at(ctx, sink, gate, iv[2] as i32, iv[3] as i32);
            }
            send_imple_msg(ctx, sink, conn, b"MOVE GATE");
        }
        _ => {}
    }
    false
}
