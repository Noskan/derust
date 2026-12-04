//! Area user counting, war/environmental damage, town recall, and guild/server summons (`WorldEventSystem.cpp`).

use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::grid_multicast::{grid_multicast_move, grid_multicast_pos};
use crate::dispatch::unicast::send_client_message;
use crate::packets::MSG_ACTION_SIZE;
use crate::packets::builders::build_action;
use crate::packets::send_packets::encode_set_hp_dam;
use crate::systems::world_event_state::{
    WorldEventContext, WorldEventSink, for_each_play_user, for_each_play_user_mut,
};
use crate::tables::world_event_tables::NN_3RD_VILLAGE_LIMIT;
use crate::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_USER, MOB_EMPTY, MSG_ACTION_OPCODE, MSG_SET_HP_DAM_OPCODE, NAME_LENGTH,
};
use crate::world::get_village;

struct DamageSpec {
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    skip_clan: Option<i8>,
    fraction_tenth: bool,
}

struct SummonSpec {
    guild: i32,
    tx: i32,
    ty: i32,
    max_summon: i32,
    village: i32,
    check_mortal: bool,
}

/// Counts living `USER_PLAY` players in `(x1..=x2, y1..=y2)` and copies the last name (`GetUserInArea`).
pub fn get_user_in_area(
    ctx: &WorldEventContext<'_>,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    out_mob_name: &mut [u8; NAME_LENGTH],
) -> i32 {
    let mut count = 0i32;
    for_each_play_user(ctx, |i| {
        if ctx.mobs[i].mode == MOB_EMPTY {
            return;
        }
        let (tx, ty) = (ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        if tx >= x1 && tx <= x2 && ty >= y1 && ty <= y2 {
            out_mob_name.copy_from_slice(&ctx.mobs[i].mob.mob_name[..NAME_LENGTH]);
            count += 1;
        }
    });
    count
}

fn apply_rect_damage(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, spec: DamageSpec) {
    for_each_play_user_mut(ctx, |ctx, i| {
        if ctx.mobs[i].mob.current_score.hp <= 0 {
            return;
        }
        let (tx, ty) = (ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        if tx < spec.x1 || tx > spec.x2 || ty < spec.y1 || ty > spec.y2 {
            return;
        }
        if let Some(clan) = spec.skip_clan
            && ctx.mobs[i].mob.clan == clan
        {
            return;
        }
        let hp = ctx.mobs[i].mob.current_score.hp;
        let mut dam_base = if spec.fraction_tenth {
            ctx.mobs[i].mob.current_score.max_hp / 10
        } else {
            2000
        };
        if hp < dam_base {
            dam_base = hp - 1;
        }
        let mut dam = hp - dam_base;
        if hp < dam_base {
            dam = hp;
        }
        if hp < 1 {
            dam = 1;
        }
        let req_hp = dam - ctx.mobs[i].mob.current_score.hp;
        ctx.mobs[i].mob.current_score.hp = dam;
        ctx.users[i].req_hp = dam;
        sink.on_set_req_hp(ctx.users, ctx.mobs, i);
        sink.on_set_req_mp(ctx.users, ctx.mobs, i);

        let mut pkt = encode_set_hp_dam(MSG_SET_HP_DAM_OPCODE, i as i16, ctx.state.current_time, dam, req_hp);
        ctx.with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, &mut pkt, 0));
    });
}

/// Deals up to `2000` environmental damage to players inside `(x1..=x2, y1..=y2)` (`SendDamage`).
pub fn send_damage(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, x1: i32, y1: i32, x2: i32, y2: i32) {
    apply_rect_damage(
        ctx,
        sink,
        DamageSpec {
            x1,
            y1,
            x2,
            y2,
            skip_clan: None,
            fraction_tenth: false,
        },
    );
}

/// Deals 10% MaxHP damage to players inside `(x1..=x2, y1..=y2)` whose clan differs from `clan` (`SendDamageKingdom`).
pub fn send_damage_kingdom(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    clan: i32,
) {
    apply_rect_damage(
        ctx,
        sink,
        DamageSpec {
            x1,
            y1,
            x2,
            y2,
            skip_clan: Some(clan as i8),
            fraction_tenth: true,
        },
    );
}

/// Deals `SendDamage` if neither `Pista[4].Party[0..2]` leader stands in `[x1..x2, y1..y2)` (`SendDamageLeader`).
pub fn send_damage_leader(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
) {
    let l0 = i32::from(ctx.pista[4].party[0].leader_id);
    let l1 = i32::from(ctx.pista[4].party[1].leader_id);
    let has_leader = if ctx.use_soa {
        [l0, l1].into_iter().any(|lid| {
            lid > 0 && (lid as usize) < MAX_USER && (lid as usize) < ctx.mobs.len() && {
                let (lx, ly) = (ctx.mobs[lid as usize].target_x, ctx.mobs[lid as usize].target_y);
                (x1..x2).contains(&lx)
                    && (y1..y2).contains(&ly)
                    && (0..MAX_GRIDX as i32).contains(&lx)
                    && (0..MAX_GRIDY as i32).contains(&ly)
                    && i32::from(ctx.mob_grid.get(lx, ly)) == lid
            }
        })
    } else {
        let mut found = false;
        'scan: for x in x1..x2 {
            for y in y1..y2 {
                if x < 0 || x >= MAX_GRIDX as i32 || y < 0 || y >= MAX_GRIDY as i32 {
                    continue;
                }
                let tmob = i32::from(ctx.mob_grid.get(x, y));
                if tmob > 0 && tmob < MAX_USER as i32 && (tmob == l0 || tmob == l1) {
                    found = true;
                    break 'scan;
                }
            }
        }
        found
    };
    if !has_leader {
        send_damage(ctx, sink, x1, y1, x2, y2);
    }
}

