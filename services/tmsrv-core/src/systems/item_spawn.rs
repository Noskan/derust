//! Ground item allocation, creation, gate height updates, decay, and carry insertion (`ItemSpawnSystem.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchSink;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_item};
use crate::items::ability::get_item_ability;
use crate::items::clear_item;
use crate::items::inventory::{carry_usable, next_carry, update_item};
use crate::items::stack::{is_stackable_item, stack_item_in_carry};
use crate::packets::send_packets::encode_standard_parm;
use crate::packets::{MSG_CREATE_ITEM_SIZE, MsgCreateItem, wr_i32};
use crate::systems::item_spawn_soa::{GroundItemSoA, ItemSpawnContext, ItemSpawnSink, for_each_decay_segment};
use crate::tables::effects::EF_KEYID;
use crate::tables::item_list::ItemList;
use crate::tables::item_spawn_tables::{EF_GROUND, NN_YOU_HAVE_NO_SPACE_TO_TRADE};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{
    ESCENE_FIELD, MAX_CARRY, MAX_ITEM, MAX_ITEMLIST, MAX_USER, MSG_CREATE_ITEM_OPCODE, MSG_DECAY_ITEM_OPCODE,
    STATE_OPEN, USER_PLAY,
};
use crate::world::terrain::HeightMap;

/// Linear scan for the first empty ground-item slot (`Server.cpp::GetEmptyItem`).
#[must_use]
#[inline]
pub fn get_empty_item_scalar(ground_items: &[crate::entities::GroundItem]) -> usize {
    let limit = ground_items.len().min(MAX_ITEM);
    for (i, g) in ground_items.iter().enumerate().take(limit).skip(1) {
        if g.mode == 0 {
            return i;
        }
    }
    0
}

/// Allocates the first empty ground-item slot using `GroundItemSoA` when present.
#[must_use]
#[inline]
pub fn get_empty_item(ctx: &ItemSpawnContext<'_, '_>) -> usize {
    if ctx.use_soa
        && let Some(soa) = ctx.item_soa.as_deref()
    {
        return soa.find_empty_item(ctx.world.ground_items.len());
    }
    get_empty_item_scalar(ctx.world.ground_items)
}

/// Inserts `item` into player `conn`'s carry inventory, auto-stacking stackable items when `b_stack` is true (`PutItem`).
pub fn put_item(
    ctx: &mut ItemSpawnContext<'_, '_>,
    sink: &mut dyn ItemSpawnSink,
    conn: usize,
    item: &Item,
    b_stack: bool,
) -> bool {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.world.users.len() || conn >= ctx.world.mobs.len() {
        return false;
    }
    if ctx.world.users[conn].mode != USER_PLAY || item.index <= 0 {
        return false;
    }
    if b_stack && is_stackable_item(item.index) {
        let mut modified = Vec::with_capacity(MAX_CARRY);
        let Some(count) = stack_item_in_carry(&mut ctx.world.mobs[conn].mob.carry, item, &mut modified) else {
            if let Some(raw) = ctx.world.lang.get_raw(NN_YOU_HAVE_NO_SPACE_TO_TRADE) {
                let msg = raw.to_vec();
                send_client_message(ctx.world, sink, conn, &msg);
            }
            return false;
        };
        for &slot in modified.iter().take(count) {
            let copy = ctx.world.mobs[conn].mob.carry[slot];
            send_item(ctx.world, sink, conn, ITEM_PLACE_CARRY, slot as i32, &copy);
        }
        return true;
    }

    let mut pos = 0usize;
    while pos < MAX_CARRY - 4 {
        if ctx.world.mobs[conn].mob.carry[pos].index == 0 {
            break;
        }
        pos = next_carry(&ctx.world.mobs[conn].mob.carry, pos);
    }
    if carry_usable(&ctx.world.mobs[conn].mob.carry, pos as i32) {
        ctx.world.mobs[conn].mob.carry[pos] = *item;
        let copy = ctx.world.mobs[conn].mob.carry[pos];
        send_item(ctx.world, sink, conn, ITEM_PLACE_CARRY, pos as i32, &copy);
        true
    } else {
        if let Some(raw) = ctx.world.lang.get_raw(NN_YOU_HAVE_NO_SPACE_TO_TRADE) {
            let msg = raw.to_vec();
            send_client_message(ctx.world, sink, conn, &msg);
        }
        false
    }
}

