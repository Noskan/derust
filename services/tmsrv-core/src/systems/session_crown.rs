//! Royal crown (`747`) and kingdom dragon cape (`3993`/`3994`) synchronization (`Server.cpp::ClearCrown`).

use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{MAX_CARGO, MAX_CARRY, MAX_EQUIP};

use crate::dispatch::unicast::send_item;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_SERVER, MAX_USER, USER_PLAY};

fn read_bag_item(ctx: &SessionContext<'_, '_>, conn: usize, place: i32, i: usize) -> Item {
    match place {
        p if p == ITEM_PLACE_EQUIP => ctx.world.mobs[conn].mob.equip[i],
        p if p == ITEM_PLACE_CARRY => ctx.world.mobs[conn].mob.carry[i],
        _ => ctx.world.users[conn].cargo[i],
    }
}

fn write_bag_item(ctx: &mut SessionContext<'_, '_>, conn: usize, place: i32, i: usize, item: Item) {
    match place {
        p if p == ITEM_PLACE_EQUIP => ctx.world.mobs[conn].mob.equip[i] = item,
        p if p == ITEM_PLACE_CARRY => ctx.world.mobs[conn].mob.carry[i] = item,
        _ => ctx.world.users[conn].cargo[i] = item,
    }
}

/// Synchronizes royal crown (`747`) and kingdom dragon capes (`3993`/`3994`) across equip, carry, and cargo (`Server.cpp::ClearCrown`).
pub fn clear_crown(ctx: &mut SessionContext<'_, '_>, sink: &mut dyn SessionSink, conn: usize) {
    if conn >= MAX_USER || ctx.world.users[conn].mode != USER_PLAY {
        return;
    }
    let charged = if ctx.session.has_charged_override {
        &ctx.session.charged_guild_list
    } else {
        ctx.world.charged_guild_list
    };
    let glevel = ctx.world.mobs[conn].mob.guild_level;
    let guild = i32::from(ctx.world.mobs[conn].mob.guild);
    let is_crown = (0..MAX_SERVER).any(|i| {
        let cg = charged[i][4];
        guild != 0 && cg != 0 && cg == guild && glevel == 9
    });
    let srv_charge = charged[ctx.world.state.server_index as usize][4];
    let clan = ctx.world.mobs[conn].mob.clan;
    let bags = [
        (ITEM_PLACE_EQUIP, MAX_EQUIP),
        (ITEM_PLACE_CARRY, MAX_CARRY),
        (ITEM_PLACE_CARGO, MAX_CARGO),
    ];
    let emit_crown_log = |ctx: &SessionContext<'_, '_>, sink: &mut dyn SessionSink| {
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
        let mname = String::from_utf8_lossy(cstr_bytes(&ctx.world.mobs[conn].mob.mob_name)).into_owned();
        let log_str = format!("etc,crown guild:{guild} level:{glevel} charge:{srv_charge} name:{mname}");
        sink.on_user_log(&log_str, &acc, ctx.world.users[conn].ip);
    };

    if is_crown {
        let (mut have_crow, mut have_drag) = (false, false);
        for (place, len) in bags {
            for i in 0..len {
                let mut item = read_bag_item(ctx, conn, place, i);
                if item.index == 747 {
                    have_crow = true;
                }
                if item.index != 3993 && item.index != 3994 {
                    continue;
                }
                have_drag = true;
                let next_idx = if item.index == 3993 && clan == 7 {
                    Some(3994)
                } else if item.index == 3994 && clan == 8 {
                    Some(3993)
                } else {
                    None
                };
                if let Some(new_idx) = next_idx {
                    emit_crown_log(ctx, sink);
                    item.index = new_idx;
                    write_bag_item(ctx, conn, place, i, item);
                    ctx.world
                        .with_dispatch(|w| send_item(w, sink, conn, place, i as i32, &item));
                }
            }
        }
        if !have_crow {
            let mut item = Item::new(747, Default::default());
            item.effects[0].effect = 43;
            item.effects[0].value = 9;
            sink.on_put_item(conn, &item, true);
        }
        if !have_drag {
            let idx = if clan == 8 {
                3993
            } else if clan == 7 {
                3994
            } else {
                0
            };
            let item = Item::new(idx, Default::default());
            sink.on_put_item(conn, &item, true);
        }
        return;
    }

    for (place, len) in bags {
        for i in 0..len {
            let sidx = read_bag_item(ctx, conn, place, i).index;
            if sidx == 747 || sidx == 3993 || sidx == 3994 {
                emit_crown_log(ctx, sink);
                write_bag_item(ctx, conn, place, i, Item::empty());
                ctx.world
                    .with_dispatch(|w| send_item(w, sink, conn, place, i as i32, &Item::empty()));
            }
        }
    }
}
