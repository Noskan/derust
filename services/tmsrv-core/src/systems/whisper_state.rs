//! Runtime state, `WhisperSink`, calendar decomposition, & zero-alloc helpers for Slice 19.

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::send_client_message;
use crate::loaders::language::LangArg;
use crate::systems::session_state::SessionContext;
use crate::systems::social_state::SocialHandlerSink;
use crate::systems::whisper_soa::WhisperSoA;
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{MAX_USER, MESSAGE_LENGTH, MOB_EMPTY, NAME_LENGTH, USER_PLAY};

pub const BUG_REPORT_INTERVAL_MS: u32 = 60_000;
pub const CHAT_COOLDOWN_MS: u32 = 3_000;

pub const NN_ONLY_GUILD_MASTER_CAN: i32 = 24;
pub const SN_SUMMONED_BY_S: i32 = 52;
pub const NN_SUMMON: i32 = 89;
pub const NN_CANT_USE_KILLED: i32 = 90;
pub const NN_NOT_CONNECTED: i32 = 91;
pub const NN_CANT_USE_TO_YOURSELF: i32 = 92;
pub const NN_CANT_USE_TO_KILLED: i32 = 93;
pub const NN_ONLY_TO_PARTY_OR_GUILD: i32 = 94;
pub const NN_DIDNT_LEARN_SUMMON_SKILL: i32 = 95;
pub const NN_CANT_USE_THAT_HERE: i32 = 96;
pub const NN_TOO_HIGH_LEVEL: i32 = 97;
pub const NN_RELOCATE: i32 = 99;
pub const SN_S_RELOCATE_TO_YOU: i32 = 100;
pub const NN_REPLY: i32 = 101;
pub const NN_NO_ONE_TO_REPLY: i32 = 102;
pub const NN_ONLY_GUILD_MEMBER_CAN: i32 = 104;
pub const NN_ONLY_GUILD_MASTER_CAN_SUMMON: i32 = 144;
pub const NN_HAVEN_GUILD_MEDAL: i32 = 147;
pub const NN_DENY_WHISPER: i32 = 165;
pub const NN_ONLY_NAMED_GUILD: i32 = 173;
pub const NN_KINGDOM: i32 = 184;
pub const NN_KING: i32 = 185;
pub const DN_D_COST: i32 = 204;
pub const NN_SUMMON_GUILD: i32 = 216;
pub const NN_NO_SPEAK: i32 = 353;
pub const DN_SHOW_CHAO: i32 = 363;
pub const DN_LEVEL_LIMIT: i32 = 373;
pub const DN_PLAY_QUEST: i32 = 383;
pub const NN_NOHAVE_QUEST: i32 = 384;
pub const NN_SND_MESSAGE: i32 = 385;
pub const DN_CHANGE_COUNT: i32 = 420;
pub const SN_CREATEGUILD: i32 = 421;
pub const NN_CHECK_USER_INFO: i32 = 435;
pub const DN_NO_TOWNSPEOPLE: i32 = 513;
pub const NN_ONLYTRADE: i32 = 526;
pub const NN_PINCODE_INVALID: i32 = 529;
pub const NN_PINCODE_3TIMES: i32 = 530;
pub const DN_REMAINDONATE: i32 = 533;
pub const NN_GUILDCREATECLAN: i32 = 535;

/// Host callback boundary extending `SocialHandlerSink` for Slice 19 file/metric/summon side effects.
pub trait WhisperSink: SocialHandlerSink {
    fn on_append_guild_file(&mut self, group: i32, server: i32, counter: i32, name: &[u8]) -> bool;
    fn on_metric_add(&mut self, id: usize, val: f64);
    fn on_do_summon(&mut self, target: usize, x: i32, y: i32);
    fn on_db_sock_connected(&self) -> bool;
}

/// Server config flags consumed by Slice 19 whisper handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhisperConfig {
    pub newbie_event_server: i32,
    pub castle_state: i32,
    pub g_torre_state: i32,
    pub num_server_in_group: i32,
    pub enable_test_hooks: bool,
}

impl Default for WhisperConfig {
    fn default() -> Self {
        Self {
            newbie_event_server: 0,
            castle_state: 0,
            g_torre_state: 0,
            num_server_in_group: 4,
            enable_test_hooks: true,
        }
    }
}

/// Decomposed local calendar fields (`struct tm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhisperLocalTime {
    pub year: i32,
    pub mon: i32,
    pub day: i32,
    pub hour: i32,
    pub min: i32,
    pub sec: i32,
}

impl WhisperLocalTime {
    /// Converts `wall_secs + tz_offset_secs` into `(Y, M, D, H, Min, S)` without FFI (Howard Hinnant algorithm).
    #[must_use]
    pub const fn from_unix_local(wall_secs: i64, tz_offset_secs: i64) -> Self {
        let local = wall_secs + tz_offset_secs;
        let days = local.div_euclid(86_400);
        let sod = local.rem_euclid(86_400);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = (z - era * 146_097) as i32;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
        Self {
            year,
            mon: m,
            day: d,
            hour: (sod / 3600) as i32,
            min: ((sod % 3600) / 60) as i32,
            sec: (sod % 60) as i32,
        }
    }

