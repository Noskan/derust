//! Pista quest (`+0..+6`) and RvR tower kill handlers (`MobKilled_Drops.cpp:738-1110`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::send_notice;
use crate::loaders::language::LangArg;
use crate::systems::mob_killed_state::{
    MobKilledContext, MobKilledSink, cstr_string, party_leader_or_self, user_in_play,
};
use crate::systems::spawn::delete_mob;
use crate::systems::spawn_generate::generate_mob;
use crate::tables::effects::EF_SANC;
use crate::tables::mob_killed_tables::{
    NN_KINGDOM_BLUE, NN_KINGDOM_RED, PISTA_RUNE, RUNEQUEST_LV0_LICH1, RUNEQUEST_LV0_LICH2, RUNEQUEST_LV1_MOB_END,
    RUNEQUEST_LV1_MOB_INITIAL, RUNEQUEST_LV1_TORRE1, RUNEQUEST_LV1_TORRE3, RUNEQUEST_LV2_MOB_BOSS,
    RUNEQUEST_LV3_MOB_BOSS_INITIAL, RUNEQUEST_LV3_MOB_SULRANG_END, RUNEQUEST_LV3_MOB_SULRANG_INITIAL,
    RUNEQUEST_LV4_MOB_BOSS, RUNEQUEST_LV4_MOB_END, RUNEQUEST_LV4_MOB_INITIAL, RUNEQUEST_LV5_MOB_BOSS, RVRTORRE_1,
    RVRTORRE_2, SN_KINGDOMWAR_DROP,
};
use crate::tables::{
    MAX_MOB, MAX_PARTY, MAX_USER, MOB_EMPTY, RUNEQUEST_LV6_MOB_BOSS, RUNEQUEST_LV6_MOB_END, RUNEQUEST_LV6_MOB_INITIAL,
};

fn reward_pista_party(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    conn: usize,
    pista_idx: usize,
    mod_n: u16,
    next_val: Option<u8>,
) {
    let leader = party_leader_or_self(ctx.spawn.world.mobs, conn);
    let mut runa = Item::empty();
    runa.index = PISTA_RUNE[pista_idx][usize::from(ctx.spawn.rng.next_u16()) % usize::from(mod_n)];
    if leader > 0 && leader < MAX_USER {
        sink.on_put_item(leader, &runa, true);
    }
    if leader < ctx.spawn.world.mobs.len() {
        let party = ctx.spawn.world.mobs[leader].party_list;
        for &raw in party.iter().take(MAX_PARTY) {
            let pm = i32::from(raw);
            if user_in_play(ctx, pm) {
                runa.index = PISTA_RUNE[pista_idx][usize::from(ctx.spawn.rng.next_u16()) % usize::from(mod_n)];
                sink.on_put_item(pm as usize, &runa, true);
            }
        }
    }
    if let Some(nv) = next_val {
        let mut next_pista = Item::empty();
        next_pista.index = 5134;
        next_pista.effects[0].effect = EF_SANC;
        next_pista.effects[0].value = nv;
        sink.on_put_item(leader, &next_pista, true);
    }
    let lname = ctx
        .spawn
        .world
        .mobs
        .get(leader)
        .map_or_else(String::new, |m| cstr_string(&m.mob.mob_name));
    sink.on_user_log(
        &format!("etc,questRune +{pista_idx} complete leader:{lname}"),
        "-system",
        0,
    );
}

fn collect_matching_npcs(ctx: &MobKilledContext<'_, '_, '_>, gen_a: i32, gen_b: i32, use_rvr_idx: bool) -> Vec<usize> {
    let mut ids = Vec::with_capacity(8);
    if let Some(sp) = ctx.spawn.spawn_soa.as_deref() {
        let list = if use_rvr_idx {
            &sp.rvr_tower_slots
        } else {
            &sp.active_npcs
        };
        for &raw in list {
            let i = usize::from(raw);
            let gi = sp.gen_index.get(i).copied().unwrap_or(-1);
            if gi == gen_a || gi == gen_b {
                ids.push(i);
            }
        }
        ids.sort_unstable();
        return ids;
    }
    let limit = MAX_MOB.min(ctx.spawn.world.mobs.len());
    for (c, m) in ctx.spawn.world.mobs.iter().enumerate().take(limit).skip(MAX_USER) {
        if (use_rvr_idx || m.mode != MOB_EMPTY) && (m.generate_index == gen_a || m.generate_index == gen_b) {
            ids.push(c);
        }
    }
    ids
}

