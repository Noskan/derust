//! Integration tests for NetGuard, packet sizing, Prometheus metrics, rejects, and CLI binary.

use std::process::Command;

use tmsrv_core::metrics::handlers::tm_handler_name;
use tmsrv_core::metrics::messages::tm_message_name;
use tmsrv_core::metrics::outcomes::tm_message_is_refusal;
use tmsrv_core::metrics::rejects::{TmRejects, W2_REJECT_PER_HANDLER, W2_REJECT_SLOTS};
use tmsrv_core::metrics::{TmMetricId, TmMetrics};
use tmsrv_core::netguard::packet_sizes::client_message_min_size;
use tmsrv_core::netguard::{
    GuardReject, NETGUARD_ACCEPTS, NETGUARD_LOGINS, NETGUARD_MAX_CONN_PER_IP, NetGuard, RateLimit,
};

#[test]
fn rate_limit_and_netguard_enforce_caps_and_wraparound() {
    let mut rl = RateLimit::new(2, 1000);
    assert!(rl.allow(0x0A00_0001, 0xFFFF_FE00));
    assert!(rl.allow(0x0A00_0001, 0xFFFF_FF00));
    assert!(!rl.allow(0x0A00_0001, 0xFFFF_FFFF));
    // Unsigned wraparound crosses 1000 ms cleanly (500 - 0xFFFF_FE00 == 1012 >= 1000).
    assert!(rl.allow(0x0A00_0001, 500));
    rl.clear();
    assert!(rl.allow(0x0A00_0001, 501));

    let mut ng = NetGuard::default();
    assert_eq!(
        ng.check_accept(1, NETGUARD_MAX_CONN_PER_IP, 100),
        Err(GuardReject::TooManyConnections)
    );
    for _ in 0..NETGUARD_ACCEPTS {
        assert_eq!(ng.check_accept(2, 0, 100), Ok(()));
    }
    assert_eq!(ng.check_accept(2, 0, 100), Err(GuardReject::AcceptRateExceeded));

    for _ in 0..NETGUARD_LOGINS {
        assert_eq!(ng.check_login(3, 200), Ok(()));
    }
    assert_eq!(ng.check_login(3, 200), Err(GuardReject::LoginRateExceeded));

    assert!(NetGuard::is_login_expired(true, 100, 30));
    assert!(!NetGuard::is_login_expired(false, 100, 30));
    assert!(!NetGuard::is_login_expired(true, 90, 30));

    assert_eq!(client_message_min_size(0x020D), 120);
    assert_eq!(client_message_min_size(0x036C), 52);
    assert_eq!(client_message_min_size(0x0367), 168);
    assert_eq!(client_message_min_size(0x0213), 36);
    assert_eq!(client_message_min_size(0x0215), 12);
    assert_eq!(client_message_min_size(0x0211), 48);
    assert_eq!(client_message_min_size(0x02BC), 140);
    assert_eq!(client_message_min_size(0x020F), 36);
    assert_eq!(client_message_min_size(0x0378), 32);
    assert_eq!(client_message_min_size(0x037A), 20);
    assert_eq!(client_message_min_size(0x028C), 16);
    assert_eq!(client_message_min_size(0x037F), 44);
    assert_eq!(client_message_min_size(0x0334), 160);
    assert_eq!(client_message_min_size(0x039D), 72);
    assert_eq!(client_message_min_size(0x039E), 80);
    assert_eq!(client_message_min_size(0x0270), 28);
    assert_eq!(client_message_min_size(0x0373), 36);
    assert_eq!(client_message_min_size(0x0397), 196);
    assert_eq!(client_message_min_size(0x0379), 24);
    assert_eq!(client_message_min_size(0x0383), 156);
    assert_eq!(client_message_min_size(0x03A6), 84);
    assert_eq!(client_message_min_size(0xFFFF), 12);
}

#[test]
fn metrics_rejects_handlers_messages_and_outcomes() {
    let mut m = TmMetrics::default();
    m.set(TmMetricId::UsersOnline, 42.0);
    m.add(TmMetricId::Packets, 5.0);
    m.record_tick(0.05);
    m.record_tick(0.25);
    m.record_tick(0.10);

    let mut rej = TmRejects::default();
    rej.record_motivo(0x0272, "");
    rej.record_motivo(0x0272, "Bad-Motivo!With Symbols And Extra Length Beyond 39 Chars");
    assert_eq!(rej.count("DropItem", Some("_")), 1);
    assert_eq!(rej.count("DropItem", None), 2);
    assert_eq!(TmRejects::handler_label(0xFFFF), "sem_handler");

    // Non-refusal vs refusal message IDs.
    let mut found_non_refusal = false;
    let mut found_refusal = false;
    for id in 0..=600 {
        let is_ref = tm_message_is_refusal(id);
        let named = tm_message_name(id).is_some();
        if !is_ref {
            assert!(!rej.record_message_id(0x0379, id));
            found_non_refusal = true;
        } else if named {
            assert!(rej.record_message_id(0x0379, id));
            found_refusal = true;
        }
    }
    assert!(found_non_refusal && found_refusal);
    // Out-of-table negative/unmapped refusal fallback or explicit check.
    assert!(tm_handler_name(0x036C).is_some());
    assert!(tm_handler_name(0x1234).is_none());

    // Per-handler 32 cap collapses into "outro".
    rej.reset();
    for i in 0..50 {
        rej.record_motivo(0x020D, &format!("mot_{i}"));
    }
    assert_eq!(rej.count("AccountLogin", None), 50);
    assert!(rej.count("AccountLogin", Some("outro")) > 0);

    // Global 512 cap collapses into ("outro", "outro") across many distinct handlers & sem_handler.
    rej.reset();
    for opc in [
        0x020D, 0x0213, 0x036C, 0x0367, 0x0373, 0x0379, 0x037A, 0x03A6, 0x0383, 0x0272, 0x0277, 0x0290, 0x02D2, 0x02D4,
        0x0366, 0x0376, 0x0378, 0xFFFF,
    ] {
        for j in 0..W2_REJECT_PER_HANDLER {
            rej.record_motivo(opc, &format!("r_{j}"));
        }
    }
    let mut prom = String::new();
    m.render_into(&mut prom, Some(&rej), Some(100), 200);
    assert!(prom.contains("w2_tmsrv_users_online 42\n"));
    assert!(prom.contains("w2_tmsrv_rejects_total"));
    assert!(prom.matches("w2_tmsrv_rejects_total{").count() <= W2_REJECT_SLOTS);
    m.reset_tick_max();
    let mut prom2 = String::new();
    m.render_into(&mut prom2, None, None, 200);
    assert!(prom2.contains("w2_tmsrv_tick_seconds_max 0\n"));
}

#[test]
fn cli_binary_runs_bench_parity_and_soa_modes() {
    let bin = env!("CARGO_BIN_EXE_tmsrv-core-cli");
    for args in [
        &["--bench", "2", "10"][..],
        &["--soa", "--bench", "2", "10"][..],
        &["--parity", "2", "10"][..],
        &["--soa", "--parity", "2", "10"][..],
    ] {
        let out = Command::new(bin).args(args).output().expect("spawn cli");
        assert!(out.status.success(), "args {args:?} failed: {:?}", out);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("COMBINED "));
    }

    let bad = Command::new(bin).arg("--unknown-flag").output().expect("spawn bad");
    assert!(!bad.status.success());
}