    /// Returns 0-based day of year (`0..=365`) matching `struct tm::tm_yday`.
    #[must_use]
    pub const fn yday(&self) -> i32 {
        const CUM: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        let m = if self.mon < 1 {
            1
        } else if self.mon > 12 {
            12
        } else {
            self.mon
        } as usize;
        let leap = (self.year % 4 == 0 && self.year % 100 != 0) || self.year % 400 == 0;
        CUM[m - 1] + (self.day - 1) + if m > 2 && leap { 1 } else { 0 }
    }
}

/// Persistent Slice 19 runtime state with zero-alloc scratch buffers.
#[derive(Debug, Clone)]
pub struct WhisperRuntimeState {
    pub cfg: WhisperConfig,
    pub guild_counter: i32,
    pub tick_count: u32,
    pub wall_time: i64,
    pub tz_offset_secs: i64,
    pub mute_chat: Vec<i32>,
    pub last_chat: Vec<[u8; NAME_LENGTH]>,
    pub log_buf: Box<[u8; 4096]>,
    pub msg_buf: Box<[u8; 256]>,
    pub fmt_buf: Vec<u8>,
}

impl Default for WhisperRuntimeState {
    fn default() -> Self {
        Self {
            cfg: WhisperConfig::default(),
            guild_counter: 2048,
            tick_count: 100_000,
            wall_time: 1_773_662_400,
            tz_offset_secs: -10_800,
            mute_chat: vec![0; MAX_USER],
            last_chat: vec![[0u8; NAME_LENGTH]; MAX_USER],
            log_buf: Box::new([0u8; 4096]),
            msg_buf: Box::new([0u8; 256]),
            fmt_buf: Vec::with_capacity(256),
        }
    }
}

/// Combined borrowed world/session/whisper context for Slice 19 handlers.
pub struct WhisperContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub state: &'a mut WhisperRuntimeState,
    pub whisper_soa: Option<&'a mut WhisperSoA>,
}

/// Pushes two-digit decimal `00..=99` into `buf` at `pos`.
#[inline]
pub(crate) fn push_2d(buf: &mut [u8], pos: &mut usize, v: i32) {
    let u = v.rem_euclid(100) as u8;
    if *pos + 2 <= buf.len() {
        buf[*pos] = b'0' + (u / 10);
        buf[*pos + 1] = b'0' + (u % 10);
        *pos += 2;
    }
}

/// Pushes four-digit decimal `0000..=9999` into `buf` at `pos`.
#[inline]
pub(crate) fn push_4d(buf: &mut [u8], pos: &mut usize, v: i32) {
    let u = v.rem_euclid(10_000) as u16;
    if *pos + 4 <= buf.len() {
        buf[*pos] = b'0' + ((u / 1000) % 10) as u8;
        buf[*pos + 1] = b'0' + ((u / 100) % 10) as u8;
        buf[*pos + 2] = b'0' + ((u / 10) % 10) as u8;
        buf[*pos + 3] = b'0' + (u % 10) as u8;
        *pos += 4;
    }
}

/// Sends fixed-buffer localized message to `conn` without heap allocation.
#[inline]
pub(crate) fn send_whisper_lang(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    msg_id: i32,
) {
    let mut stack_msg = [0u8; MESSAGE_LENGTH];
    let n = if let Some(raw) = ctx.sess.world.lang.get_raw(msg_id) {
        let len = raw.len().min(MESSAGE_LENGTH);
        stack_msg[..len].copy_from_slice(&raw[..len]);
        len
    } else {
        0
    };
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &stack_msg[..n]));
}

/// Formats localized template with a single `Int` argument and sends to `conn`.
#[inline]
pub(crate) fn send_whisper_int_lang(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    msg_id: i32,
    arg: i32,
) {
    ctx.sess
        .world
        .lang
        .format_into(msg_id, &[LangArg::Int(arg)], &mut ctx.state.fmt_buf);
    let mut stack = [0u8; 256];
    let n = ctx.state.fmt_buf.len().min(256);
    stack[..n].copy_from_slice(&ctx.state.fmt_buf[..n]);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &stack[..n]));
}

/// Formats localized template with a single `Str` argument and sends to `conn`.
#[inline]
pub(crate) fn send_whisper_str_lang(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    conn: usize,
    msg_id: i32,
    arg: &[u8],
) {
    ctx.sess
        .world
        .lang
        .format_into(msg_id, &[LangArg::Str(arg)], &mut ctx.state.fmt_buf);
    let mut stack = [0u8; 256];
    let n = ctx.state.fmt_buf.len().min(256);
    stack[..n].copy_from_slice(&ctx.state.fmt_buf[..n]);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &stack[..n]));
}

