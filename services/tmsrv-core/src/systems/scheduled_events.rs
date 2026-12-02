//! Scheduled world events: Balrog portals, Kefra, Pesa, and Pista de Runas (`ScheduledEventSystem.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::mapa_multicast;
use crate::dispatch::unicast::{send_item, send_score};
use crate::items::inventory::next_carry;
use crate::packets::send_packets::encode_standard_parm;
use crate::systems::sec_timer_state::{SecTimerContext, SecTimerSink, SecTimerTime};
use crate::systems::world_area::get_user_in_area;
use crate::systems::world_clear::{clear_mapa, delete_mob_mapa};
use crate::systems::world_event_state::{WorldEventContext, cstr_bytes, for_each_play_user_mut};
use crate::tables::mob_killed_tables::{
    KEFRA_MOB_END, KEFRA_MOB_INITIAL, NIGHTMARE_A_END, NIGHTMARE_A_INITIAL, NIGHTMARE_M_END, NIGHTMARE_M_INITIAL,
    NIGHTMARE_N_END, NIGHTMARE_N_INITIAL, RUNEQUEST_LV0_LICH1, RUNEQUEST_LV0_LICH2, RUNEQUEST_LV1_MOB_END,
    RUNEQUEST_LV1_MOB_INITIAL, RUNEQUEST_LV1_TORRE1, RUNEQUEST_LV1_TORRE2, RUNEQUEST_LV1_TORRE3,
    RUNEQUEST_LV2_MOB_BOSS, RUNEQUEST_LV4_MOB_INITIAL,
};
use crate::tables::sec_timer_tables::{BALROG_PORTALS, PISTA_BALROG_POS, PISTA_POS, USER_EMPTY};
use crate::tables::spawn_tables::{ITEM_PLACE_CARRY, MSG_START_TIME_OPCODE};
use crate::tables::{
    ESCENE_FIELD, KEFRA_BOSS, MAX_CARRY, MAX_MOB, MAX_PARTY, MAX_USER, MOB_EMPTY, NAME_LENGTH, USER_PLAY,
};

const RUNEQUEST_LV4_MOB_END: i32 = 5898;

fn teleport_pista_group(
    ctx: &WorldEventContext<'_>,
    sink: &mut dyn SecTimerSink,
    lid: usize,
    tx: i32,
    ty: i32,
    check_tile: bool,
) {
    sink.on_do_teleport(lid, tx, ty);
    for c in 0..MAX_PARTY {
        let pconn = i32::from(ctx.mobs[lid].party_list[c]);
        if pconn <= 0 || pconn as usize >= MAX_USER || pconn as usize == lid {
            continue;
        }
        let pu = pconn as usize;
        if ctx.users[pu].mode != USER_PLAY {
            continue;
        }
        if !check_tile || ((ctx.mobs[pu].target_x / 128) == 25 && (ctx.mobs[pu].target_y / 128) == 13) {
            sink.on_do_teleport(pu, tx, ty);
        }
    }
}

