//! Visual skill director (`SkillsVfxDirector24`) dispatching and stepping all **24 visual
//! skill families** over `tmclient-vfx`, spawning child billboards/particles/meshes into
//! [`EffectsArena19`] and emitting cast/flight/impact SFX indices.

#![forbid(unsafe_code)]

#[rustfmt::skip]
use tmclient_vfx::{
    effect_mesh_soa::calc_distance_lifetime, effect_skin_soa::resolve_skin_poison_color,
    skill_kinematics::{MagicArrowStepInput, SkillProjectileBatchSoA, resolve_magic_arrow_config, step_magic_arrow},
    skill_meteor::{MeteorStormStepInput, compute_meteor_volley_schedule, resolve_meteor_storm_config, step_meteor_storm},
    skills_aoe_buffs::{Wave13SkillBatchSoA, resolve_explosion2_fire_spec, resolve_skill_fire_init, step_explosion2_ring, step_skill_fire, step_sp_change},
    skills_melee_magic::{DoubleSwingStepInput, MagicShieldStepInput, QUAD_PILLAR_XZ, resolve_double_swing_config, resolve_magic_shield_spawn_pos, step_double_swing, step_judgement_expired, step_magic_shield},
    skills_portal_auras::{resolve_cure_counts, resolve_fps_particle_count, resolve_haste_config, resolve_holy_touch_config, resolve_poison_billboard_scale, resolve_speed_up_config, resolve_town_portal_color, step_town_portal},
    skills_projectiles_beams::{resolve_thunder_bolt_colors, step_freeze_blade, step_ice_spear, step_luster_furnish, step_skill_bash, step_skill_snow_noop, step_slow_slash},
};

#[rustfmt::skip]
use super::{VfxBlendMode, effects_19::{EffectFamily19 as EF, EffectSpawnSpec as ES, EffectsArena19}};

/// Canonical enumeration of all **24** WYD visual skill families.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[rustfmt::skip]
pub enum VisualSkill24 {
    MagicArrow = 0, MeteorStorm = 1, MagicShield = 2, DoubleSwing = 3, Explosion2 = 4, ThunderBolt = 5,
    FireBall = 6, IceSpear = 7, Poison = 8, Heal = 9, HolyTouch = 10, ChainLightning = 11,
    Blizzard = 12, Earthquake = 13, Tornado = 14, TownPortal = 15, Soul = 16, Flash = 17,
    Bash = 18, Pierce = 19, Shockwave = 20, Judgement = 21, Summon = 22, AuraBuff = 23,
}

impl VisualSkill24 {
    /// Exhaustive table of all 24 visual skills for deterministic coverage tests.
    #[rustfmt::skip]
    pub const ALL: [Self; 24] = [
        Self::MagicArrow, Self::MeteorStorm, Self::MagicShield, Self::DoubleSwing, Self::Explosion2, Self::ThunderBolt,
        Self::FireBall, Self::IceSpear, Self::Poison, Self::Heal, Self::HolyTouch, Self::ChainLightning,
        Self::Blizzard, Self::Earthquake, Self::Tornado, Self::TownPortal, Self::Soul, Self::Flash,
        Self::Bash, Self::Pierce, Self::Shockwave, Self::Judgement, Self::Summon, Self::AuraBuff,
    ];

