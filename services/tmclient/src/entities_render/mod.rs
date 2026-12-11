//! Pure-Rust 3D field entity descriptors, overhead HUD labels, `+9..+15`/Anct bone-aura
//! attachments, terrain-draped `TMShade` shadow quads, ground item visuals, and 3D ray-AABB
//! mouse-over picking (**Phase 3 — Wave 18 Part B**).

#![forbid(unsafe_code)]

pub mod actors_arena;
pub mod preview_3d;
pub mod shadows_drops_fauna;

use tmclient_common::types::{Item, MAX_EQUIP, Score};
use tmclient_entities::ground_item::{GroundItemClassifyOutput, GroundItemRenderOutput};
use tmclient_entities::human_auras::{RefineAuraInput, clamp_bone_slot, resolve_refine_aura};
use tmclient_entities::{human_emitters::*, human_lifecycle::*};
use tmclient_scene::{human_look::ResolvedHumanEquip, human_move::HumanMoveState, pkt_wire::resolve_guild_mark_meta};

use crate::widgets::{ScreenRect, TextAlign, UiDrawPrimitive, trim_nul_bytes};

pub use actors_arena::{ActorFrameStepReport, FieldActorsArena, FieldPacketCtx};
pub use preview_3d::{CharSelectPreview3D, SlotPreview3DDescriptor};
pub use shadows_drops_fauna::{FieldEnvironmentEntities, ShadeVertexFvf322};

/// Mouse-over silhouette edge ARGB colors matching `TMHuman_Animation.cpp:327-358`.
pub const EDGE_COLOR_MERCHANT_OR_TRADE: u32 = 0x8800_FF00;
pub const EDGE_COLOR_PARTY: u32 = 0x88FF_00FF;
pub const EDGE_COLOR_GUILD_ALLY: u32 = 0x8800_FFFF;
pub const EDGE_COLOR_NEUTRAL_OR_TOWN: u32 = 0x88FF_FFFF;
pub const EDGE_COLOR_HOSTILE: u32 = 0x88FF_0000;

/// Strongly-typed network and arena entity identifier (`1..1000` players, `>= 1000` NPCs/monsters).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActorId(pub u16);

impl ActorId {
    /// Returns `true` when the ID belongs to the player range (`1..1000`).
    #[must_use]
    pub const fn is_player(self) -> bool {
        self.0 > 0 && self.0 < 1000
    }
}

/// Resolved `+9..+15`, Anct, Legend, ColorEffect, or monster eye/breath bone-aura attachment.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BoneAuraAttachment {
    pub actor_id: ActorId,
    pub part_or_bone_slot: u8,
    pub is_bone_billboard: bool,
    pub effect_tex_index: i32,
    pub glow_argb: u32,
    pub effective_sanc: u8,
    pub effective_legend: u8,
    pub modulate_2x: bool,
    pub additive_bright: bool,
    pub size_xy: [f32; 2],
}

/// Overhead 2D nameplate, guild badge, auto-trade title, PK/Chaos tint, and HP bar state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActorOverheadHud {
    pub actor_id: ActorId,
    pub world_head_xyz: [f32; 3],
    pub display_name_cp1252: Vec<u8>,
    pub nick_cp1252: Vec<u8>,
    pub trade_title_cp1252: Vec<u8>,
    pub chat_bubble_cp1252: Vec<u8>,
    pub name_color_argb: u32,
    pub chaos_border: bool,
    pub guild_id: u16,
    pub guild_mark_meta: Option<(i32, i32, i32, i16)>,
    pub hp_ratio: f32,
    pub hp_bar_color_argb: u32,
    pub mount_hp_ratio: Option<f32>,
}

