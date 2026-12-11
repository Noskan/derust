//! Terrain-draped `TMShade` shadow & foot-aura quads, dropped ground item manager
//! (`0x026E` `MSG_CreateItem` / `0x016F` `MSG_DecayItem`), and `FaunaBatchSoA` ambient fauna
//! stepper (**Phase 3 — Wave 18 Part B**).

#![forbid(unsafe_code)]

use core::f32::consts::{FRAC_PI_2, TAU};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_color::{COLOR_BASE_BLUE, get_item_color_soa, get_mesh_index_soa};
use tmclient_common::item_sanc::{get_item_color_effect, get_item_sanc, get_item_ten_color};
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{Item, ItemListEntry};
use tmclient_entities::fauna_batch::FaunaBatchSoA;
use tmclient_entities::fauna_soa::{
    ButterflyStepInput, FishStepInput, build_shade_indices, compute_dust_burst_offset, compute_leaf_alpha,
    compute_shade_counts, compute_shade_fade_color, compute_shade_grid_origin, project_shade_vertex_uv,
    step_drop_heights,
};
use tmclient_entities::ground_item::{
    GroundItemClassifyInput, classify_ground_item, format_ground_coin_label, is_valid_item_index,
};
use tmclient_entities::ground_item_render::{
    GroundItemRenderInput, GroundItemRenderOutput, resolve_ground_item_render,
};
use tmclient_entities::human_lifecycle::resolve_human_shade_spec;
use tmclient_net::header::PacketHeader;

use super::{ActorId, FieldActor, GroundDropVisual, ProjectedShadowQuad, Ray3D};
use crate::bootstrap::cp1252_to_string;

/// Ground-item spawn (`0x026E`) and decay/pickup removal (`0x016F`) opcodes.
pub const OPCODE_CREATE_ITEM: u16 = 0x026E;
pub const OPCODE_DECAY_ITEM: u16 = 0x016F;

/// Exact `24 B` GPU vertex (`FVF 322` `RDLVERTEX` layout: `pos` `12 B` + `uv` `8 B` + `color` `4 B`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadeVertexFvf322 {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color_argb: u32,
}

/// Drifting ambient leaf particle evaluated with `TMLeaf::Render` distance fade.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AmbientLeaf {
    pub pos_xyz: [f32; 3],
    pub vel_xyz: [f32; 3],
    pub floor_y: f32,
    pub reset_top_y: f32,
    pub alpha: f32,
}

/// Periodic ambient dust emitter (`TMDust`) stepped via `compute_dust_burst_offset`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AmbientDustMote {
    pub origin_xz: [f32; 2],
    pub dust_type: i32,
    pub last_burst_ms: u32,
    pub active_offset_xz: [f32; 2],
}

/// 10-droplet cave/roof water drip bank (`TMDrop`) stepped via `step_drop_heights`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AmbientWaterDropBank {
    pub origin_xyz: [f32; 3],
    pub ceiling_height: f32,
    pub heights: [f32; 10],
    pub speeds: [f32; 10],
    pub last_splash_mask: u16,
}

/// Unified manager for terrain-conformed `TMShade` shadow/foot-aura quads, dropped ground
/// items, and `FaunaBatchSoA` ambient wildlife.
#[derive(Debug, Clone, Default)]
pub struct FieldEnvironmentEntities {
    pub shade_vertices: Vec<ShadeVertexFvf322>,
    pub shade_indices: Vec<u16>,
    pub shadow_quads: Vec<ProjectedShadowQuad>,
    pub ground_drops: Vec<GroundDropVisual>,
    pub fauna_soa: FaunaBatchSoA,
    pub leaves: Vec<AmbientLeaf>,
    pub dust_motes: Vec<AmbientDustMote>,
    pub water_drop_banks: Vec<AmbientWaterDropBank>,
    pub torch_glows: Vec<[f32; 3]>,
}