    /// Maps a server `SkillData.bin` skill index (`0..=255`) onto its primary [`VisualSkill24`] family
    /// matching `TMHuman_Effects.cpp:462-1360` (`D7-08`: Heal/Cure != MeteorStorm, Bow `151..=153` -> `Pierce`/`TMArrow`).
    #[must_use]
    #[rustfmt::skip]
    pub const fn from_skill_index(skill_index: i16) -> Self {
        match skill_index {
            // TransKnight (0..23)
            0 | 1 | 22 => Self::Bash,
            2 | 4..=7 | 12 => Self::DoubleSwing,
            3 | 9 | 13 | 15 => Self::AuraBuff,
            8 | 10 | 18 => Self::Earthquake,
            11 | 17 => Self::FireBall,
            14 | 16 => Self::Shockwave,
            19 => Self::IceSpear,
            20 => Self::Soul,
            21 => Self::Poison,
            23 => Self::Blizzard,
            // Foema (24..47)
            24 | 38 => Self::MagicArrow,
            25 | 27 | 29 => Self::Heal,
            26 => Self::Flash,
            28 => Self::DoubleSwing,
            30 => Self::HolyTouch,
            31 => Self::Summon,
            32 => Self::FireBall,
            33 => Self::ThunderBolt,
            34 => Self::IceSpear,
            35 | 110 => Self::MeteorStorm,
            36 => Self::ChainLightning,
            37 => Self::Tornado,
            39 => Self::Blizzard,
            40 => Self::Poison,
            41 | 43 | 47 => Self::AuraBuff,
            42 => Self::TownPortal,
            44 => Self::MagicShield,
            45 => Self::Judgement,
            46 => Self::Explosion2,
            // BeastMaster (48..71)
            48 | 49 => Self::Judgement,
            50 => Self::Soul,
            51 => Self::Shockwave,
            52 => Self::FireBall,
            53 | 54 => Self::AuraBuff,
            55 => Self::MagicArrow,
            56..=63 => Self::Summon,
            64..=71 => Self::Explosion2,
            // Huntress (72..95) & Ranged/Sephira (96..153)
            72 | 80 => Self::Explosion2,
            73 | 74 | 79 | 90..=95 | 104 | 105 | 151..=153 => Self::Pierce,
            75..=77 | 82..=84 | 86 | 87 => Self::AuraBuff,
            78 => Self::Poison,
            81 | 88 | 89 | 98 => Self::Soul,
            85 => Self::Judgement,
            99 => Self::Summon,
            _ => Self::ALL[(skill_index.rem_euclid(24)) as usize],
        }
    }
}

/// Parameters describing one visual skill cast into [`SkillsVfxDirector24`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[rustfmt::skip]
pub struct SkillCastRequest {
    pub skill: VisualSkill24, pub level: i32, pub start_pos: [f32; 3], pub target_pos: [f32; 3],
    pub caster_id: Option<u16>, pub target_id: Option<u16>, pub owner_xy: [f32; 2],
    pub owner_height: f32, pub start_ms: u32, pub fps: f32,
}

#[rustfmt::skip]
impl Default for SkillCastRequest {
    fn default() -> Self {
        Self {
            skill: VisualSkill24::MagicArrow, level: 0, start_pos: [0.0, 1.5, 0.0], target_pos: [8.0, 1.5, 8.0],
            caster_id: None, target_id: None, owner_xy: [0.0, 0.0], owner_height: 1.5, start_ms: 0, fps: 60.0,
        }
    }
}

/// Immediate spawn telemetry and guard flags returned by [`SkillsVfxDirector24::cast_skill`].
#[derive(Debug, Clone, PartialEq)]
#[rustfmt::skip]
pub struct SkillCastReport {
    pub slot_id: usize, pub spawn_pos: [f32; 3], pub life_ms: u32,
    pub has_lightmap: bool, pub fire_spec_valid: bool, pub sfx_ids: Vec<i32>,
}

#[derive(Debug, Clone)]
#[rustfmt::skip]
struct ActiveSkill {
    req: SkillCastRequest, cur_pos: [f32; 3], target_pos: [f32; 3], life_ms: u32, last_emit_ms: u32,
    length: f32, color: u32, has_owner: bool, aux_flag: bool, alive: bool,
}

/// Director orchestrating all 24 visual skill families, SoA projectile/skill lanes, and child VFX.
#[derive(Debug, Clone, Default)]
pub struct SkillsVfxDirector24 {
    /// Contiguous SoA projectile batch (`MagicArrow` & `MeteorStorm`).
    pub projectile_soa: SkillProjectileBatchSoA,
    /// Contiguous SoA batch for Wave 13 skills (`MagicShield`, `DoubleSwing`, `TownPortal`, `Soul`, `Blizzard`, `Explosion2`).
    pub wave13_soa: Wave13SkillBatchSoA,
    active: Vec<ActiveSkill>,
}

