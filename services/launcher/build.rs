//! Compila os recursos Win32 (`assets/launcher.rc`: ícone, manifesto High-DPI e metadados de
//! versão) no `Launcher.exe` quando o alvo é Windows.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/launcher.rc");
    println!("cargo:rerun-if-changed=assets/launcher.ico");
    println!("cargo:rerun-if-changed=assets/launcher.manifest");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let assets_dir = manifest_dir.join("assets");
    let rc_file = assets_dir.join("launcher.rc");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    if target_env == "msvc" {
        let out_res = out_dir.join("launcher.res");
        let status = Command::new("rc.exe")
            .arg("/nologo")
            .arg("/I")
            .arg(&assets_dir)
            .arg("/fo")
            .arg(&out_res)
            .arg(&rc_file)
            .status();
        if let Ok(st) = status
            && st.success()
        {
            println!("cargo:rustc-link-arg-bin=Launcher={}", out_res.display());
        }
        return;
    }

    let candidates: &[&str] = if target_arch == "x86" {
        &["i686-w64-mingw32-windres", "windres"]
    } else {
        &["x86_64-w64-mingw32-windres", "windres"]
    };

    let out_obj = out_dir.join("launcher_res.o");
    for tool in candidates {
        let status = Command::new(tool)
            .arg("--include-dir")
            .arg(&assets_dir)
            .arg("--input-format=rc")
            .arg("--output-format=coff")
            .arg("-i")
            .arg(&rc_file)
            .arg("-o")
            .arg(&out_obj)
            .status();
        if let Ok(st) = status {
            assert!(st.success(), "{tool} falhou ao compilar {}", rc_file.display());
            println!("cargo:rustc-link-arg-bin=Launcher={}", out_obj.display());
            return;
        }
    }
    panic!("nenhum windres encontrado para compilar {}", rc_file.display());
}
