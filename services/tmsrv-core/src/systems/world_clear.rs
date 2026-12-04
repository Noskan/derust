//! Area sweeps, map-tile evacuation, and NPC cleanup (`WorldEventSystem.cpp`).

use crate::dispatch::unicast::{send_score, send_set_hp_mp};
use crate::systems::world_area::do_recall;
use crate::systems::world_event_state::{WorldEventContext, WorldEventSink, for_each_play_user_mut};
use crate::tables::{MAX_MOB, MAX_USER, MOB_EMPTY};

struct ClearRectSpec {
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    min_lv: Option<(i32, i32)>,
    skip_guild: Option<i32>,
    revive_hp: i32,
    clear_quest: bool,
}

#[inline]
fn revive_if_dead(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, i: usize, hp_val: i32) {
    if ctx.mobs[i].mob.current_score.hp <= 0 {
        ctx.mobs[i].mob.current_score.hp = hp_val;
        ctx.with_dispatch(|w| send_score(w, sink, i));
    }
}

fn clear_rect_players(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, spec: ClearRectSpec) {
    for_each_play_user_mut(ctx, |ctx, i| {
        let (tx, ty) = (ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        if ctx.mobs[i].mode == MOB_EMPTY || tx < spec.x1 || tx > spec.x2 || ty < spec.y1 || ty > spec.y2 {
            return;
        }
        if let Some((lo, hi)) = spec.min_lv {
            let lv = i32::from(ctx.mobs[i].mob.current_score.level);
            if lv < lo || lv > hi {
                return;
            }
        }
        if let Some(g) = spec.skip_guild
            && i32::from(ctx.mobs[i].mob.guild) == g
        {
            return;
        }
        revive_if_dead(ctx, sink, i, spec.revive_hp);
        if spec.clear_quest {
            ctx.mobs[i].quest_flag = 0;
        }
        do_recall(ctx, sink, i);
    });
}

/// Clears quest area `(x1..=x2, y1..=y2)` resetting `quest_flag = 0` (`ClearAreaQuest`).
pub fn clear_area_quest(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
) {
    clear_rect_players(
        ctx,
        sink,
        ClearRectSpec {
            x1,
            y1,
            x2,
            y2,
            min_lv: None,
            skip_guild: None,
            revive_hp: 2,
            clear_quest: true,
        },
    );
}

/// Recalls all active players inside `(x1..=x2, y1..=y2)` (`ClearArea`).
pub fn clear_area(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, x1: i32, y1: i32, x2: i32, y2: i32) {
    clear_rect_players(
        ctx,
        sink,
        ClearRectSpec {
            x1,
            y1,
            x2,
            y2,
            min_lv: None,
            skip_guild: None,
            revive_hp: 2,
            clear_quest: false,
        },
    );
}

/// Recalls players whose level falls inside `levels = (min_lv, max_lv)` in `(x1..=x2, y1..=y2)` (`ClearAreaLevel`).
pub fn clear_area_level(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    bounds: (i32, i32, i32, i32),
    levels: (i32, i32),
) {
    let (x1, y1, x2, y2) = bounds;
    clear_rect_players(
        ctx,
        sink,
        ClearRectSpec {
            x1,
            y1,
            x2,
            y2,
            min_lv: Some(levels),
            skip_guild: None,
            revive_hp: 2,
            clear_quest: false,
        },
    );
}

/// Recalls players in `(x1..=x2, y1..=y2)` whose guild differs from `guild` (`ClearAreaGuild`).
pub fn clear_area_guild(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    guild: i32,
) {
    clear_rect_players(
        ctx,
        sink,
        ClearRectSpec {
            x1,
            y1,
            x2,
            y2,
            min_lv: None,
            skip_guild: Some(guild),
            revive_hp: 2,
            clear_quest: false,
        },
    );
}

/// Teleports all players inside `bounds = (x1, y1, x2, y2)` to `dest = (tx, ty)` (`ClearAreaTeleport`).
pub fn clear_area_teleport(
    ctx: &mut WorldEventContext<'_>,
    sink: &mut dyn WorldEventSink,
    bounds: (i32, i32, i32, i32),
    dest: (i32, i32),
) {
    let (x1, y1, x2, y2) = bounds;
    let (tx, ty) = dest;
    for_each_play_user_mut(ctx, |ctx, i| {
        let (px, py) = (ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        if ctx.mobs[i].mode == MOB_EMPTY || px < x1 || px > x2 || py < y1 || py > y2 {
            return;
        }
        revive_if_dead(ctx, sink, i, 1);
        sink.on_do_teleport(i, tx, ty);
    });
}

/// Recalls players inside the `(128..=256, 128..=256)` Guild PK arena (`ClearGuildPKZone`).
pub fn clear_guild_pk_zone(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink) {
    for_each_play_user_mut(ctx, |ctx, i| {
        let (px, py) = (ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        if ctx.mobs[i].mode == MOB_EMPTY || !(128..=256).contains(&px) || !(128..=256).contains(&py) {
            return;
        }
        do_recall(ctx, sink, i);
    });
}

/// Recalls players in 128×128 map tile `(map_x, map_y)` (`ClearMapa`).
pub fn clear_mapa(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, map_x: i32, map_y: i32) {
    for_each_play_user_mut(ctx, |ctx, i| {
        let (px, py) = (ctx.mobs[i].target_x, ctx.mobs[i].target_y);
        if ctx.mobs[i].mode == MOB_EMPTY || (px / 128) != map_x || (py / 128) != map_y {
            return;
        }
        if ctx.mobs[i].mob.current_score.hp == 0 {
            ctx.mobs[i].mob.current_score.hp = 2;
            ctx.users[i].num_error = 0;
            ctx.with_dispatch(|w| {
                send_score(w, sink, i);
                send_set_hp_mp(w, sink, i);
            });
        }
        do_recall(ctx, sink, i);
    });
}

/// Deletes all active NPCs in 128×128 map tile `(map_x, map_y)` (`DeleteMobMapa`).
pub fn delete_mob_mapa(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, map_x: i32, map_y: i32) {
    if ctx.use_soa && ctx.event_soa.is_some() {
        let mut idx = 0usize;
        while let Some(raw) = ctx.event_soa.as_deref().and_then(|s| s.active_npcs.get(idx).copied()) {
            let i = usize::from(raw);
            if ctx.mobs[i].mode != MOB_EMPTY
                && (ctx.mobs[i].target_x / 128) == map_x
                && (ctx.mobs[i].target_y / 128) == map_y
            {
                ctx.delete_npc(sink, i, 1);
            } else {
                idx += 1;
            }
        }
        return;
    }
    for i in MAX_USER..MAX_MOB.min(ctx.mobs.len()) {
        if ctx.mobs[i].mode == MOB_EMPTY
            || (ctx.mobs[i].target_x / 128) != map_x
            || (ctx.mobs[i].target_y / 128) != map_y
        {
            continue;
        }
        ctx.delete_npc(sink, i, 1);
    }
}