/// Handles Balrog portal teleports in Pista +5 (`ScheduledEventSystem.cpp::ProcessRuneQuestPortals`).
pub fn process_rune_quest_portals(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, bb: usize) {
    if bb == 0 || bb >= MAX_USER || bb >= ctx.world.mobs.len() || bb >= ctx.world.users.len() {
        return;
    }
    let xv = ctx.world.mobs[bb].target_x & 0xFFFC;
    let yv = ctx.world.mobs[bb].target_y & 0xFFFC;

    for x in 0..3usize {
        if ctx.world.users[bb].mode != USER_PLAY || ctx.world.mobs[bb].mob.current_score.hp <= 0 {
            continue;
        }
        let lid = ctx.world.pista[5].party[x].leader_id;
        if lid == 0
            || lid as usize != bb
            || cstr_bytes(&ctx.world.pista[5].party[x].leader_name) != cstr_bytes(&ctx.world.mobs[bb].mob.mob_name)
        {
            continue;
        }
        let lu = lid as usize;
        if lu >= MAX_USER || (ctx.world.mobs[lu].leader != -1 && ctx.world.mobs[lu].leader != 0) {
            continue;
        }

        let rd = i32::from(ctx.world.rng.next_u16()) % 3;
        let Some(rule) = BALROG_PORTALS.iter().find(|r| r.px == xv && r.py == yv) else {
            continue;
        };
        let dest = if rule.ge2_branch {
            if rd >= 2 {
                rule.stay_room
            } else if rd == 0 {
                if rule.spawns_boss && ctx.world.pista[5].party[0].mob_count == 0 {
                    sink.on_generate_mob(5899, 0, 0);
                }
                rule.next_room
            } else {
                rule.back_room
            }
        } else if rd <= 1 {
            rule.stay_room
        } else if rd == 2 {
            if rule.spawns_boss && ctx.world.pista[5].party[0].mob_count == 0 {
                sink.on_generate_mob(5899, 0, 0);
            }
            rule.next_room
        } else {
            rule.back_room
        };
        let (tx, ty) = (PISTA_BALROG_POS[dest][0], PISTA_BALROG_POS[dest][1]);

        let mut inv = 0usize;
        while inv < MAX_CARRY - 4 {
            if ctx.world.mobs[bb].mob.carry[inv].index == 4032 {
                ctx.world.mobs[bb].mob.carry[inv] = Item::empty();
                ctx.world
                    .with_dispatch(|w| send_item(w, sink, bb, ITEM_PLACE_CARRY, inv as i32, &Item::empty()));
                break;
            }
            inv = next_carry(&ctx.world.mobs[bb].mob.carry, inv);
        }
        if inv >= MAX_CARRY - 4 {
            continue;
        }
        teleport_pista_group(ctx.world, sink, lu, tx, ty, false);
    }
}

fn process_pista_entry(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) {
    ctx.world.pista[4].party[0].mob_count = 1;
    ctx.world.pista[4].party[1].mob_count = 1;
    ctx.world.pista[4].party[2].mob_count = 1;
    ctx.world.pista[6].party[0].mob_count = 100;

    for s in 0..7usize {
        let parties = ctx.world.pista[s].party;
        for (t, party) in parties.iter().enumerate().take(3) {
            let lid = i32::from(party.leader_id);
            if lid <= 0 || lid as usize >= MAX_MOB.min(ctx.world.mobs.len()) {
                continue;
            }
            let lu = lid as usize;
            if cstr_bytes(&ctx.world.mobs[lu].mob.mob_name) != cstr_bytes(&party.leader_name) {
                continue;
            }
            if (ctx.world.mobs[lu].target_x / 128) != 25 || (ctx.world.mobs[lu].target_y / 128) != 13 {
                continue;
            }
            if ctx.world.mobs[lu].leader != -1 && ctx.world.mobs[lu].leader != 0 {
                continue;
            }
            let sala = usize::try_from(party.sala).unwrap_or(0).min(6);
            let (dx, dy) = (PISTA_POS[sala][t][0], PISTA_POS[sala][t][1]);
            teleport_pista_group(ctx.world, sink, lu, dx, dy, true);

            if s == 0 && t == 0 {
                sink.on_generate_mob(RUNEQUEST_LV0_LICH2, 0, 0);
            }
            if s == 0 && t == 1 {
                sink.on_generate_mob(RUNEQUEST_LV0_LICH1, 0, 0);
            }
            if s == 1 {
                sink.on_generate_mob(RUNEQUEST_LV1_TORRE1, 3358, 1582);
                sink.on_generate_mob(RUNEQUEST_LV1_TORRE2, 3386, 1548);
                sink.on_generate_mob(RUNEQUEST_LV1_TORRE3, 3418, 1582);
                for gen_id in RUNEQUEST_LV1_MOB_INITIAL..=RUNEQUEST_LV1_MOB_END {
                    sink.on_generate_mob(gen_id, 0, 0);
                }
            }
            if s == 2 {
                sink.on_generate_mob(RUNEQUEST_LV2_MOB_BOSS, 0, 0);
            }
            if s == 4 {
                ctx.world.pista[s].party[t].mob_count = 8 + i32::from(ctx.world.rng.next_u16()) % 8;
                if t == 0 {
                    for gen_id in RUNEQUEST_LV4_MOB_INITIAL..=RUNEQUEST_LV4_MOB_END {
                        sink.on_generate_mob(gen_id, 0, 0);
                    }
                }
            }
        }
    }
}

