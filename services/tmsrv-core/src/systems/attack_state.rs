//! Runtime state, `AttackNpcSoA`, `WarTower::TowerAttack`, and sink boundary for `_MSG_Attack.cpp`.

use crate::dispatch::DispatchSink;
use crate::loaders::language::LangArg;
use crate::packets::send_packets::encode_message_panel;
use crate::systems::affect_tick::{set_affect_world, set_tick_world};
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::spawn_tables::GTORRE;
use crate::tables::{MAX_MOB, MAX_USER, MOB_COMBAT, MOB_EMPTY, MSG_MESSAGE_PANEL_OPCODE};

pub const ESCENE_FIELD: i16 = 30000;
pub const MAX_DAMAGE: i32 = 1_000_000;

pub const NN_CANT_SUMMON_DEAD_PERSON: i32 = 48;
pub const NN_SUMMON_NOT_ALLOWED_HERE: i32 = 49;
pub const NN_TOO_HIGH_LEVEL_TO_SUMMON: i32 = 50;
pub const SN_SUMMONED_BY_S: i32 = 52;
pub const NN_LEVEL_UP: i32 = 53;
pub const NN_3_QUARTERS_BONUS: i32 = 54;
pub const NN_2_QUARTERS_BONUS: i32 = 55;
pub const NN_1_QUARTERS_BONUS: i32 = 56;
pub const NN_CANT_USE_THAT_HERE: i32 = 96;
pub const NN_CANT_WHEN_AUTO_TRADE: i32 = 170;
pub const DN_CANT_KILL_USER: i32 = 209;
pub const NN_ONLY_TRADE: i32 = 526;

/// Host callback boundary extending [`SessionSink`] for combat actions executed by `_MSG_Attack`.
pub trait AttackSink: SessionSink {
    fn on_set_battle(&mut self, mob: usize, target: usize);
    fn on_attack_generate_summon(&mut self, conn: usize, face: i32, max_num: i32) -> i32;
    fn on_mob_killed(&mut self, target: usize, conn: usize, pos_x: i32, pos_y: i32);
}

/// Static global combat flags used during `_MSG_Attack`.
#[derive(Debug, Clone, Copy, Default)]
pub struct AttackConfig {
    pub g_torre_state: i32,
    pub current_weather: i32,
    pub double_mode: i32,
    pub local_server: i32,
}

/// Persistent attack subsystem runtime state (zero heap alloc on per-seed `reset`).
#[derive(Debug, Clone)]
pub struct AttackRuntimeState {
    pub cfg: AttackConfig,
    pub hits_scratch: Vec<usize>,
    pub log_buf: Box<[u8; 256]>,
    pub say_buf: Box<[u8; 128]>,
}

impl Default for AttackRuntimeState {
    fn default() -> Self {
        Self {
            cfg: AttackConfig::default(),
            hits_scratch: Vec::new(),
            log_buf: Box::new([0u8; 256]),
            say_buf: Box::new([0u8; 128]),
        }
    }
}

/// Cache-dense `38.4 KB` Structure-of-Arrays index for active NPC aggro target lookups (`InstanceType == 10`).
#[derive(Debug, Clone)]
pub struct AttackNpcSoA {
    pub mode: Box<[u8; MAX_MOB]>,
    pub current_target: Box<[u16; MAX_MOB]>,
}

