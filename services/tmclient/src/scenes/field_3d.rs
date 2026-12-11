//! Unified pure-Rust 3D Gameplay Field Scene (`FieldScene3D`) integrating `Camera3D`,
//! `TerrainChunkManager`, `MsaMeshCache`, `FieldWorldObjects`, `SkyAndWeather3D`,
//! `SkeletonAnimCache`, `HumanVisualAssembler`, `FieldActorsArena`, `FieldEnvironmentEntities`,
//! `FieldGameplayUi` (`HUD`, `Grids`, `Tooltips`, `QolEguiHub`, `FieldCombatController`), and
//! `VfxSceneManager` (**Phase 3 — Waves 17, 18 & 19 Integration**).

#![forbid(unsafe_code)]

use core::f32::consts::FRAC_PI_4;
use std::fmt;
use tmclient_combat::packets::MoveStopState;
use tmclient_common::{item_soa::ItemTableSoA, tables::DEFAULT_GUILD_ZONES, types::HeightGridInfo, world::get_village};
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_net::header::PacketHeader;
use tmclient_scene::item_look_soa::{LookTableView, SceneItemLookSoA};
use tmclient_ui::wire_packets::encode_req_mob_by_id;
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
    vfx_render::{EffectFamily19, EffectSpawnSpec, VfxFrameOutput, VfxSceneManager},
    world_render::{
        FieldSceneStepOutput, FieldWorldObjects, MsaMeshCache, SkyAndWeather3D, TerrainChunkManager, TerrainFrameMesh,
        WeatherBatches3D,
    },
};

