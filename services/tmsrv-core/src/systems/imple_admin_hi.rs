//! Privilege levels `>= 8` and `>= 3` command handlers for Slice 25 (`imple.cpp:88-644`).

use std::fmt::Write as _;

use dbsrv_core::protocol::types::Item;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_equip, send_etc, send_item, send_score};
use crate::entities::progression::check_get_level;
use crate::packets::builders::build_create_mob;
use crate::systems::imple_admin_gates::handle_set_world_gate;
use crate::systems::imple_state::{
    ImpleContext, ImpleSink, ParsedImpleCmd, StackFmt, TIMER_MIN, apply_item_fields, emit_read_finish,
    format_set_item_log, recompute_mob_score, save_all, send_imple_msg, sync_bill_flags,
};
use crate::tables::effects::EF_SANC;
use crate::tables::{MAX_CARRY, MAX_EQUIP, MSG_CREATE_MOB_OPCODE, NAME_LENGTH};

fn handle_set_player_fields(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    let iv2 = p.ival[2];
    match p.sval1() {
        b"sanc" => {
            for eq in &mut ctx.sess.world.mobs[conn].mob.equip[..8] {
                if eq.index != 0 {
                    eq.effects[0].effect = EF_SANC;
                    eq.effects[0].value = iv2 as u8;
                }
            }
            send_imple_msg(ctx, sink, conn, b"set sanc");
        }
        b"buildhtml" => {
            sink.on_build_list();
            send_imple_msg(ctx, sink, conn, b"html built");
        }
        b"clearquest" => {
            ctx.sess.world.mobs[conn].mob.quest = 0;
            send_imple_msg(ctx, sink, conn, b"set clearquest");
        }
        b"clearskill" => {
            ctx.sess.world.mobs[conn].mob.learned_skill[0] = 0;
            send_imple_msg(ctx, sink, conn, b"set clearskill");
        }
        b"level" => {
            ctx.sess.world.mobs[conn].mob.base_score.level = iv2.min(2010) as i16;
            send_imple_msg(ctx, sink, conn, b"set level");
        }
        b"hp" => {
            let v = iv2 as i32;
            let m = &mut ctx.sess.world.mobs[conn].mob;
            m.base_score.max_hp = v;
            m.base_score.hp = v;
            m.current_score.max_hp = v;
            m.current_score.hp = v;
            send_imple_msg(ctx, sink, conn, b"set hp");
        }
        b"mp" => {
            let v = iv2 as i32;
            let m = &mut ctx.sess.world.mobs[conn].mob;
            m.base_score.max_mp = v;
            m.base_score.mp = v;
            m.current_score.max_mp = v;
            m.current_score.mp = v;
            send_imple_msg(ctx, sink, conn, b"set mp");
        }
        b"ac" => {
            ctx.sess.world.mobs[conn].mob.base_score.ac = iv2 as i32;
            send_imple_msg(ctx, sink, conn, b"set ac");
        }
        b"dam" => {
            ctx.sess.world.mobs[conn].mob.base_score.damage = iv2 as i32;
            send_imple_msg(ctx, sink, conn, b"set dam");
        }
        b"exp" => {
            ctx.sess.world.mobs[conn].mob.exp = p.dval2;
            send_imple_msg(ctx, sink, conn, b"set exp");
            ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
            let use_soa = ctx.sess.world.use_soa;
            let _ = check_get_level(
                &mut ctx.sess.world.mobs[conn],
                conn,
                ctx.sess.world.users,
                &[],
                ctx.sess.world.item_list,
                use_soa,
            );
        }
        b"str" => {
            ctx.sess.world.mobs[conn].mob.base_score.str_stat = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set str");
        }
        b"int" => {
            ctx.sess.world.mobs[conn].mob.base_score.int_stat = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set int");
        }
        b"dex" => {
            ctx.sess.world.mobs[conn].mob.base_score.dex_stat = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set dex");
        }
        b"con" => {
            ctx.sess.world.mobs[conn].mob.base_score.con_stat = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set con");
        }
        b"coin" => {
            ctx.sess.world.mobs[conn].mob.coin = iv2 as i32;
            send_imple_msg(ctx, sink, conn, b"set coin");
        }
        b"merchant" => {
            ctx.sess.world.mobs[conn].mob.merchant = iv2 as u8;
            send_imple_msg(ctx, sink, conn, b"set merchant");
        }
        b"skillbonus" => {
            ctx.sess.world.mobs[conn].mob.skill_bonus = iv2 as u16;
            send_imple_msg(ctx, sink, conn, b"set skillbonus");
        }
        b"special0" => {
            ctx.sess.world.mobs[conn].mob.base_score.special[0] = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set special 0");
        }
        b"special1" => {
            ctx.sess.world.mobs[conn].mob.base_score.special[1] = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set special 1");
        }
        b"special2" => {
            ctx.sess.world.mobs[conn].mob.base_score.special[2] = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set special 2");
        }
        b"special3" => {
            ctx.sess.world.mobs[conn].mob.base_score.special[3] = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set special 3");
        }
        b"scorebonus" => {
            ctx.sess.world.mobs[conn].mob.score_bonus = iv2 as u16;
            send_imple_msg(ctx, sink, conn, b"set scorebonus");
        }
        b"attackrun" => {
            ctx.sess.world.mobs[conn].mob.base_score.attack_run = iv2 as u8;
            send_imple_msg(ctx, sink, conn, b"set AttackRun");
        }
        b"critical" => {
            ctx.sess.world.mobs[conn].mob.critical = iv2 as u8;
            send_imple_msg(ctx, sink, conn, b"set Critical");
        }
        b"learned" => {
            let learn = 1u32 << (iv2 % 24);
            let mut s = StackFmt::new();
            let _ = write!(s, "{}", learn as i32);
            send_imple_msg(ctx, sink, conn, s.as_bytes());
        }
        b"special" => {
            ctx.sess.world.mobs[conn].mob.special_bonus = iv2 as u16;
            send_imple_msg(ctx, sink, conn, b"set Special");
        }
        b"classmaster" => {
            ctx.sess.world.mobs[conn].extra.class_master = iv2 as i16;
            send_imple_msg(ctx, sink, conn, b"set classmaster");
        }
        b"reloadfile" => {
            sink.on_reload_files();
            send_imple_msg(ctx, sink, conn, b"SET RELOAD FILE");
        }
        b"clearcarry" => {
            for i in 0..(MAX_CARRY - 4) {
                ctx.sess.world.mobs[conn].mob.carry[i] = Item::empty();
                let it = ctx.sess.world.mobs[conn].mob.carry[i];
                ctx.sess
                    .world
                    .with_dispatch(|w| send_item(w, sink, conn, 1, i as i32, &it));
            }
            send_imple_msg(ctx, sink, conn, b"SET CLEAR CARRY");
        }
        b"item" => {
            let mut it = Item::empty();
            apply_item_fields(&mut it, iv2 as i16, &p.ival);
            let _ = sink.on_put_item(conn, &it, true);
            send_imple_msg(ctx, sink, conn, b"SET ITEM CARRY");
            let line = format_set_item_log(&ctx.sess.world.mobs[conn].mob.mob_name, "Set Item Carry", &it);
            let ip = ctx.sess.world.users[conn].ip;
            let tag = String::from_utf8_lossy(line.as_bytes());
            sink.on_user_log("-system", &tag, ip);
        }
        b"noatum" => {
            ctx.sess.world.state.castle_server = 1;
            ctx.sess.world.state.castle_state = 1;
            send_imple_msg(ctx, sink, conn, b"SET NOATUM WAR");
        }
        _ => return handle_set_world_gate(ctx, sink, conn, p),
    }
    false
}

