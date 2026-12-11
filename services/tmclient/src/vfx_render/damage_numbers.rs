//! Floating `TMFont3` combat damage/crit/miss/heal projector (`FloatingDamageArena`) and
//! top-level `VfxSceneManager` uniting `EffectsArena19`, `SkillsVfxDirector24`, and inbound
//! `0x0367`/`0x039D`/`0x039E` (`MSG_Attack*`) & `0x0338`/`0x03B2` wire packet decoders.

#![forbid(unsafe_code)]

use core::f32::consts::PI;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::types::SpellEntry;
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_wire::decode_attack_wire;
use tmclient_vfx::billboard_trajectory::clamp_u8_from_f32;

use super::{
    VfxDrawBatch, VfxVertexGpu,
    effects_19::{ArrowSpawnSpec, EffectFamily19, EffectSpawnSpec, EffectsArena19, SwSwingSpawnSpec},
    skills_24::{SkillCastRequest, SkillsVfxDirector24, VisualSkill24},
};
use crate::{
    bootstrap::cp1252_to_string,
    camera::Camera3D,
    widgets::{ScreenRect, TextAlign, UiDrawPrimitive, trim_nul_bytes},
};

/// Multi-target combat packet opcode (`MSG_Attack`, `168` bytes).
pub const OPCODE_ATTACK_MULTI: u16 = 0x0367;
/// Single-target combat packet opcode (`MSG_AttackOne`, `72` bytes).
pub const OPCODE_ATTACK_ONE: u16 = 0x039D;
/// Dual-target piercing combat packet opcode (`MSG_AttackTwo`, `80` bytes).
pub const OPCODE_ATTACK_TWO: u16 = 0x039E;
/// Server mob-kill confirmation opcode (`MSG_CNFMobKill`, `32` bytes).
pub const OPCODE_CNF_MOB_KILL: u16 = 0x0338;
/// Server party/evoker summon prompt opcode (`MSG_ReqSummon`, `32` bytes).
pub const OPCODE_REQ_SUMMON: u16 = 0x03B2;

/// Visual classification of a floating `TMFont3` combat indicator (`UITextureSet` `137..=141` + `TMFont2` fallback).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[rustfmt::skip]
pub enum FloatingDamageKind {
    #[default] TextFallback = 0, NormalHit = 1, EnemyHit = 2, MagicHit = 3,
    Heal = 4, Critical = 5, DoubleCritical = 6, Miss = 7, ExpGain = 8, CpLoss = 9,
}

impl FloatingDamageKind {
    /// Returns `(ui_texture_set_index, base_scale, default_argb)` matching `TMFont3.cpp:29-52`.
    #[must_use]
    #[rustfmt::skip]
    pub const fn style_params(self) -> (Option<usize>, f32, u32) {
        match self {
            Self::TextFallback => (None, 1.0, 0xFFFF_FFFF),
            Self::NormalHit => (Some(137), 0.60, 0xFFFF_EE66),
            Self::EnemyHit => (Some(138), 0.70, 0xFFFF_5544),
            Self::MagicHit => (Some(139), 0.70, 0xFF77_CCFF),
            Self::Heal => (Some(140), 0.70, 0xFF55_FF88),
            Self::Critical => (Some(141), 1.10, 0xFFFF_AA22),
            Self::DoubleCritical => (Some(141), 0.85, 0xFFFF_6622),
            Self::Miss => (Some(137), 0.65, 0xFFCC_CCDD),
            Self::ExpGain => (None, 1.0, 0xFFFF_DD44),
            Self::CpLoss => (None, 1.0, 0xFFFF_4466),
        }
    }
}

/// Active floating combat damage/heal/miss number tracked in 3D world space.
#[derive(Debug, Clone, PartialEq)]
#[rustfmt::skip]
pub struct FloatingDamageEntry {
    pub world_origin: [f32; 3], pub text: String, pub kind: FloatingDamageKind,
    pub color_argb: u32, pub create_ms: u32, pub life_ms: u32, pub dir: i16,
}

