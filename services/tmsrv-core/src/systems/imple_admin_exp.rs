//! Water/Nightmare/Global EXP tables and `+kill`/`+mute`/`+kick` handlers (`imple.cpp`).

use crate::systems::imple_state::{
    ImpleContext, ImpleSink, KEFRA_BOSS, NIGHTMARE_RANGE_A, NIGHTMARE_RANGE_M, NIGHTMARE_RANGE_N, NN_CHAT_PROHIBITION,
    NN_NOT_CONNECTED, ParsedImpleCmd, WATER_A_INITIAL, WATER_M_INITIAL, WATER_N_INITIAL, copy_token_name_16,
    imple_get_user_by_name, sanitize_mob_filename, send_imple_lang, send_imple_msg,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::db_message_tables::USER_SELCHAR;
use crate::tables::{MAX_MOB, MAX_USER, NAME_LENGTH, USER_PLAY};

fn save_npc_exp_range(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    range: std::ops::RangeInclusive<usize>,
    xp: i32,
) -> bool {
    let free_exp = ctx.imple.config.free_exp;
    for i in range {
        let Some(entry) = ctx.imple.npc_gen_mobs.get_mut(i) else {
            sink.on_user_log("-system", "fail - save npc", 0);
            return false;
        };
        let fname = sanitize_mob_filename(&entry.leader.mob_name);
        let lv = i32::from(entry.leader.base_score.level);
        entry.leader.exp = if free_exp != 0 {
            i64::from(xp.wrapping_mul(lv) / free_exp)
        } else {
            0
        };
        if !sink.on_save_npc_mob(cstr_bytes(&fname), &entry.leader) {
            sink.on_user_log("-system", "fail - save npc", 0);
            return false;
        }
    }
    true
}

/// Handles `waterexp`, `svexp`, and `nigexp` NPC EXP generator updates.
pub(crate) fn handle_exp_tables(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    let (iv1, iv2) = (p.ival[1] as i32, p.ival[2] as i32);
    match p.cmd() {
        b"waterexp" => {
            let range = if iv1 == 0 {
                WATER_N_INITIAL..=WATER_N_INITIAL + 8
            } else if iv1 == 1 {
                WATER_M_INITIAL..=WATER_N_INITIAL + 8
            } else {
                WATER_A_INITIAL..=WATER_A_INITIAL + 8
            };
            if !save_npc_exp_range(ctx, sink, range, iv2) {
                return true;
            }
            sink.on_read_npc_generator();
            send_imple_msg(ctx, sink, conn, b"WATER EXP CHANGED");
        }
        b"svexp" => {
            let n = ctx.imple.npc_gen_num_list;
            for i in 1..n {
                let Some(entry) = ctx.imple.npc_gen_mobs.get_mut(i) else {
                    sink.on_user_log("-system", "fail - save npc", 0);
                    return true;
                };
                let l_lv = i32::from(entry.leader.base_score.level);
                entry.leader.exp = if l_lv < iv1 || iv1 == 0 {
                    i64::from(iv2)
                } else {
                    i64::from(iv2.wrapping_mul(l_lv) / iv1)
                };
                let l_fname = sanitize_mob_filename(&entry.leader.mob_name);
                if !sink.on_save_npc_mob(cstr_bytes(&l_fname), &entry.leader) {
                    sink.on_user_log("-system", "fail - save npc", 0);
                    return true;
                }
                let f_lv = i32::from(entry.follower.base_score.level);
                entry.follower.exp = if iv1 != 0 {
                    i64::from(iv2.wrapping_mul(f_lv) / iv1)
                } else {
                    0
                };
                let f_fname = sanitize_mob_filename(&entry.follower.mob_name);
                if !sink.on_save_npc_mob(cstr_bytes(&f_fname), &entry.follower) {
                    sink.on_user_log("-system", "fail - save npc", 0);
                    return true;
                }
            }
            sink.on_read_npc_generator();
            send_imple_msg(ctx, sink, conn, b"EXP CHANGED");
        }
        b"nigexp" => {
            let (s, e) = if iv1 == 0 {
                NIGHTMARE_RANGE_N
            } else if iv1 == 1 {
                NIGHTMARE_RANGE_M
            } else {
                NIGHTMARE_RANGE_A
            };
            if !save_npc_exp_range(ctx, sink, s..=e, iv2) {
                return true;
            }
            sink.on_read_npc_generator();
            send_imple_msg(ctx, sink, conn, b"NIGHTMARE EXP CHANGED");
        }
        _ => return false,
    }
    false
}

/// Handles `killkefra`, `kill`, `mute`, `muteall`, `desmuteall`, and `kick`.
pub(crate) fn handle_kill_and_mute(
    ctx: &mut ImpleContext<'_, '_, '_>,
    sink: &mut dyn ImpleSink,
    conn: usize,
    p: &ParsedImpleCmd<'_>,
) -> bool {
    match p.cmd() {
        b"killkefra" => {
            if ctx.sess.world.use_soa
                && let Some(soa) = ctx.soa.as_deref()
            {
                soa.collect_npcs_by_gen(KEFRA_BOSS as i16, &mut ctx.imple.scratch_ids);
                for &mob_id in &ctx.imple.scratch_ids {
                    let mob = usize::from(mob_id);
                    sink.on_mob_killed(mob, conn, 0, 0);
                }
            } else {
                let limit = MAX_MOB.min(ctx.sess.world.mobs.len());
                for (i, mob) in ctx.sess.world.mobs.iter().enumerate().take(limit).skip(MAX_USER) {
                    if mob.generate_index == KEFRA_BOSS {
                        sink.on_mob_killed(i, conn, 0, 0);
                    }
                }
            }
            send_imple_msg(ctx, sink, conn, b"KILLKEFRA");
        }
        b"kill" => {
            let target_name = copy_token_name_16(p.tokens[1], true);
            let needle = cstr_bytes(&target_name);
            if ctx.sess.world.use_soa
                && !needle.is_empty()
                && let Some(soa) = ctx.soa.as_deref()
            {
                soa.collect_npcs_by_name(needle, &mut ctx.imple.scratch_ids);
                for &mob_id in &ctx.imple.scratch_ids {
                    let mob = usize::from(mob_id);
                    ctx.sess.world.mobs[mob].mob.current_score.hp = 0;
                    sink.on_mob_killed(mob, conn, 0, 0);
                }
            } else {
                let limit = MAX_MOB.min(ctx.sess.world.mobs.len());
                for (i, mob) in ctx.sess.world.mobs.iter_mut().enumerate().take(limit).skip(MAX_USER) {
                    if cstr_bytes(&mob.mob.mob_name) == needle {
                        mob.mob.current_score.hp = 0;
                        sink.on_mob_killed(i, conn, 0, 0);
                    }
                }
            }
            send_imple_msg(ctx, sink, conn, b"KILL");
        }
        b"mute" => {
            let mut nbuf = copy_token_name_16(p.tokens[1], false);
            let user = imple_get_user_by_name(ctx, &mut nbuf);
            if user == 0 {
                send_imple_lang(ctx, sink, conn, NN_NOT_CONNECTED);
                return true;
            }
            if ctx.sess.world.users[user].mode != USER_PLAY {
                return true;
            }
            ctx.imple.mute_chat[user] = i32::from(ctx.imple.mute_chat[user] == 0);
            send_imple_msg(ctx, sink, conn, b"MUTE");
            send_imple_lang(ctx, sink, user, NN_CHAT_PROHIBITION);
            return true;
        }
        b"muteall" => {
            let limit = MAX_USER.min(ctx.sess.world.users.len()).min(ctx.imple.mute_chat.len());
            for user in 1..limit {
                if ctx.sess.world.users[user].mode < USER_SELCHAR {
                    return true;
                }
                ctx.imple.mute_chat[user] = 1;
                send_imple_lang(ctx, sink, user, NN_CHAT_PROHIBITION);
            }
            send_imple_msg(ctx, sink, conn, b"MUTE ALL");
            return true;
        }
        b"desmuteall" => {
            let limit = MAX_USER.min(ctx.sess.world.users.len()).min(ctx.imple.mute_chat.len());
            for user in 1..limit {
                if ctx.sess.world.users[user].mode < USER_SELCHAR {
                    return true;
                }
                ctx.imple.mute_chat[user] = 0;
            }
            send_imple_msg(ctx, sink, conn, b"DESMUTE ALL");
            return true;
        }
        b"kick" => {
            if p.tokens[1].is_empty() {
                return true;
            }
            let mut nbuf = copy_token_name_16(p.tokens[1], false);
            nbuf[NAME_LENGTH - 1] = 0;
            nbuf[NAME_LENGTH - 2] = 0;
            let tid = imple_get_user_by_name(ctx, &mut nbuf);
            if tid == 0 {
                send_imple_msg(ctx, sink, conn, b"Can't find user.");
                return true;
            }
            if ctx.sess.world.users[tid].mode != USER_PLAY {
                return true;
            }
            if ctx.sess.world.mobs[tid].mob.current_score.level >= ctx.sess.world.mobs[conn].mob.current_score.level {
                send_imple_msg(ctx, sink, conn, b"Can't kick equal or high level admin");
                return true;
            }
            sink.on_char_log_out(tid);
            sink.on_close_user(tid);
        }
        _ => {}
    }
    false
}