/// Executes `if (level >= 8)` administrative tier (`imple.cpp:88-567`). Returns `true` on early exit.
pub(crate) fn process_imple_level8(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    level: i32,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    if level < 8 || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return false;
    }
    match p.cmd() {
        b"set" => {
            if handle_set_player_fields(ctx, sink, conn, p) {
                return true;
            }
            let iv1 = p.ival[1];
            if (1..=MAX_EQUIP as u32).contains(&iv1) {
                let slot = (iv1 - 1) as usize;
                apply_item_fields(
                    &mut ctx.sess.world.mobs[conn].mob.equip[slot],
                    p.ival[2] as i16,
                    &p.ival,
                );
                let it = ctx.sess.world.mobs[conn].mob.equip[slot];
                let line = format_set_item_log(&ctx.sess.world.mobs[conn].mob.mob_name, "Set Item Equip", &it);
                let ip = ctx.sess.world.users[conn].ip;
                let tag = String::from_utf8_lossy(line.as_bytes());
                sink.on_user_log("-system", &tag, ip);
            }
            recompute_mob_score(ctx, conn);
            ctx.sess.world.with_dispatch(|w| {
                send_equip(w, sink, conn, conn);
                send_score(w, sink, conn);
                send_etc(w, sink, conn);
            });
            for j in 0..MAX_EQUIP {
                let eq = ctx.sess.world.mobs[conn].mob.equip[j];
                ctx.sess
                    .world
                    .with_dispatch(|w| send_item(w, sink, conn, 0, j as i32, &eq));
            }
        }
        b"save" if conn != 0 => {
            recompute_mob_score(ctx, conn);
            let mob_copy = ctx.sess.world.mobs[conn].mob.clone();
            if !sink.on_save_npc_mob(p.sval1(), &mob_copy) {
                send_imple_msg(ctx, sink, conn, b"fail - save file");
                return true;
            }
            let mut msg = StackFmt::new();
            let _ = write!(msg, "npc: {} saved", String::from_utf8_lossy(p.sval1()));
            send_imple_msg(ctx, sink, conn, msg.as_bytes());
        }
        b"read" if conn != 0 => {
            let Some(loaded) = sink.on_read_npc_mob(p.sval1()) else {
                send_imple_msg(ctx, sink, conn, b"fail - open file");
                return true;
            };
            ctx.sess.world.mobs[conn].mob = loaded;
            let mut msg = StackFmt::new();
            let _ = write!(msg, "npc: {} read.", String::from_utf8_lossy(p.sval1()));
            send_imple_msg(ctx, sink, conn, msg.as_bytes());
            emit_read_finish(ctx, sink, conn, p.sval1());
        }
        b"name" if conn != 0 => {
            let src = p.sval1();
            let mob_name = {
                let m = &mut ctx.sess.world.mobs[conn].mob.mob_name;
                m.fill(0);
                let copy_n = src.len().min(NAME_LENGTH - 1);
                m[..copy_n].copy_from_slice(&src[..copy_n]);
                *m
            };
            if let Some(soa) = ctx.soa.as_deref_mut() {
                soa.update_user_mob_name(conn, &mob_name);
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
            send_imple_msg(ctx, sink, conn, b"set name");
        }
        _ => {}
    }
    false
}

