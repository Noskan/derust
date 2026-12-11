//! `Env/FieldXXYY.dat` 3D world object loader, `cdata.bin` verifier, and animated structure
//! manager (houses, roofs, windmills, waterfalls, castle/dungeon gates, swaying trees, and ships).

use crate::gpu::argb_to_rgba_f32;
use crate::vfs::AssetVfs;
use crate::world_render::msa_gpu::{MsaBlendVariant, MsaCombinerMode};
use std::{f32::consts::FRAC_PI_2, io};
use tmclient_world::{
    ATTR_MAP_BYTES, ATTR_MAP_DIM, ChecksumMatrix, FieldObjectError, FieldObjectRecord, FieldObjectSoA, GATE_STATE_OPEN,
    GateProfile, GateStepOut, HouseRoofFade, HouseWaterfallTick, StructureBatchSoA, TreeFrameOut, TrnError,
    blend_lamp_ground_color, compute_house_dual_wheel_offsets, compute_ship_heading_and_bob as step_ship,
    compute_windmill_angle, evaluate_house_roof_fade, evaluate_house_waterfall_timer as eval_waterfall,
    evaluate_tree_frame as eval_tree, hit_test_gate_ray, is_alpha_object, is_null_object, is_tree_object,
    parse_field_objects, parse_field_objects_soa, resolve_companion_effect_mesh, resolve_gate_profile,
    resolve_house_type, resolve_house_water_index, resolve_tree_look, resolve_war_clan_tree_type,
    step_gate_interpolation as step_gate, transition_gate_state, verify_field_object_checksum,
};

/// Attribute-map obstacle bit stamped onto `g_pAttribute` by closed/locked world gates.
pub const ATTR_GATE_BLOCK_MASK: u8 = 0x04;

/// Single frustum-culled `.msa` draw descriptor emitted by [`FieldWorldObjects`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[rustfmt::skip]
pub struct MsaInstanceDraw {
    pub mesh_id: u32, pub world_pos: [f32; 3], pub yaw_pitch_roll: [f32; 3], pub scale_hv: [f32; 2],
    pub texture_offset: i32, pub c_multi: u8, pub blend_variant: MsaBlendVariant,
    pub tint_rgba: [f32; 4], pub alpha_ref: f32, pub combiner_mode: MsaCombinerMode,
}

#[rustfmt::skip]
impl MsaInstanceDraw {
    /// Constructs a default opaque alpha-tested draw (`alpha_ref = 0.5`) at `world_pos`.
    pub const fn opaque(mesh_id: u32, world_pos: [f32; 3], yaw: f32, scale_hv: [f32; 2]) -> Self {
        Self {
            mesh_id, world_pos, yaw_pitch_roll: [yaw, 0.0, 0.0], scale_hv, texture_offset: 0,
            c_multi: 0, blend_variant: MsaBlendVariant::OpaqueAlphaTest, tint_rgba: [1.0; 4],
            alpha_ref: 0.5, combiner_mode: MsaCombinerMode::SingleTex,
        }
    }
    const fn ypr(mut self, ypr: [f32; 3]) -> Self { self.yaw_pitch_roll = ypr; self }
    const fn tex(mut self, off: i32) -> Self { self.texture_offset = off; self }
    const fn multi(mut self, cm: u8) -> Self { self.c_multi = cm; self }
    const fn blend(mut self, v: MsaBlendVariant, tint: [f32; 4], aref: f32) -> Self {
        (self.blend_variant, self.tint_rgba, self.alpha_ref) = (v, tint, aref);
        self
    }
}

