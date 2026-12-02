//! Prometheus textfile exposition renderer matching `server/common/Metrics.cpp`.

use std::fmt::Write as _;

/// Single Prometheus metric row mirroring `W2Metric`.
#[derive(Debug, Clone)]
pub struct MetricEntry {
    /// Metric name with optional sorted labels.
    pub name: &'static str,
    /// Metric kind (`"gauge"` or `"counter"`).
    pub kind: &'static str,
    /// `# HELP` description text.
    pub help: &'static str,
    /// Current numeric value.
    pub value: f64,
}

impl MetricEntry {
    const fn row(name: &'static str, kind: &'static str, help: &'static str) -> Self {
        Self {
            name,
            kind,
            help,
            value: 0.0,
        }
    }
}

/// Prometheus textfile table renderer matching `server/dbsrv/core/ServerMetrics.cpp`.
#[derive(Debug, Clone)]
pub struct DbMetrics {
    prefix: &'static str,
    entries: Vec<MetricEntry>,
}

impl DbMetrics {
    /// Creates a metric table using custom entries and metric prefix.
    #[must_use]
    pub fn new(prefix: &'static str, entries: Vec<MetricEntry>) -> Self {
        Self { prefix, entries }
    }

    /// Default 12 `w2_dbsrv` metric rows matching `ServerMetrics.cpp`.
    #[must_use]
    pub fn dbsrv_default() -> Self {
        Self::new(
            "w2_dbsrv",
            vec![
                MetricEntry::row("w2_dbsrv_accounts_online", "gauge", "Contas conectadas."),
                MetricEntry::row("w2_dbsrv_tmsrv_connected", "gauge", "TMSrv conectados."),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"password\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"no_account\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"locked\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"blocked\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"numeric\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row("w2_dbsrv_saves_total", "counter", "Gravações de conta."),
                MetricEntry::row(
                    "w2_dbsrv_w2db_failures_total",
                    "counter",
                    "Chamadas ao w2db que falharam (fora do ar, prazo estourado, erro).",
                ),
                MetricEntry::row(
                    "w2_dbsrv_w2db_pending_total",
                    "counter",
                    "Contas gravadas em ./w2db_pending por falha do w2db.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_dupe_suspects_total",
                    "counter",
                    "Itens marcados pelo w2db como suspeita de duplicação.",
                ),
                MetricEntry::row("w2_dbsrv_bug_reports_total", "counter", "Relatos do /bug gravados."),
            ],
        )
    }

    /// Benchmark metric table matching the 12-row ASCII table in `legacy_dbsrv_bench`.
    #[must_use]
    pub fn benchmark_table() -> Self {
        Self::new(
            "w2_dbsrv",
            vec![
                MetricEntry::row("w2_dbsrv_accounts_online", "gauge", "Contas conectadas."),
                MetricEntry::row("w2_dbsrv_tmsrv_connected", "gauge", "TMSrv conectados."),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"password\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"no_account\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"locked\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"blocked\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_login_failures_total{reason=\"numeric\"}",
                    "counter",
                    "Logins recusados, pelo motivo.",
                ),
                MetricEntry::row("w2_dbsrv_saves_total", "counter", "Gravacoes de conta."),
                MetricEntry::row(
                    "w2_dbsrv_w2db_failures_total",
                    "counter",
                    "Chamadas ao w2db que falharam.",
                ),
                MetricEntry::row(
                    "w2_dbsrv_w2db_pending_total",
                    "counter",
                    "Contas gravadas em ./w2db_pending.",
                ),
                MetricEntry::row("w2_dbsrv_dupe_suspects_total", "counter", "Suspeitas de duplicacao."),
                MetricEntry::row("w2_dbsrv_bug_reports_total", "counter", "Relatos do /bug gravados."),
            ],
        )
    }

    /// Increments metric `idx` by `delta`.
    pub fn add(&mut self, idx: usize, delta: f64) {
        if let Some(m) = self.entries.get_mut(idx) {
            m.value += delta;
        }
    }

    /// Renders the Prometheus exposition format into `out` (reusing caller buffer).
    pub fn render_into(&self, out: &mut String, start_time: Option<i64>, now: i64) {
        fn base_name(name: &str) -> &str {
            name.split('{').next().unwrap_or(name)
        }
        out.clear();
        for (i, m) in self.entries.iter().enumerate() {
            let base = base_name(m.name);
            let first = i == 0 || base_name(self.entries[i - 1].name) != base;
            if first {
                let _ = writeln!(out, "# HELP {base} {}", m.help);
                let _ = writeln!(out, "# TYPE {base} {}", m.kind);
            }
            if m.value.is_nan() {
                let _ = writeln!(out, "{} NaN", m.name);
            } else if m.value.is_infinite() {
                let s = if m.value.is_sign_positive() { "+Inf" } else { "-Inf" };
                let _ = writeln!(out, "{} {s}", m.name);
            } else if m.value.fract() == 0.0 && m.value.abs() < 1e15 {
                let _ = writeln!(out, "{} {:.0}", m.name, m.value);
            } else {
                let _ = writeln!(out, "{} {}", m.name, m.value);
            }
        }
        let _ = writeln!(
            out,
            "# HELP {}_start_time_seconds Início do processo (Unix).",
            self.prefix
        );
        let _ = writeln!(out, "# TYPE {}_start_time_seconds gauge", self.prefix);
        if let Some(st) = start_time {
            let _ = writeln!(out, "{}_start_time_seconds {st}", self.prefix);
        }
        let _ = writeln!(
            out,
            "# HELP {}_last_write_timestamp_seconds Gravação deste arquivo (Unix).",
            self.prefix
        );
        let _ = writeln!(out, "# TYPE {}_last_write_timestamp_seconds gauge", self.prefix);
        let _ = writeln!(out, "{}_last_write_timestamp_seconds {now}", self.prefix);
    }
}
