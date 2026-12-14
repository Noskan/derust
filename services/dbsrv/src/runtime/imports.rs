//! Periodic file imports (`ImportUser`, `UpdateUser`, `ImportDonate`, `ImportItem`),
//! atomic status pages (`serv<NN>.htm`), Prometheus `.prom` metrics, and daily `Log/DB_*.txt`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::ACCOUNTNAME_LENGTH;

use crate::state::DbServerState;
use crate::storage::{StorageBackend, StoreStatus};

/// Processes account creation drop files in `../../Common/ImportUser/*`.
pub async fn import_users(run_dir: &Path, state: &mut DbServerState, store: &mut StorageBackend) {
    let dir = run_dir.join("../../Common/ImportUser");
    let Ok(entries) = fs::read_dir(&dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) || !path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&raw);
        let mut lines = text.lines();
        let id = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
        let pass = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
        let name = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
        let ssn1: i32 = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        let ssn2: i32 = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        let email = lines.next().map(|l| l.trim_end_matches('\r')).unwrap_or("");
        let tel = lines.next().map(|l| l.trim_end_matches('\r')).unwrap_or("");
        let addr = lines.next().map(|l| l.trim_end_matches('\r')).unwrap_or("");
        let bonus: i32 = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);

        if id.is_empty()
            || id.len() >= ACCOUNTNAME_LENGTH
            || pass.is_empty()
            || pass.len() >= 16
            || name.is_empty()
            || ssn1 == 0
            || ssn2 == 0
            || email.is_empty()
            || tel.is_empty()
            || addr.is_empty()
        {
            continue;
        }
        let upper_id = id.to_ascii_uppercase();
        let mut tmpl = dbsrv_core::protocol::account_types::AccountFile::default();
        tmpl.info.account_name = crate::wire::write_upper_cstr::<ACCOUNTNAME_LENGTH>(upper_id.as_bytes());
        tmpl.info.account_pass = crate::wire::write_cstr(pass.as_bytes());
        tmpl.info.real_name = crate::wire::write_cstr(name.as_bytes());
        tmpl.info.ssn1 = ssn1;
        tmpl.info.ssn2 = ssn2;
        tmpl.info.email = crate::wire::write_cstr(email.as_bytes());
        tmpl.info.telephone = crate::wire::write_cstr(tel.as_bytes());
        tmpl.info.address = crate::wire::write_cstr(addr.as_bytes());

        let (st, logs) = store.create_account(&upper_id, pass, Some(&tmpl), bonus != 0).await;
        state.push_store_logs(logs);
        if st == StoreStatus::Ok || st == StoreStatus::Exists {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Processes password update drop files in `../../Common/UpdateUser<server_idx>/*`.
pub async fn update_users(run_dir: &Path, state: &mut DbServerState, store: &mut StorageBackend) {
    let dir = run_dir.join(format!("../../Common/UpdateUser{}", state.server_index));
    let Ok(entries) = fs::read_dir(&dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) || !path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&raw);
        let mut lines = text.lines();
        let id = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
        let pass = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
        if id.is_empty() || id.len() >= ACCOUNTNAME_LENGTH || pass.is_empty() || pass.len() >= 16 {
            continue;
        }
        let upper_id = id.to_ascii_uppercase();
        let (st, logs) = store.set_password(&upper_id, pass).await;
        state.push_store_logs(logs);
        let _ = fs::remove_file(&path);
        let tag = if st == StoreStatus::Ok {
            "-UPDATE USER SUCCESS - FILE DELETED [WARNING]"
        } else {
            "-UPDATE USER FAIL - FILE DELETED [WARNING]"
        };
        state.log_msg(format!("AccountName:{upper_id}"), tag, 0);
    }
}

/// Non-blocking PostgreSQL runner for `ImportUser` + `UpdateUser` drop files (called off the main loop).
pub async fn run_file_imports_pg(
    run_dir: &Path,
    server_index: usize,
    pg: &crate::storage::PgStore,
) -> Vec<(String, String)> {
    let mut out_logs = Vec::new();
    let import_dir = run_dir.join("../../Common/ImportUser");
    if let Ok(entries) = fs::read_dir(&import_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) || !path.is_file() {
                continue;
            }
            let Ok(raw) = fs::read(&path) else { continue };
            let text = String::from_utf8_lossy(&raw);
            let mut lines = text.lines();
            let id = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
            let pass = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
            let name = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
            let ssn1: i32 = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
            let ssn2: i32 = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
            let email = lines.next().map(|l| l.trim_end_matches('\r')).unwrap_or("");
            let tel = lines.next().map(|l| l.trim_end_matches('\r')).unwrap_or("");
            let addr = lines.next().map(|l| l.trim_end_matches('\r')).unwrap_or("");
            let bonus: i32 = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(0);
            if id.is_empty()
                || id.len() >= ACCOUNTNAME_LENGTH
                || pass.is_empty()
                || pass.len() >= 16
                || name.is_empty()
                || ssn1 == 0
                || ssn2 == 0
                || email.is_empty()
                || tel.is_empty()
                || addr.is_empty()
            {
                continue;
            }
            let upper_id = id.to_ascii_uppercase();
            let (st, logs) = pg.create_account(&upper_id, pass, bonus != 0).await;
            out_logs.extend(logs);
            if st == StoreStatus::Ok || st == StoreStatus::Exists {
                let _ = fs::remove_file(&path);
            }
        }
    }
    let update_dir = run_dir.join(format!("../../Common/UpdateUser{server_index}"));
    if let Ok(entries) = fs::read_dir(&update_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) || !path.is_file() {
                continue;
            }
            let Ok(raw) = fs::read(&path) else { continue };
            let text = String::from_utf8_lossy(&raw);
            let mut lines = text.lines();
            let id = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
            let pass = lines.next().and_then(|l| l.split_whitespace().next()).unwrap_or("");
            if id.is_empty() || id.len() >= ACCOUNTNAME_LENGTH || pass.is_empty() || pass.len() >= 16 {
                continue;
            }
            let upper_id = id.to_ascii_uppercase();
            let (st, logs) = pg.set_password(&upper_id, pass).await;
            out_logs.extend(logs);
            let _ = fs::remove_file(&path);
            let tag = if st == StoreStatus::Ok {
                "-UPDATE USER SUCCESS - FILE DELETED [WARNING]"
            } else {
                "-UPDATE USER FAIL - FILE DELETED [WARNING]"
            };
            out_logs.push((format!("AccountName:{upper_id}"), tag.to_string()));
        }
    }
    out_logs
}

