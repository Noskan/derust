//! Privilege level `>= 2` administrative command handler (`imple.cpp:646-1116`).

use std::fmt::Write as _;

use dbsrv_core::protocol::types::Item;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::send_item;
use crate::entities::{set_pk_point, set_tot_kill};
use crate::packets::builders::build_create_mob;
use crate::systems::imple_state::{
    ImpleContext, ImpleSink, NN_YOU_HAVE_NO_SPACE_TO_TRADE, ParsedImpleCmd, StackFmt, apply_item_fields,
    copy_token_name_16, format_ev_msg, format_set_item_log, send_imple_lang, send_imple_msg,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_guild::guild_zone_report;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{MAX_CARRY, MAX_GUILDZONE, MAX_MOB, MAX_SHOPLIST, MAX_USER, MSG_CREATE_MOB_OPCODE, NAME_LENGTH};

fn find_gift_target(ctx: &ImpleContext<'_, '_, '_>, target_name: &[u8; NAME_LENGTH]) -> Option<usize> {
    let needle = cstr_bytes(target_name);
    if ctx.sess.world.use_soa
        && !needle.is_empty()
        && let Some(soa) = ctx.soa.as_deref()
    {
        return soa.find_first_mob_by_name(needle);
    }
    let limit = MAX_MOB.min(ctx.sess.world.mobs.len());
    (1..limit).find(|&i| cstr_bytes(&ctx.sess.world.mobs[i].mob.mob_name) == needle)
}

fn handle_gift(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    let target_name = copy_token_name_16(p.tokens[1], true);
    let Some(target) = find_gift_target(ctx, &target_name) else {
        send_imple_msg(ctx, sink, conn, b"MOB not found");
        return true;
    };
    let mut it = Item::empty();
    apply_item_fields(&mut it, p.ival[2] as i16, &p.ival);
    if target >= MAX_USER {
        let mut found_pos = None;
        for pos in 0..MAX_SHOPLIST {
            let invpos = (pos % 9) + (pos / 9) * MAX_SHOPLIST;
            if ctx.sess.world.mobs[target].mob.carry[invpos].index == 0 {
                found_pos = Some(invpos);
                break;
            }
        }
        let Some(pos) = found_pos else {
            send_imple_lang(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
            return true;
        };
        if pos < MAX_CARRY {
            ctx.sess.world.mobs[target].mob.carry[pos] = it;
            ctx.sess
                .world
                .with_dispatch(|w| send_item(w, sink, target, ITEM_PLACE_CARRY, pos as i32, &it));
        }
    } else {
        let _ = sink.on_put_item(target, &it, true);
    }
    let line = format_set_item_log(&ctx.sess.world.mobs[conn].mob.mob_name, "Set NPCGift", &it);
    let ip = ctx.sess.world.users[conn].ip;
    let tag = String::from_utf8_lossy(line.as_bytes());
    sink.on_user_log("-system", &tag, ip);
    send_imple_msg(ctx, sink, conn, b"SET NPCGIFT");
    false
}

fn handle_tr_commands(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
) -> Option<bool> {
    let (iv1, iv2, iv3) = (p.ival[1] as i32, p.ival[2] as i32, p.ival[3] as i32);
    match p.cmd() {
        b"trtarget" => {
            if !(1..=8).contains(&iv1) || !(1..=5).contains(&iv2) {
                send_imple_msg(ctx, sink, conn, b"err: +treasure (1-8) (1-5) (item)");
                return Some(true);
            }
            let (idx, tgt) = ((iv1 - 1) as usize, (iv2 - 1) as usize);
            let slot = &mut ctx.imple.config.treasures[idx].targets[tgt];
            *slot = Item::empty();
            slot.index = p.ival[3] as i16;
            slot.effects[0].effect = p.ival[4] as u8;
            slot.effects[0].value = p.ival[5] as u8;
            slot.effects[1].effect = p.ival[6] as u8;
            slot.effects[1].value = p.ival[7] as u8;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"+troktarget success");
            Some(false)
        }
        b"trsource" => {
            if !(1..=8).contains(&iv1) {
                send_imple_msg(ctx, sink, conn, b"err: +source (1-8) (item)");
                return Some(true);
            }
            ctx.imple.config.treasures[(iv1 - 1) as usize].source = iv2 as i16;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"+trsource success");
            Some(false)
        }
        b"trrate" => {
            if !(1..=8).contains(&iv1) {
                send_imple_msg(ctx, sink, conn, b"err: +trrate (1-8) (item)");
                return Some(true);
            }
            if !(1..=5).contains(&iv2) {
                send_imple_msg(ctx, sink, conn, b"err: +trrate (1-8) (1-5) (item)");
                return Some(true);
            }
            ctx.imple.config.treasures[(iv1 - 1) as usize].rates[(iv2 - 1) as usize] = iv3 as i16;
            sink.on_write_game_config(&ctx.imple.config);
            send_imple_msg(ctx, sink, conn, b"+trrate success");
            Some(false)
        }
        b"statsapphire" => {
            if iv1 < 0 {
                send_imple_msg(ctx, sink, conn, b"err: +statsapphire (0-64)");
                return Some(true);
            }
            ctx.imple.config.stat_sapphire = iv1;
            send_imple_msg(ctx, sink, conn, b"CHANGE STAT SAPPHIRE");
            sink.on_write_game_config(&ctx.imple.config);
            Some(false)
        }
        b"battleroyal" => {
            if iv1 < 0 {
                send_imple_msg(ctx, sink, conn, b"err: +battleroyal (1-max_itemlist)");
                return Some(true);
            }
            ctx.imple.config.br_item = iv1;
            ctx.sess.world.state.br_item = iv1;
            send_imple_msg(ctx, sink, conn, b"CHANGE BATTLE ROYAL REWARD");
            sink.on_write_game_config(&ctx.imple.config);
            Some(false)
        }
        _ => None,
    }
}