fn summon_guild_impl(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, mut spec: SummonSpec) {
    if spec.guild <= 0 {
        return;
    }
    let mut summons = 0i32;
    let mut done = false;
    for_each_play_user_mut(ctx, |ctx, i| {
        if done
            || ctx.mobs[i].mode == MOB_EMPTY
            || i32::from(ctx.mobs[i].mob.guild) != spec.guild
            || ctx.users[i].only_trade != 0
        {
            return;
        }
        let cur_v = get_village(ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        let in_scope = if spec.check_mortal {
            (spec.village != 0 && spec.village != 1 && spec.village != 3) || cur_v == spec.village
        } else {
            !(1..=3).contains(&spec.village) || cur_v == spec.village
        };
        if !in_scope {
            return;
        }
        if spec.check_mortal && spec.village == 2 && ctx.mobs[i].extra.class_master != CLASS_MASTER_MORTAL {
            if let Some(msg) = ctx.lang.get_raw(NN_3RD_VILLAGE_LIMIT).map(<[u8]>::to_vec) {
                ctx.with_dispatch(|w| send_client_message(w, sink, i, &msg));
            }
            return;
        }
        sink.on_do_teleport(i, spec.tx, spec.ty);
        summons += 1;
        if summons == 30 {
            spec.tx += 1;
            spec.ty += 1;
        }
        if summons == 45 {
            spec.tx -= 2;
            spec.ty -= 2;
        }
        if summons >= spec.max_summon {
            done = true;
        }
    });
}

/// Teleports guild members in `village` to `(tx, ty)` (`SummonGuild2`).
pub fn summon_guild2(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    guild: i32,
    tx: i32,
    ty: i32,
    max_summon: i32,
    village: i32,
) {
    summon_guild_impl(
        ctx,
        sink,
        SummonSpec {
            guild,
            tx,
            ty,
            max_summon,
            village,
            check_mortal: false,
        },
    );
}

/// Teleports mortal-limited guild members in `village` to `(tx, ty)` (`SummonGuild`).
pub fn summon_guild(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    guild: i32,
    tx: i32,
    ty: i32,
    max_summon: i32,
    village: i32,
) {
    summon_guild_impl(
        ctx,
        sink,
        SummonSpec {
            guild,
            tx,
            ty,
            max_summon,
            village,
            check_mortal: true,
        },
    );
}

/// Returns player `conn` to town, guild-owned city spawn, or newbie town (`DoRecall`).
pub fn do_recall(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, conn: usize) {
    if conn >= MAX_USER || conn >= ctx.mobs.len() || conn >= ctx.users.len() {
        return;
    }
    let city_id = usize::from((ctx.mobs[conn].mob.merchant & 0xC0) >> 6).min(MAX_GUILDZONE - 1);
    let mut x = (i32::from(ctx.rng.next_u16()) % 15) + ctx.state.guild_zones[city_id].start_x;
    let mut y = (i32::from(ctx.rng.next_u16()) % 15) + ctx.state.guild_zones[city_id].start_y;

    let guild = i32::from(ctx.mobs[conn].mob.guild);
    if guild > 0 {
        for gz in &ctx.state.guild_zones {
            if guild == gz.charge_guild {
                x = gz.guild_start_x;
                y = gz.guild_start_y;
                break;
            }
        }
    }
    if ctx.mobs[conn].extra.class_master == CLASS_MASTER_MORTAL
        && i32::from(ctx.mobs[conn].mob.current_score.level) < ctx.state.free_exp
    {
        x = 2112 + (i32::from(ctx.rng.next_u16()) % 5) - 3;
        y = 2042 + (i32::from(ctx.rng.next_u16()) % 5) - 3;
    }

    let _ = if ctx.use_soa {
        ctx.mob_grid.find_empty_soa(conn as u16, &mut x, &mut y, ctx.heights)
    } else {
        ctx.mob_grid.find_empty(conn as u16, &mut x, &mut y, ctx.heights)
    };
    let mut msg = build_action(&ctx.mobs[conn], conn, x as i16, y as i16, ctx.state.current_time);
    msg.effect = 1;
    let raw: [u8; MSG_ACTION_SIZE] = msg.encode(MSG_ACTION_OPCODE);
    sink.send_one_message(conn, &raw);
    if conn > 0 && ctx.mobs[conn].target_x != 0 {
        let (ox, oy) = (ctx.mobs[conn].target_x, ctx.mobs[conn].target_y);
        let cur = usize::from(ctx.mob_grid.get(ox, oy));
        let (mut cx, mut cy) = (ox, oy);
        if cur != conn && cur != 0 {
            let _ = if ctx.use_soa {
                ctx.mob_grid.find_empty_soa(conn as u16, &mut cx, &mut cy, ctx.heights)
            } else {
                ctx.mob_grid.find_empty(conn as u16, &mut cx, &mut cy, ctx.heights)
            };
            sink.on_user_log("PC do not have his own grid", "-system", 0);
        }
        let dst = usize::from(ctx.mob_grid.get(x, y));
        if !(x == cx && y == cy) && dst != conn && dst != 0 {
            sink.on_user_log("PC step in other mob's grid", "-system", 0);
        }
    }
    ctx.with_dispatch(|w| grid_multicast_move(w, sink, conn, x, y, Some(&raw)));
}

/// Calls `DoGreatTeleport` for all active `USER_PLAY` sessions (`SummonServer`).
pub fn summon_server(ctx: &WorldEventContext<'_>, sink: &mut dyn WorldEventSink, tx: i32, ty: i32) {
    for_each_play_user(ctx, |i| {
        if ctx.mobs[i].mode != MOB_EMPTY {
            sink.on_do_great_teleport(i, tx, ty);
        }
    });
}