impl ActorOverheadHud {
    /// Builds an [`ActorOverheadHud`] snapshot for a visible [`FieldActor`].
    #[must_use]
    pub fn from_actor(a: &FieldActor) -> Self {
        let eq = &a.resolved_equip;
        let st = resolve_chaos_name_color(a.chaos_level, u32::from(a.id.0));
        let (hp, mhp) = (a.score.hp.max(0) as u32, a.score.max_hp.max(1) as u32);
        let (num, den) = if a.big_hp.1 > 0 { a.big_hp } else { (hp, mhp) };
        let shop = a.is_trade_mannequin || (!a.id.is_player() && is_merchant_entity(a.score.merchant, eq.head_index));
        let ally = a.is_local_player || a.is_party || shop || (a.id.is_player() && a.chaos_level >= 10);
        let nm = split_summon_name(&a.name).unwrap_or_else(|| trim_nul_bytes(&a.name));
        let mut h = Self::default();
        (h.actor_id, h.world_head_xyz) = (a.id, [a.world_pos[0], a.pick_aabb().1[1] + 0.25, a.world_pos[2]]);
        (h.display_name_cp1252, h.nick_cp1252, h.trade_title_cp1252) = (
            nm.to_vec(),
            trim_nul_bytes(&a.nick).to_vec(),
            trim_nul_bytes(&a.trade_desc).to_vec(),
        );
        if let Some((bub, _)) = &a.chat_bubble {
            h.chat_bubble_cp1252 = bub.clone();
        }
        (h.name_color_argb, h.chaos_border, h.guild_id) = (st.color_argb, st.border_action == 1, a.guild);
        h.guild_mark_meta = resolve_guild_mark_meta(a.guild, a.guild_level);
        h.hp_ratio = (num as f32 / den.max(1) as f32).clamp(0.0, 1.0);
        h.hp_bar_color_argb = if ally { 0xFF00_EE44 } else { 0xFFEE_2222 };
        h.mount_hp_ratio = (eq.mount.mounted > 0 && eq.mount.mount_max_hp > 0)
            .then(|| (eq.mount.mount_hp.max(0) as f32 / eq.mount.mount_max_hp as f32).clamp(0.0, 1.0));
        h
    }

    /// Emits 2D HUD draw primitives (HP/mount bars, nameplate, guild mark emblem, nickname/title,
    /// AutoTrade banner, and overhead speech bubble) anchored at projected screen coordinates `screen_xy`.
    pub fn emit_2d_primitives(&self, [sx, sy]: [f32; 2], out: &mut Vec<UiDrawPrimitive>) {
        if self.trade_title_cp1252.is_empty() {
            let bars = [(-8.0, 5.0, self.hp_ratio, self.hp_bar_color_argb)]
                .into_iter()
                .chain(self.mount_hp_ratio.map(|mr| (-2.0, 3.0, mr, 0xFFFF_AA22)));
            for (dy, h, ratio, fill) in bars {
                out.push(UiDrawPrimitive::ProgressBar {
                    dst_rect: ScreenRect::new(sx - 26.0, sy + dy, 52.0, h),
                    ratio: ratio.clamp(0.0, 1.0),
                    fill_color_argb: fill,
                    bg_color_argb: 0xAA18_1818,
                    style: 1,
                    texture_set: -1,
                });
            }
        }
        let r0 = ScreenRect::new(sx - 70.0, sy - 24.0, 140.0, 14.0);
        let mut next_top_y = sy - 24.0;
        if let Some((g_id, sub_g, _ch, medal)) = self.guild_mark_meta
            && self.trade_title_cp1252.is_empty()
        {
            // Render 16x12 guild mark crest to the left of the character nameplate (`TMHuman_Render.cpp:1194`).
            let name_half_w = ((self.display_name_cp1252.len() as f32) * 3.5).clamp(18.0, 62.0);
            let gx = sx - name_half_w - 20.0;
            let gy = sy - 23.0;
            let h = (g_id.wrapping_mul(2654435761_u32 as i32) as u32) ^ ((sub_g as u32) << 8);
            let crest_col = 0xFF00_0000
                | (((h & 0x7F) + 0x60) << 16)
                | ((((h >> 8) & 0x7F) + 0x60) << 8)
                | (((h >> 16) & 0x7F) + 0x60);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(gx, gy, 16.0, 12.0),
                color_argb: 0xFF12_1620,
            });
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(gx + 1.0, gy + 1.0, 14.0, 10.0),
                color_argb: crest_col,
            });
            if medal > 0 {
                out.push(UiDrawPrimitive::SolidRect {
                    dst_rect: ScreenRect::new(gx + 4.0, gy + 3.0, 8.0, 6.0),
                    color_argb: if medal >= 2 { 0xFFFF_DD44 } else { 0xFFD8_E4F0 },
                });
            }
        }
        if self.chaos_border {
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: r0,
                color_argb: 0x66FF_0000,
            });
        }
        if !self.display_name_cp1252.is_empty() {
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: r0,
                text_cp1252: self.display_name_cp1252.clone(),
                color_argb: self.name_color_argb,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
        }
        if !self.nick_cp1252.is_empty() {
            next_top_y -= 15.0;
            let rn = ScreenRect::new(sx - 74.0, next_top_y, 148.0, 14.0);
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: rn,
                text_cp1252: self.nick_cp1252.clone(),
                color_argb: 0xFFFF_FFAA,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
        }
        if !self.trade_title_cp1252.is_empty() {
            next_top_y -= 18.0;
            let r1 = ScreenRect::new(sx - 78.0, next_top_y, 156.0, 16.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: r1,
                color_argb: 0xCC10_2438,
            });
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: r1,
                text_cp1252: self.trade_title_cp1252.clone(),
                color_argb: 0xFFFF_EE88,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
        }
        if !self.chat_bubble_cp1252.is_empty() {
            // Overhead speech bubble (`TMHuman_Render.cpp:1766-1810`): auto-sized rounded box + tail.
            let len = self.chat_bubble_cp1252.len();
            let bw = if len >= 41 {
                236.0
            } else {
                (len as f32 * 6.4 + 22.0).clamp(56.0, 236.0)
            };
            let bh = if len >= 41 { 40.0 } else { 22.0 };
            let by = next_top_y - bh - 6.0;
            let bx = sx - bw * 0.5;
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(bx - 1.0, by - 1.0, bw + 2.0, bh + 2.0),
                color_argb: 0xCC99_B4D8,
            });
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(bx, by, bw, bh),
                color_argb: 0xDD10_1828,
            });
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: ScreenRect::new(sx - 3.0, by + bh, 6.0, 4.0),
                color_argb: 0xDD10_1828,
            });
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: ScreenRect::new(bx + 4.0, by + 2.0, bw - 8.0, bh - 4.0),
                text_cp1252: self.chat_bubble_cp1252.clone(),
                color_argb: 0xFFFF_FFFF,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
        }
    }
}

