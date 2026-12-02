//! Dungeon, boss, Water, and Carta event hooks inside `MobKilled_Drops.cpp`.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::{mapa_multicast, send_notice, send_notice_area};
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::send_client_signal_parm;
use crate::loaders::language::LangArg;
use crate::packets::send_packets::{MsgUpdateItem, encode_guild_info, encode_standard_parm};
use crate::systems::castle_zakum::castle_mob_killed;
use crate::systems::mob_killed_pista::handle_pista_and_rvr;
use crate::systems::mob_killed_state::{
    MobKilledContext, MobKilledSink, cstr_slice, cstr_string, party_leader_or_self, user_in_play,
};
use crate::systems::spawn_generate::generate_mob;
use crate::systems::spawn_soa::SpawnSoA;
use crate::tables::mob_killed_tables::{
    CARTA_POS, NIGHTMARE_A_END, NIGHTMARE_A_INITIAL, NIGHTMARE_M_END, NIGHTMARE_M_INITIAL, NIGHTMARE_N_END,
    NIGHTMARE_N_INITIAL, NN_KING1_KILLED, NN_KING2_KILLED, ORC_GUERREIRO, REI_GLANTUAR, REI_HARABARD,
    SECRET_ROOM_A_SALA1_MOB_1, SECRET_ROOM_M_SALA1_MOB_1, SECRET_ROOM_N_SALA1_MOB_1, SN_END_KHEPRA, TORRE_NOATUM1,
    TORRE_NOATUM3, WATER_A_INITIAL, WATER_M_INITIAL, WATER_N_INITIAL,
};
use crate::tables::spawn_tables::{MSG_GUILD_INFO_OPCODE, MSG_START_TIME_OPCODE, MSG_UPDATE_ITEM_OPCODE};
use crate::tables::{ESCENE_FIELD, KEFRA_BOSS, MAX_GRIDX, MAX_GRIDY, MAX_ITEM, MAX_PARTY, MAX_USER};

/// Handles Kefra boss kill guild fame, DB packet, global notice, config write, and 3,540-cell drop scan.
pub(crate) fn handle_kefra_kill(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
) {
    if ctx.spawn.world.mobs[target].generate_index != KEFRA_BOSS {
        return;
    }
    let us_guild = usize::from(ctx.spawn.world.mobs[conn].mob.guild);
    if us_guild != 0 {
        let mut gname = [0u8; 32];
        ctx.spawn
            .world
            .guild_names
            .get_guild_name_into(ctx.spawn.world.server_group, us_guild as u16, &mut gname);
        ctx.state.kefra_live = us_guild as i32;
        if let Some(info) = ctx.spawn.guild_info.get_mut(us_guild) {
            info.fame = info.fame.saturating_add(100);
            let pkt = encode_guild_info(
                MSG_GUILD_INFO_OPCODE,
                conn as i16,
                ctx.spawn.world.current_time,
                us_guild as i32,
                info,
            );
            sink.on_db_send_packet(&pkt);
        }
        let msg = ctx
            .spawn
            .world
            .lang
            .format(SN_END_KHEPRA, &[LangArg::Str(cstr_slice(&gname))]);
        send_notice(ctx.spawn.world, sink, &msg);
        sink.on_write_game_config();
    } else {
        ctx.state.kefra_live = 1;
        let msg = ctx.spawn.world.lang.format(SN_END_KHEPRA, &[LangArg::Str(b"UoW")]);
        send_notice(ctx.spawn.world, sink, &msg);
        sink.on_write_game_config();
    }

    if ctx.spawn.spawn_soa.is_some() {
        let mut hits = Vec::with_capacity(64);
        SpawnSoA::scan_rect_npcs(
            ctx.spawn.world.mob_grid,
            ctx.spawn.world.mobs.len(),
            2335,
            3896,
            2394,
            3954,
            &mut hits,
        );
        for _ in hits {
            let itemrand = usize::from(ctx.spawn.rng.next_u16()) % 60;
            let item = ctx.spawn.world.mobs[target].mob.carry[itemrand];
            sink.on_put_item(conn, &item, true);
        }
    } else {
        for xx in 2335..2395 {
            for yy in 3896..3955 {
                let tmob = usize::from(ctx.spawn.world.mob_grid.get(xx, yy));
                if tmob < MAX_USER {
                    continue;
                }
                let itemrand = usize::from(ctx.spawn.rng.next_u16()) % 60;
                let item = ctx.spawn.world.mobs[target].mob.carry[itemrand];
                sink.on_put_item(conn, &item, true);
            }
        }
    }
    let kname = cstr_string(&ctx.spawn.world.mobs[conn].mob.mob_name);
    sink.on_user_log("etc,kefra killed", &kname, 0);
}