struct GroundSpawnParams {
    rotate: i32,
    mode: i32,
    state: i32,
    delay: i32,
    pkt_height: u8,
}

fn spawn_ground_item_inner(
    ctx: &mut ItemSpawnContext<'_, '_>,
    sink: &mut dyn ItemSpawnSink,
    mut x: i32,
    mut y: i32,
    item: &Item,
    params: GroundSpawnParams,
) -> bool {
    if item.index <= 0 || (item.index as usize) >= MAX_ITEMLIST {
        return false;
    }
    ctx.world.item_grid.find_empty(&mut x, &mut y, ctx.world.heights);
    if ctx.world.item_grid.get(x, y) != 0 {
        return false;
    }
    let empty = get_empty_item(ctx);
    if empty == 0 || empty >= ctx.world.ground_items.len() {
        return false;
    }

    let grid_charge = get_item_ability(item, EF_GROUND, ctx.world.item_list);
    let cell_h = i32::from(ctx.world.heights.get(x, y).unwrap_or(0));
    {
        let g = &mut ctx.world.ground_items[empty];
        g.mode = params.mode;
        g.pos_x = x;
        g.pos_y = y;
        g.item = *item;
        g.rotate = params.rotate;
        g.state = params.state;
        g.delay = params.delay;
        g.decay = 0;
        g.grid_charge = grid_charge;
        g.height = cell_h;
    }
    if let Some(soa) = ctx.item_soa.as_deref_mut() {
        soa.sync_slot(empty, &ctx.world.ground_items[empty]);
    }
    ctx.world.item_grid.set(x, y, empty as u16);

    let msg = MsgCreateItem {
        id: ESCENE_FIELD,
        client_tick: ctx.world.current_time,
        grid_x: x as u16,
        grid_y: y as u16,
        item_id: (empty + 10_000) as u16,
        item: *item,
        rotate: params.rotate as u8,
        state: params.state as u8,
        height: params.pkt_height,
        create: 0,
        owner: 0,
    };
    let mut raw: [u8; MSG_CREATE_ITEM_SIZE] = msg.encode(MSG_CREATE_ITEM_OPCODE);
    grid_multicast_pos(ctx.world, sink, x, y, &mut raw, 0);
    true
}

/// Drops `item` on the ground around `(x, y)` and broadcasts `MSG_CreateItem` (`CreateItem`).
pub fn create_item(
    ctx: &mut ItemSpawnContext<'_, '_>,
    sink: &mut dyn ItemSpawnSink,
    x: i32,
    y: i32,
    item: &Item,
    rotate: i32,
    create: i32,
) -> bool {
    let pkt_height = if create == 2 { 52 } else { 0 };
    spawn_ground_item_inner(
        ctx,
        sink,
        x,
        y,
        item,
        GroundSpawnParams {
            rotate,
            mode: 1,
            state: STATE_OPEN,
            delay: 90,
            pkt_height,
        },
    )
}

/// Spawns a non-decaying treasure chest (`mode = 2`) at `(x, y)` (`CreateTreasureBox`).
pub fn create_treasure_box(
    ctx: &mut ItemSpawnContext<'_, '_>,
    sink: &mut dyn ItemSpawnSink,
    x: i32,
    y: i32,
    item: &Item,
    rotate: i32,
    state: i32,
) -> bool {
    spawn_ground_item_inner(
        ctx,
        sink,
        x,
        y,
        item,
        GroundSpawnParams {
            rotate,
            mode: 2,
            state,
            delay: 0,
            pkt_height: 52,
        },
    )
}

/// Updates an interactive world gate/object's height footprint and state (`ItemSpawnSystem.cpp::UpdateItem`).
pub fn update_world_item(
    ground_items: &mut [crate::entities::GroundItem],
    heights: &mut HeightMap,
    item_list: &ItemList,
    _sink: &mut dyn ItemSpawnSink,
    gate: usize,
    state: i32,
    out_height: &mut i32,
) -> i32 {
    if gate >= ground_items.len() {
        return 0;
    }
    let (grid_charge, cur_state, pos_x, pos_y, rotate) = {
        let g = &ground_items[gate];
        (g.grid_charge, g.state, g.pos_x, g.pos_y, g.rotate)
    };
    let Some(next_h) = update_item(
        grid_charge,
        cur_state,
        state,
        pos_x,
        pos_y,
        heights,
        rotate.max(0) as usize,
    ) else {
        return 0;
    };
    *out_height = next_h;
    ground_items[gate].state = state;
    ground_items[gate].height = next_h;
    ground_items[gate].delay = 0;

    let _ = get_item_ability(&ground_items[gate].item, EF_KEYID, item_list);
    1
}

