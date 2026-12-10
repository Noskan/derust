//! Unified pure-Rust 3D Gameplay Field Scene (`FieldScene3D`) integrating `Camera3D`,
//! `TerrainChunkManager`, `MsaMeshCache`, `FieldWorldObjects`, `SkyAndWeather3D`,
//! `SkeletonAnimCache`, `HumanVisualAssembler`, `FieldActorsArena`, `FieldEnvironmentEntities`,
//! `FieldGameplayUi` (`HUD`, `Grids`, `Tooltips`, `QolEguiHub`, `FieldCombatController`), and
//! `VfxSceneManager` (**Phase 3 — Waves 17, 18 & 19 Integration**).

#![forbid(unsafe_code)]

use std::fmt;
use tmclient_common::{item_soa::ItemTableSoA, tables::DEFAULT_GUILD_ZONES, types::HeightGridInfo, world::get_village};
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_net::header::PacketHeader;
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};
use tmclient_world::{ATTR_MAP_BYTES, ChecksumMatrix};

use super::EnteredFieldState;
use crate::world_render::ensure_skeleton_slot;
use crate::{
    audio::AudioEngine,
    bootstrap::ClientBootstrapData,
    camera::Camera3D,
    entities_render::{ActorFrameStepReport, ActorId, FieldActorsArena, FieldEnvironmentEntities, FieldPacketCtx},
    gpu::{GpuTextureCache, textures::GpuUploadCtx},
    hud::FieldGameplayUi,
    skin_render::{HumanVisualAssembler, SkeletonAnimCache},
    vfs::AssetVfs,
    vfx_render::{VfxFrameOutput, VfxSceneManager},
    world_render::{
        FieldSceneStepOutput, FieldWorldObjects, MsaMeshCache, SkyAndWeather3D, TerrainChunkManager, TerrainFrameMesh,
        WeatherBatches3D,
    },
};

/// Server-to-client weather transition opcode (`MSG_Weather = 0x018B`).
pub const OPCODE_WEATHER: u16 = 0x018B;

/// Loads `AniSound4.txt` from `vfs` (`AniSound4.txt` or `Mesh/AniSound4.txt`), falling back to empty defaults.
#[must_use]
pub fn load_ani_sound_table(vfs: &AssetVfs) -> AniSoundTable {
    ["AniSound4.txt", "Mesh/AniSound4.txt", "mesh/AniSound4.txt"]
        .into_iter()
        .find_map(|p| vfs.read(p).ok())
        .and_then(|b| AniSoundTable::parse_bytes(&b).ok())
        .map_or_else(AniSoundTable::default, |(t, _)| t)
}

/// Resolves `(bgm_track_index, in_town)` for `(wx, wz)` matching `TMFieldScene_FrameMove.cpp:785-1056`.
#[must_use]
pub fn resolve_field_bgm_track(wx: i32, wz: i32, dungeon_zone: i32, castle_war: bool) -> (i32, bool) {
    let (village, in_castle) = (
        get_village(&DEFAULT_GUILD_ZONES, wx, wz),
        (1024..=1152).contains(&wx) && (1664..=1792).contains(&wz),
    );
    let in_town = village < 5 || in_castle;
    if castle_war {
        return (10, in_town);
    }
    if in_town {
        let city = if village == 2 { 0 } else { village.clamp(0, 3) };
        return (if in_castle || village == 4 { 8 } else { 2 * city + 1 }, true);
    }
    let (cx, cy) = (wx >> 7, wz >> 7);
    if cy < 25 {
        if (1665..1792).contains(&wx) && (1537..1920).contains(&wz) {
            return (6, false);
        }
        if dungeon_zone == 3 || ((27..31).contains(&cx) && (21..25).contains(&cy)) {
            return (9, false);
        }
        if dungeon_zone == 4 {
            return (5, false);
        }
        let m = i32::from((2048..2560).contains(&wx) && (1792..2304).contains(&wz));
        return (if m == 1 { 2 } else { 4 }, false);
    }
    let trk = match (cx, cy) {
        (9..=15, 26..) => 7,
        (18, 30) => 12,
        (17..=19, 30..) => 11,
        (31, 31) => 6,
        _ => 5,
    };
    (trk, false)
}

