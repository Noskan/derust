//! Unit, integration, and real `game-tree` tests for TMSrv Slice 26
//! (`Server_Config`, `Server_Logs`, `Main`, `Server_Window`).

use std::collections::HashMap;
use std::path::Path;

use tmsrv_core::loaders::world_tables::ServerListTable;
use tmsrv_core::systems::runtime_soa::{
    RuntimeSoA, find_empty_user_scalar, find_empty_user_simd, find_user_from_socket_scalar, find_user_from_socket_simd,
};
use tmsrv_core::systems::runtime_state::{
    IDC_EXIT, IDC_MOBRELOAD, IDC_READGAMECONFIG, IDC_READGUILD, IDC_READGUILDNAME, IDC_REBOOT, IDC_SAVEALL, LogChannel,
    NET_ACCEPT, NET_READ, NET_READBILL, NET_READDB, RuntimeContext, RuntimeMobSlot, RuntimeUserSlot, ServerRuntimeSink,
    ServerRuntimeState, TIMER_MIN, TIMER_SEC, W2_EVENT_CLOSE, W2_EVENT_COMMAND, W2_EVENT_TIMER, W2_NET_CLOSE,
    W2_NET_READ, W2_NET_WRITE, W2Event, epoch_to_utc_tm,
};
use tmsrv_core::systems::server_boot::{
    parse_ipv4_c_str, register_operator_commands, run_tmsrv_boot, run_tmsrv_boot_soa,
};
use tmsrv_core::systems::server_config::{
    read_config, read_config_bytes, read_level_item_bytes, read_level_item_config,
};
use tmsrv_core::systems::server_config_fmt::{format_game_config_fast, format_game_config_scalar, write_game_config};
use tmsrv_core::systems::server_logs::{
    crack_log, start_chat_log, start_item_log, start_log, write_chat_log, write_item_log, write_server_log,
};
use tmsrv_core::systems::server_window::{build_list, on_server_event, on_server_event_soa, process_event_batch_soa};
use tmsrv_core::tables::{MAX_MOB, MAX_USER, USER_PLAY};
use tmsrv_core::workload_slice26::{Slice26GameData, run_workload_slice26};

#[derive(Default)]
struct MockRuntimeSink {
    epoch: i64,
    tick: u32,
    files: HashMap<String, Vec<u8>>,
    alerts: Vec<(String, String)>,
    opened_logs: Vec<(LogChannel, String)>,
    closed_logs: Vec<LogChannel>,
    logs_general: Vec<Vec<u8>>,
    logs_chat: Vec<Vec<u8>>,
    logs_item: Vec<Vec<u8>>,
    commands: Vec<(i32, String)>,
    timers: Vec<(i32, u32)>,
    closed_fds: Vec<i32>,
    sleeps: Vec<u32>,
    quits: Vec<i32>,
    generated_mobs: Vec<(i32, i32, i32)>,
    client_msgs: Vec<(usize, String)>,
    events: Vec<&'static str>,
    db_connect_seq: Vec<i32>,
    db_connect_idx: usize,
    bill_connect_ret: i32,
    recv_db_ret: i32,
    recv_bill_ret: i32,
    user_recv_seq: Vec<(i32, i32)>,
    user_recv_idx: usize,
    read_msgs: Vec<(i32, i32, Vec<u8>)>,
    accept_ok: bool,
    accept_fd: u32,
    netguard_ok: bool,
    metrics: Vec<(usize, i64)>,
}

