//! Privilege level `>= 1` handlers & `ProcessImple` entrypoint (`imple.cpp:1118-1847`).

use std::fmt::Write as _;

use crate::dispatch::broadcast::{send_summon_chief, send_weather};
use crate::dispatch::unicast::{send_emotion, send_etc, send_score};
use crate::packets::send_packets::encode_guild_info;
use crate::packets::whisper_wire::encode_db_notice;
use crate::systems::imple_admin_exp::{handle_exp_tables, handle_kill_and_mute};
use crate::systems::imple_admin_hi::{process_imple_level3, process_imple_level8};
use crate::systems::imple_admin_mid::process_imple_level2;
use crate::systems::imple_state::{
    ImpleContext, ImpleSink, KEFRA_BOSS, KEFRA_MOB_END, KEFRA_MOB_INITIAL, MSV_SNOOP, NET_READBILL, ParsedImpleCmd,
    StackFmt, format_ev_msg, parse_imple_cmd, recompute_mob_score, send_imple_msg, send_notice_chief_logged,
};
use crate::systems::world_area::{summon_guild, summon_server};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::spawn_tables::MSG_GUILD_INFO_OPCODE;
use crate::tables::{MAX_AFFECT, MAX_GRIDX, MAX_GRIDY, MAX_USER, MESSAGE_LENGTH};
use crate::world::grid::get_attribute;

