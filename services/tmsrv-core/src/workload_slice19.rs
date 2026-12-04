//! Deterministic `tmsrv-core` Slice 19 whisper workload matching `legacy_tmsrv_slice19_bench.cpp`.

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::types::Item;

use crate::packets::whisper_wire::MsgMessageWhisperWire;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::whisper_chat::exec_msg_message_whisper;
use crate::tables::{CHAT_LENGTH, NAME_LENGTH};
pub use crate::workload_slice19_data::Slice19GameData;
use crate::workload_slice19_setup::{PLAYER_COUNT, Slice19WorldBuffers, with_ctx, xorshift32};
use crate::workload_slice19_sink::Slice19BenchSink;

const SIMPLE_CMDS: [&[u8]; 18] = [
    b"cp",
    b"getout",
    b"gfame",
    b"qst",
    b"nt",
    b"nig",
    b"day",
    b"kingdom",
    b"king",
    b"time",
    b"wp",
    b"contaprincipal",
    b"w2dupe",
    b"tab",
    b"snd",
    b"bug",
    b"not",
    b"gm",
];

#[inline]
fn mk_pkt(id: usize, name: &[u8], text: &[u8]) -> [u8; 160] {
    let mut m = MsgMessageWhisperWire {
        id: id as i16,
        mob_name: [0; NAME_LENGTH],
        text: [0; CHAT_LENGTH],
        color: 0,
    };
    let nn = name.len().min(NAME_LENGTH - 1);
    m.mob_name[..nn].copy_from_slice(&name[..nn]);
    let tn = text.len().min(CHAT_LENGTH - 1);
    m.text[..tn].copy_from_slice(&text[..tn]);
    m.encode(0)
}

#[inline]
fn hash_item(sink: &mut Slice19BenchSink, it: &Item, buf: &mut [u8; ITEM_SIZE]) {
    dbsrv_core::protocol::account_codec::encode_item(it, buf);
    sink.hash_bytes(buf);
}