impl ServerRuntimeSink for MockRuntimeSink {
    fn now_epoch(&mut self) -> i64 {
        self.epoch
    }
    fn tick_count(&mut self) -> u32 {
        self.tick
    }
    fn server_alert(&mut self, text: &str, caption: &str) {
        self.alerts.push((text.to_string(), caption.to_string()));
    }
    fn open_log_file(&mut self, channel: LogChannel, path: &str) {
        self.opened_logs.push((channel, path.to_string()));
    }
    fn write_log_line(&mut self, channel: LogChannel, line: &[u8]) {
        match channel {
            LogChannel::General => self.logs_general.push(line.to_vec()),
            LogChannel::Chat => self.logs_chat.push(line.to_vec()),
            LogChannel::Item => self.logs_item.push(line.to_vec()),
        }
    }
    fn close_log_file(&mut self, channel: LogChannel) {
        self.closed_logs.push(channel);
    }
    fn read_text_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }
    fn write_text_file(&mut self, path: &str, data: &[u8]) -> bool {
        self.files.insert(path.to_string(), data.to_vec());
        true
    }

    fn w2_loop_init(&mut self) {
        self.events.push("loop_init");
    }
    fn w2_loop_add_command(&mut self, id: i32, label: &str) {
        self.commands.push((id, label.to_string()));
    }
    fn w2_loop_set_timer(&mut self, id: i32, ms: u32) {
        self.timers.push((id, ms));
    }
    fn w2_loop_post_close(&mut self) {
        self.events.push("post_close");
    }
    fn w2_loop_quit(&mut self, code: i32) {
        self.quits.push(code);
    }
    fn w2_loop_run(&mut self) -> i32 {
        self.events.push("loop_run");
        0
    }
    fn w2_close_socket(&mut self, fd: i32) {
        self.closed_fds.push(fd);
    }
    fn w2_sleep_ms(&mut self, ms: u32) {
        self.sleeps.push(ms);
    }

    fn base_init_module_dir(&mut self) {
        self.events.push("init_dir");
    }
    fn base_initialize_hit_rate(&mut self) {
        self.events.push("init_hit");
    }
    fn base_initialize_guild_name(&mut self) {
        self.events.push("init_guild_name");
    }
    fn read_files_ctor(&mut self) {
        self.events.push("read_files_ctor");
    }
    fn read_guild(&mut self) {
        self.events.push("read_guild");
    }
    fn write_guild(&mut self) {
        self.events.push("write_guild");
    }
    fn read_castle_quest(&mut self) {
        self.events.push("read_castle");
    }
    fn read_npc_generator(&mut self) {
        self.events.push("read_npcgen");
    }

    fn tm_metrics_init(&mut self) {
        self.events.push("metrics_init");
    }
    fn tm_metric_add(&mut self, id: usize, n: i64) {
        self.metrics.push((id, n));
    }
    fn tm_metrics_sec_timer(&mut self) {
        self.events.push("metrics_sec");
    }
    fn process_sec_timer(&mut self) {
        self.events.push("sec_timer");
    }
    fn process_min_timer(&mut self) {
        self.events.push("min_timer");
    }

    fn reboot(&mut self) {
        self.events.push("reboot");
    }
    fn save_all(&mut self) {
        self.events.push("save_all");
    }
    fn set_castle_door(&mut self, state: i32) {
        self.events
            .push(if state == 1 { "castle_door_1" } else { "castle_door" });
    }
    fn set_coloseum_door(&mut self, _state: i32) {
        self.events.push("col_door_1");
    }
    fn set_coloseum_door2(&mut self, _state: i32) {
        self.events.push("col_door_2");
    }
    fn guild_zone_report(&mut self) {
        self.events.push("guild_report");
    }
    fn generate_mob(&mut self, index: i32, x: i32, y: i32) {
        self.generated_mobs.push((index, x, y));
    }
    fn send_billing2(&mut self, _hostlong: i32) {
        self.events.push("send_billing2");
    }

    fn connect_db_server(&mut self, _host: &[u8], _port: i32, _ip: i32, _channel: i32) -> i32 {
        let idx = self.db_connect_idx;
        self.db_connect_idx += 1;
        self.db_connect_seq.get(idx).copied().unwrap_or(1)
    }
    fn connect_bill_server(&mut self, _host: &[u8], _port: i32, _ip: i32, _channel: i32) -> i32 {
        self.bill_connect_ret
    }
    fn set_max_send_buffer(&mut self, _size: i32) {
        self.events.push("max_send_buf");
    }
    fn start_listen(&mut self, _ip: i32, _port: i32, _channel: i32) {
        self.events.push("start_listen");
    }
    fn close_db_socket(&mut self) {
        self.events.push("close_db");
    }
    fn close_bill_socket(&mut self) {
        self.events.push("close_bill");
    }
    fn send_db_message(&mut self) {
        self.events.push("send_db");
    }
    fn send_bill_message(&mut self) {
        self.events.push("send_bill");
    }
    fn drain_db_send(&mut self, _timeout_ms: i32) {
        self.events.push("drain_db");
    }
    fn recv_db(&mut self) -> i32 {
        self.recv_db_ret
    }
    fn read_db_message(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        self.pop_msg(out, err, err_code)
    }
    fn process_db_message(&mut self, _msg: &[u8]) {
        self.events.push("proc_db");
    }
    fn recv_bill(&mut self) -> i32 {
        self.recv_bill_ret
    }
    fn read_bill_message(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        self.pop_msg(out, err, err_code)
    }
    fn process_bill_message(&mut self, _msg: &[u8]) {
        self.events.push("proc_bill");
    }

    fn send_user_message(&mut self, _user_idx: usize) {
        self.events.push("send_user");
    }
    fn recv_user(&mut self, _user_idx: usize) -> (i32, i32) {
        let idx = self.user_recv_idx;
        self.user_recv_idx += 1;
        self.user_recv_seq.get(idx).copied().unwrap_or((1, 0))
    }
    fn read_user_message(&mut self, _user_idx: usize, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        self.pop_msg(out, err, err_code)
    }
    fn process_client_message(&mut self, _user_idx: usize, _msg: &[u8], _is_server: i32) {
        self.events.push("proc_client");
    }
    fn accept_user(&mut self, _user_idx: usize, _listen_sock: u32) -> (bool, u32) {
        (self.accept_ok, self.accept_fd)
    }
    fn netguard_accept(&mut self, _user_idx: usize) -> bool {
        self.netguard_ok
    }
    fn send_client_message(&mut self, user_idx: usize, msg: &[u8]) {
        let end = msg.iter().position(|&b| b == 0).unwrap_or(msg.len());
        self.client_msgs
            .push((user_idx, String::from_utf8_lossy(&msg[..end]).into_owned()));
    }
    fn close_user(&mut self, _user_idx: usize) {
        self.events.push("close_user");
    }
}

