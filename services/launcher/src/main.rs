//! Launcher: atualiza a pasta do jogo e abre o TMProject.exe (docs/LAUNCHER.md).
//!
//! Fica na pasta do jogo, ao lado do `launcher.cfg` (a URL do manifest). Abre a interface gráfica
//! multiplataforma em `eframe`/`egui` (`src/gui.rs`, Windows e Linux) com status do servidor,
//! configurações do `Config.bin`, barra de progresso e o botão Jogar. Com `--headless`, só atualiza
//! e escreve o andamento na saída (testes e diagnóstico). O registro vai também para `Launcher.log`.
//!
//!   Launcher [--headless] [--dir <pasta do jogo>] [--url <url do manifest>]

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

mod gui;

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use derust_launcher::update::{self, Outcome, Phase, Progress};
use derust_launcher::{config, http::Http};

pub(crate) const GAME_EXE: &str = "TMProject.exe";

#[derive(Clone)]
pub(crate) struct Args {
    pub(crate) headless: bool,
    pub(crate) dir: PathBuf,
    pub(crate) url: Option<String>,
    /// Argumentos repassados ao launcher novo depois da troca de si mesmo.
    pub(crate) raw: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut a = Args {
        headless: false,
        dir: exe.parent().map(Path::to_path_buf).unwrap_or_default(),
        url: None,
        raw: raw.clone(),
    };
    let mut it = raw.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--headless" => a.headless = true,
            "--dir" => a.dir = PathBuf::from(it.next().ok_or("--dir sem valor")?),
            "--url" => a.url = Some(it.next().ok_or("--url sem valor")?),
            _ => return Err(format!("argumento desconhecido: {arg}")),
        }
    }
    Ok(a)
}

/// Registro em `Launcher.log` (recomeçado quando passa de 1 MB).
pub(crate) struct Log(Option<fs::File>);

impl Log {
    pub(crate) fn open(dir: &Path) -> Log {
        let path = dir.join("Launcher.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
            let _ = fs::remove_file(&path);
        }
        Log(OpenOptions::new().create(true).append(true).open(path).ok())
    }

    pub(crate) fn line(&mut self, s: &str) {
        if let Some(f) = &mut self.0 {
            let _ = writeln!(f, "{} {s}", derust_launcher::publish::utc_now());
        }
    }
}

fn mb(n: u64) -> f64 {
    n as f64 / 1048576.0
}

/// Texto do andamento para a janela e para o modo headless.
pub(crate) fn describe(p: &Progress) -> String {
    match p.phase {
        Phase::Manifest => "Procurando atualizações...".into(),
        Phase::Checking => format!("Conferindo arquivos ({} de {})", p.files_done, p.files_total),
        Phase::Downloading if p.file.is_empty() => {
            format!("Baixando {} arquivo(s), {:.1} MB", p.files_total, mb(p.bytes_total))
        }
        Phase::Downloading => format!(
            "Baixando {} ({} de {}, {:.1} de {:.1} MB)",
            p.file,
            p.files_done + 1,
            p.files_total,
            mb(p.bytes_done),
            mb(p.bytes_total)
        ),
        Phase::Done => "Jogo atualizado.".into(),
    }
}

/// Fração de 0 a 1000 para a barra de progresso.
pub(crate) fn permille(p: &Progress) -> u32 {
    match p.phase {
        Phase::Manifest => 0,
        Phase::Checking if p.files_total > 0 => (p.files_done * 1000 / p.files_total) as u32,
        Phase::Downloading if p.bytes_total > 0 => (p.bytes_done * 1000 / p.bytes_total) as u32,
        Phase::Done => 1000,
        _ => 0,
    }
}

/// Resultado de uma rodada de atualização, já em texto para o jogador.
pub(crate) enum Finished {
    Ok(String),
    Restart,
    Failed(String),
}

pub(crate) fn do_update(args: &Args, log: &mut Log, report: &mut dyn FnMut(&Progress)) -> Finished {
    let url = match args.url.clone().map_or_else(|| config::read_url(&args.dir), Ok) {
        Ok(u) => u,
        Err(e) => return Finished::Failed(e),
    };
    log.line(&format!("atualizando {} por {url}", args.dir.display()));
    let exe = std::env::current_exe().ok();
    // A troca de si mesmo só vale para o Launcher.exe da própria pasta do jogo.
    let self_exe = exe.filter(|e| e.parent() == Some(args.dir.as_path()));
    match update::run(&args.dir, &Http::new(&url), self_exe.as_deref(), report) {
        Ok(Outcome::Updated {
            version,
            downloaded,
            deleted,
        }) => {
            let msg = if downloaded + deleted == 0 {
                "Jogo atualizado e pronto para jogar.".into()
            } else {
                format!("Jogo atualizado ({downloaded} arquivo(s) baixado(s), {deleted} removido(s)).")
            };
            log.line(&format!("{msg} (versão {version})"));
            Finished::Ok(msg)
        }
        Ok(Outcome::Restart) => {
            log.line("Launcher.exe atualizado; reabrindo");
            Finished::Restart
        }
        Err(e) => {
            log.line(&format!("falha: {e}"));
            Finished::Failed(e.to_string())
        }
    }
}

/// Abre o Launcher.exe novo com os mesmos argumentos.
pub(crate) fn relaunch(args: &Args) -> io::Result<std::process::Child> {
    Command::new(args.dir.join(derust_launcher::manifest::LAUNCHER_EXE))
        .args(&args.raw)
        .current_dir(&args.dir)
        .spawn()
}

/// Abre o jogo (`TMProject.exe` direto no Windows; via `wine` no Linux).
pub(crate) fn play(dir: &Path) -> io::Result<()> {
    let game = dir.join(GAME_EXE);
    #[cfg(windows)]
    {
        Command::new(game).current_dir(dir).spawn().map(drop)
    }
    #[cfg(not(windows))]
    {
        if !game.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} não encontrado", game.display()),
            ));
        }
        Command::new("wine").arg(game).current_dir(dir).spawn().map(drop)
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    // Sobra da troca anterior do launcher (o .exe antigo só pode ser apagado depois que fechou).
    let _ = fs::remove_file(args.dir.join("Launcher.exe.old"));
    let mut log = Log::open(&args.dir);

    if !args.headless {
        return gui::run(args, log);
    }

    // Uma linha por fase e por arquivo baixado.
    let mut last = (Phase::Done, String::new());
    let result = do_update(&args, &mut log, &mut |p| {
        let key = (
            p.phase,
            if p.phase == Phase::Downloading {
                p.file.clone()
            } else {
                String::new()
            },
        );
        if key != last {
            println!("{}", describe(p));
            last = key;
        }
    });
    match result {
        Finished::Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Finished::Restart => match relaunch(&args).and_then(|mut c| c.wait()) {
            Ok(st) if st.success() => ExitCode::SUCCESS,
            _ => ExitCode::FAILURE,
        },
        Finished::Failed(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
