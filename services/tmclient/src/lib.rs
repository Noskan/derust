//! 100% Safe Rust standalone WYD 7662 / Global client engine (**Phase 3 — Waves 15–19**).
//!
//! Unifies `AssetVfs`, `ClientBootstrapData`, non-blocking TCP `NetPump`, `ClientClock` &
//! `InputBridge`, zero-C-dependency WAV/BGM `AudioEngine`, `wgpu 30` 2D, 3D & VFX rendering
//! (`GpuContext`, `Pipeline2D`, `TerrainPipeline`, `StaticMsaPipeline`, `SkinnedMshPipeline`,
//! `VfxBillboardPipeline`, `EguiWgpuPass`, `GpuTextureCache`, `Cp1252FontAtlas`, `DrawBatcher2D`),
//! `.rc.bin` `WidgetArena`, `SelectServerScene` -> `SelectCharScene` (`CharSelectPreview3D`) ->
//! `ScenePhase::EnterField` (`FieldScene3D` + `FieldGameplayUi` + `VfxSceneManager`), and
//! `winit 0.30` / `--headless` runtime execution.

#![forbid(unsafe_code)]

use std::{io, path::PathBuf, sync::Mutex};
use tmclient_assets::tex_list_soa::{TEXTURE_LIST_RECORD_SIZE, TextureTableSoA};
use tmclient_assets::{tex_policy::TextureCategory, tex_set_atlas::UiTextureAtlas};
use tmclient_common::app_config::MAX_ACTIVE_GROUPS;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

pub mod app;
pub mod app_winit;
pub mod audio;
pub mod bootstrap;
pub mod bridge_2d;
pub mod camera;
pub mod clock_input;
pub mod entities_render;
pub mod gpu;
pub mod hud;
pub mod net_pump;
pub mod scenes;
pub mod skin_render;
pub mod ui_render;
pub mod vfs;
pub mod vfx_render;
pub mod widgets;
pub mod world_render;

pub use app::{AUDIO_SAMPLES_PER_TICK, TmClientEngine, WinitClientApp};
pub use bridge_2d::{
    ActiveSceneState, BatchRenderCtx, DEFAULT_UI_CLICK_SFX_ID, SceneBridge2D, SceneStepEnv,
    translate_primitives_to_batcher,
};

const FALLBACK_UI_ATLAS_TXT: &str = "[Btn]\nSetIndex: 37\nItemCount: 5\n1,0,0,72,24,0,0\n1,0,24,72,24,0,0\n\
1,0,48,72,24,0,0\n1,0,72,72,24,0,0\n1,0,96,72,24,0,0\n[Flag]\nSetIndex: 65\nItemCount: 1\n2,0,0,40,64,0,0\n\
[Crown]\nSetIndex: 151\nItemCount: 1\n3,16,16,16,16,0,0\n[Srv]\nSetIndex: 467\nItemCount: 1\n4,0,0,296,260,0,0\n\
[Login]\nSetIndex: 499\nItemCount: 1\n5,0,0,256,172,0,0\n";

/// Launch parameters controlling [`TmClientEngine`] startup in windowed or `--headless` CLI mode.
#[derive(Debug, Clone)]
pub struct ClientLaunchOptions {
    pub base_dir: PathBuf,
    pub overlay_dir: Option<PathBuf>,
    pub headless: bool,
    pub headless_ticks: u32,
    pub connect_addr: Option<String>,
}

impl Default for ClientLaunchOptions {
    fn default() -> Self {
        Self {
            base_dir: PathBuf::from("data/global"),
            overlay_dir: None,
            headless: false,
            headless_ticks: 1,
            connect_addr: None,
        }
    }
}

/// Summary telemetry produced by [`TmClientEngine::run_headless_ticks`].
#[derive(Debug, Clone)]
pub struct HeadlessRunReport {
    pub ticks_executed: u32,
    pub indexed_files: usize,
    pub final_phase: scenes::ScenePhase,
    pub last_draw_primitives: usize,
    pub last_batched_vertices: usize,
    pub last_draw_commands: usize,
    pub offscreen_gpu_rendered: bool,
    pub bgm_playing: bool,
}

