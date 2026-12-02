//! Castle Zakum dungeon gates, room checks, rewards, and timers (`server/tmsrv/systems/CCastleZakum.cpp`).

use std::fs;
use std::path::Path;

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::broadcast::send_notice_area;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_client_signal_parm, send_etc, send_item};
use crate::items::ability::get_item_ability;
use crate::loaders::language::LangArg;
use crate::loaders::{ascii_upper_in_place, next_ws_token, parse_c_int_bytes, trim_c_eol};
use crate::packets::send_packets::MsgUpdateItem;
use crate::systems::spawn::delete_mob;
use crate::systems::spawn_generate::generate_mob;
use crate::systems::spawn_soa::{CastleQuestEntry, SpawnContext, SpawnSink, SpawnSoA};
use crate::tables::effects::{EF_KEYID, EF_QUEST};
use crate::tables::spawn_tables::{
    CASTLE_QUEST_POSITION, DN_RECEIVE_D_GOLD, ITEM_PLACE_CARRY, MAX_CASTLE_QUEST, MSG_START_TIME_OPCODE,
    NN_CANT_GET_MORE_THAN_2G, NN_CASTLE_QUEST_INITIALIZE, NN_NO_KEY, NS_GETEXP, SD_ZAKUM_QUEST_BY_S_N,
    SN_CASTLE_QUEST_KILLED,
};
use crate::tables::{ESCENE_FIELD, MAX_CARRY, MAX_PARTY, MAX_USER, STATE_OPEN, USER_PLAY};

/// Parses `CastleQuest.txt` safely, fixing the `Num >= MAX_CASTLE_QUEST` OOB write & pre-`#` underflow.
#[must_use]
pub fn parse_castle_quest_bytes(raw: &[u8]) -> Vec<CastleQuestEntry> {
    let mut entries: Vec<CastleQuestEntry> = Vec::new();
    for raw_line in raw.split(|&b| b == b'\n') {
        let line = trim_c_eol(raw_line);
        if line.is_empty() || line.starts_with(b"/") || line[0] == b'\r' {
            continue;
        }
        if line[0] == b'#' {
            if entries.len() >= MAX_CASTLE_QUEST {
                break;
            }
            entries.push(CastleQuestEntry::default());
            continue;
        }
        let Some(entry) = entries.last_mut() else {
            continue;
        };
        let (key_tok, rest) = next_ws_token(line);
        let (val_tok, _) = next_ws_token(rest);
        if key_tok.is_empty() || val_tok.len() > 80 {
            continue;
        }
        let (mut key_up, mut val_up) = (key_tok.to_vec(), val_tok.to_vec());
        ascii_upper_in_place(&mut key_up);
        ascii_upper_in_place(&mut val_up);
        let value = parse_c_int_bytes(val_tok);
        match key_up.as_slice() {
            b"MOB_INITIAL:" => entry.mob_initial = value,
            b"MOB_END:" => entry.mob_end = value,
            b"BOSS1:" => entry.boss[0] = value,
            b"BOSS2:" => entry.boss[1] = value,
            b"COINPRIZE:" => entry.coin_prize = value,
            b"EXPPRIZE_ARCH:" => entry.exp_prize[1] = value,
            b"EXPPRIZE_MORTAL:" | b"EXPPRIZE_SUBCELESTIAL:" => entry.exp_prize[2] = value,
            b"EXPPRIZE_CELESTIAL:" => entry.exp_prize[3..=4].fill(value),
            b"PARTYPRIZE:" => entry.party_prize = val_up.as_slice() == b"ON",
            b"QUESTTIME:" => entry.quest_time = value,
            other if other.starts_with(b"PRIZE_") && other.ends_with(b":") => {
                let slot = parse_c_int_bytes(&other[6..other.len() - 1]);
                if (0..MAX_CARRY as i32).contains(&slot) {
                    let (mut iv, mut cur) = ([0i32; 7], rest);
                    for sv in &mut iv {
                        let (tok, nxt) = next_ws_token(cur);
                        if tok.is_empty() {
                            break;
                        }
                        *sv = parse_c_int_bytes(tok);
                        cur = nxt;
                    }
                    let e = std::array::from_fn(|i| ItemEffect {
                        effect: iv[1 + i * 2] as u8,
                        value: iv[2 + i * 2] as u8,
                    });
                    entry.prize[slot as usize] = Item::new(iv[0] as i16, e);
                }
            }
            _ => {}
        }
    }
    entries
}

