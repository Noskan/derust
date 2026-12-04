//! Slice 26 deterministic parity & PGO benchmark workload (`Server_Config`, `Server_Logs`, `Main`, `Server_Window`).

use std::fs;
use std::path::PathBuf;

use crate::systems::runtime_soa::{DIGITS2, RuntimeSoA};
use crate::systems::runtime_state::{
    IDC_EXIT, IDC_MOBRELOAD, IDC_READGAMECONFIG, IDC_READGUILD, IDC_READGUILDNAME, IDC_REBOOT, IDC_SAVEALL, NET_ACCEPT,
    NET_READ, NET_READBILL, NET_READDB, RuntimeContext, RuntimeMobSlot, RuntimeUserSlot, ServerRuntimeSink,
    ServerRuntimeState, TIMER_MIN, TIMER_SEC, W2_EVENT_CLOSE, W2_EVENT_COMMAND, W2_EVENT_TIMER, W2_NET_CLOSE,
    W2_NET_READ, W2_NET_WRITE, W2Event,
};
use crate::systems::server_boot::{run_tmsrv_boot, run_tmsrv_boot_soa};
use crate::systems::server_config::{read_config, write_game_config};
use crate::systems::server_logs::{crack_log, write_chat_log, write_item_log, write_server_log};
use crate::systems::server_window::{on_server_event, on_server_event_soa};
use crate::tables::{MAX_MOB, MAX_USER};
use crate::workload_slice26_setup::{
    SplitMix64, build_bench_server_list, hash_config_state, populate_hot_users, prepare_seed_files, reset_boot_state,
};
use crate::workload_slice26_sink::{BenchSlice26Sink, ScriptedSocketState, fnv_bytes, fnv_cstr, fnv_u64};

pub use crate::workload_slice26_data::Slice26GameData;

const CMDS: [i32; 7] = [
    IDC_EXIT,
    IDC_MOBRELOAD,
    IDC_REBOOT,
    IDC_SAVEALL,
    IDC_READGUILD,
    IDC_READGUILDNAME,
    IDC_READGAMECONFIG,
];

#[inline]
fn fmt_u32_stack(dst: &mut [u8], pos: &mut usize, mut v: u32) {
    let mut tmp = [0u8; 10];
    let mut p = 10usize;
    while v >= 100 {
        let r = (v % 100) as usize * 2;
        v /= 100;
        p -= 2;
        tmp[p..p + 2].copy_from_slice(&DIGITS2[r..r + 2]);
    }
    if v >= 10 {
        let r = (v as usize) * 2;
        p -= 2;
        tmp[p..p + 2].copy_from_slice(&DIGITS2[r..r + 2]);
    } else {
        p -= 1;
        tmp[p] = b'0' + v as u8;
    }
    let n = 10 - p;
    dst[*pos..*pos + n].copy_from_slice(&tmp[p..]);
    *pos += n;
}

#[inline]
fn format_evt_msg(buf: &mut [u8; 48], lc: i32, val: u32) -> usize {
    buf[..4].copy_from_slice(b"evt=");
    let mut pos = 4usize;
    fmt_u32_stack(buf, &mut pos, lc as u32);
    buf[pos..pos + 5].copy_from_slice(b" val=");
    pos += 5;
    fmt_u32_stack(buf, &mut pos, val);
    pos
}

