//! Safe runtime server/chat/item/crack loggers (`server/tmsrv/core/Server_Logs.cpp`).

use std::fmt::Write as _;

use crate::systems::runtime_soa::{DIGITS2, RuntimeSoA, push_2d, push_4d};
use crate::systems::runtime_state::{LogChannel, RuntimeContext, ServerRuntimeSink, epoch_to_utc_tm};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{MAX_MOB, MAX_USER};

#[inline]
fn push_u8_dec(dst: &mut [u8], pos: &mut usize, v: u8) {
    if v >= 100 {
        if *pos + 3 <= dst.len() {
            dst[*pos] = b'0' + (v / 100);
            let r = usize::from(v % 100) * 2;
            dst[*pos + 1] = DIGITS2[r];
            dst[*pos + 2] = DIGITS2[r + 1];
            *pos += 3;
        }
    } else if v >= 10 {
        if *pos + 2 <= dst.len() {
            let r = usize::from(v) * 2;
            dst[*pos] = DIGITS2[r];
            dst[*pos + 1] = DIGITS2[r + 1];
            *pos += 2;
        }
    } else if *pos < dst.len() {
        dst[*pos] = b'0' + v;
        *pos += 1;
    }
}

#[inline]
fn push_bytes_trunc(dst: &mut [u8; 1024], pos: &mut usize, src: &[u8]) {
    let rem = 1023usize.saturating_sub(*pos);
    let n = src.len().min(rem);
    dst[*pos..*pos + n].copy_from_slice(&src[..n]);
    *pos += n;
}

#[inline]
fn push_i32_trunc(dst: &mut [u8; 1024], pos: &mut usize, v: i32) {
    let mut tmp = [0u8; 12];
    let mut p = 12usize;
    let neg = v < 0;
    let mut uv = v.unsigned_abs();
    while uv >= 100 {
        let r = (uv % 100) as usize * 2;
        uv /= 100;
        p -= 2;
        tmp[p..p + 2].copy_from_slice(&DIGITS2[r..r + 2]);
    }
    if uv >= 10 {
        let r = (uv as usize) * 2;
        p -= 2;
        tmp[p..p + 2].copy_from_slice(&DIGITS2[r..r + 2]);
    } else {
        p -= 1;
        tmp[p] = b'0' + uv as u8;
    }
    if neg {
        p -= 1;
        tmp[p] = b'-';
    }
    push_bytes_trunc(dst, pos, &tmp[p..]);
}

fn start_channel_log(
    ctx: &mut RuntimeContext<'_>,
    sink: &mut dyn ServerRuntimeSink,
    channel: LogChannel,
    prefix: &str,
) {
    let is_open = match channel {
        LogChannel::General => &mut ctx.state.log_open,
        LogChannel::Chat => &mut ctx.state.chat_log_open,
        LogChannel::Item => &mut ctx.state.item_log_open,
    };
    if *is_open {
        sink.close_log_file(channel);
        *is_open = false;
    }
    let tm = epoch_to_utc_tm(sink.now_epoch());
    let mut path_buf = [0u8; 64];
    let plen = prefix.len();
    path_buf[..plen].copy_from_slice(prefix.as_bytes());
    let rest = &mut path_buf[plen..];
    rest[..3].copy_from_slice(b"TM_");
    push_2d(&mut rest[3..5], tm.day);
    rest[5] = b'_';
    push_2d(&mut rest[6..8], tm.month);
    rest[8] = b'_';
    push_4d(&mut rest[9..13], tm.year.clamp(0, 9999) as u16);
    rest[13] = b'_';
    push_2d(&mut rest[14..16], tm.hour);
    rest[16] = b'_';
    push_2d(&mut rest[17..19], tm.min);
    rest[19] = b'_';
    push_2d(&mut rest[20..22], tm.sec);
    rest[22..26].copy_from_slice(b".txt");
    let total = plen + 26;
    ctx.state.set_temp(&path_buf[..total]);
    let path_str = core::str::from_utf8(&path_buf[..total]).unwrap_or("./Log/TM.txt");
    sink.open_log_file(channel, path_str);
    match channel {
        LogChannel::General => {
            ctx.state.log_open = true;
            ctx.state.last_log_day = i32::from(tm.day);
        }
        LogChannel::Chat => {
            ctx.state.chat_log_open = true;
            ctx.state.last_chat_log_day = i32::from(tm.day);
        }
        LogChannel::Item => {
            ctx.state.item_log_open = true;
            ctx.state.last_item_log_day = i32::from(tm.day);
        }
    }
}

