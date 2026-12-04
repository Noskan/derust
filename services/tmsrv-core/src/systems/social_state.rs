//! Runtime state, `SocialHandlerSink`, and zero-alloc shared helpers for Slice 18 (`handlers/social/*.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_item, send_say};
use crate::items::inventory::{carry_usable, next_carry};
use crate::packets::send_packets::encode_message_chat;
use crate::packets::social_wire::MSG_MESSAGE_CHAT_OPCODE;
use crate::systems::item_handlers_state::push_b;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::social_soa::SocialSoA;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{MAX_CARRY, MAX_GUILDZONE, MAX_USER, MESSAGE_LENGTH, USER_PLAY};

pub const SS_CHAMPION_AND_CHALLANGER: i32 = 57;
pub const SN_NO_CHALLANGER: i32 = 58;
pub const NN_YOU_HAVE_NO_SPACE_TO_TRADE: i32 = 86;
pub const NN_NOT_CONNECTED: i32 = 91;
pub const NN_OTHER_PARTYS_MEMBER: i32 = 119;
pub const NN_HAVE_OWN_PARTY_ALREADY: i32 = 120;
pub const NN_DROPPED_CURRENT_PARTY_FIRST: i32 = 121;
pub const NN_PARTYS_FULL: i32 = 122;
pub const NN_GUILD_TAX_0_TO_30: i32 = 168;
pub const DD_SET_GUILD_TAX: i32 = 169;
pub const NN_ONLY_ONCE_PER_DAY: i32 = 174;
pub const DS_S_CHALLANGED: i32 = 187;
pub const NN_PARTY_LEVEL_LIMIT: i32 = 215;
pub const NN_CANT_GET_MORE_THAN_2G: i32 = 273;
pub const NN_NO_SPEAK: i32 = 353;
pub const NN_NOTEQUIP_SATURDAY: i32 = 390;
pub const I64D_TOWN_TAX: i32 = 414;
pub const NN_GIVE_TOWN_TAX: i32 = 417;
pub const SN_JOINGUILD: i32 = 422;
pub const NN_ONLYTRADE: i32 = 526;

/// Host boundary extending `SessionSink` for Slice 18 chat audit logging.
pub trait SocialHandlerSink: SessionSink {
    fn on_chat_log(&mut self, msg: &str, tag: &str, ip: u32);
}

/// Configuration flags for Slice 18 social handlers (`PARTY_DIF`, `localtime()->tm_wday`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocialHandlerConfig {
    pub party_dif: i32,
    pub wday: i32,
}

impl Default for SocialHandlerConfig {
    fn default() -> Self {
        Self {
            party_dif: 150,
            wday: 1,
        }
    }
}

/// Persistent Slice 18 runtime state with reusable zero-alloc scratch buffers.
#[derive(Debug, Clone)]
pub struct SocialRuntimeState {
    pub cfg: SocialHandlerConfig,
    pub guild_imposto_id: [usize; MAX_GUILDZONE],
    pub mute_chat: Vec<i32>,
    pub log_buf: Box<[u8; 4096]>,
    pub msg_buf: Box<[u8; 256]>,
}

impl Default for SocialRuntimeState {
    fn default() -> Self {
        Self {
            cfg: SocialHandlerConfig::default(),
            guild_imposto_id: [
                MAX_USER + 10,
                MAX_USER + 11,
                MAX_USER + 12,
                MAX_USER + 13,
                MAX_USER + 14,
            ],
            mute_chat: vec![0; MAX_USER],
            log_buf: Box::new([0u8; 4096]),
            msg_buf: Box::new([0u8; 256]),
        }
    }
}

/// Combined mutable session/world context for Slice 18 social handlers.
pub struct SocialContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub state: &'a mut SocialRuntimeState,
    pub social_soa: Option<&'a mut SocialSoA>,
}

/// Appends decimal `i64` into `buf` at `pos` without allocating.
#[inline]
pub(crate) fn push_i64(buf: &mut [u8], pos: &mut usize, v: i64) {
    if v < 0 {
        push_b(buf, pos, b"-");
    }
    let (mut u, mut tmp, mut i) = (v.unsigned_abs(), [0u8; 20], 20usize);
    loop {
        i -= 1;
        tmp[i] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    push_b(buf, pos, &tmp[i..]);
}

/// Sends a fixed-buffer localized message to `conn` without heap allocation.
#[inline]
pub(crate) fn send_social_lang(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    msg_id: i32,
) {
    let mut stack_msg = [0u8; MESSAGE_LENGTH];
    let len = if let Some(raw) = ctx.sess.world.lang.get_raw(msg_id) {
        let n = raw.len().min(MESSAGE_LENGTH);
        stack_msg[..n].copy_from_slice(&raw[..n]);
        n
    } else {
        0
    };
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &stack_msg[..len]));
}