impl SkillsVfxDirector24 {
    /// Creates an empty [`SkillsVfxDirector24`] pre-reserved for `cap` concurrent casts.
    #[must_use]
    #[rustfmt::skip]
    pub fn with_capacity(cap: usize) -> Self {
        Self { projectile_soa: SkillProjectileBatchSoA::with_capacity(cap), wave13_soa: Wave13SkillBatchSoA::with_capacity(cap), active: Vec::with_capacity(cap) }
    }

    /// Number of currently active (in-flight or sustained) skills.
    #[must_use]
    #[rustfmt::skip]
    pub fn active_count(&self) -> usize { self.active.iter().filter(|s| s.alive).count() }

    /// Spawns a staggered 5-meteor `MeteorStorm` volley (`compute_meteor_volley_schedule`).
    #[rustfmt::skip]
    pub fn cast_meteor_volley(&mut self, target_pos: [f32; 3], base_ms: u32, bomb: bool, fx: &mut EffectsArena19) -> Vec<i32> {
        let mut sfx = Vec::new();
        for e in compute_meteor_volley_schedule(target_pos, base_ms, bomb) {
            let r = self.cast_skill(SkillCastRequest { skill: VisualSkill24::MeteorStorm, level: e.level, start_pos: e.start_pos, target_pos: e.target_pos, start_ms: e.spawn_time, ..Default::default() }, fx);
            sfx.extend(r.sfx_ids);
        }
        sfx
    }

    /// Spawns `TMSkillHeavenDust` shimmering celestial starlight fall + ground ring (`D7-17`).
    pub fn cast_heaven_dust(&mut self, center_pos: [f32; 3], base_ms: u32, fx: &mut EffectsArena19) -> Vec<i32> {
        fx.spawn_effect(
            ES::new(EF::BillBoard2, center_pos, 0xCC99_EEFF, [base_ms, 1300])
                .with_scale([3.4, 1.0, 3.4])
                .with_tex(Some(55)),
        );
        for i in 0..10_u32 {
            let ang = (i as f32) * (core::f32::consts::TAU / 10.0);
            let rad = 0.6 + ((i % 3) as f32) * 0.7;
            let (s, c) = ang.sin_cos();
            let spawn = [
                center_pos[0] + c * rad,
                center_pos[1] + 3.2 + (i % 4) as f32 * 0.45,
                center_pos[2] + s * rad,
            ];
            let col = if i % 2 == 0 { 0xFFFF_EE88 } else { 0xFF88_DDFF };
            fx.push_soa_billboard(
                spawn,
                [0.0, -2.1, 0.0],
                -0.6,
                [base_ms.saturating_add(i * 45), 1150],
                col,
                0.55,
                Some(56),
                VfxBlendMode::AdditiveBright,
            );
        }
        vec![159]
    }