/// Reads `CastleQuest.txt` from disk (`CCastleZakum::ReadCastleQuest`).
#[must_use]
pub fn read_castle_quest_file(path: &Path) -> Vec<CastleQuestEntry> {
    fs::read(path).map(|b| parse_castle_quest_bytes(&b)).unwrap_or_default()
}

/// Returns `true` when `(x, y)` lies inside one of the Castle Zakum rooms (`CCastleZakum::InCastleRoom`).
#[must_use]
#[inline]
pub fn castle_in_room(x: i32, y: i32) -> bool {
    CASTLE_QUEST_POSITION
        .iter()
        .any(|r| x >= r[0] && y >= r[1] && x <= r[2] && y <= r[3])
}

/// Rejects intruders moving into Castle Zakum rooms by teleporting them back (`CCastleZakum::CheckMove`).
pub fn castle_check_move(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    conn: usize,
    tx: i32,
    ty: i32,
) -> bool {
    if ctx.castle_zakum.party.contains(&(conn as i32)) || !castle_in_room(tx, ty) {
        return false;
    }
    sink.on_tm_reject("castelo_zakum");
    if let Some(m) = ctx.world.mobs.get(conn) {
        sink.on_do_teleport(conn, m.target_x, m.target_y);
    }
    true
}

/// Intercepts dropped dungeon keys (`11..=14`) and puts them directly in `conn`'s inventory (`KeyDrop`).
pub fn castle_key_drop(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    _target: usize,
    conn: usize,
    _px: i32,
    _py: i32,
    key: &mut Item,
) -> bool {
    let item_key = get_item_ability(key, EF_KEYID, ctx.world.item_list);
    if (11..=14).contains(&item_key) {
        key.effects[0].effect = EF_QUEST;
        key.effects[0].value = ctx.castle_zakum.level as u8;
        sink.on_put_item(conn, key, true);
        return false;
    }
    true
}

fn clear_castle_npcs(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink) {
    let mut to_clear: Vec<(i32, i32, usize)> = Vec::new();
    let (grid, mob_len) = (&*ctx.world.mob_grid, ctx.world.mobs.len());
    if let Some(sp) = ctx.spawn_soa.as_deref()
        && sp.active_npcs.len() < 1024
    {
        for &raw_id in &sp.active_npcs {
            let tmob = usize::from(raw_id);
            let (tx, ty) = ctx.mob_pos_soa.as_deref().map_or_else(
                || (ctx.world.mobs[tmob].target_x, ctx.world.mobs[tmob].target_y),
                |ps| (ps.pos_x[tmob], ps.pos_y[tmob]),
            );
            if (2180..=2296).contains(&tx) && (1160..=1269).contains(&ty) && grid.get(tx, ty) == raw_id {
                to_clear.push((tx, ty, tmob));
            }
        }
        to_clear.sort_unstable_by_key(|&(x, y, _)| (x, y));
    } else if ctx.spawn_soa.is_some() {
        SpawnSoA::scan_rect_npcs(grid, mob_len, 2180, 1160, 2296, 1269, &mut to_clear);
    } else {
        for x in 2180..=2296 {
            for y in 1160..=1269 {
                let tmob = usize::from(grid.get(x, y));
                if tmob >= MAX_USER && tmob < mob_len {
                    to_clear.push((x, y, tmob));
                }
            }
        }
    }
    for (_x, _y, tmob) in to_clear {
        let gen_id = ctx.world.mobs[tmob].generate_index;
        if gen_id >= 0
            && let Some(rt) = ctx.npc_gen.get_mut(gen_id as usize)
        {
            rt.entry.minute_generate = -1;
        }
        delete_mob(ctx, sink, tmob, 3);
    }
}