/// Bounds-checked decoded `MSG_CNFMobKill` (`0x0338`, `32` bytes) payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[rustfmt::skip]
pub struct DecodedMobKillPacket { pub header_id: u16, pub fake_exp: i32, pub killed_mob: u16, pub killer: u16, pub exp: i64 }

/// Bounds-checked decoded `MSG_ReqSummon` (`0x03B2`, `32` bytes) payload.
#[derive(Debug, Clone, PartialEq, Eq)]
#[rustfmt::skip]
pub struct DecodedReqSummonPacket { pub header_id: u16, pub result: i32, pub summoner_name: String }

/// Decodes a `32`-byte `MSG_CNFMobKill` (`0x0338`) wire slice (`TMFieldScene_Packets.cpp:1247`).
#[must_use]
pub fn decode_cnf_mob_kill_wire(pkt: &[u8]) -> Option<DecodedMobKillPacket> {
    let hdr = PacketHeader::decode(pkt).ok()?;
    (hdr.msg_type == OPCODE_CNF_MOB_KILL && pkt.len() >= 32).then_some(())?;
    Some(DecodedMobKillPacket {
        header_id: hdr.id,
        fake_exp: i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]),
        killed_mob: u16::from_le_bytes([pkt[16], pkt[17]]),
        killer: u16::from_le_bytes([pkt[18], pkt[19]]),
        exp: i64::from_le_bytes(pkt[24..32].try_into().ok()?),
    })
}

/// Decodes a `32`-byte `MSG_ReqSummon` (`0x03B2`) wire slice (`TMFieldScene_Packets.cpp:460`).
#[must_use]
pub fn decode_req_summon_wire(pkt: &[u8]) -> Option<DecodedReqSummonPacket> {
    let hdr = PacketHeader::decode(pkt).ok()?;
    (hdr.msg_type == OPCODE_REQ_SUMMON && pkt.len() >= 32).then_some(())?;
    let mut raw_name = [0_u8; 16];
    raw_name.copy_from_slice(&pkt[16..32]);
    raw_name[15] = 0;
    Some(DecodedReqSummonPacket {
        header_id: hdr.id,
        result: i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]),
        summoner_name: cp1252_to_string(trim_nul_bytes(&raw_name)),
    })
}

/// Arena stepping and projecting 3D `TMFont3` floating combat numbers into 2D [`UiDrawPrimitive`]s.
#[derive(Debug, Clone, Default)]
pub struct FloatingDamageArena {
    entries: Vec<FloatingDamageEntry>,
}

