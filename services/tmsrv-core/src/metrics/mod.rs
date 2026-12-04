//! Prometheus text exposition metrics and bounded per-handler rejection series (`w2_tmsrv_*`).

pub mod handlers;
pub mod messages;
pub mod outcomes;
pub mod rejects;

use std::fmt::Write as _;

use dbsrv_core::guild::metrics::{DbMetrics, MetricEntry};

use rejects::TmRejects;

/// Metric indices matching `server/tmsrv/core/ServerMetrics.h::TmMetric`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum TmMetricId {
    UsersOnline = 0,
    Connections = 1,
    TickMax = 2,
    TickSeconds = 3,
    Ticks = 4,
    Packets = 5,
    RejectedRead = 6,
    RejectedShort = 7,
    ConnectionsRefused = 8,
    LoginsLimited = 9,
    BugReports = 10,
    DbSrvConnected = 11,
}

/// Complete `w2_tmsrv` metric table matching `server/tmsrv/core/ServerMetrics.cpp`.
#[derive(Debug, Clone)]
pub struct TmMetrics {
    entries: [MetricEntry; 12],
}

impl Default for TmMetrics {
    fn default() -> Self {
        Self::new()
    }
}

impl TmMetrics {
    /// Creates the default zero-initialized 12-series `w2_tmsrv` metric table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: [
                MetricEntry {
                    name: "w2_tmsrv_users_online",
                    kind: "gauge",
                    help: "Jogadores com personagem no mundo.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_connections",
                    kind: "gauge",
                    help: "Conexões de cliente abertas.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_tick_seconds_max",
                    kind: "gauge",
                    help: "Maior ProcessSecTimer desde a gravação anterior.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_tick_seconds_total",
                    kind: "counter",
                    help: "Tempo somado dos ProcessSecTimer.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_ticks_total",
                    kind: "counter",
                    help: "ProcessSecTimer executados.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_packets_total",
                    kind: "counter",
                    help: "Pacotes de cliente lidos.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_packets_rejected_total{reason=\"read\"}",
                    kind: "counter",
                    help: "Pacotes de cliente recusados, pelo motivo.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_packets_rejected_total{reason=\"short\"}",
                    kind: "counter",
                    help: "Pacotes de cliente recusados, pelo motivo.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_connections_refused_total",
                    kind: "counter",
                    help: "Conexões recusadas pela borda de rede (conexões ou ritmo por IP).",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_logins_rate_limited_total",
                    kind: "counter",
                    help: "Logins recusados pelo limite por IP.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_bug_reports_total",
                    kind: "counter",
                    help: "Relatos do /bug enviados ao DBSrv.",
                    value: 0.0,
                },
                MetricEntry {
                    name: "w2_tmsrv_dbsrv_connected",
                    kind: "gauge",
                    help: "1 se a conexão com o DBSrv está aberta.",
                    value: 0.0,
                },
            ],
        }
    }

    /// Increments counter/gauge metric `id` by `delta`.
    #[inline]
    pub fn add(&mut self, id: TmMetricId, delta: f64) {
        self.entries[id as usize].value += delta;
    }

    /// Sets gauge metric `id` to `value`.
    #[inline]
    pub fn set(&mut self, id: TmMetricId, value: f64) {
        self.entries[id as usize].value = value;
    }

    /// Returns all 12 metric counter/gauge values in enum order.
    #[must_use]
    #[inline]
    pub fn values(&self) -> [f64; 12] {
        std::array::from_fn(|i| self.entries[i].value)
    }

    /// Resets all 12 metric values to `0.0` in place.
    #[inline]
    pub fn reset(&mut self) {
        for e in &mut self.entries {
            e.value = 0.0;
        }
    }

    /// Records a `ProcessSecTimer` duration in seconds, updating `TickSeconds`, `Ticks`, and `TickMax`.
    #[inline]
    pub fn record_tick(&mut self, elapsed_secs: f64) {
        self.entries[TmMetricId::TickSeconds as usize].value += elapsed_secs;
        self.entries[TmMetricId::Ticks as usize].value += 1.0;
        if elapsed_secs > self.entries[TmMetricId::TickMax as usize].value {
            self.entries[TmMetricId::TickMax as usize].value = elapsed_secs;
        }
    }

    /// Resets `w2_tmsrv_tick_seconds_max` after a scrape flush (`ServerMetrics.cpp:78`).
    #[inline]
    pub fn reset_tick_max(&mut self) {
        self.entries[TmMetricId::TickMax as usize].value = 0.0;
    }

    /// Renders `w2_tmsrv.prom` (with optional `w2_tmsrv_rejects_total`) into `out`.
    ///
    /// ```rust
    /// use tmsrv_core::metrics::{TmMetricId, TmMetrics};
    /// let mut m = TmMetrics::new();
    /// m.set(TmMetricId::UsersOnline, 12.0);
    /// let mut out = String::new();
    /// m.render_into(&mut out, None, Some(1000), 1015);
    /// assert!(out.contains("w2_tmsrv_users_online 12\n"));
    /// assert!(out.contains("w2_tmsrv_start_time_seconds 1000\n"));
    /// ```
    pub fn render_into(&self, out: &mut String, rejects: Option<&TmRejects>, start_time: Option<i64>, now: i64) {
        let table = DbMetrics::new("w2_tmsrv", self.entries.to_vec());
        table.render_into(out, start_time, now);
        if let Some(rej) = rejects {
            let mut rej_buf = String::new();
            rej.render_into(&mut rej_buf);
            if let Some(pos) = out.find("# HELP w2_tmsrv_start_time_seconds") {
                out.insert_str(pos, &rej_buf);
            } else {
                let _ = write!(out, "{rej_buf}");
            }
        }
    }
}
