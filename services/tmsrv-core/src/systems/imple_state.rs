//! Runtime state, `ImpleSink` boundary, safe command tokenizer, & shared helpers for Slice 25 (`imple.cpp`).

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::send_notice_chief;
use crate::dispatch::unicast::{send_client_message, send_etc, send_item, send_score};
use crate::entities::progression::compute_mob_current_score;
use crate::loaders::config::GameConfig;
pub use crate::systems::imple_cmd::{ParsedImpleCmd, parse_c_u64_bytes, parse_imple_cmd};
pub(crate) use crate::systems::imple_cmd::{StackFmt, copy_token_name_16, format_ev_msg, format_set_item_log};
use crate::systems::imple_soa::ImpleSoA;
use crate::systems::session_core::get_user_by_name;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::mob_killed_tables::{
    NIGHTMARE_A_END, NIGHTMARE_A_INITIAL, NIGHTMARE_M_END, NIGHTMARE_M_INITIAL, NIGHTMARE_N_END, NIGHTMARE_N_INITIAL,
};
use crate::tables::{MAX_ADMIN, MAX_USER, NAME_LENGTH, USER_PLAY};

pub const WATER_M_INITIAL: usize = 10;
pub const WATER_N_INITIAL: usize = 171;
pub const WATER_A_INITIAL: usize = 183;
pub const KEFRA_BOSS: i32 = 396;
pub const KEFRA_MOB_INITIAL: i32 = 397;
pub const KEFRA_MOB_END: i32 = 400;
pub const MSV_SNOOP: u8 = 0x01;
pub const TIMER_MIN: i32 = 1;
pub const NET_READBILL: i32 = 104;
pub const STATE_OPEN: i32 = 1;
pub const STATE_CLOSED: i32 = 2;
pub const STATE_LOCKED: i32 = 3;
pub const ARMIA_GATE_ITEM_INDEX: i16 = 4143;

pub const NN_YOU_HAVE_NO_SPACE_TO_TRADE: i32 = 86;
pub const NN_NOT_CONNECTED: i32 = 91;
pub const NN_CHAT_PROHIBITION: i32 = 352;

pub const NIGHTMARE_RANGE_N: (usize, usize) = (NIGHTMARE_N_INITIAL as usize, NIGHTMARE_N_END as usize);
pub const NIGHTMARE_RANGE_M: (usize, usize) = (NIGHTMARE_M_INITIAL as usize, NIGHTMARE_M_END as usize);
pub const NIGHTMARE_RANGE_A: (usize, usize) = (NIGHTMARE_A_INITIAL as usize, NIGHTMARE_A_END as usize);

/// Leader/follower NPC generator `STRUCT_MOB` templates inspected by `+waterexp`, `+svexp`, and `+nigexp`.
#[derive(Debug, Clone, Default)]
pub struct ImpleNpcMobEntry {
    pub leader: Mob,
    pub follower: Mob,
}

/// Mutable server configuration & administrative globals owned by Slice 25 commands.
#[derive(Debug, Clone)]
pub struct ImpleRuntimeState {
    pub config: GameConfig,
    pub server_down: i32,
    pub force_weather: i32,
    pub bill_sock_connected: bool,
    pub bill_server_address: [u8; 32],
    pub bill_server_port: i32,
    pub local_ip: u32,
    pub guild_imposto_id: [usize; 5],
    pub admin_ip: [u32; MAX_ADMIN],
    pub mute_chat: Vec<i32>,
    pub npc_gen_mobs: Vec<ImpleNpcMobEntry>,
    pub npc_gen_num_list: usize,
    pub scratch_ids: Vec<u16>,
}

