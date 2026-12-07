//! Interface gráfica multiplataforma do Launcher construída com os widgets padrão do `egui`
//! (`Panel`, `CentralPanel`, `Frame::group`, `Grid`, `ComboBox`, `Slider`, `Checkbox`,
//! `ProgressBar` e `Button`), sem desenho manual no `Painter` e sem `unsafe`.

use std::io::Read as _;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use derust_launcher::config;
use derust_launcher::game_config::{self, GameConfig, Resolution};
use derust_launcher::status::{self, ServerStatus};
use derust_launcher::update::{self, Phase};
use eframe::egui::{
    self, Align, Button, CentralPanel, Color32, ColorImage, ComboBox, CornerRadius, Frame, Grid, Image, Key, Layout,
    Margin, Panel, ProgressBar, RichText, Sides, Slider, Stroke, TextureHandle, TextureOptions, Vec2, ViewportBuilder,
    ViewportCommand, load::SizedTexture,
};
use flate2::read::GzDecoder;

use crate::{Args, Finished, GAME_EXE, Log, describe, do_update, permille, play, relaunch};

const WIN_W: f32 = 580.0;
const WIN_H: f32 = 456.0;
const CREST_SIZE: usize = 128;
const CREST_GZ: &[u8] = include_bytes!("../assets/crest_128.rgba.gz");
const LAUNCH_STAGGER: Duration = Duration::from_millis(450);

const ACCENT_GOLD: Color32 = Color32::from_rgb(206, 160, 72);
const ACCENT_GOLD_DARK: Color32 = Color32::from_rgb(58, 46, 24);
const TEXT_ON_GOLD: Color32 = Color32::from_rgb(20, 14, 4);

#[derive(Clone, Debug)]
enum LaunchProgress {
    Idle,
    Opening { current: u8, total: u8 },
    Done,
    Failed(String),
}

struct Shared {
    text: String,
    detail: String,
    phase: Phase,
    permille: u32,
    /// `None` = atualizando, `Some(true)` = atualizado, `Some(false)` = falhou.
    finished: Option<bool>,
    restart: bool,
    version: Option<String>,
    server_status: ServerStatus,
    probing_status: bool,
}

struct LauncherApp {
    args: Args,
    shared: Arc<Mutex<Shared>>,
    launch_progress: Arc<Mutex<LaunchProgress>>,
    crest_tex: TextureHandle,
    cfg: GameConfig,
    clients: u8,
    cfg_existed_at_boot: bool,
    cfg_synced_after_update: bool,
    cfg_user_modified: bool,
    last_nonzero_sfx: u8,
    last_nonzero_bgm: u8,
    saved_until: Option<Instant>,
    last_status_poll: Instant,
    launch_error: Option<String>,
    restart_handled: bool,
}

fn decode_crest_rgba() -> Vec<u8> {
    let mut out = Vec::with_capacity(CREST_SIZE * CREST_SIZE * 4);
    if GzDecoder::new(CREST_GZ).read_to_end(&mut out).is_ok() && out.len() == CREST_SIZE * CREST_SIZE * 4 {
        out
    } else {
        vec![0u8; CREST_SIZE * CREST_SIZE * 4]
    }
}

fn configure_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.slider_width = 180.0;

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(16, 19, 26);
    visuals.window_fill = Color32::from_rgb(22, 26, 35);
    visuals.faint_bg_color = Color32::from_rgb(22, 26, 35);
    visuals.extreme_bg_color = Color32::from_rgb(11, 13, 18);
    visuals.selection.bg_fill = ACCENT_GOLD_DARK;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_GOLD);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(22, 26, 35);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(40, 47, 64));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(27, 32, 44);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(25, 30, 41);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(46, 55, 75));
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(36, 43, 59);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(36, 43, 59);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_GOLD);
    visuals.widgets.active.bg_fill = ACCENT_GOLD_DARK;
    visuals.widgets.active.weak_bg_fill = ACCENT_GOLD_DARK;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT_GOLD);

    style.visuals = visuals;
    ctx.set_style_of(egui::Theme::Dark, style);
}

fn format_rate(bytes_per_sec: f64) -> String {
    if bytes_per_sec >= 1_048_576.0 {
        format!("{:.1} MB/s", bytes_per_sec / 1_048_576.0)
    } else if bytes_per_sec >= 1024.0 {
        format!("{:.0} KB/s", bytes_per_sec / 1024.0)
    } else {
        String::new()
    }
}

