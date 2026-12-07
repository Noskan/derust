//! Monta a atualização do cliente a partir da pasta do pacote (docs/LAUNCHER.md).
//!
//!   client-update build <pasta do pacote> <saída> [--previous <manifest.txt>] [--delete <caminho>]...
//!                       [--keep <caminho>]... [--version <rótulo>]
//!   client-update prune <saída>
//!
//! O `build` grava `<saída>/manifest.txt` e os objetos que faltam em `<saída>/objects`. Use a
//! mesma saída a cada publicação: os objetos que já existem não são refeitos. Sem `--previous`, o
//! manifest que estiver em `<saída>` serve de anterior.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use derust_launcher::manifest::Manifest;
use derust_launcher::publish::{self, DEFAULT_KEEP, Options};

const USAGE: &str = "uso:
  client-update build <pasta do pacote> <saída> [--previous <manifest.txt>] [--delete <caminho>]...
                      [--keep <caminho>]... [--version <rótulo>]
  client-update prune <saída>";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("client-update: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let mut it = args.into_iter();
    match it.next().as_deref() {
        Some("build") => build(it),
        Some("prune") => {
            let out = PathBuf::from(it.next().ok_or(USAGE)?);
            let n = publish::prune(&out).map_err(|e| e.to_string())?;
            println!("{n} objeto(s) sem uso apagado(s)");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn build(mut it: impl Iterator<Item = String>) -> Result<(), String> {
    let mut pos = Vec::new();
    let mut previous = None;
    let mut delete = Vec::new();
    let mut keep: Vec<String> = DEFAULT_KEEP.iter().map(|s| s.to_string()).collect();
    let mut version = publish::utc_now();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} sem valor"));
        match a.as_str() {
            "--previous" => previous = Some(PathBuf::from(val()?)),
            "--delete" => delete.push(val()?),
            "--keep" => keep.push(val()?),
            "--version" => version = val()?,
            _ if a.starts_with("--") => return Err(format!("opção desconhecida {a}\n{USAGE}")),
            _ => pos.push(PathBuf::from(a)),
        }
    }
    let [src, out] = <[PathBuf; 2]>::try_from(pos).map_err(|_| USAGE.to_string())?;
    if !src.is_dir() {
        return Err(format!("{} não é uma pasta", src.display()));
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let previous = previous.or_else(|| {
        let p = out.join("manifest.txt");
        p.exists().then_some(p)
    });
    let previous = match previous {
        Some(p) => {
            let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            Some(Manifest::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?)
        }
        None => None,
    };
    let opt = Options {
        version,
        previous: previous.as_ref(),
        delete,
        keep,
    };
    let (m, s) = publish::build(&src, &out, &opt).map_err(|e| e.to_string())?;
    println!(
        "manifest {}: {} arquivos ({:.0} MB), {} a apagar, Launcher.exe {}",
        m.version,
        s.files,
        s.bytes as f64 / 1048576.0,
        s.deleted,
        if m.launcher.is_some() { "incluído" } else { "ausente" }
    );
    println!(
        "objetos novos: {} ({:.0} MB compactados)",
        s.new_objects,
        s.new_object_bytes as f64 / 1048576.0
    );
    for d in &m.deleted {
        println!("  apagar: {d}");
    }
    for k in &s.skipped {
        println!("  fora do manifest (nome não aceito): {k}");
    }
    Ok(())
}