impl FloatingDamageArena {
    /// Creates an empty [`FloatingDamageArena`] pre-allocated for `cap` numbers.
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            entries: Vec::with_capacity(cap),
        }
    }

    /// Number of active floating combat numbers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no floating combat numbers are active.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Borrows all active floating combat damage entries.
    #[must_use]
    pub fn entries(&self) -> &[FloatingDamageEntry] {
        &self.entries
    }

    /// Spawns a formatted combat damage, heal, critical, or miss number anchored at `world_pos`.
    #[rustfmt::skip]
    pub fn spawn_damage(&mut self, world_pos: [f32; 3], amount: i32, kind: FloatingDamageKind, delay_ms: u32, now_ms: u32) {
        let (_, _, color_argb) = kind.style_params();
        let text = match kind {
            FloatingDamageKind::Miss => "m".to_owned(),
            FloatingDamageKind::Heal => format!("+{}", amount.abs()),
            FloatingDamageKind::Critical | FloatingDamageKind::DoubleCritical => format!("C{}", amount.abs()),
            _ => amount.abs().to_string(),
        };
        let dir = ((self.entries.len() % 3) as i16) + 1;
        self.entries.push(FloatingDamageEntry { world_origin: world_pos, text, kind, color_argb, create_ms: now_ms.saturating_add(delay_ms), life_ms: 1400, dir });
    }

    /// Spawns a floating `"Exp +N"` popup above the player (`D5-09`).
    pub fn spawn_exp_popup(&mut self, world_pos: [f32; 3], exp_delta: i64, now_ms: u32) {
        if exp_delta <= 0 {
            return;
        }
        let (_, _, color_argb) = FloatingDamageKind::ExpGain.style_params();
        self.entries.push(FloatingDamageEntry {
            world_origin: [world_pos[0], world_pos[1] + 2.2, world_pos[2]],
            text: format!("Exp +{exp_delta}"),
            kind: FloatingDamageKind::ExpGain,
            color_argb,
            create_ms: now_ms,
            life_ms: 1600,
            dir: 1,
        });
    }

    /// Spawns a floating `"Cp -N"` Chaos Point loss popup above the player (`D5-09`).
    pub fn spawn_cp_popup(&mut self, world_pos: [f32; 3], cp_loss: i32, now_ms: u32) {
        if cp_loss == 0 {
            return;
        }
        let (_, _, color_argb) = FloatingDamageKind::CpLoss.style_params();
        self.entries.push(FloatingDamageEntry {
            world_origin: [world_pos[0], world_pos[1] + 2.4, world_pos[2]],
            text: format!("Cp -{}", cp_loss.abs()),
            kind: FloatingDamageKind::CpLoss,
            color_argb,
            create_ms: now_ms,
            life_ms: 1600,
            dir: 2,
        });
    }

    /// Appends a custom [`FloatingDamageEntry`].
    pub fn push(&mut self, entry: FloatingDamageEntry) {
        self.entries.push(entry);
    }

    /// Advances parabolic rise, crit pop scale, and alpha fade at `now_ms`, projecting visible
    /// numbers via [`Camera3D::project_world_to_screen`] into [`UiDrawPrimitive`]s.
    #[rustfmt::skip]
    pub fn step_and_project(&mut self, now_ms: u32, cam: &Camera3D, [vp_w, vp_h]: [f32; 2], atlas: Option<&UiTextureAtlas>) -> Vec<UiDrawPrimitive> {
        let mut out = Vec::new();
        self.entries.retain(|e| now_ms < e.create_ms || now_ms.wrapping_sub(e.create_ms) < e.life_ms.max(1));
        for e in &self.entries {
            if now_ms < e.create_ms { continue; }
            let p = (now_ms.wrapping_sub(e.create_ms) as f32) / (e.life_ms.max(1) as f32);
            let is_crit = matches!(e.kind, FloatingDamageKind::Critical | FloatingDamageKind::DoubleCritical);
            let vis_p = ((p - 0.15).max(0.0) / 0.85).clamp(0.0, 1.0);
            let alpha = clamp_u8_from_f32(if vis_p >= 0.8 { 1.0 - ((vis_p - 0.8) / 0.2) } else { 1.0 } * 255.0);
            if alpha == 0 { continue; }
            let (set_opt, mut base_scale, _) = e.kind.style_params();
            if is_crit && vis_p < 0.25 { base_scale += (0.25 - vis_p) * 2.0; }
            let curr_scale = if is_crit { (p * PI).sin().max(0.35) * base_scale } else { (p + 0.2) * base_scale };
            let (rise_y, drift_x) = ((1.6 * p) - (0.55 * p * p), match e.dir { 2 => -0.35 * p, 3 => 0.35 * p, _ => 0.0 });
            let Some([sx, sy, nz]) = cam.project_world_to_screen([e.world_origin[0] + drift_x, e.world_origin[1] + rise_y, e.world_origin[2]], vp_w, vp_h) else { continue };
            if !(0.0..=1.0).contains(&nz) { continue; }
            let screen_y = sy - (p * if is_crit { 32.0 } else { 24.0 });
            let (fw, fc) = ((u32::from(alpha) << 24) | 0x00FF_FFFF, (u32::from(alpha) << 24) | (e.color_argb & 0x00FF_FFFF));
            if let (Some(at), Some(set_idx)) = (atlas, set_opt) && emit_tmfont3_sprites(at, (set_idx, is_crit), &e.text, ([sx, screen_y], curr_scale, fw), &mut out) {
                continue;
            }
            let disp = if e.kind == FloatingDamageKind::Miss { "MISS" } else { e.text.trim_start_matches('C') };
            let w = (disp.len().max(2) as f32) * 10.0 * curr_scale.max(0.8);
            out.push(UiDrawPrimitive::TextLabel { dst_rect: ScreenRect::new(sx - w * 0.5, screen_y - 10.0, w, 20.0), text_cp1252: disp.as_bytes().to_vec(), color_argb: fc, shadow: true, align: TextAlign::Center, check_zero: false });
        }
        out
    }
}