#[inline]
fn decay_slot(ctx: &mut ItemSpawnContext<'_, '_>, sink: &mut dyn DispatchSink, slot: usize) {
    if slot >= ctx.world.ground_items.len() {
        return;
    }
    let (mode, idx, delay, decay, px, py) = {
        let g = &ctx.world.ground_items[slot];
        (g.mode, g.item.index, g.delay, g.decay, g.pos_x, g.pos_y)
    };
    if idx == 1727 || mode == 0 || mode == 2 {
        return;
    }
    if delay >= 1 {
        ctx.world.ground_items[slot].delay = delay - 1;
        return;
    }
    if decay != -1 {
        clear_item(&mut ctx.world.ground_items[slot].item);
        // Preserves C++ transposed `pItemGrid[itemPosX][itemPosY] = 0` safely within bounds.
        ctx.world.item_grid.set(py, px, 0);
        ctx.world.ground_items[slot].mode = 0;
        let mut raw = encode_standard_parm(
            MSG_DECAY_ITEM_OPCODE,
            ESCENE_FIELD,
            ctx.world.current_time,
            (slot + 10_000) as i32,
        );
        wr_i32(&mut raw, 12, (slot + 10_000) as i32);
        grid_multicast_pos(ctx.world, sink, px, py, &mut raw, 0);
    }
}

/// Decrements ground-item decay timers and clears expired slots (`ItemSpawnSystem.cpp::ProcessDecayItem`).
pub fn process_decay_item(ctx: &mut ItemSpawnContext<'_, '_>, sink: &mut dyn ItemSpawnSink) {
    if ctx.use_soa && ctx.item_soa.is_some() {
        let max_len = ctx.world.ground_items.len().min(MAX_ITEM);
        let next_cnt = for_each_decay_segment(ctx.state.item_count, ctx.state.dw_init_item, max_len, |lo, hi| {
            let limit = ctx.item_soa.as_deref().map_or(0, GroundItemSoA::limit);
            if limit == 0 || hi < lo {
                return;
            }
            let lo = lo.max(1);
            let hi = hi.min(limit - 1);
            if lo > hi {
                return;
            }
            for w in (lo >> 6)..=(hi >> 6) {
                let mut word = ctx
                    .item_soa
                    .as_deref()
                    .map_or(0, |soa| soa.masked_decay_word(w, lo, hi));
                while word != 0 {
                    let slot = (w << 6) + word.trailing_zeros() as usize;
                    word &= word - 1;
                    decay_slot(ctx, sink, slot);
                    if let Some(soa) = ctx.item_soa.as_deref_mut()
                        && ctx.world.ground_items[slot].mode == 0
                    {
                        soa.sync_slot(slot, &ctx.world.ground_items[slot]);
                    }
                }
            }
        });
        ctx.state.item_count = next_cnt;
        return;
    }

    let mut i = 0i32;
    while i < ctx.state.item_count {
        ctx.state.item_count += 1;
        if ctx.state.item_count >= MAX_ITEM as i32 {
            ctx.state.item_count = ctx.state.dw_init_item + 1;
        }
        let slot = ctx.state.item_count;
        if slot >= 0 && (slot as usize) < ctx.world.ground_items.len() {
            decay_slot(ctx, sink, slot as usize);
            if let Some(soa) = ctx.item_soa.as_deref_mut()
                && ctx.world.ground_items[slot as usize].mode == 0
            {
                soa.sync_slot(slot as usize, &ctx.world.ground_items[slot as usize]);
            }
        }
        i += 1;
    }
}

/// Re-exports `GroundItemSoA` so callers only need `systems::item_spawn`.
pub fn sync_ground_soa(soa: &mut GroundItemSoA, ground_items: &[crate::entities::GroundItem]) {
    soa.sync_from_world(ground_items);
}
