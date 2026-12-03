//! Deterministic SplitMix64 PRNG and C++-mirrored setup builders for Slice 26.

use std::fs;
use std::path::Path;

use crate::loaders::world_tables::ServerListTable;
use crate::systems::runtime_soa::DIGITS2;
use crate::systems::runtime_state::{RuntimeMobSlot, RuntimeUserSlot, ServerRuntimeState};
use crate::systems::server_boot::parse_ipv4_c_str;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::sec_timer_tables::USER_EMPTY;
use crate::tables::{MAX_MOB, MAX_USER, USER_PLAY};
use crate::workload_slice26_data::Slice26GameData;
use crate::workload_slice26_sink::fnv_u64;

const USER_SELCHAR: i32 = 11;
const ADMIN_RESERV: usize = 10;

/// Exact SplitMix64 PRNG matching `legacy_tmsrv_slice26_bench.cpp::SplitMix`.
pub struct SplitMix64 {
    s: u64,
}

impl SplitMix64 {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { s: seed }
    }

    #[inline]
    pub fn next(&mut self) -> u64 {
        self.s = self.s.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.s;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        (self.next() >> 32) as u32
    }

    #[inline]
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (hi - lo + 1) as u32;
        lo + (self.next_u32() % span) as i32
    }
}

/// Decodes `serverlist.bin` and adds synthetic group `3` (`192.168.0.153`) & `4` (`192.168.0.50`).
#[must_use]
pub fn build_bench_server_list(data: &Slice26GameData) -> ServerListTable {
    let mut table = data.base_server_list.clone();
    let _ = &data.server_list_bin;
    let extra = b"3 0 192.168.0.153\n3 1 10.0.3.1\n4 0 192.168.0.50\n4 1 10.0.4.1\n";
    let mut txt = Vec::with_capacity(512);
    for g in 0..crate::tables::MAX_SERVERGROUP {
        for s in 0..crate::tables::MAX_SERVERNUMBER {
            if let Some(ip) = table.get(g, s)
                && !ip.is_empty()
            {
                txt.extend_from_slice(format!("{g} {s} ").as_bytes());
                txt.extend_from_slice(ip);
                txt.push(b'\n');
            }
        }
    }
    txt.extend_from_slice(extra);
    table = ServerListTable::from_txt_bytes(&txt);
    table
}

/// Resets `ServerRuntimeState` to the exact initial C++ global state before `Main`.
pub fn reset_boot_state(state: &mut ServerRuntimeState, bench_list: &ServerListTable) {
    state.server_list = bench_list.clone();
    state.config_ready = 0;
    state.server_group = 0;
    state.server_index = 0;
    state.num_server_in_group = 0;
    state.test_server = 0;
    state.local_server = 0;
    state.db_server_addr = [0u8; 32];
    state.db_server_port = 0;
    state.bill_server_addr = [0u8; 32];
    state.bill_server_port = 0;
    state.bill_counter = 0;
    state.server_down = -1000;
    state.kefra_live = 0;
    state.last_log_day = 0;
    state.last_chat_log_day = 0;
    state.last_item_log_day = 0;
    state.log_open = false;
    state.chat_log_open = false;
    state.item_log_open = false;
    state.local_ip = [0u8; 4];
    state.temp_buf = [0u8; 4096];
    state.temp_len = 0;

    let c = &mut state.config;
    c.billing = 0;
    c.free_exp = 0;
    c.char_sel_bill = 0;
    c.potion_count = 100;
    c.party_bonus = 100;
    c.guild_board = 0;
    c.double_mode = 0;
    c.dungeon_event = 1;
    c.dead_point = 0;
    c.stat_sapphire = 30;
    c.br_item = 0;
    c.party_dif = 250;
    c.kefra_live = 0;
    c.g_torre_hour = 21;
    c.rvr_hour = 20;
    c.is_drop_item = 0;
    c.br_hour = 19;
    c.max_nightmare = 3;
    c.potion_delay = 100;
    c.ev_index = 0;
    c.ev_delete = 0;
    c.ev_on = 0;
    c.ev_item = 0;
    c.ev_rate = 0;
    c.ev_start_index = 0;
    c.ev_current_index = 0;
    c.ev_end_index = 0;
    c.ev_notice = 0;
    c.drop_bonus = [0; 64];
    c.treasures = Default::default();
    state.level_items.clear();
}

#[inline]
fn write_prefix_num4(dst: &mut [u8; 16], prefix: &[u8], i: usize) {
    dst.fill(0);
    let plen = prefix.len();
    dst[..plen].copy_from_slice(prefix);
    let hi = (i / 100) % 100;
    let lo = i % 100;
    dst[plen] = DIGITS2[hi * 2];
    dst[plen + 1] = DIGITS2[hi * 2 + 1];
    dst[plen + 2] = DIGITS2[lo * 2];
    dst[plen + 3] = DIGITS2[lo * 2 + 1];
}