#[rustfmt::skip]
fn emit_tmfont3_sprites(atlas: &UiTextureAtlas, (set_idx, is_crit): (usize, bool), text: &str, ([cx, cy], scale, color_argb): ([f32; 2], f32, u32), out: &mut Vec<UiDrawPrimitive>) -> bool {
    let Some(coords) = atlas.get_set(set_idx).filter(|c| !c.is_empty()) else { return false };
    let glyphs: Vec<(usize, u8)> = text.bytes().take(11).filter_map(|b| {
        let sub = match b {
            b'0'..=b'9' => Some((b - b'0') as usize), b'+' => Some(10), b'm' | b'E' => Some(11),
            b'-' => Some(12), b':' => Some(13), b'?' => Some(if set_idx == 137 { 14 } else if set_idx == 140 { 12 } else { 11 }),
            // `D5-09`: `Set 141` (`Critical`) has only 12 glyphs (0..11) in real WYD assets (`10`/`11` is the crit star/C badge).
            b'C' => Some(if coords.len() > 15 { 15 } else if set_idx == 141 && coords.len() > 10 { 10 } else { 0 }),
            _ => None,
        }?;
        (sub < coords.len()).then_some((sub, b))
    }).collect();
    if glyphs.is_empty() { return false; }
    let total_w: f32 = glyphs.iter().map(|&(i, _)| (coords[i].width.max(1) as f32) * scale).sum();
    let mut cur_x = cx - total_w * 0.5;
    for (sub_idx, ch) in glyphs {
        let c = coords[sub_idx];
        let (gw, gh, kern) = ((c.width.max(1) as f32) * scale, (c.height.max(1) as f32) * scale, if ch == b'1' && !is_crit { -3.0 } else { 0.0 });
        out.push(UiDrawPrimitive::SpriteQuad {
            texture_index: c.texture_index, src_rect: [c.start_x, c.start_y, c.width, c.height],
            dst_rect: ScreenRect::new(cur_x + (c.dest_x as f32) + kern, cy + (c.dest_y as f32) - gh * 0.5, gw, gh), color_argb,
        });
        cur_x += gw;
    }
    true
}

/// Outcome report returned by [`VfxSceneManager::on_packet`].
#[derive(Debug, Clone, Default, PartialEq)]
#[rustfmt::skip]
pub struct VfxPacketOutcome { pub handled: bool, pub spawned_damage_count: usize, pub triggered_skill: Option<VisualSkill24>, pub sfx_ids: Vec<i32> }

/// Per-frame GPU + 2D UI + audio bundle produced by [`VfxSceneManager::step_frame`].
#[derive(Debug, Clone, Default)]
#[rustfmt::skip]
pub struct VfxFrameOutput {
    pub vertices: Vec<VfxVertexGpu>, pub batches: Vec<VfxDrawBatch>,
    pub ui_primitives: Vec<UiDrawPrimitive>, pub screen_quads_2d: Vec<([f32; 4], u32, Option<usize>)>,
    pub sfx_ids: Vec<i32>,
}

/// Top-level Wave 19 VFX coordinator uniting [`EffectsArena19`], [`SkillsVfxDirector24`], and [`FloatingDamageArena`].
#[derive(Debug, Clone, Default)]
pub struct VfxSceneManager {
    /// Unified 19-family `TMEffect*` + sword-swing + `TMArrow` runtime.
    pub effects: EffectsArena19,
    /// 24-family visual skill director.
    pub skills: SkillsVfxDirector24,
    /// Floating 3D-projected `TMFont3` combat damage arena.
    pub damage_numbers: FloatingDamageArena,
    /// Latest summoner character name received via `0x03B2` (`MSG_ReqSummon`).
    pub last_summoner_name: Option<String>,
}

