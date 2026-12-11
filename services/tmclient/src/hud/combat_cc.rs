//! Tactical `CombatArenaSoA` field combat & `C.C` (`CcMacroState`) automation controller
//! (`FieldCombatController`) and `CombatVfxEvent` emitter (**Phase 3 — Wave 19 Part C**).

#![forbid(unsafe_code)]

use tmclient_combat::arena_soa::*;
use tmclient_combat::{
    autoskill_engine::auto_skill_use_with_move, melee_move::mob_attack, packets::*, rules::*, skill_engine::skill_use,
};
use tmclient_common::{
    combat::get_speed, item_ability::get_item_ability, item_soa::ItemTableSoA, route::get_route, types::*,
    world::get_distance,
};
use tmclient_scene::auto_hunt_soa::{
    AutoHuntAction, AutoHuntContext, AutoHuntState, CC_CHASE_RADIUS, CC_SPOT_ACQUIRE_RADIUS, CC_SPOT_KEEP_RADIUS,
    step_game_auto_upkeep,
};
use tmclient_scene::human_affects::{AffectEntry as SceneAffectEntry, HumanAffectFlags};
use tmclient_scene::human_route::IVec2;
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_scene::{human_mount::resolve_gameauto_mount_max_hp, pkt_wire::*};
use tmclient_ui::cc_macro::CcMacroState;

use crate::{clock_input::UiInputSnapshot, entities_render::*, scenes::new_wire_pkt};

/// Client-to-server ground-item pickup opcode (`MSG_GetItem = 0x0270`, `28` bytes).
pub const OPCODE_GET_ITEM: u16 = 0x0270;
/// Client-to-server consumable/feed item use opcode (`MSG_UseItem = 0x0373`, `36` bytes).
pub const OPCODE_USE_ITEM: u16 = 0x0373;

/// Visual combat event emitted from local attacks/casts and inbound `0x0367`/`0x039D`/`0x039E` packets.
#[rustfmt::skip]
#[derive(Clone, Debug, PartialEq)]
pub enum CombatVfxEvent {
    /// Visual skill or ranged weapon projectile cast (`skill_index >= 0`).
    SkillCast { /** Attacker actor ID. */ attacker_id: u16, /** Primary target actor ID. */ primary_target_id: u16, /** `SkillData` index (`0..248`). */ skill_index: i16, /** Weapon/sub-effect parameter. */ skill_parm: i8, /** Caster world `(X, Z)`. */ origin_xz: [f32; 2], /** Target world `(X, Z)`. */ target_xz: [f32; 2] },
    /// Physical melee swing (`skill_index < 0`) with resolved `SetSkillColor` trail texture.
    MeleeSwing { /** Attacker actor ID. */ attacker_id: u16, /** Primary target actor ID. */ target_id: u16, /** Swing motion (`4..=6`). */ motion: i8, /** Optional `EffectTextureList` trail texture slot. */ swing_tex_index: Option<u32>, /** Double/critical bitmask. */ double_critical: i8 },
    /// Floating damage, critical hit, miss, or heal number for a struck target.
    DamagePop { /** Attacker actor ID. */ attacker_id: u16, /** Struck target actor ID. */ target_id: u16, /** Signed damage or heal value. */ damage: i32, /** Critical-hit flag (`double_critical & 2`). */ is_critical: bool, /** Skill index (`-1` for melee). */ skill_index: i16, /** World `(X, Y, Z)` anchor. */ world_xyz: [f32; 3] },
}

/// Read-only world, table, and player data borrowed during a [`FieldCombatController`] tick.
#[rustfmt::skip]
#[derive(Clone, Copy)]
pub struct CombatStepEnv<'a> {
    /** Live field actors arena. */ pub actors: &'a FieldActorsArena,
    /** Active ground item drops. */ pub drops: &'a [GroundDropVisual],
    /** Ray-picked actor under cursor. */ pub hovered_actor: Option<ActorId>,
    /** Ray-picked ground drop ID (`10_000..`). */ pub hovered_drop_id: Option<u16>,
    /** Ground plane world `(X, Z)` under cursor. */ pub aim_xz: [f32; 2],
    /** Monotonic server clock (`dwServerTime`). */ pub server_time_ms: u32,
    /** Local player `STRUCT_MOB`. */ pub mob: &'a Mob,
    /** Global `ItemList.bin` entries. */ pub items: &'a [ItemListEntry],
    /** Optional SoA `ItemTableSoA` view. */ pub item_soa: Option<&'a ItemTableSoA>,
    /** Global `SkillData.bin` entries. */ pub spells: &'a [SpellEntry],
    /** Active terrain height-grid info. */ pub height_grid: HeightGridInfo,
    /** Raw signed heightmap samples. */ pub height_buf: &'a [i8],
}