impl FieldEnvironmentEntities {
    /// Creates an empty [`FieldEnvironmentEntities`] pre-reserved for `cap` actors/fauna.
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            shade_vertices: Vec::with_capacity(cap * 16),
            shade_indices: Vec::with_capacity(cap * 54),
            shadow_quads: Vec::with_capacity(cap * 2),
            ground_drops: Vec::with_capacity(cap),
            fauna_soa: FaunaBatchSoA::with_capacity(cap),
            ..Self::default()
        }
    }

    /// Generates terrain-draped `24 B` [`ShadeVertexFvf322`] shadow and celestial/+15 foot-aura
    /// triangle grids for all visible actors, conformed to `sample_height(x, z)`.
    pub fn rebuild_actor_shadows_and_auras<'a, I, F>(&mut self, actors: I, now_ms: u32, dng: i32, mut sh: F)
    where
        I: IntoIterator<Item = &'a FieldActor>,
        F: FnMut(f32, f32) -> f32,
    {
        self.shade_vertices.clear();
        self.shade_indices.clear();
        self.shadow_quads.clear();
        let (_, scol) = compute_shade_fade_color(0, 0, [0xFF; 4], false, false, dng, true);
        for a in actors.into_iter().filter(|a| !a.hide) {
            let (eq, [px, pz]) = (&a.resolved_equip, [a.world_pos[0], a.world_pos[2]]);
            if let Some((g, tex)) = resolve_human_shade_spec(a.skin_mesh_type, eq.look.helm_mesh, eq.mount.mounted) {
                self.push_shade((Some(a.id), false, scol), [g, tex], [px, pz, a.yaw_rad, 0.05], &mut sh);
            }
            if a.god_cos || eq.sanc_info.sanc.iter().copied().max().unwrap_or(0) >= 12 {
                let tint = [[0x55, 0xFF, 0xD8, 0x68], [0x66, 0xFF, 0xD0, 0x20]][usize::from(a.god_cos)];
                let (_, acol) = compute_shade_fade_color(now_ms % 2_000, 2_000, tint, true, false, dng, false);
                let pose = [px, pz, (now_ms as f32 * 0.002) % TAU, 0.08];
                self.push_shade((Some(a.id), true, acol), [3, 2], pose, &mut sh);
            }
        }
    }

    fn push_shade(
        &mut self,
        (id, add, col): (Option<ActorId>, bool, u32),
        [gn, tex]: [i32; 2],
        [px, pz, ang, lift]: [f32; 4],
        sh: &mut impl FnMut(f32, f32) -> f32,
    ) {
        let (g, v_cnt, i_cnt) = compute_shade_counts(gn);
        if self.shade_vertices.len().saturating_add(v_cnt) > usize::from(u16::MAX) {
            return;
        }
        let (nx, ny) = compute_shade_grid_origin(px, pz, gn);
        let (fv, fi, side) = (self.shade_vertices.len(), self.shade_indices.len(), g + 1);
        self.shade_vertices.extend((0..v_cnt).map(|c| {
            let [ix, iz] = [nx + (c % side) as i32, ny + (c / side) as i32];
            let (vx, vz) = (ix as f32 * 2.0, iz as f32 * 2.0);
            let (tu, tv) = project_shade_vertex_uv(px, pz, vx, vz, gn, ang);
            ShadeVertexFvf322 {
                pos: [vx, sh(vx, vz) + lift, vz],
                uv: [tu, tv],
                color_argb: col,
            }
        }));
        let mut local_idx = vec![0_u16; i_cnt];
        let (written, base_v) = (build_shade_indices(g, &mut local_idx), fv as u16);
        self.shade_indices
            .extend(local_idx[..written].iter().map(|&i| base_v.saturating_add(i)));
        let mut q = ProjectedShadowQuad::default();
        (q.owner_actor, q.grid_num, q.texture_index) = (id, g, tex);
        (q.additive_bright, q.diffuse_argb) = (add, col);
        (q.first_vertex, q.vertex_count, q.first_index, q.index_count) = (fv, v_cnt, fi, written);
        self.shadow_quads.push(q);
    }

    /// Processes `0x026E` (`MSG_CreateItem`) or `0x016F` (`MSG_DecayItem`), returning an optional
    /// drop SFX ID (`44`, `45`, `48`, or `306`) when a newly dropped item spawns.
    pub fn on_packet<F: FnMut(f32, f32) -> f32>(
        &mut self,
        pkt: &[u8],
        items: &[ItemListEntry],
        soa: Option<&ItemTableSoA>,
        tpl: &str,
        mut sh: F,
    ) -> Option<i32> {
        let hdr = PacketHeader::decode(pkt).ok()?;
        match hdr.msg_type {
            OPCODE_CREATE_ITEM if pkt.len() >= 32 => {
                let gx = u16::from_le_bytes([pkt[12], pkt[13]]);
                let gy = u16::from_le_bytes([pkt[14], pkt[15]]);
                let item_id = u16::from_le_bytes([pkt[16], pkt[17]]);
                let item = Item::from_le_bytes(pkt[18..26].try_into().ok()?);
                (item.index > 0 && is_valid_item_index(item.index)).then_some(())?;
                let ab = |k| get_item_ability(items, &item, k);
                let entry = items.get(item.index as usize).copied().unwrap_or_default();
                let ab38 = ab(38) as i16;
                let mut ci = GroundItemClassifyInput::default();
                let bcol = soa.map_or(COLOR_BASE_BLUE, |s| get_item_color_soa(s, Some(&item)));
                (ci.base_text_color, ci.item_index) = (bcol, item.index);
                (ci.raw_sanc, ci.item_grade, ci.item_unique) = (get_item_sanc(&item) as i16, entry.grade, entry.unique);
                (ci.color_effect, ci.item_type, ci.hp_ability) =
                    (get_item_color_effect(&item) as i16, ab38, ab(4) as i16);
                (ci.ten_color, ci.ab_coin_hi, ci.ab_coin_lo) =
                    (get_item_ten_color(&item) as u8, ab(36) as u8, ab(37) as u8);
                (ci.ab_guild_hi, ci.ab_guild_lo) = (ab(56) as u8, ab(57) as u8);
                let cls = classify_ground_item(&ci);
                let m_soa = soa
                    .map_or(i32::from(entry.index_mesh), |s| get_mesh_index_soa(s, item.index))
                    .max(0) as u32;
                let is_1607 = entry.index_mesh == 1607;
                let obj_ty = if is_1607 { 1607 } else { m_soa };
                let (mi, ti) = (i32::from(entry.index_mesh), i32::from(entry.index_texture));
                let meta = [item.index, ab38, cls.multi_texture, cls.legend_type];
                let ren = eval_drop_render(obj_ty, [mi, ti], meta, [0.8; 3], false);
                let coin_lbl = (ab38 == 2).then(|| format_ground_coin_label(cls.coin_amount, tpl));
                let label = coin_lbl.unwrap_or_else(|| cp1252_to_string(&entry.name));
                let (wx, wz) = (f32::from(gx) + 0.5, f32::from(gy) + 0.5);
                let (bh, rot) = (sh(wx, wz) + 0.1, if is_1607 { 1 } else { pkt[26] as i8 });
                let mut drop = GroundDropVisual::default();
                (drop.item_id, drop.grid_xy, drop.item, drop.obj_type) = (item_id, [gx, gy], item, obj_ty);
                (drop.item_type, drop.mesh_index, drop.texture_index) = (ab38, mi, ti);
                (drop.world_pos, drop.base_height, drop.spin_yaw_rad) =
                    ([wx, bh + ren.height_offset, wz], bh, f32::from(rot) * FRAC_PI_2);
                (drop.label_text, drop.classify, drop.render) = (label, cls, ren);
                if let Some(ex) = self.ground_drops.iter_mut().find(|d| d.item_id == item_id) {
                    *ex = drop;
                } else {
                    self.ground_drops.push(drop);
                }
                let sfx = match (ab38, item.index) {
                    (2, _) => 44,
                    (_, 412 | 413 | 419 | 420 | 4141) => 48,
                    (_, 747) => 306,
                    _ => 45,
                };
                (pkt[29] == 1).then_some(sfx)
            }
            OPCODE_DECAY_ITEM if pkt.len() >= 16 => {
                let tid = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) as u16;
                self.ground_drops.retain(|d| d.item_id != tid);
                None
            }
            _ => None,
        }
    }

    /// Steps dropped ground item spin/bobbing transforms and mouse-over material emissive highlights.
    pub fn step_ground_drops(&mut self, now_ms: u32, dt_sec: f32, hovered_id: Option<u16>, rgb: [f32; 3]) {
        let ok = dt_sec.is_finite() && dt_sec > 0.0;
        let spin_step = if ok { dt_sec * 1.5 } else { 0.0 };
        for d in &mut self.ground_drops {
            if d.classify.bonus_effect != 0
                || d.classify.has_special_billboard != 0
                || d.render.is_special_737_mesh != 0
            {
                d.spin_yaw_rad = (d.spin_yaw_rad + spin_step) % TAU;
                d.bob_offset_y = ((now_ms as f32 * 0.004) + f32::from(d.item_id)).sin() * 0.05;
            } else {
                d.bob_offset_y = 0.0;
            }
            let meta = [
                d.item.index,
                d.item_type,
                d.classify.multi_texture,
                d.classify.legend_type,
            ];
            let (mt, hov) = ([d.mesh_index, d.texture_index], hovered_id == Some(d.item_id));
            d.render = eval_drop_render(d.obj_type, mt, meta, rgb, hov);
            d.world_pos[1] = d.base_height + d.render.height_offset + d.bob_offset_y;
        }
    }

    /// Picks the closest dropped ground item hit by `ray` (`TMItem::IsMouseOver` bounds).
    #[must_use]
    pub fn pick_ground_drop(&self, ray: &Ray3D) -> Option<u16> {
        let mut best: Option<(u16, f32)> = None;
        for d in &self.ground_drops {
            if d.item.index <= 0 || d.obj_type == 405 {
                continue;
            }
            let (rxz, ry, [px, py, pz]) = (
                d.render.pick_radius_xz.max(0.2),
                d.render.pick_radius_y.max(0.2),
                d.world_pos,
            );
            if let Some(dist) = ray.intersect_aabb([px - rxz, py, pz - rxz], [px + rxz, py + ry, pz + rxz])
                && best.is_none_or(|(_, bd)| dist < bd)
            {
                best = Some((d.item_id, dist));
            }
        }
        best.map(|(id, _)| id)
    }

    /// Expires ground drops farther than `max_dist` meters (`18.0 m` in `TMItem`, `D3-11`).
    pub fn expire_distant_drops(&mut self, player_xz: [f32; 2], max_dist: f32) {
        let max_sq = max_dist * max_dist;
        self.ground_drops.retain(|d| {
            let dx = d.world_pos[0] - player_xz[0];
            let dz = d.world_pos[2] - player_xz[1];
            dx * dx + dz * dz <= max_sq
        });
    }

    /// Populates ambient butterflies (`4/6/7/343`), fish (`12/344`), falling leaves (`311..=322`),
    /// and torch/lamp glow billboards (`501..=505, 511..=518`) from loaded `Field*.dat` records (`D3-10`, `D3-13`).
    pub fn populate_ambient_from_field_records(&mut self, records: &[tmclient_world::FieldObjectRecord]) {
        self.fauna_soa = FaunaBatchSoA::with_capacity(64);
        self.leaves.clear();
        self.torch_glows.clear();
        let (mut bfly_cnt, mut fish_cnt) = (0_usize, 0_usize);
        for (i, rec) in records.iter().enumerate() {
            match rec.obj_type {
                4 | 6 | 7 | 343 if bfly_cnt < 24 => {
                    let inp = ButterflyStepInput {
                        motion_type: if rec.obj_type == 7 { 3 } else { (i % 3) as i32 },
                        circle_speed: 1.1,
                        particle_h: 2.0,
                        particle_v: 0.45,
                        anchor_xyz: [rec.world_x, rec.height + 0.8, rec.world_y],
                        ..ButterflyStepInput::default()
                    };
                    self.fauna_soa.push_butterfly(&inp);
                    bfly_cnt += 1;
                }
                12 | 344 if fish_cnt < 24 => {
                    let inp = FishStepInput {
                        phase_seed: (i * 17) as u32 % 100,
                        motion_type: (i % 3) as i32,
                        scale: 1.0,
                        circle_speed: 0.8,
                        particle_h: 2.5,
                        start_xyz: [rec.world_x, rec.height, rec.world_y],
                        ..FishStepInput::default()
                    };
                    self.fauna_soa.push_fish(&inp);
                    fish_cnt += 1;
                }
                311..=322 if self.leaves.len() < 36 => {
                    self.leaves.push(AmbientLeaf {
                        pos_xyz: [rec.world_x, rec.height + 3.5 + ((i % 5) as f32) * 0.4, rec.world_y],
                        vel_xyz: [0.22 * (((i % 3) as f32) - 1.0), -0.55, 0.18],
                        floor_y: rec.height + 0.1,
                        reset_top_y: rec.height + 5.2,
                        alpha: 1.0,
                    });
                }
                501..=505 | 511..=518 if self.torch_glows.len() < 48 => {
                    self.torch_glows.push([rec.world_x, rec.height + 2.1, rec.world_y]);
                }
                _ => {}
            }
        }
    }

    /// Appends a butterfly instance to the underlying [`FaunaBatchSoA`].
    pub fn push_butterfly(&mut self, inp: &ButterflyStepInput) {
        self.fauna_soa.push_butterfly(inp);
    }

    /// Appends a fish instance to the underlying [`FaunaBatchSoA`].
    pub fn push_fish(&mut self, inp: &FishStepInput) {
        self.fauna_soa.push_fish(inp);
    }

    /// Steps all ambient fauna (`FaunaBatchSoA` butterflies/fish, leaves, dust motes, and water drops).
    pub fn step_ambient_fauna(&mut self, server_time_ms: u32, dt_ms: u32, cam_pos: [f32; 3]) {
        self.fauna_soa.step_butterflies(server_time_ms);
        self.fauna_soa.step_fishes(server_time_ms);
        let dt_s = (dt_ms as f32) * 0.001;
        for leaf in &mut self.leaves {
            for (p, &v) in leaf.pos_xyz.iter_mut().zip(&leaf.vel_xyz) {
                *p += v * dt_s;
            }
            if leaf.pos_xyz[1] <= leaf.floor_y {
                leaf.pos_xyz[1] = leaf.reset_top_y;
            }
            let (dx, dy, dz) = (
                leaf.pos_xyz[0] - cam_pos[0],
                leaf.pos_xyz[1] - cam_pos[1],
                leaf.pos_xyz[2] - cam_pos[2],
            );
            leaf.alpha = compute_leaf_alpha(dx * dx + dy * dy + dz * dz).unwrap_or(0.0);
        }
        for (idx, mote) in self.dust_motes.iter_mut().enumerate() {
            let (iv, off) =
                compute_dust_burst_offset(mote.dust_type, (idx % 5) as i32, ((server_time_ms / 250) % 7) as i32);
            if server_time_ms.wrapping_sub(mote.last_burst_ms) >= iv {
                (mote.last_burst_ms, mote.active_offset_xz) = (server_time_ms, off);
            }
        }
        for bank in &mut self.water_drop_banks {
            bank.last_splash_mask = step_drop_heights(&mut bank.heights, &bank.speeds, dt_ms);
            for (bit, h) in bank.heights.iter_mut().enumerate() {
                if (bank.last_splash_mask & (1 << bit)) != 0 {
                    *h = bank.ceiling_height;
                }
            }
        }
    }
}

fn eval_drop_render(
    obj_ty: u32,
    [mi, ti]: [i32; 2],
    [idx, ity, mt, leg]: [i16; 4],
    rgb: [f32; 3],
    hov: bool,
) -> GroundItemRenderOutput {
    let mut ri = GroundItemRenderInput::default();
    (ri.obj_type, ri.mesh_index, ri.texture_index, ri.ground_rgb) = (obj_ty, mi, ti, rgb);
    (ri.item_index, ri.item_type, ri.multi_texture, ri.legend_type) = (idx, ity, mt, leg);
    (ri.ability_38, ri.mouse_over) = (ity, u8::from(hov));
    resolve_ground_item_render(&ri)
}