impl Default for AttackNpcSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl AttackNpcSoA {
    /// Allocates zero-initialized `mode` and `current_target` arrays (`38.4 KB`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: Box::new([0u8; MAX_MOB]),
            current_target: Box::new([0u16; MAX_MOB]),
        }
    }

    /// Rebuilds the dense `AttackNpcSoA` columns from `mobs[MAX_USER..MAX_MOB]`.
    pub fn rebuild(&mut self, mobs: &[crate::entities::ServerMob]) {
        let len = mobs.len().min(MAX_MOB);
        for (l, mob) in mobs.iter().enumerate().take(len).skip(MAX_USER) {
            self.mode[l] = mob.mode as u8;
            self.current_target[l] = mob.current_target as u16;
        }
    }

    /// Synchronizes one NPC slot (`idx`) after mode or target mutation.
    #[inline]
    pub fn sync_slot(&mut self, mobs: &[crate::entities::ServerMob], idx: usize) {
        if idx < MAX_MOB && idx < mobs.len() {
            self.mode[idx] = mobs[idx].mode as u8;
            self.current_target[idx] = mobs[idx].current_target as u16;
        }
    }

    /// 16-lane chunked bitmask scan over `MAX_USER..MAX_MOB` finding `mode == MOB_COMBAT && current_target == target`.
    #[inline]
    pub fn scan_combat_target_soa(&self, target: usize, out: &mut Vec<usize>) {
        out.clear();
        let target_u16 = target as u16;
        let combat_u8 = MOB_COMBAT as u8;
        let (m_chunks, m_rem) = self.mode[MAX_USER..MAX_MOB].as_chunks::<16>();
        let (t_chunks, t_rem) = self.current_target[MAX_USER..MAX_MOB].as_chunks::<16>();
        for (ci, (mc, tc)) in m_chunks.iter().zip(t_chunks).enumerate() {
            let mut any = 0u8;
            for k in 0..16 {
                any |= u8::from(mc[k] == combat_u8) & u8::from(tc[k] == target_u16);
            }
            if any != 0 {
                let base = MAX_USER + ci * 16;
                for k in 0..16 {
                    if mc[k] == combat_u8 && tc[k] == target_u16 {
                        out.push(base + k);
                    }
                }
            }
        }
        let rem_base = MAX_USER + m_chunks.len() * 16;
        for (k, (&m, &t)) in m_rem.iter().zip(t_rem).enumerate() {
            if m == combat_u8 && t == target_u16 {
                out.push(rem_base + k);
            }
        }
    }
}

/// Mutable execution context passed across `exec_msg_attack` helpers.
pub struct AttackContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub state: &'a mut AttackRuntimeState,
    pub npc_soa: Option<&'a mut AttackNpcSoA>,
}

impl AttackContext<'_, '_, '_> {
    #[inline]
    pub(crate) fn sync_npc_slot(&mut self, idx: usize) {
        if self.sess.world.use_soa
            && let Some(soa) = self.npc_soa.as_deref_mut()
        {
            soa.sync_slot(self.sess.world.mobs, idx);
        }
    }

    #[inline]
    pub(crate) fn sync_player_slot(&mut self, conn: usize) {
        if self.sess.world.use_soa
            && let Some(soa) = self.sess.world.broadcast_soa.as_deref_mut()
        {
            soa.update_slot(conn, &self.sess.world.users[conn], &self.sess.world.mobs[conn]);
        }
        if self.sess.world.use_soa
            && let Some(ssoa) = self.sess.soa.as_deref_mut()
        {
            ssoa.update_slot_from_world(
                conn,
                self.sess.world.users,
                self.sess.world.mobs,
                &self.sess.session.ext,
            );
        }
    }
}

/// Checks `CWarTower::TowerAttack` without constructing a full `SpawnContext`.
#[must_use]
#[inline]
pub fn tower_attack_allowed(mobs: &[crate::entities::ServerMob], conn: usize, idx: usize) -> bool {
    let (Some(attacker), Some(tower)) = (mobs.get(conn), mobs.get(idx)) else {
        return false;
    };
    if tower.generate_index != GTORRE as i32 {
        return true;
    }
    attacker.mob.guild != 0 && attacker.mob.guild != tower.mob.guild
}