fn clients_label(n: u8) -> String {
    if n == 1 {
        "1 cliente".into()
    } else {
        format!("{n} clientes")
    }
}

fn spawn_update_worker(args: Args, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    {
        let mut s = shared.lock().unwrap();
        s.finished = None;
        s.phase = Phase::Manifest;
        s.permille = 0;
        s.text = "Procurando atualizações...".into();
        s.detail.clear();
    }
    ctx.request_repaint();

    let shared_for_status = Arc::clone(&shared);
    let args_for_status = args.clone();
    std::thread::spawn(move || {
        let mut log = Log::open(&args.dir);
        let mut last_ui = Instant::now() - Duration::from_secs(1);
        let mut rate_anchor = (Instant::now(), 0u64);
        let mut smoothed_rate = 0.0f64;

        let result = do_update(&args, &mut log, &mut |p| {
            let now = Instant::now();
            if p.phase != Phase::Downloading || p.bytes_done < rate_anchor.1 {
                rate_anchor = (now, p.bytes_done);
                smoothed_rate = 0.0;
            } else {
                let dt = now.duration_since(rate_anchor.0).as_secs_f64();
                if dt >= 0.4 {
                    let instant_rate = (p.bytes_done - rate_anchor.1) as f64 / dt;
                    smoothed_rate = if smoothed_rate == 0.0 {
                        instant_rate
                    } else {
                        smoothed_rate * 0.6 + instant_rate * 0.4
                    };
                    rate_anchor = (now, p.bytes_done);
                }
            }

            if last_ui.elapsed() >= Duration::from_millis(50) {
                last_ui = now;
                let pm = permille(p);
                let detail = match p.phase {
                    Phase::Downloading => format_rate(smoothed_rate),
                    Phase::Manifest | Phase::Checking | Phase::Done => String::new(),
                };
                let mut s = shared.lock().unwrap();
                s.phase = p.phase;
                s.text = describe(p);
                s.permille = pm;
                s.detail = detail;
                drop(s);
                ctx.request_repaint();
            }
        });

        let installed = update::installed_version(&args.dir);
        let mut refresh_status = false;
        {
            let mut s = shared.lock().unwrap();
            if let Some(v) = installed {
                s.version = Some(v);
            }
            match result {
                Finished::Ok(msg) => {
                    s.text = msg;
                    s.phase = Phase::Done;
                    s.permille = 1000;
                    s.detail.clear();
                    s.finished = Some(true);
                    refresh_status = true;
                }
                Finished::Restart => {
                    s.restart = true;
                }
                Finished::Failed(e) => {
                    s.text = format!("{e} — tente de novo ou clique em Jogar mesmo assim.");
                    s.detail.clear();
                    s.finished = Some(false);
                }
            }
        }
        ctx.request_repaint();
        if refresh_status {
            spawn_status_probe(args_for_status, shared_for_status, ctx);
        }
    });
}

