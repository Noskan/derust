//! Launcher.exe: atualiza a pasta do jogo e abre o TMProject.exe (docs/LAUNCHER.md).
//!
//! Fica na pasta do jogo, ao lado do `launcher.cfg` (a URL do manifest). No Windows abre uma
//! janela com o andamento e o botão Jogar. Com `--headless`, só atualiza e escreve o andamento na
//! saída (testes e diagnóstico). O registro vai também para `Launcher.log`.
//!
//!   Launcher.exe [--headless] [--dir <pasta do jogo>] [--url <url do manifest>]

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use derust_launcher::update::{self, Outcome, Phase, Progress};
use derust_launcher::{config, http::Http};

#[cfg(windows)]
const GAME_EXE: &str = "TMProject.exe";

#[derive(Clone)]
struct Args {
    headless: bool,
    dir: PathBuf,
    url: Option<String>,
    /// Argumentos repassados ao launcher novo depois da troca de si mesmo.
    raw: Vec<String>,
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
struct Log(Option<fs::File>);

impl Log {
    fn open(dir: &Path) -> Log {
        let path = dir.join("Launcher.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
            let _ = fs::remove_file(&path);
        }
        Log(OpenOptions::new().create(true).append(true).open(path).ok())
    }

    fn line(&mut self, s: &str) {
        if let Some(f) = &mut self.0 {
            let _ = writeln!(f, "{} {s}", derust_launcher::publish::utc_now());
        }
    }
}

fn mb(n: u64) -> f64 {
    n as f64 / 1048576.0
}

/// Texto do andamento para a janela e para o modo headless.
fn describe(p: &Progress) -> String {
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

#[cfg(windows)]
/// Fração de 0 a 1000 para a barra de progresso.
fn permille(p: &Progress) -> u32 {
    match p.phase {
        Phase::Manifest => 0,
        Phase::Checking if p.files_total > 0 => (p.files_done * 1000 / p.files_total) as u32,
        Phase::Downloading if p.bytes_total > 0 => (p.bytes_done * 1000 / p.bytes_total) as u32,
        Phase::Done => 1000,
        _ => 0,
    }
}

/// Resultado de uma rodada de atualização, já em texto para o jogador.
enum Finished {
    Ok(String),
    Restart,
    Failed(String),
}

fn do_update(args: &Args, log: &mut Log, report: &mut dyn FnMut(&Progress)) -> Finished {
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
                format!("Jogo atualizado (versão {version}).")
            } else {
                format!(
                    "Jogo atualizado (versão {version}): {downloaded} arquivo(s) baixado(s), {deleted} removido(s)."
                )
            };
            log.line(&msg);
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
fn relaunch(args: &Args) -> std::io::Result<std::process::Child> {
    Command::new(args.dir.join(derust_launcher::manifest::LAUNCHER_EXE))
        .args(&args.raw)
        .current_dir(&args.dir)
        .spawn()
}

#[cfg(windows)]
fn play(dir: &Path) -> std::io::Result<()> {
    Command::new(dir.join(GAME_EXE)).current_dir(dir).spawn().map(drop)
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

    #[cfg(windows)]
    if !args.headless {
        return gui::run(args, log);
    }
    let _ = args.headless;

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

#[cfg(windows)]
mod gui {
    //! Janela Win32: texto de andamento, barra de progresso, Jogar e Sair. A atualização roda numa
    //! thread e avisa a janela com WM_APP; o estado fica em `STATE`.

    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{COLOR_BTNFACE, DEFAULT_GUI_FONT, GetStockObject, HBRUSH};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::{
        ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, PBM_SETPOS, PBM_SETRANGE32,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use super::{Args, Finished, Log, describe, do_update, permille, play, relaunch};

    const ID_TEXT: i32 = 1;
    const ID_BAR: i32 = 2;
    const ID_PLAY: i32 = 3;
    const ID_QUIT: i32 = 4;
    const ID_RETRY: i32 = 5;

    struct State {
        text: String,
        permille: u32,
        /// `Some` quando a rodada terminou: (deu certo, pode jogar).
        finished: Option<bool>,
        restart: bool,
    }

    static STATE: Mutex<State> = Mutex::new(State {
        text: String::new(),
        permille: 0,
        finished: None,
        restart: false,
    });
    static ARGS: Mutex<Option<Args>> = Mutex::new(None);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn set(f: impl FnOnce(&mut State)) {
        f(&mut STATE.lock().unwrap());
    }

    /// Roda a atualização numa thread; `hwnd` vai como inteiro (HWND não é Send).
    fn start(hwnd: HWND) {
        set(|s| {
            s.finished = None;
            s.permille = 0;
            s.text = "Procurando atualizações...".into();
        });
        let h = hwnd as isize;
        std::thread::spawn(move || {
            let post = || unsafe {
                PostMessageW(h as HWND, WM_APP, 0, 0);
            };
            let args = ARGS.lock().unwrap().clone().unwrap();
            let mut log = Log::open(&args.dir);
            let mut last = Instant::now() - Duration::from_secs(1);
            let result = do_update(&args, &mut log, &mut |p| {
                if last.elapsed() >= Duration::from_millis(80) {
                    last = Instant::now();
                    set(|s| {
                        s.text = describe(p);
                        s.permille = permille(p);
                    });
                    post();
                }
            });
            set(|s| match result {
                Finished::Ok(msg) => {
                    s.text = msg;
                    s.permille = 1000;
                    s.finished = Some(true);
                }
                Finished::Restart => s.restart = true,
                Finished::Failed(e) => {
                    s.text = format!("{e}\n\nVocê pode tentar de novo ou jogar mesmo assim.");
                    s.finished = Some(false);
                }
            });
            post();
        });
    }

    unsafe fn item(hwnd: HWND, id: i32) -> HWND {
        unsafe { GetDlgItem(hwnd, id) }
    }

    unsafe fn refresh(hwnd: HWND) {
        let (text, pm, finished, restart) = {
            let s = STATE.lock().unwrap();
            (s.text.clone(), s.permille, s.finished, s.restart)
        };
        unsafe {
            if restart {
                let ok = ARGS.lock().unwrap().as_ref().map(relaunch);
                if !matches!(ok, Some(Ok(_))) {
                    MessageBoxW(
                        hwnd,
                        wide("O launcher foi atualizado, mas não consegui reabri-lo. Abra o Launcher.exe de novo.")
                            .as_ptr(),
                        wide("Derust").as_ptr(),
                        MB_ICONWARNING,
                    );
                }
                DestroyWindow(hwnd);
                return;
            }
            SetWindowTextW(item(hwnd, ID_TEXT), wide(&text.replace('\n', "\r\n")).as_ptr());
            SendMessageW(item(hwnd, ID_BAR), PBM_SETPOS, pm as WPARAM, 0);
            let done = finished.is_some();
            EnableWindow(item(hwnd, ID_PLAY), done as i32);
            ShowWindow(
                item(hwnd, ID_RETRY),
                if finished == Some(false) { SW_SHOW } else { SW_HIDE },
            );
            if finished == Some(true) {
                SetFocus(item(hwnd, ID_PLAY));
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_APP => {
                    refresh(hwnd);
                    0
                }
                WM_COMMAND => {
                    match (wp & 0xffff) as i32 {
                        ID_PLAY => {
                            let dir = ARGS.lock().unwrap().as_ref().map(|a| a.dir.clone());
                            match dir.map(|d| play(&d)) {
                                Some(Ok(())) => {
                                    DestroyWindow(hwnd);
                                }
                                Some(Err(e)) => {
                                    MessageBoxW(
                                        hwnd,
                                        wide(&format!("Não consegui abrir o {}: {e}", super::GAME_EXE)).as_ptr(),
                                        wide("Derust").as_ptr(),
                                        MB_ICONERROR,
                                    );
                                }
                                None => {}
                            }
                        }
                        ID_RETRY => {
                            EnableWindow(item(hwnd, ID_PLAY), 0);
                            ShowWindow(item(hwnd, ID_RETRY), SW_HIDE);
                            start(hwnd);
                            refresh(hwnd);
                        }
                        ID_QUIT => {
                            DestroyWindow(hwnd);
                        }
                        _ => {}
                    }
                    0
                }
                WM_CLOSE => {
                    DestroyWindow(hwnd);
                    0
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }

    unsafe fn child(parent: HWND, class: &str, text: &str, style: u32, rect: (i32, i32, i32, i32), id: i32) -> HWND {
        unsafe {
            let h = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                parent,
                id as isize as HMENU,
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            SendMessageW(h, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as WPARAM, 1);
            h
        }
    }

    pub fn run(args: Args, mut log: Log) -> std::process::ExitCode {
        log.line("launcher aberto");
        drop(log);
        *ARGS.lock().unwrap() = Some(args);
        unsafe {
            let icc = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_PROGRESS_CLASS,
            };
            InitCommonControlsEx(&icc);
            let hinst = GetModuleHandleW(std::ptr::null());
            let class = wide("DerustLauncher");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: LoadIconW(std::ptr::null_mut(), IDI_APPLICATION),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut r = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: 460,
                bottom: 170,
            };
            AdjustWindowRect(&mut r, style, 0);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                wide("Derust - Launcher").as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                r.right - r.left,
                r.bottom - r.top,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            child(hwnd, "STATIC", "", 0, (16, 14, 428, 62), ID_TEXT);
            let bar = child(hwnd, "msctls_progress32", "", 0, (16, 84, 428, 20), ID_BAR);
            SendMessageW(bar, PBM_SETRANGE32, 0, 1000);
            child(
                hwnd,
                "BUTTON",
                "Tentar de novo",
                WS_TABSTOP | BS_PUSHBUTTON as u32,
                (16, 122, 120, 32),
                ID_RETRY,
            );
            child(
                hwnd,
                "BUTTON",
                "Jogar",
                WS_TABSTOP | WS_DISABLED | BS_DEFPUSHBUTTON as u32,
                (234, 122, 110, 32),
                ID_PLAY,
            );
            child(
                hwnd,
                "BUTTON",
                "Sair",
                WS_TABSTOP | BS_PUSHBUTTON as u32,
                (354, 122, 90, 32),
                ID_QUIT,
            );
            ShowWindow(item(hwnd, ID_RETRY), SW_HIDE);
            ShowWindow(hwnd, SW_SHOW);
            start(hwnd);
            refresh(hwnd);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if IsDialogMessageW(hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        std::process::ExitCode::SUCCESS
    }
}