/// Tactical manual combat and `C.C` (`CcMacroState`) `AutoSkill` / `GameAuto` controller.
#[rustfmt::skip]
#[derive(Clone, Debug, Default)]
pub struct FieldCombatController {
    /** Hot `64`-byte-aligned `CombatArenaSoA` rebuilt each tick. */ pub arena: CombatArenaSoA,
    /** Local player caster state (`m_pMyHuman`). */ pub caster: CasterState,
    /** Tactical skill-belt, cooldown, `MSG_MOVESTOP`, and packet buffer state. */ pub scene: CombatSceneState,
    /** Active party member actor IDs (`1..999`). */ pub party_ids: Vec<u32>,
    /** Currently locked `C.C` macro target entity ID (`0` when idle). */ pub auto_target_id: u32,
    /** Persistent manual attack target lock (`m_pAttackTarget`) for continuous 200ms auto-attack. */ pub locked_target_id: Option<ActorId>,
    /** Out-of-range melee target being chased (`m_pMoveTargetHuman`). */ pub pending_melee_target: Option<ActorId>,
    /** Out-of-range skill `(target_id, belt_slot)` being chased (`m_pMoveSkillTargetHuman`). */ pub pending_skill_target: Option<(ActorId, usize)>,
    /** Ground drop ID clicked at distance awaiting auto-pickup on arrival (`MoveGet`). */ pub pending_pickup_drop_id: Option<u16>,
    /** Active debuff blocking potion/consumable usage (`affect_flags.cancel != 0`, `D4-06`/`D4-10`). */ pub caster_cancel: bool,
    /** Mirrors `PNL_INVEN` visibility so `F1..F4` tab switching does not cast skills (`D4-15`). */ pub inv_open: bool,
    /** Mirrors `QolEngine.loot_enabled` / `loot_category_mask` for C.C drop filtering (`D4-16`). */ pub loot_filter_mask: Option<u16>,
    /** Local player's 32 active affects for `step_game_auto_upkeep` buff/transform checks (`D4-06`). */ pub my_affects: [SceneAffectEntry; 32],
    /** Persistent `tmclient-scene` auto-hunt upkeep state (`D4-06`). */ pub auto_hunt_state: AutoHuntState,
    last_auto_attack_ms: u32,
    last_potion_ms: u32,
    attr_rows: Vec<[u8; 1024]>,
    vfx_queue: Vec<CombatVfxEvent>,
}

impl FieldCombatController {
    /// Creates a fresh [`FieldCombatController`] with a zeroed `1024 x 1024` terrain attribute map.
    #[must_use]
    #[rustfmt::skip]
    pub fn new() -> Self { Self { attr_rows: vec![[0_u8; 1024]; 1024], ..Self::default() } }

    /// Loads the `1024 x 1024` `AttributeMap.dat` byte slice into the controller's grid.
    #[rustfmt::skip]
    pub fn set_attr_map_bytes(&mut self, raw: &[u8]) {
        self.attr_rows.resize(1024, [0_u8; 1024]);
        for (y, row) in self.attr_rows.iter_mut().enumerate() {
            let (base, end) = (y * 1024, (y * 1024 + 1024).min(raw.len()));
            if base < end { row[..end - base].copy_from_slice(&raw[base..end]); }
        }
    }

    /// Sets a single `4x4`-tile attribute cell `(ax, ay)` (`& 1` town, `& 0x40` PK zone).
    #[rustfmt::skip]
    pub fn set_attr_cell(&mut self, ax: usize, ay: usize, flags: u8) {
        if self.attr_rows.len() < 1024 { self.attr_rows.resize(1024, [0_u8; 1024]); }
        if let Some(cell) = self.attr_rows.get_mut(ay).and_then(|r| r.get_mut(ax)) { *cell = flags; }
    }

    /// Borrows the `1024 x 1024` terrain attribute matrix without stack copies.
    #[must_use]
    #[rustfmt::skip]
    pub fn attr_map(&self) -> &[[u8; 1024]; 1024] { self.attr_rows.as_slice().try_into().unwrap_or(&[[0; 1024]; 1024]) }

    /// Configures a skill belt slot (`0..20`) and marks its belt occupancy flag (unsigned `< 248` so Sephira `128..152` stay occupied).
    #[rustfmt::skip]
    pub fn set_belt_skill(&mut self, slot: usize, skill_id: i8) {
        if slot < 20 {
            let occupied = (skill_id as u8) < 248;
            self.scene.short_skills[slot] = skill_id;
            if slot < 10 { self.scene.belt2_has_item[slot] = occupied; } else { self.scene.belt3_has_item[slot - 10] = occupied; }
        }
    }

    /// Clears manual target lock, chase-to-range, and pending ground pickup state (on ground click, warp, or death).
    pub fn clear_manual_targets(&mut self) {
        self.locked_target_id = None;
        self.pending_melee_target = None;
        self.pending_skill_target = None;
        self.pending_pickup_drop_id = None;
        self.caster.has_move_target = false;
        self.caster.has_move_skill_target = false;
    }