fn handle_level2_set(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    let val = p.ival[2] as i32;
    let v3 = p.ival[3] as i32;
    match p.sval1() {
        b"evstart" | b"evend" | b"evitem" | b"evrate" | b"evindex" | b"evdelete" | b"evon" | b"evnotice" => {
            let cfg = &mut ctx.imple.config;
            match p.sval1() {
                b"evstart" => {
                    cfg.ev_start_index = val;
                    cfg.ev_current_index = val;
                }
                b"evend" => cfg.ev_end_index = val,
                b"evitem" => cfg.ev_item = val,
                b"evrate" => cfg.ev_rate = val,
                b"evindex" => cfg.ev_index = val,
                b"evdelete" => {
                    cfg.ev_delete = val;
                    ctx.sess.session.ev_delete = val;
                }
                b"evon" => {
                    if val != 0
                        && (cfg.ev_start_index == 0 || cfg.ev_end_index == 0 || cfg.ev_rate == 0 || cfg.ev_item == 0)
                    {
                        let s = format_ev_msg(cfg, None);
                        send_imple_msg(ctx, sink, conn, s.as_bytes());
                        return true;
                    }
                    cfg.ev_on = val;
                }
                _ => cfg.ev_notice = val,
            }
            let s = format_ev_msg(cfg, None);
            send_imple_msg(ctx, sink, conn, s.as_bytes());
            sink.on_write_game_config(&ctx.imple.config);
        }
        b"double" => {
            ctx.imple.config.double_mode = val;
            send_imple_msg(ctx, sink, conn, b"SET DOUBLEMODE");
            sink.on_write_game_config(&ctx.imple.config);
        }
        b"deadpoint" => {
            ctx.imple.config.dead_point = val;
            let msg: &[u8] = if val != 0 {
                b"SET DEADPOINT 1"
            } else {
                b"SET DEADPOINT 0"
            };
            send_imple_msg(ctx, sink, conn, msg);
            sink.on_write_game_config(&ctx.imple.config);
        }
        b"dungeonevent" => {
            ctx.imple.config.dungeon_event = val;
            let msg: &[u8] = if val != 0 {
                b"SET DUNGEON EVENT ON"
            } else {
                b"SET DUNGEON EVENT OFF"
            };
            send_imple_msg(ctx, sink, conn, msg);
            sink.on_write_game_config(&ctx.imple.config);
        }
        b"champ" => {
            if (0..MAX_GUILDZONE as i32).contains(&val) {
                ctx.sess.world.state.guild_zones[val as usize].charge_guild = v3;
                let mut msg = StackFmt::new();
                let _ = write!(msg, "Set Champion Guild - Zone:{val} Guild {v3}");
                send_imple_msg(ctx, sink, conn, msg.as_bytes());
                guild_zone_report(ctx.sess.world, sink);
                sink.on_write_guild();
            }
        }
        b"chall" => {
            if (0..MAX_GUILDZONE as i32).contains(&val) {
                ctx.sess.world.state.guild_zones[val as usize].challange_guild = v3;
                let mut msg = StackFmt::new();
                let _ = write!(msg, "Set Challanger Guild - Zone:{val} Guild {v3}");
                send_imple_msg(ctx, sink, conn, msg.as_bytes());
                sink.on_write_guild();
            }
        }
        b"drop" => {
            if !(0..=8000).contains(&v3) {
                send_imple_msg(ctx, sink, conn, b"Wrong Drop Bonus Rate");
                return true;
            }
            if val == 16 {
                ctx.imple.config.drop_bonus.fill(v3);
            } else if (1..=7).contains(&val) {
                let base = ((val - 1) * 8) as usize;
                ctx.imple.config.drop_bonus[base..base + 8].fill(v3);
            } else if (8..=15).contains(&val) {
                ctx.imple.config.drop_bonus[56 + (val - 8) as usize] = v3;
            } else {
                send_imple_msg(ctx, sink, conn, b"Wrong Drop Position");
                return true;
            }
            send_imple_msg(ctx, sink, conn, b"SET DROP BONUS");
            sink.on_write_game_config(&ctx.imple.config);
        }
        _ => {}
    }
    false
}