impl VfxSceneManager {
    /// Creates a pre-allocated [`VfxSceneManager`].
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            effects: EffectsArena19::with_capacity(cap),
            skills: SkillsVfxDirector24::with_capacity(cap),
            damage_numbers: FloatingDamageArena::with_capacity(cap),
            last_summoner_name: None,
        }
    }

    /// Decodes inbound `0x0367`/`0x039D`/`0x039E` (`MSG_Attack*`), `0x0338` (`MSG_CNFMobKill`),
    /// and `0x03B2` (`MSG_ReqSummon`) packets into spells, weapon swings, SFX, and floating numbers.
    pub fn on_packet(
        &mut self,
        pkt: &[u8],
        now_ms: u32,
        actor_pos: impl Fn(u16) -> Option<[f32; 3]>,
    ) -> VfxPacketOutcome {
        self.on_packet_with_context(pkt, now_ms, None, &[], actor_pos)
    }

    /// Context-aware inbound VFX packet handler distinguishing heals (`instance_type == 6`),
    /// misses (`-3`/`-4`), `double_critical` (`& 1` Double, `& 2` Critical, `& 3` DoubleCritical),
    /// red `EnemyHit` on `local_actor_id`, and skipping duplicate local cast VFX on server echo.
    pub fn on_packet_with_context(
        &mut self,
        pkt: &[u8],
        now_ms: u32,
        local_actor_id: Option<u16>,
        spells: &[SpellEntry],
        actor_pos: impl Fn(u16) -> Option<[f32; 3]>,
    ) -> VfxPacketOutcome {
        if let Some(atk) = decode_attack_wire(pkt) {
            let mut out = VfxPacketOutcome {
                handled: true,
                ..Default::default()
            };
            let start =
                actor_pos(atk.attacker_id).unwrap_or([f32::from(atk.pos_x) + 0.5, 1.0, f32::from(atk.pos_y) + 0.5]);
            let first_tid = atk.dam.first().map(|d| d.target_id).filter(|&id| id != 0);
            let target = first_tid.and_then(&actor_pos).unwrap_or([
                f32::from(atk.target_x) + 0.5,
                1.0,
                f32::from(atk.target_y) + 0.5,
            ]);
            // Skip re-spawning local cast/swing VFX on server echo (`FlagLocal == 0`) since the client
            // already triggered cast VFX when sending the attack packet (`TMFieldScene_PacketAttack.cpp:204`).
            let skip_local_echo_cast = local_actor_id == Some(atk.attacker_id) && atk.flag_local == 0;
            if !skip_local_echo_cast {
                if matches!(atk.skill_index, 151..=153 | 104 | 105) {
                    // `D7-08` (`TMHuman_Effects.cpp:1351`): ranged weapon / arrow skills spawn `TMArrow`.
                    let p_type = if (151..=153).contains(&atk.skill_index) {
                        i32::from(atk.skill_index)
                    } else {
                        151
                    };
                    self.effects.spawn_arrow(ArrowSpawnSpec {
                        start_pos: [start[0], start[1] + 1.1, start[2]],
                        target_pos: [target[0], target[1] + 1.0, target[2]],
                        arc_height: 0.75,
                        proj_type: p_type,
                        level: i32::from(atk.skill_parm).clamp(0, 8),
                        start_ms: now_ms,
                    });
                    out.triggered_skill = Some(VisualSkill24::Pierce);
                    out.sfx_ids.push(152);
                } else if atk.skill_index == 79 {
                    // `D7-08` (`TMHuman_Effects.cpp:1283-1349`): Huntress multi-arrow barrage spawns 3..6 `TMArrow`s.
                    for i in 0..3_u32 {
                        let ang = (i as f32) * (core::f32::consts::TAU / 3.0);
                        let (s, c) = ang.sin_cos();
                        self.effects.spawn_arrow(ArrowSpawnSpec {
                            start_pos: [start[0] + c * 0.45, start[1] + 1.15, start[2] + s * 0.45],
                            target_pos: [target[0], target[1] + 1.0, target[2]],
                            arc_height: 0.65,
                            proj_type: 151,
                            level: i as i32 + 3,
                            start_ms: now_ms.saturating_add(i * 80),
                        });
                    }
                    out.triggered_skill = Some(VisualSkill24::Pierce);
                    out.sfx_ids.push(152);
                } else if atk.skill_index >= 0 {
                    let skill = VisualSkill24::from_skill_index(atk.skill_index);
                    if skill == VisualSkill24::MeteorStorm {
                        // `D7-17`: summon full 5-meteor staggered `MeteorStorm` volley!
                        let sfx =
                            self.skills
                                .cast_meteor_volley(target, now_ms, atk.skill_index == 110, &mut self.effects);
                        out.triggered_skill = Some(skill);
                        out.sfx_ids.extend(sfx);
                    } else if atk.skill_index == 45 {
                        // `D7-17`: `TMSkillHeavenDust` starlight barrage!
                        let sfx = self.skills.cast_heaven_dust(target, now_ms, &mut self.effects);
                        out.triggered_skill = Some(skill);
                        out.sfx_ids.extend(sfx);
                    } else {
                        let rep = self.skills.cast_skill(
                            SkillCastRequest {
                                skill,
                                level: i32::from(atk.skill_parm).max(0),
                                start_pos: start,
                                target_pos: target,
                                caster_id: Some(atk.attacker_id),
                                target_id: first_tid,
                                owner_xy: [start[0], start[2]],
                                owner_height: start[1],
                                start_ms: now_ms,
                                fps: 60.0,
                            },
                            &mut self.effects,
                        );
                        out.triggered_skill = Some(skill);
                        out.sfx_ids.extend(rep.sfx_ids);
                    }
                    // `D7-08`: AoE attacks with multiple targets spawn hit VFX on ALL `atk.dam[1..target_count]`!
                    for extra in atk
                        .dam
                        .iter()
                        .take(atk.target_count)
                        .skip(1)
                        .filter(|d| d.target_id != 0)
                    {
                        if let Some(epos) = actor_pos(extra.target_id) {
                            let col = match skill {
                                VisualSkill24::Heal | VisualSkill24::HolyTouch => 0xFF66_FFAA,
                                VisualSkill24::Blizzard | VisualSkill24::IceSpear => 0xFF88_DDFF,
                                VisualSkill24::Poison => 0xFF55_FF66,
                                VisualSkill24::ThunderBolt | VisualSkill24::ChainLightning => 0xFFAA_DDFF,
                                _ => 0xFFFF_AA44,
                            };
                            self.effects.spawn_particle_burst(
                                [epos[0], epos[1] + 0.9, epos[2]],
                                5,
                                2.0,
                                [now_ms, 550],
                                Some(56),
                                Some(col),
                            );
                        }
                    }
                } else if (target[0] - start[0]).powi(2) + (target[2] - start[2]).powi(2) > 12.25 {
                    self.effects.spawn_arrow(ArrowSpawnSpec {
                        start_pos: [start[0], start[1] + 1.1, start[2]],
                        target_pos: [target[0], target[1] + 1.0, target[2]],
                        arc_height: 0.9,
                        proj_type: 151,
                        level: 1,
                        start_ms: now_ms,
                    });
                    out.sfx_ids.push(152);
                } else {
                    // `D7-09`: orient `TMEffectSWSwing` along attacker->target yaw and drive `step_sw_swing_ribbon`!
                    let yaw = (target[2] - start[2]).atan2(target[0] - start[0]);
                    let sw = self.effects.spawn_sw_swing(SwSwingSpawnSpec {
                        owner_id: Some(atk.attacker_id),
                        start_ms: now_ms,
                        ..Default::default()
                    });
                    let mut effect_mat = crate::skin_render::IDENTITY_MAT4;
                    (effect_mat[12], effect_mat[13], effect_mat[14]) = (start[0], start[1] + 1.1, start[2]);
                    for (slot_i, sweep) in [-0.75_f32, -0.25, 0.25, 0.75].into_iter().enumerate() {
                        let a = yaw + sweep;
                        let (s, c) = a.sin_cos();
                        self.effects.push_swing_sample(
                            sw,
                            [start[0] + c * 0.45, start[1] + 1.0, start[2] + s * 0.45],
                            [start[0] + c * 1.75, start[1] + 1.35, start[2] + s * 1.75],
                        );
                        let rot = crate::skin_render::mat4_rotation_ypr_d3d(a, 0.0, 0.0);
                        self.effects.step_swing_slerp_frame(
                            sw,
                            now_ms.saturating_add(slot_i as u32 * 30),
                            slot_i,
                            rot,
                            effect_mat,
                        );
                    }
                    out.sfx_ids.push(151);
                }
            }
            let is_heal_skill = atk.skill_index >= 0
                && spells
                    .get(atk.skill_index as usize)
                    .is_some_and(|sp| sp.instance_type == 6);
            let is_double = (atk.double_critical & 1) != 0;
            let is_crit = (atk.double_critical & 2) != 0;
            for (idx, d) in atk
                .dam
                .iter()
                .take(atk.target_count)
                .filter(|d| d.target_id != 0)
                .enumerate()
            {
                let tpos = actor_pos(d.target_id).unwrap_or(target);
                let anchor = [tpos[0], tpos[1] + 2.0, tpos[2]];
                let delay = (idx as u32) * 80;
                // Wire convention (`TMFieldScene_PacketAttack.cpp:1623,1652-1654`):
                // `-3`/`-4` = Miss, `instance_type == 6` or `<= -6` = Heal.
                if d.damage == -3 || d.damage == -4 || d.damage == 0 {
                    self.damage_numbers
                        .spawn_damage(anchor, 0, FloatingDamageKind::Miss, delay, now_ms);
                    out.spawned_damage_count += 1;
                } else if is_heal_skill || d.damage <= -6 {
                    self.damage_numbers
                        .spawn_damage(anchor, d.damage.abs(), FloatingDamageKind::Heal, delay, now_ms);
                    out.spawned_damage_count += 1;
                } else {
                    let is_enemy_hit = local_actor_id == Some(d.target_id);
                    let kind = if is_double && is_crit {
                        FloatingDamageKind::DoubleCritical
                    } else if is_crit {
                        FloatingDamageKind::Critical
                    } else if is_enemy_hit {
                        FloatingDamageKind::EnemyHit
                    } else if atk.skill_index >= 0 {
                        FloatingDamageKind::MagicHit
                    } else {
                        FloatingDamageKind::NormalHit
                    };
                    if is_double && d.damage > 1 {
                        let half = d.damage / 2;
                        self.damage_numbers.spawn_damage(anchor, half, kind, delay, now_ms);
                        self.damage_numbers
                            .spawn_damage(anchor, d.damage - half, kind, delay + 140, now_ms);
                        out.spawned_damage_count += 2;
                    } else {
                        self.damage_numbers.spawn_damage(anchor, d.damage, kind, delay, now_ms);
                        out.spawned_damage_count += 1;
                    }
                }
            }
            return out;
        }
        if let Some(mk) = decode_cnf_mob_kill_wire(pkt) {
            let kpos = actor_pos(mk.killer).unwrap_or([0.0, 1.0, 0.0]);
            let dpos = actor_pos(mk.killed_mob).unwrap_or(kpos);
            self.effects.spawn_effect(
                EffectSpawnSpec::new(EffectFamily19::EffectCharge, kpos, 0xFFFF_FFFF, [now_ms, 1000])
                    .with_owner(Some(mk.killer)),
            );
            self.effects.spawn_effect(
                EffectSpawnSpec::new(EffectFamily19::EffectGold, dpos, 0xFFFF_DD44, [now_ms, 900]).with_end([
                    dpos[0] + 0.8,
                    dpos[1],
                    dpos[2] + 0.6,
                ]),
            );
            return VfxPacketOutcome {
                handled: true,
                sfx_ids: vec![154],
                ..Default::default()
            };
        }
        if let Some(rs) = decode_req_summon_wire(pkt) {
            let pos = actor_pos(rs.header_id).unwrap_or([0.0, 1.0, 0.0]);
            self.last_summoner_name = Some(rs.summoner_name);
            let rep = self.skills.cast_skill(
                SkillCastRequest {
                    skill: VisualSkill24::Summon,
                    start_pos: pos,
                    target_pos: pos,
                    caster_id: Some(rs.header_id),
                    owner_xy: [pos[0], pos[2]],
                    owner_height: pos[1],
                    start_ms: now_ms,
                    ..Default::default()
                },
                &mut self.effects,
            );
            return VfxPacketOutcome {
                handled: true,
                triggered_skill: Some(VisualSkill24::Summon),
                sfx_ids: rep.sfx_ids,
                ..Default::default()
            };
        }
        VfxPacketOutcome::default()
    }

    /// Spawns a floating damage or heal number for `0x018A` (`MSG_SetHpDam`, `TMHuman_Packets.cpp:1423-1514`).
    pub fn spawn_hp_dam_number(&mut self, world_pos: [f32; 3], dam: i16, is_local: bool, now_ms: u32) {
        if dam == 0 {
            return;
        }
        let anchor = [world_pos[0], world_pos[1] + 2.0, world_pos[2]];
        let (val, kind) = if dam < 0 {
            (i32::from(dam).abs(), FloatingDamageKind::Heal)
        } else if is_local {
            (i32::from(dam), FloatingDamageKind::EnemyHit)
        } else {
            (i32::from(dam), FloatingDamageKind::NormalHit)
        };
        self.damage_numbers.spawn_damage(anchor, val, kind, 0, now_ms);
    }

    /// Spawns `TMEffectLevelUp` pillar + burst + chime at `world_pos` (`D7-09`).
    pub fn spawn_level_up(&mut self, world_pos: [f32; 3], tier: i32, now_ms: u32) {
        self.effects.spawn_effect(
            EffectSpawnSpec::new(EffectFamily19::EffectLevelUp, world_pos, 0xFFFF_EE88, [now_ms, 1600])
                .with_scale([2.2, 2.4, 2.2])
                .with_sub_type(tier),
        );
    }

    /// Steps skills, all 19 effect families (with full `(pos, yaw, mounted)` actor poses, `D7-17`),
    /// and 3D->2D floating `TMFont3` damage projection for one frame.
    #[rustfmt::skip]
    pub fn step_frame_with_actor_pose(
        &mut self,
        now_ms: u32,
        dt_sec: f32,
        cam: &Camera3D,
        viewport: [f32; 2],
        atlas: Option<&UiTextureAtlas>,
        actor_pose: impl Fn(u16) -> Option<([f32; 3], f32, bool)>,
    ) -> VfxFrameOutput {
        let fps = if dt_sec > 1e-4 { (1.0 / dt_sec).clamp(10.0, 240.0) } else { 60.0 };
        let sfx_ids = self.skills.step_skills(now_ms, fps, |id| actor_pose(id).map(|(p, _, _)| ([p[0], p[2]], p[1])), &mut self.effects);
        self.effects.step_all(now_ms, dt_sec, &actor_pose);
        let (vertices, batches) = self.effects.build_batches(cam);
        let ui_primitives = self.damage_numbers.step_and_project(now_ms, cam, viewport, atlas);
        let screen_quads_2d = self.effects.screen_quads_2d.clone();
        VfxFrameOutput { vertices, batches, ui_primitives, screen_quads_2d, sfx_ids }
    }

    /// Steps skills, all 19 effect families, and 3D->2D floating `TMFont3` damage projection for one frame.
    #[rustfmt::skip]
    pub fn step_frame(&mut self, now_ms: u32, dt_sec: f32, cam: &Camera3D, viewport: [f32; 2], atlas: Option<&UiTextureAtlas>, actor_pos: impl Fn(u16) -> Option<[f32; 3]>) -> VfxFrameOutput {
        self.step_frame_with_actor_pose(now_ms, dt_sec, cam, viewport, atlas, |id| actor_pos(id).map(|p| (p, 0.0, false)))
    }
}
