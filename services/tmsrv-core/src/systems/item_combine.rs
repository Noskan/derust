//! Treasure-map & stack combinations, level-up rewards, SubGod circlet, and pure HTML weapon table (`ItemSpawnSystem.cpp`).

use std::fmt::Write as _;

use dbsrv_core::protocol::CLASS_MASTER_SCELESTIAL;
use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::unicast::{send_client_message, send_item};
use crate::items::clear_item;
use crate::systems::item_spawn::{create_item, put_item};
use crate::systems::item_spawn_soa::{ItemSpawnContext, ItemSpawnSink};
use crate::tables::effects::{EF_AC, EF_HP};
use crate::tables::item_list::ItemList;
use crate::tables::item_spawn_tables::{
    ITEM_PLACE_CARGO, MAX_LEVEL_ITEM_PER_LEVEL, MSG_MESSAGE_DB_RECORD_OPCODE, NN_CONGRATULATIONS, NN_ITEM_ARRIVED,
    NN_TREASURE_MAP, USER_SELCHAR,
};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{MAX_CARGO, MAX_CARRY, MAX_EQUIP, MAX_ITEMLIST, MAX_USER};

#[inline]
fn cstr_lossy(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// Searches for the 6-piece 3×2 treasure map grid in `conn`'s carry or exchanges fragments (`CombineTreasureMap`).
pub fn combine_treasure_map(ctx: &mut ItemSpawnContext<'_, '_>, sink: &mut dyn ItemSpawnSink, conn: usize) -> i32 {
    if conn >= MAX_USER || conn >= ctx.world.mobs.len() || conn >= ctx.world.users.len() {
        return 0;
    }
    const OFFSETS: [(usize, i16); 6] = [(0, 788), (1, 789), (9, 790), (10, 791), (18, 792), (19, 793)];
    for i in 0..MAX_CARRY {
        let matched = OFFSETS.iter().all(|&(off, expected)| {
            ctx.world.mobs[conn]
                .mob
                .carry
                .get(i + off)
                .is_some_and(|it| it.index == expected)
        });
        if !matched {
            continue;
        }
        let rec = format!(
            "ETC treasure_map {} {} {}",
            ctx.world.server_index,
            cstr_lossy(&ctx.world.users[conn].account_name),
            cstr_lossy(&ctx.world.mobs[conn].mob.mob_name)
        );
        let pkt = crate::packets::send_packets::encode_message_db_record(
            MSG_MESSAGE_DB_RECORD_OPCODE,
            0,
            ctx.world.current_time,
            rec.as_bytes(),
        );
        sink.on_db_send_packet(&pkt);
        for &(off, _) in &OFFSETS {
            if let Some(slot) = ctx.world.mobs[conn].mob.carry.get_mut(i + off) {
                slot.index = 0;
                let copy = *slot;
                send_item(ctx.world, sink, conn, ITEM_PLACE_CARRY, (i + off) as i32, &copy);
            }
        }
        if let Some(raw) = ctx.world.lang.get_raw(NN_TREASURE_MAP) {
            let msg = raw.to_vec();
            send_client_message(ctx.world, sink, conn, &msg);
        }
        return 1;
    }

    let mut count = 0i32;
    for i in 0..MAX_CARRY {
        let idx = ctx.world.mobs[conn].mob.carry[i].index;
        if (788..=793).contains(&idx) {
            ctx.world.mobs[conn].mob.carry[i].index = 485;
            let copy = ctx.world.mobs[conn].mob.carry[i];
            send_item(ctx.world, sink, conn, ITEM_PLACE_CARRY, i as i32, &copy);
            count += 1;
        }
    }
    if count <= 0 {
        return 0;
    }
    if let Some(raw) = ctx.world.lang.get_raw(NN_CONGRATULATIONS) {
        let msg = raw.to_vec();
        send_client_message(ctx.world, sink, conn, &msg);
    }
    1
}

/// Consumes 10 units of `item_id` from carry and yields `prize_item` with 3 random `59` stats (`Combine`).
pub fn combine_items(
    ctx: &mut ItemSpawnContext<'_, '_>,
    sink: &mut dyn ItemSpawnSink,
    conn: usize,
    item_id: i32,
    prize_item: i32,
) {
    if conn >= MAX_USER || conn >= ctx.world.mobs.len() {
        return;
    }
    let mut found = 0i32;
    for slot in &ctx.world.mobs[conn].mob.carry {
        if i32::from(slot.index) == item_id {
            found += if slot.effects[0].effect == 61 {
                i32::from(slot.effects[0].value)
            } else {
                1
            };
        }
        if found >= 10 {
            break;
        }
    }
    if found < 10 {
        return;
    }

    let mut cleared = 0i32;
    for slot in &mut ctx.world.mobs[conn].mob.carry {
        if i32::from(slot.index) != item_id {
            continue;
        }
        if cleared >= found {
            break;
        }
        let qty = if slot.effects[0].effect == 61 {
            i32::from(slot.effects[0].value)
        } else {
            1
        };
        cleared += qty;
        if slot.effects[0].effect == 61 && slot.effects[0].value > 10 {
            slot.effects[0].value -= 10;
        } else {
            clear_item(slot);
        }
    }

    let prize = Item::new(
        prize_item as i16,
        [
            ItemEffect {
                effect: 59,
                value: (ctx.rng.next_u16() % 100) as u8,
            },
            ItemEffect {
                effect: 59,
                value: (ctx.rng.next_u16() % 100) as u8,
            },
            ItemEffect {
                effect: 59,
                value: ((ctx.rng.next_u16() % 50) + 50) as u8,
            },
        ],
    );
    if let Some(free) = ctx.world.mobs[conn].mob.carry.iter().position(|it| it.index == 0) {
        ctx.world.mobs[conn].mob.carry[free] = prize;
    } else {
        let (tx, ty) = (ctx.world.mobs[conn].target_x, ctx.world.mobs[conn].target_y);
        let rot = i32::from(ctx.rng.next_u16()) % 4;
        create_item(ctx, sink, tx, ty, &prize, rot, 1);
    }
}

/// Delivers level-up `LevelItem.txt` rewards to cargo (falling back to `put_item`) (`DoItemLevel`).
pub fn do_item_level(ctx: &mut ItemSpawnContext<'_, '_>, sink: &mut dyn ItemSpawnSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.world.mobs.len() || conn >= ctx.world.users.len() {
        return;
    }
    let cls = usize::from(ctx.world.mobs[conn].mob.class);
    let level = i32::from(ctx.world.mobs[conn].mob.base_score.level);
    if cls >= 4 || !(0..400).contains(&level) {
        return;
    }
    const DEFAULT_TYPE_BY_CLASS: [usize; 4] = [1, 2, 1, 3];
    let bs = ctx.world.mobs[conn].mob.base_score;
    let mut typ = DEFAULT_TYPE_BY_CLASS[cls];
    if bs.str_stat > bs.int_stat && bs.str_stat > bs.dex_stat {
        typ = 1;
    } else if bs.int_stat > bs.str_stat && bs.int_stat > bs.dex_stat {
        typ = 2;
    } else if bs.dex_stat > bs.str_stat && bs.dex_stat > bs.int_stat {
        typ = 3;
    }

    let lv = level as usize;
    if ctx.level_items.slots[cls][typ][lv][0].index == 0 {
        let def_t = DEFAULT_TYPE_BY_CLASS[cls];
        if ctx.level_items.slots[cls][def_t][lv][0].index != 0 {
            typ = def_t;
        } else if ctx.level_items.slots[cls][0][lv][0].index != 0 {
            typ = 0;
        } else {
            return;
        }
    }

    let mut delivered_any = false;
    for slot in 0..MAX_LEVEL_ITEM_PER_LEVEL {
        let reward = ctx.level_items.slots[cls][typ][lv][slot];
        if reward.index <= 0 || (reward.index as usize) >= MAX_ITEMLIST {
            break;
        }
        let mut delivered = false;
        let cargo_limit = MAX_CARGO.saturating_sub(2);
        for i in 0..cargo_limit {
            if ctx.world.users[conn].cargo[i].index != 0 {
                continue;
            }
            ctx.world.users[conn].cargo[i] = reward;
            send_item(ctx.world, sink, conn, ITEM_PLACE_CARGO, i as i32, &reward);
            delivered = true;
            delivered_any = true;
            notify_level_reward(ctx, sink, conn, &reward, &i.to_string());
            break;
        }
        if !delivered && put_item(ctx, sink, conn, &reward, false) {
            delivered_any = true;
            notify_level_reward(ctx, sink, conn, &reward, "carry");
        }
    }
    if delivered_any && ctx.world.users[conn].mode == USER_SELCHAR {
        sink.on_save_user(conn, 0);
    }
}

fn notify_level_reward(
    ctx: &mut ItemSpawnContext<'_, '_>,
    sink: &mut dyn ItemSpawnSink,
    conn: usize,
    reward: &Item,
    tag: &str,
) {
    let prefix = ctx
        .world
        .lang
        .get_raw(NN_ITEM_ARRIVED)
        .map(cstr_lossy)
        .unwrap_or_default();
    let item_name = ctx
        .world
        .item_list
        .get(i32::from(reward.index))
        .map(|e| cstr_lossy(&e.name))
        .unwrap_or_default();
    let msg = format!("{prefix} [{item_name}]");
    send_client_message(ctx.world, sink, conn, msg.as_bytes());

    let code = crate::items::visual::get_item_code(reward, ctx.world.item_list);
    let acc = cstr_lossy(&ctx.world.users[conn].account_name);
    let ip = ctx.world.users[conn].ip;
    sink.on_user_log(&format!("tra,{acc} {tag}{code}"), "_lvlreward_", ip);
}

/// Applies Sub-Celestial circlet bonus at levels 120, 150, 180, and 199 (`SetCircletSubGod`).
pub fn set_circlet_sub_god(ctx: &mut ItemSpawnContext<'_, '_>, sink: &mut dyn ItemSpawnSink, conn: usize) {
    if conn >= MAX_USER
        || conn >= ctx.world.mobs.len()
        || ctx.world.mobs[conn].extra.class_master != CLASS_MASTER_SCELESTIAL
    {
        return;
    }
    const TIERS: [(i16, usize, u8, u8); 4] = [(120, 2, 30, 40), (150, 3, 35, 50), (180, 4, 45, 60), (199, 5, 50, 70)];
    let level = ctx.world.mobs[conn].mob.base_score.level;
    for &(req_lv, q_idx, ac_val, hp_val) in &TIERS {
        if level == req_lv && ctx.world.mobs[conn].extra.celestial_quests[q_idx] == 0 {
            ctx.world.mobs[conn].extra.celestial_quests[q_idx] = 1;
            if ctx.world.mobs[conn].mob.equip[1].index != 0 {
                let eq1 = &mut ctx.world.mobs[conn].mob.equip[1];
                eq1.effects[1].effect = EF_AC;
                eq1.effects[1].value = ac_val;
                eq1.effects[2].effect = EF_HP;
                eq1.effects[2].value = hp_val;
                let copy = *eq1;
                send_item(ctx.world, sink, conn, 0, 1, &copy);
            }
        }
    }
}

/// Safe pure-Rust replacement for `WriteHeader` + `WriteWeapon` (`ItemSpawnSystem.cpp:1186-1268`), avoiding `fopen` UB.
#[must_use]
pub fn render_weapon_table_html(weapon_grid: &[[i16; 9]; 32], list: &ItemList) -> String {
    const BG_COLORS: [&str; 9] = [
        "#F6EED9", "#DFDFDF", "#D9EAF6", "#DFE9D0", "#F6D9E0", "#F6EED9", "#DFDFDF", "#D9EAF6", "#DFE9D0",
    ];
    let mut out = String::from(
        "<script>\nfunction f_show(idx)\n{\nopener.document.frmRegist.item_code.value=idx;\nself.close();\n}\n</script>\n\
        <style><!--\nA:link {color:#111111;font-size:9pt;text-decoration:none}\n\
        BODY,TD,TH {font-size: 9pt}\n--></style>\n\
        <body leftmargin=0 topmargin=0 marginwidth=0 marginheight=0><table>\n",
    );
    for row in weapon_grid {
        out.push_str("<tr height=10>");
        for (j, &item_id) in row.iter().enumerate() {
            let entry = list.get(i32::from(item_id));
            let reqlv = entry.map_or(0, |e| i32::from(e.req_lvl));
            let reqstatus = entry.map_or(0, |e| {
                i32::from(e.req_con) + i32::from(e.req_dex) + i32::from(e.req_int) + i32::from(e.req_str)
            });
            let fg = if reqlv != 0 || reqstatus <= 75 {
                if reqlv != 0 || reqstatus <= 20 {
                    "#000000"
                } else {
                    "#00BF00"
                }
            } else {
                "#FF00FF"
            };
            let name = entry.map(|e| cstr_lossy(&e.name)).unwrap_or_default();
            let short_name: String = name.chars().take(16).collect();
            let _ = write!(
                out,
                "<td width=140 height=16 bgcolor='{}'><a href=\"javascript:f_show({}); title='{}'><font color='{}'>{short_name:>16}</font></a></td>",
                BG_COLORS[j], item_id, item_id, fg
            );
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table></body>\n");
    out
}

/// Ensures `MAX_EQUIP` invariant is satisfied when touching `equip[1]`.
const _: () = assert!(MAX_EQUIP > 1);