fn award_pista_room(
    ctx: &mut SecTimerContext<'_, '_>,
    sink: &mut dyn SecTimerSink,
    room: usize,
    prize_val: u8,
    tag: &str,
) {
    let counts = [
        ctx.world.pista[room].party[0].mob_count,
        ctx.world.pista[room].party[1].mob_count,
        ctx.world.pista[room].party[2].mob_count,
    ];
    let winner = if counts[0] > counts[1] && counts[0] > counts[2] {
        Some(0usize)
    } else if counts[1] > counts[0] && counts[1] > counts[2] {
        Some(1usize)
    } else if counts[2] > counts[0] && counts[2] > counts[1] {
        Some(2usize)
    } else {
        None
    };
    let Some(t) = winner else {
        return;
    };
    let lid = i32::from(ctx.world.pista[room].party[t].leader_id);
    if lid <= 0 || lid as usize >= MAX_USER {
        return;
    }
    let lu = lid as usize;
    if cstr_bytes(&ctx.world.mobs[lu].mob.mob_name) != cstr_bytes(&ctx.world.pista[room].party[t].leader_name) {
        return;
    }

    let mut runa = Item::empty();
    let r_idx = (usize::from(ctx.world.rng.next_u16())) % 5;
    runa.index = ctx.state.pista_rune[room][r_idx];
    // Preserve C++ line 570 quirk: Pista +1 Party[2] sends initial rune to Party[0].LeaderID.
    let init_recipient = if room == 1 && t == 2 {
        i32::from(ctx.world.pista[1].party[0].leader_id)
    } else {
        lid
    };
    if init_recipient > 0 && (init_recipient as usize) < MAX_USER {
        sink.on_put_item(init_recipient as usize, &runa, true);
    }

    for i in 0..MAX_PARTY {
        let pm = i32::from(ctx.world.mobs[lu].party_list[i]);
        if pm <= 0 || (pm as usize) >= MAX_USER || ctx.world.users[pm as usize].mode != USER_PLAY {
            continue;
        }
        let r2 = (usize::from(ctx.world.rng.next_u16())) % 5;
        runa.index = ctx.state.pista_rune[room][r2];
        sink.on_put_item(pm as usize, &runa, true);
    }

    let mut prize = Item::new(5134, Default::default());
    prize.effects[0].effect = 43;
    prize.effects[0].value = prize_val;
    sink.on_put_item(lu, &prize, true);
    sink.on_user_log(&format!("etc,questRune complete {tag} party{}", t + 1), "-system", 0);
}

fn process_pista_exit(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink) {
    if ctx.world.use_soa && ctx.world.event_soa.is_some() {
        let mut idx = 0usize;
        while let Some(raw) = ctx
            .world
            .event_soa
            .as_deref()
            .and_then(|s| s.active_npcs.get(idx).copied())
        {
            let c = usize::from(raw);
            let m = &ctx.world.mobs[c];
            if m.mode != MOB_EMPTY && (3310..=3588).contains(&m.target_x) && (1005..=1663).contains(&m.target_y) {
                ctx.world.delete_npc(sink, c, 3);
            } else {
                idx += 1;
            }
        }
    } else {
        for c in MAX_USER..MAX_MOB.min(ctx.world.mobs.len()) {
            let m = &ctx.world.mobs[c];
            if m.mode != MOB_EMPTY && (3310..=3588).contains(&m.target_x) && (1005..=1663).contains(&m.target_y) {
                ctx.world.delete_npc(sink, c, 3);
            }
        }
    }

    for_each_play_user_mut(ctx.world, |w, x| {
        if w.mobs[x].mode == MOB_EMPTY {
            return;
        }
        let (px, py) = (w.mobs[x].target_x, w.mobs[x].target_y);
        if !(3310..=3588).contains(&px) || !(1005..=1663).contains(&py) {
            return;
        }
        if w.mobs[x].mob.current_score.hp <= 0 {
            w.mobs[x].mob.current_score.hp = 1;
            w.with_dispatch(|dw| send_score(dw, sink, x));
        }
        let _ = w.rng.next_u16();
        sink.on_do_teleport(x, 3294, 1701);
    });

    award_pista_room(ctx, sink, 1, 2, "+1");
    award_pista_room(ctx, sink, 3, 4, "+3");

    for x in 0..7usize {
        for z in 0..3usize {
            let pt = &mut ctx.world.pista[x].party[z];
            pt.leader_id = 0;
            pt.leader_name.fill(0);
            pt.leader_name[0] = b' ';
            pt.mob_count = 0;
            pt.sala = 0;
        }
    }
}