/// Top-level startup and runtime errors returned by [`TmClientEngine`] and [`WinitClientApp`].
#[derive(Debug, thiserror::Error)]
pub enum ClientAppError {
    #[error("client I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("client GPU error: {0}")]
    Gpu(#[from] gpu::GpuError),
    #[error("windowing error: {0}")]
    Window(String),
}

pub(crate) fn wire_audio_and_ui_tables(
    vfs: &vfs::AssetVfs,
    audio: &mut audio::AudioEngine,
    cache: &mut gpu::GpuTextureCache,
) {
    let vc = vfs.clone();
    audio.bgm_mut().set_asset_loader(Box::new(move |rel| vc.read(rel)));
    if let Some(b) = ["Music.txt", "MusicConfig.txt"]
        .into_iter()
        .find_map(|p| vfs.read(p).ok())
    {
        let _ = audio.bgm_mut().load_music_txt(&String::from_utf8_lossy(&b));
    }
    // `NewApp.cpp:525-526` (`D7-18`): bind dynamic `.bon`-decrypted event BGM slots 13 & 14.
    for (slot, origin) in [(13_usize, "Mesh\\ed.dat"), (14_usize, "Mesh\\tn.dat")] {
        let custom = audio.bgm().track_table().custom_paths[slot].clone();
        let eff_custom = if custom.is_empty() { origin } else { custom.as_str() };
        let _ = audio.bgm_mut().set_track_slot(slot, origin, eff_custom);
    }
    if let Some(b) = ["sound/soundlist.txt", "SoundList.txt"]
        .into_iter()
        .find_map(|p| vfs.read(p).ok())
    {
        let _ = audio.sfx_mut().load_sound_list(&String::from_utf8_lossy(&b));
        let _ = audio.sfx_mut().preload_all_with(|rel| vfs.read(rel));
    }
    let txt = vfs
        .read("UI/UITextureSetList.txt")
        .ok()
        .and_then(|b| String::from_utf8(b).ok());
    cache.set_ui_atlas(UiTextureAtlas::parse_text(
        txt.as_deref().unwrap_or(FALLBACK_UI_ATLAS_TXT),
    ));
    let tables: [(TextureCategory, &[&str]); 4] = [
        (TextureCategory::Ui, &["UI/UITextureListN.bin", "UI/UITextureList.bin"]),
        (
            TextureCategory::Effect,
            &["Effect/EffectTextureList.bin", "EffectTextureList.bin"],
        ),
        (
            TextureCategory::Model,
            &[
                "mesh/MeshTextureList.bin",
                "Mesh/MeshTextureList.bin",
                "Effect/MeshTextureList.bin",
            ],
        ),
        (
            TextureCategory::Env,
            &["Env/EnvTextureList3.bin", "Env/EnvTextureList.bin"],
        ),
    ];
    for (cat, paths) in tables {
        for p in paths {
            if let Ok(raw) = vfs.read(p) {
                let n = (raw.len() / TEXTURE_LIST_RECORD_SIZE).max(1);
                cache.set_table(cat, TextureTableSoA::from_global_bytes(&raw, n));
                break;
            }
        }
    }
}

pub(crate) fn load_ui_strings(vfs: &vfs::AssetVfs) -> Option<Vec<[u8; 64]>> {
    let raw = ["UI/UIString.txt", "UIString.txt"]
        .into_iter()
        .find_map(|p| vfs.read(p).ok())?;
    let mut table = vec![[0_u8; 64]; 512];
    let _ = tmclient_common::basedef_loaders::parse_ui_string_stream(&raw, &mut table);
    Some(table)
}

pub(crate) fn load_scene_strdef(vfs: &vfs::AssetVfs) -> scenes::StrDefTable {
    [
        "UI/strdef.bin",
        "strdef.bin",
        "Lang/PT/strdef.bin",
        "Lang/EN/strdef.bin",
    ]
    .into_iter()
    .find_map(|p| {
        vfs.read(p)
            .ok()
            .and_then(|b| scenes::StrDefTable::from_strdef_bytes(&b))
    })
    .unwrap_or_default()
}

pub(crate) fn build_channel_ip_grid(boot: &bootstrap::ClientBootstrapData) -> [[bool; 10]; MAX_ACTIVE_GROUPS] {
    let mut has_ip = [[false; 10]; MAX_ACTIVE_GROUPS];
    for (g, row) in has_ip.iter_mut().enumerate() {
        if boot.has_server_list {
            for (c, slot) in row.iter_mut().enumerate() {
                *slot = boot.server_list.channel_ip(g, c + 1).is_some();
            }
        } else {
            row[..(boot.sn_table.server_counts[g].clamp(0, 10) as usize)].fill(true);
        }
    }
    if !boot.has_server_list && !has_ip.iter().flatten().any(|&b| b) {
        has_ip[0][0] = true;
    }
    has_ip
}

/// Lazily uploads a categorized texture slot (`Ui`, `Effect`, `Model`, or `Env`) from `vfs` into `cache`.
pub(crate) fn try_upload_vfs_categorized_tex(
    cache: &mut gpu::GpuTextureCache,
    vfs: Option<&vfs::AssetVfs>,
    gpu: gpu::textures::GpuUploadCtx<'_>,
    cat: TextureCategory,
    idx: usize,
    now_ms: u32,
) -> Option<gpu::TextureHandle> {
    let h = gpu::TextureHandle::from_category(cat, idx as u32);
    if cache.get(h).is_some() {
        cache.touch(h, now_ms);
        return Some(h);
    }
    if cache.has_upload_failed(cat, idx) {
        return None;
    }
    let v = vfs?;
    let name = core::str::from_utf8(cache.table(cat).name_bytes(idx)).ok()?;
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    if stem.is_empty() {
        return None;
    }
    let prefer_wyt = name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("wyt"));
    let stem = stem.to_owned();
    let order = if prefer_wyt {
        [(format!("{stem}.wyt"), false), (format!("{stem}.wys"), true)]
    } else {
        [(format!("{stem}.wys"), true), (format!("{stem}.wyt"), false)]
    };
    let mut last_err = None;
    for (cand, wys) in order {
        if let Ok(b) = v.read(&cand) {
            match cache.upload_categorized_bytes(gpu, cat, idx, &b, wys, now_ms, 60_000) {
                Ok(_) => return Some(h),
                Err(e) => last_err = Some(format!("decode({cand}): {e}")),
            }
        }
    }
    cache.record_upload_failure(
        cat,
        idx,
        last_err.unwrap_or_else(|| format!("missing({stem}.wys/.wyt)")),
    );
    None
}