    /// Synchronizes world/guild/PK/coin state and `TMHuman::CheckAffect` flags into `CombatSceneState` and `CasterState`.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_world_and_affect_state(
        &mut self,
        coin: i32,
        castle_war: bool,
        pk_enabled: bool,
        war_guild: i32,
        ally_guild: i32,
        my_sanc: i32,
        affects: &HumanAffectFlags,
    ) {
        self.scene.coin = coin;
        self.scene.castle_war = castle_war;
        self.scene.pk_enabled = pk_enabled;
        self.scene.war_guild = war_guild as u16;
        self.scene.ally_guild = ally_guild as u16;
        self.scene.my_sanc = my_sanc;
        self.caster.party = !self.party_ids.is_empty();
        self.caster.cant_attk = affects.cant_attk;
        self.caster.cant_move = affects.cant_move;
        self.caster.skill_black = affects.skill_black != 0;
        self.caster.dilpunch_jewel = affects.dilpunch_jewel != 0;
        self.caster.jewel_glasses = affects.jewel_glasses != 0;
        self.caster_cancel = affects.cancel != 0;
    }

    /// Drains queued combat notice indices (`chat_messages` + `panel_msg_index`) so MP/cooldown failures surface in UI.
    pub fn drain_combat_notices(&mut self) -> (Vec<usize>, Option<(usize, u32)>) {
        let msgs = core::mem::take(&mut self.scene.chat_messages);
        let panel = self.scene.panel_msg_index.take().map(|idx| (idx, 2_000_u32));
        (msgs, panel)
    }

    /// Computes normalized remaining cooldown `[0.0, 1.0]` for the 10 visible slots of `belt_page` (`0` or `1`).
    #[must_use]
    pub fn belt_cooldown_fractions(&self, belt_page: usize, spells: &[SpellEntry], now_ms: u32) -> [f32; 10] {
        let base = usize::from(belt_page != 0) * 10;
        core::array::from_fn(|col| {
            let raw_u = self.scene.short_skills[base + col] as u8;
            if raw_u >= 248 {
                return 0.0;
            }
            let sk = if raw_u > 104 {
                raw_u.wrapping_add(95) as usize
            } else {
                raw_u as usize
            };
            if sk >= self.scene.skill_last_time.len() {
                return 0.0;
            }
            let last = self.scene.skill_last_time[sk];
            if last == 0 {
                return 0.0;
            }
            let mut delay_s = spells.get(sk).map_or(0, |sp| sp.delay);
            if delay_s <= 0 {
                return 0.0;
            }
            // `D4-16` (`skill_engine.rs` parity): `+9` full armor set reduces delay by 1s; `dilpunch_jewel` halves delay.
            if self.scene.my_sanc >= 9 && delay_s > 1 {
                delay_s -= 1;
            }
            let mut delay_ms = (delay_s as u32).saturating_mul(1_000);
            if self.caster.dilpunch_jewel {
                delay_ms = (delay_ms / 2).max(250);
            }
            let elapsed = now_ms.wrapping_sub(last);
            if elapsed >= delay_ms {
                0.0
            } else {
                1.0 - (elapsed as f32 / delay_ms as f32)
            }
        })
    }

    /// Drains all outbound combat/movement/pickup/potion wire packets accumulated so far.
    #[rustfmt::skip]
    pub fn drain_outbound_packets(&mut self) -> Vec<Vec<u8>> { core::mem::take(&mut self.scene.sent_packets) }
    /// Drains all [`CombatVfxEvent`] items emitted by local casts and inbound attack packets.
    #[rustfmt::skip]
    pub fn drain_vfx_events(&mut self) -> Vec<CombatVfxEvent> { core::mem::take(&mut self.vfx_queue) }

    /// Rebuilds [`CombatArenaSoA`] and [`CasterState`] from [`FieldActorsArena`].
    #[rustfmt::skip]
    pub fn sync_from_actors(&mut self, actors: &FieldActorsArena, hovered: Option<ActorId>) {
        if self.attr_rows.len() < 1024 { self.attr_rows.resize(1024, [0_u8; 1024]); }
        let mut ents = Vec::with_capacity(actors.len());
        for a in actors.iter() {
            let die = a.death_state.0 != 0 || a.move_state.is_dead;
            let mut ce = CombatEntity::default();
            (ce.id, ce.pos, ce.height) = (u32::from(a.id.0), [a.world_pos[0], a.world_pos[2]], a.world_pos[1]);
            (ce.class, ce.head_index, ce.face_mesh) = (a.class_id, a.resolved_equip.head_index, a.resolved_equip.look.face_mesh);
            (ce.guild, ce.mantua, ce.die, ce.party) = (a.guild, a.resolved_equip.mantua, i8::from(die), a.is_party);
            (ce.summons, ce.shadow) = (i8::from(a.is_summon), i8::from(a.is_stealthed()));
            (ce.mouse_over, ce.merchant_nibble) = (hovered == Some(a.id), a.score.merchant & 0x0F);
            (ce.has_trade_desc, ce.in_castle_zone) = (a.is_trade_mannequin || a.trade_desc[0] != 0, self.scene.castle_war || a.in_castle_zone());
            ents.push(ce);
            if a.is_local_player || actors.local_actor_id == Some(a.id) {
                let (tx, ty) = (a.world_pos[0] as i32, a.world_pos[2] as i32);
                (self.caster.id, self.caster.pos, self.caster.class) = (ce.id, ce.pos, a.class_id);
                (self.caster.head_index, self.caster.costume) = (ce.head_index, a.resolved_equip.costume);
                (self.caster.guild, self.caster.mantua, self.caster.hide) = (a.guild, ce.mantua, i8::from(a.is_stealthed()));
                self.caster.moving = a.move_state.max_route_index > 0 && a.move_state.progress_rate < 1.0;
                (self.caster.sliding, self.caster.motion, self.caster.progress_rate) = (a.move_state.sliding != 0, a.motion, a.move_state.progress_rate);
                if !self.caster.moving || self.caster.last_send_target_pos == [0, 0] {
                    (self.caster.last_send_target_pos, self.scene.move_stop.next_x, self.scene.move_stop.next_y) = ([tx, ty], tx, ty);
                }
                self.scene.human_speed = get_speed(&a.score);
            }
        }
        let attr: &[[u8; 1024]; 1024] = self.attr_rows.as_slice().try_into().unwrap_or(&[[0; 1024]; 1024]);
        self.arena.rebuild_from_slice(&ents, attr);
        self.scene.mouse_over_idx = hovered.and_then(|h| self.arena.find_by_id(u32::from(h.0)));
    }

    /// Executes a manual melee/ranged basic attack against `target` (or `env.hovered_actor`).
    #[rustfmt::skip]
    pub fn manual_melee_attack(&mut self, target: Option<ActorId>, env: &CombatStepEnv<'_>) -> i32 { self.sync_from_actors(env.actors, target.or(env.hovered_actor)); self.run_melee_idx(self.scene.mouse_over_idx, true, env) }
    #[rustfmt::skip]
    fn run_melee_idx(&mut self, idx: Option<usize>, allow_move: bool, e: &CombatStepEnv<'_>) -> i32 {
        (self.caster.has_move_target, self.scene.try_get_item_from_ground, self.scene.mouse_over_idx) = (false, false, idx);
        if let Some(i) = idx.filter(|&i| i < self.arena.len()) { self.arena.flags[i] |= ENT_MOUSE_OVER; self.arena.aos_fallback[i].mouse_over = true; }
        let aim = idx.filter(|_| e.aim_xz == self.caster.pos).map_or(e.aim_xz, |i| [self.arena.pos_x[i], self.arena.pos_y[i]]);
        let (mark, wp) = (self.scene.sent_packets.len(), if allow_move { 0 } else { 4 });
        let attr: &[[u8; 1024]; 1024] = self.attr_rows.as_slice().try_into().unwrap_or(&[[0; 1024]; 1024]);
        let rc = mob_attack(&self.arena, &mut self.caster, &mut self.scene, wp, aim, e.server_time_ms, e.mob, e.items, e.item_soa, e.height_grid, e.height_buf, attr, false, false);
        self.harvest_local_attack_vfx(mark, e.actors);
        if allow_move && self.caster.has_move_target { self.emit_approach_action(self.scene.vec_my_next, e); }
        if self.scene.try_get_item_from_ground { self.scene.try_get_item_from_ground = false; let _ = self.try_pickup_drop(e.hovered_drop_id, false, None, e); }
        rc
    }

    /// Executes a manual skill cast from belt `slot` (`0..20`) against `target` or `env.aim_xz`.
    #[rustfmt::skip]
    pub fn manual_skill_cast(&mut self, slot: usize, target: Option<ActorId>, e: &CombatStepEnv<'_>) -> i32 {
        self.sync_from_actors(e.actors, target.or(e.hovered_actor));
        (self.scene.select_short_skill, self.caster.has_move_skill_target, self.scene.request_approach_route) = (slot.min(19) as i8, false, false);
        let t_idx = target.and_then(|id| self.arena.find_by_id(u32::from(id.0))).or(self.scene.mouse_over_idx);
        self.scene.mouse_over_idx = t_idx;
        if let Some(i) = t_idx.filter(|&i| i < self.arena.len()) { self.arena.flags[i] |= ENT_MOUSE_OVER; self.arena.aos_fallback[i].mouse_over = true; }
        let mark = self.scene.sent_packets.len();
        let attr: &[[u8; 1024]; 1024] = self.attr_rows.as_slice().try_into().unwrap_or(&[[0; 1024]; 1024]);
        let rc = skill_use(&self.arena, &self.party_ids, &mut self.caster, &mut self.scene, t_idx, e.aim_xz, e.server_time_ms, true, e.mob, e.items, e.item_soa, e.spells, e.height_grid, e.height_buf, attr, false, false);
        self.harvest_local_attack_vfx(mark, e.actors);
        if self.caster.has_move_skill_target || self.scene.request_approach_route {
            self.scene.request_approach_route = false;
            self.emit_approach_action(self.scene.vec_my_next, e);
        }
        rc
    }

    /// Steps one frame of manual combat input (`F1..F10`, left/right click, target lock/chase,
    /// ground auto-pickup) AND `C.C` (`CcMacroState`) automation.
    pub fn step_tick(&mut self, snap: &UiInputSnapshot, cc: &mut CcMacroState, env: &CombatStepEnv<'_>) {
        self.sync_from_actors(env.actors, env.hovered_actor);
        (
            self.scene.alt_pressed,
            self.scene.left_btn_down,
            self.scene.belt3_visible,
        ) = (snap.alt, snap.left_down, cc.skill_belt_page != 0);
        // Dead-player guard: never emit manual attacks/skills/pickups while `hp <= 0` (`tmsrv-core/attack.rs:48-52`).
        if env.mob.current_score.hp <= 0 {
            self.clear_manual_targets();
            return;
        }
        let page_off = usize::from(cc.skill_belt_page != 0) * 10;
        for &vk in &snap.keys_pressed {
            if (0x70..=0x79).contains(&vk) {
                // `D4-15` (`TMFieldScene_Input.cpp:640-662`): `F1..F4` switches inventory bags when open.
                if self.inv_open && (0x70..=0x73).contains(&vk) {
                    continue;
                }
                let slot = page_off + usize::from(vk - 0x70);
                let target = env.hovered_actor.or(self.locked_target_id);
                let before = self.scene.sent_packets.len();
                let _ = self.manual_skill_cast(slot, target, env);
                let sent_attack = self.scene.sent_packets[before..]
                    .iter()
                    .any(|p| p.len() >= 12 && u16::from_le_bytes([p[4], p[5]]) != OPCODE_ACTION);
                if (self.caster.has_move_skill_target || self.scene.request_approach_route)
                    && !sent_attack
                    && let Some(tid) = target
                {
                    self.pending_skill_target = Some((tid, slot));
                }
            }
        }
        if snap.left_just_pressed && env.hovered_actor.is_some() {
            self.pending_pickup_drop_id = None;
            self.pending_skill_target = None;
            let tid = env.hovered_actor;
            let allow_move = !snap.shift; // `D4-15`: `Shift+LMB` attacks stationary without walking.
            self.sync_from_actors(env.actors, tid);
            let _ = self.run_melee_idx(self.scene.mouse_over_idx, allow_move, env);
            if let Some(target_id) = tid
                && env
                    .actors
                    .get(target_id)
                    .is_some_and(|a| !a.move_state.is_dead && a.death_state.0 == 0 && (a.score.merchant & 0x0F) == 0)
            {
                // `D4-04`: only lock continuous auto-attack when `auto_attack` (`Y`) is enabled.
                self.locked_target_id = (self.scene.auto_attack != 0).then_some(target_id);
                self.pending_melee_target = (allow_move && self.caster.has_move_target).then_some(target_id);
                self.last_auto_attack_ms = env.server_time_ms;
            }
        } else if snap.left_just_pressed && env.hovered_drop_id.is_some() {
            self.clear_manual_targets();
            self.pending_pickup_drop_id = env.hovered_drop_id;
            if self.try_pickup_drop(env.hovered_drop_id, true, None, env)
                && self.pending_pickup_drop_id.is_some_and(|did| {
                    env.drops.iter().any(|d| {
                        d.item_id == did
                            && get_distance(
                                self.caster.pos[0] as i32,
                                self.caster.pos[1] as i32,
                                i32::from(d.grid_xy[0]),
                                i32::from(d.grid_xy[1]),
                            ) <= 1
                    })
                })
            {
                self.pending_pickup_drop_id = None;
            }
        }
        if snap.right_just_released {
            let slot = self.scene.select_short_skill.clamp(0, 19) as usize;
            let target = env.hovered_actor.or(self.locked_target_id);
            let before = self.scene.sent_packets.len();
            let _ = self.manual_skill_cast(slot, target, env);
            // `D4-03`: `manual_skill_cast` pushes `OPCODE_ACTION` when out of range, so check for
            // any non-movement attack packet instead of `sent_packets.len() == before`!
            let sent_attack = self.scene.sent_packets[before..]
                .iter()
                .any(|p| p.len() >= 12 && u16::from_le_bytes([p[4], p[5]]) != OPCODE_ACTION);
            if (self.caster.has_move_skill_target || self.scene.request_approach_route)
                && !sent_attack
                && let Some(tid) = target
            {
                self.pending_skill_target = Some((tid, slot));
            }
        }
        self.step_pending_manual_loops(env);
        if cc.game_auto > 0 {
            self.step_cc_macro(cc, env);
        }
    }

    /// Drives persistent target lock (`200ms` auto-attack), chase-to-range melee/skill execution, and
    /// ground drop auto-pickup upon arrival (`TMFieldScene_FrameMove.cpp:328-329, 472-485`).
    fn step_pending_manual_loops(&mut self, env: &CombatStepEnv<'_>) {
        if let Some(drop_id) = self.pending_pickup_drop_id {
            let Some(drop) = env.drops.iter().find(|d| d.item_id == drop_id) else {
                self.pending_pickup_drop_id = None;
                return;
            };
            let (cx, cy) = (self.caster.pos[0] as i32, self.caster.pos[1] as i32);
            let (gx, gy) = (i32::from(drop.grid_xy[0]), i32::from(drop.grid_xy[1]));
            if get_distance(cx, cy, gx, gy) <= 1 {
                if self.try_pickup_drop(Some(drop_id), false, None, env) {
                    self.pending_pickup_drop_id = None;
                }
            } else if !self.caster.moving {
                self.emit_approach_action([gx, gy], env);
            }
            return;
        }
        if let Some((tid, slot)) = self.pending_skill_target {
            let alive = env
                .actors
                .get(tid)
                .is_some_and(|a| !a.move_state.is_dead && a.death_state.0 == 0 && a.score.hp > 0);
            if !alive {
                self.pending_skill_target = None;
            } else if !self.caster.moving || env.server_time_ms.wrapping_sub(self.last_auto_attack_ms) >= 200 {
                let before = self.scene.sent_packets.len();
                let aim = env
                    .actors
                    .get(tid)
                    .map_or(env.aim_xz, |a| [a.world_pos[0], a.world_pos[2]]);
                let _ = self.manual_skill_cast(slot, Some(tid), &CombatStepEnv { aim_xz: aim, ..*env });
                let sent_attack = self.scene.sent_packets[before..]
                    .iter()
                    .any(|p| p.len() >= 12 && u16::from_le_bytes([p[4], p[5]]) != OPCODE_ACTION);
                if sent_attack {
                    self.pending_skill_target = None;
                }
                self.last_auto_attack_ms = env.server_time_ms;
            }
            return;
        }
        if let Some(tid) = self.pending_melee_target.or(self.locked_target_id) {
            let alive = env
                .actors
                .get(tid)
                .is_some_and(|a| !a.move_state.is_dead && a.death_state.0 == 0 && a.score.hp > 0);
            if !alive {
                self.locked_target_id = None;
                self.pending_melee_target = None;
            } else if env.server_time_ms.wrapping_sub(self.last_auto_attack_ms) >= 200 {
                let aim = env
                    .actors
                    .get(tid)
                    .map_or(env.aim_xz, |a| [a.world_pos[0], a.world_pos[2]]);
                let _ = self.manual_melee_attack(Some(tid), &CombatStepEnv { aim_xz: aim, ..*env });
                self.pending_melee_target = self.caster.has_move_target.then_some(tid);
                self.last_auto_attack_ms = env.server_time_ms;
            }
        }
    }

    #[rustfmt::skip]
    fn step_cc_macro(&mut self, cc: &mut CcMacroState, e: &CombatStepEnv<'_>) {
        if self.caster.hide == 1 || e.mob.current_score.hp <= 0 { return; }
        let (cx, cy) = (self.caster.pos[0] as i32, self.caster.pos[1] as i32);
        if cc.position_mode == 1 && ((cc.anchor_x == 0 && cc.anchor_y == 0) || get_distance(cx, cy, cc.anchor_x, cc.anchor_y) > 40) { (cc.anchor_x, cc.anchor_y) = (cx, cy); }
        if self.step_cc_potions_and_mount(cc, e) { return; }
        let in_town = {
            let attr: &[[u8; 1024]; 1024] = self.attr_rows.as_slice().try_into().unwrap_or(&[[0; 1024]; 1024]);
            self.caster.is_in_town(attr)
        };
        // `D4-06` (`TMFieldScene.cpp:780-841`): run `step_game_auto_upkeep` for auto-buffs, BM transform & auto-summons!
        self.auto_hunt_state.game_auto_mode = cc.game_auto;
        self.auto_hunt_state.position_mode = cc.position_mode;
        self.auto_hunt_state.anchor = IVec2 { x: cc.anchor_x, y: cc.anchor_y };
        self.auto_hunt_state.hp_pct_threshold = cc.hp_threshold;
        self.auto_hunt_state.mount_pct_threshold = cc.mount_threshold;
        self.auto_hunt_state.auto_hp_mp_mode = cc.potion_mode;
        self.auto_hunt_state.skill_belt_switch = cc.skill_belt_page;
        self.auto_hunt_state.auto_target_id = self.auto_target_id;
        let upkeep_ctx = AutoHuntContext {
            my_id: self.caster.id,
            scene_id: self.scene.scene_id,
            my_x: cx,
            my_y: cy,
            last_send_target: IVec2 { x: self.caster.last_send_target_pos[0], y: self.caster.last_send_target_pos[1] },
            move_stop: self.scene.move_stop,
            my_mantua: self.caster.mantua,
            my_merchant_nibble: 0,
            my_hide: self.caster.hide != 0,
            my_die: e.mob.current_score.hp <= 0,
            my_delay_del: false,
            my_skill_black: self.caster.skill_black,
            my_jewel_glasses: self.caster.jewel_glasses,
            my_in_town: in_town,
            my_motion: self.caster.motion,
            has_pending_transition: false,
            pk_enabled: self.scene.pk_enabled,
            castle_war: self.scene.castle_war,
            war_guild: self.scene.war_guild,
            shift_held: false,
            server_time: e.server_time_ms,
            short_skills: &self.scene.short_skills,
            skill_last_time: &self.scene.skill_last_time,
            my_affects: &self.my_affects,
            mob: e.mob,
            look_table: LookTableView::Aos(e.items),
            spells: e.spells,
            height_grid: e.height_grid,
            height_buf: e.height_buf,
            tick_cache: None,
        };
        if let Some(AutoHuntAction::CastBuffSlot(slot)) = step_game_auto_upkeep(&mut self.auto_hunt_state, &upkeep_ctx, true, false) {
            let prev_sel = self.scene.select_short_skill;
            let cast_res = self.manual_skill_cast(usize::from(slot), None, e);
            self.scene.select_short_skill = prev_sel;
            if cast_res != 0 {
                return;
            }
        }
        let attr: &[[u8; 1024]; 1024] = self.attr_rows.as_slice().try_into().unwrap_or(&[[0; 1024]; 1024]);
        let (before, allow_mv) = (self.scene.sent_packets.len(), cc.position_mode != 2);
        if matches!(cc.game_auto, 1 | 2) && !in_town {
            if let Some(t_idx) = self.acquire_cc_target(cc, cx, cy, e.height_grid, e.height_buf) {
                let aim = [self.arena.pos_x[t_idx], self.arena.pos_y[t_idx]];
                self.auto_target_id = self.arena.ids[t_idx];
                if cc.game_auto == 1 {
                    let _ = self.run_melee_idx(Some(t_idx), allow_mv, &CombatStepEnv { aim_xz: aim, ..*e });
                } else {
                    self.scene.request_approach_route = false;
                    let prev_aa = self.scene.auto_attack;
                    self.scene.auto_attack = 1;
                    let r = auto_skill_use_with_move(&self.arena, &self.party_ids, &mut self.caster, &mut self.scene, Some(t_idx), aim, e.server_time_ms, allow_mv, e.mob, e.items, e.item_soa, e.spells, e.height_grid, e.height_buf, attr, false, false);
                    self.scene.auto_attack = prev_aa;
                    self.harvest_local_attack_vfx(before, e.actors);
                    if r == 2 && self.scene.request_approach_route { self.scene.request_approach_route = false; self.emit_approach_action(self.scene.vec_my_next, e); }
                }
            } else { self.auto_target_id = 0; }
        }
        let leash = (cc.position_mode == 1).then_some([cc.anchor_x, cc.anchor_y]);
        if self.scene.sent_packets.len() == before && !self.try_pickup_drop(None, allow_mv, leash, e)
            && cc.position_mode == 1 && self.auto_target_id == 0 && (cx != cc.anchor_x || cy != cc.anchor_y)
            && e.server_time_ms >= self.scene.old_attack_time.wrapping_add(1100)
        {
            self.emit_approach_action([cc.anchor_x, cc.anchor_y], e);
        }
    }

    #[rustfmt::skip]
    fn acquire_cc_target(&self, cc: &CcMacroState, cx: i32, cy: i32, hgrid: HeightGridInfo, hbuf: &[i8]) -> Option<usize> {
        const REJECT: u16 = ENT_DIE | ENT_MERCHANT | ENT_SUMMONS | ENT_TRADE_DESC;
        let max_d = if cc.position_mode == 2 { 15 } else { CC_CHASE_RADIUS.max(12) };
        let valid = |i: usize, rad: i32| {
            let (id, tx, ty) = (self.arena.ids[i], self.arena.tile_x[i], self.arena.tile_y[i]);
            let ok = id >= 1000
                && id != self.caster.id
                && (self.arena.flags[i] & REJECT) == 0
                && !self.arena.is_in_town(i)
                && has_tile_los(cx, cy, tx, ty, hgrid, hbuf);
            ok && (cc.position_mode != 1 || get_distance(cc.anchor_x, cc.anchor_y, tx, ty) <= rad) && get_distance(cx, cy, tx, ty) <= max_d
        };
        if let Some(cur) = (self.auto_target_id != 0).then(|| self.arena.find_by_id(self.auto_target_id)).flatten().filter(|&i| valid(i, CC_SPOT_KEEP_RADIUS)) { return Some(cur); }
        (0..self.arena.len()).filter(|&i| valid(i, CC_SPOT_ACQUIRE_RADIUS)).min_by_key(|&i| get_distance(cx, cy, self.arena.tile_x[i], self.arena.tile_y[i]))
    }

    #[rustfmt::skip]
    fn step_cc_potions_and_mount(&mut self, cc: &CcMacroState, e: &CombatStepEnv<'_>) -> bool {
        if self.caster_cancel { return false; }
        if self.last_potion_ms != 0 && e.server_time_ms.wrapping_sub(self.last_potion_ms) < 250 { return false; }
        let ab = |it, k| e.item_soa.map_or_else(|| get_item_ability(e.items, it, k), |s| s.get_item_ability(it, k));
        let (m_hp, m_fd, sc) = (ab(&e.mob.equip[14], 80), ab(&e.mob.equip[14], 82), &e.mob.current_score);
        let m_max = resolve_gameauto_mount_max_hp(e.mob.equip[14].index, false);
        let need_m = (cc.mount_threshold > 0 && m_hp > 0 && m_hp < cc.mount_threshold * m_max / 100) || (m_fd > 0 && m_fd < 6);
        // `D4-06`: `potion_mode`: `0` All, `1` HP only, `2` MP only, `3` HP+MP (must enable MP when `!= 1`!).
        let need_hp = cc.hp_threshold > 0 && cc.potion_mode != 2 && sc.hp < cc.hp_threshold * sc.max_hp / 100;
        let need_mp = cc.hp_threshold > 0 && cc.potion_mode != 1 && sc.mp < cc.hp_threshold * sc.max_mp / 100;
        for (cond, kind) in [(need_m, 2), (need_hp, 0), (need_mp, 1)] {
            if cond && self.emit_auto_consumable(kind, e) { self.last_potion_ms = e.server_time_ms; return true; }
        }
        false
    }

    /// Decodes inbound `S->C` `0x0367` / `0x039D` / `0x039E` (`MSG_Attack*`) packets into [`CombatVfxEvent`]s.
    #[rustfmt::skip]
    pub fn on_inbound_packet(&mut self, pkt: &[u8], actors: &FieldActorsArena) -> bool {
        let Some(atk) = decode_attack_wire(pkt) else { return false };
        self.push_attack_cast_or_swing(&atk, actors);
        let is_critical = (atk.double_critical & 2) != 0;
        for d in atk.dam.iter().take(atk.target_count).filter(|d| d.target_id != 0) {
            let world_xyz = actors.get(ActorId(d.target_id)).map_or([f32::from(atk.target_x) + 0.5, 0.0, f32::from(atk.target_y) + 0.5], |a| a.world_pos);
            self.vfx_queue.push(CombatVfxEvent::DamagePop { attacker_id: atk.attacker_id, target_id: d.target_id, damage: d.damage, is_critical, skill_index: atk.skill_index, world_xyz });
        }
        true
    }

    #[rustfmt::skip]
    fn harvest_local_attack_vfx(&mut self, from_idx: usize, actors: &FieldActorsArena) {
        let pkts: Vec<_> = self.scene.sent_packets[from_idx.min(self.scene.sent_packets.len())..].iter().filter_map(|b| decode_attack_wire(b)).collect();
        for atk in &pkts { self.push_attack_cast_or_swing(atk, actors); }
    }

    #[rustfmt::skip]
    fn push_attack_cast_or_swing(&mut self, atk: &DecodedAttackPacket, actors: &FieldActorsArena) {
        let origin_xz = actors.get(ActorId(atk.attacker_id)).map_or([f32::from(atk.pos_x) + 0.5, f32::from(atk.pos_y) + 0.5], |a| [a.world_pos[0], a.world_pos[2]]);
        let tid = atk.dam[0].target_id;
        let target_xz = actors.get(ActorId(tid)).map_or([f32::from(atk.target_x) + 0.5, f32::from(atk.target_y) + 0.5], |a| [a.world_pos[0], a.world_pos[2]]);
        if atk.skill_index >= 0 {
            self.vfx_queue.push(CombatVfxEvent::SkillCast { attacker_id: atk.attacker_id, primary_target_id: tid, skill_index: atk.skill_index, skill_parm: atk.skill_parm, origin_xz, target_xz });
        } else {
            let head = actors.get(ActorId(atk.attacker_id)).map_or(0, |a| a.resolved_equip.head_index);
            let swing_tex_index = resolve_skill_swing_color(u32::from(atk.attacker_id), head, -1, 0).and_then(|(t, h)| (!h).then_some(t));
            self.vfx_queue.push(CombatVfxEvent::MeleeSwing { attacker_id: atk.attacker_id, target_id: tid, motion: atk.motion, swing_tex_index, double_critical: atk.double_critical });
        }
    }

    fn emit_approach_action(&mut self, [mut tx, mut ty]: [i32; 2], e: &CombatStepEnv<'_>) {
        let (sx, sy) = (self.caster.pos[0] as i32, self.caster.pos[1] as i32);
        if sx == tx && sy == ty {
            return;
        }
        if self.caster.old_move_packet_time != 0
            && e.server_time_ms.wrapping_sub(self.caster.old_move_packet_time) <= 1000
        {
            return;
        }
        let mut route = [0_u8; 24];
        let _ = get_route(sx, sy, &mut tx, &mut ty, &mut route, 12, e.height_grid, e.height_buf, 8);
        if route[0] == 0 || (sx == tx && sy == ty) {
            return;
        }
        let speed = self.scene.human_speed.clamp(1, 7);
        let pkt = encode_msg_action(
            self.caster.id as u16,
            OPCODE_ACTION,
            sx as i16,
            sy as i16,
            0,
            speed,
            &route,
            tx as u16,
            ty as u16,
        );
        self.caster.last_send_target_pos = [tx, ty];
        self.caster.old_move_packet_time = e.server_time_ms;
        self.scene.move_stop.last_x = sx;
        self.scene.move_stop.last_y = sy;
        self.scene.move_stop.next_x = tx;
        self.scene.move_stop.next_y = ty;
        self.scene.sent_packets.push(pkt.to_vec());
    }

    #[rustfmt::skip]
    fn emit_auto_consumable(&mut self, kind: u8, env: &CombatStepEnv<'_>) -> bool {
        if self.caster_cancel { return false; }
        let m_id = env.mob.equip[14].index;
        let unlocked = unlocked_carry_slots(env.mob);
        let Some(pos) = env.mob.carry[..unlocked].iter().position(|it| match kind {
            0 => matches!(it.index, 400..=404 | 428..=431 | 680..=685 | 3322 | 3431 | 3477 | 4097),
            1 => matches!(it.index, 405..=409 | 432..=435 | 686..=691 | 3323 | 3472),
            _ => is_mount_feed_item(m_id, it.index),
        }) else { return false };
        let mut pkt = new_wire_pkt(36, OPCODE_USE_ITEM, self.caster.id as u16, env.server_time_ms);
        pkt[12..20].copy_from_slice(&[1_i32.to_le_bytes(), (pos as i32).to_le_bytes()].concat());
        pkt[24..28].copy_from_slice(&(if kind == 2 { 14_i32 } else { 0_i32 }).to_le_bytes());
        pkt[28..32].copy_from_slice(&[(self.caster.pos[0] as u16).to_le_bytes(), (self.caster.pos[1] as u16).to_le_bytes()].concat());
        self.scene.sent_packets.push(pkt);
        true
    }

    fn try_pickup_drop(&mut self, want: Option<u16>, mv: bool, leash: Option<[i32; 2]>, e: &CombatStepEnv<'_>) -> bool {
        if self.scene.get_item_time != 0 && e.server_time_ms.wrapping_sub(self.scene.get_item_time) <= 1_000 {
            return false;
        }
        let (cx, cy) = (self.caster.pos[0] as i32, self.caster.pos[1] as i32);
        let cand = e
            .drops
            .iter()
            .filter(|d| {
                let (dx, dy) = (i32::from(d.grid_xy[0]), i32::from(d.grid_xy[1]));
                let ok_it = d.item.index > 0 && !matches!(d.item.index, 359 | 746 | 773 | 1733..=1736 | 3145..=3149);
                let los_ok = want.is_some() || has_tile_los(cx, cy, dx, dy, e.height_grid, e.height_buf);
                let qol_ok = want.is_some() || self.loot_filter_mask.is_none_or(|mask| mask != 0 || d.item_type == 2);
                want.is_none_or(|id| d.item_id == id)
                    && ok_it
                    && los_ok
                    && qol_ok
                    && leash.is_none_or(|[ax, ay]| get_distance(ax, ay, dx, dy) <= CC_SPOT_ACQUIRE_RADIUS)
            })
            .min_by_key(|d| get_distance(cx, cy, i32::from(d.grid_xy[0]), i32::from(d.grid_xy[1])));
        let Some(drop) = cand else { return false };
        let (gx, gy) = (i32::from(drop.grid_xy[0]), i32::from(drop.grid_xy[1]));
        let dist = get_distance(cx, cy, gx, gy);
        if dist <= 1 {
            let unlocked = unlocked_carry_slots(e.mob);
            let Some(dest_pos) = (if drop.item_type == 2 {
                Some(0)
            } else {
                e.mob.carry[..unlocked].iter().position(|it| it.index <= 0)
            }) else {
                return false;
            };
            let mut pkt = new_wire_pkt(28, OPCODE_GET_ITEM, self.caster.id as u16, e.server_time_ms);
            pkt[12..20].copy_from_slice(&[1_i32.to_le_bytes(), (dest_pos as i32).to_le_bytes()].concat());
            pkt[20..26].copy_from_slice(
                &[
                    drop.item_id.to_le_bytes(),
                    drop.grid_xy[0].to_le_bytes(),
                    drop.grid_xy[1].to_le_bytes(),
                ]
                .concat(),
            );
            self.scene.get_item_time = e.server_time_ms;
            self.scene.sent_packets.push(pkt);
            return true;
        }
        // Manual clicks (`want.is_some()`) approach from any distance; macro pickups stay within `CC_CHASE_RADIUS`.
        if mv && (want.is_some() || dist <= CC_CHASE_RADIUS) {
            self.emit_approach_action([gx, gy], e);
            return true;
        }
        false
    }
}