    /// Casts any of the **24 visual skills**, spawning initial child VFX into `fx` and returning guard/SFX telemetry.
    #[rustfmt::skip]
    pub fn cast_skill(&mut self, mut req: SkillCastRequest, fx: &mut EffectsArena19) -> SkillCastReport {
        let (mut spawn_pos, mut life_ms, mut color, mut length) = (req.start_pos, 1000_u32, 0xFFFF_FFFF_u32, 1.0_f32);
        let (mut has_lightmap, mut fire_spec_valid, mut sfx) = (true, true, Vec::new());
        let (t0, has_own) = (req.start_ms, i32::from(req.caster_id.is_some() || req.owner_xy != [0.0, 0.0]));
        match req.skill {
            VisualSkill24::MagicArrow => {
                let cfg = resolve_magic_arrow_config(req.start_pos, req.target_pos, req.level);
                (life_ms, color) = (cfg.life_time, cfg.color);
                if cfg.spawn_lightmap_and_sound != 0 { sfx.push(cfg.sound_index); }
                self.projectile_soa.push(req.start_pos, req.target_pos, t0, life_ms, 8.0, req.level.clamp(0, 5));
            }
            VisualSkill24::MeteorStorm => {
                let cfg = resolve_meteor_storm_config(req.start_pos, req.target_pos, req.level);
                (req.start_pos, spawn_pos, life_ms, length) = (cfg.start_pos, cfg.start_pos, cfg.life_time, cfg.length);
                if cfg.play_spawn_sound_160 != 0 { sfx.push(160); }
                if cfg.spawn_level6_flares != 0 { fx.push_soa_billboard(req.target_pos, [0.0; 3], 0.0, [t0, life_ms], 0xFFFF_CC66, 1.8, Some(56), VfxBlendMode::AdditiveBright); }
                self.projectile_soa.push(cfg.start_pos, req.target_pos, t0, life_ms, length, 100 + req.level.max(0));
            }
            VisualSkill24::MagicShield => {
                spawn_pos = resolve_magic_shield_spawn_pos(has_own.max(1), req.owner_xy, req.owner_height);
                (life_ms, color) = (1500, 0xCC66_AAFF);
                self.wave13_soa.push(0, req.level, t0, life_ms, spawn_pos, spawn_pos, color);
                fx.spawn_effect(ES::new(EF::EffectCharge, spawn_pos, color, [t0, life_ms]).with_sub_type(req.level.clamp(0, 3)));
                sfx.push(154);
            }
            VisualSkill24::DoubleSwing => {
                let cfg = resolve_double_swing_config(req.start_pos, req.target_pos, req.level);
                (life_ms, color, has_lightmap) = (cfg.life_time, cfg.vertex_color, cfg.has_lightmap != 0);
                self.wave13_soa.push(1, req.level, t0, life_ms, req.start_pos, req.target_pos, color);
                if has_lightmap { fx.spawn_effect(ES::new(EF::BillBoard2, req.start_pos, 0xAA00_0000 | cfg.shade_color, [t0, life_ms]).with_scale([cfg.shade_size.max(1) as f32; 3])); }
                sfx.push(152);
            }
            VisualSkill24::Explosion2 => {
                let sp = resolve_explosion2_fire_spec(req.level, 0xFFFF_6622);
                (life_ms, fire_spec_valid, color) = (1200, sp.valid != 0, if sp.valid != 0 { sp.color1 | 0xFF00_0000 } else { 0xFFFF_5522 });
                self.wave13_soa.push(5, req.level, t0, life_ms, req.target_pos, req.target_pos, color);
                if fire_spec_valid { fx.spawn_effect(ES::new(EF::EffectFire, req.target_pos, color, [t0, life_ms]).with_end([req.target_pos[0], req.target_pos[1] + 2.5, req.target_pos[2]])); }
                sfx.push(160);
            }
            VisualSkill24::ThunderBolt | VisualSkill24::ChainLightning => {
                let cols = resolve_thunder_bolt_colors(req.level);
                (life_ms, color) = (650, cols[0]);
                let orig = if req.skill == VisualSkill24::ChainLightning { req.start_pos } else { [req.target_pos[0], req.target_pos[1] + 7.5, req.target_pos[2]] };
                fx.spawn_effect(ES::new(EF::EffectSpark, orig, cols[0], [t0, life_ms]).with_end(req.target_pos).with_sub_type(5).with_tex(Some(60)));
                if req.skill == VisualSkill24::ChainLightning {
                    fx.spawn_effect(ES::new(EF::EffectSpark, req.target_pos, cols[2], [t0, life_ms]).with_end([req.target_pos[0] + 2.0, req.target_pos[1], req.target_pos[2] - 1.5]).with_sub_type(4).with_tex(Some(60)));
                }
                sfx.push(157);
            }
            VisualSkill24::FireBall => {
                let (lf, sh_sz, sp_sh) = resolve_skill_fire_init(req.level);
                (life_ms, color) = (lf, 0xFFFF_6611);
                if sp_sh != 0 { fx.spawn_effect(ES::new(EF::BillBoard2, req.target_pos, 0xAAFF_4400, [t0, life_ms]).with_scale([sh_sz.max(1) as f32; 3])); }
                fx.spawn_effect(ES::new(EF::EffectFire, req.start_pos, color, [t0, life_ms]).with_end(req.target_pos));
                sfx.push(155);
            }
            VisualSkill24::IceSpear => { (life_ms, color) = (calc_distance_lifetime(req.start_pos, req.target_pos, 180, 4000), 0xFF88_DDFF); sfx.push(156); }
            VisualSkill24::Poison => {
                let sc = resolve_poison_billboard_scale(req.level, 2).clamp(0.4, 3.0);
                color = resolve_skin_poison_color(req.level);
                fx.push_soa_billboard(req.target_pos, [0.0, 0.6, 0.0], 0.0, [t0, 1200], color, sc, Some(0), VfxBlendMode::AlphaDefault);
                sfx.push(155);
            }
            VisualSkill24::Heal => {
                let (pc, bc) = resolve_cure_counts(req.fps);
                fx.spawn_particle_burst(req.target_pos, resolve_fps_particle_count(req.fps, pc, 12, 8, 4) as usize, 2.2, [t0, 1000], Some(2), Some(0xFF66_FF99));
                for (idx, _) in [0_u8; 8].iter().enumerate().take(bc.clamp(1, 8) as usize) { fx.push_soa_billboard([req.target_pos[0], req.target_pos[1] + idx as f32 * 0.3, req.target_pos[2]], [0.0, 1.1, 0.0], 0.0, [t0, 900], 0xFF88_FFCC, 0.7, Some(51), VfxBlendMode::AdditiveBright); }
                sfx.push(158);
            }
            VisualSkill24::HolyTouch => {
                let (rcol, _, snd, pil, part) = resolve_holy_touch_config(req.level);
                color = rcol;
                fx.spawn_effect(ES::new(EF::BillBoard2, req.target_pos, rcol, [t0, 1100]).with_scale([2.2; 3]).with_tex(Some(55)));
                if pil != 0 { for &[ox, oz] in &QUAD_PILLAR_XZ { fx.spawn_effect(ES::new(EF::EffectStart, [req.target_pos[0] + ox, req.target_pos[1], req.target_pos[2] + oz], rcol, [t0, 1000]).with_sub_type(2)); } }
                if part != 0 { fx.spawn_particle_burst(req.target_pos, 10, 2.5, [t0, 900], Some(56), Some(rcol)); }
                sfx.push(snd);
            }
            VisualSkill24::Blizzard => {
                let _ = step_skill_snow_noop(t0);
                (life_ms, color) = (1400, 0xCC99_EEFF);
                self.wave13_soa.push(4, req.level, t0, life_ms, req.target_pos, req.target_pos, color);
                fx.spawn_particle_burst([req.target_pos[0], req.target_pos[1] + 4.0, req.target_pos[2]], 12, 2.0, [t0, life_ms], Some(58), Some(color));
                sfx.push(156);
            }
            VisualSkill24::Earthquake => { life_ms = 1300; fx.spawn_effect(ES::new(EF::EffectDust, req.target_pos, 0xFFBB_9977, [t0, life_ms]).with_tex(Some(59)).with_blend(VfxBlendMode::AlphaDefault)); sfx.push(160); }
            VisualSkill24::Tornado => {
                (life_ms, color) = (1500, 0xCCAA_EEFF);
                fx.spawn_effect(ES::new(EF::EffectMeshRotate, req.target_pos, color, [t0, life_ms]).with_scale([1.4, 2.6, 1.4]).with_sub_type(2).with_tex(Some(5)));
                fx.spawn_effect(ES::new(EF::BillBoard, req.target_pos, color, [t0, life_ms]).with_particle_type(8));
                sfx.push(166);
            }
            VisualSkill24::TownPortal => {
                (life_ms, color) = (1600, 0xFF00_0000 | resolve_town_portal_color(req.level));
                self.wave13_soa.push(2, req.level, t0, life_ms, req.start_pos, req.start_pos, color);
                fx.spawn_effect(ES::new(EF::EffectStart, req.start_pos, color, [t0, life_ms]).with_sub_type(4));
                sfx.push(154);
            }
            VisualSkill24::Soul => {
                (life_ms, color) = (1400, 0xFFBB_88FF);
                self.wave13_soa.push(3, req.level, t0, life_ms, req.start_pos, req.target_pos, color);
                fx.spawn_effect(ES::new(EF::EffectSkinMesh, req.start_pos, color, [t0, life_ms]).with_end(req.target_pos).with_sub_type(2));
                sfx.push(159);
            }
            VisualSkill24::Flash => { for &[ox, oz] in &QUAD_PILLAR_XZ { fx.spawn_effect(ES::new(EF::EffectStart, [req.target_pos[0] + ox, req.target_pos[1], req.target_pos[2] + oz], 0xFFFF_FFFF, [t0, 850]).with_sub_type(5)); } sfx.push(159); }
            VisualSkill24::Bash => { (life_ms, color) = (900, 0xFFFF_AA44); fx.spawn_particle_burst(req.target_pos, 6, 2.4, [t0, 600], Some(56), Some(color)); sfx.push(151); }
            VisualSkill24::Pierce => { (life_ms, color) = (700, 0xFFFF_DD88); fx.spawn_effect(ES::new(EF::BillBoard3, req.start_pos, color, [t0, life_ms]).with_end(req.target_pos).with_scale([0.35; 3]).with_tex(Some(60))); sfx.push(153); }
            VisualSkill24::Shockwave => { (life_ms, color) = (1200, 0xFFAA_DDFF); sfx.push(152); }
            VisualSkill24::Judgement => { (life_ms, color) = (1100, 0xFFFF_EE88); fx.spawn_effect(ES::new(EF::EffectLevelUp, req.target_pos, color, [t0, life_ms]).with_sub_type(1)); sfx.push(159); }
            VisualSkill24::Summon => { (life_ms, color) = (1500, 0xFF88_CCFF); fx.spawn_effect(ES::new(EF::EffectStart, req.target_pos, color, [t0, life_ms]).with_sub_type(5)); fx.spawn_effect(ES::new(EF::BillBoard2, req.target_pos, color, [t0, life_ms]).with_scale([2.5; 3]).with_tex(Some(55))); sfx.push(158); }
            VisualSkill24::AuraBuff => {
                let ((pcol, rtex, _), (rsc, _, snd)) = (resolve_haste_config(req.level), resolve_speed_up_config(req.level.clamp(0, 2)));
                (life_ms, color) = (1400, pcol);
                fx.spawn_effect(ES::new(EF::EffectCharge, req.start_pos, pcol, [t0, life_ms]).with_scale([rsc.max(0.8); 3]).with_sub_type(1).with_tex(Some(rtex as usize)));
                sfx.push(snd);
            }
        }
        let slot_id = self.active.len();
        self.active.push(ActiveSkill { req, cur_pos: spawn_pos, target_pos: req.target_pos, life_ms, last_emit_ms: t0, length, color, has_owner: req.target_id.is_some() || req.caster_id.is_some(), aux_flag: false, alive: true });
        SkillCastReport { slot_id, spawn_pos, life_ms, has_lightmap, fire_spec_valid, sfx_ids: sfx }
    }

