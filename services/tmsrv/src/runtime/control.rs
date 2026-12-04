//! Safe Rust `control.fifo` (`$W2_CONTROL` or `<run_dir>/control.fifo`) and signal command router.

use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use tokio::io::AsyncReadExt;
use tokio::net::unix::pipe::{OpenOptions, Receiver};
use tokio::sync::mpsc;

/// Operator control command matching `EventLoop.cpp` menu IDs (`9000..=9006`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlCmd {
    Exit,
    ReloadMob,
    Reboot,
    SaveAll,
    ReadGuild,
    ReadGuildName,
    ReadGameConfig,
}

/// Resolves control FIFO path (`$W2_CONTROL` override or `<run_dir>/control.fifo`).
#[must_use]
pub fn control_fifo_path(run_dir: &Path) -> PathBuf {
    match std::env::var("W2_CONTROL") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v.trim()),
        _ => run_dir.join("control.fifo"),
    }
}

/// Normalizes a command string to lowercase ASCII alphanumerics (`EventLoop.cpp`).
#[must_use]
pub fn normalize_cmd(raw: &str) -> String {
    raw.bytes()
        .filter(|b| b.is_ascii_alphanumeric())
        .map(|b| (b as char).to_ascii_lowercase())
        .collect()
}

/// Opens or creates `control.fifo` cleanly without `unsafe`.
pub fn open_control_fifo(run_dir: &Path) -> Option<Receiver> {
    let path = control_fifo_path(run_dir);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) => {
            if !meta.file_type().is_fifo() {
                eprintln!(
                    "controle: {} existe e não é um FIFO; comandos desligados",
                    path.display()
                );
                return None;
            }
        }
        Err(_) => {
            let status = Command::new("mkfifo").args(["-m", "0600"]).arg(&path).status();
            if !status.is_ok_and(|s| s.success()) {
                eprintln!(
                    "controle: não foi possível criar {}; comandos desligados",
                    path.display()
                );
                return None;
            }
        }
    }
    match OpenOptions::new().read_write(true).open_receiver(&path) {
        Ok(rx) => Some(rx),
        Err(e) => {
            eprintln!("controle: não foi possível abrir {} ({e})", path.display());
            None
        }
    }
}

/// Spawns an async FIFO reader forwarding parsed operator commands into `tx`.
pub fn spawn_control_task(mut fifo: Option<Receiver>, tx: mpsc::Sender<ControlCmd>) {
    tokio::spawn(async move {
        let Some(ref mut rx) = fifo else { return };
        let mut buf = [0u8; 512];
        let mut pending = String::new();
        loop {
            match rx.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.push_str(&String::from_utf8_lossy(&buf[..n]));
                    while let Some(pos) = pending.find('\n') {
                        let line = pending[..pos].to_string();
                        pending.drain(..=pos);
                        if let Some(cmd) = handle_control_line(&line)
                            && tx.send(cmd).await.is_err()
                        {
                            return;
                        }
                    }
                    if pending.len() > 4096 {
                        pending.clear();
                    }
                }
            }
        }
    });
}

/// Evaluates one command line and prints exact `EventLoop.cpp` echoes to `stderr`.
#[must_use]
pub fn handle_control_line(line: &str) -> Option<ControlCmd> {
    let norm = normalize_cmd(line);
    if norm.is_empty() {
        return None;
    }
    if norm == "help" || norm == "ajuda" {
        print_commands();
        return None;
    }
    match norm.as_str() {
        "exit" => {
            eprintln!("controle: Exit (9000)");
            Some(ControlCmd::Exit)
        }
        "reloadmob" => {
            eprintln!("controle: ReloadMob (9001)");
            Some(ControlCmd::ReloadMob)
        }
        "reboot" => {
            eprintln!("controle: Reboot (9002)");
            Some(ControlCmd::Reboot)
        }
        "saveall" => {
            eprintln!("controle: SaveAll (9003)");
            Some(ControlCmd::SaveAll)
        }
        "readguild" => {
            eprintln!("controle: ReadGuild (9004)");
            Some(ControlCmd::ReadGuild)
        }
        "readguildname" => {
            eprintln!("controle: ReadGuildName (9005)");
            Some(ControlCmd::ReadGuildName)
        }
        "readgameconfig" => {
            eprintln!("controle: ReadGameConfig (9006)");
            Some(ControlCmd::ReadGameConfig)
        }
        _ => {
            eprintln!("controle: comando desconhecido \"{}\"", line.trim());
            None
        }
    }
}

fn print_commands() {
    eprintln!("controle: comandos: readgameconfig, readguild, readguildname, reloadmob, saveall, reboot, exit, help");
}