impl MockRuntimeSink {
    fn pop_msg(&mut self, out: &mut [u8], err: &mut i32, err_code: &mut i32) -> usize {
        if self.read_msgs.is_empty() {
            *err = 0;
            *err_code = 0;
            return 0;
        }
        let (e, ec, payload) = self.read_msgs.remove(0);
        *err = e;
        *err_code = ec;
        let n = payload.len().min(out.len());
        out[..n].copy_from_slice(&payload[..n]);
        n
    }
}

struct Env {
    state: ServerRuntimeState,
    users: Vec<RuntimeUserSlot>,
    mobs: Vec<RuntimeMobSlot>,
    soa: RuntimeSoA,
}

impl Env {
    fn new() -> Self {
        Self {
            state: ServerRuntimeState::default(),
            users: vec![RuntimeUserSlot::default(); MAX_USER],
            mobs: vec![RuntimeMobSlot::default(); MAX_MOB],
            soa: RuntimeSoA::new(),
        }
    }
    fn ctx(&mut self) -> RuntimeContext<'_> {
        RuntimeContext {
            state: &mut self.state,
            users: &mut self.users,
            mobs: &mut self.mobs,
            listen_sock_fd: 50,
        }
    }
    fn ctx_and_soa(&mut self) -> (RuntimeContext<'_>, &mut RuntimeSoA) {
        (
            RuntimeContext {
                state: &mut self.state,
                users: &mut self.users,
                mobs: &mut self.mobs,
                listen_sock_fd: 50,
            },
            &mut self.soa,
        )
    }
    fn sync(&mut self) {
        let mm: Vec<i32> = self.mobs[..MAX_USER].iter().map(|m| m.mode).collect();
        self.soa.sync_from(&self.users, &mm);
    }
}