/// Errors produced while loading `cdata.bin` or `Env/FieldXXYY.dat` chunks.
#[derive(Debug, thiserror::Error)]
pub enum FieldWorldLoadError {
    #[error("field world I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("cdata.bin error: {0}")]
    Cdata(#[from] TrnError),
    #[error("field object checksum error: {0}")]
    Checksum(#[from] FieldObjectError),
}

type LoadResult<T> = Result<T, FieldWorldLoadError>;

/// Mutable state for a `TMHouse` structure discovered inside `Field*.dat`.
#[derive(Debug, Clone, Copy, Default)]
#[rustfmt::skip]
pub struct WorldHouseState {
    pub record_idx: usize, pub house_type: i8, pub water_mesh_id: i16,
    pub dual_wheel_offsets: ([f32; 2], [f32; 2]), pub last_particle_ms: u32,
    pub last_roof_fade: HouseRoofFade, pub last_waterfall: HouseWaterfallTick,
}

/// Dynamic castle/dungeon gate managed via `tmclient_world::structures_gate_tree`.
#[derive(Debug, Clone, Copy, Default)]
#[rustfmt::skip]
pub struct WorldGateInstance {
    pub gate_id: u16, pub profile: GateProfile, pub state: u8, pub last_set_time_ms: u32, pub world_pos: [f32; 3],
    pub angle: f32, pub item_index: i16, pub auth: i16, pub last_step: GateStepOut,
}

/// Swaying tree state (`TMTree`) discovered inside `Field*.dat`.
#[derive(Debug, Clone, Copy, Default)]
#[rustfmt::skip]
pub struct WorldTreeState {
    pub record_idx: usize, pub last_leaf_ms: u32, pub look: (i32, u16, u16), pub last_frame: TreeFrameOut,
}

/// Dynamic ferry/harbor ship managed via `tmclient_world::compute_ship_heading_and_bob`.
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
pub struct WorldShipInstance {
    pub mesh_id: u32, pub cur_pos: [f32; 2], pub target_pos: [f32; 2],
    pub base_height: f32, pub cur_angle: f32, pub phase: f32,
}

/// Per-frame scene context passed to [`FieldWorldObjects::step_and_collect_draws`].
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
pub struct FieldSceneStepInput {
    pub server_time_ms: u32, pub focus_pos: [f32; 2], pub camera_pos: [f32; 3], pub open_house: bool,
    pub dungeon_zone: i32, pub war_clan: i8, pub spring_tree: bool, pub light_rgb: [f32; 3], pub back_light_rgb: [f32; 3],
}

/// Per-frame frustum-culled draw list and audio/particle triggers emitted by [`FieldWorldObjects`].
#[derive(Debug, Default)]
#[rustfmt::skip]
pub struct FieldSceneStepOutput {
    pub draws: Vec<MsaInstanceDraw>, pub triggered_sounds: Vec<i32>,
    pub waterfall_spawns: usize, pub leaf_spawns: usize, pub culled_count: usize,
}

#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
enum ObjRole { Static, House(usize), Tree(usize) }

/// Decoded `Field*.dat` chunk and dynamic structure manager (`TMObjectContainer` replacement).
#[derive(Debug, Default)]
#[rustfmt::skip]
pub struct FieldWorldObjects {
    chunk_xy: [i32; 2], pub raw_checksum: i32, records: Vec<FieldObjectRecord>, pub soa: FieldObjectSoA,
    roles: Vec<ObjRole>, houses: Vec<WorldHouseState>, trees: Vec<WorldTreeState>,
    gates: Vec<WorldGateInstance>, ships: Vec<WorldShipInstance>, soa_batch: StructureBatchSoA,
    pub roof_fade_opacity: f32,
}

impl FieldWorldObjects {
    /// Loads and parses `cdata.bin` (`8,192` bytes) from `vfs`.
    pub fn load_cdata_from_vfs(vfs: &AssetVfs) -> LoadResult<ChecksumMatrix> {
        Ok(ChecksumMatrix::from_cdata_bytes(&vfs.read("cdata.bin")?)?)
    }

    /// Converts world `(x, z)` coordinates into `128x128` chunk indices `(chunk_x, chunk_y)`.
    pub fn chunk_coords_for_world_pos(x: f32, z: f32) -> (i32, i32) {
        ((x as i32) >> 7, (z as i32) >> 7)
    }

    /// Loads `Env/FieldXXYY.dat` for the chunk containing `(x, z)` and verifies `cdata`.
    #[rustfmt::skip]
    pub fn load_chunk_for_world_pos(vfs: &AssetVfs, cdata: Option<&ChecksumMatrix>, x: f32, z: f32) -> LoadResult<Self> {
        let (cx, cy) = Self::chunk_coords_for_world_pos(x, z);
        Self::load_chunk(vfs, cdata, cx, cy)
    }

    /// Loads `Env/Field{cx:02}{cy:02}.dat` from `vfs` and verifies `cdata.bin` when provided.
    pub fn load_chunk(vfs: &AssetVfs, cdata: Option<&ChecksumMatrix>, cx: i32, cy: i32) -> LoadResult<Self> {
        Self::from_field_dat_bytes(&vfs.read(&format!("Env/Field{cx:02}{cy:02}.dat"))?, cx, cy, cdata)
    }

    /// Decodes a `Field*.dat` byte buffer (safe 28B/36B tail handling) and classifies houses & trees.
    pub fn from_field_dat_bytes(bytes: &[u8], cx: i32, cy: i32, cdata: Option<&ChecksumMatrix>) -> LoadResult<Self> {
        let offset = [(cx as f32) * 128.0, (cy as f32) * 128.0];
        let parsed = parse_field_objects(bytes, offset);
        if let Some(matrix) = cdata {
            verify_field_object_checksum(matrix, cx, cy, parsed.raw_checksum)?;
        }
        #[rustfmt::skip]
        let mut out = Self { chunk_xy: [cx, cy], raw_checksum: parsed.raw_checksum, roof_fade_opacity: 0.35, ..Default::default() };
        parse_field_objects_soa(bytes, offset, &mut out.soa);
        out.roles = Vec::with_capacity(parsed.records.len());
        for (idx, rec) in parsed.records.iter().enumerate() {
            if let Some(ht) = resolve_house_type(rec.obj_type) {
                out.roles.push(ObjRole::House(out.houses.len()));
                let wm_id = resolve_house_water_index(rec.obj_type);
                #[rustfmt::skip]
                let wheels = if ht == 5 { compute_house_dual_wheel_offsets(rec.angle) } else { ([0.0; 2], [0.0; 2]) };
                #[rustfmt::skip]
                let hs = WorldHouseState { record_idx: idx, house_type: ht, water_mesh_id: wm_id, dual_wheel_offsets: wheels, ..Default::default() };
                out.houses.push(hs);
            } else if is_tree_object(rec.obj_type) {
                out.roles.push(ObjRole::Tree(out.trees.len()));
                #[rustfmt::skip]
                let ts = WorldTreeState { record_idx: idx, look: resolve_tree_look(rec.obj_type as i32, false), ..Default::default() };
                out.trees.push(ts);
            } else {
                out.roles.push(ObjRole::Static);
            }
        }
        out.records = parsed.records;
        Ok(out)
    }

    /// Loaded `[chunk_x, chunk_y]` grid coordinates.
    #[rustfmt::skip]
    pub const fn chunk_xy(&self) -> [i32; 2] { self.chunk_xy }
    /// Decoded `FieldObjectRecord` slice.
    #[rustfmt::skip]
    pub fn records(&self) -> &[FieldObjectRecord] { &self.records }
    /// Classified house structures in this chunk.
    #[rustfmt::skip]
    pub fn houses(&self) -> &[WorldHouseState] { &self.houses }
    /// Active castle/dungeon gates registered in this scene.
    #[rustfmt::skip]
    pub fn gates(&self) -> &[WorldGateInstance] { &self.gates }

    /// Registers a world gate (`item` in `0..6500`), returning its slot index.
    pub fn add_gate(&mut self, item: i16, mesh: i32, pos: [f32; 3], ang: f32, st: u8, now: u32) -> Option<usize> {
        let gid = (10_000 + self.gates.len()) as u16;
        self.upsert_gate(gid, item, mesh, pos, ang, st, now)
    }

    /// Inserts or updates a server-spawned `TMGate` (`0x026E` with `ability(34) > 0`, `D3-03`).
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_gate(
        &mut self,
        gate_id: u16,
        item: i16,
        mesh: i32,
        pos: [f32; 3],
        ang: f32,
        st: u8,
        now: u32,
    ) -> Option<usize> {
        let profile = resolve_gate_profile(item, mesh)?;
        if let Some(idx) = self.gates.iter().position(|g| g.gate_id == gate_id) {
            let g = &mut self.gates[idx];
            g.profile = profile;
            g.world_pos = pos;
            g.angle = ang;
            g.item_index = item;
            g.state = st;
            g.last_set_time_ms = now;
            g.auth = i16::from(st == GATE_STATE_OPEN);
            return Some(idx);
        }
        #[rustfmt::skip]
        let g = WorldGateInstance {
            gate_id, profile, state: st, last_set_time_ms: now, world_pos: pos, angle: ang,
            item_index: item, auth: i16::from(st == GATE_STATE_OPEN), ..Default::default()
        };
        self.gates.push(g);
        Some(self.gates.len() - 1)
    }

    /// Removes a decayed gate (`0x016F`), returning `true` if one was removed.
    pub fn remove_gate_by_id(&mut self, gate_id: u16) -> bool {
        let before = self.gates.len();
        self.gates.retain(|g| g.gate_id != gate_id);
        self.gates.len() < before
    }

    /// Stamps `object.bin` `16x16` rotated footprint masks onto `chunk.mask_data` (`TMObject::RegisterMask`,
    /// `TMObject.cpp:607-654`), giving bridges/stairs elevated walkable height and pillars/walls impassable `127` (`D3-02`).
    pub fn stamp_object_masks(
        &self,
        masks: &tmclient_assets::object_mask::ObjectMaskBank,
        chunk: &mut tmclient_world::GroundChunkSoA,
    ) {
        for rec in &self.records {
            if is_null_object(rec.obj_type) || rec.obj_type == 2 || rec.mask_index < 0 {
                continue;
            }
            let mask_idx = rec.mask_index as usize;
            if masks.cell(mask_idx, 0, 0).is_none() {
                continue;
            }
            let rev_angle = core::f32::consts::PI + rec.angle;
            let (ca, sa) = (rev_angle.cos(), rev_angle.sin());
            let mut temp = [[0_u8; 16]; 16];
            for (y, row) in temp.iter_mut().enumerate() {
                let fy = (y as f32) + 0.5 - 7.5;
                for (x, cell) in row.iter_mut().enumerate() {
                    let fx = (x as f32) + 0.5 - 7.5;
                    let intx = ((ca * fx - sa * fy) + 7.5) as i32;
                    let inty = ((sa * fx + ca * fy) + 7.5) as i32;
                    if (0..16).contains(&intx) && (0..16).contains(&inty) {
                        *cell = masks.cell(mask_idx, inty as usize, intx as usize).unwrap_or(0);
                    }
                }
            }
            let base_x = (rec.world_x - chunk.offset[0]) as i32 - 7;
            let base_y = (rec.world_y - chunk.offset[1]) as i32 - 7;
            for (y, row) in temp.iter().enumerate() {
                let gy = base_y + y as i32;
                if !(0..128).contains(&gy) {
                    continue;
                }
                for (x, &m) in row.iter().enumerate() {
                    if m == 0 {
                        continue;
                    }
                    let gx = base_x + x as i32;
                    if !(0..128).contains(&gx) {
                        continue;
                    }
                    let mut n_temp = ((rec.height / 0.1) + (3 * i32::from(m as i8)) as f32) as i32;
                    if rec.height > 0.0 {
                        n_temp += 1;
                    }
                    let clamped = n_temp.clamp(-127, 127) as i8;
                    let dst = &mut chunk.mask_data[gy as usize][gx as usize];
                    if clamped > *dst {
                        *dst = clamped;
                    }
                }
            }
        }
    }

    /// Extracts all `TMSea` (`obj_type == 2`) water patch origins & grid sizes from `Field*.dat` (`TMSea.cpp:180-187`).
    #[must_use]
    pub fn collect_sea_patches(&self) -> Vec<([f32; 3], i32, i32)> {
        self.records
            .iter()
            .filter(|r| r.obj_type == 2)
            .filter_map(|r| {
                let (gx, gy) = (r.mask_index / 2, r.texture_set_index / 2);
                (gx > 0 && gy > 0).then_some(([r.world_x, r.height, r.world_y], gx, gy))
            })
            .collect()
    }

    /// Applies `TMGate::SetState`, returning `Some(play_portcullis_sound_57)`.
    pub fn set_gate_state(&mut self, gate_idx: usize, next: u8, now_ms: u32) -> Option<bool> {
        let g = self.gates.get_mut(gate_idx)?;
        let (st, ts, snd) = transition_gate_state(g.state, next, g.profile.right_index, now_ms, g.last_set_time_ms);
        (g.state, g.last_set_time_ms, g.auth) = (st, ts, i16::from(st == GATE_STATE_OPEN));
        Some(snd)
    }

    /// Ray-picks interactive locked gates (`TMGate::IsMouseOver`).
    pub fn ray_pick_locked_gate(&self, orig: [f32; 3], dir: [f32; 3]) -> Option<usize> {
        self.gates
            .iter()
            .position(|g| hit_test_gate_ray(&g.profile, g.state, g.world_pos, g.angle, orig, dir))
    }

    /// Registers an animated harbor/ferry ship.
    pub fn add_ship(&mut self, ship: WorldShipInstance) -> usize {
        (self.ships.push(ship), self.ships.len() - 1).1
    }

    /// Steps all houses, gates, trees, ships, and static objects, emitting frustum-culled draws.
    #[rustfmt::skip]
    pub fn step_and_collect_draws<R: Fn(u32) -> f32, F: FnMut([f32; 3], f32) -> bool>(&mut self, inp: &FieldSceneStepInput, mut attr_map: Option<&mut [u8]>, mesh_radius: R, mut in_frustum: F) -> FieldSceneStepOutput {
        let (now, fp, opq) = (inp.server_time_ms, inp.focus_pos, MsaInstanceDraw::opaque);
        self.soa_batch.step_batch(now, fp);
        let (wm, mut out) = (compute_windmill_angle(now), FieldSceneStepOutput::default());
        let mut emit = |d: MsaInstanceDraw| {
            let rad = mesh_radius(d.mesh_id).max(1.0) * d.scale_hv[0].max(d.scale_hv[1]).max(1.0);
            if in_frustum(d.world_pos, rad) { out.draws.push(d); } else { out.culled_count += 1; }
        };

        for (&role, rec) in self.roles.iter().zip(&self.records) {
            if is_null_object(rec.obj_type) { continue; }
            let (pos, sc, id, ang) = ([rec.world_x, rec.height, rec.world_y], [rec.scale_h, rec.scale_v], rec.obj_type, rec.angle);
            match role {
                ObjRole::House(h_idx) => {
                    let (h, hxy, cxz, cxy) = (&mut self.houses[h_idx], [rec.world_x, rec.world_y], [inp.camera_pos[0], inp.camera_pos[2]], self.chunk_xy);
                    h.last_roof_fade = evaluate_house_roof_fade(h.house_type, inp.open_house, hxy, fp);
                    h.last_waterfall = eval_waterfall(h.house_type, id, true, now, h.last_particle_ms, hxy, ang, fp, cxz, cxy);
                    h.last_particle_ms = h.last_waterfall.next_last_particle;
                    out.waterfall_spawns += usize::from(h.last_waterfall.should_spawn);
                    if h.last_waterfall.play_sound_id > 0 { out.triggered_sounds.push(h.last_waterfall.play_sound_id); }
                    emit_house_draws((rec, h), (wm, inp.dungeon_zone, self.roof_fade_opacity), &mut emit);
                }
                ObjRole::Tree(t_idx) => {
                    let t = &mut self.trees[t_idx];
                    let eff = resolve_war_clan_tree_type(true, id, inp.war_clan).unwrap_or(id);
                    t.look = resolve_tree_look(eff as i32, inp.spring_tree);
                    t.last_frame = eval_tree(eff, t.look.0, 32, (now / 120) % 16, now, t.last_leaf_ms, [0.5; 3], inp.light_rgb, inp.back_light_rgb);
                    if t.last_frame.spawn_leaf { (t.last_leaf_ms, out.leaf_spawns) = (now, out.leaf_spawns + 1); }
                    let sway = ((now as f32) * 0.002 + rec.world_x * 0.1).sin() * 0.03;
                    let ([r, g, b], ar) = (t.last_frame.diffuse_rgb, (t.last_frame.alpha_ref as f32) / 255.0);
                    emit(opq(eff, pos, ang, sc).ypr([ang, sway, 0.0]).tex(rec.texture_set_index).blend(MsaBlendVariant::OpaqueAlphaTest, [r, g, b, 1.0], ar));
                }
                ObjRole::Static => {
                    // Match `TMObjectContainer::Load` (`TMObjectContainer.cpp:112-430`):
                    // `2` = `TMSea`, `4/6/7/343` = `TMButterFly`, `12/344` = `TMFish`, `121` = skipped,
                    // `311..=322` = `TMLeaf`, `501..=505` = torch/lamp billboards, `511..=518` = `TMLight`.
                    if matches!(id, 2 | 4 | 6 | 7 | 12 | 121 | 311..=322 | 343 | 344 | 501..=505 | 511..=518) {
                        continue;
                    }
                    if id == 506 || (520..=530).contains(&id) {
                        let c = if id == 506 { [0.42, 0.38, 0.38, 0.55] } else { [0.14, 0.20, 0.20, 0.5] };
                        emit(opq(id, pos, ang, sc).tex(rec.texture_set_index).blend(MsaBlendVariant::AdditiveBright, c, 0.0));
                        continue;
                    }
                    let lr = [inp.light_rgb[0], inp.light_rgb[1], inp.light_rgb[2], 1.0];
                    let tint = blend_lamp_ground_color(id, lr).map_or([1.0; 4], |(c, _)| argb_to_rgba_f32(c | 0xFF00_0000));
                    let (v, ar) = if is_alpha_object(id) { (MsaBlendVariant::AlphaBlend, 0.0) } else { (MsaBlendVariant::OpaqueAlphaTest, 0.5) };
                    emit(opq(id, pos, ang, sc).tex(rec.texture_set_index).blend(v, tint, ar));
                    if let Some(cid) = resolve_companion_effect_mesh(id) {
                        emit(opq(cid, pos, ang, sc).multi(1).blend(MsaBlendVariant::AdditiveBright, [1.0; 4], 0.0));
                    }
                }
            }
        }

        for g in &mut self.gates {
            let (gxz, lt, ga, gi, au) = ([g.world_pos[0], g.world_pos[2]], g.last_set_time_ms, g.angle, g.item_index, g.auth);
            g.last_step = step_gate(g.state, lt, now, gxz, ga, gi, au, Some(fp));
            (g.state, g.auth) = (g.last_step.state, g.last_step.auth);
            if let Some(amap) = attr_map.as_deref_mut() {
                stamp_gate_attr_cell(amap, gxz[0], gxz[1], g.state != GATE_STATE_OPEN && g.last_step.needs_mask_stamp);
            }
            // `TMGate.cpp:106-271`: type 1 = vertical portcullis descent, type 2 = lift, type 0 = double-leaf pivot.
            match g.profile.gate_type {
                1 => {
                    let p = [g.world_pos[0], g.world_pos[1] - g.last_step.open_angle * 2.0, g.world_pos[2]];
                    emit(opq(g.profile.right_index as u32, p, ga, [1.0, 1.0]));
                }
                2 => {
                    let p = [g.world_pos[0], g.world_pos[1] + g.last_step.open_angle * 2.0, g.world_pos[2]];
                    emit(opq(g.profile.right_index as u32, p, ga, [1.0, 1.0]));
                }
                _ => {
                    let sw = g.last_step.open_angle;
                    let has_dual = g.profile.left_index != g.profile.right_index && g.profile.left_index >= 0;
                    if has_dual {
                        let hw = g.profile.width.max(1.0) * 0.5;
                        let (ox, oz) = (ga.cos() * hw, ga.sin() * hw);
                        let pr = [g.world_pos[0] + ox, g.world_pos[1], g.world_pos[2] + oz];
                        let pl = [g.world_pos[0] - ox, g.world_pos[1], g.world_pos[2] - oz];
                        emit(opq(g.profile.right_index as u32, pr, ga + sw, [1.0, 1.0]));
                        emit(opq(g.profile.left_index as u32, pl, ga - sw, [1.0, 1.0]));
                    } else {
                        emit(opq(g.profile.right_index as u32, g.world_pos, ga + sw, [1.0, 1.0]));
                    }
                }
            }
        }

        for s in &mut self.ships {
            let (ca, ta, bob) = step_ship(s.cur_pos, s.target_pos, s.cur_angle, now, s.phase);
            s.cur_angle = ca + (ta - ca) * 0.1;
            emit(opq(s.mesh_id, [s.cur_pos[0], s.base_height + bob, s.cur_pos[1]], s.cur_angle, [1.0, 1.0]));
        }
        out
    }
}

#[rustfmt::skip]
fn emit_house_draws((rec, h): (&FieldObjectRecord, &WorldHouseState), (wm, dng, roof_alpha_cap): (f32, i32, f32), emit: &mut impl FnMut(MsaInstanceDraw)) {
    let (pos, sc, id, ang) = ([rec.world_x, rec.height, rec.world_y], [rec.scale_h, rec.scale_v], rec.obj_type, rec.angle);
    let mk = |mid, p, yaw| MsaInstanceDraw::opaque(mid, p, yaw, sc);
    let (rv, rar) = if h.last_roof_fade.alpha_blend { (MsaBlendVariant::AlphaBlend, 0.0) } else { (MsaBlendVariant::OpaqueAlphaTest, 0.5) };
    let cap = if roof_alpha_cap > 0.01 { roof_alpha_cap.clamp(0.15, 1.0) } else { 0.35 };
    let eff_alpha = if h.last_roof_fade.alpha_blend { h.last_roof_fade.proximity_alpha.min(cap) } else { h.last_roof_fade.proximity_alpha };
    let roof = |d: MsaInstanceDraw| d.tex(rec.texture_set_index).blend(rv, [1.0, 1.0, 1.0, eff_alpha], rar);
    if h.house_type == 11 {
        if h.last_roof_fade.render_roof { emit(roof(mk(id, pos, ang))); }
        return;
    }
    emit(mk(id, pos, ang).tex(rec.texture_set_index));
    match h.house_type {
        0 if h.last_roof_fade.render_roof => emit(roof(mk(id + 1, pos, ang))),
        1 => emit(mk(id + 1, [pos[0], pos[1] + 5.22, pos[2]], 0.0).ypr([ang - FRAC_PI_2, wm, FRAC_PI_2])),
        2 | 3 => emit(mk(h.water_mesh_id.max(0) as u32, pos, ang).multi(if dng != 0 && dng != 3 && dng != 4 { 7 } else { 4 }).blend(MsaBlendVariant::AlphaBlend, [0.5; 4], 0.0)),
        4 => for (dy, yaw, off) in [(0.45, -wm, 1), (2.7, -wm, 1), (2.0, wm, 2)] { emit(mk(id + off, [pos[0], pos[1] + dy, pos[2]], yaw)); },
        5 => {
            for (xy, pitch) in [(h.dual_wheel_offsets.0, wm), (h.dual_wheel_offsets.1, -wm)] {
                emit(mk(id + 1, [pos[0] + xy[0], pos[1] + 1.2, pos[2] + xy[1]], 0.0).ypr([ang - FRAC_PI_2, pitch, FRAC_PI_2]));
            }
            emit(mk(id + 2, pos, ang));
        }
        6..=9 => {
            let (off, cm) = [(1, 6), (20, 101), (32, 100), (61, 6)][(h.house_type - 6) as usize];
            emit(mk(id + off, pos, ang).multi(cm));
        }
        10 => emit(mk(id, pos, ang).multi(100).blend(MsaBlendVariant::AdditiveBright, [1.0; 4], 0.0)),
        _ => {}
    }
}

pub fn stamp_gate_attr_cell(attr_map: &mut [u8], world_x: f32, world_z: f32, blocked: bool) {
    let (nx, ny, dim) = ((world_x as i32) / 4, (world_z as i32) / 4, ATTR_MAP_DIM as i32);
    if attr_map.len() >= ATTR_MAP_BYTES && (0..dim).contains(&nx) && (0..dim).contains(&ny) {
        let cell = &mut attr_map[(ny as usize) * ATTR_MAP_DIM + (nx as usize)];
        *cell = if blocked {
            *cell | ATTR_GATE_BLOCK_MASK
        } else {
            *cell & !ATTR_GATE_BLOCK_MASK
        };
    }
}
