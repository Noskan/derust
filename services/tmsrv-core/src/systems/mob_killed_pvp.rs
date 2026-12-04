//! PvP death rules: EXP Hold loss, RvR points, war/arena checks, PK point changes, and fairies (`MobKilled_PvP.cpp`).

use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, types::Item};

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_client_message, send_etc, send_item};
use crate::entities::{get_cur_kill, get_guilty, get_pk_point, get_tot_kill, set_cur_kill, set_pk_point, set_tot_kill};
use crate::loaders::language::LangArg;
use crate::packets::builders::build_create_mob;
use crate::systems::mob_killed_state::{MobKilledContext, MobKilledSink, cstr_string, decrement_fairy_sanc};
use crate::tables::mob_killed_tables::{
    DD_PK_POINT_MINUS, DN_LOSE_D_EXP, NN_BELOW_LV20_NO_EXP_LOSS, NN_IN_ARENA_NO_EXP_LOSS,
};
use crate::tables::world_tables::{DD_PK_POINT_PLUS, NEXT_LEVEL, NEXT_LEVEL_CELESTIAL};
use crate::tables::{ITEM_PLACE_EQUIP, MAX_GUILDZONE, MAX_LEVEL, MAX_USER, MSG_CREATE_MOB_OPCODE};
use crate::world::{get_arena, get_village};

fn compute_pvp_delta_exp(ctx: &MobKilledContext<'_, '_, '_>, target: usize, tlevel: i32) -> u32 {
    let cm = ctx.spawn.world.mobs[target].extra.class_master;
    let tbl = if cm == CLASS_MASTER_MORTAL || cm == CLASS_MASTER_ARCH {
        &NEXT_LEVEL
    } else {
        &NEXT_LEVEL_CELESTIAL
    };
    let cur_exp = tbl[tlevel as usize] as u32;
    let next_exp = tbl[(tlevel + 1) as usize] as u32;
    let alpha = next_exp.wrapping_sub(cur_exp);
    let div = match tlevel {
        250.. => 100,
        200..=249 => 85,
        150..=199 => 70,
        100..=149 => 55,
        90..=99 => 50,
        80..=89 => 45,
        70..=79 => 40,
        60..=69 => 35,
        50..=59 => 30,
        40..=49 => 25,
        30..=39 => 22,
        _ => 20,
    };
    (alpha / div).min(150_000)
}

fn check_same_clan_and_war(ctx: &MobKilledContext<'_, '_, '_>, target: usize, conn: usize) -> (bool, bool, u32) {
    let killed_clan = ctx.spawn.world.mobs[target].mob.clan;
    let killer_clan = ctx.spawn.world.mobs[conn].mob.clan;
    let same_clan = (killed_clan == 7 && killer_clan == 8) || (killed_clan == 8 && killer_clan == 7);

    let killed_guild = usize::from(ctx.spawn.world.mobs[target].mob.guild);
    let killer_guild = usize::from(ctx.spawn.world.mobs[conn].mob.guild);
    let war_tbl = ctx.spawn.world.guild_war;
    let mut at_war = killed_guild > 0
        && killed_guild < war_tbl.len()
        && killer_guild > 0
        && killer_guild < war_tbl.len()
        && usize::from(war_tbl[killed_guild]) == killer_guild
        && usize::from(war_tbl[killer_guild]) == killed_guild;

    let kx = ctx.spawn.world.mobs[target].target_x / 128;
    let ky = ctx.spawn.world.mobs[target].target_y / 128;
    if ctx.spawn.world.castle_state != 0 && kx == 8 && ky == 13 {
        at_war = true;
    }
    if ctx.spawn.world.rvr_state != 0 || ctx.spawn.war_tower.gtorre_state != 0 {
        at_war = true;
    }
    let scale = if ctx.state.test_server != 0 { 3 } else { 6 };
    (same_clan, at_war, scale)
}

fn send_create_mob_broadcast(ctx: &mut MobKilledContext<'_, '_, '_>, sink: &mut dyn MobKilledSink, id: usize) {
    let (cm, _) = build_create_mob(
        ctx.spawn.world.mobs,
        id,
        ctx.spawn.world.current_time,
        ctx.spawn.br_state,
    );
    let mut raw = cm.encode(MSG_CREATE_MOB_OPCODE);
    let (tx, ty) = (ctx.spawn.world.mobs[id].target_x, ctx.spawn.world.mobs[id].target_y);
    grid_multicast_pos(ctx.spawn.world, sink, tx, ty, &mut raw, 0);
}