fn handle_level1_misc(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
    raw: &[u8],
) -> bool {
    let (iv1, iv2) = (p.ival[1] as i32, p.ival[2] as i32);
    match p.cmd() {
        b"impost" => {
            for &id in &ctx.imple.guild_imposto_id {
                if id < ctx.sess.world.mobs.len() {
                    ctx.sess.world.mobs[id].mob.exp = 0;
                }
            }
            send_imple_msg(ctx, sink, conn, b"IMPOST");
        }
        b"trn" => {
            let (x, y) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            sink.on_do_teleport(conn, 4000, 4000);
            sink.on_do_teleport(conn, x, y);
        }
        b"testegrid" => {
            if ctx.sess.world.use_soa {
                let g = &mut ctx.sess.world.mob_grid;
                let (gx, gy, gw, gh) = (g.pos_x(), g.pos_y(), g.width(), g.height());
                let (sx, ex) = (2100.max(gx), (MAX_GRIDX as i32).min(gx + gw));
                let (sy, ey) = (2100.max(gy), (MAX_GRIDY as i32).min(gy + gh));
                if sx < ex && sy < ey {
                    let (lx0, lx1, w) = ((sx - gx) as usize, (ex - gx) as usize, gw as usize);
                    let cells = g.cells_mut();
                    for y in sy..ey {
                        let base = ((y - gy) as usize) * w;
                        for cell in &mut cells[base + lx0..base + lx1] {
                            *cell |= u16::from(*cell == 0);
                        }
                    }
                }
            } else {
                for y in 2100..(MAX_GRIDY as i32) {
                    for x in 2100..(MAX_GRIDX as i32) {
                        if ctx.sess.world.mob_grid.get(x, y) == 0 {
                            ctx.sess.world.mob_grid.set(x, y, 1);
                        }
                    }
                }
            }
        }
        b"chiefnotice" => {
            let txt = cstr_bytes(raw.get(12..).unwrap_or(&[]));
            let copy_n = txt.len().min(MESSAGE_LENGTH - 1);
            let mut msg = [0u8; MESSAGE_LENGTH];
            msg[..copy_n].copy_from_slice(&txt[..copy_n]);
            send_notice_chief_logged(ctx, sink, &msg[..copy_n]);
            send_imple_msg(ctx, sink, conn, b"CHIEFNOTICE");
            return true;
        }
        b"chiefsummon" if conn > 0 && conn < MAX_USER => {
            sink.on_user_log("summon chief", "-system", 0);
            ctx.sess.world.with_dispatch(|w| send_summon_chief(w, sink));
            send_imple_msg(ctx, sink, conn, b"CHIEFSUMMON");
        }
        b"rebuild" => {
            sink.on_rebuild_generator();
            send_imple_msg(ctx, sink, conn, b"REBUILDGENERATOR");
        }
        b"snoop" => {
            if (ctx.sess.world.mobs[conn].mob.merchant & MSV_SNOOP) != 0 {
                ctx.sess.world.mobs[conn].mob.merchant &= 0xFE;
                send_imple_msg(ctx, sink, conn, b"SNOOP OFF");
            } else {
                ctx.sess.world.mobs[conn].mob.merchant |= MSV_SNOOP;
                send_imple_msg(ctx, sink, conn, b"SNOOP ON");
            }
            recompute_mob_score(ctx, conn);
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            return true;
        }
        b"event" => {
            let s = format_ev_msg(&ctx.imple.config, Some(ctx.imple.config.double_mode));
            send_imple_msg(ctx, sink, conn, s.as_bytes());
        }
        b"learn" => {
            ctx.sess.world.mobs[conn].mob.learned_skill[0] = -1i32 as u32;
            ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
            send_imple_msg(ctx, sink, conn, b"LEARN");
        }
        b"class" => {
            ctx.sess.world.mobs[conn].mob.class = iv1 as u8;
            ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
            send_imple_msg(ctx, sink, conn, b"CLASS");
        }
        b"buff" => {
            ctx.sess.world.mobs[conn].affect[0].kind = iv1 as u8;
            ctx.sess.world.mobs[conn].affect[0].time = 162_000;
            ctx.sess.world.mobs[conn].affect[0].level = 0;
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            send_imple_msg(ctx, sink, conn, b"BUFF");
        }
        b"nobuff" => {
            for af in &mut ctx.sess.world.mobs[conn].affect[..MAX_AFFECT] {
                *af = Default::default();
            }
            ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
            send_imple_msg(ctx, sink, conn, b"NOBUFF");
        }
        b"soul" => {
            ctx.sess.world.mobs[conn].extra.soul = iv1 as i8;
            send_imple_msg(ctx, sink, conn, b"SOUL");
        }
        b"fame" if (1..65_536).contains(&iv1) => {
            let gid = iv1 as usize;
            if gid < ctx.sess.world.guild_info.len() {
                ctx.sess.world.guild_info[gid].fame += iv2 as i16;
                let info = ctx.sess.world.guild_info[gid];
                let pkt = encode_guild_info(MSG_GUILD_INFO_OPCODE, 0, ctx.sess.world.state.current_time, iv1, &info);
                sink.on_db_send_packet(&pkt);
            }
        }
        b"npko" => {
            sink.on_read_admin();
            let acc = cstr_bytes(&ctx.sess.world.users[conn].account_name);
            let pos = if acc == b"VERBANSKI" {
                0
            } else if acc == b"MATEUS654" {
                1
            } else if acc == b"PTR0X" {
                2
            } else {
                return true;
            };
            ctx.imple.admin_ip[pos] = ctx.sess.world.users[conn].ip;
            sink.on_write_admin_ips(&ctx.imple.admin_ip);
            send_imple_msg(ctx, sink, conn, b"NPKO IP CHANGED");
        }
        b"createkefra" => {
            ctx.sess.session.kefra_live = 0;
            ctx.imple.config.kefra_live = 0;
            sink.on_generate_mob(KEFRA_BOSS, 0, 0);
            for gen_id in KEFRA_MOB_INITIAL..=KEFRA_MOB_END {
                sink.on_generate_mob(gen_id, 0, 0);
            }
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"CREATE KEFRA");
        }
        b"partydif" => {
            ctx.imple.config.party_dif = iv1;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"PARTY DIF");
        }
        b"rvrhour" => {
            ctx.sess.world.state.rvr_hour = iv1;
            ctx.imple.config.rvr_hour = iv1;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"RVR HOUR");
        }
        b"gtorrehour" => {
            ctx.imple.config.g_torre_hour = iv1;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"GTorre HOUR");
        }
        b"dropitem" => {
            ctx.imple.config.is_drop_item = iv1;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"DROP ITEM");
        }
        b"maxnightmare" => {
            ctx.imple.config.max_nightmare = iv1;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"MAXNIGHTMARE");
        }
        b"emotion" => {
            ctx.sess
                .world
                .with_dispatch(|w| send_emotion(w, sink, conn, iv1 as i16, iv2 as i16));
            send_imple_msg(ctx, sink, conn, b"EMOTION");
        }
        b"teleport" => {
            let tx = if iv1 < 100 { iv1 * 128 + 64 } else { iv1 };
            let ty = if iv2 < 100 { iv2 * 128 + 64 } else { iv2 };
            if (0..(MAX_GRIDX as i32)).contains(&tx) && (0..(MAX_GRIDY as i32)).contains(&ty) {
                sink.on_do_teleport(conn, tx, ty);
            }
        }
        b"gsummon" => {
            let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            summon_guild(ctx.sess.world, sink, iv1, tx, ty, 48, -1);
        }
        b"allsummon" => {
            let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            summon_server(ctx.sess.world, sink, tx, ty);
            send_imple_msg(ctx, sink, conn, b"ALLSUMMON");
        }
        _ => {}
    }
    false
}