fn dispatch_rep(
    ctx: &mut RuntimeContext<'_>,
    mut soa: Option<&mut RuntimeSoA>,
    mob_modes: &mut [i32],
    sink: &mut BenchSlice26Sink,
    s: u32,
    r: u32,
) -> u64 {
    let seed_mul = 0xD1B5_4A32_D192_ED03u64.wrapping_mul(u64::from(s + 1));
    let rep_mul = 0x94D0_49BB_1331_11EBu64.wrapping_mul(u64::from(r + 1));
    let mut rng = SplitMix64::new(seed_mul ^ rep_mul);
    sink.reset_trace();
    sink.use_mem_logs = true;
    sink.mock_time = 1_700_000_000 + i64::from(rng.range(0, 90_000_000));
    sink.mock_tick = 50_000u32.wrapping_add(s * 17 + r * 31);

    ctx.state.server_down = -1000;
    ctx.state.bill_counter = 0;
    ctx.state.config.billing = 1;
    ctx.state.config_ready = 1;
    ctx.state.log_open = true;
    ctx.state.chat_log_open = true;
    ctx.state.item_log_open = true;

    populate_hot_users(
        ctx.users,
        ctx.mobs,
        s.wrapping_mul(1009).wrapping_add(r.wrapping_mul(97)),
        (s % 5) as usize,
    );
    if let Some(s_mut) = soa.as_deref_mut() {
        for (dst, m) in mob_modes.iter_mut().zip(ctx.mobs[..MAX_USER].iter()) {
            *dst = m.mode;
        }
        s_mut.sync_from(ctx.users, mob_modes);
    }

    for step in 0..180i32 {
        let mut ev = W2Event::default();
        let bucket = (step + s as i32 + r as i32) % 20;
        if bucket < 9 {
            ev.code = NET_READ;
            let mut slot = rng.range(1, (MAX_USER - 1) as i32) as usize;
            if step % 15 == 14 {
                ev.fd = 999_999;
            } else {
                if ctx.users[slot].sock_fd == 0 {
                    slot = 1 + (step as usize % 500);
                }
                let fd = ctx.users[slot].sock_fd;
                ev.fd = if fd != 0 { fd as i32 } else { (1000 + slot) as i32 };
            }
            match step % 7 {
                0 => ev.net = W2_NET_WRITE,
                1 => ev.net = W2_NET_CLOSE,
                mode => {
                    ev.net = W2_NET_READ;
                    sink.script.receive_calls = 0;
                    sink.script.read_msg_err = 0;
                    sink.script.read_msg_err_code = 0;
                    match mode {
                        2 => {
                            sink.script.receive_ret = 1;
                            sink.script.read_msg_count = 3;
                        }
                        3 => {
                            sink.script.receive_ret = 1;
                            sink.script.read_msg_count = 2;
                            sink.script.read_msg_err = 1;
                            sink.script.read_msg_err_code = 77;
                        }
                        4 => {
                            sink.script.receive_ret = 0;
                            sink.script.receive_retry_ret = 1;
                            sink.script.read_msg_count = 1;
                        }
                        5 => {
                            sink.script.receive_ret = 0;
                            sink.script.receive_retry_ret = 0;
                        }
                        _ => sink.script.receive_ret = -1,
                    }
                }
            }
        } else if bucket < 13 {
            ev.code = NET_ACCEPT;
            ev.error = if step % 9 == 0 { 11 } else { 0 };
            sink.script.accept_ret = step % 7 != 0;
            sink.script.netguard_ret = step % 5 != 0;
            ctx.state.server_down = if step % 11 == 0 { 1 } else { -1000 };
        } else if bucket < 15 {
            ev.code = NET_READDB;
            sink.script.receive_calls = 0;
            sink.script.connect_db_pos = 0;
            match step % 4 {
                0 => ev.net = W2_NET_WRITE,
                1 => {
                    ev.net = W2_NET_READ;
                    sink.script.receive_ret = 1;
                    sink.script.read_msg_count = 2;
                    sink.script.read_msg_err = 0;
                }
                2 => {
                    ev.net = W2_NET_READ;
                    sink.script.receive_ret = 0;
                    sink.script.connect_db_results[0] = 1;
                }
                _ => {
                    ev.net = W2_NET_CLOSE;
                    sink.script.connect_db_results[0] = 0;
                    sink.script.connect_db_results[1] = 0;
                }
            }
        } else if bucket == 15 {
            ev.code = NET_READBILL;
            sink.script.receive_calls = 0;
            match step % 4 {
                0 => ev.net = W2_NET_WRITE,
                1 => {
                    ev.net = W2_NET_READ;
                    sink.script.receive_ret = 1;
                    sink.script.read_msg_count = 2;
                    sink.script.read_msg_err = step % 2;
                }
                2 => {
                    ev.net = W2_NET_READ;
                    sink.script.receive_ret = 0;
                }
                _ => ev.net = W2_NET_CLOSE,
            }
        } else if bucket < 18 {
            ev.code = W2_EVENT_TIMER;
            ev.id = if step % 2 == 0 { TIMER_SEC } else { TIMER_MIN };
        } else {
            ev.code = W2_EVENT_COMMAND;
            let cmd_idx = if step == 19 { 6 } else { (step % 6) as usize };
            ev.id = CMDS[cmd_idx];
        }
        if let Some(s_mut) = soa.as_deref_mut() {
            on_server_event_soa(ctx, s_mut, sink, &ev);
        } else {
            on_server_event(ctx, sink, &ev);
        }
    }

    let mut msg_buf = [0u8; 48];
    for lc in 0..120i32 {
        if lc % 15 == 14 {
            sink.mock_time += 73;
        }
        let ip = if lc % 3 == 0 {
            0u32
        } else {
            0xC0A8_0001u32.wrapping_add(rng.next_u32())
        };
        let mlen = format_evt_msg(&mut msg_buf, lc, rng.next_u32() % 10_000);
        let msg = &msg_buf[..mlen];
        let soa_opt = soa.as_deref_mut();
        match lc % 4 {
            0 => write_server_log(ctx, soa_opt, sink, msg, b"-sys", ip),
            1 => write_chat_log(ctx, soa_opt, sink, msg, b"Hero_0001", ip),
            2 => write_item_log(ctx, soa_opt, sink, msg, b"acc_0001", ip),
            _ => {
                let conn = match (lc / 4) % 4 {
                    0 => -5,
                    1 => rng.range(1, (MAX_USER - 1) as i32),
                    2 => (MAX_USER + 10) as i32,
                    _ => (MAX_MOB + 5) as i32,
                };
                crack_log(ctx, soa_opt, sink, conn, b" crack-detail");
            }
        }
    }

    let mut rep_h = sink.trace_hash;
    rep_h = fnv_cstr(rep_h, &sink.log_buf);
    rep_h = fnv_cstr(rep_h, &sink.chat_buf);
    rep_h = fnv_cstr(rep_h, &sink.item_buf);

    let close_ev = W2Event {
        code: W2_EVENT_CLOSE,
        ..W2Event::default()
    };
    ctx.state.config.billing = if r.is_multiple_of(2) { 1 } else { 0 };
    if let Some(s_mut) = soa {
        on_server_event_soa(ctx, s_mut, sink, &close_ev);
    } else {
        on_server_event(ctx, sink, &close_ev);
    }
    ctx.state.chat_log_open = false;
    ctx.state.item_log_open = false;

    rep_h = fnv_u64(rep_h, sink.trace_hash);
    rep_h = fnv_u64(rep_h, ctx.state.bill_counter as i64 as u64);
    rep_h = fnv_u64(rep_h, ctx.state.server_down as i64 as u64);
    rep_h
}