pub(crate) fn try_upload_vfs_ui_tex(
    cache: &mut gpu::GpuTextureCache,
    vfs: Option<&vfs::AssetVfs>,
    gpu: gpu::textures::GpuUploadCtx<'_>,
    idx: usize,
    now_ms: u32,
) {
    let _ = try_upload_vfs_categorized_tex(cache, vfs, gpu, TextureCategory::Ui, idx, now_ms);
}

static FALLBACK_CLIPBOARD: Mutex<String> = Mutex::new(String::new());
static OS_CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

/// Copies CP1252 text to the OS clipboard (via persistent `arboard::Clipboard`), falling back
/// to an in-process buffer when headless or running without an X11/Wayland clipboard daemon (`D1-09`).
pub fn write_clipboard_cp1252(bytes: &[u8]) {
    let text = bootstrap::cp1252_to_string(bytes);
    if let Ok(mut guard) = FALLBACK_CLIPBOARD.lock() {
        *guard = text.clone();
    }
    if let Ok(mut slot) = OS_CLIPBOARD.lock() {
        if slot.is_none() {
            *slot = arboard::Clipboard::new().ok();
        }
        if let Some(cb) = slot.as_mut() {
            let _ = cb.set_text(text);
        }
    }
}

/// Reads text from the OS clipboard (via persistent `arboard::Clipboard`), falling back to the
/// in-process buffer, and encodes printable characters as Windows-1252 (`D1-09`).
#[must_use]
pub fn read_clipboard_cp1252() -> Vec<u8> {
    let os_text = OS_CLIPBOARD.lock().ok().and_then(|mut slot| {
        if slot.is_none() {
            *slot = arboard::Clipboard::new().ok();
        }
        slot.as_mut()?.get_text().ok().filter(|s| !s.is_empty())
    });
    let text = os_text
        .or_else(|| FALLBACK_CLIPBOARD.lock().ok().map(|g| g.clone()))
        .unwrap_or_default();
    text.chars()
        .filter_map(clock_input::unicode_to_printable_cp1252)
        .collect()
}