/// Complete arena-managed state of a spawned player, shop mannequin, NPC, or monster.
#[derive(Debug, Clone, Default)]
pub struct FieldActor {
    pub id: ActorId,
    pub is_local_player: bool,
    pub is_trade_mannequin: bool,
    pub is_party: bool,
    pub is_summon: bool,
    pub hide: bool,
    pub god_cos: bool,
    pub name: [u8; 16],
    pub nick: [u8; 26],
    pub trade_desc: [u8; 24],
    pub chat_bubble: Option<(Vec<u8>, u32)>,
    pub score: Score,
    pub s_equip: [u16; MAX_EQUIP],
    pub affect: [u16; 32],
    pub guild: u16,
    pub guild_level: u8,
    pub chaos_level: u8,
    pub class_id: i32,
    pub skin_mesh_type: i32,
    pub weapon_types: [i32; 2],
    pub scale: f32,
    pub world_pos: [f32; 3],
    pub yaw_rad: f32,
    pub yaw_interp: [f32; 3],
    pub timers_ms: [u32; 4],
    pub death_state: (i32, i8),
    pub motion: i32,
    pub anim_timing: ([i32; 2], [u32; 2]),
    /// Previous `(clip_index, frame_offset, transition_start_ms)` for 10-tick Slerp blend (`D7-16`).
    pub last_anim_clip: Option<(usize, u32, u32)>,
    pub last_sfx_key: Option<(i32, u32)>,
    pub big_hp: (u32, u32),
    pub resolved_equip: ResolvedHumanEquip,
    pub move_state: HumanMoveState,
}

impl FieldActor {
    /// Returns `true` when this actor has active Stealth/Shadow invisibility (`affect_type == 28`).
    #[must_use]
    pub fn is_stealthed(&self) -> bool {
        self.hide || self.affect.iter().any(|&w| (w >> 8) == 28)
    }

    /// Returns `true` when this actor stands inside the Noatun Castle siege zone (`TMHuman::IsInCastleZone`).
    #[must_use]
    pub fn in_castle_zone(&self) -> bool {
        let (x, y) = (self.world_pos[0], self.world_pos[2]);
        (1024.0..1152.0).contains(&x) && (1664.0..1792.0).contains(&y)
    }

    /// Returns `true` when this actor can be targeted by 3D mouse ray picking.
    #[must_use]
    pub fn is_pickable(&self) -> bool {
        self.death_state.0 == 0 && self.death_state.1 == 0 && !self.is_stealthed()
    }

