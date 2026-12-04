//! Allied summon spawning & teleportation (`MobSpawnSystem.cpp::GenerateSummon`).

use dbsrv_core::protocol::types::{Affect, Item};

use crate::dispatch::grid_multicast::{grid_multicast_move, grid_multicast_pos};
use crate::dispatch::unicast::{send_add_party, send_client_message};
use crate::entities::ServerMob;
use crate::entities::progression::compute_mob_current_score;
use crate::items::ability::get_item_ability;
use crate::packets::builders::{build_action, build_create_mob};
use crate::systems::spawn::{find_empty_grid, get_empty_npc_mob};
use crate::systems::spawn_soa::{SpawnContext, SpawnSink};
use crate::tables::effects::EF_MOUNTSANC;
use crate::tables::item_list::ItemList;
use crate::tables::spawn_tables::{NN_CANT_CREATE_MORE_SUMMONS, NN_PARTY_FULL_CANT_SUMMON, get_summon_bonus};
use crate::tables::{
    MAX_AFFECT, MAX_ENEMY, MAX_LEVEL, MAX_MOB, MAX_PARTY, MAX_SUMMONLIST, MAX_USER, MOB_EMPTY, MOB_PEACE,
    MSG_ACTION_OPCODE, MSG_CREATE_MOB_OPCODE, NAME_LENGTH,
};
use crate::world::item_grid::in_view;

fn copy_summon_equip15(src_conn: &ServerMob, dst: &mut ServerMob) {
    match src_conn.mob.equip[15].index {
        543 | 545 => dst.mob.equip[15] = Item::new(734, Default::default()),
        544 | 546 => dst.mob.equip[15] = Item::new(735, Default::default()),
        548 | 549 => dst.mob.equip[15] = Item::new(550, Default::default()),
        _ => {}
    }
}

fn apply_summon_item_stats(dst: &mut ServerMob, s_item: Option<&Item>, item_list: &ItemList) {
    let Some(it) = s_item else {
        return;
    };
    let raw_sanc = get_item_ability(it, EF_MOUNTSANC, item_list);
    let mountsanc = raw_sanc.min(100);
    let face = dst.mob.equip[0].index;
    let con = if (315..345).contains(&face) {
        let mcon = 0i32;
        let m_unk = mcon / 2 - 1000;
        mountsanc * (mcon - m_unk) / 100 + mcon / 2 - 1000
    } else {
        0
    };
    dst.mob.base_score.con_stat = con as i16;
    dst.mob.current_score.con_stat = con as i16;
    dst.mob.base_score.damage += 6 * raw_sanc;
    dst.mob.current_score.damage = dst.mob.base_score.damage;
}