fn valid_gameconfig_bytes(party_bonus: i32, potion_delay_token: &str) -> Vec<u8> {
    let mut s = String::new();
    s.push_str("Drop Item Event Settings:\n");
    s.push_str("   evindex 1   evdelete 0   evon 1   evitem 475   evrate 40   evstart 1 126 30000 1\n");
    s.push_str("Etc Event Settings:\n");
    s.push_str("   double 2   deadpoint 5   dungeonevent 3   statsapphire 30    battleroyal 7\n");
    s.push_str("Billing Settings:\n");
    s.push_str(&format!(
        "   billmode 1   freeexp 35   charselbill 1    potioncount 100   partybonus {party_bonus}   guildboard 1\n"
    ));
    s.push_str("Item Drop Bonus Settings:\n");
    for _ in 0..4 {
        s.push_str("   100 100 100 100 100 100 100 100   100 100 100 100 100 100 100 100\n");
    }
    s.push_str("Treasure Settings:\n");
    for _ in 0..8 {
        s.push_str("777   401 43 2 26 1   0 0 0 0 0   0 0 0 0 0   0 0 0 0 0   0 0 0 0 0\n");
        s.push_str("       100                  0                    0                    0                    0\n");
    }
    s.push_str("Etc Settings:\n");
    s.push_str(&format!(
        "   partydif 250   kefrastatus 1   GTorreHour 21    RVRHour 20    DropItem 1   BRHour 19   maxNightmare 3   PotionDelay {potion_delay_token}\n"
    ));
    s.into_bytes()
}

#[test]
fn slice26_gameconfig_and_levelitem_cover_all_branches_and_formats() {
    let mut e = Env::new();
    let mut s = MockRuntimeSink::default();

    // config_ready == 0 guard skips write
    write_game_config(&e.ctx(), &mut s, false);
    assert!(s.files.is_empty());

    // Missing file generates default via scalar and fast formatters cleanly
    read_config(&mut e.ctx(), &mut s, false);
    assert_eq!(e.state.config_ready, 1);
    assert!(s.alerts[0].0.contains("no gameconfig.txt"));
    let generated_scalar = s.files["gameconfig.txt"].clone();
    let generated_fast = format_game_config_fast(&e.ctx());
    assert_eq!(generated_scalar, generated_fast);

    // Malformed lines 1..13 alerts
    let valid = valid_gameconfig_bytes(150, "1234");
    read_config_bytes(&mut e.ctx(), &mut s, &valid);
    assert_eq!(e.state.config.party_bonus, 150);
    // %3d truncation on Line 13: "1234" -> 123
    assert_eq!(e.state.config.potion_delay, 123);
    // Legacy swap parity: deadpoint token -> dungeon_event, dungeonevent token -> dead_point
    assert_eq!(e.state.config.dungeon_event, 5);
    assert_eq!(e.state.config.dead_point, 3);
    // Fast == Scalar roundtrip even with non-zero fields and negative rates
    e.state.config.drop_bonus[0] = -7;
    e.state.config.treasures[0].source = -1;
    assert_eq!(format_game_config_scalar(&e.ctx()), format_game_config_fast(&e.ctx()));

    // Out-of-bounds partybonus clamps to 100 (low & high)
    read_config_bytes(&mut e.ctx(), &mut s, &valid_gameconfig_bytes(10, "90"));
    assert_eq!(e.state.config.party_bonus, 100);
    read_config_bytes(&mut e.ctx(), &mut s, &valid_gameconfig_bytes(250, "90"));
    assert_eq!(e.state.config.party_bonus, 100);

    // Line-by-line error alerts
    let lines: Vec<String> = String::from_utf8(valid_gameconfig_bytes(100, "90"))
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    for (idx, expected) in [
        (0, "Line1"),
        (1, "Line2"),
        (2, "Line3"),
        (3, "Line4"),
        (4, "Line5"),
        (5, "Line6"),
        (6, "Line7"),
        (7, "Line8"),
        (8, "Line9"),
        (9, "Line10"),
        (10, "Line11"),
        (11, "Line12"),
    ] {
        s.alerts.clear();
        let mut bad = lines.clone();
        bad[idx] = if idx == 7 || idx == 8 || idx == 9 || idx == 10 {
            "10000 ".repeat(16)
        } else {
            "BAD TOKEN XYZ".to_string()
        };
        let payload = format!("{}\n", bad.join("\n"));
        read_config_bytes(&mut e.ctx(), &mut s, payload.as_bytes());
        assert!(s.alerts.last().unwrap().0.contains(expected), "failed {expected}");
    }
    // Line 13 header & value alerts
    let hdr13_idx = lines.len() - 2;
    for (bad_idx, bad_val) in [(hdr13_idx, "BadEtc:"), (hdr13_idx + 1, "partydif abc")] {
        s.alerts.clear();
        let mut bad = lines.clone();
        bad[bad_idx] = bad_val.to_string();
        let payload = format!("{}\n", bad.join("\n"));
        read_config_bytes(&mut e.ctx(), &mut s, payload.as_bytes());
        assert!(s.alerts.last().unwrap().0.contains("Line13"));
    }

    // LevelItem missing & parsing
    s.alerts.clear();
    read_level_item_config(&mut e.ctx(), &mut s);
    assert_eq!(s.alerts.last().unwrap().0, "no LevelItem.txt");

    let li_sample = b"# comment\n   \n4 4 10 471 43 1 2 3 4 5\n4 4 10 472\n4 4 10 473\n4 4 10 474\n4 4 10 475 ignored\n1 2 5\n9 0 10 471\n0 0 10 99999\n";
    read_level_item_bytes(&mut e.ctx(), li_sample);
    let bucket = e.state.level_items.get_rewards(2, 3, 10).unwrap();
    assert_eq!(bucket.map(|x| x.index), [471, 472, 473, 474]);
}

