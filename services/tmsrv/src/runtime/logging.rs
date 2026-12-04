//! Daily log stream writers (`Log`, `chat_log`, `item_log`) and atomic Prometheus metrics exporter.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;

use chrono::{Local, Timelike};
use tmsrv_core::systems::runtime_state::LogChannel;

use crate::sink::LogRecord;
use crate::world::TmWorld;

fn channel_dir(ch: LogChannel) -> &'static str {
    match ch {
        LogChannel::General => "Log",
        LogChannel::Chat => "chat_log",
        LogChannel::Item => "item_log",
    }
}

fn append_record(run_dir: &Path, rec: &LogRecord) {
    let now = Local::now();
    let dir = run_dir.join(channel_dir(rec.channel));
    let _ = fs::create_dir_all(&dir);
    let file = dir.join(format!("TM_{}.txt", now.format("%Y_%m_%d")));
    let Ok(mut fp) = OpenOptions::new().create(true).append(true).open(file) else {
        return;
    };
    let [a, b, c, d] = rec.ip.to_le_bytes();
    let line = format!(
        "[{:02}:{:02}:{:02}] {} ({a}.{b}.{c}.{d}) : {}\n",
        now.hour(),
        now.minute(),
        now.second(),
        rec.tag,
        rec.msg
    );
    let latin1: Vec<u8> = line
        .chars()
        .map(|ch| if (ch as u32) <= 0xFF { ch as u8 } else { b'?' })
        .collect();
    let _ = fp.write_all(&latin1);
    let _ = fp.flush();
}

/// Flushes queued [`LogRecord`] entries from `logs` into daily `Log/` / `ChatLog/` / `ItemLog/` files.
pub fn flush_logs(run_dir: &Path, logs: &mut Vec<LogRecord>) {
    for rec in logs.drain(..) {
        append_record(run_dir, &rec);
    }
}

/// Atomically writes `W2_METRICS_DIR/w2_tmsrv.prom` (tmp + rename) and resets the 15s tick-max gauge.
pub fn write_metrics_file(world: &mut TmWorld, metrics_dir: Option<&Path>, now_unix: i64) {
    let Some(dir) = metrics_dir else { return };
    let _ = fs::create_dir_all(dir);
    let mut body = String::with_capacity(4096);
    world
        .client
        .metrics
        .render_into(&mut body, Some(&world.rejects), Some(world.start_unix), now_unix);
    let tmp = dir.join("w2_tmsrv.prom.tmp");
    let dst = dir.join("w2_tmsrv.prom");
    if fs::write(&tmp, body.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &dst);
    }
    world.client.metrics.reset_tick_max();
}
