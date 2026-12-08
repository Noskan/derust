//! Publicação e atualização de ponta a ponta: `publish::build` monta a saída, um servidor HTTP
//! mínimo a serve e `update::run` atualiza uma pasta de jogador pelo mesmo `Http` do launcher.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use derust_launcher::http::Http;
use derust_launcher::manifest::{self, Digest, Manifest};
use derust_launcher::publish::{self, DEFAULT_KEEP, Options};
use derust_launcher::update::{self, Error, Outcome};

/// Servidor HTTP/1.1 de arquivos de `root`, uma conexão por pedido. Guarda os caminhos pedidos.
struct Server {
    url: String,
    hits: Arc<Mutex<Vec<String>>>,
}

fn serve(root: PathBuf) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/update/", listener.local_addr().unwrap());
    let hits = Arc::new(Mutex::new(Vec::new()));
    let h = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            loop {
                let mut hdr = String::new();
                if r.read_line(&mut hdr).unwrap() == 0 || hdr == "\r\n" {
                    break;
                }
            }
            let path = line.split(' ').nth(1).unwrap_or("").to_string();
            let rel = path.trim_start_matches("/update/").to_string();
            h.lock().unwrap().push(rel.clone());
            match fs::read(root.join(&rel)) {
                Ok(body) if !rel.contains("..") => {
                    let _ = write!(
                        s,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(&body);
                }
                _ => {
                    let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        }
    });
    Server { url, hits }
}

impl Server {
    fn take_hits(&self) -> Vec<String> {
        std::mem::take(&mut *self.hits.lock().unwrap())
    }
}

fn write(dir: &Path, rel: &str, data: &[u8]) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

/// Conteúdo de todos os arquivos de `dir` (menos os do launcher).
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                if !rel.starts_with("Launcher.") {
                    out.insert(rel, fs::read(&p).unwrap());
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn opts<'a>(version: &str, previous: Option<&'a Manifest>, delete: &[&str]) -> Options<'a> {
    Options {
        version: version.into(),
        previous,
        delete: delete.iter().map(|s| s.to_string()).collect(),
        keep: DEFAULT_KEEP.iter().map(|s| s.to_string()).collect(),
    }
}

fn update(dir: &Path, srv: &Server, exe: Option<&Path>) -> Result<Outcome, Error> {
    update::run(dir, &Http::new(&srv.url), exe, &mut |_| {})
}

fn objects_hit(hits: &[String]) -> Vec<String> {
    hits.iter().filter(|h| h.starts_with("objects/")).cloned().collect()
}

#[test]
fn install_update_delete_and_keep() {
    let t = tempfile::tempdir().unwrap();
    let (pkg, out, player) = (t.path().join("pkg"), t.path().join("out"), t.path().join("player"));
    fs::create_dir_all(&player).unwrap();
    write(&pkg, "TMProject.exe", b"exe v1");
    write(&pkg, "mesh/a.msh", &vec![7u8; 300_000]);
    write(&pkg, "UI/texto com espaco.txt", b"ola");
    write(&pkg, "Config.bin", b"config padrao");
    write(&pkg, "extraitem.bin", b"global 174");
    write(&pkg, "Launcher.idx", b"nao publicar");
    let srv = serve(out.clone());

    // Primeira publicação, com o extraitem.bin apagado à força (ele veio do zip antigo).
    let (m1, s1) = publish::build(&pkg, &out, &opts("v1", None, &[])).unwrap();
    assert_eq!(s1.files, 5);
    assert_eq!(s1.skipped, vec!["Launcher.idx"]);
    assert!(
        m1.entries
            .iter()
            .any(|e| e.path == "Config.bin" && e.kind == manifest::Kind::Keep)
    );
    // Objetos compactados: 300 KB de bytes iguais viram quase nada.
    let obj = out.join(manifest::object_path(&Digest::of(&vec![7u8; 300_000])));
    assert!(fs::metadata(obj).unwrap().len() < 2_000);

    // Pasta vazia: baixa tudo.
    let r = update(&player, &srv, None).unwrap();
    assert_eq!(
        r,
        Outcome::Updated {
            version: "v1".into(),
            downloaded: 5,
            deleted: 0
        }
    );
    let mut want = snapshot(&pkg);
    want.remove("Launcher.idx");
    assert_eq!(snapshot(&player), want);

    // Sem mudanças: não baixa nada e não relê os arquivos (o índice tem os hashes).
    srv.take_hits();
    let r = update(&player, &srv, None).unwrap();
    assert_eq!(
        r,
        Outcome::Updated {
            version: "v1".into(),
            downloaded: 0,
            deleted: 0
        }
    );
    assert_eq!(srv.take_hits(), vec!["manifest.txt"]);
    assert_eq!(update::installed_version(&player).as_deref(), Some("v1"));

    // O jogador muda o Config.bin; o pacote troca o .exe, tira o extraitem.bin e ganha um arquivo.
    write(&player, "Config.bin", b"config do jogador");
    write(&player, "screenshot.bmp", b"print");
    write(&pkg, "TMProject.exe", b"exe v2");
    write(&pkg, "Config.bin", b"config padrao v2");
    fs::remove_file(pkg.join("extraitem.bin")).unwrap();
    write(&pkg, "novo/b.txt", b"b");
    let (m2, s2) = publish::build(&pkg, &out, &opts("v2", Some(&m1), &[])).unwrap();
    assert_eq!(m2.deleted, vec!["extraitem.bin"]);
    assert_eq!(s2.new_objects, 3, "só os objetos novos são gravados");

    let r = update(&player, &srv, None).unwrap();
    assert_eq!(
        r,
        Outcome::Updated {
            version: "v2".into(),
            downloaded: 2,
            deleted: 1
        }
    );
    let hits = objects_hit(&srv.take_hits());
    assert_eq!(hits.len(), 2, "baixa só o .exe e o arquivo novo: {hits:?}");
    let snap = snapshot(&player);
    assert_eq!(snap["TMProject.exe"], b"exe v2");
    assert_eq!(snap["Config.bin"], b"config do jogador", "Config.bin do jogador fica");
    assert_eq!(snap["screenshot.bmp"], b"print", "arquivo fora do manifest fica");
    assert!(!snap.contains_key("extraitem.bin"));
    assert_eq!(snap["novo/b.txt"], b"b");
    assert_eq!(update::installed_version(&player).as_deref(), Some("v2"));

    // Um arquivo do jogo mexido localmente, do mesmo tamanho, volta ao publicado.
    write(&player, "UI/texto com espaco.txt", b"OLA");
    let r = update(&player, &srv, None).unwrap();
    assert_eq!(
        r,
        Outcome::Updated {
            version: "v2".into(),
            downloaded: 1,
            deleted: 0
        }
    );
    assert_eq!(fs::read(player.join("UI/texto com espaco.txt")).unwrap(), b"ola");

    // A publicação seguinte, sem --previous do v1, ainda manda apagar o extraitem.bin.
    let (m3, _) = publish::build(&pkg, &out, &opts("v3", Some(&m2), &[])).unwrap();
    assert_eq!(m3.deleted, vec!["extraitem.bin"]);

    // Prune: nada referenciado some.
    let removed = publish::prune(&out).unwrap();
    assert!(removed >= 2, "objetos do exe v1 e do Config.bin v1: {removed}");
    let r = update(&player, &srv, None).unwrap();
    assert!(matches!(r, Outcome::Updated { downloaded: 0, .. }));
}