/// Atomically writes `Common/status/serv<NN>.htm` (or `$W2_STATUS_DIR/serv<NN>.htm`) every 30s.
pub fn write_status_page(run_dir: &Path, state: &DbServerState, rng: &mut W2Rng) {
    let base: PathBuf = std::env::var_os("W2_STATUS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| run_dir.join("../../Common/status"));
    if fs::create_dir_all(&base).is_err() {
        return;
    }
    let name = format!("serv{:02}.htm", state.server_index);
    let target = base.join(&name);
    let part = base.join(format!(".{name}.part"));
    let mut body = String::new();
    for i in 0..dbsrv_core::protocol::MAX_SERVER {
        if !state.tmsrv_connected[i] {
            body.push_str("-1\n");
        } else {
            let jitter = (rng.next_u16() % 4) as i32;
            let count = (4 * state.tmsrv_user_counts[i]) / 3 + jitter;
            body.push_str(&format!("{count}\n"));
        }
    }
    if fs::write(&part, body).is_ok() {
        let _ = fs::rename(part, target);
    }
}

/// Atomically writes `W2_METRICS_DIR/w2_dbsrv.prom` (tmp + rename) matching `Metrics.cpp`.
pub fn write_metrics_file(state: &mut DbServerState, start_unix: i64, now_unix: i64) {
    let Some(dir) = std::env::var_os("W2_METRICS_DIR").filter(|v| !v.is_empty()) else {
        return;
    };
    write_metrics_to_dir(&PathBuf::from(dir), state, start_unix, now_unix);
}

/// Atomically renders and writes `dir/w2_dbsrv.prom` (`tmp + rename`).
pub fn write_metrics_to_dir(dir: &Path, state: &mut DbServerState, start_unix: i64, now_unix: i64) {
    state.refresh_gauges();
    let _ = fs::create_dir_all(dir);
    let mut rendered = String::with_capacity(2048);
    state.metrics.render_into(&mut rendered, Some(start_unix), now_unix);
    let target = dir.join("w2_dbsrv.prom");
    let tmp = dir.join(".w2_dbsrv.prom.tmp");
    if fs::write(&tmp, &rendered).is_ok() {
        let _ = fs::rename(tmp, target);
    }
}

/// Appends all queued log entries in `state.logs` to `./Log/DB_<date>.txt`.
pub fn flush_daily_logs(run_dir: &Path, state: &mut DbServerState) {
    if state.logs.is_empty() {
        return;
    }
    let log_dir = run_dir.join("Log");
    let _ = fs::create_dir_all(&log_dir);
    let now = chrono::Local::now();
    let file_path = log_dir.join(format!("DB_{}.txt", now.format("%Y_%m_%d")));
    let Ok(mut fp) = fs::OpenOptions::new().create(true).append(true).open(file_path) else {
        state.logs.clear();
        return;
    };
    let ts = now.format("%y%m%d %H%M%S");
    while let Some((msg, acc, ip)) = state.logs.pop_front() {
        let _ = writeln!(fp, "{ts} {ip} {acc} {msg}");
    }
}

/// Appends an immediate system line to `./Log/DB_<date>.txt`.
pub fn append_log_line(run_dir: &Path, acc: &str, msg: &str) {
    let log_dir = run_dir.join("Log");
    let _ = fs::create_dir_all(&log_dir);
    let now = chrono::Local::now();
    let file_path = log_dir.join(format!("DB_{}.txt", now.format("%Y_%m_%d")));
    if let Ok(mut fp) = fs::OpenOptions::new().create(true).append(true).open(file_path) {
        let ts = now.format("%y%m%d %H%M%S");
        let _ = writeln!(fp, "{ts} 0 {acc} {msg}");
    }
}