#[test]
fn slice26_logs_cracklog_and_utc_calendar_cover_all_paths() {
    assert_eq!(epoch_to_utc_tm(0).year, 1970);
    assert_eq!(epoch_to_utc_tm(-86400).day, 31);
    let tm_leap = epoch_to_utc_tm(1_709_164_800); // 2024-02-29 00:00:00 UTC
    assert_eq!((tm_leap.year, tm_leap.month, tm_leap.day), (2024, 2, 29));

    let mut e = Env::new();
    let mut s = MockRuntimeSink {
        epoch: 1_709_164_805,
        ..Default::default()
    };

    // Closed logs write nothing
    write_server_log(&e.ctx(), None, &mut s, b"a", b"b", 0);
    assert!(s.logs_general.is_empty());

    // Open + reopen triggers close_log_file
    start_log(&mut e.ctx(), &mut s);
    start_log(&mut e.ctx(), &mut s);
    start_chat_log(&mut e.ctx(), &mut s);
    start_chat_log(&mut e.ctx(), &mut s);
    start_item_log(&mut e.ctx(), &mut s);
    start_item_log(&mut e.ctx(), &mut s);
    assert_eq!(s.closed_logs.len(), 3);
    assert_eq!(e.state.last_log_day, 29);

    // Compare scalar vs SoA LUT across ip=0, non-zero ip with >=100 / 10..99 / <10 octets, and truncation
    let ip = u32::from_le_bytes([200, 15, 3, 1]);
    let long_msg = vec![b'X'; 1100];
    write_server_log(&e.ctx(), None, &mut s, &long_msg, b"-sys", ip);
    {
        let (ctx, soa) = e.ctx_and_soa();
        write_server_log(&ctx, Some(soa), &mut s, &long_msg, b"-sys", ip);
    }
    assert_eq!(s.logs_general[0], s.logs_general[1]);
    assert_eq!(s.logs_general[0].len(), 1023);

    write_chat_log(&e.ctx(), None, &mut s, b"hi", b"p1", 0);
    {
        let (ctx, soa) = e.ctx_and_soa();
        write_chat_log(&ctx, Some(soa), &mut s, b"hi", b"p1", 0);
    }
    assert_eq!(s.logs_chat[0], s.logs_chat[1]);

    write_item_log(&e.ctx(), None, &mut s, b"drop", b"acc", ip);
    {
        let (ctx, soa) = e.ctx_and_soa();
        write_item_log(&ctx, Some(soa), &mut s, b"drop", b"acc", ip);
    }
    assert_eq!(s.logs_item[0], s.logs_item[1]);

    // CrackLog all 4 conn regimes + AccountName[14..15] clearing on unterminated 16B name
    e.users[5].mode = USER_PLAY;
    e.users[5].account_name = *b"0123456789ABCDEF";
    e.mobs[MAX_USER + 1].mob_name[..4].copy_from_slice(b"Boss");
    e.sync();

    crack_log(&mut e.ctx(), None, &mut s, -2, b" d");
    crack_log(&mut e.ctx(), None, &mut s, 0, b" d");
    {
        let (mut ctx, soa) = e.ctx_and_soa();
        crack_log(&mut ctx, Some(soa), &mut s, 5, b" d");
    }
    assert_eq!(e.users[5].account_name[14], 0);
    assert_eq!(e.users[5].account_name[15], 0);
    assert_eq!(e.soa.account_name[5][14], 0);
    crack_log(&mut e.ctx(), None, &mut s, (MAX_USER + 1) as i32, b" d");
    crack_log(&mut e.ctx(), None, &mut s, (MAX_MOB + 5) as i32, b" d");
}