pub(crate) fn pump_widget_arena(
    arena: &mut widgets::WidgetArena,
    snap: &clock_input::UiInputSnapshot,
    now_ms: u32,
    audio: &mut audio::AudioEngine,
) -> Vec<widgets::WidgetEvent> {
    let (cx, cy, mut out) = (snap.cursor_x as f32, snap.cursor_y as f32, Vec::new());
    arena.set_caret_blink(now_ms);
    arena.on_mouse_move(cx, cy);
    if snap.left_just_pressed
        && let Some(ev) = arena.on_mouse_down(cx, cy)
    {
        play_ui_click_sfx(arena, ev, now_ms, audio);
        out.push(ev);
    }
    if snap.left_just_released
        && let Some(ev) = arena.on_mouse_up(cx, cy)
    {
        play_ui_click_sfx(arena, ev, now_ms, audio);
        out.push(ev);
    }
    for &vk in &snap.keys_pressed {
        if snap.ctrl && vk == b'C' {
            if let Some(bytes) = arena.focused_copy_bytes() {
                write_clipboard_cp1252(&bytes);
            }
            continue;
        }
        if snap.ctrl && vk == b'V' {
            let bytes = read_clipboard_cp1252();
            let _ = arena.paste_into_focused(&bytes);
            continue;
        }
        if matches!(vk, 0x23 | 0x24 | 0x25 | 0x27 | 0x2E) {
            let _ = arena.on_nav_key(vk);
        }
    }
    for &b in snap
        .typed_cp1252
        .iter()
        .chain(snap.keys_pressed.iter().filter(|&&k| matches!(k, 8 | 9 | 13)))
    {
        if let Some(ev) = arena.on_char_cp1252(b) {
            out.push(ev);
        }
    }
    out
}

fn play_ui_click_sfx(
    arena: &widgets::WidgetArena,
    ev: widgets::WidgetEvent,
    now_ms: u32,
    audio: &mut audio::AudioEngine,
) {
    let widgets::WidgetEvent::ButtonClicked(id) = ev else {
        return;
    };
    let sid = match arena.get(id).map(|n| &n.payload) {
        Some(widgets::ControlPayload::Button { sound_id, .. }) => *sound_id,
        _ => 0,
    };
    let c0 = DEFAULT_UI_CLICK_SFX_ID;
    if sid >= 0 {
        let (p, fb) = if sid <= 1 { (c0, 0) } else { (sid as usize, c0) };
        if audio.play_sfx(p, 0.0, 0, u64::from(now_ms)).is_none() && sid != 1 {
            let _ = audio.play_sfx(fb, 0.0, 0, u64::from(now_ms));
        }
    }
}