fn unlocked_carry_slots(mob: &Mob) -> usize {
    let mut slots = 30_usize;
    if mob.carry[60].index == 3467 {
        slots += 15;
    }
    if mob.carry[61].index == 3467 {
        slots += 15;
    }
    slots.min(60)
}

/// Grid-tile Bresenham wall LOS test (`127` = wall) so `C.C` never locks onto mobs/drops behind walls (`D4-06`).
fn has_tile_los(x0: i32, y0: i32, x1: i32, y1: i32, grid: HeightGridInfo, hbuf: &[i8]) -> bool {
    let w = grid.width as usize;
    let h = grid.height as usize;
    if w == 0 || h == 0 || hbuf.len() < w.saturating_mul(h) {
        return true;
    }
    let steps = (x1 - x0).abs().max((y1 - y0).abs());
    if steps <= 1 {
        return true;
    }
    for s in 1..steps {
        let tx = x0 + (x1 - x0) * s / steps;
        let ty = y0 + (y1 - y0) * s / steps;
        let rx = tx - grid.pos_x;
        let ry = ty - grid.pos_y;
        if rx >= 0
            && ry >= 0
            && (rx as usize) < w
            && (ry as usize) < h
            && hbuf[(ry as usize) * w + (rx as usize)] == 127
        {
            return false;
        }
    }
    true
}

/// Mount-specific feed item matcher exposed to `FieldGameplayUi` (`D6-10`).
pub(crate) fn is_mount_feed_item_pub(mount_idx: i16, item_idx: i16) -> bool {
    is_mount_feed_item(mount_idx, item_idx)
}

#[rustfmt::skip]
fn is_mount_feed_item(mount_idx: i16, item_idx: i16) -> bool {
    let m = if (2360..=2389).contains(&mount_idx) { mount_idx - 30 } else { mount_idx };
    (m == 2330 && item_idx == 2420) || (matches!(m, 2331..=2335 | 2346..=2347) && (item_idx == m + 90 || item_idx == m + 1037))
        || (matches!(m, 2336..=2345 | 2357 | 2960..=2999) && matches!(item_idx, 2426 | 3373)) || (m == 2348 && matches!(item_idx, 2438 | 3465))
        || ((2349..=2350).contains(&m) && (item_idx == m + 78 || item_idx == m + 1025)) || (matches!(m, 2351..=2353 | 2358) && matches!(item_idx, 2429 | 3376))
        || ((2354..=2356).contains(&m) && matches!(item_idx, 2430 | 3377)) || (m == 2359 && matches!(item_idx, 2439 | 3466))
}