/// Processes Pista Lv0–Lv6 rune quest steps and RvR tower destruction (`MobKilled_Drops.cpp:738-1110`).
pub(crate) fn handle_pista_and_rvr(
    ctx: &mut MobKilledContext<'_, '_, '_>,
    sink: &mut dyn MobKilledSink,
    conn: usize,
    gen_id: i32,
) {
    if gen_id == RUNEQUEST_LV0_LICH1 || gen_id == RUNEQUEST_LV0_LICH2 {
        let roll = usize::from(ctx.spawn.rng.next_u16()) % 100;
        for c in collect_matching_npcs(ctx, RUNEQUEST_LV0_LICH1, RUNEQUEST_LV0_LICH2, false) {
            delete_mob(ctx.spawn, sink, c, 3);
        }
        if roll < 20 {
            reward_pista_party(ctx, sink, conn, 0, 4, Some(1));
        } else {
            for gid in [
                RUNEQUEST_LV0_LICH1,
                RUNEQUEST_LV0_LICH1,
                RUNEQUEST_LV0_LICH2,
                RUNEQUEST_LV0_LICH2,
            ] {
                generate_mob(ctx.spawn, sink, gid as usize, 0, 0);
            }
        }
    }
    if (RUNEQUEST_LV1_TORRE1..=RUNEQUEST_LV1_TORRE3).contains(&gen_id) {
        ctx.state.pista[1].party[(gen_id - RUNEQUEST_LV1_TORRE1) as usize].mob_count = 0;
    }
    if (RUNEQUEST_LV1_MOB_INITIAL..=RUNEQUEST_LV1_MOB_END).contains(&gen_id) {
        let pl = party_leader_or_self(ctx.spawn.world.mobs, conn) as i16;
        for slot in 0..3 {
            let tgen = (RUNEQUEST_LV1_TORRE1 + slot as i32) as usize;
            if ctx
                .spawn
                .npc_gen
                .get(tgen)
                .is_some_and(|g| g.entry.current_num_mob >= 1)
                && ctx.state.pista[1].party[slot].leader_id == pl
            {
                ctx.state.pista[1].party[slot].mob_count += 1;
                break;
            }
        }
    }
    if gen_id == RUNEQUEST_LV2_MOB_BOSS {
        reward_pista_party(ctx, sink, conn, 2, 5, Some(3));
    }
    if (RUNEQUEST_LV3_MOB_SULRANG_INITIAL..=RUNEQUEST_LV3_MOB_SULRANG_END).contains(&gen_id)
        && ctx.state.pista[3].party[0].leader_id != 0
        && ctx.state.pista[3].party[0].mob_count == 0
    {
        ctx.state.pista[3].party[0].mob_count = 1;
        let roll = i32::from(ctx.spawn.rng.next_u16()) % 7;
        generate_mob(ctx.spawn, sink, (RUNEQUEST_LV3_MOB_BOSS_INITIAL + roll) as usize, 0, 0);
    }
    if (RUNEQUEST_LV4_MOB_INITIAL..=RUNEQUEST_LV4_MOB_END).contains(&gen_id)
        && ctx
            .spawn
            .npc_gen
            .get(gen_id as usize)
            .is_some_and(|g| g.entry.current_num_mob == 1)
    {
        let pl = party_leader_or_self(ctx.spawn.world.mobs, conn);
        let matches = |a: usize, b: usize, c: usize| {
            ctx.state.pista[4].party[a].leader_id == pl as i16
                && ctx.state.pista[4].party[b].mob_count >= 1
                && ctx.state.pista[4].party[c].mob_count >= 1
        };
        let slot = if matches(0, 1, 2) {
            Some(0)
        } else if matches(1, 0, 2) {
            Some(1)
        } else if matches(2, 1, 0) {
            Some(2)
        } else {
            None
        };
        if let Some(s) = slot {
            ctx.state.pista[4].party[s].mob_count -= 1;
            if ctx.state.pista[4].party[s].mob_count == 0 {
                sink.on_do_teleport(pl, 3351, 1334);
                let mx = if s == 0 { 3352 } else { 3351 };
                let party = ctx.spawn.world.mobs[pl].party_list;
                for &raw in party.iter().take(MAX_PARTY) {
                    let pc = i32::from(raw);
                    if pc > 0 && pc != pl as i32 && user_in_play(ctx, pc) {
                        sink.on_do_teleport(pc as usize, mx, 1334);
                    }
                }
                generate_mob(ctx.spawn, sink, RUNEQUEST_LV4_MOB_BOSS as usize, 0, 0);
            }
        }
    }
    if gen_id == RUNEQUEST_LV4_MOB_BOSS {
        reward_pista_party(ctx, sink, conn, 4, 3, Some(5));
    }
    if gen_id == RUNEQUEST_LV5_MOB_BOSS {
        ctx.state.pista[5].party[0].mob_count = 1;
        reward_pista_party(ctx, sink, conn, 5, 6, Some(6));
    }
    if (RUNEQUEST_LV6_MOB_INITIAL..=RUNEQUEST_LV6_MOB_END).contains(&gen_id) {
        if ctx.state.pista[6].party[0].mob_count == 1 {
            ctx.state.pista[6].party[0].mob_count -= 1;
            generate_mob(ctx.spawn, sink, RUNEQUEST_LV6_MOB_BOSS as usize, 0, 0);
        } else if ctx.state.pista[6].party[0].mob_count > 0 {
            ctx.state.pista[6].party[0].mob_count -= 1;
        }
    }
    if gen_id == RUNEQUEST_LV6_MOB_BOSS {
        reward_pista_party(ctx, sink, conn, 6, 8, None);
    }
    if gen_id == RVRTORRE_1 || gen_id == RVRTORRE_2 {
        sink.on_clear_area(1020, 1916, 1286, 2178);
        for id in collect_matching_npcs(ctx, RVRTORRE_1, RVRTORRE_2, true) {
            delete_mob(ctx.spawn, sink, id, 1);
        }
        let clan = ctx.spawn.world.mobs[conn].mob.clan;
        if clan != 0 {
            let kstr = if clan == 8 { NN_KINGDOM_RED } else { NN_KINGDOM_BLUE };
            if clan == 8 || clan == 7 {
                let name_bytes = ctx.spawn.world.lang.get_raw(kstr).unwrap_or(b"").to_vec();
                let msg = ctx
                    .spawn
                    .world
                    .lang
                    .format(SN_KINGDOMWAR_DROP, &[LangArg::Str(&name_bytes)]);
                send_notice(ctx.spawn.world, sink, &msg);
            }
            ctx.state.rvr_bonus = i32::from(clan);
        }
        sink.on_user_log(&format!("etc,RvR clan winner:{clan}"), "-system", 0);
        ctx.spawn.world.rvr_state = 0;
        ctx.spawn.rvr_state = 0;
    }
}