/// Handles Noatum castle gate opening (`equip[0] == 220`); returns `true` on early OOB abort.
pub(crate) fn handle_noatum_gate(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
) -> bool {
    let (tx, ty) = (
        ctx.spawn.world.mobs[target].target_x,
        ctx.spawn.world.mobs[target].target_y,
    );
    if tx < 0 || tx >= MAX_GRIDX as i32 || ty < 0 || ty >= MAX_GRIDY as i32 {
        sink.on_user_log("err,no castle gate to open pos", "-system", 0);
        return true;
    }
    let item_id = usize::from(ctx.spawn.world.item_grid.get(tx, ty));
    if item_id < MAX_ITEM && ctx.spawn.world.ground_items[item_id].mode != 0 {
        let mut height = 0;
        let updated = sink.on_update_item(item_id, 1, &mut height);
        if updated != 0 {
            ctx.spawn.world.ground_items[item_id].state = 1;
            ctx.spawn.world.ground_items[item_id].height = height;
            let pkt = MsgUpdateItem {
                opcode: MSG_UPDATE_ITEM_OPCODE,
                id: ESCENE_FIELD,
                tick: ctx.spawn.world.current_time,
                item_id: (item_id + 10_000) as i32,
                state: ctx.spawn.world.ground_items[item_id].state as i16,
                height: 0,
            }
            .encode();
            let mut raw = pkt;
            let (px, py) = (
                ctx.spawn.world.ground_items[item_id].pos_x,
                ctx.spawn.world.ground_items[item_id].pos_y,
            );
            grid_multicast_pos(ctx.spawn.world, sink, px, py, &mut raw, 0);
            ctx.spawn.world.ground_items[item_id].delay = 0;
        }
    } else {
        sink.on_user_log("err,no castle gato to open", "-system", 0);
    }
    false
}

fn send_start_time_party(ctx: &MobKilledContext<'_, '_, '_>, sink: &mut dyn MobKilledSink, leader: usize, parm: i32) {
    send_client_signal_parm(ctx.spawn.world, sink, leader, ESCENE_FIELD, MSG_START_TIME_OPCODE, parm);
    if leader < ctx.spawn.world.mobs.len() {
        let party = ctx.spawn.world.mobs[leader].party_list;
        for &raw in party.iter().take(MAX_PARTY) {
            let pm = i32::from(raw);
            if user_in_play(ctx, pm) {
                send_client_signal_parm(
                    ctx.spawn.world,
                    sink,
                    pm as usize,
                    ESCENE_FIELD,
                    MSG_START_TIME_OPCODE,
                    parm,
                );
            }
        }
    }
}

fn handle_water_tier(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    conn: usize,
    gen_id: i32,
    tier_idx: usize,
    initial: i32,
    base_scroll: i16,
) -> bool {
    if (initial..=initial + 7).contains(&gen_id) {
        let cur = ctx
            .spawn
            .npc_gen
            .get(gen_id as usize)
            .map_or(0, |g| g.entry.current_num_mob);
        if cur == 1 {
            let sala = (gen_id - initial) as usize;
            if ctx.state.water_clear1[tier_idx][sala] > 15 {
                ctx.state.water_clear1[tier_idx][sala] = 15;
            }
            let leader = party_leader_or_self(ctx.spawn.world.mobs, conn);
            let mut scroll = Item::empty();
            scroll.index = base_scroll + sala as i16;
            if leader > 0 && leader < MAX_USER {
                sink.on_put_item(leader, &scroll, true);
            }
            let parm = ctx.state.water_clear1[tier_idx][sala] * 2;
            send_start_time_party(ctx, sink, leader, parm);
        }
        return true;
    }
    if (initial + 8..=initial + 11).contains(&gen_id) {
        let cur = ctx
            .spawn
            .npc_gen
            .get(gen_id as usize)
            .map_or(0, |g| g.entry.current_num_mob);
        if cur == 1 {
            if ctx.state.water_clear1[tier_idx][9] > 5 {
                ctx.state.water_clear1[tier_idx][9] = 5;
            }
            let leader = party_leader_or_self(ctx.spawn.world.mobs, conn);
            let parm = ctx.state.water_clear1[tier_idx][9] * 2;
            send_start_time_party(ctx, sink, leader, parm);
        }
        return true;
    }
    false
}