#[inline]
pub(crate) fn sample_h(t: &TerrainChunkManager, x: f32, z: f32) -> f32 {
    let h = t.sample_height(x, z);
    if h > -9999.0 { h } else { 0.0 }
}

/// Live 3D field gameplay scene uniting terrain, `.msa` world objects, sky/weather, skeletal actors,
/// `TMShade` terrain shadows, ground drops, ambient fauna, ray-picking, and 2D HUD overlays.
pub struct FieldScene3D {
    pub entered: EnteredFieldState,
    pub camera: Camera3D,
    pub terrain: TerrainChunkManager,
    pub msa_cache: MsaMeshCache,
    pub world_objects: Option<FieldWorldObjects>,
    pub sky_weather: SkyAndWeather3D,
    pub skel_cache: SkeletonAnimCache,
    pub assembler: HumanVisualAssembler,
    pub actors: FieldActorsArena,
    pub env_entities: FieldEnvironmentEntities,
    pub ui: FieldGameplayUi,
    pub vfx: VfxSceneManager,
    pub last_vfx_frame: VfxFrameOutput,
    pub attr_map: Vec<u8>,
    pub height_buf: Vec<i8>,
    pub look_soa: SceneItemLookSoA,
    pub item_soa: ItemTableSoA,
    pub ani_sound: AniSoundTable,
    pub(crate) cdata: Option<ChecksumMatrix>,
    pub active_chunk_xy: [i32; 2],
    pub current_bgm_track: Option<i32>,
    pub in_town: bool,
    pub dungeon_zone: i32,
    pub castle_war: bool,
    pub open_house: bool,
    pub hovered_actor: Option<(ActorId, u32)>,
    pub hovered_drop_id: Option<u16>,
    pub hovered_gate_idx: Option<usize>,
    pub last_ground_pick: ([f32; 3], bool),
    pub last_terrain_mesh: TerrainFrameMesh,
    pub last_world_step: FieldSceneStepOutput,
    pub last_weather: Option<WeatherBatches3D>,
    pub last_actor_report: ActorFrameStepReport,
    pub(crate) last_step_ms: u32,
    pub(crate) out_pkts: Vec<Vec<u8>>,
}

impl fmt::Debug for FieldScene3D {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldScene3D")
            .field("client_id", &self.entered.client_id)
            .field("chunk_xy", &self.active_chunk_xy)
            .field("actors", &self.actors.len())
            .finish()
    }
}

