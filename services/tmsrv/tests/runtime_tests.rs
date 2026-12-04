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