#[test]
fn slice26_simd_lookups_event_loop_and_boot_cover_all_paths() {
    build_list();
    let mut e = Env::new();
    for (i, u) in e.users.iter_mut().enumerate().take(MAX_USER).skip(1) {
        u.sock_fd = 2000 + i as u32;
        u.mode = USER_PLAY;
    }
    e.users[MAX_USER - 1].mode = 0; // tail test
    e.users[MAX_USER - 2].sock_fd = 9999; // tail fd test
    e.sync();
    assert_eq!(find_user_from_socket_simd(&e.soa.sock_fd, 0), 0);
    assert_eq!(find_user_from_socket_simd(&e.soa.sock_fd, 9999), MAX_USER - 2);
    assert_eq!(
        find_user_from_socket_simd(&e.soa.sock_fd, 9999),
        find_user_from_socket_scalar(&e.users, 9999)
    );
    assert_eq!(find_empty_user_simd(&e.soa.user_mode), find_empty_user_scalar(&e.users));
    assert_eq!(find_user_from_socket_simd(&[0], 1), 0);
    assert_eq!(find_empty_user_simd(&[0]), 0);

    // Boot missing localip.txt safely (never UB), then full boot success/fail variants
    let mut s = MockRuntimeSink::default();
    assert_eq!(parse_ipv4_c_str(b"127.0.0.1\n").2, [127, 0, 0, 1]);
    register_operator_commands(&mut s);
    assert_eq!(s.commands.len(), 7);

    assert_eq!(run_tmsrv_boot(&mut e.ctx(), &mut s), 1);
    assert!(s.alerts.iter().any(|(t, _)| t.contains("LocalIP.txt")));

    e.state.server_list =
        ServerListTable::from_txt_bytes(b"0 0 192.168.0.153\n0 1 10.0.0.1\n1 0 192.168.0.50\n1 1 10.0.1.1\n");
    let mut e_boot = Env::new();
    e_boot.state.server_list = e.state.server_list.clone();
    s.files.insert("localip.txt".into(), b"10.0.0.1\n".to_vec());
    s.files
        .insert("gameconfig.txt".into(), valid_gameconfig_bytes(100, "90"));
    s.files.insert("LevelItem.txt".into(), b"0 0 1 471\n".to_vec());
    s.files.insert("biserver.txt".into(), b"127.0.0.1 8800\n".to_vec());
    s.db_connect_seq = vec![0];
    {
        let (mut ctx, soa) = e_boot.ctx_and_soa();
        assert_eq!(run_tmsrv_boot_soa(&mut ctx, soa, &mut s), 0);
    }

    let sl = e_boot.state.server_list.clone();
    e_boot = Env::new();
    e_boot.state.server_list = sl.clone();
    s.db_connect_seq = vec![1];
    s.db_connect_idx = 0;
    s.bill_connect_ret = 1;
    {
        let (mut ctx, soa) = e_boot.ctx_and_soa();
        assert_eq!(run_tmsrv_boot_soa(&mut ctx, soa, &mut s), 0);
    }
    assert_eq!(e_boot.state.test_server, 1);

    e_boot.state.server_list = sl;
    s.files.insert("localip.txt".into(), b"10.0.1.1\n".to_vec());
    s.db_connect_seq = vec![1];
    s.db_connect_idx = 0;
    {
        let (mut ctx, soa) = e_boot.ctx_and_soa();
        assert_eq!(run_tmsrv_boot_soa(&mut ctx, soa, &mut s), 0);
    }
    assert_eq!(e_boot.state.local_server, 1);

    // Event batch covering timers, all 7 commands, net read/accept/db/bill, and close
    e_boot.users[1].sock_fd = 101;
    e_boot.users[1].mode = USER_PLAY;
    e_boot.users[MAX_USER - 1].mode = 0;
    e_boot.sync();
    s.accept_ok = true;
    s.accept_fd = 555;
    s.netguard_ok = true;
    s.recv_db_ret = 0;
    s.recv_bill_ret = 0;
    s.user_recv_seq = vec![(0, 11), (0, 11), (-1, 0)];
    s.read_msgs = vec![(1, 5, vec![1])];
    let batch = [
        W2Event {
            code: W2_EVENT_TIMER,
            id: TIMER_SEC,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_TIMER,
            id: TIMER_MIN,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_COMMAND,
            id: IDC_EXIT,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_COMMAND,
            id: IDC_MOBRELOAD,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_COMMAND,
            id: IDC_REBOOT,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_COMMAND,
            id: IDC_SAVEALL,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_COMMAND,
            id: IDC_READGUILD,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_COMMAND,
            id: IDC_READGUILDNAME,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_COMMAND,
            id: IDC_READGAMECONFIG,
            ..Default::default()
        },
        W2Event {
            code: NET_READ,
            fd: 99999,
            net: W2_NET_READ,
            ..Default::default()
        },
        W2Event {
            code: NET_READ,
            fd: 101,
            net: W2_NET_CLOSE,
            ..Default::default()
        },
        W2Event {
            code: NET_READ,
            fd: 101,
            net: W2_NET_WRITE,
            ..Default::default()
        },
        W2Event {
            code: NET_ACCEPT,
            error: 0,
            ..Default::default()
        },
        W2Event {
            code: NET_READDB,
            net: W2_NET_READ,
            ..Default::default()
        },
        W2Event {
            code: NET_READBILL,
            net: W2_NET_CLOSE,
            ..Default::default()
        },
        W2Event {
            code: W2_EVENT_CLOSE,
            ..Default::default()
        },
    ];
    {
        let (mut ctx, soa) = e_boot.ctx_and_soa();
        process_event_batch_soa(&mut ctx, soa, &mut s, &batch);
        on_server_event_soa(
            &mut ctx,
            soa,
            &mut s,
            &W2Event {
                code: 9999,
                ..Default::default()
            },
        );
    }
    // Also exercise scalar retry_recv fail + NET_READDB non-read branch
    e_boot.users[2].sock_fd = 202;
    e_boot.users[2].mode = USER_PLAY;
    s.user_recv_seq = vec![(0, 1), (0, 1)];
    s.user_recv_idx = 0;
    on_server_event(
        &mut e_boot.ctx(),
        &mut s,
        &W2Event {
            code: NET_READ,
            fd: 202,
            net: W2_NET_READ,
            ..Default::default()
        },
    );
    s.db_connect_seq = vec![0, 0];
    s.db_connect_idx = 0;
    on_server_event(
        &mut e_boot.ctx(),
        &mut s,
        &W2Event {
            code: NET_READDB,
            net: W2_NET_CLOSE,
            ..Default::default()
        },
    );
    assert!(!s.quits.is_empty());
}