impl FieldScene3D {
    /// Transitions from `MSG_CNFCharacterLogin` into the 3D world, streaming initial `.trn`/`.dat`,
    /// composing the `3x3` minimap, spawning the local player, and starting the zone BGM track.
    #[allow(clippy::too_many_arguments)]
    pub fn enter(
        entered: EnteredFieldState,
        vfs: &AssetVfs,
        boot: &ClientBootstrapData,
        audio: &mut AudioEngine,
        tex_cache: &mut GpuTextureCache,
        gpu_2d: GpuUploadCtx<'_>,
        viewport_wh: [u32; 2],
        now_ms: u32,
    ) -> Self {
        let attr_map = vfs
            .read("Env/AttributeMap.dat")
            .ok()
            .filter(|b| b.len() >= ATTR_MAP_BYTES)
            .unwrap_or_else(|| vec![0_u8; ATTR_MAP_BYTES]);
        let mut terrain = TerrainChunkManager::new();
        let _ = terrain.load_cdata(vfs);
        let mut sky_weather = SkyAndWeather3D::new(0x7662_C0DE);
        sky_weather.set_precipitation(entered.weather == 1, entered.weather == 2, 1.0);
        let aspect = (viewport_wh[0].max(1) as f32) / (viewport_wh[1].max(1) as f32);
        let (wx, wz) = (f32::from(entered.world_x) + 0.5, f32::from(entered.world_y) + 0.5);
        let mut ui = FieldGameplayUi::boot(vfs, boot, audio);
        ui.enter_field(&entered, boot, &attr_map);

        let mut s = Self {
            entered,
            camera: Camera3D::new(aspect),
            terrain,
            msa_cache: MsaMeshCache::from_vfs(vfs).unwrap_or_default(),
            world_objects: None,
            sky_weather,
            skel_cache: SkeletonAnimCache::from_vfs_slots(vfs, &[0, 1, 85]).unwrap_or_default(),
            assembler: HumanVisualAssembler::from_vfs(vfs),
            actors: FieldActorsArena::with_capacity(64),
            env_entities: FieldEnvironmentEntities::with_capacity(64),
            ui,
            vfx: VfxSceneManager::with_capacity(64),
            last_vfx_frame: VfxFrameOutput::default(),
            attr_map,
            height_buf: vec![0_i8; 128 * 128],
            look_soa: SceneItemLookSoA::from_aos(&boot.items),
            item_soa: boot.item_soa.clone(),
            ani_sound: load_ani_sound_table(vfs),
            cdata: FieldWorldObjects::load_cdata_from_vfs(vfs).ok(),
            active_chunk_xy: [i32::MIN; 2],
            current_bgm_track: None,
            in_town: false,
            dungeon_zone: 0,
            castle_war: false,
            open_house: false,
            hovered_actor: None,
            hovered_drop_id: None,
            hovered_gate_idx: None,
            last_ground_pick: ([wx, 0.0, wz], false),
            last_terrain_mesh: TerrainFrameMesh::default(),
            last_world_step: FieldSceneStepOutput::default(),
            last_weather: None,
            last_actor_report: ActorFrameStepReport::default(),
            last_step_ms: now_ms,
            out_pkts: Vec::new(),
        };
        s.stream_chunk_if_needed(wx, wz, vfs, tex_cache, gpu_2d);
        let gh = s.sample_ground_height(wx, wz);
        let entered_clone = s.entered.clone();
        let grid = s.height_grid();
        let lid = {
            let ctx = FieldPacketCtx {
                look: LookTableView::Soa(&s.look_soa, &s.item_soa),
                ani: &s.ani_sound,
                grid,
                height_buf: &s.height_buf,
                now_ms,
                ground_h: gh,
            };
            s.actors.spawn_from_entered_field(&entered_clone, &ctx)
        };
        s.ensure_actor_skeletons(lid, vfs);
        s.camera.set_focus_pos([wx, gh, wz]);
        s.sync_zone_and_bgm(i32::from(s.entered.world_x), i32::from(s.entered.world_y), audio);
        s.refresh_world_and_entities(viewport_wh, now_ms, 16, audio);
        s.step_vfx_and_warm(viewport_wh, (16, now_ms), vfs, tex_cache, gpu_2d, audio);
        s.warm_visible_3d_assets(vfs, tex_cache, gpu_2d, now_ms);
        s
    }

    /// Samples terrain height (`0.0` fallback when no `.trn` chunk is loaded at `(wx, wz)`).
    #[must_use]
    pub fn sample_ground_height(&self, wx: f32, wz: f32) -> f32 {
        sample_h(&self.terrain, wx, wz)
    }

    pub(crate) fn height_grid(&self) -> HeightGridInfo {
        let [cx, cy] = self.active_chunk_xy;
        HeightGridInfo {
            pos_x: cx.max(0) * 128,
            pos_y: cy.max(0) * 128,
            width: 128,
            height: 128,
        }
    }

    pub(crate) fn ensure_actor_skeletons(&mut self, id: ActorId, vfs: &AssetVfs) {
        if let Some((sk, msk, has_cape)) = self.actors.get(id).map(|a| {
            (
                a.skin_mesh_type,
                a.resolved_equip.mount.skin_mesh_type,
                a.resolved_equip.mantua > 0,
            )
        }) {
            ensure_skeleton_slot(&mut self.skel_cache, vfs, sk.max(0) as usize);
            if msk > 0 {
                ensure_skeleton_slot(&mut self.skel_cache, vfs, msk as usize);
            }
            if has_cape {
                ensure_skeleton_slot(&mut self.skel_cache, vfs, 85);
            }
        }
    }

