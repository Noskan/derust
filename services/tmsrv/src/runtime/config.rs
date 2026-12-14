//! Daemon path & CLI argument resolution (`--run-dir`, `W2_METRICS_DIR`, `W2_CONTROL`, `W2_PROXY_PROTOCOL`).

use std::env;
use std::path::{Path, PathBuf};

/// Parsed startup configuration for the `TMSrv` executable.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub run_dir: PathBuf,
    pub metrics_dir: Option<PathBuf>,
    pub proxy_protocol: bool,
}

impl DaemonConfig {
    /// Builds configuration from CLI `--run-dir <path>` and environment variables.
    #[must_use]
    pub fn from_env_and_args(args: &[String]) -> Self {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let exe = env::current_exe().ok();
        let explicit = parse_run_dir_flag(args);
        let run_dir = if let Some(dir) = explicit {
            dir
        } else {
            resolve_daemon_run_dir(&cwd, exe.as_deref())
        };
        let metrics_dir = env::var_os("W2_METRICS_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let proxy_protocol = env::var("W2_PROXY_PROTOCOL").ok().is_some_and(|v| parse_env_bool(&v));
        Self {
            run_dir,
            metrics_dir,
            proxy_protocol,
        }
    }
}

fn parse_env_bool(raw: &str) -> bool {
    matches!(raw.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

fn parse_run_dir_flag(args: &[String]) -> Option<PathBuf> {
    let mut it = args.iter().skip(1);
    while let Some(arg) = it.next() {
        if arg == "--run-dir"
            && let Some(val) = it.next()
        {
            return Some(PathBuf::from(val));
        }
        if let Some(rest) = arg.strip_prefix("--run-dir=") {
            return Some(PathBuf::from(rest));
        }
    }
    None
}

/// Picks `cwd` when it already looks like `TMSRV/Run` (`heightmap.dat`, `localip.txt`, or `serverlist.txt`),
/// otherwise falls back to `exe.parent()` matching `BASE_InitModuleDir` (`docs/LINUX.md`).
#[must_use]
pub fn resolve_daemon_run_dir(cwd: &Path, exe: Option<&Path>) -> PathBuf {
    if cwd.join("heightmap.dat").is_file()
        || cwd.join("localip.txt").is_file()
        || cwd.join("../../Common/serverlist.txt").is_file()
    {
        return cwd.to_path_buf();
    }
    if let Some(parent) = exe.and_then(Path::parent)
        && !parent.as_os_str().is_empty()
    {
        return parent.to_path_buf();
    }
    cwd.to_path_buf()
}
