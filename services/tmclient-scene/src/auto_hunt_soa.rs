//! Cache-aligned Struct-of-Arrays (`VisibleArenaSoA`) data structures and upkeep kernel
//! (potions, mount feeding, and `O(1)` `u128` auto-buff rotation) for `TMFieldScene::GameAuto`.
//!
//! Full target acquisition (`step_game_auto_full`) lives in [`crate::game_auto_loop`] and
//! physical/ranged `MAutoAttack` packet synthesis lives in [`crate::mauto_attack`].

use tmclient_combat::packets::MoveStopState;
use tmclient_common::types::{HeightGridInfo, Mob, SpellEntry};
use tmclient_common::world::get_distance;

use crate::human_affects::{AffectEntry, build_active_buff_skill_mask};
use crate::human_mount::resolve_gameauto_mount_max_hp;
use crate::human_route::IVec2;
use crate::item_look_soa::{LookTableView, affect_skill_type_at};

pub const FLAG_DIE: u8 = 1 << 0;
pub const FLAG_HIDE: u8 = 1 << 1;
pub const FLAG_SHADOW: u8 = 1 << 2;
pub const FLAG_SUMMONS: u8 = 1 << 3;
pub const FLAG_PARTY: u8 = 1 << 4;
pub const FLAG_MERCHANT: u8 = 1 << 5;
pub const FLAG_PK_ZONE: u8 = 1 << 6;
pub const FLAG_CASTLE_ZONE: u8 = 1 << 7;

pub const CC_CHASE_RADIUS: i32 = 8;
pub const CC_SPOT_ACQUIRE_RADIUS: i32 = 10;
pub const CC_SPOT_KEEP_RADIUS: i32 = 12;

/// Scalar AoS snapshot of a visible `TMHuman` entity (`Stage 2: safe_rust` & FFI input).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct VisibleHumanEntity {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub class_id: i32,
    pub head_index: i16,
    pub guild: u16,
    pub mantua: i8,
    pub flags: u8,
}

/// Cache-aligned Struct-of-Arrays arena of visible entities (`Stage 3: soa_simd`).
#[derive(Clone, Debug, Default)]
pub struct VisibleArenaSoA {
    pub ids: Vec<u32>,
    pub xs: Vec<i32>,
    pub ys: Vec<i32>,
    pub classes: Vec<i32>,
    pub heads: Vec<i16>,
    pub guilds: Vec<u16>,
    pub mantuas: Vec<i8>,
    pub flags: Vec<u8>,
}

impl VisibleArenaSoA {
    pub fn load_from_slice(&mut self, ents: &[VisibleHumanEntity]) {
        self.ids.clear();
        self.xs.clear();
        self.ys.clear();
        self.classes.clear();
        self.heads.clear();
        self.guilds.clear();
        self.mantuas.clear();
        self.flags.clear();
        for e in ents {
            self.ids.push(e.id);
            self.xs.push(e.x);
            self.ys.push(e.y);
            self.classes.push(e.class_id);
            self.heads.push(e.head_index);
            self.guilds.push(e.guild);
            self.mantuas.push(e.mantua);
            self.flags.push(e.flags);
        }
    }

    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    #[inline]
    #[must_use]
    pub fn get_entity(&self, idx: usize) -> VisibleHumanEntity {
        VisibleHumanEntity {
            id: self.ids[idx],
            x: self.xs[idx],
            y: self.ys[idx],
            class_id: self.classes[idx],
            head_index: self.heads[idx],
            guild: self.guilds[idx],
            mantua: self.mantuas[idx],
            flags: self.flags[idx],
        }
    }

    /// Auto-vectorizable SIMD sweep returning a `u64` bitmask of living, visible,
    /// attackable monsters (`id >= 1000`, not dead/hidden/merchant/summon).
    #[inline]
    #[must_use]
    pub fn simd_attackable_monster_mask(&self) -> u64 {
        const REJECT: u8 = FLAG_DIE | FLAG_HIDE | FLAG_MERCHANT | FLAG_SUMMONS;
        let n = self.ids.len().min(64);
        let mut mask = 0u64;
        for i in 0..n {
            let ok = self.ids[i] >= 1000 && (self.flags[i] & REJECT) == 0;
            mask |= u64::from(ok) << i;
        }
        mask
    }

    /// Auto-vectorizable SIMD sweep returning a `u64` candidate bitmask of living monsters
    /// within Chebyshev `max_dist` of `(ox, oy)` (since `max(|dx|, |dy|) <= get_distance`).
    #[inline]
    #[must_use]
    pub fn simd_monster_radius_mask(&self, ox: i32, oy: i32, max_dist: i32) -> u64 {
        const REJECT: u8 = FLAG_DIE | FLAG_HIDE | FLAG_MERCHANT | FLAG_SUMMONS;
        let n = self.ids.len().min(64);
        let mut mask = 0u64;
        for i in 0..n {
            let dx = (self.xs[i] - ox).abs();
            let dy = (self.ys[i] - oy).abs();
            let cheb = dx.max(dy);
            let ok = self.ids[i] >= 1000 && (self.flags[i] & REJECT) == 0 && cheb <= max_dist;
            mask |= (u64::from(ok)) << i;
        }
        mask
    }