/// Dispatches Kefra respawn, Nightmare reset/start, and Rune Quest entry/exit (`ProcessScheduledWorldEvents`).
pub fn process_scheduled_world_events(
    ctx: &mut SecTimerContext<'_, '_>,
    sink: &mut dyn SecTimerSink,
    now: SecTimerTime,
) {
    if now.wday == 2 && now.hour == 12 && now.min == 0 && (0..=2).contains(&now.sec) && ctx.state.kefra_live != 0 {
        ctx.state.kefra_live = 0;
        sink.on_generate_mob(KEFRA_BOSS, 0, 0);
        for xx in KEFRA_MOB_INITIAL..=KEFRA_MOB_END {
            sink.on_generate_mob(xx, 0, 0);
        }
    }

    if now.sec == 0 {
        for &(mins, mx, my, p_idx, tag) in &[
            ([9, 29, 49], 9, 1, 2usize, "nightmare_arcan"),
            ([4, 24, 44], 8, 2, 1usize, "nightmare_mystic"),
            ([19, 39, 59], 10, 2, 0usize, "nightmare_normal"),
        ] {
            if mins.contains(&now.min) {
                delete_mob_mapa(ctx.world, sink, mx, my);
                clear_mapa(ctx.world, sink, mx, my);
                ctx.state.party_pesa[p_idx] = 0;
                sink.on_user_log(&format!("etc,{tag} clear -{}:{}", now.hour, now.min), "-system", 0);
            }
        }
        if matches!(now.min, 0 | 20 | 40) {
            process_pista_entry(ctx, sink);
        }
        if matches!(now.min, 15 | 35 | 55) {
            process_pista_exit(ctx, sink);
        }
    }

    let mut scratch = [0u8; NAME_LENGTH];
    for &(rect, mins, mx, my, gen_start, gen_end, log_msg) in &[
        (
            [1152, 128, 1280, 256],
            [14, 34, 54],
            9,
            1,
            NIGHTMARE_A_INITIAL,
            NIGHTMARE_A_END,
            "etc,nigthmare_arcan started",
        ),
        (
            [1024, 256, 1152, 384],
            [9, 29, 49],
            8,
            2,
            NIGHTMARE_M_INITIAL,
            NIGHTMARE_M_END,
            "etc,nigthmare_mistycal started",
        ),
        (
            [1280, 256, 1408, 384],
            [4, 24, 44],
            10,
            2,
            NIGHTMARE_N_INITIAL,
            NIGHTMARE_N_END,
            "etc,nigthmare_normal started",
        ),
    ] {
        let cnt = get_user_in_area(ctx.world, rect[0], rect[1], rect[2], rect[3], &mut scratch);
        if cnt > 0 && now.sec == 0 && mins.contains(&now.min) {
            let pkt = encode_standard_parm(MSG_START_TIME_OPCODE, ESCENE_FIELD, ctx.world.state.current_time, 900);
            ctx.world.with_dispatch(|w| mapa_multicast(w, sink, mx, my, &pkt, 0));
            for i in gen_start..=gen_end {
                sink.on_generate_mob(i, 0, 0);
            }
            sink.on_user_log(log_msg, "-system", 0);
        }
    }
    let _ = USER_EMPTY;
}
