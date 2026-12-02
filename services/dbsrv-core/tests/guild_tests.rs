use std::process::Command;

use dbsrv_core::guild::{DbConfig, DbMetrics, GuildInfo, GuildTransferTable, MetricEntry};
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{EF_HWORDGUILD, EF_LWORDGUILD, MAX_TRANS, ProtocolError};

#[test]
fn guild_transfer_roundtrip_and_overflow_guard() {
    let mut table = GuildTransferTable::default();
    assert!(table.is_empty());

    let mut badge = Item::new(
        508,
        [
            ItemEffect {
                effect: EF_HWORDGUILD,
                value: 0,
            },
            ItemEffect {
                effect: EF_LWORDGUILD,
                value: 7,
            },
            ItemEffect::default(),
        ],
    );
    let t1 = table.convert_guild_item(0, &mut badge).unwrap();
    assert_eq!(t1, (MAX_TRANS * 2) as u16);

    // Same (group, guild) returns same mapped index without growing table.
    let mut badge_same = Item::new(
        508,
        [
            ItemEffect {
                effect: EF_HWORDGUILD,
                value: 0,
            },
            ItemEffect {
                effect: EF_LWORDGUILD,
                value: 7,
            },
            ItemEffect::default(),
        ],
    );
    assert_eq!(table.convert_guild_item(0, &mut badge_same).unwrap(), t1);
    assert_eq!(table.len(), 1);

    let txt = table.format_trans_txt();
    let parsed = GuildTransferTable::parse_trans_txt(&txt).unwrap();
    assert_eq!(parsed.len(), 1);

    // Empty / truncated / malformed Trans.txt branches.
    assert!(GuildTransferTable::parse_trans_txt("").unwrap().is_empty());
    assert!(matches!(
        GuildTransferTable::parse_trans_txt("bad\n"),
        Err(ProtocolError::InvalidField { field: "Trans.txt", .. })
    ));
    let mismatched = format!("1\n{} 0 7\n", MAX_TRANS * 2 + 99);
    assert!(GuildTransferTable::parse_trans_txt(&mismatched).unwrap().is_empty());

    // Bug #10: Exceeding MAX_TRANS returns Err instead of out-of-bounds write.
    let mut full = GuildTransferTable::new();
    for i in 0..MAX_TRANS {
        let mut it = Item::new(
            508,
            [
                ItemEffect {
                    effect: EF_HWORDGUILD,
                    value: (i >> 8) as u8,
                },
                ItemEffect {
                    effect: EF_LWORDGUILD,
                    value: (i & 0xFF) as u8,
                },
                ItemEffect::default(),
            ],
        );
        full.convert_guild_item(0, &mut it).unwrap();
    }
    let mut overflow_it = Item::empty();
    assert!(matches!(
        full.convert_guild_item(9, &mut overflow_it),
        Err(ProtocolError::InvalidField {
            field: "TransGuild",
            ..
        })
    ));

    let g = GuildInfo::default();
    assert_eq!(g.fame, 0);
}

#[test]
fn config_and_prometheus_metrics_formatting() {
    let cfg = DbConfig::parse("Sapphire 16\nLastCapsule 42\nIgnored line\n").unwrap();
    assert_eq!(cfg.sapphire, 16);
    assert_eq!(cfg.last_capsule, 42);
    assert_eq!(cfg.format_txt(), "Sapphire 16\nLastCapsule 42\n");
    assert!(DbConfig::parse("Sapphire abc").is_err());
    assert!(DbConfig::parse("LastCapsule -5").is_err());

    let mut metrics = DbMetrics::dbsrv_default();
    metrics.add(0, 12.0);
    metrics.add(1, 0.25);
    metrics.add(2, f64::NAN);
    metrics.add(3, f64::INFINITY);
    metrics.add(4, f64::NEG_INFINITY);
    let mut out = String::new();
    metrics.render_into(&mut out, Some(1_700_000_000), 1_700_000_015);
    assert!(out.contains("w2_dbsrv_accounts_online 12\n"));
    assert!(out.contains("w2_dbsrv_tmsrv_connected 0.25\n"));
    assert!(out.contains("reason=\"password\"} NaN\n"));
    assert!(out.contains("reason=\"no_account\"} +Inf\n"));
    assert!(out.contains("reason=\"locked\"} -Inf\n"));
    assert!(out.contains("w2_dbsrv_start_time_seconds 1700000000\n"));
    assert!(out.contains("w2_dbsrv_last_write_timestamp_seconds 1700000015\n"));

    let _entry = MetricEntry {
        name: "x",
        kind: "gauge",
        help: "h",
        value: 1.0,
    };
}

#[test]
fn cli_binary_smoke_and_bad_output_path() {
    let exe = env!("CARGO_BIN_EXE_dbsrv-core-cli");
    let golden = std::env::temp_dir().join("dbsrv_core_cli_test_golden.txt");
    let out = Command::new(exe)
        .args(["--seed-start", "1", "--seeds", "2", "--ops", "20", "--dump-golden"])
        .arg(&golden)
        .output()
        .unwrap();
    assert!(out.status.success());
    let contents = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(contents.lines().count(), 2);
    let _ = std::fs::remove_file(&golden);

    let fail = Command::new(exe)
        .args([
            "--seeds",
            "1",
            "--ops",
            "5",
            "--dump-golden",
            "/nonexistent_dir_xyz/g.txt",
        ])
        .output()
        .unwrap();
    assert_eq!(fail.status.code(), Some(2));
}