/// Opens main or inner Zakum castle gates using a matching carried key (`CCastleZakum::OpenCastleGate`).
pub fn castle_open_gate(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    conn: usize,
    gate_id: usize,
    msg: &MsgUpdateItem,
) -> bool {
    let (Some(gate_item), Some(mob)) = (ctx.world.ground_items.get(gate_id).copied(), ctx.world.mobs.get(conn)) else {
        return false;
    };
    let gate_key = get_item_ability(&gate_item.item, EF_KEYID, ctx.world.item_list);
    if !(10..=14).contains(&gate_key) {
        return false;
    }

    let (mut matched_slot, mut quest_idx) = (None, -1i32);
    for i in 0..MAX_CARRY {
        let carry_item = &mob.mob.carry[i];
        let k = get_item_ability(carry_item, EF_KEYID, ctx.world.item_list);
        let q = get_item_ability(carry_item, EF_QUEST, ctx.world.item_list);
        if k == gate_key && (q == ctx.castle_zakum.level || gate_key == 10) {
            matched_slot = Some(i);
            quest_idx = q;
            break;
        }
    }

    let Some(carry_slot) = matched_slot else {
        if gate_item.item.index != 773 {
            let notice = ctx.world.lang.get_raw(NN_NO_KEY).map_or(Vec::new(), |s| s.to_vec());
            send_client_message(ctx.world, sink, conn, &notice);
        }
        return true;
    };

    if gate_key == 10 {
        if quest_idx < 0 || quest_idx as usize >= ctx.castle_zakum.quests.len() {
            return true;
        }
        let qu = quest_idx as usize;
        if ctx.castle_zakum.time != -1 {
            let count = ctx.castle_zakum.party[..MAX_PARTY]
                .iter()
                .filter(|&&p| p > 0 && (p as usize) < MAX_USER)
                .count() as i32;
            let txt = ctx.world.lang.format(
                SD_ZAKUM_QUEST_BY_S_N,
                &[LangArg::Str(&ctx.castle_zakum.leader_name), LangArg::Int(count)],
            );
            send_client_message(ctx.world, sink, conn, &txt);
            return true;
        }

        clear_castle_npcs(ctx, sink);
        let (mob_ini, mob_end, boss0, boss1, quest_time) = {
            let q = &ctx.castle_zakum.quests[qu];
            (q.mob_initial, q.mob_end, q.boss[0], q.boss[1], q.quest_time)
        };
        if mob_ini >= 0 && mob_end >= mob_ini {
            for x in mob_ini..=mob_end {
                let xu = x as usize;
                if x != boss0
                    && x != boss1
                    && let Some(rt) = ctx.npc_gen.get_mut(xu)
                {
                    rt.entry.minute_generate = 1;
                }
                generate_mob(ctx, sink, xu, 0, 0);
                generate_mob(ctx, sink, xu, 0, 0);
            }
        }
        ctx.castle_zakum.level = quest_idx;
        ctx.castle_zakum.time = quest_time - 1;

        let mut leader = ctx.world.mobs[conn].leader;
        if leader == 0 {
            leader = conn as i32;
        }
        let lu = leader.max(0) as usize;
        if lu < ctx.world.mobs.len() {
            ctx.castle_zakum.leader_name = ctx.world.mobs[lu].mob.mob_name;
            send_client_signal_parm(ctx.world, sink, lu, ESCENE_FIELD, MSG_START_TIME_OPCODE, quest_time);
            for i in 0..MAX_PARTY {
                let p = ctx.world.mobs[lu].party_list[i] as i32;
                if p > 0 && (p as usize) < MAX_USER && p != leader && ctx.world.users[p as usize].mode == USER_PLAY {
                    send_client_signal_parm(
                        ctx.world,
                        sink,
                        p as usize,
                        ESCENE_FIELD,
                        MSG_START_TIME_OPCODE,
                        quest_time,
                    );
                }
                ctx.castle_zakum.party[i] = p;
            }
            ctx.castle_zakum.party[MAX_PARTY] = leader;
        }
    } else if quest_idx != ctx.castle_zakum.level {
        return true;
    }

    let cleared = Item::empty();
    ctx.world.mobs[conn].mob.carry[carry_slot] = cleared;
    send_item(ctx.world, sink, conn, ITEM_PLACE_CARRY, carry_slot as i32, &cleared);

    let mut height = 0;
    if sink.on_update_item(gate_id, STATE_OPEN, &mut height) != 0 {
        let mut raw = msg.encode();
        grid_multicast_pos(ctx.world, sink, gate_item.pos_x, gate_item.pos_y, &mut raw, 0);
    }
    sink.on_log(&format!(
        "etc,opengate gateid:{gate_id} X:{} Y:{}",
        gate_item.pos_x, gate_item.pos_y
    ));
    true
}