/// Server-to-client weather transition opcode (`MSG_Weather = 0x018B`).
pub const OPCODE_WEATHER: u16 = 0x018B;
/// Stitched 3×3 chunk heightmap buffer dimension (`3 * 128 = 384` tiles per axis).
pub const HEIGHT_BUF_DIM: usize = 384;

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
        // `TMFieldScene.h:951` & `TMFieldScene_FrameMove.cpp:875-884` (`D7-18`):
        // `g_rectField[0] = { 2048, 1792, 2688, 2304 }`: inside Armia field => `4` (`field02`), outside => `2` (`field01`).
        let in_rect0 = (2048..2688).contains(&wx) && (1792..2304).contains(&wz);
        return (if in_rect0 { 4 } else { 2 }, false);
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
    let h = t.sample_surface_height(x, z);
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
    pub neighbor_world_objects: [Option<FieldWorldObjects>; 4],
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
    pub war_guild: i32,
    pub war_clan: i32,
    pub ally_guild: i32,
    pub pk_enabled: bool,
    pub open_house: bool,
    pub hovered_actor: Option<(ActorId, u32)>,
    pub hovered_drop_id: Option<u16>,
    pub hovered_gate_idx: Option<usize>,
    pub alt_labels_held: bool,
    pub last_ground_pick: ([f32; 3], bool),
    pub last_terrain_mesh: TerrainFrameMesh,
    pub last_world_step: FieldSceneStepOutput,
    pub last_weather: Option<WeatherBatches3D>,
    pub last_actor_report: ActorFrameStepReport,
    pub(crate) last_step_ms: u32,
    pub(crate) last_weather_sfx_ms: u32,
    pub(crate) last_waterfall_sfx_ms: u32,
    pub(crate) out_pkts: Vec<Vec<u8>>,
    pub(crate) ground_lmb_held: bool,
    pub(crate) ground_lmb_down_ms: u32,
    pub(crate) desired_walk_target: Option<[i32; 2]>,
    pub(crate) pending_move_stop_pkt: Option<([u8; 52], u32)>,
    pub auto_run: bool,
    pub(crate) cam_orbit_origin: Option<[i32; 2]>,
    pub(crate) cam_orbit_rmb_dragged: bool,
    pub(crate) cam_orbit_active_in_world: bool,
    pub(crate) cam_back_angles: [f32; 2],
    pub(crate) cam_want_length: f32,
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
        sky_weather.set_weather_state(i32::from(entered.weather), now_ms, 1_000);
        sky_weather.set_precipitation(
            entered.weather == 1,
            matches!(entered.weather, 2 | 3),
            if entered.weather == 3 { 1.6 } else { 1.0 },
        );
        let aspect = (viewport_wh[0].max(1) as f32) / (viewport_wh[1].max(1) as f32);
        let (wx, wz) = (f32::from(entered.world_x) + 0.5, f32::from(entered.world_y) + 0.5);
        let mut ui = FieldGameplayUi::boot(vfs, boot, audio);
        ui.enter_field(&entered, boot, &attr_map);

        let mut camera = Camera3D::new(aspect);
        // `TMFieldScene_HUD.cpp:734,756`: entering the field unlocks free isometric camera orbit.
        camera.quarter_view = false;
        camera.max_cam_len = if (i32::from(entered.world_y) >> 7) > 25 {
            11.0
        } else {
            15.0
        };
        camera.sight_length = camera.sight_length.clamp(camera.min_close, camera.max_cam_len);
        let cam_back_angles = [camera.horizon_angle, camera.vertical_angle];
        let cam_want_length = camera.sight_length;

        let mut s = Self {
            entered,
            camera,
            terrain,
            msa_cache: MsaMeshCache::from_vfs(vfs).unwrap_or_default(),
            world_objects: None,
            neighbor_world_objects: [None, None, None, None],
            sky_weather,
            skel_cache: SkeletonAnimCache::from_vfs_slots(vfs, &[0, 1, 85]).unwrap_or_default(),
            assembler: HumanVisualAssembler::from_vfs(vfs),
            actors: FieldActorsArena::with_capacity(64),
            env_entities: FieldEnvironmentEntities::with_capacity(64),
            ui,
            vfx: VfxSceneManager::with_capacity(64),
            last_vfx_frame: VfxFrameOutput::default(),
            attr_map,
            height_buf: vec![127_i8; HEIGHT_BUF_DIM * HEIGHT_BUF_DIM],
            look_soa: SceneItemLookSoA::from_aos(&boot.items),
            item_soa: boot.item_soa.clone(),
            ani_sound: load_ani_sound_table(vfs),
            cdata: FieldWorldObjects::load_cdata_from_vfs(vfs).ok(),
            active_chunk_xy: [i32::MIN; 2],
            current_bgm_track: None,
            in_town: false,
            dungeon_zone: 0,
            castle_war: false,
            war_guild: i32::from(u16::MAX),
            war_clan: 0,
            ally_guild: 0,
            pk_enabled: false,
            open_house: false,
            hovered_actor: None,
            hovered_drop_id: None,
            hovered_gate_idx: None,
            alt_labels_held: false,
            last_ground_pick: ([wx, 0.0, wz], false),
            last_terrain_mesh: TerrainFrameMesh::default(),
            last_world_step: FieldSceneStepOutput::default(),
            last_weather: None,
            last_actor_report: ActorFrameStepReport::default(),
            last_step_ms: now_ms,
            last_weather_sfx_ms: 0,
            last_waterfall_sfx_ms: 0,
            out_pkts: Vec::new(),
            ground_lmb_held: false,
            ground_lmb_down_ms: 0,
            desired_walk_target: None,
            pending_move_stop_pkt: None,
            auto_run: false,
            cam_orbit_origin: None,
            cam_orbit_rmb_dragged: false,
            cam_orbit_active_in_world: false,
            cam_back_angles,
            cam_want_length,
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
        let (ix, iy) = (i32::from(s.entered.world_x), i32::from(s.entered.world_y));
        s.sync_combat_position_after_warp(ix, iy, now_ms);
        s.camera.set_focus_pos([wx, gh, wz]);
        s.sync_zone_and_bgm(ix, iy, audio);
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

    /// Returns the stitched `384x384` (3×3 chunk) height/route grid bounds around `active_chunk_xy`.
    #[must_use]
    pub fn height_grid(&self) -> HeightGridInfo {
        let [cx, cy] = self.active_chunk_xy;
        let base_cx = if cx == i32::MIN { 0 } else { cx.saturating_sub(1).max(0) };
        let base_cy = if cy == i32::MIN { 0 } else { cy.saturating_sub(1).max(0) };
        HeightGridInfo {
            pos_x: base_cx * 128,
            pos_y: base_cy * 128,
            width: HEIGHT_BUF_DIM as i32,
            height: HEIGHT_BUF_DIM as i32,
        }
    }

    /// Resets combat/movement trackers after initial spawn or server teleport/snapback.
    pub(crate) fn sync_combat_position_after_warp(&mut self, tx: i32, ty: i32, now_ms: u32) {
        self.ui.combat.caster.last_send_target_pos = [tx, ty];
        self.ui.combat.caster.old_move_packet_time = now_ms.wrapping_sub(2_000);
        self.ui.combat.caster.vec_target_pos = [tx, ty];
        self.ui.combat.caster.has_move_target = false;
        self.ui.combat.caster.has_move_skill_target = false;
        self.ui.combat.scene.has_ground = true;
        self.ui.combat.scene.app_active = true;
        self.ui.combat.scene.vec_my_next = [tx, ty];
        self.ui.combat.scene.last_stop_opcode = 0;
        self.ui.combat.scene.move_stop = MoveStopState {
            current_x: tx,
            current_y: ty,
            last_x: tx,
            last_y: ty,
            next_x: tx,
            next_y: ty,
        };
        self.desired_walk_target = None;
        self.ground_lmb_held = false;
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

    /// Routes an inbound `S->C` field packet (headless/test variant without minimap GPU re-upload).
    pub fn on_packet(
        &mut self,
        pkt: &[u8],
        vfs: &AssetVfs,
        boot: &ClientBootstrapData,
        now_ms: u32,
        audio: &mut AudioEngine,
    ) -> bool {
        self.on_packet_inner(pkt, vfs, boot, None, now_ms, audio)
    }

    /// Routes an inbound `S->C` field packet with live GPU context so teleports immediately stream
    /// destination `.trn`/`.dat`, rebuild `height_buf`, update the `3x3` minimap, and snap camera.
    #[allow(clippy::too_many_arguments)]
    pub fn on_packet_with_gpu(
        &mut self,
        pkt: &[u8],
        vfs: &AssetVfs,
        boot: &ClientBootstrapData,
        tex_cache: &mut GpuTextureCache,
        gpu_2d: GpuUploadCtx<'_>,
        now_ms: u32,
        audio: &mut AudioEngine,
    ) -> bool {
        self.on_packet_inner(pkt, vfs, boot, Some((tex_cache, gpu_2d)), now_ms, audio)
    }

    fn on_packet_inner(
        &mut self,
        pkt: &[u8],
        vfs: &AssetVfs,
        boot: &ClientBootstrapData,
        mut gpu_ctx: Option<(&mut GpuTextureCache, GpuUploadCtx<'_>)>,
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
            self.sky_weather.set_weather_state(eff, now_ms, 4_000);
            self.sky_weather
                .set_precipitation(eff == 1, matches!(eff, 2 | 3), if eff == 3 { 1.6 } else { 1.0 });
            return true;
        }
        // `0x03A8` (`MSG_SendWarInfo`, 16B / 20B / 24B): `Parm1 = WarGuild` (`0 => 0xFFFF` sentinel so PK-off
        // still protects guildless players), `Parm2 = WarClan`, `Parm3 = AllyGuild` (`TMFieldScene_Packets.cpp:1625-1650`).
        if hdr.msg_type == 0x03A8 && pkt.len() >= 16 {
            let wg = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
            self.war_guild = if wg == 0 { i32::from(u16::MAX) } else { wg };
            if pkt.len() >= 20 {
                self.war_clan = i32::from_le_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]);
            }
            if pkt.len() >= 24 {
                self.ally_guild = i32::from_le_bytes([pkt[20], pkt[21], pkt[22], pkt[23]]);
            }
            return true;
        }
        // `0x03AC` (`MSG_SendCastleState`, 16 B): updates `castle_war` state (`Opcodes.h:102`).
        if hdr.msg_type == 0x03AC && pkt.len() >= 16 {
            self.castle_war = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) != 0;
            return true;
        }
        // `0x03A4` (`MSG_GuildDisable`, 16 B): toggles Guild UI enablement without touching `castle_war`.
        if hdr.msg_type == 0x03A4 && pkt.len() >= 16 {
            let disabled = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) != 0;
            self.ui.hud.guild_on_off = if disabled { 0 } else { 1 };
            return true;
        }
        // `0x0166` (`MSG_PK_INFO`, 16 B): only update local `pk_enabled` when addressed to local player!
        if hdr.msg_type == 0x0166 && pkt.len() >= 16 {
            if hdr.id == 0 || hdr.id == self.entered.client_id {
                self.pk_enabled = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) != 0;
                self.ui.hud.pk_enabled = self.pk_enabled;
            }
            return true;
        }
        // `0x03A2` (`MSG_EnvEffect`, 32 B): trigger ground EarthQuake wave around `(x1..x2, y1..y2)` (`D3-07`).
        if hdr.msg_type == 0x03A2 && pkt.len() >= 28 {
            let x1 = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) as f32;
            let y1 = i32::from_le_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]) as f32;
            let x2 = i32::from_le_bytes([pkt[20], pkt[21], pkt[22], pkt[23]]) as f32;
            let y2 = i32::from_le_bytes([pkt[24], pkt[25], pkt[26], pkt[27]]) as f32;
            self.terrain
                .trigger_earthquake([(x1 + x2) * 0.5, (y1 + y2) * 0.5], 2.0, now_ms);
            return true;
        }
        // `0x03A3` (`MSG_SoundEffect`, 16 B): triggers server SFX ID (`Opcodes.h:96`).
        if hdr.msg_type == 0x03A3 && pkt.len() >= 16 {
            let sfx = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
            if sfx >= 0 {
                let _ = audio.play_sfx(sfx as usize, 0.0, 0, u64::from(now_ms));
            }
            return true;
        }
        // `0x0374` (`MSG_UpdateItem`, 20 B): `int ItemID @12`, `short State @16`, `char Height @18`
        // (`Basedef.h:1114-1121`, `TMFieldScene_PacketItems.cpp:277-301`).
        if hdr.msg_type == 0x0374 && pkt.len() >= 20 {
            let raw_id = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
            let raw_state = i16::from_le_bytes([pkt[16], pkt[17]]);
            let state = i32::from(raw_state).clamp(0, 255) as u8;
            if let Some(w) = self.world_objects.as_mut() {
                let idx = w
                    .gates()
                    .iter()
                    .position(|g| i32::from(g.gate_id) == raw_id)
                    .or_else(|| {
                        (raw_id >= 10_000)
                            .then_some((raw_id - 10_000) as usize)
                            .filter(|&i| i < w.gates().len())
                    })
                    .or_else(|| w.gates().iter().position(|g| i32::from(g.item_index) == raw_id));
                if let Some(gi) = idx {
                    if w.set_gate_state(gi, state, now_ms) == Some(true) {
                        let _ = audio.play_sfx(57, 0.0, 0, u64::from(now_ms));
                    }
                    let (gx, gz) = (w.gates()[gi].world_pos[0], w.gates()[gi].world_pos[2]);
                    crate::world_render::field_scene_3d::stamp_gate_attr_cell(
                        &mut self.attr_map,
                        gx,
                        gz,
                        state != tmclient_world::GATE_STATE_OPEN,
                    );
                    self.rebuild_height_buf();
                }
            }
            return true;
        }
        // `0x4501` (`MSG_GRIND_RANKING_DATA`, 172 B): informational field state packet.
        if hdr.msg_type == 0x4501 && pkt.len() >= 12 {
            return true;
        }
        if hdr.msg_type == 0x0333 && pkt.len() >= 140 {
            let speaker = if hdr.id == 0 {
                self.actors.local_actor_id.unwrap_or(ActorId(0))
            } else {
                ActorId(hdr.id)
            };
            self.actors
                .set_actor_chat_bubble(speaker, &pkt[12..140], now_ms.wrapping_add(5_000));
        }
        let sender_name_buf = (hdr.msg_type == 0x0333)
            .then(|| self.actors.get(ActorId(hdr.id)).map(|a| a.name))
            .flatten();
        let prev_exp_before_pkt = self.ui.hud.bars.mob_state.exp;
        let prev_level_for_score = (hdr.msg_type == 0x0336)
            .then(|| {
                let tid = if hdr.id == 0 {
                    self.actors.local_actor_id.unwrap_or(ActorId(0))
                } else {
                    ActorId(hdr.id)
                };
                self.actors.get(tid).map(|a| (tid, a.score.level))
            })
            .flatten();
        let handled_ui =
            self.ui
                .on_packet_with_sender(pkt, boot, sender_name_buf.as_ref().map(|b| b.as_slice()), now_ms);
        // `D5-09`: spawn floating `"Exp +N"` popup when `0x0338` awards EXP to the local player.
        if hdr.msg_type == 0x0338 {
            let delta = self.ui.hud.bars.mob_state.exp - prev_exp_before_pkt;
            if delta > 0
                && let Some(me) = self.actors.local_actor()
            {
                self.vfx.damage_numbers.spawn_exp_popup(me.world_pos, delta, now_ms);
            }
        }
        if let Some(sfx) = self.ui.hud.last_pickup_sfx.take() {
            let _ = audio.play_sfx(sfx.max(0) as usize, 0.0, 0, u64::from(now_ms));
        }
        if matches!(hdr.msg_type, 0x037D | 0x037E | 0x0364 | 0x0363) {
            self.actors.sync_party_flags(&self.ui.combat.party_ids);
        }
        if matches!(hdr.msg_type, 0x0182 | 0x0376 | 0x037A) {
            let look = LookTableView::Soa(&self.look_soa, &self.item_soa);
            self.actors
                .sync_local_equip(&self.ui.hud.bars.mob_state.mob.equip, look);
            if let Some(lid) = self.actors.local_actor_id {
                self.ensure_actor_skeletons(lid, vfs);
            }
        }
        let local_id_u16 = self.actors.local_actor_id.map(|a| a.0);
        let vfx_out = {
            let actors = &self.actors;
            self.vfx
                .on_packet_with_context(pkt, now_ms, local_id_u16, &boot.spells, |id| {
                    actors.get(ActorId(id)).map(|a| a.world_pos)
                })
        };
        for &s in &vfx_out.sfx_ids {
            let _ = audio.play_sfx(s.max(0) as usize, 0.0, 0, u64::from(now_ms));
        }
        // `0x026E` (`MSG_CreateItem`) with `ability(34) > 0` spawns a `TMGate` instead of a ground drop (`D3-03`)!
        if hdr.msg_type == 0x026E && pkt.len() >= 30 {
            let item = tmclient_common::types::Item::from_le_bytes([
                pkt[18], pkt[19], pkt[20], pkt[21], pkt[22], pkt[23], pkt[24], pkt[25],
            ]);
            if item.index > 0 && tmclient_common::item_ability::get_item_ability(&boot.items, &item, 34) > 0 {
                let gx = u16::from_le_bytes([pkt[12], pkt[13]]);
                let gy = u16::from_le_bytes([pkt[14], pkt[15]]);
                let gate_id = u16::from_le_bytes([pkt[16], pkt[17]]);
                let rot = pkt[26] as i8;
                let state = pkt[27];
                let (wx, wz) = (f32::from(gx) + 0.5, f32::from(gy) + 0.5);
                let wy = sample_h(&self.terrain, wx, wz);
                let mesh = boot
                    .items
                    .get(item.index as usize)
                    .map_or(0, |e| i32::from(e.index_mesh));
                let ang = f32::from(rot) * core::f32::consts::FRAC_PI_2;
                let w = self.world_objects.get_or_insert_with(FieldWorldObjects::default);
                if w.upsert_gate(gate_id, item.index, mesh, [wx, wy, wz], ang, state, now_ms)
                    .is_some()
                {
                    crate::world_render::field_scene_3d::stamp_gate_attr_cell(
                        &mut self.attr_map,
                        wx,
                        wz,
                        state != tmclient_world::GATE_STATE_OPEN,
                    );
                    self.rebuild_height_buf();
                }
                return true;
            }
        }
        if hdr.msg_type == 0x016F
            && pkt.len() >= 16
            && let Some(w) = self.world_objects.as_mut()
        {
            let gid = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) as u16;
            if w.remove_gate_by_id(gid) {
                self.rebuild_height_buf();
            }
        }
        // `D3-11` (`TMItem.cpp`): gold drop label uses `strdef[65]` (`"%d Gold"`), NOT `strdef[230]`.
        let tpl = boot.strdef.get_string(65);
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
        let handled_act = self.actors.on_packet_with_spells(pkt, &boot.spells, &ctx);
        if let Some(missing_id) = self.actors.take_offscreen_req_mob() {
            self.out_pkts
                .push(encode_req_mob_by_id(self.entered.client_id, i32::from(missing_id)).to_vec());
        }
        if handled_act {
            let sid = if pkt.len() >= 18 && matches!(hdr.msg_type, 0x0363 | 0x0364) {
                ActorId(u16::from_le_bytes([pkt[16], pkt[17]]))
            } else if hdr.id == 0 {
                self.actors.local_actor_id.unwrap_or(ActorId(0))
            } else {
                ActorId(hdr.id)
            };
            self.ensure_actor_skeletons(sid, vfs);
            // `D7-09`: spawn `EffectLevelUp` pillar/burst + chime SFX `37` when `0x0336` raises actor level!
            if let Some((tid, old_lv)) = prev_level_for_score
                && let Some(a) = self.actors.get(tid)
                && a.score.level > old_lv
            {
                self.vfx.spawn_level_up(a.world_pos, 1, now_ms);
                let _ = audio.play_sfx(37, 0.0, 0, u64::from(now_ms));
            }
            if let Some((aid, dam)) = self.actors.take_hp_dam()
                && let Some(pos) = self.actors.get(aid).map(|a| a.world_pos)
            {
                let is_local = self.actors.local_actor_id == Some(aid);
                self.vfx.spawn_hp_dam_number(pos, dam, is_local, now_ms);
            }
            if let Some(new_hp) = self.actors.take_local_damaged_hp() {
                self.ui.hud.bars.mob_state.mob.current_score.hp = new_hp;
                if new_hp <= 0 {
                    let _ = self.ui.hud.dead_since_ms.get_or_insert(now_ms);
                }
                let _ = self.ui.hud.bars.refresh_score(boot);
            }
            if let Some((cur_mp, _, cur_exp)) = self.actors.take_attack_local_sync() {
                if cur_mp >= 0 {
                    self.ui.hud.bars.mob_state.mob.current_score.mp = cur_mp;
                }
                if cur_exp > 0 {
                    self.ui.hud.bars.mob_state.exp = cur_exp;
                }
                let _ = self.ui.hud.bars.refresh_score(boot);
            }
            if self.actors.take_local_death() {
                self.ui.combat.clear_manual_targets();
                self.desired_walk_target = None;
                self.ground_lmb_held = false;
                self.ui.hud.bars.mob_state.mob.current_score.hp = 0;
                let _ = self.ui.hud.dead_since_ms.get_or_insert(now_ms);
                let _ = self.ui.hud.bars.refresh_score(boot);
            }
            if let Some((op, [tx, ty])) = self.actors.take_local_teleport() {
                let (wx, wz) = (tx as f32 + 0.5, ty as f32 + 0.5);
                if let Some((tc, gpu_2d)) = gpu_ctx.as_mut() {
                    self.stream_chunk_if_needed(wx, wz, vfs, tc, *gpu_2d);
                } else {
                    let _ = self.stream_chunk_terrain_and_world(wx, wz, vfs);
                }
                let new_gh = self.sample_ground_height(wx, wz);
                if let Some(me) = self.actors.local_actor_mut() {
                    me.world_pos = [wx, new_gh, wz];
                }
                self.camera.max_cam_len = if (ty >> 7) > 25 { 11.0 } else { 15.0 };
                self.camera.sight_length = self
                    .camera
                    .sight_length
                    .clamp(self.camera.min_close, self.camera.max_cam_len);
                if op != 0x0368 {
                    self.camera.horizon_angle = FRAC_PI_4;
                }
                self.cam_back_angles = [self.camera.horizon_angle, self.camera.vertical_angle];
                self.cam_want_length = self.camera.sight_length;
                self.camera.set_focus_pos([wx, new_gh, wz]);
                self.sync_zone_and_bgm(tx, ty, audio);
                self.sync_combat_position_after_warp(tx, ty, now_ms);
                self.env_entities.expire_distant_drops([wx, wz], 18.0);
                self.ui.combat.clear_manual_targets();
                let _ = self.vfx.effects.spawn_effect(
                    EffectSpawnSpec::new(
                        EffectFamily19::EffectStart,
                        [wx, new_gh, wz],
                        0xFFFF_DD88,
                        [now_ms, 550],
                    )
                    .with_sub_type(2),
                );
                let sfx = if op == 0x0368 { 175 } else { 151 };
                let _ = audio.play_sfx(sfx, 0.0, 0, u64::from(now_ms));
            } else if let Some(([px, py], [tx, ty])) = self.actors.take_local_action_sync() {
                self.ui.combat.caster.last_send_target_pos = [tx, ty];
                self.ui.combat.scene.move_stop.last_x = px;
                self.ui.combat.scene.move_stop.last_y = py;
                self.ui.combat.scene.move_stop.next_x = tx;
                self.ui.combat.scene.move_stop.next_y = ty;
            }
        }
        handled_ui || vfx_out.handled || handled_env || handled_act
    }
}