/// Runs Slice 26 deterministic parity & benchmark workload over real `game-tree` fixtures.
#[must_use]
pub fn run_workload_slice26(data: &Slice26GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let work_dir = PathBuf::from(format!("/tmp/tmsrv_slice26_rs_{}", std::process::id()));
    let _ = fs::create_dir_all(work_dir.join("Log"));
    let _ = fs::create_dir_all(work_dir.join("chat_log"));
    let _ = fs::create_dir_all(work_dir.join("item_log"));

    let bench_list = build_bench_server_list(data);
    let mut state = ServerRuntimeState::default();
    let mut users = vec![RuntimeUserSlot::default(); MAX_USER];
    let mut mobs = vec![RuntimeMobSlot::default(); MAX_MOB];
    let mut mob_modes = vec![0i32; MAX_USER];
    let mut soa = RuntimeSoA::new();
    let mut sink = BenchSlice26Sink::new(work_dir.clone());

    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = 0xcbf2_9ce4_8422_2325u64;

    for s in 0..seeds {
        let mut seed_h = 0xcbf2_9ce4_8422_2325u64;
        let saved_listen_sock;
        {
            let mut prng = SplitMix64::new(0x9E37_79B9_7F4A_7C15u64.wrapping_mul(u64::from(s + 1)));
            reset_boot_state(&mut state, &bench_list);
            sink.use_mem_logs = false;
            sink.reset_trace();
            sink.mock_time = 1_700_000_000 + i64::from(prng.range(0, 90_000_000));
            sink.mock_tick = 1000u32.wrapping_add(s * 37);
            prepare_seed_files(&work_dir, data, s);

            sink.script = ScriptedSocketState {
                connect_db_results: [if s % 7 == 6 { 0 } else { 1 }, 0, 0, 0],
                connect_db_pos: 0,
                connect_bill_result: if s.is_multiple_of(3) { 0 } else { 1 },
                ..ScriptedSocketState::default()
            };

            let mut ctx = RuntimeContext {
                state: &mut state,
                users: &mut users,
                mobs: &mut mobs,
                listen_sock_fd: 0,
            };
            let main_ret = if use_soa {
                run_tmsrv_boot_soa(&mut ctx, &mut soa, &mut sink)
            } else {
                run_tmsrv_boot(&mut ctx, &mut sink)
            };
            saved_listen_sock = ctx.listen_sock_fd;
            seed_h = fnv_u64(seed_h, main_ret as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.server_group as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.server_index as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.num_server_in_group as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.test_server as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.local_server as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.config.billing as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.last_log_day as i64 as u64);
            seed_h = fnv_u64(seed_h, ctx.state.last_chat_log_day as i64 as u64);
            let db_a = ctx.state.db_server_addr;
            let bi_a = ctx.state.bill_server_addr;
            seed_h = fnv_cstr(seed_h, &db_a);
            seed_h = fnv_cstr(seed_h, &bi_a);
            seed_h = fnv_u64(seed_h, ctx.state.bill_server_port as i64 as u64);

            let _ = sink.write_text_file("gameconfig.txt", &data.gameconfig);
            read_config(&mut ctx, &mut sink, use_soa);
            ctx.state.config_ready = 1;
            write_game_config(&ctx, &mut sink, use_soa);
            let written_gc = sink.read_text_file("gameconfig.txt").unwrap_or_default();
            seed_h = fnv_bytes(seed_h, &written_gc);
            read_config(&mut ctx, &mut sink, use_soa);
            seed_h = hash_config_state(seed_h, ctx.state);

            for c in 0..4 {
                for t in 0..4 {
                    for lv in 0..400 {
                        if let Some(bucket) = ctx.state.level_items.get_rewards(c, t, lv) {
                            for (sl, it) in bucket.iter().enumerate() {
                                if it.index != 0 {
                                    seed_h = fnv_u64(seed_h, ((c << 16) | (t << 12) | (lv << 3) | sl) as u64);
                                    seed_h = fnv_u64(seed_h, u64::from(it.index as u16));
                                    seed_h = fnv_u64(seed_h, u64::from(it.effects[0].effect));
                                    seed_h = fnv_u64(seed_h, u64::from(it.effects[0].value));
                                }
                            }
                        }
                    }
                }
            }
            seed_h = fnv_u64(seed_h, sink.trace_hash);
            ctx.state.log_open = false;
            ctx.state.chat_log_open = false;
            ctx.state.item_log_open = false;
        }

        for r in 0..reps {
            let mut ctx = RuntimeContext {
                state: &mut state,
                users: &mut users,
                mobs: &mut mobs,
                listen_sock_fd: saved_listen_sock,
            };
            let rep_h = if use_soa {
                dispatch_rep(&mut ctx, Some(&mut soa), &mut mob_modes, &mut sink, s, r)
            } else {
                dispatch_rep(&mut ctx, None, &mut mob_modes, &mut sink, s, r)
            };
            seed_h = fnv_u64(seed_h, rep_h);
        }
        digests.push(seed_h);
        combined = fnv_u64(combined, seed_h);
    }

    let _ = fs::remove_dir_all(&work_dir);
    (digests, combined)
}