fn reward_player(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink, recipient: usize, q: &CastleQuestEntry) {
    if recipient >= ctx.world.mobs.len() {
        return;
    }
    for j in 0..MAX_CARRY {
        if q.prize[j].index != 0 {
            sink.on_put_item(recipient, &q.prize[j], true);
        }
    }
    let cm = (ctx.world.mobs[recipient].extra.class_master as usize).min(5);
    if q.exp_prize[cm] != 0 {
        let exp_add = q.exp_prize[cm];
        ctx.world.mobs[recipient].mob.exp += i64::from(exp_add);
        let msg = ctx.world.lang.format(NS_GETEXP, &[LangArg::Int(exp_add)]);
        send_client_message(ctx.world, sink, recipient, &msg);
    }
    if q.coin_prize != 0 {
        let coin = (ctx.world.mobs[recipient].mob.coin as u32).wrapping_add(q.coin_prize as u32);
        if coin <= 2_000_000_000 {
            let msg = ctx.world.lang.format(DN_RECEIVE_D_GOLD, &[LangArg::Int(q.coin_prize)]);
            send_client_message(ctx.world, sink, recipient, &msg);
            ctx.world.mobs[recipient].mob.coin = coin as i32;
            send_etc(ctx.world, sink, recipient);
        } else if let Some(raw) = ctx.world.lang.get_raw(NN_CANT_GET_MORE_THAN_2G) {
            let msg = raw.to_vec();
            send_client_message(ctx.world, sink, recipient, &msg);
        }
    }
}

/// Distributes Zakum boss rewards to killer's party and flags room reset (`CCastleZakum::MobKilled`).
pub fn castle_mob_killed(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    target: usize,
    conn: usize,
    _px: i32,
    _py: i32,
) {
    let (Some(t_mob), Some(k_mob)) = (ctx.world.mobs.get(target), ctx.world.mobs.get(conn)) else {
        return;
    };
    let gen_id = t_mob.generate_index;
    let killer_name = k_mob.mob.mob_name;
    let mut party_leader = if k_mob.leader <= 0 { conn } else { k_mob.leader as usize };
    if party_leader >= ctx.world.mobs.len() {
        party_leader = conn;
    }

    let quests = ctx.castle_zakum.quests.clone();
    for q in &quests {
        if gen_id == q.boss[0] || gen_id == q.boss[1] {
            let notice = ctx
                .world
                .lang
                .format(SN_CASTLE_QUEST_KILLED, &[LangArg::Str(&killer_name)]);
            send_notice_area(ctx.world, sink, &notice, 2176, 1160, 2300, 1276);
            ctx.castle_zakum.clear = 1;
            reward_player(ctx, sink, party_leader, q);
            if q.party_prize {
                for m_id in ctx.world.mobs[party_leader].party_list {
                    if m_id > 0 && (m_id as usize) < MAX_USER && ctx.world.users[m_id as usize].mode == USER_PLAY {
                        reward_player(ctx, sink, m_id as usize, q);
                    }
                }
            }
        }
    }
}

/// Counts down active Castle Zakum run every 2 seconds and clears expired rooms (`ProcessSecTimer`).
pub fn castle_process_sec_timer(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink) {
    if ctx.sec_counter.is_multiple_of(2) {
        if ctx.castle_zakum.time == 0 {
            ctx.castle_zakum.time = -1;
            sink.on_clear_area(2180, 1160, 2296, 1269);
            clear_castle_npcs(ctx, sink);
        }
        if ctx.castle_zakum.time > 0 {
            ctx.castle_zakum.time -= 1;
        }
    }
}

/// Advances post-kill Zakum cleanup notice (`1 -> 2 -> 0`) per minute (`ProcessMinTimer`).
pub fn castle_process_min_timer(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink) {
    if ctx.castle_zakum.clear == 1 {
        ctx.castle_zakum.clear = 2;
        if let Some(raw) = ctx.world.lang.get_raw(NN_CASTLE_QUEST_INITIALIZE) {
            let notice = raw.to_vec();
            send_notice_area(ctx.world, sink, &notice, 2176, 1160, 2300, 1276);
        }
    } else if ctx.castle_zakum.clear == 2 {
        ctx.castle_zakum.clear = 0;
        sink.on_clear_area(2180, 1160, 2296, 1269);
        clear_castle_npcs(ctx, sink);
    }
}