/// Populates `users[0..MAX_USER]` and `mobs[0..MAX_MOB]` matching `populate_hot_users`.
pub fn populate_hot_users(users: &mut [RuntimeUserSlot], mobs: &mut [RuntimeMobSlot], seed: u32, fill_mode: usize) {
    let mut rng = SplitMix64::new(0xD1B5_4A32_D192_ED03 ^ u64::from(seed));
    for (i, u) in users.iter_mut().enumerate().take(MAX_USER) {
        u.account_name = [0u8; 16];
        u.recv_pos = ((i * 3) % 512) as i32;
        u.proc_pos = ((i * 2) % 256) as i32;
        u.send_pos = (i % 128) as i32;
        if i == 0 {
            u.mode = USER_EMPTY;
            u.sock_fd = 0;
            continue;
        }
        let active = match fill_mode {
            3 => true,
            4 => i < MAX_USER - ADMIN_RESERV,
            _ => i < 850 || i % 4 != 0,
        };
        if active {
            u.mode = if i % 5 == 0 { USER_SELCHAR } else { USER_PLAY };
            u.sock_fd = (1000 + i) as u32;
            u.ip = 0x0A00_0001u32.wrapping_add(rng.next_u32());
            write_prefix_num4(&mut u.account_name, b"acc_", i);
        } else {
            u.mode = USER_EMPTY;
            u.sock_fd = 0;
            u.ip = 0;
        }
        mobs[i].mode = u.mode;
        write_prefix_num4(&mut mobs[i].mob_name, b"Hero_", i);
    }
    for (i, m) in mobs
        .iter_mut()
        .enumerate()
        .take(MAX_MOB.min(MAX_USER + 200))
        .skip(MAX_USER)
    {
        m.mode = 1;
        write_prefix_num4(&mut m.mob_name, b"Monster_", i);
    }
    let _ = cstr_bytes;
    let _ = parse_ipv4_c_str;
}

/// FNV-1a digest over all active `GameConfig` fields matching C++ `hash_config_state`.
#[must_use]
pub fn hash_config_state(mut h: u64, st: &ServerRuntimeState) -> u64 {
    let c = &st.config;
    for v in [
        c.ev_index,
        c.ev_delete,
        c.ev_on,
        c.ev_item,
        c.ev_rate,
        c.ev_start_index,
        c.ev_current_index,
        c.ev_end_index,
        c.ev_notice,
        c.double_mode,
        c.dungeon_event,
        c.dead_point,
        c.stat_sapphire,
        c.br_item,
        c.billing,
        c.free_exp,
        c.char_sel_bill,
        c.potion_count,
        c.party_bonus,
        c.guild_board,
    ] {
        h = fnv_u64(h, v as i64 as u64);
    }
    for v in &c.drop_bonus {
        h = fnv_u64(h, *v as i64 as u64);
    }
    for tr in &c.treasures {
        h = fnv_u64(h, u64::from(tr.source as u16));
        for i in 0..5 {
            let it = &tr.targets[i];
            h = fnv_u64(h, u64::from(it.index as u16));
            h = fnv_u64(h, u64::from(it.effects[0].effect));
            h = fnv_u64(h, u64::from(it.effects[0].value));
            h = fnv_u64(h, u64::from(it.effects[1].effect));
            h = fnv_u64(h, u64::from(it.effects[1].value));
            h = fnv_u64(h, u64::from(tr.rates[i] as u16));
        }
    }
    for v in [
        c.party_dif,
        c.kefra_live,
        c.g_torre_hour,
        c.rvr_hour,
        c.is_drop_item,
        c.br_hour,
        c.max_nightmare,
        c.potion_delay,
    ] {
        h = fnv_u64(h, v as i64 as u64);
    }
    h
}

/// Writes per-seed config/ip fixtures into temporary boot directory matching C++ Phase A.
pub fn prepare_seed_files(work_dir: &Path, data: &Slice26GameData, s: u32) {
    let gc_path = work_dir.join("gameconfig.txt");
    let _ = fs::remove_file(&gc_path);
    match s % 10 {
        1 => {}
        2 => {
            let _ = fs::write(&gc_path, b"Wrong Header Line1\n");
        }
        3 => {
            let _ = fs::write(
                &gc_path,
                b"Drop Item Event Settings:\n   evindex 1 evdelete 0 evon 0 evitem 475 evrate 40 evstart 1 2 3 1\nEtc Event Settings:\n   bad 0 deadpoint 0 dungeonevent 1 statsapphire 30 battleroyal 0\n",
            );
        }
        _ => {
            let _ = fs::write(&gc_path, &data.gameconfig);
        }
    }
    let li_path = work_dir.join("LevelItem.txt");
    if s % 17 == 16 {
        let _ = fs::remove_file(&li_path);
    } else {
        let _ = fs::write(&li_path, &data.level_item);
    }
    let lip_path = work_dir.join("localip.txt");
    match s % 5 {
        0 => {
            let _ = fs::write(&lip_path, b"127.0.0.1\n");
        }
        1 => {
            let _ = fs::write(&lip_path, b"10.0.3.1\n");
        }
        2 => {
            let _ = fs::write(&lip_path, b"10.0.4.1\n");
        }
        3 => {
            let _ = fs::write(&lip_path, b"10.99.88.77\n");
        }
        _ => {
            let ip_len = data.group0_ip.iter().position(|&b| b == 0).unwrap_or(64);
            if ip_len > 0 {
                let _ = fs::write(&lip_path, &data.group0_ip[..ip_len]);
            } else {
                let _ = fs::write(&lip_path, b"127.0.0.1\n");
            }
        }
    }
    let bi_path = work_dir.join("biserver.txt");
    if s.is_multiple_of(2) {
        let _ = fs::write(&bi_path, b"10.10.0.2 8822\n");
    } else {
        let _ = fs::remove_file(&bi_path);
    }
}