impl Default for ImpleRuntimeState {
    fn default() -> Self {
        let mut bill_addr = [0u8; 32];
        bill_addr[..9].copy_from_slice(b"127.0.0.1");
        Self {
            config: GameConfig::default_legacy(),
            server_down: 0,
            force_weather: -1,
            bill_sock_connected: false,
            bill_server_address: bill_addr,
            bill_server_port: 8822,
            local_ip: u32::from_le_bytes([127, 0, 0, 1]),
            guild_imposto_id: [MAX_USER + 1, MAX_USER + 2, MAX_USER + 3, MAX_USER + 4, MAX_USER + 5],
            admin_ip: [0; MAX_ADMIN],
            mute_chat: vec![0; MAX_USER],
            npc_gen_mobs: Vec::new(),
            npc_gen_num_list: 200,
            scratch_ids: Vec::with_capacity(64),
        }
    }
}

/// Host I/O and world-service callbacks extending `SessionSink` for Slice 25 (`imple.cpp`).
pub trait ImpleSink: SessionSink {
    fn on_char_log_out(&mut self, conn: usize);
    fn on_build_list(&mut self);
    fn on_reload_files(&mut self);
    fn on_save_npc_mob(&mut self, filename: &[u8], mob: &Mob) -> bool;
    fn on_read_npc_mob(&mut self, filename: &[u8]) -> Option<Mob>;
    fn on_set_timer(&mut self, timer: i32, val: u32);
    fn on_write_game_config(&mut self, cfg: &GameConfig);
    fn on_create_mob(&mut self, name: &[u8], x: i32, y: i32, dir: &[u8], kind: i32) -> i32;
    fn on_restart_logs(&mut self);
    fn on_read_npc_generator(&mut self);
    fn on_read_guild(&mut self);
    fn on_read_biserver(&mut self) -> Option<([u8; 32], i32)>;
    fn on_connect_bill_server(&mut self, addr: &[u8], port: i32, local_ip: i32, msg: i32) -> i32;
    fn on_rebuild_generator(&mut self);
    fn on_read_admin(&mut self);
    fn on_write_admin_ips(&mut self, ips: &[u32; MAX_ADMIN]);
    fn on_mob_killed(&mut self, target: usize, killer: usize, px: i32, py: i32);
}

/// Combined borrowed session/world, Imple runtime, and SoA context.
pub struct ImpleContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub imple: &'a mut ImpleRuntimeState,
    pub soa: Option<&'a mut ImpleSoA>,
}

/// Dispatches a panel toast message to `conn` (`SendClientMessage`).
#[inline]
pub(crate) fn send_imple_msg(ctx: &mut ImpleContext<'_, '_, '_>, sink: &mut dyn ImpleSink, conn: usize, msg: &[u8]) {
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, msg));
}

/// Dispatches a localized `LanguageTable` string by ID to `conn`.
#[inline]
pub(crate) fn send_imple_lang(ctx: &mut ImpleContext<'_, '_, '_>, sink: &mut dyn ImpleSink, conn: usize, msg_id: i32) {
    let mut buf = [0u8; 128];
    let n = if let Some(raw) = ctx.sess.world.lang.get_raw(msg_id) {
        let len = raw.len().min(buf.len());
        buf[..len].copy_from_slice(&raw[..len]);
        len
    } else {
        0
    };
    send_imple_msg(ctx, sink, conn, &buf[..n]);
}

#[inline]
pub(crate) fn send_notice_chief_logged(ctx: &mut ImpleContext<'_, '_, '_>, sink: &mut dyn ImpleSink, msg: &[u8]) {
    let raw = cstr_bytes(msg);
    let mut line = [0u8; 512];
    line[..4].copy_from_slice(b"not ");
    let n = raw.len().min(line.len() - 4);
    line[4..4 + n].copy_from_slice(&raw[..n]);
    sink.on_user_log_bytes(&line[..4 + n], "-system", 0);
    ctx.sess.world.with_dispatch(|w| send_notice_chief(w, sink, raw));
}

#[inline]
pub(crate) fn apply_item_fields(dst: &mut Item, idx: i16, iv: &[u32; 9]) {
    *dst = Item::empty();
    dst.index = idx;
    if (2330..2390).contains(&i32::from(idx)) {
        dst.effects[0].effect = (2000i32 & 0xFF) as u8;
        dst.effects[0].value = ((2000i32 >> 8) & 0xFF) as u8;
        dst.effects[1].effect = 120;
        dst.effects[1].value = 60;
    }
    dst.effects[0].effect = iv[3] as u8;
    dst.effects[0].value = iv[4] as u8;
    dst.effects[1].effect = iv[5] as u8;
    dst.effects[1].value = iv[6] as u8;
    dst.effects[2].effect = iv[7] as u8;
    dst.effects[2].value = iv[8] as u8;
}

