//! Arena-backed pure-Rust 3D field actor manager (`FieldActorsArena`) replacing intrusive
//! C++ `TreeNode*` / `TMHuman*` pointers (**Phase 3 — Wave 18 Part B**).

#![forbid(unsafe_code)]

use std::collections::HashMap;
use tmclient_combat::packets::{DamEntry, MoveStopState};
use tmclient_common::combat::get_speed;
use tmclient_common::types::{HeightGridInfo, MAX_EQUIP, Score, SpellEntry};
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_entities::motion_fsm::{
    MOTION_ATTACK01, MOTION_DIE, MOTION_LEVELUP, MOTION_RUN, MOTION_STAND01, MOTION_STRIKE, MOTION_WALK,
    compute_race_scale,
};
use tmclient_net::header::PacketHeader;
use tmclient_scene::attack_impact::{
    TargetHpState, apply_direct_damage_hp, apply_direct_heal_hp, check_offscreen_attacker_should_req_mob,
};
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_scene::{human_look::*, human_look_wire::*, human_mount::*, human_move::*, human_route::*, pkt_wire::*};

use super::preview_3d::{apply_actor_motion, compute_turn_target, poll_actor_frame_sfx, step_actor_kinematics};
use super::{ActorId, ActorOverheadHud, BoneAuraAttachment, FieldActor, Ray3D};
use crate::scenes::{EnteredFieldState, decode_score_48};
use crate::vfx_render::decode_cnf_mob_kill_wire;

/// Field entity removal, movement, combat, equip, motion, and score/etc opcodes matching `shared/protocol/Opcodes.h`.
pub const OPCODE_REMOVE_MOB: u16 = 0x0165;
pub const OPCODE_ACTION_MOVE: u16 = 0x036C;
pub const OPCODE_ACTION_STOP: u16 = 0x0366;
pub const OPCODE_MOTION: u16 = 0x036A;
pub const OPCODE_UPDATE_EQUIP: u16 = 0x036B;
pub const OPCODE_UPDATE_SCORE: u16 = 0x0336;
pub const OPCODE_UPDATE_ETC: u16 = 0x0337;
pub const OPCODE_CNF_MOB_KILL: u16 = 0x0338;
pub const OPCODE_ATTACK_MULTI: u16 = 0x0367;
pub const OPCODE_ATTACK_ONE: u16 = 0x039D;
pub const OPCODE_ATTACK_TWO: u16 = 0x039E;

/// Immutable world, item-table, and animation-table context for inbound field packet dispatch.
#[derive(Clone, Copy)]
pub struct FieldPacketCtx<'a> {
    pub look: LookTableView<'a>,
    pub ani: &'a AniSoundTable,
    pub grid: HeightGridInfo,
    pub height_buf: &'a [i8],
    pub now_ms: u32,
    pub ground_h: f32,
}

/// Per-frame outputs produced by [`FieldActorsArena::step_frame`].
#[derive(Debug, Clone, Default)]
pub struct ActorFrameStepReport {
    pub sfx_to_play: Vec<i32>,
    /// Positional actor SFX `(sound_id, emitter_world_pos)` for 3D attenuation/pan (`D7-18`).
    pub sfx_events_3d: Vec<(i32, [f32; 3])>,
    pub aura_attachments: Vec<BoneAuraAttachment>,
    pub overhead_huds: Vec<ActorOverheadHud>,
    pub expired_actors: Vec<ActorId>,
}

/// Dense, `Option`-slot arena managing all active field actors with zero raw pointers.
#[derive(Debug, Clone, Default)]
pub struct FieldActorsArena {
    slots: Vec<Option<FieldActor>>,
    id_to_slot: HashMap<ActorId, usize>,
    pub local_actor_id: Option<ActorId>,
    pub local_coin: i32,
    pub local_exp: i64,
    pub local_req_hp: i32,
    pub local_req_mp: i32,
    last_local_teleport: Option<(u16, [i32; 2])>,
    last_local_action_sync: Option<([i32; 2], [i32; 2])>,
    last_hp_dam: Option<(ActorId, i16)>,
    last_local_death: bool,
    last_offscreen_req_mob: Option<u16>,
    last_attack_local_sync: Option<(i32, i32, i64)>,
    last_local_damaged_hp: Option<i32>,
}