    /// Context-aware pickability (`TMHuman_Render.cpp:531-606`, `D3-08`): allows Foema Resurrection
    /// (`active_skill == 31`) to target dead players, while hiding stealthed non-party enemies unless `has_jewel_glasses`.
    #[must_use]
    pub fn is_pickable_with_skill(&self, active_skill: i32, has_jewel_glasses: bool) -> bool {
        let is_dead = self.death_state.0 != 0 || self.death_state.1 != 0 || self.move_state.is_dead;
        if is_dead {
            return active_skill == 31 && self.id.is_player();
        }
        if self.is_stealthed() && !self.is_local_player && !self.is_party && !has_jewel_glasses {
            return false;
        }
        true
    }

    /// Computes the world-space `[min_xyz, max_xyz]` picking AABB from `PICK_SIZE_TABLE[100]`,
    /// expanding hitboxes for giant bosses (`2888`/`2889` / `big_hp`, `D3-08`).
    #[must_use]
    pub fn pick_aabb(&self) -> ([f32; 3], [f32; 3]) {
        let [bw, bh] = human_pick_size(self.skin_mesh_type, false);
        let ok = self.scale.is_finite() && self.scale > 0.0;
        let s = if ok { self.scale } else { 1.0 };
        let (mut hxz, mut hy) = ((bw * s).max(0.35), (bh * s).max(0.8));
        let face_idx = self.s_equip[0] & 0x0FFF;
        if matches!(face_idx, 2888 | 2889) || self.big_hp.1 > 0 {
            hxz = (hxz * 1.6).max(1.2);
            hy = (hy * 1.4).max(2.6);
        }
        if self.resolved_equip.mount.mounted > 0 {
            let [mw, mh] = human_pick_size(self.resolved_equip.mount.skin_mesh_type, false);
            let ms = self.resolved_equip.mount.scale.max(0.5);
            (hxz, hy) = (hxz.max(mw * ms * 0.65), hy + (mh * ms * 0.45).max(0.5));
        }
        let [px, py, pz] = self.world_pos;
        ([px - hxz, py, pz - hxz], [px + hxz, py + hy, pz + hxz])
    }