#[allow(clippy::too_many_arguments)]
fn apply_open_field_pvp(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
    tlevel: i32,
    mut deltaexp: u32,
    same_clan: bool,
    at_war: bool,
) {
    let (mut killer_curkill, mut killer_totkill) = (
        get_cur_kill(ctx.spawn.world.mobs, conn),
        get_tot_kill(ctx.spawn.world.mobs, conn),
    );
    let mut killer_pkpoint = get_pk_point(ctx.spawn.world.mobs, conn);
    let mut killed_pkpoint = get_pk_point(ctx.spawn.world.mobs, target);
    let killed_guilty = get_guilty(ctx.spawn.world.mobs, target);
    let killed_curkill = get_cur_kill(ctx.spawn.world.mobs, target);

    if ctx.state.test_server != 0 {
        deltaexp /= 4;
    }
    if same_clan {
        deltaexp = deltaexp.wrapping_add((killed_curkill as u32).wrapping_mul(deltaexp) / 4);
    }
    deltaexp = deltaexp.min(30_000);

    let newbie = ctx.spawn.world.newbie_event_server;
    let target_cm = ctx.spawn.world.mobs[target].extra.class_master;
    if (tlevel >= 35 || target_cm != CLASS_MASTER_MORTAL) && newbie == 0 {
        if conn < MAX_USER || ctx.state.dead_point != 0 {
            let cur_exp = ctx.spawn.world.mobs[target].mob.exp;
            let add_hold = if cur_exp > i64::from(deltaexp) {
                deltaexp
            } else {
                cur_exp as u32
            };
            ctx.spawn.world.mobs[target].extra.hold =
                (ctx.spawn.world.mobs[target].extra.hold as u32).wrapping_add(add_hold) as i32;
        }
        if ctx.state.dead_point != 0 || conn < MAX_USER {
            let msg = ctx
                .spawn
                .world
                .lang
                .format(DN_LOSE_D_EXP, &[LangArg::Int(deltaexp as i32)]);
            send_client_message(ctx.spawn.world, sink, target, &msg);
            send_etc(ctx.spawn.world, sink, target);
        }
    } else if i32::from(ctx.spawn.world.mobs[target].mob.current_score.level) < ctx.state.free_exp
        && target_cm == CLASS_MASTER_MORTAL
        && newbie == 0
        && let Some(raw) = ctx.spawn.world.lang.get_raw(NN_BELOW_LV20_NO_EXP_LOSS)
    {
        let msg = raw.to_vec();
        send_client_message(ctx.spawn.world, sink, target, &msg);
    }

    if same_clan {
        send_etc(ctx.spawn.world, sink, conn);
        killer_curkill += 1;
        set_cur_kill(ctx.spawn.world.mobs, conn, killer_curkill);
        killer_totkill += 1;
        set_tot_kill(ctx.spawn.world.mobs, conn, killer_totkill);

        if !at_war && killed_guilty == 0 && newbie == 0 {
            let lost_pk = if killed_guilty > 0 {
                0
            } else {
                (3 * killed_pkpoint / -20).clamp(-9, 0)
            };
            killer_pkpoint += lost_pk;
            set_pk_point(ctx.spawn.world.mobs, conn, killer_pkpoint);
            let msg = ctx.spawn.world.lang.format(
                DD_PK_POINT_MINUS,
                &[LangArg::Int(killer_pkpoint - 75), LangArg::Int(lost_pk)],
            );
            send_client_message(ctx.spawn.world, sink, conn, &msg);
        }

        let (tx, ty) = (
            ctx.spawn.world.mobs[target].target_x,
            ctx.spawn.world.mobs[target].target_y,
        );
        if (1017..=1290).contains(&tx) && (1911..=2183).contains(&ty) {
            if ctx.spawn.world.mobs[target].mob.clan == 7 {
                ctx.spawn.world.mobs[target].mob.current_score.hp = 2;
                let rx = 1061 + (i32::from(ctx.spawn.rng.next_u16()) % 2);
                let ry = 2129 + (i32::from(ctx.spawn.rng.next_u16()) % 2);
                sink.on_do_teleport(target, rx, ry);
                ctx.state.rvr_red_point += 1;
            } else if ctx.spawn.world.mobs[target].mob.clan == 8 {
                ctx.spawn.world.mobs[target].mob.current_score.hp = 2;
                let rx = 1237 + (i32::from(ctx.spawn.rng.next_u16()) % 2);
                let ry = 1966 + (i32::from(ctx.spawn.rng.next_u16()) % 2);
                sink.on_do_teleport(target, rx, ry);
                ctx.state.rvr_blue_point += 1;
            }
        }
    } else if !at_war && newbie == 0 {
        let mut lost_pk = if killed_guilty > 0 {
            0
        } else {
            (3 * killed_pkpoint / -25).clamp(-9, 0)
        };
        let t_cape = ctx.spawn.world.mobs[target].mob.equip[15].index;
        let k_cape = ctx.spawn.world.mobs[conn].mob.equip[15].index;
        if t_cape == 548 || t_cape == 549 || k_cape == 548 || k_cape == 549 {
            lost_pk *= 3;
        }
        killer_pkpoint += lost_pk;
        set_pk_point(ctx.spawn.world.mobs, conn, killer_pkpoint);
        if lost_pk != 0 {
            let msg = ctx.spawn.world.lang.format(
                DD_PK_POINT_MINUS,
                &[LangArg::Int(killer_pkpoint - 75), LangArg::Int(-lost_pk)],
            );
            send_client_message(ctx.spawn.world, sink, conn, &msg);
        }
    }

    send_create_mob_broadcast(ctx, sink, conn);
    if same_clan {
        set_cur_kill(ctx.spawn.world.mobs, target, 0);
    }
    if killed_pkpoint < 75 && !at_war && conn < MAX_USER {
        killed_pkpoint += 1;
        set_pk_point(ctx.spawn.world.mobs, target, killed_pkpoint);
        let msg = ctx
            .spawn
            .world
            .lang
            .format(DD_PK_POINT_PLUS, &[LangArg::Int(killed_pkpoint - 75), LangArg::Int(1)]);
        send_client_message(ctx.spawn.world, sink, target, &msg);
    }
    send_create_mob_broadcast(ctx, sink, target);

    let k_lv = ctx.spawn.world.mobs[conn].mob.current_score.level;
    let t_lv = ctx.spawn.world.mobs[target].mob.current_score.level;
    let log_str = format!(
        "etc PK killer:{}({},{}) killed:{}({},{}) kingdom:{} war:{}",
        cstr_string(&ctx.spawn.world.mobs[conn].mob.mob_name),
        k_lv,
        killer_pkpoint,
        cstr_string(&ctx.spawn.world.mobs[target].mob.mob_name),
        t_lv,
        killed_pkpoint,
        i32::from(same_clan),
        i32::from(at_war)
    );
    sink.on_user_log(&log_str, "-system", 0);
}

