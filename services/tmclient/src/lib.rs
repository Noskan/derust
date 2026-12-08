//! 100% Safe Rust standalone WYD 7662 / Global client engine (**Phase 3 — Waves 15 & 16**).
//!
//! Unifies `AssetVfs`, `ClientBootstrapData`, non-blocking TCP `NetPump`, `ClientClock` &
//! `InputBridge`, zero-C-dependency WAV/BGM `AudioEngine`, `wgpu 30` 2D rendering (`GpuContext`,
//! `Pipeline2D`, `GpuTextureCache`, `Cp1252FontAtlas`, `DrawBatcher2D`), `.rc.bin` `WidgetArena`,
//! `SelectServerScene` -> `SelectCharScene` -> `ScenePhase::EnterField`, `SceneBridge2D`, and
//! `winit 0.30` / `--headless` runtime execution.

#![forbid(unsafe_code)]

use std::{io, path::PathBuf};
use tmclient_assets::tex_list_soa::{TEXTURE_LIST_RECORD_SIZE, TextureTableSoA};
use tmclient_assets::{tex_policy::TextureCategory, tex_set_atlas::UiTextureAtlas};
use tmclient_common::app_config::MAX_ACTIVE_GROUPS;
use winit::keyboard::{Key, NamedKey};

pub mod app;
pub mod audio;
pub mod bootstrap;
pub mod bridge_2d;
pub mod clock_input;
pub mod gpu;
pub mod net_pump;
pub mod scenes;
pub mod ui_render;
pub mod vfs;
pub mod widgets;

pub use app::{AUDIO_SAMPLES_PER_TICK, TmClientEngine, WinitClientApp};
pub use bridge_2d::{
    ActiveSceneState, BatchRenderCtx, DEFAULT_UI_CLICK_SFX_ID, SceneBridge2D, translate_primitives_to_batcher,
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
    for p in ["UI/UITextureListN.bin", "UI/UITextureList.bin"] {
        if let Ok(raw) = vfs.read(p) {
            let n = (raw.len() / TEXTURE_LIST_RECORD_SIZE).max(1);
            cache.set_table(TextureCategory::Ui, TextureTableSoA::from_global_bytes(&raw, n));
            break;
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

pub(crate) fn try_upload_vfs_ui_tex(
    cache: &mut gpu::GpuTextureCache,
    vfs: Option<&vfs::AssetVfs>,
    gpu: gpu::textures::GpuUploadCtx<'_>,
    idx: usize,
    now_ms: u32,
) {
    let Some(v) = vfs else { return };
    let Ok(name) = core::str::from_utf8(cache.table(TextureCategory::Ui).name_bytes(idx)) else {
        return;
    };
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    for (cand, wys) in [(format!("{stem}.wys"), true), (format!("{stem}.wyt"), false)] {
        if !stem.is_empty()
            && let Ok(b) = v.read(&cand)
        {
            let _ = cache.upload_categorized_bytes(gpu, TextureCategory::Ui, idx, &b, wys, now_ms, 60_000);
            return;
        }
    }
}

pub(crate) fn map_winit_key_to_vk(key: &Key) -> Option<u32> {
    match key {
        Key::Named(NamedKey::Backspace) => Some(0x08),
        Key::Named(NamedKey::Tab) => Some(0x09),
        Key::Named(NamedKey::Enter) => Some(0x0D),
        Key::Named(NamedKey::Shift) => Some(clock_input::VK_SHIFT),
        Key::Named(NamedKey::Control) => Some(clock_input::VK_CONTROL),
        Key::Named(NamedKey::Alt) => Some(clock_input::VK_ALT),
        Key::Named(NamedKey::Escape) => Some(0x1B),
        Key::Named(NamedKey::Space) => Some(0x20),
        Key::Character(s) => s.bytes().next().map(|b| u32::from(b.to_ascii_uppercase())),
        _ => None,
    }
}