    /// Marks `target_id` as dead in place without rebuilding the SoA arena.
    #[inline]
    pub fn mark_dead(&mut self, target_id: u32) {
        for (id, fl) in self.ids.iter().zip(self.flags.iter_mut()) {
            if *id == target_id {
                *fl |= FLAG_DIE;
            }
        }
    }
}

/// Action chosen by a single `GameAuto` tick for the C++17 Humble View to enact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoHuntAction {
    None,
    FeedMount,
    UseHpPotion,
    UseMpPotion,
    CastBuffSlot(u8),
    PhysicalAttack {
        target_id: u32,
        wire_packet: Vec<u8>,
        local_packet: Vec<u8>,
    },
    MoveTowards {
        target_id: u32,
        next_pos: IVec2,
    },
    ReturnToAnchor(IVec2),
}

/// Persistent Combat Control (`C.C`) & `MAutoAttack` state across frames.
#[derive(Clone, Copy, Debug)]
pub struct AutoHuntState {
    pub game_auto_mode: i32,
    pub hp_pct_threshold: i32,
    pub mount_pct_threshold: i32,
    pub auto_hp_mp_mode: i32,
    pub position_mode: i32,
    pub anchor: IVec2,
    pub auto_target_id: u32,
    pub scene_attack_delay: u32,
    pub human_attack_delay: u32,
    pub old_attack_time: u32,
    pub progress: u16,
    pub motion_index: u8,
    pub skill_belt_switch: i32,
    pub vec_my_next: IVec2,
}

impl Default for AutoHuntState {
    fn default() -> Self {
        Self {
            game_auto_mode: 0,
            hp_pct_threshold: 50,
            mount_pct_threshold: 50,
            auto_hp_mp_mode: 0,
            position_mode: 0,
            anchor: IVec2::default(),
            auto_target_id: 0,
            scene_attack_delay: 0,
            human_attack_delay: 0,
            old_attack_time: 0,
            progress: 1,
            motion_index: 0,
            skill_belt_switch: 0,
            vec_my_next: IVec2::default(),
        }
    }
}

/// Per-tick precomputed SoA invariants (`Stage 3: soa_simd`) hoisted out of per-target scans.
#[derive(Clone, Copy, Debug)]
pub struct AutoHuntTickCache {
    pub attack_range: i32,
    pub ranged_skill: (i16, i8),
    pub active_buff_mask: u128,
}

/// Per-tick local character & world context passed into `GameAuto` / `MAutoAttack`.
pub struct AutoHuntContext<'a> {
    pub my_id: u32,
    pub scene_id: u16,
    pub my_x: i32,
    pub my_y: i32,
    pub last_send_target: IVec2,
    pub move_stop: MoveStopState,
    pub my_mantua: i8,
    pub my_merchant_nibble: u8,
    pub my_hide: bool,
    pub my_die: bool,
    pub my_delay_del: bool,
    pub my_skill_black: bool,
    pub my_jewel_glasses: bool,
    pub my_in_town: bool,
    pub my_motion: i32,
    pub has_pending_transition: bool,
    pub pk_enabled: bool,
    pub castle_war: bool,
    pub war_guild: u16,
    pub shift_held: bool,
    pub server_time: u32,
    pub short_skills: &'a [i8; 20],
    pub skill_last_time: &'a [u32; 248],
    pub my_affects: &'a [AffectEntry; 32],
    pub mob: &'a Mob,
    pub look_table: LookTableView<'a>,
    pub spells: &'a [SpellEntry],
    pub height_grid: HeightGridInfo,
    pub height_buf: &'a [i8],
    pub tick_cache: Option<AutoHuntTickCache>,
}

const fn is_auto_buff_skill(idx: i32) -> bool {
    matches!(
        idx,
        3 | 5 | 9 | 11 | 37 | 41 | 43..=46 | 53 | 54 | 64 | 66 | 68 | 70 | 71 | 75..=77 | 81 | 85 | 87 | 89 | 92
    )
}

fn check_buff_delay_ms(idx: usize, spells: &[SpellEntry], special: &[i16; 4]) -> u32 {
    let aff_time = spells.get(idx).map_or(0, |s| s.affect_time);
    let mult = match idx {
        3 | 5 | 53 | 54 | 74 | 76 | 77 => i32::from(special[1]),
        9 | 11 | 13 | 15 | 37 | 86 | 87 => i32::from(special[2]),
        41 | 43..=46 | 64 | 66 | 68 | 70 | 71 | 89 | 90 => i32::from(special[3]),
        _ => 0,
    };
    (100i64 * i64::from(aff_time) * i64::from(mult)).max(0) as u32
}