#[inline]
pub(crate) fn imple_get_user_by_name(ctx: &ImpleContext<'_, '_, '_>, name: &mut [u8]) -> usize {
    get_user_by_name(ctx.sess, name)
}

#[inline]
pub(crate) fn sanitize_mob_filename(raw: &[u8; NAME_LENGTH]) -> [u8; NAME_LENGTH] {
    let mut out = [0u8; NAME_LENGTH];
    for (i, &b) in raw.iter().enumerate() {
        out[i] = if b == b' ' { b'_' } else { b };
    }
    out
}

#[inline]
pub(crate) fn recompute_mob_score(ctx: &mut ImpleContext<'_, '_, '_>, conn: usize) {
    let use_soa = ctx.sess.world.use_soa;
    compute_mob_current_score(
        &mut ctx.sess.world.mobs[conn],
        conn,
        ctx.sess.world.users,
        &[],
        ctx.sess.world.item_list,
        use_soa,
    );
}

#[inline]
pub(crate) fn emit_read_finish(ctx: &mut ImpleContext<'_, '_, '_>, sink: &mut dyn ImpleSink, conn: usize, name: &[u8]) {
    let mob_name = {
        let m = &mut ctx.sess.world.mobs[conn];
        m.mob.mob_name.fill(0);
        let copy_n = name.len().min(NAME_LENGTH - 1);
        m.mob.mob_name[..copy_n].copy_from_slice(&name[..copy_n]);
        m.mob.base_score = m.mob.current_score;
        m.mob.mob_name
    };
    if let Some(soa) = ctx.soa.as_deref_mut() {
        soa.update_user_mob_name(conn, &mob_name);
    }
    for j in 0..16 {
        let eq = ctx.sess.world.mobs[conn].mob.equip[j];
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, 0, j as i32, &eq));
    }
    recompute_mob_score(ctx, conn);
    ctx.sess.world.with_dispatch(|w| {
        send_score(w, sink, conn);
        send_etc(w, sink, conn);
    });
}

/// Logs out every online `USER_PLAY` session (`server/tmsrv/systems/imple.cpp::SaveAll`).
pub fn save_all(ctx: &mut ImpleContext<'_, '_, '_>, sink: &mut dyn ImpleSink) {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.soa.as_deref()
    {
        for &raw_id in &soa.active_play_users {
            let i = usize::from(raw_id);
            if i < ctx.sess.world.users.len() && ctx.sess.world.users[i].mode == USER_PLAY {
                sink.on_char_log_out(i);
                let mut acc = [0u8; 16];
                acc.copy_from_slice(&ctx.sess.world.users[i].account_name);
                let ip = ctx.sess.world.users[i].ip;
                sink.on_user_log_bytes(b"saveall", &String::from_utf8_lossy(cstr_bytes(&acc)), ip);
            }
        }
        return;
    }
    let limit = MAX_USER.min(ctx.sess.world.users.len());
    for i in 0..limit {
        if ctx.sess.world.users[i].mode == USER_PLAY {
            sink.on_char_log_out(i);
            let acc = ctx.sess.world.users[i].account_name;
            let ip = ctx.sess.world.users[i].ip;
            sink.on_user_log_bytes(b"saveall", &String::from_utf8_lossy(cstr_bytes(&acc)), ip);
        }
    }
}

pub(crate) fn sync_bill_flags(ctx: &mut ImpleContext<'_, '_, '_>) {
    ctx.sess.session.billing = ctx.imple.config.billing;
    ctx.sess.session.charsel_bill = ctx.imple.config.char_sel_bill;
    ctx.sess.world.state.free_exp = ctx.imple.config.free_exp;
}
