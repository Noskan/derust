//! Arena-backed pure-Rust 3D field actor manager (`FieldActorsArena`) replacing intrusive
//! C++ `TreeNode*` / `TMHuman*` pointers (**Phase 3 — Wave 18 Part B**).

#![forbid(unsafe_code)]

use std::collections::HashMap;
use tmclient_combat::packets::MoveStopState;
use tmclient_common::combat::get_speed;
use tmclient_common::types::{HeightGridInfo, MAX_EQUIP, Score};
use tmclient_entities::anisound_table::AniSoundTable;
use tmclient_entities::motion_fsm::{MOTION_DIE, MOTION_RUN, MOTION_STAND01, MOTION_WALK, compute_race_scale};
use tmclient_net::header::PacketHeader;
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_scene::{human_look::*, human_look_wire::*, human_mount::*, human_move::*, human_route::*, pkt_wire::*};

use super::preview_3d::{apply_actor_motion, compute_turn_target, poll_actor_frame_sfx, step_actor_kinematics};
use super::{ActorId, ActorOverheadHud, BoneAuraAttachment, FieldActor, Ray3D, pick_hovered_actor};
use crate::scenes::{EnteredFieldState, decode_score_48};

/// Field entity removal, movement, and score/etc opcodes matching `shared/protocol/Opcodes.h`.
pub const OPCODE_REMOVE_MOB: u16 = 0x0165;
pub const OPCODE_ACTION_MOVE: u16 = 0x036C;
pub const OPCODE_ACTION_STOP: u16 = 0x0366;
pub const OPCODE_UPDATE_SCORE: u16 = 0x0336;
pub const OPCODE_UPDATE_ETC: u16 = 0x0337;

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

    /// Consumes the latest local server-driven move/stop sync `([pos_x, pos_y], [target_x, target_y])`, if any.
    pub fn take_local_action_sync(&mut self) -> Option<([i32; 2], [i32; 2])> {
        self.last_local_action_sync.take()
    }

    /// Iterates over all active [`FieldActor`] instances in arena order.
    pub fn iter(&self) -> impl Iterator<Item = &FieldActor> {
        self.slots.iter().filter_map(Option::as_ref)
    }

    /// Picks the closest hovered non-local actor and its silhouette edge color.
    #[must_use]
    pub fn pick_hovered_actor(&self, ray: &Ray3D, ally_guild: u16, in_town: bool) -> Option<(ActorId, u32)> {
        pick_hovered_actor(ray, self.iter(), self.local_actor(), ally_guild, in_town)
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
        let s_eq = core::array::from_fn(|i| (st.mob.equip[i].index.max(0) as u16) & 0x0FFF);
        let sc = st.mob.current_score;
        let mut a = init_actor((id, true, [st.world_x, st.world_y], sc, s_eq), eq, ctx);
        (a.name, a.guild) = (st.mob_name, st.guild);
        a.chaos_level = if sc.chaos_rate == 0 { 75 } else { sc.chaos_rate };
        (self.local_actor_id, self.local_coin, self.local_exp) = (Some(id), st.coin, st.exp);
        (self.local_req_hp, self.local_req_mp) = (sc.hp, sc.mp);
        self.upsert(a)
    }

    /// Transitions an actor to `m[0]` (`ECHAR_MOTION`), resolving `SkinMeshType == 31` remaps and dynamic FPS.
    pub fn set_actor_motion(&mut self, id: ActorId, m: [i32; 2], t: bool, ctx: &FieldPacketCtx<'_>) -> Option<i32> {
        self.get_mut(id)
            .map(|a| apply_actor_motion(a, m, t, ctx.ani, ctx.now_ms))
    }

    /// Processes inbound field packets (`0x0364`, `0x0363`, `0x036C`/`0x0366`, `0x0165`, `0x0336`/`0x0337`, HP).
    pub fn on_packet(&mut self, pkt: &[u8], ctx: &FieldPacketCtx<'_>) -> bool {
        let Ok(hdr) = PacketHeader::decode(pkt) else {
            return false;
        };
        let id = ActorId(hdr.id);
        match hdr.msg_type {
            OPCODE_CREATE_MOB | OPCODE_CREATE_MOB_TRADE => self.on_create_mob(pkt, hdr.msg_type, ctx),
            OPCODE_ACTION_MOVE | OPCODE_ACTION_STOP | 0x0368 => {
                decode_action_wire(pkt).is_some_and(|(op, sid, act)| self.on_action(ActorId(sid), op, &act, ctx))
            }
            OPCODE_REMOVE_MOB => self.on_remove_mob(id, pkt, ctx.ani, ctx.now_ms),
            OPCODE_UPDATE_SCORE if pkt.len() >= 148 => self.on_update_score(id, pkt, ctx.look),
            OPCODE_UPDATE_ETC if pkt.len() >= 44 => {
                self.local_exp = i64::from_le_bytes(pkt[16..24].try_into().unwrap_or([0; 8]));
                self.local_coin = i32_at(pkt, 40);
                true
            }
            0x0181 | 0x018A | 0x0292 if pkt.len() >= 18 => {
                let Some(a) = self.target_mut(id) else { return false };
                a.score.hp = i32_at(pkt, 12);
                if hdr.msg_type == 0x0181 && pkt.len() >= 28 {
                    a.score.mp = i32_at(pkt, 16);
                }
                true
            }
            _ => false,
        }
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
        let (name, _, _, tk, chaos, _) = decode_create_mob_identity(id.0, rnm, rnk, srv);
        let prev = self.get(id).map(|a| a.resolved_equip).unwrap_or_default();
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
        (a.yaw_rad, a.yaw_interp, a.name, a.trade_desc, a.affect) = (yaw, [yaw, yaw, 0.0], name, tdesc, aff);
        (a.is_trade_mannequin, a.guild, a.guild_level, a.chaos_level) =
            (mann || (is_tr && tdesc[0] != 0), u16_at(pkt, 130), pkt[132], chaos);
        self.upsert(a);
        true
    }

    fn on_action(&mut self, id: ActorId, op: u16, act: &ActionMovePacket, ctx: &FieldPacketCtx<'_>) -> bool {
        let is_local = self.local_actor_id == Some(id);
        let Some(a) = self.get_mut(id) else { return false };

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
        let (has_r, moved) = (
            c_strlen(&act.route) > 0,
            act.pos_x != act.target_x || act.pos_y != act.target_y,
        );
        let stop = op == OPCODE_ACTION_STOP || (!has_r && !moved);
        if stop {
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
        let has = self.id_to_slot.contains_key(&id);
        self.get_mut(if has { id } else { self.local_actor_id? })
    }

    fn on_update_score(&mut self, id: ActorId, pkt: &[u8], look: LookTableView<'_>) -> bool {
        let Some(a) = self.target_mut(id) else { return false };
        a.score = decode_score_48(&pkt[12..60]);
        a.move_state.max_speed = get_speed(&a.score) as f32;
        a.affect = core::array::from_fn(|i| u16_at(pkt, 62 + i * 2));
        (a.guild, a.guild_level) = (u16_at(pkt, 126), pkt[128]);
        if a.score.chaos_rate != 0 {
            a.chaos_level = a.score.chaos_rate;
        }
        let (hd, sp3, is_loc) = (a.resolved_equip.head_index, a.score.special[3], a.is_local_player);
        let (cid, lv, cn) = (u32::from(a.id.0), a.score.level, a.score.con_stat);
        let (bs, _, _) = compute_char_height_and_race(look, cid, false, lv, cn, hd, sp3, !is_loc);
        a.scale = compute_race_scale(hd, bs, sp3);
        a.big_hp = compute_boss_big_hp(a.s_equip[13], a.score.hp as i16, a.score.max_hp as i16, false);
        if is_loc {
            (self.local_req_hp, self.local_req_mp) = (i32_at(pkt, 136), i32_at(pkt, 140));
        }
        true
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
            poll_actor_frame_sfx(a, (c.now_ms, ws, wt[0]), c.ani, &mut rep.sfx_to_play);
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
    (a.god_cos, a.scale) = ((4150..=4200).contains(&s_eq[12]), compute_race_scale(hd, bs, sp3));
    (a.world_pos, a.timers_ms) = ([wx, c.ground_h, wz], [c.now_ms, c.now_ms, 0, c.now_ms]);
    a.big_hp = compute_boss_big_hp(s_eq[13], sc.hp as i16, sc.max_hp as i16, false);
    apply_actor_motion(&mut a, [MOTION_STAND01, 1], false, c.ani, c.now_ms);
    a
}
