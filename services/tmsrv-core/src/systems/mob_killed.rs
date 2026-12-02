//! Top-level combat death orchestrator (`server/tmsrv/systems/MobKilled.cpp`).

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_chat, send_client_message, send_emotion, send_equip, send_item, send_score};
use crate::packets::builders::build_create_mob;
use crate::packets::send_packets::encode_cnf_mob_kill;
use crate::systems::mob_killed_drops::process_mob_killed_drops;
use crate::systems::mob_killed_exp::process_mob_killed_exp;
use crate::systems::mob_killed_pvp::process_mob_killed_pvp;
use crate::systems::mob_killed_state::{MobKilledContext, MobKilledSink, decrement_fairy_sanc};
use crate::systems::mount::mount_process;
use crate::systems::spawn::delete_mob;
use crate::tables::mob_killed_tables::NN_MOUNT_LEVEL;
use crate::tables::{
    ESCENE_FIELD, ITEM_PLACE_EQUIP, MAX_LEVEL, MAX_MOB, MAX_USER, MOB_EMPTY, MSG_CNF_MOB_KILL_OPCODE,
    MSG_CREATE_MOB_OPCODE, USER_PLAY,
};

fn handle_protected_revive(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
) {
    let max_hp = ctx.spawn.world.mobs[target].mob.current_score.max_hp;
    ctx.spawn.world.mobs[target].mob.current_score.hp = max_hp;
    if target < MAX_USER {
        sink.on_set_req_hp(ctx.spawn.world.users, ctx.spawn.world.mobs, target);
    }
    let (cm, _) = build_create_mob(
        ctx.spawn.world.mobs,
        target,
        ctx.spawn.world.current_time,
        ctx.spawn.br_state,
    );
    let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
    let (tx, ty) = (
        ctx.spawn.world.mobs[target].target_x,
        ctx.spawn.world.mobs[target].target_y,
    );
    grid_multicast_pos(ctx.spawn.world, sink, tx, ty, &mut raw, 0);
    send_score(ctx.spawn.world, sink, conn);
}

fn handle_nyerds_save(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
) {
    decrement_fairy_sanc(&mut ctx.spawn.world.mobs[target].mob.equip[13]);
    // Fixes C++ off-by-one `target <= MAX_USER` OOB read on `pUser[MAX_USER]`.
    if target > 0 && target < MAX_USER {
        let eq13 = ctx.spawn.world.mobs[target].mob.equip[13];
        send_item(ctx.spawn.world, sink, target, ITEM_PLACE_EQUIP, 13, &eq13);
        send_emotion(ctx.spawn.world, sink, target, 14, 2);
    }
    send_equip(ctx.spawn.world, sink, target, 0);
    handle_protected_revive(ctx, sink, target, conn);
}

fn handle_crias_mount_exp(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
) {
    let summoner = ctx.spawn.world.mobs[conn].summoner;
    if summoner <= 0 || (summoner as usize) >= MAX_USER {
        return;
    }
    let su = summoner as usize;
    if ctx.spawn.world.users.get(su).is_none_or(|u| u.mode == MOB_EMPTY)
        || ctx.spawn.world.mobs.get(su).is_none_or(|m| m.mode == MOB_EMPTY)
    {
        return;
    }
    let m_idx = ctx.spawn.world.mobs[su].mob.equip[14].index;
    if !(2330..2390).contains(&m_idx) {
        return;
    }
    let xp = ctx.spawn.world.mobs[su].mob.equip[14].effects[1].effect;
    let growth = ctx.spawn.world.mobs[su].mob.equip[14].effects[2].value;
    let threshold = xp.wrapping_add(match m_idx {
        2330 => 25,
        2331 => 35,
        2332 => 45,
        2333 => 55,
        2334 => 65,
        2335 => 75,
        _ => 100,
    });
    let target_lv = i32::from(ctx.spawn.world.mobs[target].mob.current_score.level);
    if i32::from(xp) >= target_lv || xp >= 100 {
        return;
    }
    let next_growth = growth.wrapping_add(1);
    if next_growth < threshold {
        ctx.spawn.world.mobs[su].mob.equip[14].effects[2].value = next_growth;
        let eq14 = ctx.spawn.world.mobs[su].mob.equip[14];
        send_item(ctx.spawn.world, sink, su, ITEM_PLACE_EQUIP, 14, &eq14);
        return;
    }
    ctx.spawn.world.mobs[su].mob.equip[14].effects[2].value = 1;
    ctx.spawn.world.mobs[su].mob.equip[14].effects[1].effect = xp.wrapping_add(1);
    if let Some(txt) = ctx.spawn.world.lang.get_raw(NN_MOUNT_LEVEL) {
        let msg = txt.to_vec();
        send_client_message(ctx.spawn.world, sink, su, &msg);
    }
    let eq14 = ctx.spawn.world.mobs[su].mob.equip[14];
    send_item(ctx.spawn.world, sink, su, ITEM_PLACE_EQUIP, 14, &eq14);
    mount_process(ctx.spawn.world, ctx.spawn.world.item_list, sink, su, None);
}