/// Executes `if (level >= 3)` administrative tier (`imple.cpp:568-644`). Returns `true` on early exit.
pub(crate) fn process_imple_level3(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    level: i32,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    if level < 3 {
        return false;
    }
    match p.cmd() {
        b"timer" => {
            if p.ival[1] < 5000 {
                send_imple_msg(ctx, sink, conn, b"SET TIMER can't be less than 5 sec");
                return true;
            }
            sink.on_set_timer(TIMER_MIN, p.ival[1]);
            send_imple_msg(ctx, sink, conn, b"SET TIMER");
        }
        b"saveall" => {
            save_all(ctx, sink);
            send_imple_msg(ctx, sink, conn, b"SAVEALL");
        }
        b"decay" => send_imple_msg(ctx, sink, conn, b"set decay"),
        b"set" => {
            let val = p.ival[2] as i32;
            match p.sval1() {
                b"billmode" => {
                    if (val == 2 || val == 3) && !ctx.imple.bill_sock_connected {
                        send_imple_msg(ctx, sink, conn, b"not connected to billing server.+billconnect first");
                        return true;
                    }
                    ctx.imple.config.billing = val;
                    sync_bill_flags(ctx);
                    send_imple_msg(ctx, sink, conn, b"set billing");
                    sink.on_write_game_config(&ctx.imple.config);
                }
                b"billfree" => {
                    ctx.imple.config.free_exp = val;
                    sync_bill_flags(ctx);
                    send_imple_msg(ctx, sink, conn, b"SET FREE LEVEL");
                    sink.on_write_game_config(&ctx.imple.config);
                }
                b"charselbill" => {
                    ctx.imple.config.char_sel_bill = val;
                    sync_bill_flags(ctx);
                    send_imple_msg(ctx, sink, conn, b"SET CHARSELL BILL");
                    sink.on_write_game_config(&ctx.imple.config);
                }
                b"potioncount" => {
                    ctx.imple.config.potion_count = val;
                    send_imple_msg(ctx, sink, conn, b"SET POTIONCOUNT BILL");
                    sink.on_write_game_config(&ctx.imple.config);
                }
                b"potiondelay" => {
                    ctx.imple.config.potion_delay = val;
                    send_imple_msg(ctx, sink, conn, b"SET POTIONDELAY");
                    sink.on_write_game_config(&ctx.imple.config);
                }
                b"partybonus" => {
                    ctx.imple.config.party_bonus = val;
                    send_imple_msg(ctx, sink, conn, b"SET PARTYBONUS");
                    sink.on_write_game_config(&ctx.imple.config);
                }
                b"guildboard" => {
                    ctx.imple.config.guild_board = val;
                    send_imple_msg(ctx, sink, conn, b"SET PARTYBONUS");
                    sink.on_write_game_config(&ctx.imple.config);
                }
                _ => {}
            }
        }
        _ => {}
    }
    false
}
