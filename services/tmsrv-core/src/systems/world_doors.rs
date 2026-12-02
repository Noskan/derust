//! Colosseum/Arena/Castle door controls, Colosseum spawns, and Castle War finish (`WorldEventSystem.cpp`).

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_signal, send_client_signal_parm};
use crate::items::ability::get_item_ability;
use crate::packets::builders::build_create_item;
use crate::packets::send_packets::MsgUpdateItem;
use crate::systems::world_clear::{clear_area, clear_area_guild};
use crate::systems::world_event_state::{WorldEventContext, WorldEventSink, for_each_play_user_mut};
use crate::tables::effects::EF_KEYID;
use crate::tables::spawn_tables::MSG_UPDATE_ITEM_OPCODE;
use crate::tables::world_event_tables::MSG_SEND_CASTLE_STATE_OPCODE;
use crate::tables::{
    ESCENE_FIELD, MAX_GUILDZONE, MAX_ITEMLIST, MAX_MOB, MAX_USER, MOB_EMPTY, MSG_CREATE_ITEM_OPCODE, STATE_OPEN,
};

fn update_door_gate(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    gate: usize,
    state: i32,
    check_keyid_gate: bool,
) {
    if gate >= ctx.ground_items.len() {
        return;
    }
    let idx = ctx.ground_items[gate].item.index;
    if idx <= 0 || (idx as usize) >= MAX_ITEMLIST || ctx.ground_items[gate].state == state {
        return;
    }
    let mut height = 0i32;
    let _ = sink.on_update_world_item(ctx.ground_items, gate, state, &mut height);
    let (px, py, st) = (
        ctx.ground_items[gate].pos_x,
        ctx.ground_items[gate].pos_y,
        ctx.ground_items[gate].state,
    );
    if state == STATE_OPEN {
        let mut pkt = MsgUpdateItem {
            opcode: MSG_UPDATE_ITEM_OPCODE,
            id: ESCENE_FIELD,
            tick: ctx.state.current_time,
            item_id: (gate + 10_000) as i32,
            state: st as i16,
            height: 0,
        }
        .encode();
        ctx.with_dispatch(|w| grid_multicast_pos(w, sink, px, py, &mut pkt, 0));
    } else {
        if check_keyid_gate {
            let keyid = get_item_ability(&ctx.ground_items[gate].item, EF_KEYID, ctx.item_list);
            if keyid == 15 {
                sink.on_create_mob(b"GATE", px, py, b"npc", 0);
            }
        }
        let gz_charge: [(i32, i32); MAX_GUILDZONE] = std::array::from_fn(|k| {
            (
                ctx.state.guild_zones[k].charge_count,
                ctx.state.guild_zones[k].charge_guild,
            )
        });
        let mut msg = build_create_item(ctx.ground_items, gate, &gz_charge, ctx.state.server_index);
        msg.client_tick = ctx.state.current_time;
        let mut raw = msg.encode(MSG_CREATE_ITEM_OPCODE);
        ctx.with_dispatch(|w| grid_multicast_pos(w, sink, px, py, &mut raw, 0));
    }
    ctx.ground_items[gate].delay = 0;
}

/// Opens/closes main Colosseum gates `12..=13` (`SetColoseumDoor`).
pub fn set_coloseum_door(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, state: i32) {
    for gate in 12..14 {
        update_door_gate(ctx, sink, gate, state, false);
    }
}

/// Opens/closes secondary Colosseum gates `14..=18` (`SetColoseumDoor2`).
pub fn set_coloseum_door2(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, state: i32) {
    for gate in 14..19 {
        update_door_gate(ctx, sink, gate, state, false);
    }
}

/// Spawns `4 + (W2Rand() % 4)` Colosseum wave monsters (`GenerateColoseum`).
pub fn generate_coloseum(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, init_id: i32) {
    let max_spawn = 4 + (i32::from(ctx.rng.next_u16()) % 4);
    for _ in 0..max_spawn {
        sink.on_generate_mob(init_id, 0, 0);
    }
}

/// Deletes living Colosseum wave monsters (`generate_index` in `0,1,2,5,6,7`) (`DeleteColoseum`).
pub fn delete_coloseum(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink) {
    let is_colo = |g: i32| matches!(g, 0 | 1 | 2 | 5 | 6 | 7);
    if ctx.use_soa && ctx.event_soa.is_some() {
        let mut idx = 0usize;
        while let Some(raw) = ctx.event_soa.as_deref().and_then(|s| s.active_npcs.get(idx).copied()) {
            let i = usize::from(raw);
            let m = &ctx.mobs[i];
            if m.mode != MOB_EMPTY && m.mob.current_score.hp > 0 && is_colo(m.generate_index) {
                ctx.delete_npc(sink, i, 2);
            } else {
                idx += 1;
            }
        }
        return;
    }
    for i in MAX_USER..MAX_MOB.min(ctx.mobs.len()) {
        let m = &ctx.mobs[i];
        if m.mode == MOB_EMPTY || m.mob.current_score.hp <= 0 {
            continue;
        }
        if is_colo(m.generate_index) {
            ctx.delete_npc(sink, i, 2);
        }
    }
}

/// Updates Arena gates across guild zones `0..valid_guild` excluding zone `4` (`SetArenaDoor`).
pub fn set_arena_door(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, state: i32) {
    let vg = ctx.state.valid_guild.clamp(0, MAX_GUILDZONE as i32);
    for i in 0..vg {
        if i == 4 {
            continue;
        }
        for j in 0..3 {
            let gate = (3 * i + j + 1) as usize;
            update_door_gate(ctx, sink, gate, state, false);
        }
    }
}

/// Updates Noatum Castle gates `36..=39` (`SetCastleDoor`).
pub fn set_castle_door(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, state: i32) {
    for gate in 36..40 {
        update_door_gate(ctx, sink, gate, state, true);
    }
}

/// Ends Noatum Castle War: opens gates, clears non-owners, notifies clients, removes guards (`FinishCastleWar`).
pub fn finish_castle_war(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink) {
    set_castle_door(ctx, sink, 1);
    let owner = ctx.state.guild_zones[4].charge_guild;
    clear_area_guild(ctx, sink, 1036, 1672, 1144, 1764, owner);
    ctx.state.castle_state = 0;

    let cs = ctx.state.castle_state;
    for_each_play_user_mut(ctx, |ctx, i| {
        ctx.with_dispatch(|w| send_client_signal(w, sink, i, MSG_SEND_CASTLE_STATE_OPCODE, cs as i16));
    });
    for_each_play_user_mut(ctx, |ctx, i| {
        ctx.with_dispatch(|w| send_client_signal_parm(w, sink, i, ESCENE_FIELD, MSG_SEND_CASTLE_STATE_OPCODE, cs));
    });

    if ctx.use_soa && ctx.event_soa.is_some() {
        let mut idx = 0usize;
        while let Some(raw) = ctx.event_soa.as_deref().and_then(|s| s.active_npcs.get(idx).copied()) {
            let i = usize::from(raw);
            if ctx.mobs[i].mode != MOB_EMPTY && ctx.mobs[i].mob.equip[0].index == 219 {
                ctx.delete_npc(sink, i, 2);
            } else {
                idx += 1;
            }
        }
    } else {
        for i in MAX_USER..MAX_MOB.min(ctx.mobs.len()) {
            if ctx.mobs[i].mode != MOB_EMPTY && ctx.mobs[i].mob.equip[0].index == 219 {
                ctx.delete_npc(sink, i, 2);
            }
        }
    }
    clear_area(ctx, sink, 1036, 1672, 1144, 1764);
}