    /// Appends `+9..+15`/Anct/Legend part sheens and monster eye-fire/breath bone attachments.
    pub fn collect_bone_auras(&self, out: &mut Vec<BoneAuraAttachment>) {
        let (eq, lk, hid) = (&self.resolved_equip, &self.resolved_equip.look, u8::from(self.hide));
        let (si, ci) = (&eq.sanc_info, &eq.color_info);
        let m_aura = (eq.mount.mounted > 0 && eq.mount.sanc.sanc0 > 0).then_some((8_u8, eq.mount.sanc.sanc0, 0, 0, 1));
        let eq_iter = si.sanc.iter().zip(&si.legend).zip(&ci.sanc).enumerate();
        for (slot, sanc, leg, col, is_m) in eq_iter.map(|(i, ((&s, &l), &c))| (i as u8, s, l, c, 0)).chain(m_aura) {
            let mut ri = RefineAuraInput::default();
            (ri.sanc_level, ri.legend_type, ri.color_effect) = (sanc, leg, col);
            (ri.is_mount, ri.god_cos, ri.is_shadow_or_hidden) = (is_m, u8::from(self.god_cos && is_m == 0), hid);
            let r = resolve_refine_aura(&ri);
            if r.enable_multi_tex != 0 {
                let mut b = BoneAuraAttachment::default();
                (b.actor_id, b.part_or_bone_slot, b.effect_tex_index) = (self.id, slot, r.effect_tex_index);
                (b.glow_argb, b.effective_sanc, b.modulate_2x) = (r.glow_argb, r.effective_sanc, r.modulate_2x != 0);
                (b.effective_legend, b.additive_bright) = (r.effective_legend, is_m != 0 || r.effective_sanc >= 9);
                out.push(b);
            }
        }
        let mut ei = EyeFireSetupInput::default();
        (ei.class_id, ei.scale, ei.mantua, ei.legend) = (self.class_id, self.scale, eq.mantua, eq.legend);
        (ei.face_mesh, ei.face_skin, ei.helm_mesh, ei.left_mesh) =
            (lk.face_mesh, lk.face_skin, lk.helm_mesh, lk.left_mesh);
        let eye = resolve_eye_fire_setup(&ei);
        let mut push_bb = |raw_b: i32, tex: i32, glow: u32, add: bool, sz: [f32; 2]| {
            let slot = if raw_b == 255 { 0 } else { clamp_bone_slot(raw_b) as u8 };
            let mut b = BoneAuraAttachment::default();
            (b.actor_id, b.part_or_bone_slot, b.is_bone_billboard) = (self.id, slot, true);
            (b.effect_tex_index, b.glow_argb, b.additive_bright, b.size_xy) = (tex, glow, add, sz);
            out.push(b);
        };
        let e_sz = eye.size_x.iter().zip(&eye.size_y);
        for (k, ((&tex, &bone), (&sx, &sy))) in eye.tex_index.iter().zip(&eye.bone_slot).zip(e_sz).enumerate() {
            if (eye.active_mask & (1 << k)) != 0 {
                push_bb(i32::from(bone), i32::from(tex), eye.color_argb, true, [sx, sy]);
            }
        }
        let mut bi = MonsterBreathInput::default();
        (bi.class_id, bi.motion, bi.scale, bi.device_fps) = (self.class_id, self.motion, self.scale, 60.0);
        (bi.face_mesh, bi.face_skin, bi.coat_mesh) = (lk.face_mesh, lk.face_skin, lk.coat_mesh);
        (bi.costume, bi.mantua) = (eq.costume, eq.mantua);
        let br = resolve_monster_breath(&bi);
        if br.particle_count > 0 {
            let (b0, add) = (i32::from(br.bone_base_slot), br.alpha_bright != 0);
            push_bb(b0, br.tex_index, br.color_argb, add, [br.base_scale; 2]);
        }
        // `D7-07` (`TMHuman_Effects.cpp:72-304`): Arch/Celestial soul orbs (`m_pSoul`),
        // weapon `+9..+15` hand enchants, and mount `+9..+15` hoof fire bone attachments.
        if !self.hide && (self.god_cos || matches!(lk.face_mesh, 40 | 64 | 80)) {
            let orb_col = if lk.face_mesh == 80 {
                0xCC88_DDFF
            } else if lk.face_mesh == 64 {
                0xCCFF_CC66
            } else {
                0xCCFF_E088
            };
            push_bb(6, 56, orb_col, true, [0.42 * self.scale, 0.42 * self.scale]);
        }
        if !self.hide {
            if eq.mount.mounted > 0 && eq.mount.sanc.sanc0 >= 9 {
                push_bb(0, 33, 0xCCFF_7722, true, [0.55, 0.45]);
            }
            let [rh_b, lh_b] = crate::skin_render::hand_bone_pair(self.skin_mesh_type.max(0) as usize);
            for (slot_idx, bone_id) in [(6_usize, rh_b), (7_usize, lh_b)] {
                let s = si.sanc[slot_idx];
                if s >= 9 && bone_id > 0 {
                    let glow = match s {
                        13..=15 => 0xDDFF_8844,
                        11..=12 => 0xCC77_CCFF,
                        _ => 0xAAFF_EE88,
                    };
                    let mut b = BoneAuraAttachment::default();
                    (b.actor_id, b.part_or_bone_slot, b.is_bone_billboard) = (self.id, bone_id.min(99) as u8, true);
                    (b.effect_tex_index, b.glow_argb, b.additive_bright, b.size_xy) = (56, glow, true, [0.32, 0.32]);
                    out.push(b);
                }
            }
        }
    }
}

/// Terrain-draped `TMShade` shadow or celestial foot-aura slice inside `FieldEnvironmentEntities`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProjectedShadowQuad {
    pub owner_actor: Option<ActorId>,
    pub grid_num: usize,
    pub texture_index: i32,
    pub additive_bright: bool,
    pub diffuse_argb: u32,
    pub first_vertex: usize,
    pub vertex_count: usize,
    pub first_index: usize,
    pub index_count: usize,
}

/// Visual transform, multi-texture glow, label, and ray-pick bounds for a dropped ground item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GroundDropVisual {
    pub item_id: u16,
    pub grid_xy: [u16; 2],
    pub item: Item,
    pub item_type: i16,
    pub mesh_index: i32,
    pub texture_index: i32,
    pub obj_type: u32,
    pub world_pos: [f32; 3],
    pub base_height: f32,
    pub spin_yaw_rad: f32,
    pub bob_offset_y: f32,
    pub label_text: String,
    pub classify: GroundItemClassifyOutput,
    pub render: GroundItemRenderOutput,
}

/// World-space 3D picking ray (`GetPickRayVector` equivalent) for actor and ground-item hit tests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray3D {
    pub origin: [f32; 3],
    pub dir: [f32; 3],
}