/// Rotates/opens general log stream (`Server_Logs.cpp::StartLog`).
pub fn start_log(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink) {
    start_channel_log(ctx, sink, LogChannel::General, "./Log/");
}

/// Rotates/opens chat log stream (`Server_Logs.cpp::StartChatLog`).
pub fn start_chat_log(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink) {
    start_channel_log(ctx, sink, LogChannel::Chat, "./chat_log/");
}

/// Rotates/opens item log stream (`Server_Logs.cpp::StartItemLog`).
pub fn start_item_log(ctx: &mut RuntimeContext<'_>, sink: &mut dyn ServerRuntimeSink) {
    start_channel_log(ctx, sink, LogChannel::Item, "./item_log/");
}

struct TruncBuf {
    buf: [u8; 1024],
    len: usize,
}

impl TruncBuf {
    #[inline]
    fn new() -> Self {
        Self {
            buf: [0u8; 1024],
            len: 0,
        }
    }
}

impl core::fmt::Write for TruncBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let rem = 1023usize.saturating_sub(self.len);
        let n = s.len().min(rem);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

fn format_channel_log_scalar(channel: LogChannel, epoch: i64, str1: &[u8], str2: &[u8], ip: u32) -> TruncBuf {
    let tm = epoch_to_utc_tm(epoch);
    let mut out = TruncBuf::new();
    let [o0, o1, o2, o3] = ip.to_le_bytes();
    match (channel, ip != 0) {
        (LogChannel::General, true) => {
            let _ = write!(
                out,
                "[{:02}/{:02}/{:04}][{:02}:{:02}:{:02}] IP: {}.{}.{}.{}",
                tm.day, tm.month, tm.year, tm.hour, tm.min, tm.sec, o0, o1, o2, o3
            );
        }
        (LogChannel::General, false) => {
            let _ = write!(
                out,
                "[{:02}/{:02}/{:04}][{:02}:{:02}:{:02}] ",
                tm.day, tm.month, tm.year, tm.hour, tm.min, tm.sec
            );
        }
        (_, true) => {
            let _ = write!(
                out,
                "{:02}.{:02}.{:04}.{:02}.{:02}.{:02} IP: {}.{}.{}.{}",
                tm.day, tm.month, tm.year, tm.hour, tm.min, tm.sec, o0, o1, o2, o3
            );
        }
        (_, false) => {
            let _ = write!(
                out,
                "{:02}.{:02}.{:04}.{:02}.{:02}.{:02} ",
                tm.day, tm.month, tm.year, tm.hour, tm.min, tm.sec
            );
        }
    }
    let tail_rem = 1023usize.saturating_sub(out.len);
    let mut tail = TruncBuf::new();
    let s2 = String::from_utf8_lossy(cstr_bytes(str2));
    let s1 = String::from_utf8_lossy(cstr_bytes(str1));
    let _ = writeln!(tail, " {s2} {s1} ");
    let cp = tail.len.min(tail_rem);
    out.buf[out.len..out.len + cp].copy_from_slice(&tail.buf[..cp]);
    out.len += cp;
    out
}

#[inline]
fn format_channel_log_fast(
    soa: &mut RuntimeSoA,
    channel: LogChannel,
    epoch: i64,
    str1: &[u8],
    str2: &[u8],
    ip: u32,
) -> TruncBuf {
    soa.ensure_ts_cache(epoch);
    let mut out = TruncBuf::new();
    let mut pos = 0usize;
    match channel {
        LogChannel::General => {
            push_bytes_trunc(&mut out.buf, &mut pos, &soa.cached_bracket_ts);
        }
        LogChannel::Chat | LogChannel::Item => {
            push_bytes_trunc(&mut out.buf, &mut pos, &soa.cached_dot_ts);
        }
    }
    if ip != 0 {
        push_bytes_trunc(&mut out.buf, &mut pos, b" IP: ");
        let [o0, o1, o2, o3] = ip.to_le_bytes();
        push_u8_dec(&mut out.buf, &mut pos, o0);
        push_bytes_trunc(&mut out.buf, &mut pos, b".");
        push_u8_dec(&mut out.buf, &mut pos, o1);
        push_bytes_trunc(&mut out.buf, &mut pos, b".");
        push_u8_dec(&mut out.buf, &mut pos, o2);
        push_bytes_trunc(&mut out.buf, &mut pos, b".");
        push_u8_dec(&mut out.buf, &mut pos, o3);
    } else {
        push_bytes_trunc(&mut out.buf, &mut pos, b" ");
    }
    push_bytes_trunc(&mut out.buf, &mut pos, b" ");
    push_bytes_trunc(&mut out.buf, &mut pos, cstr_bytes(str2));
    push_bytes_trunc(&mut out.buf, &mut pos, b" ");
    push_bytes_trunc(&mut out.buf, &mut pos, cstr_bytes(str1));
    push_bytes_trunc(&mut out.buf, &mut pos, b" \n");
    out.len = pos;
    out
}