/// Processes a GM/admin or system `+` command across all 5 privilege tiers (`imple.cpp::ProcessImple`).
pub fn process_imple(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    level: i32,
    raw_cmd: &[u8],
) {
    let p = parse_imple_cmd(raw_cmd);
    let raw_slice = cstr_bytes(raw_cmd);
    let mut log_line = [0u8; 256];
    log_line[..4].copy_from_slice(b"adm ");
    let ln = raw_slice.len().min(log_line.len() - 4);
    log_line[4..4 + ln].copy_from_slice(&raw_slice[..ln]);
    if conn != 0 && conn < ctx.sess.world.users.len() {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        sink.on_user_log_bytes(&log_line[..4 + ln], &String::from_utf8_lossy(cstr_bytes(&acc)), ip);
    } else {
        sink.on_user_log_bytes(&log_line[..4 + ln], "system", 0);
    }

    if process_imple_level8(ctx, sink, conn, level, &p)
        || process_imple_level3(ctx, sink, conn, level, &p)
        || process_imple_level2(ctx, sink, conn, level, &p)
        || level < 1
    {
        return;
    }

    match p.cmd() {
        b"weather" => {
            let wval = p.ival[1] as i32;
            ctx.imple.force_weather = wval;
            ctx.sess.session.current_weather = wval;
            ctx.sess.world.with_dispatch(|w| {
                w.current_weather = wval;
                send_weather(w, sink);
            });
        }
        b"attmap" => {
            let attr = get_attribute(
                ctx.sess.attr,
                ctx.sess.world.mobs[conn].target_x,
                ctx.sess.world.mobs[conn].target_y,
            );
            let mut msg = StackFmt::new();
            let _ = write!(msg, "Atributo do mapa é {attr}");
            send_imple_msg(ctx, sink, conn, msg.as_bytes());
        }
        b"billconnect" => {
            if ctx.imple.bill_sock_connected {
                send_imple_msg(ctx, sink, conn, b"already connected");
                return;
            }
            let Some((addr, port)) = sink.on_read_biserver() else {
                send_imple_msg(ctx, sink, conn, b"no biserver.txt");
                return;
            };
            ctx.imple.bill_server_address = addr;
            ctx.imple.bill_server_port = port;
            let ret = sink.on_connect_bill_server(cstr_bytes(&addr), port, ctx.imple.local_ip as i32, NET_READBILL);
            if ret == 0 {
                send_imple_msg(ctx, sink, conn, b"set connect fails");
                return;
            }
            ctx.imple.config.billing = 3;
            ctx.sess.session.billing = 3;
            send_imple_msg(ctx, sink, conn, b"set connect billing");
            sink.on_write_game_config(&ctx.imple.config);
        }
        _ => {}
    }

    if p.cmd() == b"notice" {
        let txt = cstr_bytes(raw_cmd.get(7..).unwrap_or(&[]));
        let pkt = encode_db_notice(ctx.sess.world.state.current_time, txt);
        sink.on_db_send_packet(&pkt);
        return;
    }
    if matches!(p.cmd(), b"waterexp" | b"svexp" | b"nigexp") {
        let _ = handle_exp_tables(ctx, sink, conn, &p);
        return;
    }
    if matches!(
        p.cmd(),
        b"killkefra" | b"kill" | b"mute" | b"muteall" | b"desmuteall" | b"kick"
    ) {
        let _ = handle_kill_and_mute(ctx, sink, conn, &p);
        return;
    }
    let _ = handle_level1_misc(ctx, sink, conn, &p, raw_cmd);
}
