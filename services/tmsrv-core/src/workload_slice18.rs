//! Deterministic `tmsrv-core` Slice 18 social workload matching `legacy_tmsrv_slice18_bench.cpp`.

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::types::Item;

use crate::packets::send_packets::{encode_accept_party, encode_message_chat};
use crate::packets::social_wire::{
    MSG_ACCEPT_PARTY_OPCODE, MSG_CHALLANGE_CONFIRM_OPCODE, MSG_CHALLANGE_OPCODE, MSG_GUILD_ALLY_OPCODE,
    MSG_INVITE_GUILD_OPCODE, MSG_MESSAGE_CHAT_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_SEND_REQ_PARTY_OPCODE,
    MSG_WAR_OPCODE, MsgSendReqPartyWire, MsgStandardParm2Wire, MsgStandardParmWire,
};
use crate::systems::social_chat::exec_msg_message_chat;
use crate::systems::social_guild::{
    exec_msg_challange, exec_msg_challange_confirm, exec_msg_guild_ally, exec_msg_invite_guild, exec_msg_war,
};
use crate::systems::social_party::{exec_msg_accept_party, exec_msg_remove_party, exec_msg_send_req_party};
use crate::tables::MAX_GUILDZONE;
pub use crate::workload_slice18_data::Slice18GameData;
use crate::workload_slice18_setup::{PLAYER_COUNT, Slice18WorldBuffers, with_ctx, xorshift32};
use crate::workload_slice18_sink::Slice18BenchSink;

const CHAT_CMDS: [&[u8]; 12] = [
    b"guildon",
    b"guildoff",
    b"guildtax 15",
    b"guildtax 99",
    b"guild",
    b"whisper",
    b"partychat",
    b"kingdomchat",
    b"guildchat",
    b"chatting",
    b"Hello party folks!",
    b"GG!",
];

#[inline]
fn hash_item(sink: &mut Slice18BenchSink, it: &Item, buf: &mut [u8; ITEM_SIZE]) {
    dbsrv_core::protocol::account_codec::encode_item(it, buf);
    sink.hash_bytes(buf);
}

#[inline]
fn sync_chat_pos(w: &mut Slice18WorldBuffers, c1: usize, use_soa: bool, nx: i32, ny: i32) {
    let (ox, oy) = (w.mobs[c1].target_x, w.mobs[c1].target_y);
    w.mob_grid.set(ox, oy, 0);
    w.mobs[c1].target_x = nx;
    w.mobs[c1].target_y = ny;
    w.mob_grid.set(nx, ny, c1 as u16);
    if use_soa {
        if let Some(bsoa) = w.broadcast_soa.as_mut() {
            bsoa.update_slot(c1, &w.users[c1], &w.mobs[c1]);
        }
        if let Some(ssoa) = w.social_soa.as_mut() {
            ssoa.update_mob_pos(c1, nx, ny, true);
        }
    }
}