#[test]
fn corrupt_object_is_rejected_and_target_untouched() {
    let t = tempfile::tempdir().unwrap();
    let (pkg, out, player) = (t.path().join("pkg"), t.path().join("out"), t.path().join("player"));
    write(&pkg, "a.bin", b"conteudo publicado");
    write(&player, "a.bin", b"conteudo antigo!!");
    let (m, _) = publish::build(&pkg, &out, &opts("v1", None, &[])).unwrap();
    // Objeto trocado por outro conteúdo compactado válido.
    let obj = out.join(manifest::object_path(&m.entries[0].sha256));
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(b"conteudo trocado!!").unwrap();
    fs::write(&obj, enc.finish().unwrap()).unwrap();

    let srv = serve(out.clone());
    let err = update(&player, &srv, None).unwrap_err();
    assert!(matches!(err, Error::Integrity(_)), "{err}");
    assert_eq!(fs::read(player.join("a.bin")).unwrap(), b"conteudo antigo!!");
    assert!(!player.join("a.bin.derust-tmp").exists());
    // Três tentativas antes de desistir.
    assert_eq!(objects_hit(&srv.take_hits()).len(), 3);
}

#[test]
fn launcher_replaces_itself() {
    let t = tempfile::tempdir().unwrap();
    let (pkg, out, player) = (t.path().join("pkg"), t.path().join("out"), t.path().join("player"));
    write(&pkg, "Launcher.exe", b"launcher v2");
    write(&pkg, "a.txt", b"a");
    write(&player, "Launcher.exe", b"launcher v1");
    let (m, _) = publish::build(&pkg, &out, &opts("v1", None, &[])).unwrap();
    assert_eq!(m.launcher, Some((Digest::of(b"launcher v2"), 11)));
    assert!(m.entries.iter().all(|e| e.path != "Launcher.exe"));

    let srv = serve(out.clone());
    let exe = player.join("Launcher.exe");
    assert_eq!(update(&player, &srv, Some(&exe)).unwrap(), Outcome::Restart);
    assert_eq!(fs::read(&exe).unwrap(), b"launcher v2");
    assert_eq!(fs::read(player.join("Launcher.exe.old")).unwrap(), b"launcher v1");
    assert!(!player.join("a.txt").exists(), "o resto fica para o launcher novo");

    // O launcher novo segue com a atualização normal.
    let r = update(&player, &srv, Some(&exe)).unwrap();
    assert!(matches!(r, Outcome::Updated { downloaded: 1, .. }));
}

#[test]
fn offline_and_bad_manifest() {
    let t = tempfile::tempdir().unwrap();
    let out = t.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let srv = serve(out.clone());
    // Sem manifest publicado (404).
    assert!(matches!(update(t.path(), &srv, None), Err(Error::Network(_))));
    // Manifest que tenta escrever fora da pasta.
    fs::write(
        out.join("manifest.txt"),
        format!("{}\nF {} 1 ../fora.txt\n", manifest::MAGIC, Digest::of(b"x")),
    )
    .unwrap();
    assert!(matches!(update(t.path(), &srv, None), Err(Error::Manifest(_))));
    // Servidor fora do ar.
    let dead = Server {
        url: "http://127.0.0.1:9/update/".into(),
        hits: Default::default(),
    };
    assert!(matches!(update(t.path(), &dead, None), Err(Error::Network(_))));
}