#[test]
fn slice26_real_game_tree_workload_scalar_matches_soa() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree");
    let data = Slice26GameData::load_game_tree(&tree).expect("load Slice 26 game-tree");
    let (d_scalar, c_scalar) = run_workload_slice26(&data, 8, 2, false);
    let (d_soa, c_soa) = run_workload_slice26(&data, 8, 2, true);
    assert_eq!(d_scalar, d_soa);
    assert_eq!(c_scalar, c_soa);

    // Also verify fresh game-tree layout where only Common/serverlist.txt exists (no serverlist.bin).
    let tmp = std::env::temp_dir().join(format!("slice26_txt_fallback_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("TMSRV/Run")).unwrap();
    std::fs::create_dir_all(tmp.join("Common")).unwrap();
    std::fs::copy(
        tree.join("TMSRV/Run/gameconfig.txt"),
        tmp.join("TMSRV/Run/gameconfig.txt"),
    )
    .unwrap();
    std::fs::copy(
        tree.join("TMSRV/Run/LevelItem.txt"),
        tmp.join("TMSRV/Run/LevelItem.txt"),
    )
    .unwrap();
    std::fs::copy(tree.join("Common/serverlist.txt"), tmp.join("Common/serverlist.txt")).unwrap();
    let txt_data = Slice26GameData::load_game_tree(&tmp).expect("load Slice 26 fallback serverlist.txt");
    let (_, c_txt) = run_workload_slice26(&txt_data, 2, 1, true);
    assert_ne!(c_txt, 0);
    let _ = std::fs::remove_dir_all(&tmp);
}