fn dispatch_round(
    w: &mut Slice18WorldBuffers,
    sink: &mut Slice18BenchSink,
    data: &Slice18GameData,
    use_soa: bool,
    r_idx: usize,
) {
    w.ws.current_time += 50;
    sink.current_time = w.ws.current_time;
    let r = xorshift32(&mut w.seed_rng);
    let c1 = 1 + (r as usize % 16);
    let c2 = 17 + ((r >> 5) as usize % 8);
    let ldr = 1 + (r_idx % 6);

    // 1. Party invite -> Accept -> Remove cycle
    let ldr_name = w.mobs[ldr].mob.mob_name;
    let rq = MsgSendReqPartyWire::encode(
        MSG_SEND_REQ_PARTY_OPCODE,
        ldr as i16,
        0,
        ldr as i16,
        &ldr_name,
        c2 as i32,
    );
    with_ctx(w, data, use_soa, |ctx| exec_msg_send_req_party(ctx, sink, ldr, &rq));

    let ac = encode_accept_party(MSG_ACCEPT_PARTY_OPCODE, 0, ldr as i16, &ldr_name);
    with_ctx(w, data, use_soa, |ctx| exec_msg_accept_party(ctx, sink, c2, &ac));

    if r_idx % 3 == 2 {
        let parm = if r_idx.is_multiple_of(2) { ldr as i32 } else { c2 as i32 };
        let rm = MsgStandardParmWire::encode(MSG_REMOVE_PARTY_OPCODE, c2 as i16, 0, parm);
        with_ctx(w, data, use_soa, |ctx| exec_msg_remove_party(ctx, sink, c2, &rm));
    }

    // 2. InviteGuild (Sunday vs Monday)
    w.social_state.cfg.wday = i32::from(!r_idx.is_multiple_of(8));
    let inv_target = 17 + (r_idx % 8);
    w.mobs[inv_target].mob.guild = 0;
    w.mobs[inv_target].mob.clan = w.mobs[ldr].mob.clan;
    w.mobs[ldr].mob.coin = 200_000_000;
    if use_soa && let Some(bsoa) = w.broadcast_soa.as_mut() {
        bsoa.update_slot(inv_target, &w.users[inv_target], &w.mobs[inv_target]);
    }
    let ig = MsgStandardParm2Wire::encode(
        MSG_INVITE_GUILD_OPCODE,
        ldr as i16,
        0,
        inv_target as i32,
        i32::from(r_idx.is_multiple_of(3)),
    );
    with_ctx(w, data, use_soa, |ctx| exec_msg_invite_guild(ctx, sink, ldr, &ig));

    // 3. GuildAlly & War
    let lg = i32::from(w.mobs[ldr].mob.guild);
    let ga = MsgStandardParm2Wire::encode(MSG_GUILD_ALLY_OPCODE, ldr as i16, 0, lg, 10 + ((ldr as i32 + 1) % 6));
    with_ctx(w, data, use_soa, |ctx| exec_msg_guild_ally(ctx, sink, ldr, &ga));
    let gw = MsgStandardParm2Wire::encode(MSG_WAR_OPCODE, ldr as i16, 0, lg, 10 + ((ldr as i32 + 2) % 6));
    with_ctx(w, data, use_soa, |ctx| exec_msg_war(ctx, sink, ldr, &gw));

    // 4. Challange & ChallangeConfirm
    w.ws.week_mode = (r_idx % 6) as i32;
    let npc = w.social_state.guild_imposto_id[r_idx % 4];
    if w.ws.week_mode == 4 {
        w.mobs[npc].mob.exp = if r_idx.is_multiple_of(2) {
            400_000_000
        } else {
            2_100_000_000
        };
    }
    w.guild_info[lg as usize].fame = 500;
    let ch = MsgStandardParmWire::encode(MSG_CHALLANGE_OPCODE, ldr as i16, 0, npc as i32);
    with_ctx(w, data, use_soa, |ctx| exec_msg_challange(ctx, sink, ldr, &ch));
    let cc = MsgStandardParm2Wire::encode(MSG_CHALLANGE_CONFIRM_OPCODE, ldr as i16, 0, npc as i32, 0);
    with_ctx(w, data, use_soa, |ctx| exec_msg_challange_confirm(ctx, sink, ldr, &cc));

    // 5. MessageChat (commands + BR mask + mute)
    w.ws.br_state = i32::from(r_idx.is_multiple_of(7));
    w.ws.br_item = w.ws.br_state;
    if w.ws.br_state != 0 {
        sync_chat_pos(w, c1, use_soa, 2620, 1720);
    } else {
        sync_chat_pos(w, c1, use_soa, 2100 + (c1 % 6) as i32, 2100 + (c1 / 6) as i32);
    }
    w.social_state.mute_chat[c1] = i32::from(r_idx.is_multiple_of(11));
    let mc = encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, c1 as i16, 0, CHAT_CMDS[r_idx % 12]);
    with_ctx(w, data, use_soa, |ctx| exec_msg_message_chat(ctx, sink, c1, &mc));
    w.social_state.mute_chat[c1] = 0;
}

pub(crate) fn run_one_seed(
    w: &mut Slice18WorldBuffers,
    sink: &mut Slice18BenchSink,
    data: &Slice18GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed(seed, use_soa);
    sink.reset(w.ws.current_time, PLAYER_COUNT);
    for round in 0..128 {
        dispatch_round(w, sink, data, use_soa, round);
    }

    let mut ibuf = [0u8; ITEM_SIZE];
    for c in 1..=PLAYER_COUNT {
        sink.hash_i32(w.mobs[c].leader);
        for &p in &w.mobs[c].party_list {
            sink.hash_bytes(&p.to_le_bytes());
        }
        sink.hash_i32(w.mobs[c].last_req_party);
        sink.hash_i32(i32::from(w.mobs[c].mob.guild));
        sink.hash_i32(i32::from(w.mobs[c].mob.guild_level));
        sink.hash_i32(w.mobs[c].guild_disable);
        sink.hash_i32(w.mobs[c].mob.coin);
        for it in &w.mobs[c].mob.carry {
            hash_item(sink, it, &mut ibuf);
        }
        sink.hash_i32(w.session_state.ext[c].whisper);
        sink.hash_i32(w.users[c].party_chat);
        sink.hash_i32(w.users[c].king_chat);
        sink.hash_i32(w.session_state.ext[c].guild_chat);
        sink.hash_i32(w.session_state.ext[c].chatting);
    }
    for z in 0..MAX_GUILDZONE {
        sink.hash_i32(w.ws.guild_zones[z].tax);
        sink.hash_i32(w.ws.guild_zones[z].challange_guild);
        sink.hash_i32(w.ws.tax_changed[z]);
        let npc = w.social_state.guild_imposto_id[z];
        sink.hash_bytes(&w.mobs[npc].mob.exp.to_le_bytes());
    }
    for info in &w.guild_info[10..=20] {
        sink.hash_i32(i32::from(info.fame));
    }
    sink.hash
}

/// Runs `seeds * reps` deterministic Slice 18 rounds returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice18(data: &Slice18GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice18WorldBuffers::new(use_soa);
    let mut sink = Slice18BenchSink::new();
    let mut digests = vec![0u64; seeds as usize];
    let mut combined: u64 = 0xcbf2_9ce4_8422_2325;
    for r in 0..reps {
        for s in 0..seeds {
            let h = run_one_seed(&mut w, &mut sink, data, s, use_soa);
            if r == 0 {
                digests[s as usize] = h;
            }
            combined ^= h;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