/// Executes `if (level >= 2)` administrative tier (`imple.cpp:646-1116`). Returns `true` on early exit.
pub(crate) fn process_imple_level2(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    level: i32,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    if level < 2 {
        return false;
    }
    if let Some(early) = handle_tr_commands(ctx, sink, conn, p) {
        return early;
    }
    let iv1 = p.ival[1] as i32;
    match p.cmd() {
        b"reboot" => ctx.imple.server_down = 1,
        b"delayreboot" => {
            let mut down = -ctx.sess.world.state.server_index * (iv1 * 2);
            if !(-1000..=1).contains(&down) {
                down = 1;
            }
            ctx.imple.server_down = down;
        }
        b"generate" => {
            if p.ival[1] == 0 || (p.ival[1] as usize) > ctx.imple.npc_gen_num_list {
                send_imple_msg(ctx, sink, conn, b"generation index wrong");
                return true;
            }
            if conn == 0 || conn >= MAX_USER {
                return true;
            }
            let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            sink.on_generate_mob(iv1, tx, ty);
        }
        b"create" => {
            let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            let ret = ImpleSink::on_create_mob(sink, p.sval1(), tx, ty, b"boss", 0);
            let msg: &[u8] = match ret {
                1 => b"Create mob success",
                0 => b"No monster file in boss directory",
                -1 => b"No empty mob",
                -2 => b"No empty mob grid",
                _ => b"",
            };
            if !msg.is_empty() {
                send_imple_msg(ctx, sink, conn, msg);
            }
        }
        b"gift" => return handle_gift(ctx, sink, conn, p),
        b"cp" | b"frag" => {
            if p.cmd() == b"cp" {
                set_pk_point(ctx.sess.world.mobs, conn, iv1);
            } else {
                set_tot_kill(ctx.sess.world.mobs, conn, iv1);
            }
            let (cm, _) = build_create_mob(
                ctx.sess.world.mobs,
                conn,
                ctx.sess.world.state.current_time,
                ctx.sess.world.state.br_state,
            );
            let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
            let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
            ctx.sess
                .world
                .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, &mut raw, 0));
            send_imple_msg(ctx, sink, conn, if p.cmd() == b"cp" { b"CP" } else { b"FRAG" });
        }
        b"log" => {
            sink.on_restart_logs();
            send_imple_msg(ctx, sink, conn, b"RESTART LOG");
        }
        b"guildday" if (0..=6).contains(&iv1) => {
            ctx.sess.world.state.guild_day = iv1;
            send_imple_msg(ctx, sink, conn, b"SET GUILD BATTLE DAY");
        }
        b"guildhour" if (0..=23).contains(&iv1) => {
            ctx.sess.world.state.guild_hour = iv1;
            send_imple_msg(ctx, sink, conn, b"SET GUILD BATTLE HOUR");
        }
        b"newbiehour" if (0..=23).contains(&iv1) => {
            ctx.sess.world.state.newbie_hour = iv1;
            send_imple_msg(ctx, sink, conn, b"SET NEWBIE BATTLE HOUR");
        }
        b"weekmode" => {
            if (0..=5).contains(&iv1) {
                ctx.sess.world.state.force_week_mode = iv1;
                ctx.sess.world.state.week_mode = if iv1 == 0 { 5 } else { iv1 - 1 };
                send_imple_msg(ctx, sink, conn, b"FORCE GUILD MODE");
                return true;
            }
            ctx.sess.world.state.force_week_mode = -1;
            send_imple_msg(ctx, sink, conn, b"WEEKLY GUILD MODE");
        }
        b"reloadnpc" => {
            sink.on_read_npc_generator();
            send_imple_msg(ctx, sink, conn, b"RELOADNPC");
        }
        b"reloadguild" => {
            sink.on_read_guild();
            send_imple_msg(ctx, sink, conn, b"RELOADGUILD");
        }
        b"readguildname" => {
            sink.on_initialize_guild_names(ctx.sess.world.guild_names);
            send_imple_msg(ctx, sink, conn, b"READ GUILD NAME");
        }
        b"set" => return handle_level2_set(ctx, sink, conn, p),
        _ => {}
    }
    false
}