/// Maps a `winit` logical [`Key`] + [`PhysicalKey`] to its exact Win32 virtual-key code
/// without ASCII punctuation/arrow/UTF-8 collisions (`D1-08`).
#[must_use]
pub fn map_winit_key_event_to_vk(key: &Key, physical: PhysicalKey) -> Option<u32> {
    if let PhysicalKey::Code(code) = physical {
        let numpad = match code {
            KeyCode::Numpad0 => Some(0x60),
            KeyCode::Numpad1 => Some(0x61),
            KeyCode::Numpad2 => Some(0x62),
            KeyCode::Numpad3 => Some(0x63),
            KeyCode::Numpad4 => Some(0x64),
            KeyCode::Numpad5 => Some(0x65),
            KeyCode::Numpad6 => Some(0x66),
            KeyCode::Numpad7 => Some(0x67),
            KeyCode::Numpad8 => Some(0x68),
            KeyCode::Numpad9 => Some(0x69),
            _ => None,
        };
        if numpad.is_some() {
            return numpad;
        }
    }
    map_winit_key_to_vk(key)
}

/// Maps a `winit` logical [`Key`] to its exact Win32 virtual-key code (`0x08..=0xDE`),
/// eliminating `.`/`VK_DELETE` (`0x2E`), `-`/`VK_INSERT` (`0x2D`), `% & ' (` arrow, and UTF-8 `0xC3` collisions.
#[must_use]
pub fn map_winit_key_to_vk(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::Backspace) => Some(0x08),
        Key::Named(NamedKey::Tab) => Some(0x09),
        Key::Named(NamedKey::Enter) => Some(0x0D),
        Key::Named(NamedKey::Shift) => Some(clock_input::VK_SHIFT),
        Key::Named(NamedKey::Control) => Some(clock_input::VK_CONTROL),
        Key::Named(NamedKey::Alt) => Some(clock_input::VK_ALT),
        Key::Named(NamedKey::Escape) => Some(0x1B),
        Key::Named(NamedKey::Space) => Some(0x20),
        Key::Named(NamedKey::PageUp) => Some(0x21),
        Key::Named(NamedKey::PageDown) => Some(0x22),
        Key::Named(NamedKey::End) => Some(0x23),
        Key::Named(NamedKey::Home) => Some(0x24),
        Key::Named(NamedKey::ArrowLeft) => Some(0x25),
        Key::Named(NamedKey::ArrowUp) => Some(0x26),
        Key::Named(NamedKey::ArrowRight) => Some(0x27),
        Key::Named(NamedKey::ArrowDown) => Some(0x28),
        Key::Named(NamedKey::Insert) => Some(0x2D),
        Key::Named(NamedKey::Delete) => Some(0x2E),
        Key::Named(NamedKey::F1) => Some(0x70),
        Key::Named(NamedKey::F2) => Some(0x71),
        Key::Named(NamedKey::F3) => Some(0x72),
        Key::Named(NamedKey::F4) => Some(0x73),
        Key::Named(NamedKey::F5) => Some(0x74),
        Key::Named(NamedKey::F6) => Some(0x75),
        Key::Named(NamedKey::F7) => Some(0x76),
        Key::Named(NamedKey::F8) => Some(0x77),
        Key::Named(NamedKey::F9) => Some(0x78),
        Key::Named(NamedKey::F10) => Some(0x79),
        Key::Named(NamedKey::F11) => Some(0x7A),
        Key::Named(NamedKey::F12) => Some(0x7B),
        Key::Character(s) => {
            let mut chars = s.chars();
            let ch = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            match ch {
                'a'..='z' | 'A'..='Z' => Some(u32::from((ch as u8).to_ascii_uppercase())),
                '0'..='9' => Some(u32::from(ch as u8)),
                ';' | ':' => Some(0xBA),
                '=' | '+' => Some(0xBB),
                ',' | '<' => Some(0xBC),
                '-' | '_' => Some(0xBD),
                '.' | '>' => Some(0xBE),
                '/' | '?' => Some(0xBF),
                '`' | '~' => Some(0xC0),
                '[' | '{' => Some(0xDB),
                '\\' | '|' => Some(0xDC),
                ']' | '}' => Some(0xDD),
                '\'' | '"' => Some(0xDE),
                _ => None,
            }
        }
        _ => None,
    }
}