fn spawn_status_probe(args: Args, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    {
        let mut s = shared.lock().unwrap();
        if s.probing_status {
            return;
        }
        s.probing_status = true;
        s.server_status = ServerStatus::Checking;
    }
    ctx.request_repaint();

    std::thread::spawn(move || {
        let update_url = args.url.clone().or_else(|| config::read_url(&args.dir).ok());
        let st = status::probe(&args.dir, update_url.as_deref());
        {
            let mut s = shared.lock().unwrap();
            s.server_status = st;
            s.probing_status = false;
        }
        ctx.request_repaint();
    });
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Self {
        configure_style(&cc.egui_ctx);

        let rgba = decode_crest_rgba();
        let img = ColorImage::from_rgba_unmultiplied([CREST_SIZE, CREST_SIZE], &rgba);
        let crest_tex = cc.egui_ctx.load_texture("derust-crest", img, TextureOptions::LINEAR);

        let cfg_existed_at_boot = args.dir.join(game_config::FILE).is_file();
        let mut cfg = GameConfig::load(&args.dir);
        let clients = config::read_client_count(&args.dir);
        if clients > 1 && !cfg.windowed {
            cfg.windowed = true;
        }
        let version = update::installed_version(&args.dir);

        let shared = Arc::new(Mutex::new(Shared {
            text: "Procurando atualizações...".into(),
            detail: String::new(),
            phase: Phase::Manifest,
            permille: 0,
            finished: None,
            restart: false,
            version,
            server_status: ServerStatus::Checking,
            probing_status: false,
        }));

        spawn_status_probe(args.clone(), Arc::clone(&shared), cc.egui_ctx.clone());
        spawn_update_worker(args.clone(), Arc::clone(&shared), cc.egui_ctx.clone());

        Self {
            args,
            shared,
            launch_progress: Arc::new(Mutex::new(LaunchProgress::Idle)),
            crest_tex,
            last_nonzero_sfx: if cfg.sound > 0 { cfg.sound } else { 40 },
            last_nonzero_bgm: if cfg.music > 0 { cfg.music } else { 40 },
            cfg,
            clients,
            cfg_existed_at_boot,
            cfg_synced_after_update: false,
            cfg_user_modified: false,
            saved_until: None,
            last_status_poll: Instant::now(),
            launch_error: None,
            restart_handled: false,
        }
    }

    fn persist_config(&mut self) {
        self.cfg_user_modified = true;
        if self.cfg.save(&self.args.dir).is_ok() {
            self.saved_until = Some(Instant::now() + Duration::from_millis(2200));
        }
    }

    fn set_clients(&mut self, next: u8) {
        let clamped = next.clamp(1, config::MAX_CLIENTS);
        if clamped == self.clients {
            return;
        }
        self.clients = clamped;
        let _ = config::write_client_count(&self.args.dir, clamped);
        if clamped > 1 && !self.cfg.windowed {
            self.cfg.windowed = true;
            self.persist_config();
        }
    }

    fn launch_game(&mut self, ctx: &egui::Context) {
        if matches!(*self.launch_progress.lock().unwrap(), LaunchProgress::Opening { .. }) {
            return;
        }
        self.launch_error = None;
        if self.clients > 1 && !self.cfg.windowed {
            self.cfg.windowed = true;
            let _ = self.cfg.save(&self.args.dir);
        } else if self.cfg.needs_repair {
            let _ = self.cfg.save(&self.args.dir);
        }

        let total = self.clients.clamp(1, config::MAX_CLIENTS);
        if total == 1 {
            match play(&self.args.dir) {
                Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
                Err(e) => {
                    self.launch_error = Some(format!("Não consegui abrir o {GAME_EXE}: {e}"));
                }
            }
            return;
        }

        let dir = self.args.dir.clone();
        let prog = Arc::clone(&self.launch_progress);
        *prog.lock().unwrap() = LaunchProgress::Opening { current: 1, total };
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            for idx in 1..=total {
                *prog.lock().unwrap() = LaunchProgress::Opening { current: idx, total };
                ctx_clone.request_repaint();
                if let Err(e) = play(&dir) {
                    *prog.lock().unwrap() =
                        LaunchProgress::Failed(format!("Não consegui abrir o cliente {idx}/{total} ({GAME_EXE}): {e}"));
                    ctx_clone.request_repaint();
                    return;
                }
                if idx < total {
                    std::thread::sleep(LAUNCH_STAGGER);
                }
            }
            *prog.lock().unwrap() = LaunchProgress::Done;
            ctx_clone.request_repaint();
        });
    }

    fn show_header(&mut self, ui: &mut egui::Ui, status: ServerStatus, version: Option<&str>) {
        Sides::new().show(
            ui,
            |ui| {
                ui.add(Image::from_texture(SizedTexture::new(
                    self.crest_tex.id(),
                    Vec2::splat(52.0),
                )));
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.heading(RichText::new("DERUST").size(24.0).strong().color(ACCENT_GOLD));
                    ui.label(RichText::new("With Your Destiny").weak());
                });
            },
            |ui| {
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let (fill, border, text_col) = match status {
                        ServerStatus::Online { .. } => (
                            Color32::from_rgb(18, 42, 31),
                            Color32::from_rgb(42, 114, 76),
                            Color32::from_rgb(172, 245, 212),
                        ),
                        ServerStatus::Offline => (
                            Color32::from_rgb(44, 21, 26),
                            Color32::from_rgb(120, 46, 57),
                            Color32::from_rgb(254, 202, 202),
                        ),
                        ServerStatus::Checking => (
                            Color32::from_rgb(38, 33, 22),
                            Color32::from_rgb(104, 86, 40),
                            Color32::from_rgb(253, 230, 138),
                        ),
                    };
                    let pill_text = RichText::new(format!("• {}", status.label()))
                        .size(12.5)
                        .color(text_col);
                    let resp = ui
                        .add(
                            Button::new(pill_text)
                                .fill(fill)
                                .stroke(Stroke::new(1.0, border))
                                .corner_radius(CornerRadius::same(14)),
                        )
                        .on_hover_text("Clique para verificar o status do servidor agora");
                    if resp.clicked() {
                        self.last_status_poll = Instant::now();
                        spawn_status_probe(self.args.clone(), Arc::clone(&self.shared), ui.ctx().clone());
                    }

                    let ver_str = match version {
                        Some(v) => format!("Versão: {}", status::format_version(v)),
                        None => "Versão: —".into(),
                    };
                    ui.small(RichText::new(ver_str).weak());
                });
            },
        );
    }

    fn show_settings(&mut self, ui: &mut egui::Ui) {
        Frame::group(ui.style())
            .inner_margin(Margin::symmetric(14, 12))
            .corner_radius(CornerRadius::same(8))
            .show(ui, |ui| {
                Sides::new().show(
                    ui,
                    |ui| {
                        ui.strong(RichText::new("Configurações do jogo").color(ACCENT_GOLD));
                    },
                    |ui| {
                        let show_saved = self.saved_until.is_some_and(|t| Instant::now() < t);
                        if show_saved {
                            ui.ctx().request_repaint_after(Duration::from_millis(250));
                            ui.small(RichText::new("Salvo em Config.bin").color(Color32::from_rgb(74, 222, 128)));
                        } else {
                            self.saved_until = None;
                            ui.small(RichText::new(game_config::FILE).weak());
                        }
                    },
                );

                ui.separator();
                ui.add_space(4.0);

                Grid::new("game_config_grid")
                    .num_columns(2)
                    .spacing([24.0, 12.0])
                    .show(ui, |ui| {
                        // 1. Resolução.
                        ui.label("Resolução");
                        let prev_res = self.cfg.resolution;
                        ComboBox::from_id_salt("resolution_combo")
                            .width(170.0)
                            .selected_text(self.cfg.resolution.label())
                            .show_ui(ui, |ui| {
                                for r in Resolution::ALL {
                                    ui.selectable_value(&mut self.cfg.resolution, r, r.label());
                                }
                            });
                        if self.cfg.resolution != prev_res {
                            self.persist_config();
                        }
                        ui.end_row();

                        // 2. Modo de exibição.
                        ui.label("Modo de exibição");
                        ui.horizontal(|ui| {
                            let prev_win = self.cfg.windowed;
                            ui.selectable_value(&mut self.cfg.windowed, true, "Janela");
                            ui.selectable_value(&mut self.cfg.windowed, false, "Tela cheia")
                                .on_hover_text(
                                    "Tela cheia exclusiva abre apenas 1 cliente (múltiplos clientes usam Modo Janela)",
                                );
                            if self.cfg.windowed != prev_win {
                                if !self.cfg.windowed && self.clients > 1 {
                                    self.clients = 1;
                                    let _ = config::write_client_count(&self.args.dir, 1);
                                }
                                self.persist_config();
                            }
                        });
                        ui.end_row();

                        // 3. Efeitos sonoros.
                        ui.label("Efeitos sonoros");
                        ui.horizontal(|ui| {
                            let mut enabled = self.cfg.sound > 0;
                            if ui.checkbox(&mut enabled, "").changed() {
                                if enabled {
                                    self.cfg.sound = self.last_nonzero_sfx.max(10);
                                } else {
                                    if self.cfg.sound > 0 {
                                        self.last_nonzero_sfx = self.cfg.sound;
                                    }
                                    self.cfg.sound = 0;
                                }
                                self.persist_config();
                            }
                            let mut sfx = self.cfg.sound;
                            let resp = ui.add(Slider::new(&mut sfx, 0..=100).suffix("%").trailing_fill(true));
                            if resp.changed() {
                                self.cfg.sound = sfx;
                                if sfx > 0 {
                                    self.last_nonzero_sfx = sfx;
                                }
                            }
                            if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                                self.persist_config();
                            }
                        });
                        ui.end_row();

                        // 4. Música (BGM).
                        ui.label("Música (BGM)");
                        ui.horizontal(|ui| {
                            let mut enabled = self.cfg.music > 0;
                            if ui.checkbox(&mut enabled, "").changed() {
                                if enabled {
                                    self.cfg.music = self.last_nonzero_bgm.max(10);
                                } else {
                                    if self.cfg.music > 0 {
                                        self.last_nonzero_bgm = self.cfg.music;
                                    }
                                    self.cfg.music = 0;
                                }
                                self.persist_config();
                            }
                            let mut bgm = self.cfg.music;
                            let resp = ui.add(Slider::new(&mut bgm, 0..=100).suffix("%").trailing_fill(true));
                            if resp.changed() {
                                self.cfg.music = bgm;
                                if bgm > 0 {
                                    self.last_nonzero_bgm = bgm;
                                }
                            }
                            if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                                self.persist_config();
                            }
                        });
                        ui.end_row();
                    });
            });
    }

    fn show_footer(
        &mut self,
        ui: &mut egui::Ui,
        text: &str,
        detail: &str,
        phase: Phase,
        pm: u32,
        finished: Option<bool>,
    ) {
        let is_err = finished == Some(false);
        let opening = match &*self.launch_progress.lock().unwrap() {
            LaunchProgress::Opening { current, total } => Some((*current, *total)),
            _ => None,
        };

        Sides::new().shrink_left().show(
            ui,
            |ui| {
                let msg = self.launch_error.as_deref().unwrap_or(text);
                let col = if is_err || self.launch_error.is_some() {
                    Color32::from_rgb(244, 135, 113)
                } else {
                    ui.visuals().text_color()
                };
                ui.add(egui::Label::new(RichText::new(msg).color(col)).wrap());
            },
            |ui| {
                if !detail.is_empty() {
                    ui.small(RichText::new(detail).strong().color(ACCENT_GOLD));
                }
            },
        );

        let progress = if is_err {
            1.0
        } else if finished.is_none() && phase == Phase::Manifest && pm == 0 {
            0.0
        } else {
            (pm.min(1000) as f32) / 1000.0
        };
        let mut bar = ProgressBar::new(progress)
            .desired_height(18.0)
            .animate(finished.is_none());
        if is_err {
            bar = bar.fill(Color32::from_rgb(150, 48, 48)).text("Falha na atualização");
        } else if !(finished.is_none() && phase == Phase::Manifest && pm == 0) {
            bar = bar.fill(Color32::from_rgb(148, 108, 34)).show_percentage();
        }
        ui.add(bar);

        ui.add_space(4.0);

        let mut clicked_recheck = false;
        let mut clicked_play = false;
        let mut chosen = self.clients;
        let current_clients = self.clients;

        Sides::new().height(34.0).show(
            ui,
            |ui| {
                if let Some(ok) = finished {
                    let sec_label = if !ok { "Tentar de novo" } else { "Verificar arquivos" };
                    if ui
                        .add_enabled(
                            opening.is_none(),
                            Button::new(sec_label).min_size(Vec2::new(132.0, 34.0)),
                        )
                        .clicked()
                    {
                        clicked_recheck = true;
                    }
                }
            },
            |ui| {
                let play_enabled = finished.is_some() && opening.is_none();
                let play_label = match opening {
                    Some((cur, tot)) => format!("Abrindo {cur}/{tot}..."),
                    None if finished.is_none() => "Atualizando...".into(),
                    None if current_clients > 1 => format!("JOGAR ({current_clients}×)"),
                    None => "JOGAR".into(),
                };
                let mut play_btn = Button::new(RichText::new(play_label).strong().size(14.5).color(if play_enabled {
                    TEXT_ON_GOLD
                } else {
                    Color32::from_rgb(140, 148, 165)
                }))
                .min_size(Vec2::new(142.0, 34.0));
                if play_enabled {
                    play_btn = play_btn.fill(ACCENT_GOLD);
                }
                if ui.add_enabled(play_enabled, play_btn).clicked() {
                    clicked_play = true;
                }

                ui.add_enabled_ui(opening.is_none(), |ui| {
                    ComboBox::from_id_salt("clients_combo")
                        .width(108.0)
                        .selected_text(clients_label(chosen))
                        .show_ui(ui, |ui| {
                            for n in 1..=config::MAX_CLIENTS {
                                ui.selectable_value(&mut chosen, n, clients_label(n));
                            }
                        })
                        .response
                        .on_hover_text("Quantidade de clientes a abrir (até 5 por IP; 2 ou mais usa Modo Janela)");
                });

                if ui.add(Button::new("Sair").min_size(Vec2::new(72.0, 34.0))).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            },
        );

        if chosen != self.clients {
            self.set_clients(chosen);
        }
        if clicked_recheck {
            self.launch_error = None;
            spawn_status_probe(self.args.clone(), Arc::clone(&self.shared), ui.ctx().clone());
            spawn_update_worker(self.args.clone(), Arc::clone(&self.shared), ui.ctx().clone());
        }
        if clicked_play {
            self.launch_game(ui.ctx());
        }
    }
}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        {
            let mut lp = self.launch_progress.lock().unwrap();
            match &*lp {
                LaunchProgress::Done => {
                    *lp = LaunchProgress::Idle;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                LaunchProgress::Failed(err) => {
                    self.launch_error = Some(err.clone());
                    *lp = LaunchProgress::Idle;
                }
                LaunchProgress::Idle | LaunchProgress::Opening { .. } => {}
            }
        }

        if self.last_status_poll.elapsed() >= Duration::from_secs(45) {
            self.last_status_poll = Instant::now();
            spawn_status_probe(self.args.clone(), Arc::clone(&self.shared), ctx.clone());
        }

        let (text, detail, phase, pm, finished, restart, version, server_status) = {
            let s = self.shared.lock().unwrap();
            (
                s.text.clone(),
                s.detail.clone(),
                s.phase,
                s.permille,
                s.finished,
                s.restart,
                s.version.clone(),
                s.server_status,
            )
        };

        if restart && !self.restart_handled {
            self.restart_handled = true;
            match relaunch(&self.args) {
                Ok(_) => {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                Err(e) => {
                    self.launch_error = Some(format!(
                        "O launcher foi atualizado, mas não consegui reabri-lo ({e}). Abra o Launcher.exe novamente."
                    ));
                }
            }
        }

        if finished.is_some()
            && !self.cfg_existed_at_boot
            && !self.cfg_synced_after_update
            && !self.cfg_user_modified
            && self.args.dir.join(game_config::FILE).is_file()
        {
            self.cfg = GameConfig::load(&self.args.dir);
            if self.clients > 1 && !self.cfg.windowed {
                self.cfg.windowed = true;
            }
            if self.cfg.sound > 0 {
                self.last_nonzero_sfx = self.cfg.sound;
            }
            if self.cfg.music > 0 {
                self.last_nonzero_bgm = self.cfg.music;
            }
            self.cfg_synced_after_update = true;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if finished.is_some() && ctx.input(|i| i.key_pressed(Key::Enter)) {
            self.launch_game(&ctx);
            return;
        }
        if finished.is_some() && ctx.input(|i| i.key_pressed(Key::F5)) {
            self.launch_error = None;
            self.last_status_poll = Instant::now();
            spawn_status_probe(self.args.clone(), Arc::clone(&self.shared), ctx.clone());
            spawn_update_worker(self.args.clone(), Arc::clone(&self.shared), ctx.clone());
        }

        Panel::top("launcher_header")
            .resizable(false)
            .frame(Frame::side_top_panel(ui.style()).inner_margin(Margin::symmetric(16, 12)))
            .show(ui, |ui| {
                self.show_header(ui, server_status, version.as_deref());
            });

        Panel::bottom("launcher_footer")
            .resizable(false)
            .frame(Frame::side_top_panel(ui.style()).inner_margin(Margin::symmetric(16, 12)))
            .show(ui, |ui| {
                self.show_footer(ui, &text, &detail, phase, pm, finished);
            });

        CentralPanel::default()
            .frame(Frame::central_panel(ui.style()).inner_margin(Margin::symmetric(16, 12)))
            .show(ui, |ui| {
                self.show_settings(ui);
            });
    }
}

pub fn run(args: Args, mut log: Log) -> ExitCode {
    log.line("launcher aberto");
    let rgba = decode_crest_rgba();
    let icon = egui::IconData {
        rgba,
        width: CREST_SIZE as u32,
        height: CREST_SIZE as u32,
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Derust - Launcher")
            .with_inner_size([WIN_W, WIN_H])
            .with_min_inner_size([WIN_W, WIN_H])
            .with_max_inner_size([WIN_W, WIN_H])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(icon)),
        ..eframe::NativeOptions::default()
    };

    match eframe::run_native(
        "Derust - Launcher",
        options,
        Box::new(move |cc| Ok(Box::new(LauncherApp::new(cc, args)))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let msg = format!("falha ao abrir a janela do launcher: {e}");
            log.line(&msg);
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
    }
}
