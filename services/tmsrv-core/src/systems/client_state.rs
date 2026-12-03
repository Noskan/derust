//! Runtime state, `TmRejectScope` guard, and sink interface for Slice 13 client handlers.

use std::borrow::Cow;
use std::fmt::Write as _;

use crate::dispatch::DispatchSink;
use crate::dispatch::unicast::{send_client_signal_parm, send_hp_mode};
use crate::loaders::language::LangArg;
use crate::metrics::rejects::TmRejects;
use crate::metrics::{TmMetricId, TmMetrics};
use crate::netguard::NetGuard;
use crate::packets::send_packets::encode_message_panel;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::{MAX_PARTY, MAX_USER, MSG_MESSAGE_PANEL_OPCODE};

pub(crate) struct StackLog<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackLog<N> {
    #[inline]
    pub fn new() -> Self {
        Self { buf: [0u8; N], len: 0 }
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> core::fmt::Write for StackLog<N> {
    #[inline]
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let take = s.len().min(N - self.len);
        self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

#[inline]
pub(crate) fn cstr_cow(bytes: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(cstr_bytes(bytes))
}

#[inline]
pub(crate) fn log_fmt(sink: &mut dyn ClientMessageSink, acc: &[u8], ip: u32, args: core::fmt::Arguments<'_>) {
    let mut line = StackLog::<256>::new();
    let _ = line.write_fmt(args);
    let tag = cstr_cow(acc);
    sink.on_user_log(line.as_str(), &tag, ip);
}

/// Host boundary sink extending [`SessionSink`] with delegation hook for Slices 14–20 opcodes.
pub trait ClientMessageSink: SessionSink {
    fn on_delegate_opcode(&mut self, opcode: u16, conn: usize, raw: &[u8]);
}

#[derive(Debug, Clone, Copy, Default)]
struct RejectScopeFrame {
    handler_opcode: Option<u16>,
    conn: usize,
    counted: bool,
}

/// Mutable runtime state for client packet handling, edge rate limits, and metrics.
#[derive(Debug, Clone)]
pub struct ClientRuntimeState {
    pub metrics: TmMetrics,
    pub netguard: NetGuard,
    pub server_down: i32,
    pub g_hour: i32,
    pub g_torre_state: i32,
    pub castle_zakum_party: [i32; MAX_PARTY + 1],
    reject_scope: RejectScopeFrame,
}

impl Default for ClientRuntimeState {
    fn default() -> Self {
        Self {
            metrics: TmMetrics::new(),
            netguard: NetGuard::new(),
            server_down: 0,
            g_hour: 12,
            g_torre_state: 0,
            castle_zakum_party: [0; MAX_PARTY + 1],
            reject_scope: RejectScopeFrame::default(),
        }
    }
}

/// Saved previous scope restored on pop (`Rejects.cpp::TmRejectScope`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct SavedRejectScope(RejectScopeFrame);

impl ClientRuntimeState {
    /// Resets per-seed counters and rate limits cleanly without re-allocating heap buffers.
    pub fn reset(&mut self) {
        self.metrics.reset();
        self.netguard.clear();
        self.server_down = 0;
        self.g_hour = 12;
        self.g_torre_state = 0;
        self.castle_zakum_party.fill(0);
        self.reject_scope = RejectScopeFrame::default();
    }

    #[inline]
    pub(crate) fn push_reject_scope(&mut self, conn: usize, opcode: u16, is_client: bool) -> SavedRejectScope {
        let prev = self.reject_scope;
        self.reject_scope = RejectScopeFrame {
            handler_opcode: (is_client && conn > 0 && conn < crate::tables::MAX_USER).then_some(opcode),
            conn,
            counted: false,
        };
        SavedRejectScope(prev)
    }

    #[inline]
    pub(crate) fn pop_reject_scope(&mut self, saved: SavedRejectScope) {
        self.reject_scope = saved.0;
    }

    /// Records a named rejection reason into active scope (`Rejects.cpp::TmReject`).
    #[inline]
    pub fn record_reject(&mut self, rejects: &mut TmRejects, motivo: &str) {
        let Some(opcode) = self.reject_scope.handler_opcode else {
            return;
        };
        if self.reject_scope.counted {
            return;
        }
        self.reject_scope.counted = true;
        rejects.record_motivo(opcode, motivo);
    }

    /// Records a language table refusal ID into active scope (`Rejects.cpp::TmRejectMessage`).
    #[inline]
    pub fn record_reject_msg_id(&mut self, rejects: &mut TmRejects, conn: usize, msg_id: i32) {
        let Some(opcode) = self.reject_scope.handler_opcode else {
            return;
        };
        if self.reject_scope.counted || conn != self.reject_scope.conn {
            return;
        }
        if rejects.record_message_id(opcode, msg_id) {
            self.reject_scope.counted = true;
        }
    }
}

/// Combined borrowed context passed to all Slice 13 client handlers.
pub struct ClientMessageContext<'a, 'b, 'w> {
    pub sess: &'a mut SessionContext<'b, 'w>,
    pub client: &'a mut ClientRuntimeState,
}

/// Checks deterministic per-IP login burst limit (`NetGuard.cpp::NetGuardLogin`).
#[must_use]
pub fn netguard_check_login(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
) -> bool {
    let ip = ctx.sess.world.users[conn].ip;
    let now = ctx.sess.world.state.current_time;
    if ctx.client.netguard.check_login(ip, now).is_ok() {
        return true;
    }
    let acc = String::from_utf8_lossy(crate::systems::world_event_state::cstr_bytes(
        &ctx.sess.world.users[conn].account_name,
    ))
    .into_owned();
    sink.on_user_log("err,netguard login rate", &acc, ip);
    ctx.client.metrics.add(TmMetricId::LoginsLimited, 1.0);
    false
}

/// Sends an unformatted `Language.h` toast message and records refusal telemetry if applicable.
pub fn send_client_msg_id(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    msg_id: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    ctx.client.record_reject_msg_id(ctx.sess.world.rejects, conn, msg_id);
    if let Some(raw) = ctx.sess.world.lang.get_raw(msg_id) {
        let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, ctx.sess.world.state.current_time, raw);
        let _ = DispatchSink::send_message(sink, conn, &buf, false);
    }
}

/// Formats and sends a parameterized `Language.h` toast message safely without `sprintf`.
pub fn send_client_msg_fmt(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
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

/// Sends a static literal byte toast message to `conn`.
pub fn send_client_msg_literal(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    msg: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    let buf = encode_message_panel(MSG_MESSAGE_PANEL_OPCODE, 0, ctx.sess.world.state.current_time, msg);
    let _ = DispatchSink::send_message(sink, conn, &buf, false);
}

/// Sends `SendClientSignalParm` cleanly via dispatch context.
#[inline]
pub fn send_signal_parm(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    id: i16,
    signal: i16,
    parm: i32,
) {
    ctx.sess
        .world
        .with_dispatch(|w| send_client_signal_parm(w, sink, conn, id, signal, parm));
}

/// Sends `SendHpMode` cleanly via dispatch context.
#[inline]
pub fn send_hp_mode_ctx(ctx: &mut ClientMessageContext<'_, '_, '_>, sink: &mut dyn ClientMessageSink, conn: usize) {
    ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
}

/// Syncs `BroadcastSoA` and `SessionSoA` for `conn` if active in `--soa` mode.
#[inline]
pub fn sync_player_soa_slot(ctx: &mut ClientMessageContext<'_, '_, '_>, conn: usize) {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.sess.world.broadcast_soa.as_deref_mut()
    {
        soa.update_slot(conn, &ctx.sess.world.users[conn], &ctx.sess.world.mobs[conn]);
    }
    if ctx.sess.world.use_soa
        && let Some(ssoa) = ctx.sess.soa.as_deref_mut()
    {
        ssoa.update_slot_from_world(conn, ctx.sess.world.users, ctx.sess.world.mobs, &ctx.sess.session.ext);
    }
}