fn dispatch_round(
    w: &mut Slice19WorldBuffers,
    sink: &mut Slice19BenchSink,
    data: &Slice19GameData,
    use_soa: bool,
    round: usize,
) {
    w.ws.current_time += 50;
    sink.current_time = w.ws.current_time;
    w.whisper_state.tick_count = w.ws.current_time;
    w.whisper_state.wall_time = 1_773_662_400 + (round as i64) * 13;
    let r = xorshift32(&mut w.seed_rng);
    let c = 1 + (r as usize % 24);
    let peer = 1 + ((r >> 5) as usize % 24);

    // 1. Slash command rotation
    let cmd = SIMPLE_CMDS[round % 18];
    let mut tbuf = [0u8; 64];
    let mut tp = 0usize;
    match cmd {
        b"tab" => {
            w.users[c].trade_mode = i32::from(round.is_multiple_of(3));
            push_b(&mut tbuf, &mut tp, b"TabMsg");
            push_i(&mut tbuf, &mut tp, round as i32);
        }
        b"bug" => {
            push_b(&mut tbuf, &mut tp, b"Bug report ");
            push_i(&mut tbuf, &mut tp, round as i32);
        }
        b"not" => {
            push_b(&mut tbuf, &mut tp, b"Global notice ");
            push_i(&mut tbuf, &mut tp, round as i32);
        }
        b"gm" => push_b(&mut tbuf, &mut tp, b"+move 2100 2100"),
        _ => {
            push_b(&mut tbuf, &mut tp, b"Arg");
            push_i(&mut tbuf, &mut tp, round as i32);
        }
    }
    let raw1 = mk_pkt(c, cmd, &tbuf[..tp]);
    with_ctx(w, data, use_soa, |ctx| exec_msg_message_whisper(ctx, sink, c, &raw1));
    w.users[c].trade_mode = 0;

    // 2. srv / spk / pin
    tp = 0;
    let cmd2: &[u8] = match round % 3 {
        0 => {
            push_i(&mut tbuf, &mut tp, (2 + (round % 3)) as i32);
            b"srv"
        }
        1 => {
            push_b(&mut tbuf, &mut tp, b"Shout #");
            push_i(&mut tbuf, &mut tp, round as i32);
            b"spk"
        }
        _ => {
            push_b(&mut tbuf, &mut tp, b"123456789012345678901234567890123456");
            b"pin"
        }
    };
    let raw2 = mk_pkt(c, cmd2, &tbuf[..tp]);
    with_ctx(w, data, use_soa, |ctx| exec_msg_message_whisper(ctx, sink, c, &raw2));

    // 3. Guild/Summon commands
    let pname = w.mobs[peer].mob.mob_name;
    let pacc = w.users[peer].account_name;
    tp = 0;
    let (target_c, gcmd): (usize, &[u8]) = match round % 10 {
        0 => {
            let creator = 19 + (round % 4);
            w.mobs[creator].mob.guild = 0;
            w.mobs[creator].mob.coin = 200_000_000;
            w.mobs[creator].extra.citizen = 1;
            if use_soa {
                if let Some(bsoa) = w.broadcast_soa.as_mut() {
                    bsoa.update_slot(creator, &w.users[creator], &w.mobs[creator]);
                }
                if let Some(ws) = w.whisper_soa.as_mut() {
                    ws.update_guild_slot(creator, true, 0, w.session_state.ext[creator].guild_chat);
                }
            }
            push_b(&mut tbuf, &mut tp, b"G");
            tbuf[1] = b'0' + ((round / 100) % 10) as u8;
            tbuf[2] = b'0' + ((round / 10) % 10) as u8;
            tbuf[3] = b'0' + (round % 10) as u8;
            tp = 4;
            (creator, b"create")
        }
        1 => {
            let n = pname.iter().position(|&b| b == 0).unwrap_or(NAME_LENGTH);
            push_b(&mut tbuf, &mut tp, &pname[..n]);
            push_b(&mut tbuf, &mut tp, b" Sub");
            (c, b"subcreate")
        }
        2 => (1, b"summonguild"),
        3 => {
            let n = pname.iter().position(|&b| b == 0).unwrap_or(NAME_LENGTH);
            push_b(&mut tbuf, &mut tp, &pname[..n]);
            (2, b"summon")
        }
        4 => {
            let n = pacc.iter().position(|&b| b == 0).unwrap_or(NAME_LENGTH);
            push_b(&mut tbuf, &mut tp, b"+");
            push_b(&mut tbuf, &mut tp, &pacc[..n]);
            (2, b"relo")
        }
        5 => (c, b"fimguerra"),
        6 => (c, b"fimirma"),
        7 => {
            let n = pname.iter().position(|&b| b == 0).unwrap_or(NAME_LENGTH);
            push_b(&mut tbuf, &mut tp, &pname[..n]);
            (c, b"expulsar")
        }
        8 => {
            let n = pname.iter().position(|&b| b == 0).unwrap_or(NAME_LENGTH);
            push_b(&mut tbuf, &mut tp, &pname[..n]);
            (1, b"handover")
        }
        _ => (20, b"abandonar"),
    };
    let raw3 = mk_pkt(c, gcmd, &tbuf[..tp]);
    with_ctx(w, data, use_soa, |ctx| {
        exec_msg_message_whisper(ctx, sink, target_c, &raw3)
    });
    if round % 10 == 8 {
        w.mobs[1].mob.guild_level = 9;
        if use_soa {
            if let Some(bsoa) = w.broadcast_soa.as_mut() {
                bsoa.update_slot(1, &w.users[1], &w.mobs[1]);
            }
            if let Some(ws) = w.whisper_soa.as_mut() {
                ws.update_guild_slot(1, true, w.mobs[1].mob.guild, w.session_state.ext[1].guild_chat);
            }
        }
    }

    // 4. Guild/Ally/Party/Kingdom/Citizen chat + PM + /r + lookup
    tp = 0;
    let pn_len = pname.iter().position(|&b| b == 0).unwrap_or(NAME_LENGTH);
    let mname: &[u8] = match round % 7 {
        0 => {
            push_b(&mut tbuf, &mut tp, b"-guild hello ");
            push_i(&mut tbuf, &mut tp, round as i32);
            b""
        }
        1 => {
            push_b(&mut tbuf, &mut tp, b"--ally hello ");
            push_i(&mut tbuf, &mut tp, round as i32);
            b""
        }
        2 => {
            push_b(&mut tbuf, &mut tp, b"=party hello ");
            push_i(&mut tbuf, &mut tp, round as i32);
            b""
        }
        3 => {
            push_b(&mut tbuf, &mut tp, b"@@kingdom ");
            push_i(&mut tbuf, &mut tp, round as i32);
            b""
        }
        4 => {
            push_b(&mut tbuf, &mut tp, b"@citizen ");
            push_i(&mut tbuf, &mut tp, round as i32);
            b""
        }
        5 => {
            push_b(&mut tbuf, &mut tp, b"-pm text ");
            push_i(&mut tbuf, &mut tp, round as i32);
            &pname[..pn_len]
        }
        _ => {
            if round % 14 == 6 {
                &pname[..pn_len]
            } else {
                b"r"
            }
        }
    };
    let raw4 = mk_pkt(c, mname, &tbuf[..tp]);
    with_ctx(w, data, use_soa, |ctx| exec_msg_message_whisper(ctx, sink, c, &raw4));
}

pub(crate) fn run_one_seed(
    w: &mut Slice19WorldBuffers,
    sink: &mut Slice19BenchSink,
    data: &Slice19GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed(sink, seed, use_soa);
    sink.reset(w.ws.current_time, PLAYER_COUNT);
    for round in 0..128 {
        dispatch_round(w, sink, data, use_soa, round);
    }

    let mut ibuf = [0u8; ITEM_SIZE];
    for c in 1..=PLAYER_COUNT {
        sink.hash_i32(i32::from(w.mobs[c].mob.guild));
        sink.hash_i32(i32::from(w.mobs[c].mob.guild_level));
        sink.hash_i32(w.mobs[c].mob.coin);
        sink.hash_i32(i32::from(w.mobs[c].extra.citizen));
        sink.hash_i32(w.mobs[c].extra.donate_count);
        sink.hash_bytes(&w.mobs[c].extra.donate_last_time.to_le_bytes());
        sink.hash_bytes(&w.mobs[c].tab[..26]);
        sink.hash_bytes(&w.mobs[c].snd[..96]);
        for it in &w.mobs[c].mob.carry {
            hash_item(sink, it, &mut ibuf);
        }
        sink.hash_bytes(&w.whisper_state.last_chat[c]);
        sink.hash_i32(w.session_state.ext[c].message);
        sink.hash_i32(w.session_state.ext[c].test_keep_trade);
        sink.hash_i32(w.session_state.ext[c].bug_reported);
    }
    sink.hash_i32(w.whisper_state.guild_counter);
    sink.hash
}

/// Runs `seeds * reps` deterministic Slice 19 rounds returning per-seed digests and combined FNV-1a hash.
#[must_use]
pub fn run_workload_slice19(data: &Slice19GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice19WorldBuffers::new(use_soa);
    let mut sink = Slice19BenchSink::new();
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