impl FieldActorsArena {
    /// Creates an empty [`FieldActorsArena`] pre-reserved for `cap` actors.
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        let mut s = Self::default();
        (s.slots, s.id_to_slot) = (Vec::with_capacity(cap), HashMap::with_capacity(cap));
        s
    }

    /// Number of currently active actors in the arena.
    #[must_use]
    pub fn len(&self) -> usize {
        self.id_to_slot.len()
    }

    /// Returns `true` when no actors are active.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.id_to_slot.is_empty()
    }

    /// Looks up an active [`FieldActor`] by [`ActorId`].
    #[must_use]
    pub fn get(&self, id: ActorId) -> Option<&FieldActor> {
        self.id_to_slot.get(&id).and_then(|&idx| self.slots.get(idx)?.as_ref())
    }

    /// Looks up a mutable [`FieldActor`] by [`ActorId`].
    pub fn get_mut(&mut self, id: ActorId) -> Option<&mut FieldActor> {
        self.slots.get_mut(*self.id_to_slot.get(&id)?)?.as_mut()
    }

    /// Returns a reference to the local player actor, if spawned.
    #[must_use]
    pub fn local_actor(&self) -> Option<&FieldActor> {
        self.local_actor_id.and_then(|id| self.get(id))
    }

    /// Returns a mutable reference to the local player actor, if spawned.
    pub fn local_actor_mut(&mut self) -> Option<&mut FieldActor> {
        let id = self.local_actor_id?;
        self.get_mut(id)
    }

    /// Consumes the latest local teleport/illusion/snapback `(opcode, [target_x, target_y])`, if any.
    pub fn take_local_teleport(&mut self) -> Option<(u16, [i32; 2])> {
        self.last_local_teleport.take()
    }

    /// Consumes the latest local player HP updated by an inbound attack packet (`0x0367`/`0x039D`/`0x039E`).
    pub fn take_local_damaged_hp(&mut self) -> Option<i32> {
        self.last_local_damaged_hp.take()
    }

    /// Consumes the latest local server-driven move/stop sync `([pos_x, pos_y], [target_x, target_y])`, if any.
    pub fn take_local_action_sync(&mut self) -> Option<([i32; 2], [i32; 2])> {
        self.last_local_action_sync.take()
    }

    /// Consumes the latest `0x018A` (`MSG_SetHpDam`) `(actor_id, signed_dam)` for floating damage display.
    pub fn take_hp_dam(&mut self) -> Option<(ActorId, i16)> {
        self.last_hp_dam.take()
    }

    /// Consumes whether the local player transitioned to dead state on the last packet (`0x0292 Mode == 22` or `0x0338`).
    pub fn take_local_death(&mut self) -> bool {
        core::mem::take(&mut self.last_local_death)
    }

    /// Consumes an off-screen attacker ID that should be queried via `0x0369` (`MSG_REQMobByID`).
    pub fn take_offscreen_req_mob(&mut self) -> Option<u16> {
        self.last_offscreen_req_mob.take()
    }

    /// Consumes `(current_mp, req_mp, current_exp)` when the local player was the attacker on `0x0367`/`0x039D`/`0x039E`.
    pub fn take_attack_local_sync(&mut self) -> Option<(i32, i32, i64)> {
        self.last_attack_local_sync.take()
    }

    /// Updates `is_party` on every actor in the arena according to `party_ids`.
    pub fn sync_party_flags(&mut self, party_ids: &[u32]) {
        for a in self.slots.iter_mut().filter_map(Option::as_mut) {
            a.is_party = party_ids.contains(&u32::from(a.id.0));
        }
    }

    /// Rotates `attacker` to face `target_xz` and plays an attack animation (`MOTION_ATTACK01..=STRIKE`),
    /// resolving mounted skill motions (`Act1`/`Act2` offset `+3`, `TMHuman_Combat.cpp:535-595`, `D4-09`).
    pub fn trigger_attack_animation_with_spell(
        &mut self,
        attacker_id: ActorId,
        target_xz: [f32; 2],
        requested_motion: i32,
        spell: Option<&SpellEntry>,
        ctx: &FieldPacketCtx<'_>,
    ) {
        let Some(a) = self.get_mut(attacker_id) else {
            return;
        };
        let (dx, dz) = (target_xz[0] - a.world_pos[0], target_xz[1] - a.world_pos[2]);
        if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
            a.yaw_interp = compute_turn_target(a.yaw_rad, dx, dz);
            a.yaw_rad = a.yaw_interp[0];
            a.timers_ms[1] = ctx.now_ms;
        }
        let mounted = a.resolved_equip.mount.mounted > 0;
        let spell_motion = spell.and_then(|sp| {
            let idx = if mounted { 3 } else { 0 };
            let raw = if a.skin_mesh_type == 1 {
                sp.act2.get(idx).copied().unwrap_or(0)
            } else {
                sp.act1.get(idx).copied().unwrap_or(0)
            };
            (raw > 1).then_some(i32::from(raw) - 1)
        });
        let m = if let Some(sm) = spell_motion {
            sm
        } else if (MOTION_ATTACK01..=MOTION_STRIKE).contains(&requested_motion) {
            requested_motion
        } else {
            MOTION_ATTACK01
        };
        apply_actor_motion(a, [m, 0], false, ctx.ani, ctx.now_ms);
    }

    /// Rotates `attacker` to face `target_xz` and plays an attack animation (`MOTION_ATTACK01..=STRIKE`).
    pub fn trigger_attack_animation(
        &mut self,
        attacker_id: ActorId,
        target_xz: [f32; 2],
        requested_motion: i32,
        ctx: &FieldPacketCtx<'_>,
    ) {
        self.trigger_attack_animation_with_spell(attacker_id, target_xz, requested_motion, None, ctx);
    }

    /// Iterates over all active [`FieldActor`] instances in arena order.
    pub fn iter(&self) -> impl Iterator<Item = &FieldActor> {
        self.slots.iter().filter_map(Option::as_ref)
    }

    /// Mutably iterates over all active [`FieldActor`] instances in arena order.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut FieldActor> {
        self.slots.iter_mut().filter_map(Option::as_mut)
    }

    /// Picks the closest hovered non-local actor with Resurrection (skill 31) and stealth awareness (`D3-08`).
    #[must_use]
    pub fn pick_hovered_actor_with_skill(
        &self,
        ray: &Ray3D,
        ally_guild: u16,
        in_town: bool,
        active_skill: i32,
        has_jewel_glasses: bool,
    ) -> Option<(ActorId, u32)> {
        super::pick_hovered_actor_with_skill(
            ray,
            self.iter(),
            self.local_actor(),
            ally_guild,
            in_town,
            active_skill,
            has_jewel_glasses,
        )
    }

    /// Picks the closest hovered non-local actor and its silhouette edge color.
    #[must_use]
    pub fn pick_hovered_actor(&self, ray: &Ray3D, ally_guild: u16, in_town: bool) -> Option<(ActorId, u32)> {
        self.pick_hovered_actor_with_skill(ray, ally_guild, in_town, -1, false)
    }

    fn upsert(&mut self, a: FieldActor) -> ActorId {
        let id = a.id;
        let free = self.slots.iter().position(Option::is_none);
        let idx = self.id_to_slot.get(&id).copied().or(free).unwrap_or(self.slots.len());
        if idx == self.slots.len() {
            self.slots.push(None);
        }
        self.id_to_slot.insert(id, idx);
        self.slots[idx] = Some(a);
        id
    }

    /// Removes an actor by [`ActorId`], freeing its `Option` slot in the arena.
    pub fn remove_actor(&mut self, id: ActorId) -> Option<FieldActor> {
        let idx = self.id_to_slot.remove(&id)?;
        if self.local_actor_id == Some(id) {
            self.local_actor_id = None;
        }
        self.slots.get_mut(idx)?.take()
    }

    /// Spawns the local player actor directly from [`EnteredFieldState`] (`MSG_CNFCharacterLogin`).
    pub fn spawn_from_entered_field(&mut self, st: &EnteredFieldState, ctx: &FieldPacketCtx<'_>) -> ActorId {
        let id = ActorId(st.client_id.max(1));
        let eq = resolve_packet_mob_item(ctx.look, &st.mob.equip, 0, 0, 0, 0, 0, 0, true, false);
        let s_eq = core::array::from_fn(|i| st.mob.equip[i].index.max(0) as u16);
        let sc = st.mob.current_score;
        let mut a = init_actor((id, true, [st.world_x, st.world_y], sc, s_eq), eq, ctx);
        (a.name, a.guild) = (st.mob_name, st.guild);
        a.chaos_level = if sc.chaos_rate == 0 { 75 } else { sc.chaos_rate };
        (self.local_actor_id, self.local_coin, self.local_exp) = (Some(id), st.coin, st.exp);
        (self.local_req_hp, self.local_req_mp) = (sc.hp, sc.mp);
        self.upsert(a)
    }

    /// Refreshes the local player's 3D equipment visuals from `mob.equip` (after `0x0376`/`0x0182`/`0x037A`).
    pub fn sync_local_equip(&mut self, equip: &[tmclient_common::types::Item; MAX_EQUIP], look: LookTableView<'_>) {
        let Some(a) = self.local_actor_mut() else {
            return;
        };
        let eq = resolve_packet_mob_item(look, equip, 0, 0, 0, 0, 0, 0, true, false);
        let s_eq = core::array::from_fn(|i| equip[i].index.max(0) as u16);
        a.s_equip = s_eq;
        a.resolved_equip = eq;
        a.weapon_types = [7, 6].map(|k| look.weapon_type(i32::from(s_eq[k] & 0xFFF)));
        a.god_cos = is_god_cos_or_celestial(s_eq[12], a.resolved_equip.look.face_mesh);
    }

    /// Transitions an actor to `m[0]` (`ECHAR_MOTION`), resolving `SkinMeshType == 31` remaps and dynamic FPS.
    pub fn set_actor_motion(&mut self, id: ActorId, m: [i32; 2], t: bool, ctx: &FieldPacketCtx<'_>) -> Option<i32> {
        self.get_mut(id)
            .map(|a| apply_actor_motion(a, m, t, ctx.ani, ctx.now_ms))
    }

    /// Processes inbound field packets (`0x0364`/`0x0363`, `0x036C`/`0x0366`/`0x0368`, `0x0165`,
    /// `0x0336`/`0x0337`/`0x0338`, `0x0367`/`0x039D`/`0x039E`, `0x036A`/`0x036B`, `0x0181`/`0x018A`/`0x0292`).
    pub fn on_packet(&mut self, pkt: &[u8], ctx: &FieldPacketCtx<'_>) -> bool {
        self.on_packet_with_spells(pkt, &[], ctx)
    }

    /// Processes inbound field packets with `SkillData.bin` (`spells`) so attack packets distinguish heals from damage.
    pub fn on_packet_with_spells(&mut self, pkt: &[u8], spells: &[SpellEntry], ctx: &FieldPacketCtx<'_>) -> bool {
        let Ok(hdr) = PacketHeader::decode(pkt) else {
            return false;
        };
        let id = ActorId(hdr.id);
        match hdr.msg_type {
            OPCODE_CREATE_MOB | OPCODE_CREATE_MOB_TRADE => self.on_create_mob(pkt, hdr.msg_type, ctx),
            OPCODE_ACTION_MOVE | OPCODE_ACTION_STOP | 0x0368 => {
                decode_action_wire(pkt).is_some_and(|(op, sid, act)| self.on_action(ActorId(sid), op, &act, ctx))
            }
            OPCODE_ATTACK_MULTI | OPCODE_ATTACK_ONE | OPCODE_ATTACK_TWO => self.on_attack(pkt, spells, ctx),
            OPCODE_CNF_MOB_KILL => self.on_cnf_mob_kill(pkt, ctx),
            OPCODE_MOTION if pkt.len() >= 20 => {
                let Some(a) = self.target_mut(id) else { return false };
                let m = i32::from(i16::from_le_bytes([pkt[12], pkt[13]]));
                if m >= 0 {
                    apply_actor_motion(a, [m, 0], false, ctx.ani, ctx.now_ms);
                }
                true
            }
            OPCODE_UPDATE_EQUIP if pkt.len() >= 60 => self.on_update_equip(id, pkt, ctx.look),
            0x0193 if pkt.len() >= 16 => {
                // `TMHuman::OnPacketSetClan` (`TMHuman_Packets.cpp:1940-1954`, `D4-09`): `Parm == 4` marks ally summon.
                let Some(a) = self.target_mut(id) else { return false };
                a.is_summon = i32_at(pkt, 12) == 4;
                true
            }
            OPCODE_REMOVE_MOB => self.on_remove_mob(id, pkt, ctx.ani, ctx.now_ms),
            OPCODE_UPDATE_SCORE if pkt.len() >= 148 => self.on_update_score(id, pkt, ctx.look),
            OPCODE_UPDATE_ETC if pkt.len() >= 44 && (id.0 == 0 || self.local_actor_id == Some(id)) => {
                self.local_exp = i64::from_le_bytes(pkt[16..24].try_into().unwrap_or([0; 8]));
                self.local_coin = i32_at(pkt, 40);
                true
            }
            0x0181 if pkt.len() >= 20 => {
                let is_local = id.0 == 0 || self.local_actor_id == Some(id);
                let Some(a) = self.target_mut(id) else { return false };
                let hp = i32_at(pkt, 12);
                let mp = i32_at(pkt, 16);
                let was_dead = a.move_state.is_dead || a.death_state.0 != 0;
                (a.score.hp, a.score.mp) = (hp, mp);
                if hp > 0 && was_dead {
                    (a.move_state.is_dead, a.death_state) = (false, (0, 0));
                    apply_actor_motion(a, [MOTION_LEVELUP, 0], false, ctx.ani, ctx.now_ms);
                }
                if is_local && pkt.len() >= 28 {
                    self.local_req_hp = i32_at(pkt, 20);
                    self.local_req_mp = i32_at(pkt, 24);
                }
                true
            }
            0x018A if pkt.len() >= 18 => {
                let Some(a) = self.target_mut(id) else { return false };
                let aid = a.id;
                a.score.hp = i32_at(pkt, 12);
                let dam = i16::from_le_bytes([pkt[16], pkt[17]]);
                if dam != 0 {
                    self.last_hp_dam = Some((aid, dam));
                }
                true
            }
            0x0292 if pkt.len() >= 18 => {
                let is_local = id.0 == 0 || self.local_actor_id == Some(id);
                let Some(a) = self.target_mut(id) else { return false };
                a.score.hp = i32_at(pkt, 12);
                let mode = i16::from_le_bytes([pkt[16], pkt[17]]);
                if mode == 22 {
                    (
                        a.move_state.is_dead,
                        a.death_state,
                        a.timers_ms[2],
                        a.move_state.max_route_index,
                    ) = (true, (1, 1), ctx.now_ms, 0);
                    apply_actor_motion(a, [MOTION_DIE, 0], false, ctx.ani, ctx.now_ms);
                    if is_local {
                        self.last_local_death = true;
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn on_attack(&mut self, pkt: &[u8], spells: &[SpellEntry], ctx: &FieldPacketCtx<'_>) -> bool {
        let Some(atk) = decode_attack_wire(pkt) else {
            return false;
        };
        let local_id = self.local_actor_id.map_or(0, |a| a.0);
        let attacker_id = ActorId(atk.attacker_id);
        let first_target = atk.dam.first().map(|d| d.target_id).filter(|&t| t != 0);
        let target_xz = first_target
            .and_then(|tid| self.get(ActorId(tid)).map(|a| [a.world_pos[0], a.world_pos[2]]))
            .unwrap_or([f32::from(atk.target_x) + 0.5, f32::from(atk.target_y) + 0.5]);

        if self.get(attacker_id).is_none() {
            let mut dam13 = [DamEntry::default(); 13];
            for (dst, src) in dam13.iter_mut().zip(atk.dam.iter().take(atk.target_count)) {
                *dst = DamEntry {
                    target_id: src.target_id,
                    damage: src.damage,
                };
            }
            if atk.attacker_id != 0
                && check_offscreen_attacker_should_req_mob(&dam13, atk.target_count, local_id, atk.skill_index)
            {
                self.last_offscreen_req_mob = Some(atk.attacker_id);
            }
        } else {
            let is_local_echo = atk.attacker_id == local_id && atk.flag_local == 0;
            let already_attacking = self
                .get(attacker_id)
                .is_some_and(|a| matches!(a.motion, MOTION_ATTACK01..=MOTION_STRIKE));
            if !is_local_echo || !already_attacking {
                let sp = (atk.skill_index >= 0)
                    .then(|| spells.get(atk.skill_index as usize))
                    .flatten();
                self.trigger_attack_animation_with_spell(attacker_id, target_xz, i32::from(atk.motion), sp, ctx);
            }
            if atk.attacker_id == local_id {
                if let Some(me) = self.get_mut(attacker_id)
                    && atk.current_mp >= 0
                {
                    me.score.mp = atk.current_mp;
                }
                if atk.req_mp >= 0 {
                    self.local_req_mp = atk.req_mp;
                }
                if atk.current_exp > 0 {
                    self.local_exp = atk.current_exp;
                }
                self.last_attack_local_sync = Some((atk.current_mp, atk.req_mp, atk.current_exp));
            }
        }

        let is_heal_skill = atk.skill_index >= 0
            && spells
                .get(atk.skill_index as usize)
                .is_some_and(|sp| sp.instance_type == 6);
        let flag_local = atk.flag_local != 0;
        for d in atk.dam.iter().take(atk.target_count).filter(|d| d.target_id != 0) {
            // `-3` / `-4` = miss on wire; `0` = no HP change.
            if d.damage == -3 || d.damage == -4 || d.damage == 0 {
                continue;
            }
            let tid = ActorId(d.target_id);
            let is_me = tid.0 == local_id && local_id != 0;
            let (mut req_hp_i32, mut req_mp_i32) = (self.local_req_hp, self.local_req_mp);
            let mut update_local_req = false;
            let mut local_damaged_hp: Option<i32> = None;
            {
                let Some(t) = self.get_mut(tid) else { continue };
                let heal = is_heal_skill || d.damage <= -6;
                if t.big_hp.1 > 0 || t.score.max_hp <= i32::from(i16::MAX) {
                    let mut st = TargetHpState {
                        hp: t.score.hp.clamp(0, i32::from(i16::MAX)) as i16,
                        max_hp: t.score.max_hp.clamp(0, i32::from(i16::MAX)) as i16,
                        mp: t.score.mp.clamp(0, i32::from(i16::MAX)) as i16,
                        max_mp: t.score.max_mp.clamp(0, i32::from(i16::MAX)) as i16,
                        big_hp: t.big_hp.0,
                        max_big_hp: t.big_hp.1,
                        damage_rate: 1,
                    };
                    let mut req_hp = req_hp_i32.clamp(0, i32::from(u16::MAX)) as u16;
                    let mut req_mp = req_mp_i32.max(0) as u32;
                    if heal {
                        let heal_raw = if d.damage > 0 { -d.damage } else { d.damage };
                        apply_direct_heal_hp(&mut st, is_me, flag_local, heal_raw, &mut req_hp, false);
                    } else {
                        apply_direct_damage_hp(
                            &mut st,
                            is_me,
                            flag_local,
                            d.damage,
                            atk.attacker_id,
                            atk.req_mp,
                            &mut req_hp,
                            &mut req_mp,
                            false,
                        );
                    }
                    t.score.hp = i32::from(st.hp);
                    if t.big_hp.1 > 0 {
                        t.big_hp.0 = st.big_hp;
                    }
                    if is_me {
                        local_damaged_hp = Some(t.score.hp);
                        if !flag_local {
                            (req_hp_i32, req_mp_i32, update_local_req) = (i32::from(req_hp), req_mp as i32, true);
                        }
                    }
                } else if !flag_local {
                    // High-HP (> 32767) characters/bosses without BigHp: saturating 32-bit HP update.
                    let delta = d.damage.clamp(-1_000_000, 1_000_000);
                    if heal {
                        let amt = delta.abs();
                        t.score.hp = t.score.hp.saturating_add(amt).min(t.score.max_hp.max(t.score.hp));
                    } else if delta > 0 {
                        t.score.hp = t.score.hp.saturating_sub(delta).max(0);
                    }
                    if is_me {
                        local_damaged_hp = Some(t.score.hp);
                        (req_hp_i32, update_local_req) = (t.score.hp, true);
                    }
                }
                if !heal
                    && d.damage > 0
                    && t.score.hp > 0
                    && t.move_state.max_route_index == 0
                    && !matches!(t.motion, MOTION_ATTACK01..=MOTION_STRIKE | MOTION_DIE)
                {
                    apply_actor_motion(t, [MOTION_STRIKE, 0], false, ctx.ani, ctx.now_ms);
                }
            }
            if let Some(hp) = local_damaged_hp {
                self.last_local_damaged_hp = Some(hp);
            }
            if update_local_req {
                (self.local_req_hp, self.local_req_mp) = (req_hp_i32, req_mp_i32);
            }
        }
        true
    }

    fn on_cnf_mob_kill(&mut self, pkt: &[u8], ctx: &FieldPacketCtx<'_>) -> bool {
        let Some(mk) = decode_cnf_mob_kill_wire(pkt) else {
            return false;
        };
        let killed_id = ActorId(mk.killed_mob);
        let is_local_killed = self.local_actor_id == Some(killed_id);
        if let Some(a) = self.get_mut(killed_id) {
            (
                a.score.hp,
                a.move_state.is_dead,
                a.death_state,
                a.timers_ms[2],
                a.move_state.max_route_index,
            ) = (0, true, (1, 1), ctx.now_ms, 0);
            apply_actor_motion(a, [MOTION_DIE, 0], false, ctx.ani, ctx.now_ms);
            if is_local_killed {
                self.last_local_death = true;
            }
        }
        if self.local_actor_id == Some(ActorId(mk.killer)) && mk.exp > 0 {
            self.local_exp = mk.exp;
        }
        true
    }

    fn on_update_equip(&mut self, id: ActorId, pkt: &[u8], look: LookTableView<'_>) -> bool {
        let Some(a) = self.target_mut(id) else { return false };
        let mut s_eq: [u16; MAX_EQUIP] = core::array::from_fn(|i| u16_at(pkt, 12 + i * 2));
        let eq2: [u8; MAX_EQUIP] = pkt[44..60].try_into().unwrap_or([0; MAX_EQUIP]);
        let mut eq = resolve_packet_equip_item(look, &s_eq, 0, &a.resolved_equip, false);
        let m_id = s_eq[14] & 0xFFF;
        if m_id != 0 && eq2[14] != 0 && !(3980..3999).contains(&m_id) {
            let m = &mut eq.mount;
            let (lk, sn, os) = (&mut m.look, &mut m.sanc, &mut m.old_sanc);
            apply_mount_costume(u32::from(eq2[14]), lk, sn, os, &mut m.skin_mesh_type, &mut m.scale);
        }
        apply_color_item(&mut eq.sanc_info, &mut eq.color_info, &eq2, false);
        mirror_dual_wield_if_wtype_41(look, (s_eq[6] & 0xFFF) as i16, &mut eq.look, &mut eq.sanc_info);
        a.s_equip = s_eq;
        a.resolved_equip = eq;
        a.weapon_types = [7, 6].map(|k| look.weapon_type(i32::from(s_eq[k] & 0xFFF)));
        a.god_cos = is_god_cos_or_celestial(s_eq[12], a.resolved_equip.look.face_mesh);
        // `D3-12`: recalculate height, race/skin, scale, and speed whenever `0x036B` updates equipment/mount.
        let hd = a.resolved_equip.head_index;
        let (cid, lv, cn, sp3, is_loc) = (
            u32::from(a.id.0),
            a.score.level,
            a.score.con_stat,
            a.score.special[3],
            a.is_local_player,
        );
        let (bs, cls, skin) = compute_char_height_and_race(look, cid, false, lv, cn, hd, sp3, !is_loc);
        (a.class_id, a.skin_mesh_type) = (cls, skin);
        a.scale = compute_race_scale(hd, bs, sp3);
        a.move_state.max_speed = get_speed(&a.score) as f32;
        let _ = &mut s_eq;
        true
    }

    fn on_create_mob(&mut self, pkt: &[u8], op: u16, ctx: &FieldPacketCtx<'_>) -> bool {
        let is_tr = op == OPCODE_CREATE_MOB_TRADE;
        if pkt.len() < [229, 253][usize::from(is_tr)] {
            return false;
        }
        let xy = [u16_at(pkt, 12) as i16, u16_at(pkt, 14) as i16];
        let id = ActorId(u16_at(pkt, 16));
        let mut eq2: [u8; 16] = pkt[186..202].try_into().unwrap_or([0; 16]);
        let mut s_eq: [u16; MAX_EQUIP] = core::array::from_fn(|i| u16_at(pkt, 34 + i * 2));
        let mut aff: [u16; 32] = core::array::from_fn(|i| u16_at(pkt, 66 + i * 2));
        let (mut sc, mut tdesc, mut mann) = (decode_score_48(&pkt[136..184]), [0; 24], false);
        if is_tr {
            tdesc.copy_from_slice(&pkt[228..252]);
            mann = apply_trade_mannequin_override(&mut s_eq, &mut eq2, &mut aff, &mut sc.con_stat, &tdesc);
        }
        let rnm: &[u8; 16] = pkt[18..34].try_into().unwrap_or(&[0; 16]);
        let rnk: &[u8; 26] = pkt[202..228].try_into().unwrap_or(&[0; 26]);
        let srv = pkt[if is_tr { 252 } else { 228 }] as i8;
        let (name, nick, _, tk, chaos, _) = decode_create_mob_identity(id.0, rnm, rnk, srv);
        let prev_actor = self.get(id);
        let prev_party = prev_actor.is_some_and(|a| a.is_party);
        let prev_summon = prev_actor.is_some_and(|a| a.is_summon);
        let prev = prev_actor.map(|a| a.resolved_equip).unwrap_or_default();
        let mut eq = resolve_packet_equip_item(ctx.look, &s_eq, tk, &prev, false);
        let m_id = s_eq[14] & 0xFFF;
        if m_id != 0 && eq2[14] != 0 && !(3980..3999).contains(&m_id) {
            let m = &mut eq.mount;
            let (lk, sn, os) = (&mut m.look, &mut m.sanc, &mut m.old_sanc);
            apply_mount_costume(u32::from(eq2[14]), lk, sn, os, &mut m.skin_mesh_type, &mut m.scale);
        }
        apply_color_item(&mut eq.sanc_info, &mut eq.color_info, &eq2, false);
        let mut a = init_actor((id, self.local_actor_id == Some(id), xy, sc, s_eq), eq, ctx);
        let yaw = resolve_merchant_facing_radians(sc.merchant);
        (a.yaw_rad, a.yaw_interp, a.name, a.nick, a.trade_desc, a.affect) =
            (yaw, [yaw, yaw, 0.0], name, nick, tdesc, aff);
        (a.is_trade_mannequin, a.guild, a.guild_level, a.chaos_level) =
            (mann || (is_tr && tdesc[0] != 0), u16_at(pkt, 130), pkt[132], chaos);
        a.is_party = prev_party;
        // `TMHuman.cpp:1948-1955` (`D4-09`): summons carry `^` in mob name or `0x0193` clan 4.
        a.is_summon = prev_summon || (id.0 >= 1000 && rnm.contains(&b'^'));
        self.upsert(a);
        true
    }

    fn on_action(&mut self, id: ActorId, op: u16, act: &ActionMovePacket, ctx: &FieldPacketCtx<'_>) -> bool {
        let is_local = self.local_actor_id == Some(id);
        let Some(a) = self.get_mut(id) else {
            if id.0 != 0 {
                self.last_offscreen_req_mob = Some(id.0);
            }
            return false;
        };

        // `TMHuman_Packets.cpp:89`: Chaos Cube vertical/linear 2-second glide (`effect == 7`).
        if act.effect == 7 {
            let (sxf, syf) = (act.pos_x as f32 + 0.5, act.pos_y as f32 + 0.5);
            let (txf, tyf) = (act.target_x as f32 + 0.5, act.target_y as f32 + 0.5);
            a.move_state.same_height = 1;
            a.move_state.sliding = 0;
            a.move_state.target_pos = IVec2 {
                x: act.target_x,
                y: act.target_y,
            };
            a.move_state.max_route_index = 1;
            a.move_state.last_route_index = 0;
            a.move_state.progress_rate = 0.0;
            a.move_state.route_table.fill(Vec2f { x: txf, y: tyf });
            a.move_state.route_table[0] = Vec2f { x: sxf, y: syf };
            (a.timers_ms[0], a.world_pos[0], a.world_pos[2]) = (ctx.now_ms, sxf, syf);
            return true;
        }

        // `TMHuman_Packets.cpp:84-91, 252-519`: Teleport (`0x036C` `effect >= 1 && effect != 2`),
        // snapback (`0x0368` `effect = 1, speed = 6`), and Illusion (`0x0368` `effect >= 1`)
        // run even while dead (recall/revive) and MUST NOT clobber `max_speed`.
        let is_teleport_or_snapback = (act.effect >= 1 && act.effect != 2) || (op == 0x0368 && act.effect != 0);
        if is_teleport_or_snapback {
            let (txf, tyf) = (act.target_x as f32 + 0.5, act.target_y as f32 + 0.5);
            (a.move_state.is_dead, a.death_state) = (false, (0, 0));
            (a.world_pos[0], a.world_pos[2]) = (txf, tyf);
            a.move_state.max_speed = get_speed(&a.score) as f32;
            a.move_state.target_pos = IVec2 {
                x: act.target_x,
                y: act.target_y,
            };
            a.move_state.max_route_index = 0;
            a.move_state.last_route_index = 0;
            a.move_state.progress_rate = 0.0;
            a.move_state.sliding = 0;
            a.move_state.same_height = 0;
            a.move_state.only_move = 0;
            a.move_state.route_bytes = [0; 48];
            a.move_state.route_table.fill(Vec2f { x: txf, y: tyf });
            a.timers_ms[0] = ctx.now_ms;
            apply_actor_motion(a, [MOTION_STAND01, 1], false, ctx.ani, ctx.now_ms);
            if is_local || a.is_local_player {
                self.last_local_teleport = Some((op, [act.target_x, act.target_y]));
            }
            return true;
        }

        if a.move_state.is_dead || a.death_state.0 != 0 {
            return false;
        }
        // `D3-01` (`TMHuman_Packets.cpp:75,84-85,172-250`): `0x0366` (`MSG_ActionStop`) carries the
        // final route leg (`Route[24]`) and MUST walk smoothly along it instead of teleporting!
        let (has_r, moved) = (
            c_strlen(&act.route) > 0,
            act.pos_x != act.target_x || act.pos_y != act.target_y,
        );
        let snap_stop = !has_r && !moved;
        if snap_stop {
            let (txf, tyf) = (act.target_x as f32 + 0.5, act.target_y as f32 + 0.5);
            (a.world_pos[0], a.world_pos[2]) = (txf, tyf);
            a.move_state.max_speed = if act.speed > 0 {
                act.speed.clamp(1, 7) as f32
            } else {
                get_speed(&a.score) as f32
            };
            a.move_state.target_pos = IVec2 {
                x: act.target_x,
                y: act.target_y,
            };
            a.move_state.max_route_index = 0;
            a.move_state.last_route_index = 0;
            a.move_state.progress_rate = 0.0;
            a.move_state.sliding = 0;
            a.move_state.same_height = 0;
            a.move_state.only_move = 0;
            a.move_state.route_bytes = [0; 48];
            a.move_state.route_table.fill(Vec2f { x: txf, y: tyf });
            a.timers_ms[0] = ctx.now_ms;
            apply_actor_motion(a, [MOTION_STAND01, 1], false, ctx.ani, ctx.now_ms);
            if is_local || a.is_local_player {
                self.last_local_action_sync = Some(([act.pos_x, act.pos_y], [act.target_x, act.target_y]));
            }
            return true;
        }

        a.move_state.only_move = 0;
        a.move_state.sliding = i32::from(act.effect == 2);
        let mut tmp_stop = MoveStopState::default();
        let Some(r1) = apply_packet_move(&mut a.move_state, act, ctx.grid, ctx.height_buf, &mut tmp_stop, false) else {
            if op == OPCODE_ACTION_STOP {
                let (txf, tyf) = (act.target_x as f32 + 0.5, act.target_y as f32 + 0.5);
                (a.world_pos[0], a.world_pos[2]) = (txf, tyf);
                a.move_state.max_route_index = 0;
                a.move_state.last_route_index = 0;
                apply_actor_motion(a, [MOTION_STAND01, 1], false, ctx.ani, ctx.now_ms);
                return true;
            }
            return false;
        };
        if a.move_state.max_route_index <= 0 {
            return false;
        }
        (
            a.timers_ms[0],
            a.move_state.last_route_index,
            a.move_state.progress_rate,
        ) = (ctx.now_ms, 0, 0.0);
        let (dx, dz) = (r1.x - a.world_pos[0], r1.y - a.world_pos[2]);
        if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
            a.yaw_interp = compute_turn_target(a.yaw_rad, dx, dz);
            a.timers_ms[1] = ctx.now_ms;
        }
        let m = if a.move_state.max_speed <= 2.0 {
            MOTION_WALK
        } else {
            MOTION_RUN
        };
        apply_actor_motion(a, [m, 1], false, ctx.ani, ctx.now_ms);
        if is_local || a.is_local_player {
            self.last_local_action_sync = Some(([act.pos_x, act.pos_y], [act.target_x, act.target_y]));
        }
        true
    }

    fn on_remove_mob(&mut self, id: ActorId, pkt: &[u8], ani: &AniSoundTable, now: u32) -> bool {
        let rem = if pkt.len() >= 16 { i32_at(pkt, 12) } else { 0 };
        let Some(a) = self.get_mut(id).filter(|_| matches!(rem, 1 | 2)) else {
            return self.local_actor_id != Some(id) && self.remove_actor(id).is_some();
        };
        (a.death_state.0, a.timers_ms[2]) = (rem, if rem == 2 { now.saturating_add(1_000) } else { now });
        if rem == 1 {
            (a.death_state.1, a.score.hp, a.move_state.is_dead) = (1, 0, true);
            apply_actor_motion(a, [MOTION_DIE, 0], false, ani, now);
        }
        true
    }

    fn target_mut(&mut self, id: ActorId) -> Option<&mut FieldActor> {
        // NEVER fall back to `local_actor_id` for unknown non-zero IDs (off-screen entities would
        // silently corrupt the local player's stats, HP/MP, and guild!).
        if id.0 == 0 {
            self.local_actor_mut()
        } else {
            self.get_mut(id)
        }
    }

    fn on_update_score(&mut self, id: ActorId, pkt: &[u8], look: LookTableView<'_>) -> bool {
        let Some(a) = self.target_mut(id) else { return false };
        a.score = decode_score_48(&pkt[12..60]);
        a.move_state.max_speed = get_speed(&a.score) as f32;
        a.hide = a.id.0 < 1000 && (a.score.merchant & 1) != 0;
        a.affect = core::array::from_fn(|i| u16_at(pkt, 62 + i * 2));
        (a.guild, a.guild_level) = (u16_at(pkt, 126), pkt[128]);
        if a.score.chaos_rate != 0 {
            a.chaos_level = a.score.chaos_rate;
        }
        let (sp3, is_loc) = (a.score.special[3], a.is_local_player);
        // `D4-09`: Beastmaster Avatar transform (`affect_type == 16`, value 1..5 -> monster face 22..25 / 32).
        if let Some(bm_form) = a.affect.iter().find_map(|&w| ((w >> 8) == 16).then_some(w & 0xFF)) {
            let form_face = match bm_form {
                1 => 22_u16,
                2 => 23,
                3 => 24,
                4 => 25,
                5 => 32,
                _ => a.s_equip[0],
            };
            if form_face != 0 {
                let mut tx_eq = a.s_equip;
                tx_eq[0] = form_face;
                let tx_res = resolve_packet_equip_item(look, &tx_eq, 0, &a.resolved_equip, false);
                a.resolved_equip.head_index = tx_res.head_index;
                a.resolved_equip.look.face_mesh = tx_res.look.face_mesh;
            }
        } else if a.s_equip[0] != 0 {
            let orig = resolve_packet_equip_item(look, &a.s_equip, 0, &a.resolved_equip, false);
            a.resolved_equip.head_index = orig.head_index;
            a.resolved_equip.look.face_mesh = orig.look.face_mesh;
        }
        let hd = a.resolved_equip.head_index;
        let (cid, lv, cn) = (u32::from(a.id.0), a.score.level, a.score.con_stat);
        let (bs, cls, skin) = compute_char_height_and_race(look, cid, false, lv, cn, hd, sp3, !is_loc);
        (a.class_id, a.skin_mesh_type) = (cls, skin);
        a.scale = compute_race_scale(hd, bs, sp3);
        a.big_hp = compute_boss_big_hp(a.s_equip[13], a.score.hp as i16, a.score.max_hp as i16, false);
        if is_loc {
            (self.local_req_hp, self.local_req_mp) = (i32_at(pkt, 136), i32_at(pkt, 140));
        }
        true
    }

    /// Attaches an overhead chat speech bubble to `id` (`TMHuman::SetChatMessage`, `D5-03`).
    pub fn set_actor_chat_bubble(&mut self, id: ActorId, text: &[u8], expire_ms: u32) {
        let clean = crate::widgets::trim_nul_bytes(text);
        if clean.is_empty() {
            return;
        }
        if let Some(a) = self.target_mut(id) {
            a.chat_bubble = Some((clean.to_vec(), expire_ms));
        }
    }

    /// Steps every active actor for one frame at `c.now_ms`, producing interpolated transforms,
    /// `AniSound4` SFX triggers, `+9..+15`/Anct/monster bone auras, and overhead HUD labels.
    pub fn step_frame<F>(&mut self, c: &FieldPacketCtx<'_>, ws: i32, wt: [bool; 2], mut sh: F) -> ActorFrameStepReport
    where
        F: FnMut(f32, f32) -> f32,
    {
        let mut rep = ActorFrameStepReport::default();
        for a in self.slots.iter_mut().filter_map(Option::as_mut) {
            if !step_actor_kinematics(a, c.now_ms, wt[1], c.ani, &mut sh) {
                rep.expired_actors.push(a.id);
                continue;
            }
            if a.chat_bubble
                .as_ref()
                .is_some_and(|(_, exp)| c.now_ms.wrapping_sub(*exp) < 0x8000_0000)
            {
                a.chat_bubble = None;
            }
            let sfx_before = rep.sfx_to_play.len();
            poll_actor_frame_sfx(a, (c.now_ms, ws, wt[0]), c.ani, &mut rep.sfx_to_play);
            for &sid in &rep.sfx_to_play[sfx_before..] {
                rep.sfx_events_3d.push((sid, a.world_pos));
            }
            a.collect_bone_auras(&mut rep.aura_attachments);
            if !a.hide {
                rep.overhead_huds.push(ActorOverheadHud::from_actor(a));
            }
        }
        for &exp_id in &rep.expired_actors {
            let _ = self.remove_actor(exp_id);
        }
        rep
    }
}

type SpawnArgs = (ActorId, bool, [i16; 2], Score, [u16; MAX_EQUIP]);

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn i32_at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn init_actor(args: SpawnArgs, mut eq: ResolvedHumanEquip, c: &FieldPacketCtx<'_>) -> FieldActor {
    let (id, loc, [tx, ty], sc, s_eq) = args;
    mirror_dual_wield_if_wtype_41(c.look, (s_eq[6] & 0xFFF) as i16, &mut eq.look, &mut eq.sanc_info);
    let (hd, sp3, wx, wz) = (eq.head_index, sc.special[3], f32::from(tx) + 0.5, f32::from(ty) + 0.5);
    let (bs, cls, skin) =
        compute_char_height_and_race(c.look, u32::from(id.0), false, sc.level, sc.con_stat, hd, sp3, !loc);
    let mut mv = HumanMoveState::default();
    (mv.is_my_human, mv.is_field_scene, mv.max_speed) = (loc, true, get_speed(&sc) as f32);
    (mv.target_pos.x, mv.target_pos.y) = (i32::from(tx), i32::from(ty));
    mv.route_table.fill(Vec2f { x: wx, y: wz });
    let mut a = FieldActor::default();
    (a.id, a.is_local_player, a.score, a.s_equip) = (id, loc, sc, s_eq);
    (a.class_id, a.skin_mesh_type, a.resolved_equip, a.move_state) = (cls, skin, eq, mv);
    a.weapon_types = [7, 6].map(|k| c.look.weapon_type(i32::from(s_eq[k] & 0xFFF)));
    let is_god = is_god_cos_or_celestial(s_eq[12], a.resolved_equip.look.face_mesh);
    (a.god_cos, a.scale) = (is_god, compute_race_scale(hd, bs, sp3));
    (a.world_pos, a.timers_ms) = ([wx, c.ground_h, wz], [c.now_ms, c.now_ms, 0, c.now_ms]);
    a.big_hp = compute_boss_big_hp(s_eq[13], sc.hp as i16, sc.max_hp as i16, false);
    apply_actor_motion(&mut a, [MOTION_STAND01, 1], false, c.ani, c.now_ms);
    a
}

#[inline]
const fn is_god_cos_or_celestial(costume_raw: u16, face_mesh: i16) -> bool {
    matches!(costume_raw, 4150 | 4151 | 4169..=4174 | 4176..=4179 | 4183 | 6301) || matches!(face_mesh, 40 | 64 | 80)
}