/// Orchestrates mob or player death (Nyerds, mount Crias, PvE EXP, drops, PvP) (`MobKilled.cpp::MobKilled`).
pub fn mob_killed(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    mut conn: usize,
    pos_x: i32,
    pos_y: i32,
) {
    if conn == 0
        || conn >= MAX_MOB
        || target == 0
        || target >= MAX_MOB
        || conn >= ctx.spawn.world.mobs.len()
        || target >= ctx.spawn.world.mobs.len()
        || ctx.spawn.world.mobs[target].mode == MOB_EMPTY
    {
        return;
    }

    if ctx.spawn.world.mobs[target].mob.current_score.level >= 1000 {
        handle_protected_revive(ctx, sink, target, conn);
        return;
    }

    if ctx.spawn.world.mobs[target].mob.equip[13].index == 769
        && ctx.spawn.world.rvr_state == 0
        && ctx.spawn.war_tower.gtorre_state == 0
        && ctx.spawn.world.castle_state == 0
    {
        handle_nyerds_save(ctx, sink, target, conn);
        return;
    }

    if ctx.spawn.world.castle_state > 1
        && ctx.spawn.world.mobs[target].target_x == 1046
        && ctx.spawn.world.mobs[target].target_y == 1690
        && target < MAX_USER
    {
        sink.on_do_teleport(target, 1066, 1717);
        return;
    }

    let face = ctx.spawn.world.mobs[conn].mob.equip[0].index;
    if conn >= MAX_USER
        && ctx.spawn.world.mobs[conn].mob.clan == 4
        && (315..=345).contains(&face)
        && target > MAX_USER
        && ctx.spawn.world.mobs[target].mob.clan != 4
    {
        handle_crias_mount_exp(ctx, sink, target, conn);
    }

    let mut sm = encode_cnf_mob_kill(
        MSG_CNF_MOB_KILL_OPCODE,
        ESCENE_FIELD,
        ctx.spawn.world.current_time,
        0,
        target as u16,
        conn as u16,
        0,
    );
    ctx.spawn.world.mobs[target].mob.current_score.hp = 0;

    let mut leader = ctx.spawn.world.mobs[conn].leader;
    if leader == 0 {
        leader = conn as i32;
    }

    if conn >= MAX_USER && ctx.spawn.world.mobs[conn].mob.clan == 4 {
        let summoner = ctx.spawn.world.mobs[conn].summoner;
        if summoner <= 0
            || (summoner as usize) >= MAX_USER
            || ctx.spawn.world.users[summoner as usize].mode != USER_PLAY
        {
            let (tx, ty) = (
                ctx.spawn.world.mobs[target].target_x,
                ctx.spawn.world.mobs[target].target_y,
            );
            grid_multicast_pos(ctx.spawn.world, sink, tx, ty, &mut sm, 0);
            if target > MAX_USER {
                delete_mob(ctx.spawn, sink, target, 1);
            }
            return;
        }
        conn = summoner as usize;
    }

    if target >= MAX_USER || i32::from(ctx.spawn.world.mobs[target].mob.base_score.level) > MAX_LEVEL + 5 {
        if target >= MAX_USER || i32::from(ctx.spawn.world.mobs[target].mob.base_score.level) <= MAX_LEVEL {
            if conn < MAX_USER && ctx.spawn.world.mobs[target].mob.clan != 4 {
                if process_mob_killed_exp(ctx, sink, target, conn, leader) {
                    let gen_idx = ctx.spawn.world.mobs[target].generate_index;
                    let die_say = (usize::from(ctx.spawn.rng.next_u16())) % 4;
                    if gen_idx >= 0
                        && (gen_idx as usize) < ctx.spawn.npc_gen.len()
                        && ctx.spawn.world.mobs[target].leader == 0
                    {
                        let act = ctx.spawn.npc_gen[gen_idx as usize].entry.die_action[die_say];
                        if act[0] != 0 {
                            send_chat(ctx.spawn.world, sink, target, &act);
                        }
                    }
                    let (tx, ty) = (
                        ctx.spawn.world.mobs[target].target_x,
                        ctx.spawn.world.mobs[target].target_y,
                    );
                    grid_multicast_pos(ctx.spawn.world, sink, tx, ty, &mut sm, 0);

                    let killer_clan = ctx.spawn.world.mobs[conn].mob.clan;
                    if killer_clan != 0 && killer_clan != 4 && killer_clan != 7 && killer_clan != 8 {
                        delete_mob(ctx.spawn, sink, target, 1);
                    } else {
                        process_mob_killed_drops(ctx, sink, target, conn, pos_x, pos_y, gen_idx);
                    }
                } else {
                    let (tx, ty) = (
                        ctx.spawn.world.mobs[target].target_x,
                        ctx.spawn.world.mobs[target].target_y,
                    );
                    grid_multicast_pos(ctx.spawn.world, sink, tx, ty, &mut sm, 0);
                    delete_mob(ctx.spawn, sink, target, 1);
                }
            } else {
                let (tx, ty) = (
                    ctx.spawn.world.mobs[target].target_x,
                    ctx.spawn.world.mobs[target].target_y,
                );
                grid_multicast_pos(ctx.spawn.world, sink, tx, ty, &mut sm, 0);
                delete_mob(ctx.spawn, sink, target, 1);
            }
        } else {
            let max_hp = ctx.spawn.world.mobs[target].mob.current_score.max_hp;
            ctx.spawn.world.users[target].req_hp = max_hp;
            sink.on_set_req_hp(ctx.spawn.world.users, ctx.spawn.world.mobs, target);
            ctx.spawn.world.mobs[target].mob.current_score.hp = max_hp;
            send_score(ctx.spawn.world, sink, target);
        }
    } else {
        process_mob_killed_pvp(ctx, sink, target, conn, &mut sm);
    }
}