/// Evaluates potions, mount feeding, and auto-buff rotation (`TMFieldScene::GameAuto` lines `750-951`).
pub fn step_game_auto_upkeep(
    state: &mut AutoHuntState,
    ctx: &AutoHuntContext<'_>,
    use_soa_buff_mask: bool,
    legacy_compat: bool,
) -> Option<AutoHuntAction> {
    if state.game_auto_mode == 0 || ctx.my_hide {
        return Some(AutoHuntAction::None);
    }
    if state.scene_attack_delay != 0 {
        if ctx.server_time.wrapping_sub(state.scene_attack_delay) > 2000 {
            state.scene_attack_delay = 0;
        }
        state.auto_target_id = 0;
        return Some(AutoHuntAction::None);
    }
    if ctx.has_pending_transition || ctx.my_delay_del {
        state.scene_attack_delay = ctx.server_time;
        state.auto_target_id = 0;
        return Some(AutoHuntAction::None);
    }
    if ctx.my_die {
        state.auto_target_id = 0;
        return Some(AutoHuntAction::None);
    }

    let char_hp = ctx.mob.current_score.hp;
    let char_max_hp = state.hp_pct_threshold * ctx.mob.current_score.max_hp / 100;
    let char_mp = ctx.mob.current_score.mp;
    let char_max_mp = state.hp_pct_threshold * ctx.mob.current_score.max_mp / 100;
    let mount_hp = ctx.look_table.item_ability(&ctx.mob.equip[14], 80);
    let mount_feed = ctx.look_table.item_ability(&ctx.mob.equip[14], 82);
    let mount_max_hp = resolve_gameauto_mount_max_hp(ctx.mob.equip[14].index, legacy_compat);
    let check_mount_hp = if state.mount_pct_threshold != 0 {
        state.mount_pct_threshold * mount_max_hp / 100
    } else {
        0
    };

    if ctx.server_time.is_multiple_of(3) {
        if mount_hp > 0 && mount_hp < check_mount_hp {
            return Some(AutoHuntAction::FeedMount);
        }
        if char_hp < char_max_hp {
            return Some(AutoHuntAction::UseHpPotion);
        }
        if state.auto_hp_mp_mode != 3 && char_mp < char_max_mp {
            return Some(AutoHuntAction::UseMpPotion);
        }
        if mount_feed > 0 && mount_feed < 6 {
            return Some(AutoHuntAction::FeedMount);
        }
    }

    if ctx.my_motion > 1 {
        return Some(AutoHuntAction::None);
    }
    if state.skill_belt_switch != 0 && state.skill_belt_switch != 1 {
        state.skill_belt_switch = 0;
    }

    let active_mask = if let Some(tc) = ctx.tick_cache {
        tc.active_buff_mask
    } else if use_soa_buff_mask {
        build_active_buff_skill_mask(ctx.my_affects)
    } else {
        0
    };
    let start_slot = (10 * state.skill_belt_switch) as usize;
    for (slot, &raw_sk) in (start_slot..start_slot + 10).zip(&ctx.short_skills[start_slot..start_slot + 10]) {
        let idx_skill = i32::from(raw_sk);
        if !(0..248).contains(&idx_skill) {
            continue;
        }
        let u_skill = idx_skill as usize;
        if is_auto_buff_skill(idx_skill) {
            let check_skill = if matches!(idx_skill, 64 | 66 | 68 | 70 | 71) {
                71
            } else {
                idx_skill
            };
            let already_active = if use_soa_buff_mask {
                (active_mask & (1u128 << (check_skill as u32))) != 0
            } else {
                ctx.my_affects.iter().any(|af| {
                    af.affect_type > 0
                        && af.time > 3
                        && affect_skill_type_at(usize::from(af.affect_type)) == check_skill
                })
            };
            if !already_active {
                let delay = check_buff_delay_ms(u_skill, ctx.spells, &ctx.mob.current_score.special);
                if ctx.skill_last_time[u_skill].wrapping_add(delay) <= ctx.server_time {
                    return Some(AutoHuntAction::CastBuffSlot(slot as u8));
                }
            }
            continue;
        }
        if (56..=63).contains(&idx_skill) && ctx.skill_last_time[u_skill].wrapping_add(80_000) <= ctx.server_time {
            return Some(AutoHuntAction::CastBuffSlot(slot as u8));
        }
    }

    if state.game_auto_mode == 3 || ((2362..=2370).contains(&ctx.my_x) && (3927..=3935).contains(&ctx.my_y)) {
        return Some(AutoHuntAction::None);
    }
    if state.position_mode == 1
        && ((state.anchor.x == 0 && state.anchor.y == 0)
            || get_distance(ctx.my_x, ctx.my_y, state.anchor.x, state.anchor.y) > 40)
    {
        state.anchor = IVec2 {
            x: ctx.my_x,
            y: ctx.my_y,
        };
    }
    if ctx.my_in_town {
        return Some(AutoHuntAction::None);
    }
    None
}