/// Summons an allied creature (`MobSpawnSystem.cpp::GenerateSummon`).
pub fn generate_summon(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    conn: usize,
    summon_id: i32,
    mut s_item: Option<&mut Item>,
    num: i32,
) -> i32 {
    if conn >= ctx.world.mobs.len() {
        return 0;
    }
    let leader = if ctx.world.mobs[conn].leader <= 0 {
        conn as i32
    } else {
        ctx.world.mobs[conn].leader
    };
    let leader_u = leader as usize;
    if leader_u >= ctx.world.mobs.len() {
        return 0;
    }

    if get_empty_npc_mob(ctx) == 0 {
        let msg = ctx
            .world
            .lang
            .get_raw(NN_CANT_CREATE_MORE_SUMMONS)
            .map_or(&[][..], |s| s)
            .to_vec();
        send_client_message(ctx.world, sink, conn, &msg);
        return 0;
    }
    if summon_id < 0 || (summon_id as usize) >= MAX_SUMMONLIST || (summon_id as usize) >= ctx.summon_table.len() {
        return 0;
    }
    let sid = summon_id as usize;
    let s_face = ctx.summon_table[sid].equip[0].index;
    let mut summon_num = 0i32;

    for i in 0..MAX_PARTY {
        let partyconn = i32::from(ctx.world.mobs[leader_u].party_list[i]);
        if partyconn <= 0 || (partyconn as usize) >= MAX_MOB || (partyconn as usize) >= ctx.world.mobs.len() {
            continue;
        }
        let pc = partyconn as usize;
        let pc_face = ctx.world.mobs[pc].mob.equip[0].index;
        for tpl in ctx.summon_table.iter().take(MAX_SUMMONLIST) {
            if pc_face == tpl.equip[0].index && tpl.equip[0].index != s_face {
                return 0;
            }
        }
        if pc_face != s_face {
            continue;
        }
        let (mut pos_x, mut pos_y) = (ctx.world.mobs[conn].target_x, ctx.world.mobs[conn].target_y);
        summon_num += 1;
        let got = find_empty_grid(ctx, pc, &mut pos_x, &mut pos_y);
        let not_in_view = !in_view(
            ctx.world.mobs[conn].target_x,
            ctx.world.mobs[conn].target_y,
            ctx.world.mobs[pc].target_x,
            ctx.world.mobs[pc].target_y,
        );
        if got && not_in_view {
            let mut sm = build_action(
                &ctx.world.mobs[pc],
                pc,
                pos_x as i16,
                pos_y as i16,
                ctx.world.current_time,
            );
            sm.effect = 8;
            sm.speed = 6;
            let raw = sm.encode(MSG_ACTION_OPCODE);
            grid_multicast_move(ctx.world, sink, pc, pos_x, pos_y, Some(&raw));
            ctx.sync_mob_slot(pc);
        }
        if summon_num >= num {
            return 0;
        }
    }

    for _ in summon_num..num {
        let mob_empty = get_empty_npc_mob(ctx);
        if mob_empty == 0 {
            let msg = ctx
                .world
                .lang
                .get_raw(NN_CANT_CREATE_MORE_SUMMONS)
                .map_or(&[][..], |s| s)
                .to_vec();
            send_client_message(ctx.world, sink, conn, &msg);
            return 0;
        }
        let Some(j) = (0..MAX_PARTY).position(|slot| ctx.world.mobs[leader_u].party_list[slot] == 0) else {
            let msg = ctx
                .world
                .lang
                .get_raw(NN_PARTY_FULL_CANT_SUMMON)
                .map_or(&[][..], |s| s)
                .to_vec();
            send_client_message(ctx.world, sink, conn, &msg);
            return 0;
        };

        let tpl = ctx.summon_table[sid].clone();
        let conn_level = ctx.world.mobs[conn].mob.base_score.level.min(MAX_LEVEL as i16);
        let conn_int = i32::from(ctx.world.mobs[conn].mob.current_score.int_stat);
        let conn_evoc = i32::from(ctx.world.mobs[conn].mob.current_score.special[2]);
        let conn_snap = ctx.world.mobs[conn].clone();

        {
            let m = &mut ctx.world.mobs[mob_empty];
            m.party_list = [0; MAX_PARTY];
            m.mob = tpl;
            m.mob.base_score.level = conn_level;
            if let Some(nul) = m.mob.mob_name.iter().position(|&b| b == 0) {
                if nul + 1 < NAME_LENGTH {
                    m.mob.mob_name[nul] = b'^';
                    m.mob.mob_name[nul + 1] = 0;
                }
            } else {
                m.mob.mob_name[NAME_LENGTH - 1] = 0;
            }
            for b in &mut m.mob.mob_name {
                if *b == b'_' {
                    *b = b' ';
                }
            }
            m.affect = [Affect::default(); MAX_AFFECT];
            let bonus = get_summon_bonus(sid);
            m.mob.base_score.damage += conn_int * bonus.int_damage / 100 + conn_evoc * bonus.spe_damage / 100;
            m.mob.base_score.ac += conn_int * bonus.int_ac / 100 + conn_evoc * bonus.spe_ac / 100;
            m.mob.base_score.max_hp += conn_int * bonus.int_hp / 100 + conn_evoc * bonus.spe_hp / 100;
            m.mob.current_score.max_hp = m.mob.base_score.max_hp;
            m.generate_index = -1;
            m.formation = 5;
            m.route_type = 5;
            m.mode = MOB_PEACE;
            m.segment_progress = 0;
            m.segment_direction = 0;
            m.segment_x = 0;
            m.segment_y = 0;
            m.leader = leader;
            m.last_time = ctx.world.current_time as i32;

            apply_summon_item_stats(m, s_item.as_deref(), ctx.world.item_list);
            if conn_snap.guild_disable == 0 {
                m.mob.guild_level = 0;
            }
            m.mob.current_score.hp = m.mob.current_score.max_hp;
            copy_summon_equip15(&conn_snap, m);
            m.mob.clan = 4;

            let use_soa = ctx.world.soa.is_some();
            compute_mob_current_score(
                m,
                MAX_USER,
                ctx.world.users,
                ctx.world.npc_gen_resists,
                ctx.world.item_list,
                use_soa,
            );
            m.enemy_list = [0; MAX_ENEMY];
        }

        let (mut pos_x, mut pos_y) = (conn_snap.target_x, conn_snap.target_y);
        if !find_empty_grid(ctx, mob_empty, &mut pos_x, &mut pos_y) {
            ctx.world.mobs[mob_empty].mode = MOB_EMPTY;
            return 0;
        }
        let m = &mut ctx.world.mobs[mob_empty];
        m.target_x = pos_x;
        m.last_x = pos_x;
        m.target_y = pos_y;
        m.last_y = pos_y;

        if let Some(it) = s_item.as_deref_mut() {
            let mut val = i16::from_le_bytes([it.effects[0].effect, it.effects[0].value]);
            if i32::from(val) > m.mob.current_score.max_hp {
                val = m.mob.current_score.max_hp as i16;
                let le = val.to_le_bytes();
                it.effects[0].effect = le[0];
                it.effects[0].value = le[1];
            }
            m.mob.base_score.hp = i32::from(val);
            m.mob.current_score.hp = m.mob.base_score.hp;
        } else {
            m.affect[0] = Affect {
                kind: 24,
                level: 0,
                value: 0,
                time: if (28..=37).contains(&summon_id) {
                    2_000_000_000
                } else {
                    20
                },
            };
        }

        let (mut sm, _) = build_create_mob(ctx.world.mobs, mob_empty, ctx.world.current_time, ctx.br_state);
        sm.create_type |= 3;
        let mut raw = sm.encode(MSG_CREATE_MOB_OPCODE);
        ctx.world.mob_grid.set(pos_x, pos_y, mob_empty as u16);
        grid_multicast_pos(ctx.world, sink, pos_x, pos_y, &mut raw, 0);

        ctx.world.mobs[leader_u].party_list[j] = mob_empty as i16;
        ctx.world.mobs[mob_empty].leader = leader;

        if summon_num == 0 {
            send_add_party(ctx.world, sink, leader_u, leader_u, 0);
        }
        send_add_party(ctx.world, sink, mob_empty, leader_u, 0);
        if summon_num == 0 {
            send_add_party(ctx.world, sink, mob_empty, mob_empty, (j + 1) as i32);
        }
        send_add_party(ctx.world, sink, leader_u, mob_empty, (j + 1) as i32);

        for l in 0..MAX_PARTY {
            let pc = i32::from(ctx.world.mobs[leader_u].party_list[l]);
            if pc <= 0 || (pc as usize) >= ctx.world.mobs.len() {
                continue;
            }
            let pcu = pc as usize;
            if pcu != mob_empty {
                send_add_party(ctx.world, sink, pcu, mob_empty, (l + 1) as i32);
            }
            send_add_party(ctx.world, sink, mob_empty, pcu, (l + 1) as i32);
        }
        ctx.world.mobs[mob_empty].summoner = conn as i32;
        ctx.sync_mob_slot(mob_empty);
    }
    1
}