    /// Steps all active skills at `now_ms`, spawning trails/impact bursts into `fx` and returning triggered SFX IDs.
    #[rustfmt::skip]
    pub fn step_skills(&mut self, now_ms: u32, fps: f32, owner_fn: impl Fn(u16) -> Option<([f32; 2], f32)>, fx: &mut EffectsArena19) -> Vec<i32> {
        self.projectile_soa.step_batch(now_ms);
        self.wave13_soa.step_batch(now_ms);
        let mut sfx = Vec::new();
        for s in self.active.iter_mut().filter(|s| s.alive) {
            let (ho, oxy, oh) = s.req.target_id.or(s.req.caster_id).and_then(&owner_fn).map_or((i32::from(s.has_owner), s.req.owner_xy, s.req.owner_height), |(xy, h)| (1, xy, h));
            match s.req.skill {
                VisualSkill24::MagicArrow => {
                    let o = step_magic_arrow(&MagicArrowStepInput { server_time: now_ms, start_time: s.req.start_ms, life_time: s.life_ms, skill_type: s.req.level, has_owner: ho, start_pos: s.req.start_pos, target_pos: s.target_pos, owner_xy: oxy, owner_height: oh });
                    (s.cur_pos, s.target_pos, s.alive) = (o.pos, o.target_pos, o.expired == 0);
                    if s.alive { fx.push_soa_billboard(o.pos, [0.0; 3], 0.0, [now_ms, 260], s.color, 0.55, Some(o.texture_index.max(0) as usize), VfxBlendMode::AdditiveBright); }
                }
                VisualSkill24::MeteorStorm => {
                    let o = step_meteor_storm(&MeteorStormStepInput { server_time: now_ms, start_time: s.req.start_ms, life_time: s.life_ms, prev_trail_time: s.last_emit_ms, level: s.req.level, has_owner: ho, played_sound_161: i32::from(s.aux_flag), length: s.length, dest_length: 0.0, start_pos: s.req.start_pos, target_pos: s.target_pos, owner_xy: oxy, owner_height: oh });
                    if o.waiting_delay != 0 { continue; }
                    if o.trigger_sound_161 != 0 { s.aux_flag = true; sfx.push(161); }
                    if o.expired != 0 || o.immediate_delete != 0 {
                        fx.spawn_particle_burst(o.target_pos, 14, 3.6, [now_ms, 850], Some(33), Some(0xFFFF_7722));
                        fx.spawn_effect(ES::new(EF::BillBoard2, o.target_pos, 0xFFFF_8833, [now_ms, 700]).with_scale([2.8; 3]).with_tex(Some(56)));
                        sfx.push(162);
                        s.alive = false;
                    } else {
                        (s.cur_pos, s.target_pos, s.last_emit_ms) = (o.pos, o.target_pos, now_ms);
                        for _ in [0_u8; 4].iter().take(usize::from(o.trail_billboard_count).min(4)) { fx.push_soa_billboard(o.pos, [0.0, 0.5, 0.0], 0.0, [now_ms, 420], o.trail_color, 0.75, Some(33), VfxBlendMode::AdditiveBright); }
                    }
                }
                VisualSkill24::MagicShield => {
                    let o = step_magic_shield(&MagicShieldStepInput { server_time: now_ms, start_time: s.req.start_ms, visible_time: s.life_ms, n_type: s.req.level, has_owner: ho.max(1), cur_pos: s.cur_pos, owner_pos: [oxy[0], oh, oxy[1]], rgba: [220, 120, 180, 255] });
                    (s.cur_pos, s.alive) = (o.pos, o.hide_now == 0);
                }
                VisualSkill24::DoubleSwing => {
                    let o = step_double_swing(&DoubleSwingStepInput { server_time: now_ms, start_time: s.req.start_ms, life_time: s.life_ms, old_time: s.last_emit_ms, level: s.req.level, has_owner: ho, start_pos: s.req.start_pos, target_pos: s.target_pos, owner_xhy: [oxy[0], oh, oxy[1]] });
                    (s.cur_pos, s.alive) = (o.pos, o.expired == 0);
                    if o.spawn_trail != 0 { s.last_emit_ms = now_ms; fx.push_soa_billboard(o.pos, [0.0, 0.4, 0.0], 0.0, [now_ms, 350], s.color, 0.8, Some(3), VfxBlendMode::AdditiveBright); }
                }
                VisualSkill24::Explosion2 | VisualSkill24::Earthquake => {
                    let o = step_explosion2_ring(now_ms, s.req.start_ms, s.life_ms, s.last_emit_ms, 120, 4.0, [s.target_pos[0], s.target_pos[2]]);
                    s.alive = o.expired == 0;
                    if o.emit_ring != 0 {
                        s.last_emit_ms = now_ms;
                        for [rx, rz] in o.ring_xz { fx.push_soa_billboard([rx, s.target_pos[1] + 0.3, rz], [0.0, 1.2, 0.0], 0.0, [now_ms, 500], s.color, 0.7, Some(33), VfxBlendMode::AdditiveBright); }
                    }
                }
                VisualSkill24::FireBall => {
                    let o = step_skill_fire(now_ms, s.req.start_ms, s.life_ms, s.last_emit_ms, s.req.level, fps.max(30.0));
                    s.alive = o.expired == 0;
                    if o.emit_now != 0 { s.last_emit_ms = now_ms; fx.push_soa_billboard(s.target_pos, [0.0, o.particle_v * 0.4, 0.0], 0.0, [now_ms, o.bill_life], s.color, o.scale_xyz[0], Some(o.tex_index.max(0) as usize), VfxBlendMode::AdditiveBright); }
                }
                VisualSkill24::IceSpear => {
                    let o = step_ice_spear(now_ms, s.req.start_ms, s.life_ms, ho, s.req.start_pos, s.target_pos, [oxy[0], oh, oxy[1]]);
                    (s.cur_pos, s.alive) = (o.pos, o.expired == 0);
                    if s.alive { fx.push_soa_billboard(o.pos, [0.0; 3], 0.0, [now_ms, 280], s.color, 0.65, Some(58), VfxBlendMode::AdditiveBright); }
                }
                VisualSkill24::Blizzard => {
                    let o = step_freeze_blade(now_ms, s.req.start_ms, s.life_ms, s.req.level, 1, (s.target_pos[1] * 10.0) as i32);
                    if o.waiting_delay == 0 { s.alive = o.expired == 0; }
                }
                VisualSkill24::TownPortal => {
                    let o = step_town_portal(now_ms, s.req.start_ms, s.life_ms, s.last_emit_ms, s.req.level, [120, 180, 255]);
                    s.alive = o.expired == 0;
                    if o.spawn_ring != 0 {
                        s.last_emit_ms = now_ms;
                        fx.spawn_effect(ES::new(EF::BillBoard2, [s.cur_pos[0], s.cur_pos[1] + o.ring_y_offset, s.cur_pos[2]], 0xFF00_0000 | o.vertex_diffuse, [now_ms, 500]).with_scale([o.scale_hv * 1.8; 3]).with_tex(Some(55)));
                    }
                }
                VisualSkill24::Soul => {
                    let o = step_sp_change(now_ms, s.req.start_ms, s.life_ms, s.req.level, 0.5, i32::from(s.aux_flag));
                    s.alive = o.expired == 0;
                    if o.spawn_burst_type0 != 0 || o.spawn_stream_type1 != 0 { s.aux_flag = true; fx.spawn_particle_burst(s.cur_pos, 6, 1.8, [now_ms, 600], Some(51), Some(o.lightmap_color)); }
                }
                VisualSkill24::Bash => {
                    let (p, em, ex) = step_skill_bash(now_ms, s.req.start_ms, s.life_ms, s.last_emit_ms, s.target_pos, 1, 2);
                    s.alive = ex == 0;
                    if em != 0 { s.last_emit_ms = now_ms; fx.push_soa_billboard([p[0], s.target_pos[1] + 0.4, p[1]], [0.0, 1.0, 0.0], 0.0, [now_ms, 450], s.color, 0.7, Some(56), VfxBlendMode::AdditiveBright); }
                }
                VisualSkill24::Pierce => {
                    let (p, ex) = step_luster_furnish(now_ms, s.req.start_ms, s.life_ms, s.req.start_pos, s.target_pos);
                    (s.cur_pos, s.alive) = (p, ex == 0);
                }
                VisualSkill24::Shockwave => {
                    let o = step_slow_slash(now_ms, s.req.start_ms, s.life_ms, s.last_emit_ms, s.req.level, ho, s.cur_pos, s.req.start_pos, s.target_pos, [oxy[0], oh, oxy[1]]);
                    (s.cur_pos, s.alive) = (o.pos, o.expired == 0);
                    if o.emit_now != 0 { s.last_emit_ms = now_ms; fx.push_soa_billboard(o.pos, [0.0, 0.6, 0.0], 0.0, [now_ms, 550], o.color, o.particle_h.max(0.4), Some(3), VfxBlendMode::AdditiveBright); }
                }
                VisualSkill24::Judgement => s.alive = step_judgement_expired(now_ms, s.req.start_ms, s.life_ms) == 0,
                _ => s.alive = now_ms.wrapping_sub(s.req.start_ms) <= s.life_ms,
            }
        }
        sfx
    }
}