/// Checks dead summon cleanup inside party lists, matching `DeleteMob(id, 1)` + `AttackNpcSoA` sync.
#[inline]
pub(crate) fn clear_dead_party_summon(ctx: &mut AttackContext<'_, '_, '_>, sink: &mut dyn AttackSink, id: usize) {
    if id == 0 || id >= MAX_MOB || id >= ctx.sess.world.mobs.len() {
        return;
    }
    if ctx.sess.world.mobs[id].mode != MOB_EMPTY {
        let tx = ctx.sess.world.mobs[id].target_x;
        let ty = ctx.sess.world.mobs[id].target_y;
        if ctx.sess.world.mob_grid.get(tx, ty) == id as u16 {
            ctx.sess.world.mob_grid.set(tx, ty, 0);
        }
        ctx.sess.world.mobs[id].mode = MOB_EMPTY;
        ctx.sync_npc_slot(id);
        sink.on_delete_mob(id, 1);
    }
}

#[inline]
pub(crate) fn send_attack_lang(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    msg_id: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    if let Some(raw) = ctx.sess.world.lang.get_raw(msg_id) {
        let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, ctx.sess.world.state.current_time, raw);
        let _ = DispatchSink::send_message(sink, conn, &buf, false);
    }
}

#[inline]
pub(crate) fn send_attack_lang_fmt(
    ctx: &mut AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    conn: usize,
    msg_id: i32,
    args: &[LangArg<'_>],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    let formatted = ctx.sess.world.lang.format(msg_id, args);
    let buf = encode_message_panel(
        MSG_MESSAGE_PANEL_OPCODE,
        0,
        ctx.sess.world.state.current_time,
        &formatted,
    );
    let _ = DispatchSink::send_message(sink, conn, &buf, false);
}

#[inline]
pub(crate) fn apply_affect_ctx(
    ctx: &mut AttackContext<'_, '_, '_>,
    target: usize,
    skill_num: i32,
    time: i32,
    level: i32,
) -> bool {
    let spells = ctx.sess.spells;
    let res = ctx
        .sess
        .world
        .with_dispatch(|w| set_affect_world(w, spells, None, None, target, skill_num, time, level));
    if res && target < MAX_USER {
        ctx.sync_player_slot(target);
    }
    res
}

#[inline]
pub(crate) fn apply_tick_ctx(
    ctx: &mut AttackContext<'_, '_, '_>,
    target: usize,
    skill_num: i32,
    delay: i32,
    level: i32,
) -> bool {
    let spells = ctx.sess.spells;
    let res = ctx
        .sess
        .world
        .with_dispatch(|w| set_tick_world(w, spells, None, None, target, skill_num, delay, level));
    if res && target < MAX_USER {
        ctx.sync_player_slot(target);
    }
    res
}

/// Logs `GridMulticast(conn, tx, ty, msg)` grid-ownership / overlap warnings (`SendFunc.cpp:629-662`).
pub(crate) fn log_grid_move_overlap(
    ctx: &AttackContext<'_, '_, '_>,
    sink: &mut dyn AttackSink,
    entity: usize,
    tx: i32,
    ty: i32,
) {
    if entity == 0 || entity >= ctx.sess.world.mobs.len() || ctx.sess.world.mobs[entity].target_x == 0 {
        sink.on_user_log("err,GridMulticast mobidx,pos", "-system", 0);
        return;
    }
    let (ox, oy) = (
        ctx.sess.world.mobs[entity].target_x,
        ctx.sess.world.mobs[entity].target_y,
    );
    let cur = usize::from(ctx.sess.world.mob_grid.get(ox, oy));
    let (mut cx, mut cy) = (ox, oy);
    if cur != entity && cur != 0 {
        let _ = if ctx.sess.world.use_soa {
            ctx.sess
                .world
                .mob_grid
                .find_empty_soa(entity as u16, &mut cx, &mut cy, ctx.sess.world.heights)
        } else {
            ctx.sess
                .world
                .mob_grid
                .find_empty(entity as u16, &mut cx, &mut cy, ctx.sess.world.heights)
        };
        let msg = if entity < MAX_USER {
            "PC do not have his own grid"
        } else {
            "NPC do not have his own grid"
        };
        sink.on_user_log(msg, "-system", 0);
    }
    let dst = usize::from(ctx.sess.world.mob_grid.get(tx, ty));
    if !(tx == cx && ty == cy) && dst != entity && dst != 0 {
        let msg = if entity < MAX_USER {
            "PC step in other mob's grid"
        } else {
            "NPC charge other mob's grid"
        };
        sink.on_user_log(msg, "-system", 0);
    }
}

#[inline]
fn push_bytes(buf: &mut [u8], pos: &mut usize, src: &[u8]) {
    let n = src.len().min(buf.len().saturating_sub(*pos));
    buf[*pos..*pos + n].copy_from_slice(&src[..n]);
    *pos += n;
}

#[inline]
fn push_i32(buf: &mut [u8], pos: &mut usize, v: i32) {
    if v < 0 {
        push_bytes(buf, pos, b"-");
    }
    let (mut u, mut tmp, mut i) = (v.unsigned_abs(), [0u8; 10], 10usize);
    loop {
        i -= 1;
        tmp[i] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    push_bytes(buf, pos, &tmp[i..]);
}

#[cold]
fn emit_attack_log_lossy(sink: &mut dyn AttackSink, raw: &[u8], acc_b: &[u8], ip: u32) {
    let acc = String::from_utf8_lossy(acc_b);
    let msg = String::from_utf8_lossy(raw);
    sink.on_user_log(&msg, &acc, ip);
}

/// Formats `etc,msg_attack ...` into reusable `buf` without `core::fmt::Write` and forwards to `sink.on_user_log`.
#[inline]
pub(crate) fn emit_attack_log(buf: &mut [u8], sink: &mut dyn AttackSink, names: [&[u8]; 3], vals: [i32; 5], ip: u32) {
    let mut pos = 0usize;
    push_bytes(buf, &mut pos, b"etc,msg_attack attacker:");
    push_i32(buf, &mut pos, vals[0]);
    push_bytes(buf, &mut pos, b" name:");
    push_bytes(buf, &mut pos, cstr_bytes(names[0]));
    push_bytes(buf, &mut pos, b" target:");
    push_i32(buf, &mut pos, vals[1]);
    push_bytes(buf, &mut pos, b" name:");
    push_bytes(buf, &mut pos, cstr_bytes(names[1]));
    push_bytes(buf, &mut pos, b" dam:");
    push_i32(buf, &mut pos, vals[2]);
    push_bytes(buf, &mut pos, b" x:");
    push_i32(buf, &mut pos, vals[3]);
    push_bytes(buf, &mut pos, b" y:");
    push_i32(buf, &mut pos, vals[4]);
    let acc_b = cstr_bytes(names[2]);
    match (core::str::from_utf8(&buf[..pos]), core::str::from_utf8(acc_b)) {
        (Ok(msg_s), Ok(acc_s)) => sink.on_user_log(msg_s, acc_s, ip),
        _ => emit_attack_log_lossy(sink, &buf[..pos], acc_b, ip),
    }
}

/// Formats `"{tn}: {p_dam}({t_dam}) - {cur_hp}"` into `out` for `LOCALSERVER` `SendSay`.
#[inline]
pub(crate) fn format_local_say(out: &mut [u8], t_name: &[u8], p_dam: i32, t_dam: i32, cur_hp: i32) -> usize {
    let mut pos = 0usize;
    push_bytes(out, &mut pos, cstr_bytes(t_name));
    push_bytes(out, &mut pos, b": ");
    push_i32(out, &mut pos, p_dam);
    push_bytes(out, &mut pos, b"(");
    push_i32(out, &mut pos, t_dam);
    push_bytes(out, &mut pos, b") - ");
    push_i32(out, &mut pos, cur_hp);
    pos
}