impl Ray3D {
    /// Constructs a normalized [`Ray3D`] from `origin` and `dir`.
    #[must_use]
    pub fn new(origin: [f32; 3], dir: [f32; 3]) -> Self {
        let lsq = dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2];
        let mut r = Self { origin, dir };
        if lsq.is_finite() && lsq > 1e-12 {
            r.dir = dir.map(|c| c / lsq.sqrt());
        }
        r
    }

    /// Slab ray-AABB intersection returning the closest hit distance `t >= 0.0`, or `None` on miss.
    #[must_use]
    pub fn intersect_aabb(&self, min: [f32; 3], max: [f32; 3]) -> Option<f32> {
        let (mut t0, mut t1) = (0.0_f32, f32::INFINITY);
        for ((&o, &d), (&lo, &hi)) in self.origin.iter().zip(&self.dir).zip(min.iter().zip(&max)) {
            if ![o, d, lo, hi].into_iter().all(f32::is_finite) || (d.abs() <= 1e-8 && (o < lo || o > hi)) {
                return None;
            }
            if d.abs() > 1e-8 {
                let (a, b) = ((lo - o) / d, (hi - o) / d);
                (t0, t1) = (t0.max(a.min(b)), t1.min(a.max(b)));
            }
        }
        (t0 <= t1 && t1 >= 0.0 && t0.is_finite()).then_some(t0)
    }
}

/// Resolves the mouse-over silhouette edge highlight color (`TMHuman_Animation.cpp:327-358`).
#[must_use]
pub fn resolve_hover_edge_color(t: &FieldActor, local: Option<&FieldActor>, ally_g: u16, town: bool) -> u32 {
    let m = t.score.merchant & 0xF;
    let shop = t.is_trade_mannequin
        || (!t.id.is_player() && (m == 15 || is_merchant_entity(t.score.merchant, t.resolved_equip.head_index)));
    let ally = t.guild != 0 && (local.is_some_and(|me| me.guild == t.guild) || (ally_g != 0 && t.guild == ally_g));
    let neut = town || (t.id.is_player() && t.chaos_level >= 10);
    let col = match (shop, t.is_party, ally, neut) {
        (true, ..) => EDGE_COLOR_MERCHANT_OR_TRADE,
        (_, true, ..) => EDGE_COLOR_PARTY,
        (_, _, true, _) => EDGE_COLOR_GUILD_ALLY,
        (_, _, _, true) => EDGE_COLOR_NEUTRAL_OR_TOWN,
        _ => EDGE_COLOR_HOSTILE,
    };
    let foe = m == 15 && local.is_some_and(|me| matches!((me.resolved_equip.mantua, t.resolved_equip.mantua), (a, b) if a > 0 && a != 3 && b > 0 && b != a));
    if foe { EDGE_COLOR_HOSTILE } else { col }
}

/// Picks the closest non-local [`FieldActor`] intersected by `ray` with Resurrection (skill 31)
/// and stealth awareness, returning `(ActorId, edge_color_argb)` (`D3-08`).
#[must_use]
pub fn pick_hovered_actor_with_skill<'a, I>(
    r: &Ray3D,
    xs: I,
    me: Option<&FieldActor>,
    g: u16,
    t: bool,
    active_skill: i32,
    has_jewel_glasses: bool,
) -> Option<(ActorId, u32)>
where
    I: IntoIterator<Item = &'a FieldActor>,
{
    let (lid, mut best) = (me.map(|a| a.id), None::<(&FieldActor, f32)>);
    for a in xs
        .into_iter()
        .filter(|a| Some(a.id) != lid && a.is_pickable_with_skill(active_skill, has_jewel_glasses))
    {
        let (lo, hi) = a.pick_aabb();
        if let Some(d) = r.intersect_aabb(lo, hi)
            && best.is_none_or(|(_, bd)| d < bd)
        {
            best = Some((a, d));
        }
    }
    best.map(|(p, _)| (p.id, resolve_hover_edge_color(p, me, g, t)))
}

/// Picks the closest living non-local [`FieldActor`] intersected by `ray`, returning `(ActorId, edge_color_argb)`.
#[must_use]
pub fn pick_hovered_actor<'a, I>(r: &Ray3D, xs: I, me: Option<&FieldActor>, g: u16, t: bool) -> Option<(ActorId, u32)>
where
    I: IntoIterator<Item = &'a FieldActor>,
{
    pick_hovered_actor_with_skill(r, xs, me, g, t, -1, false)
}