/// Formats `lang.get_raw(msg_id)` substituting `%lld` with `val` into `state.msg_buf` and emits `SendSay(target, ...)`.
#[inline]
pub(crate) fn say_i64_lang(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    target: usize,
    msg_id: i32,
    val: i64,
) {
    let mut n = 0usize;
    let buf = &mut *ctx.state.msg_buf;
    if let Some(tmpl) = ctx.sess.world.lang.get_raw(msg_id) {
        let mut i = 0usize;
        while i < tmpl.len() {
            if i + 4 <= tmpl.len() && &tmpl[i..i + 4] == b"%lld" {
                push_i64(buf, &mut n, val);
                i += 4;
            } else {
                push_b(buf, &mut n, &[tmpl[i]]);
                i += 1;
            }
        }
    } else {
        push_i64(buf, &mut n, val);
    }
    let mut stack_msg = [0u8; MESSAGE_LENGTH];
    let copy_len = n.min(MESSAGE_LENGTH);
    stack_msg[..copy_len].copy_from_slice(&ctx.state.msg_buf[..copy_len]);
    social_send_say(ctx, sink, target, &stack_msg[..copy_len]);
}

/// Broadcasts `raw` around `(tx, ty)` skipping `skip`, using L1 `SocialSoA` AOI index when available.
#[inline]
pub(crate) fn social_multicast_pos(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    tx: i32,
    ty: i32,
    msg: &mut [u8],
    skip: usize,
) {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref()
        && soa.multicast_aoi_in_order(ctx.sess.world.mobs, ctx.sess.world.mob_grid, sink, (tx, ty), msg, skip)
    {
        return;
    }
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, msg, skip));
}

/// Broadcasts mob/NPC overhead speech bubble around AOI using L1 `SocialSoA` index when active.
#[inline]
pub(crate) fn social_send_say(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    mob: usize,
    msg: &[u8],
) {
    if mob >= ctx.sess.world.mobs.len() {
        return;
    }
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref()
    {
        let mut raw = encode_message_chat(
            MSG_MESSAGE_CHAT_OPCODE,
            mob as i16,
            ctx.sess.world.state.current_time,
            msg,
        );
        let (tx, ty) = (ctx.sess.world.mobs[mob].target_x, ctx.sess.world.mobs[mob].target_y);
        if soa.multicast_aoi_in_order(
            ctx.sess.world.mobs,
            ctx.sess.world.mob_grid,
            sink,
            (tx, ty),
            &mut raw,
            0,
        ) {
            return;
        }
    }
    ctx.sess.world.with_dispatch(|w| send_say(w, sink, mob, msg));
}

/// Inserts a non-stacking `reward` into usable `Carry` slots (`PutItem(..., bStack=FALSE)`), returning `true` on success.
pub(crate) fn put_social_reward(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    reward: &Item,
) -> bool {
    if conn == 0
        || conn >= MAX_USER
        || conn >= ctx.sess.world.users.len()
        || conn >= ctx.sess.world.mobs.len()
        || ctx.sess.world.users[conn].mode != USER_PLAY
        || reward.index <= 0
    {
        return false;
    }
    let pos = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref()
    {
        soa.first_free_carry_usable(conn, &ctx.sess.world.mobs[conn].mob.carry)
    } else {
        let carry = &ctx.sess.world.mobs[conn].mob.carry;
        let mut p = 0usize;
        while p < MAX_CARRY - 4 {
            if carry[p].index == 0 {
                break;
            }
            p = next_carry(carry, p);
        }
        p
    };
    if !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, pos as i32) {
        send_social_lang(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
        return false;
    }
    ctx.sess.world.mobs[conn].mob.carry[pos] = *reward;
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref_mut()
    {
        soa.update_carry_slot(conn, pos, reward.index);
    }
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, pos as i32, reward));
    true
}

#[cold]
fn emit_lossy(sink: &mut dyn SocialHandlerSink, msg: &[u8], tag: &[u8], ip: u32, is_chat: bool) {
    let ms = String::from_utf8_lossy(msg);
    let ts = String::from_utf8_lossy(tag);
    if is_chat {
        sink.on_chat_log(&ms, &ts, ip);
    } else {
        sink.on_user_log(&ms, &ts, ip);
    }
}

/// Dispatches formatted `buf[..len]` to either `on_user_log` or `on_chat_log` without allocation on UTF-8 paths.
#[inline]
pub(crate) fn emit_social_log(
    buf: &[u8],
    len: usize,
    tag_raw: &[u8],
    ip: u32,
    is_chat: bool,
    sink: &mut dyn SocialHandlerSink,
) {
    let msg_b = &buf[..len];
    let tag_b = cstr_bytes(tag_raw);
    match (core::str::from_utf8(msg_b), core::str::from_utf8(tag_b)) {
        (Ok(ms), Ok(ts)) => {
            if is_chat {
                sink.on_chat_log(ms, ts, ip);
            } else {
                sink.on_user_log(ms, ts, ip);
            }
        }
        _ => emit_lossy(sink, msg_b, tag_b, ip, is_chat),
    }
}

/// Synchronizes `BroadcastSoA` for slot `conn` if `use_soa` is active.
#[inline]
pub(crate) fn sync_broadcast_slot(ctx: &mut SocialContext<'_, '_, '_>, conn: usize) {
    if ctx.sess.world.use_soa
        && conn < ctx.sess.world.users.len()
        && conn < ctx.sess.world.mobs.len()
        && let Some(bsoa) = ctx.sess.world.broadcast_soa.as_deref_mut()
    {
        bsoa.update_slot(conn, &ctx.sess.world.users[conn], &ctx.sess.world.mobs[conn]);
    }
}