    /// Drains all outbound field packets (`HUD` + `Grids` + `QoL` + `Combat` + `Move`), ensuring `Header.Size` and `Header.ID` (`client_id`).
    pub fn take_outbound_packets(&mut self) -> Vec<Vec<u8>> {
        let mut out = core::mem::take(&mut self.out_pkts);
        out.extend(self.ui.take_outbound_packets());
        let cid = self.entered.client_id;
        for pkt in &mut out {
            if pkt.len() >= 12 {
                if pkt[0..2] == [0, 0] {
                    let sz = (pkt.len() as u16).to_le_bytes();
                    pkt[0..2].copy_from_slice(&sz);
                }
                if cid != 0 && pkt[6..8] == [0, 0] {
                    pkt[6..8].copy_from_slice(&cid.to_le_bytes());
                }
            }
        }
        out
    }

    /// Routes an inbound `S->C` field packet across `FieldGameplayUi`, `VfxSceneManager`, drops, actors, and weather.
    pub fn on_packet(
        &mut self,
        pkt: &[u8],
        vfs: &AssetVfs,
        boot: &ClientBootstrapData,
        now_ms: u32,
        audio: &mut AudioEngine,
    ) -> bool {
        let Ok(hdr) = PacketHeader::decode(pkt) else {
            return false;
        };
        if hdr.msg_type == OPCODE_WEATHER && pkt.len() >= 16 {
            let w = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
            self.ui.hud.bars.weather = w;
            let eff = if self.ui.visual_audio.weather_enabled { w } else { 0 };
            self.sky_weather.set_precipitation(eff == 1, eff == 2, 1.0);
            return true;
        }
        // `0x03A8` (`MSG_SendWarInfo`, 24 B): updates `castle_war` state (`TMFieldScene_Packets.cpp:167`).
        if hdr.msg_type == 0x03A8 && pkt.len() >= 20 {
            self.castle_war = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) != 0;
            return true;
        }
        // `0x0166` (`MSG_PK_INFO`, 16 B) & `0x4501` (`MSG_GRIND_RANKING_DATA`, 172 B): informational field state packets.
        if (hdr.msg_type == 0x0166 && pkt.len() >= 16) || (hdr.msg_type == 0x4501 && pkt.len() >= 12) {
            return true;
        }
        let handled_ui = self.ui.on_packet(pkt, boot, now_ms);
        let vfx_out = {
            let actors = &self.actors;
            self.vfx
                .on_packet(pkt, now_ms, |id| actors.get(ActorId(id)).map(|a| a.world_pos))
        };
        for &s in &vfx_out.sfx_ids {
            let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms));
        }
        let tpl = boot.strdef.get_string(230);
        let coin_tpl = if tpl.is_empty() { "%d Gold" } else { tpl.as_str() };
        let trn = &self.terrain;
        let mut handled_env = false;
        if let Some(sfx) = self
            .env_entities
            .on_packet(pkt, &boot.items, Some(&boot.item_soa), coin_tpl, |x, z| {
                sample_h(trn, x, z)
            })
        {
            let _ = audio.play_sfx(sfx.max(0) as usize, 0.0, 0, u64::from(now_ms));
            handled_env = true;
        }
        let [lx, _, lz] = self.actors.local_actor().map_or([0.0; 3], |a| a.world_pos);
        let (gh, grid) = (sample_h(&self.terrain, lx, lz), self.height_grid());
        let ctx = FieldPacketCtx {
            look: LookTableView::Soa(&self.look_soa, &self.item_soa),
            ani: &self.ani_sound,
            grid,
            height_buf: &self.height_buf,
            now_ms,
            ground_h: gh,
        };
        let handled_act = self.actors.on_packet(pkt, &ctx);
        if handled_act {
            let sid = if pkt.len() >= 18 && matches!(hdr.msg_type, 0x0363 | 0x0364) {
                ActorId(u16::from_le_bytes([pkt[16], pkt[17]]))
            } else {
                ActorId(hdr.id)
            };
            self.ensure_actor_skeletons(sid, vfs);
        }
        handled_ui || vfx_out.handled || handled_env || handled_act
    }
}