fn handle_carta_tier(ctx: &mut MobKilledContext<'_, '_, '_>, sink: &mut dyn MobKilledSink, gen_id: i32, initial: i32) {
    let gen_sum = |c: &MobKilledContext<'_, '_, '_>, lo: i32, hi: i32| -> i32 {
        (lo..=hi)
            .map(|g| c.spawn.npc_gen.get(g as usize).map_or(0, |e| e.entry.current_num_mob))
            .sum()
    };
    let room = if (initial..=initial + 1).contains(&gen_id) && gen_sum(ctx, initial, initial + 1) == 1 {
        Some((778, 3652, 832, 3698, CARTA_POS[1]))
    } else if (initial + 2..=initial + 3).contains(&gen_id) && gen_sum(ctx, initial + 2, initial + 3) == 1 {
        Some((836, 3652, 890, 3698, CARTA_POS[2]))
    } else if (initial + 4..=initial + 5).contains(&gen_id) && gen_sum(ctx, initial + 4, initial + 5) == 1 {
        Some((834, 3595, 889, 3645, CARTA_POS[3]))
    } else {
        None
    };
    if let Some((x1, y1, x2, y2, pos)) = room {
        ctx.state.carta_time = 60;
        sink.on_clear_area_teleport(x1, y1, x2, y2, pos[0], pos[1]);
        ctx.state.carta_sala += 1;
        let raw = encode_standard_parm(
            MSG_START_TIME_OPCODE,
            ESCENE_FIELD,
            ctx.spawn.world.current_time,
            ctx.state.carta_time * 2,
        );
        mapa_multicast(ctx.spawn.world, sink, 6, 28, &raw, 0);
    } else if (initial + 6..=initial + 9).contains(&gen_id) && gen_sum(ctx, initial + 6, initial + 9) == 1 {
        ctx.state.carta_time = 3;
        ctx.state.carta_sala = 4;
    }
}

/// Dispatches non-Kefra/non-gate event hooks (Water, CastleZakum, Orc/Towers/Kings, Bosses, Carta, Pista, RvR).
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_world_drop_events(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
    pos_x: i32,
    pos_y: i32,
    alvo_x: i32,
    alvo_y: i32,
    gen_id: i32,
    generate_index: i32,
) {
    let _ = handle_water_tier(ctx, sink, conn, gen_id, 1, WATER_M_INITIAL, 778)
        || handle_water_tier(ctx, sink, conn, gen_id, 0, WATER_N_INITIAL, 3174)
        || handle_water_tier(ctx, sink, conn, gen_id, 2, WATER_A_INITIAL, 3183);

    castle_mob_killed(ctx.spawn, sink, target, conn, pos_x, pos_y);
    if gen_id == ORC_GUERREIRO {
        sink.on_do_recall(conn);
    } else if (TORRE_NOATUM1..=TORRE_NOATUM3).contains(&gen_id) {
        ctx.state.live_tower[(gen_id - TORRE_NOATUM1) as usize] = 0;
    } else if gen_id == REI_HARABARD {
        ctx.state.kingdom1_clear = 1;
        if let Some(raw) = ctx.spawn.world.lang.get_raw(NN_KING1_KILLED) {
            let msg = raw.to_vec();
            send_notice_area(ctx.spawn.world, sink, &msg, 1676, 1556, 1776, 1636);
        }
    } else if gen_id == REI_GLANTUAR {
        ctx.state.kingdom2_clear = 1;
        if let Some(raw) = ctx.spawn.world.lang.get_raw(NN_KING2_KILLED) {
            let msg = raw.to_vec();
            send_notice_area(ctx.spawn.world, sink, &msg, 1676, 1816, 1776, 1892);
        }
    } else if (0..=2).contains(&gen_id) {
        let roll = usize::from(ctx.spawn.rng.next_u16()) % 14;
        let mut it = Item::empty();
        it.index = if roll == 0 {
            419
        } else if roll == 1 {
            420
        } else {
            0
        };
        if it.index != 0 {
            sink.on_set_item_bonus(&mut it, 0, 0, 0);
            sink.on_put_item(conn, &it, true);
        }
    } else if (5..=7).contains(&gen_id) {
        let roll = usize::from(ctx.spawn.rng.next_u16()) % 14;
        let mut it = Item::empty();
        it.index = if roll == 0 {
            421 + (ctx.spawn.rng.next_u16() % 7) as i16
        } else if roll == 1 {
            419
        } else {
            0
        };
        if it.index != 0 {
            sink.on_set_item_bonus(&mut it, 0, 0, 0);
            let h = ctx.spawn.world.heights.get(alvo_x, alvo_y).unwrap_or(127);
            if h > -40 && h < 36 {
                sink.on_put_item(conn, &it, true);
            }
        }
    } else if (NIGHTMARE_M_INITIAL..=NIGHTMARE_M_END).contains(&generate_index)
        || (NIGHTMARE_N_INITIAL..=NIGHTMARE_N_END).contains(&generate_index)
        || (NIGHTMARE_A_INITIAL..=NIGHTMARE_A_END).contains(&generate_index)
    {
        generate_mob(ctx.spawn, sink, generate_index as usize, 0, 0);
    }

    handle_carta_tier(ctx, sink, gen_id, SECRET_ROOM_N_SALA1_MOB_1);
    handle_carta_tier(ctx, sink, gen_id, SECRET_ROOM_M_SALA1_MOB_1);
    handle_carta_tier(ctx, sink, gen_id, SECRET_ROOM_A_SALA1_MOB_1);
    handle_pista_and_rvr(ctx, sink, conn, gen_id);
}