#[cold]
fn emit_lossy_whisper(sink: &mut dyn WhisperSink, msg: &[u8], tag: &[u8], ip: u32, is_chat: bool) {
    let ms = String::from_utf8_lossy(msg);
    let ts = String::from_utf8_lossy(tag);
    if is_chat {
        sink.on_chat_log(&ms, &ts, ip);
    } else {
        sink.on_user_log(&ms, &ts, ip);
    }
}

/// Dispatches `buf[..len]` to `on_user_log` or `on_chat_log` without allocation on UTF-8 paths.
#[inline]
pub(crate) fn emit_whisper_log(
    buf: &[u8],
    len: usize,
    tag_raw: &[u8],
    ip: u32,
    is_chat: bool,
    sink: &mut dyn WhisperSink,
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
        _ => emit_lossy_whisper(sink, msg_b, tag_b, ip, is_chat),
    }
}

/// Broadcasts packet around `(tx, ty)` using L1 `WhisperSoA` AOI index when available.
#[inline]
pub(crate) fn whisper_multicast_pos(
    ctx: &mut WhisperContext<'_, '_, '_>,
    sink: &mut dyn WhisperSink,
    tx: i32,
    ty: i32,
    msg: &mut [u8],
    skip: usize,
) {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.whisper_soa.as_deref()
        && soa.multicast_aoi_in_order(ctx.sess.world.mobs, ctx.sess.world.mob_grid, sink, (tx, ty), msg, skip)
    {
        return;
    }
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, msg, skip));
}

/// Resolves player slot `1..MAX_USER` by character name or `+ACCOUNT` uppercase lookup.
pub(crate) fn whisper_get_user_by_name(ctx: &WhisperContext<'_, '_, '_>, name: &mut [u8]) -> usize {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.sess.soa.as_deref()
    {
        let by_acc = name.first().copied() == Some(b'+');
        let needle = if by_acc {
            let end = name[1..].iter().position(|&b| b == 0).unwrap_or(name.len() - 1);
            for b in &mut name[1..1 + end] {
                *b = b.to_ascii_uppercase();
            }
            cstr_bytes(&name[1..])
        } else {
            cstr_bytes(name)
        };
        if by_acc {
            for (pos, acc) in soa.active_play_acc.iter().enumerate() {
                if cstr_bytes(acc) == needle {
                    return usize::from(soa.active_play_ids[pos]);
                }
            }
        } else {
            for (pos, mname) in soa.active_play_mob.iter().enumerate() {
                if cstr_bytes(mname) == needle {
                    return usize::from(soa.active_play_ids[pos]);
                }
            }
        }
        return 0;
    }
    let by_acc = name.first().copied() == Some(b'+');
    let needle = if by_acc {
        let end = name[1..].iter().position(|&b| b == 0).unwrap_or(name.len() - 1);
        for b in &mut name[1..1 + end] {
            *b = b.to_ascii_uppercase();
        }
        cstr_bytes(&name[1..])
    } else {
        cstr_bytes(name)
    };
    let limit = MAX_USER.min(ctx.sess.world.mobs.len()).min(ctx.sess.world.users.len());
    for i in 1..limit {
        if ctx.sess.world.mobs[i].mode == MOB_EMPTY || ctx.sess.world.users[i].mode != USER_PLAY {
            continue;
        }
        let hay = if by_acc {
            cstr_bytes(&ctx.sess.world.users[i].account_name)
        } else {
            cstr_bytes(&ctx.sess.world.mobs[i].mob.mob_name)
        };
        if hay == needle {
            return i;
        }
    }
    0
}

/// Synchronizes `BroadcastSoA` and `WhisperSoA` for slot `conn` if `use_soa` is active.
#[inline]
pub(crate) fn sync_whisper_slot(ctx: &mut WhisperContext<'_, '_, '_>, conn: usize) {
    if ctx.sess.world.use_soa && conn < ctx.sess.world.users.len() && conn < ctx.sess.world.mobs.len() {
        if let Some(bsoa) = ctx.sess.world.broadcast_soa.as_deref_mut() {
            bsoa.update_slot(conn, &ctx.sess.world.users[conn], &ctx.sess.world.mobs[conn]);
        }
        if let Some(wsoa) = ctx.whisper_soa.as_deref_mut() {
            let is_play = ctx.sess.world.users[conn].mode == USER_PLAY;
            let guild = ctx.sess.world.mobs[conn].mob.guild;
            let chat_off = ctx.sess.session.ext[conn].guild_chat;
            wsoa.update_guild_slot(conn, is_play, guild, chat_off);
            let m = &ctx.sess.world.mobs[conn];
            wsoa.update_mob_pos(conn, m.target_x, m.target_y, m.mode != MOB_EMPTY);
        }
    }
}