/// Applies PvP death consequences (EXP loss/arena, SameClan/AtWar, PK recovery, 10x/20x fairy) (`ProcessMobKilledPvP`).
pub fn process_mob_killed_pvp(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    target: usize,
    conn: usize,
    sm: &mut [u8],
) {
    let tlevel = i32::from(ctx.spawn.world.mobs[target].mob.base_score.level);
    if !(0..=MAX_LEVEL).contains(&tlevel) {
        return;
    }

    let mut deltaexp = compute_pvp_delta_exp(ctx, target, tlevel);
    let killed_pkpoint = get_pk_point(ctx.spawn.world.mobs, target);
    deltaexp = deltaexp.wrapping_mul(if killed_pkpoint > 10 && killed_pkpoint <= 25 {
        3
    } else {
        5
    });

    let (same_clan, at_war) = if conn < MAX_USER {
        let (sc, aw, div) = check_same_clan_and_war(ctx, target, conn);
        deltaexp /= div;
        (sc, aw)
    } else {
        (false, false)
    };

    let (tx, ty) = (
        ctx.spawn.world.mobs[target].target_x,
        ctx.spawn.world.mobs[target].target_y,
    );
    grid_multicast_pos(ctx.spawn.world, sink, tx, ty, sm, 0);

    let arena = get_arena(tx, ty);
    let village = get_village(tx, ty);
    let zone_unk = (tx / 128) == 1 && (ty / 128) == 31;

    if arena != 5 || village != 5 || zone_unk {
        if let Some(raw) = ctx.spawn.world.lang.get_raw(NN_IN_ARENA_NO_EXP_LOSS) {
            let msg = raw.to_vec();
            send_client_message(ctx.spawn.world, sink, target, &msg);
        }
        // Replaces unsafe `fopen("TesteDie.txt", "a+")` NULL-deref UB with structured safe logging.
        if arena == 5 && village != 5 {
            sink.on_log(&format!(
                "etc,pvp_village_death killer={} killed={} conn={conn} target={target} x={tx} y={ty}",
                cstr_string(&ctx.spawn.world.mobs[conn].mob.mob_name),
                cstr_string(&ctx.spawn.world.mobs[target].mob.mob_name),
            ));
        }
        if (0..MAX_GUILDZONE as i32).contains(&arena) {
            let mut item = Item::empty();
            item.index = 431;
            sink.on_set_item_bonus(&mut item, 0, 0, 0);
            let rot = i32::from(ctx.spawn.rng.next_u16()) % 4;
            sink.on_create_item(tx, ty, &item, rot, 1);
        }
    } else {
        apply_open_field_pvp(ctx, sink, target, conn, tlevel, deltaexp, same_clan, at_war);
    }

    let eq13_idx = ctx.spawn.world.mobs[target].mob.equip[13].index;
    if eq13_idx == 753 || eq13_idx == 1726 {
        decrement_fairy_sanc(&mut ctx.spawn.world.mobs[target].mob.equip[13]);
        let eq13 = ctx.spawn.world.mobs[target].mob.equip[13];
        send_item(ctx.spawn.world, sink, target, ITEM_PLACE_EQUIP, 13, &eq13);
    }
}
