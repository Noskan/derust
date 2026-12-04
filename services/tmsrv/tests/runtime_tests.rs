//! Unit tests for `TMSrv` run-dir resolution, `control.fifo` parsing, binary parity, boot guards, and Prometheus metrics.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tmsrv::runtime::config::{DaemonConfig, resolve_daemon_run_dir};
use tmsrv::runtime::control::{ControlCmd, handle_control_line, normalize_cmd, open_control_fifo};
use tmsrv::runtime::logging::{flush_logs, write_metrics_file};
use tmsrv::sink::LogRecord;
use tmsrv::world::TmWorld;
use tmsrv::world::loader::boot_from_dir;
use tmsrv::world::loader_files::write_common_item_bins;
use tmsrv_core::dispatch::DispatchSink;
use tmsrv_core::entities::{ServerMob, UserSessionView};
use tmsrv_core::loaders::binary::decode_item_list_bin;
use tmsrv_core::metrics::TmMetricId;
use tmsrv_core::systems::runtime_state::LogChannel;
use tmsrv_core::tables::effects::EffectTable;
use tmsrv_core::tables::item_list::ItemList;

fn repo_game_tree() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree")
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read_dir src") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file type");
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

fn temp_tree(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("tmsrv_rt_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    copy_dir_recursive(&repo_game_tree(), &root);
    root
}

#[test]
fn resolve_run_dir_prefers_cwd_with_tree_else_exe_parent() {
    let fake_cwd = std::env::temp_dir().join(format!("tmsrv_cwd_empty_{}", std::process::id()));
    let exe_dir = std::env::temp_dir().join(format!("tmsrv_exe_dir_{}", std::process::id()));
    let _ = fs::remove_dir_all(&fake_cwd);
    let _ = fs::remove_dir_all(&exe_dir);
    fs::create_dir_all(&fake_cwd).unwrap();
    fs::create_dir_all(&exe_dir).unwrap();
    let exe = exe_dir.join("TMSrv");

    assert_eq!(resolve_daemon_run_dir(&fake_cwd, Some(&exe)), exe_dir);

    fs::write(fake_cwd.join("heightmap.dat"), b"").unwrap();
    assert_eq!(resolve_daemon_run_dir(&fake_cwd, Some(&exe)), fake_cwd);

    let cfg = DaemonConfig::from_env_and_args(&["TMSrv".into(), "--run-dir".into(), exe_dir.to_string_lossy().into()]);
    assert_eq!(cfg.run_dir, exe_dir);

    let _ = fs::remove_dir_all(&fake_cwd);
    let _ = fs::remove_dir_all(&exe_dir);
}

#[test]
fn control_fifo_command_parsing_matches_smoke_expectations() {
    assert_eq!(normalize_cmd("  Read_GameConfig\n"), "readgameconfig");
    assert_eq!(handle_control_line("help"), None);
    assert_eq!(handle_control_line("ajuda"), None);
    assert_eq!(handle_control_line("nao_existe"), None);
    assert_eq!(handle_control_line("   "), None);
    assert_eq!(handle_control_line("exit"), Some(ControlCmd::Exit));
    assert_eq!(handle_control_line("reloadmob"), Some(ControlCmd::ReloadMob));
    assert_eq!(handle_control_line("reboot"), Some(ControlCmd::Reboot));
    assert_eq!(handle_control_line("saveall"), Some(ControlCmd::SaveAll));
    assert_eq!(handle_control_line("readguild"), Some(ControlCmd::ReadGuild));
    assert_eq!(handle_control_line("readguildname"), Some(ControlCmd::ReadGuildName));
    assert_eq!(handle_control_line("readgameconfig"), Some(ControlCmd::ReadGameConfig));
}

#[tokio::test]
async fn open_control_fifo_creates_named_pipe_under_run_dir() {
    let dir = std::env::temp_dir().join(format!("tmsrv_fifo_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let rx = open_control_fifo(&dir);
    assert!(rx.is_some(), "expected mkfifo to create control.fifo");
    let fifo = dir.join("control.fifo");
    assert!(fifo.exists());
    drop(rx);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn itemlist_bin_and_extraitem_bin_match_common_csv() {
    let root = temp_tree("itembin");
    let common = root.join("Common");
    let effects = EffectTable::parse_header(&fs::read_to_string(common.join("ItemEffect.h")).unwrap());
    let mut items = ItemList::new();
    items.apply_csv(&fs::read_to_string(common.join("itemlist.csv")).unwrap(), &effects);
    write_common_item_bins(&common, &items);

    let bin = fs::read(common.join("ItemList.bin")).expect("ItemList.bin missing");
    assert_eq!(bin.len(), 6500 * 140 + 4);
    let trailer = i32::from_le_bytes(bin[6500 * 140..].try_into().unwrap());
    assert_eq!(trailer, 0x0134_3B16);
    let (decoded, sum) = decode_item_list_bin(&bin, true).expect("valid ItemList.bin");
    assert!(sum != 0);
    assert_eq!(decoded.populated_indices().len(), items.populated_indices().len());
    let extra = fs::read(common.join("ExtraItem.bin")).expect("ExtraItem.bin missing");
    assert_eq!(extra.len(), items.populated_indices().len() * 142);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn boot_fails_cleanly_when_skilldata_or_heightmap_missing() {
    let root = temp_tree("missing");
    let tm_run = root.join("TMSRV/Run");

    // 1. Missing SkillData.csv
    let _ = fs::remove_file(root.join("Common/SkillData.csv"));
    let err = boot_from_dir(tm_run.clone(), Instant::now())
        .err()
        .expect("missing SkillData.csv must fail boot");
    assert!(err.contains("SkillData.csv"), "unexpected err: {err}");

    // Restore tree without heightmap.dat
    let _ = fs::remove_dir_all(&root);
    let root = temp_tree("missing_hm");
    let tm_run = root.join("TMSRV/Run");
    fs::remove_file(tm_run.join("heightmap.dat")).unwrap();
    let err = boot_from_dir(tm_run, Instant::now())
        .err()
        .expect("missing heightmap.dat must fail boot");
    assert!(err.contains("heightmap.dat"), "unexpected err: {err}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn set_req_hp_mp_and_metrics_prom_formatting() {
    let root = temp_tree("metrics");
    let tm_run = root.join("TMSRV/Run");
    let metrics_dir = root.join("metrics");

    let (mut world, mut sink) = boot_from_dir(tm_run.clone(), Instant::now()).expect("real game-tree boot");
    assert!(!sink.logs.is_empty());
    let joined: Vec<&str> = sink.logs.iter().map(|l| l.msg.as_str()).collect();
    assert!(joined.contains(&"sys,start server"));

    // Verify Server.cpp::SetReqHp / SetReqMp clamping semantics
    let mut users = vec![UserSessionView::default(); 4];
    let mut mobs = vec![ServerMob::default(); 4];
    users[1].req_hp = -10;
    users[1].req_mp = -5;
    mobs[1].mob.current_score.max_hp = 500;
    mobs[1].mob.current_score.hp = 600;
    mobs[1].mob.current_score.max_mp = 300;
    mobs[1].mob.current_score.mp = 250;
    sink.on_set_req_hp(&mut users, &mobs, 1);
    sink.on_set_req_mp(&mut users, &mobs, 1);
    assert_eq!(users[1].req_hp, 500);
    assert_eq!(users[1].req_mp, 250);

    // Flush daily logs and Prometheus file
    sink.logs.push(LogRecord {
        channel: LogChannel::General,
        msg: "etc,bug report smoke test".into(),
        tag: "TEST".into(),
        ip: u32::from_le_bytes([127, 0, 0, 1]),
    });
    flush_logs(&tm_run, &mut sink.logs);
    assert!(sink.logs.is_empty());

    world.client.metrics.add(TmMetricId::Packets, 42.0);
    world.client.metrics.add(TmMetricId::Ticks, 15.0);
    world.client.metrics.record_tick(0.012);
    world.client.metrics.add(TmMetricId::BugReports, 1.0);
    let start = world.start_unix;
    write_metrics_file(&mut world, Some(&metrics_dir), start + 5);

    let prom = fs::read_to_string(metrics_dir.join("w2_tmsrv.prom")).expect("w2_tmsrv.prom missing");
    assert!(prom.contains("w2_tmsrv_packets_total 42"));
    assert!(prom.contains("w2_tmsrv_ticks_total 16"));
    assert!(prom.contains("w2_tmsrv_bug_reports_total 1"));
    assert!(prom.contains("w2_tmsrv_tick_seconds_max 0.012"));

    // Verify next write resets TickSecondsMax window
    write_metrics_file(&mut world, Some(&metrics_dir), start + 20);
    let prom2 = fs::read_to_string(metrics_dir.join("w2_tmsrv.prom")).unwrap();
    assert!(prom2.contains("w2_tmsrv_tick_seconds_max 0"));

    let _ = TmWorld::update_metrics_gauges;
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cutover_bench_logs_rejects_scope_and_test_hooks_gate() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_TMSrv"))
        .args(["--bench", "1", "1"])
        .output()
        .expect("run TMSrv --bench");
    assert!(out.status.success(), "TMSrv --bench failed: {}", out.status);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("COMBINED "), "stdout: {stdout}");
    assert!(stdout.contains("TIME_MS "), "stdout: {stdout}");

    let root = temp_tree("cutover_parity");
    let tm_run = root.join("TMSRV/Run");
    let (mut world, mut sink) = boot_from_dir(tm_run.clone(), Instant::now()).expect("boot");

    assert_eq!(world.trade.cfg.enable_test_hooks, cfg!(feature = "test-hooks"));
    assert_eq!(world.whisper.cfg.enable_test_hooks, cfg!(feature = "test-hooks"));

    sink.logs.push(LogRecord {
        channel: LogChannel::General,
        msg: "etc,general".into(),
        tag: "T".into(),
        ip: 0x0100_007f,
    });
    sink.logs.push(LogRecord {
        channel: LogChannel::Chat,
        msg: "hello chat".into(),
        tag: "T".into(),
        ip: 0x0100_007f,
    });
    sink.logs.push(LogRecord {
        channel: LogChannel::Item,
        msg: "drop item".into(),
        tag: "T".into(),
        ip: 0x0100_007f,
    });
    flush_logs(&tm_run, &mut sink.logs);
    for dir in ["Log", "chat_log", "item_log"] {
        let has_tm = fs::read_dir(tm_run.join(dir)).unwrap().filter_map(Result::ok).any(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("TM_") && name.ends_with(".txt")
        });
        assert!(has_tm, "missing {dir}/TM_*.txt");
    }

    // Outside client scope, or non-refusal panel text: zero rejects recorded.
    let lang = tmsrv_core::loaders::language::LanguageTable::from_txt_bytes(
        b"72 _NN_Cant_Drop_Here\tCant drop here.\n176 _NN_Refine_Success\tRefine success!\n",
    );
    world.rejects.record_scoped_lang_bytes(1, b"!#11  2", &lang);
    let saved = world.rejects.push_scope(1, 0x0272, true);
    world.rejects.record_scoped_lang_bytes(1, b"!#11  2", &lang);
    world.rejects.record_scoped_lang_bytes(1, b"Refine success!", &lang);
    assert_eq!(world.rejects.count("DropItem", None), 0);
    assert_eq!(world.rejects.count("sem_handler", None), 0);

    // Refusal language line inside DropItem scope records DropItem/Cant_Drop_Here once.
    world.rejects.record_scoped_lang_bytes(1, b"Cant drop here.", &lang);
    world.rejects.pop_scope(saved);
    assert_eq!(world.rejects.count("DropItem", Some("Cant_Drop_Here")), 1);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn sec_counter_sync_and_saving4quit_slot_isolation() {
    use std::net::Ipv4Addr;
    use tmsrv::world::dispatch::{dispatch_client_packet, dispatch_db_packet, tick_sec};
    use tmsrv_core::packets::send_packets::encode_standard;
    use tmsrv_core::tables::USER_PLAY;
    use tmsrv_core::tables::db_message_tables::MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE;
    use tmsrv_core::tables::sec_timer_tables::{USER_EMPTY, USER_SAVING4QUIT};

    let root = temp_tree("sec_sync_saving4quit");
    let tm_run = root.join("TMSRV/Run");
    let (mut world, mut sink) = boot_from_dir(tm_run, Instant::now()).expect("boot");
    sink.db_connected = true;

    let slot1 = world
        .on_client_accept(&mut sink, Ipv4Addr::new(127, 0, 0, 1), 1)
        .expect("accept slot 1");
    assert_eq!(slot1, 1);
    world.users[slot1].mode = USER_PLAY;
    world.session.ext[slot1].slot = 0;

    // Advance past the 720-tick (6-minute) idle threshold; a client ping must update
    // `last_receive_time` to the live `sec_counter` (not 0), so `tick_sec` keeps slot 1 online.
    world.sec_timer.sec_counter = 800;
    let ping = encode_standard(0x03A0, slot1 as i16, 0);
    dispatch_client_packet(&mut world, &mut sink, slot1, &ping, false);
    assert_eq!(world.session.sec_counter, 800);
    assert_eq!(world.users[slot1].last_receive_time, 800);
    for _ in 0..32 {
        tick_sec(&mut world, &mut sink);
    }
    assert_eq!(world.users[slot1].mode, USER_PLAY);
    assert!(world.users[slot1].sock_active);

    // Disconnecting a USER_PLAY player while DB is connected must keep the slot in USER_SAVING4QUIT
    // until DBSrv acknowledges via MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE, preventing premature slot reuse.
    world.mobs[slot1].leader = 7;
    world.mobs[slot1].party_list[0] = 9;
    world.on_client_disconnect(&mut sink, slot1);
    assert_eq!(world.users[slot1].mode, USER_SAVING4QUIT);
    assert!(!world.users[slot1].sock_active);
    let slot2 = world
        .on_client_accept(&mut sink, Ipv4Addr::new(127, 0, 0, 2), 2)
        .expect("accept slot 2");
    assert_eq!(slot2, 2);

    // Duplicate ClientClosed while already USER_SAVING4QUIT must not double-send SavingQuit.
    let db_pkts_before = sink.db_outbox.len();
    world.on_client_disconnect(&mut sink, slot1);
    assert_eq!(sink.db_outbox.len(), db_pkts_before);
    assert_eq!(world.users[slot1].mode, USER_SAVING4QUIT);

    // Once DBSrv confirms account logout, slot 1 returns to USER_EMPTY and new accept clears stale party fields.
    let cnf = encode_standard(MSG_DB_CNF_ACCOUNT_LOGOUT_OPCODE, slot1 as i16, 0);
    dispatch_db_packet(&mut world, &mut sink, &cnf);
    assert_eq!(world.users[slot1].mode, USER_EMPTY);

    let reused = world
        .on_client_accept(&mut sink, Ipv4Addr::new(127, 0, 0, 3), 3)
        .expect("re-accept slot 1");
    assert_eq!(reused, 1);
    assert_eq!(world.mobs[reused].leader, 0);
    assert_eq!(world.mobs[reused].party_list[0], 0);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn boot_parity_g_week_sanc_rate_and_scheduled_spawns() {
    use dbsrv_core::protocol::types::{Item, ItemEffect};
    use tmsrv::world::dispatch::tick_min;
    use tmsrv_core::items::sanc::get_success_rate_with;
    use tmsrv_core::tables::effects::EF_SANC;
    use tmsrv_core::tables::{MAX_MOB, MAX_USER, MOB_EMPTY};

    let root = temp_tree("boot_parity");
    let tm_run = root.join("TMSRV/Run");
    let (mut world, mut sink) = boot_from_dir(tm_run, Instant::now()).expect("boot");

    // Server.cpp:287 keeps g_Week = 0 independent of WeekMode so guild medals remain movable.
    assert_eq!(world.trade.cfg.g_week, 0);
    world.sync_shared_scalars();
    assert_eq!(world.trade.cfg.g_week, 0);

    // Settings/SancRate.txt must override hardcoded SANC_RATE (PL +9 is 5%, not default 60%).
    assert_eq!(world.use_item_cfg.sanc_rate[1][9], 5);
    assert_eq!(world.use_item_cfg.sanc_rate[0][5], 30);
    let plus8 = Item {
        index: 801,
        effects: [
            ItemEffect {
                effect: EF_SANC,
                value: 8,
            },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    };
    assert_eq!(get_success_rate_with(&plus8, 1, &world.use_item_cfg.sanc_rate), 5);

    // Server.cpp::Reboot does not pre-spawn NPCGener mobs; ProcessMinTimer spawns scheduled ones.
    let active_at_boot = (MAX_USER..MAX_MOB).filter(|&i| world.mobs[i].mode != MOB_EMPTY).count();
    assert_eq!(active_at_boot, 0, "boot must not pre-spawn NPCGener mobs");

    tick_min(&mut world, &mut sink);
    let active_after_min = (MAX_USER..MAX_MOB).filter(|&i| world.mobs[i].mode != MOB_EMPTY).count();
    assert!(
        active_after_min > 0,
        "first ProcessMinTimer must spawn MinuteGenerate=1 mobs"
    );
    for i in MAX_USER..MAX_MOB {
        if world.mobs[i].mode != MOB_EMPTY {
            let g = world.mobs[i].generate_index as usize;
            if g < world.sec_timer.npc_gen.len() {
                assert!(
                    world.sec_timer.npc_gen[g].minute_generate > 0,
                    "event-only generator {g} must not spawn during min_timer"
                );
            }
        }
    }

    let _ = fs::remove_dir_all(&root);
}