/// Writes general server log (`Server_Logs.cpp::Log`), scalar or cached-timestamp SoA path.
pub fn write_server_log(
    ctx: &RuntimeContext<'_>,
    soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    str1: &[u8],
    str2: &[u8],
    ip: u32,
) {
    let epoch = sink.now_epoch();
    let line = if let Some(s) = soa {
        format_channel_log_fast(s, LogChannel::General, epoch, str1, str2, ip)
    } else {
        format_channel_log_scalar(LogChannel::General, epoch, str1, str2, ip)
    };
    if ctx.state.log_open {
        sink.write_log_line(LogChannel::General, &line.buf[..line.len]);
    }
}

/// Writes chat log (`Server_Logs.cpp::ChatLog`), scalar or cached-timestamp SoA path.
pub fn write_chat_log(
    ctx: &RuntimeContext<'_>,
    soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    str1: &[u8],
    str2: &[u8],
    ip: u32,
) {
    let epoch = sink.now_epoch();
    let line = if let Some(s) = soa {
        format_channel_log_fast(s, LogChannel::Chat, epoch, str1, str2, ip)
    } else {
        format_channel_log_scalar(LogChannel::Chat, epoch, str1, str2, ip)
    };
    if ctx.state.chat_log_open {
        sink.write_log_line(LogChannel::Chat, &line.buf[..line.len]);
    }
}

/// Writes item log (`Server_Logs.cpp::ItemLog`), scalar or cached-timestamp SoA path.
pub fn write_item_log(
    ctx: &RuntimeContext<'_>,
    soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    str1: &[u8],
    str2: &[u8],
    ip: u32,
) {
    let epoch = sink.now_epoch();
    let line = if let Some(s) = soa {
        format_channel_log_fast(s, LogChannel::Item, epoch, str1, str2, ip)
    } else {
        format_channel_log_scalar(LogChannel::Item, epoch, str1, str2, ip)
    };
    if ctx.state.item_log_open {
        sink.write_log_line(LogChannel::Item, &line.buf[..line.len]);
    }
}

/// Logs suspected crack/cheat event with always-NUL-terminated `AccountName` (`Server_Logs.cpp::CrackLog`).
pub fn crack_log(
    ctx: &mut RuntimeContext<'_>,
    mut soa: Option<&mut RuntimeSoA>,
    sink: &mut dyn ServerRuntimeSink,
    conn: i32,
    detail: &[u8],
) {
    let mut msg = [0u8; 1024];
    let mut pos = 0usize;
    if conn <= 0 || conn as usize >= MAX_USER {
        if conn < 0 || (conn as usize) >= MAX_MOB {
            push_bytes_trunc(&mut msg, &mut pos, b"index:");
            push_i32_trunc(&mut msg, &mut pos, conn);
        } else {
            push_bytes_trunc(&mut msg, &mut pos, b"mob:");
            push_i32_trunc(&mut msg, &mut pos, conn);
            push_bytes_trunc(&mut msg, &mut pos, b" name:");
            let name = ctx.mobs.get(conn as usize).map_or(&[][..], |m| cstr_bytes(&m.mob_name));
            push_bytes_trunc(&mut msg, &mut pos, name);
        }
    } else {
        let ui = conn as usize;
        let (mode, acct) = if let Some(u) = ctx.users.get_mut(ui) {
            u.account_name[15] = 0;
            u.account_name[14] = 0;
            (u.mode, u.account_name)
        } else {
            (0, [0u8; 16])
        };
        if let Some(s) = soa.as_deref_mut()
            && ui < MAX_USER
        {
            s.account_name[ui][15] = 0;
            s.account_name[ui][14] = 0;
        }
        push_bytes_trunc(&mut msg, &mut pos, b"conn:");
        push_i32_trunc(&mut msg, &mut pos, conn);
        push_bytes_trunc(&mut msg, &mut pos, b" mode:");
        push_i32_trunc(&mut msg, &mut pos, mode);
        push_bytes_trunc(&mut msg, &mut pos, b" name:");
        push_bytes_trunc(&mut msg, &mut pos, cstr_bytes(&acct));
    }
    push_bytes_trunc(&mut msg, &mut pos, cstr_bytes(detail));
    ctx.state.set_temp(&msg[..pos]);
    write_server_log(ctx, soa, sink, &msg[..pos], b"-system", 0);
}
