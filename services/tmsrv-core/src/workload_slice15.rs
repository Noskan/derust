//! Deterministic `tmsrv-core` Slice 15 item-handler workload matching `legacy_tmsrv_slice15_bench.cpp`.

use dbsrv_core::protocol::types::Item;

use crate::packets::copy_cstr_prefix;
use crate::packets::item_shop_wire::{MsgBuyWire, MsgDropItemWire, MsgGetItemWire, MsgSellWire};
use crate::packets::item_wire::{
    MSG_CAPSULE_INFO_OPCODE, MSG_DEPOSIT_OPCODE, MSG_WITHDRAW_OPCODE, MsgDeleteItemWire, MsgPutoutSealWire,
    MsgSplitItemWire, MsgStandardParmWire, MsgUpdateItemWire,
};
use crate::systems::item_bank_inv::{
    exec_msg_capsule_info, exec_msg_delete_item, exec_msg_deposit, exec_msg_putout_seal, exec_msg_split_item,
    exec_msg_withdraw,
};
use crate::systems::item_buy::exec_msg_buy;
use crate::systems::item_handlers_state::{EF_HWORDCOIN, EF_LWORDCOIN, ItemHandlerContext};
use crate::systems::item_pickup::exec_msg_get_item;
use crate::systems::item_sell::exec_msg_sell;
use crate::systems::item_world::{exec_msg_drop_item, exec_msg_update_item};
use crate::systems::session_state::SessionContext;
use crate::systems::world_event_state::WorldEventContext;
use crate::tables::effects::{EF_AMOUNT, EF_KEYID};
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::world_event_tables::STATE_LOCKED;
use crate::tables::{MAX_GUILDZONE, NAME_LENGTH, USER_PLAY};
pub use crate::workload_slice15_data::Slice15GameData;
use crate::workload_slice15_setup::{PLAYER_COUNT, Slice15WorldBuffers, mk_item};
use crate::workload_slice15_sink::Slice15BenchSink;

#[inline]
fn with_ctx(
    w: &mut Slice15WorldBuffers,
    data: &Slice15GameData,
    use_soa: bool,
    f: impl FnOnce(&mut ItemHandlerContext<'_, '_, '_>),
) {
    let mut wctx = WorldEventContext {
        mobs: &mut w.mobs,
        users: &mut w.users,
        ground_items: &mut w.ground_items,
        mob_grid: &mut w.mob_grid,
        item_grid: &mut w.item_grid,
        heights: &mut w.heights,
        item_list: &data.items,
        lang: &data.lang,
        guild_names: &mut w.guild_names,
        rejects: &mut w.rejects,
        guild_info: &mut w.guild_info,
        guild_war: &mut w.guild_war,
        guild_ally: &mut w.guild_ally,
        pista: &mut w.pista,
        charged_guild_list: &w.charged_guild_list,
        tax_charge_scratch: [(0i32, 0i32, 0i32); MAX_GUILDZONE],
        state: &mut w.ws,
        broadcast_soa: w.broadcast_soa.as_mut(),
        event_soa: None,
        rng: &mut w.rng,
        use_soa,
    };
    let mut sctx = SessionContext {
        world: &mut wctx,
        attr: &data.attr,
        spells: &data.spells,
        session: &mut w.session_state,
        soa: None,
    };
    let mut ictx = ItemHandlerContext {
        sess: &mut sctx,
        mob_merc: &mut w.mob_merc,
        level_items: &data.level_items,
        guild_imposto_id: &w.guild_imposto_id,
        state: &mut w.item_state,
        item_soa: w.item_soa.as_mut(),
        merc_soa: w.merc_soa.as_ref(),
    };
    f(&mut ictx);
}

#[inline(never)]
fn run_seed(
    w: &mut Slice15WorldBuffers,
    data: &Slice15GameData,
    sink: &mut Slice15BenchSink,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed(seed, use_soa);
    sink.reset(w.ws.current_time, &w.players);

    for round in 0..32i32 {
        for p in 0..PLAYER_COUNT {
            let c = w.players[p];
            let dep = MsgStandardParmWire {
                msg_type: MSG_DEPOSIT_OPCODE,
                id: c as i16,
                client_tick: 0,
                parm: 5000 + round * 17,
            }
            .encode();
            with_ctx(w, data, use_soa, |ic| exec_msg_deposit(ic, sink, c, &dep));

            let wit = MsgStandardParmWire {
                msg_type: MSG_WITHDRAW_OPCODE,
                id: c as i16,
                client_tick: 0,
                parm: 3000 + round * 11,
            }
            .encode();
            with_ctx(w, data, use_soa, |ic| exec_msg_withdraw(ic, sink, c, &wit));

            w.mobs[c].mob.carry[0] = mk_item(412, EF_AMOUNT, 50, 0, 0, 0, 0);
            for cl in 10..18 {
                w.mobs[c].mob.carry[cl] = Item::empty();
            }
            let sp_slot = if round % 5 == 0 && p.is_multiple_of(4) { 2 } else { 0 };
            let sp = MsgSplitItemWire {
                slot: sp_slot,
                item_index: i32::from(w.mobs[c].mob.carry[sp_slot as usize].index),
                num: 10,
            }
            .encode(c as i16, 0);
            with_ctx(w, data, use_soa, |ic| exec_msg_split_item(ic, sink, c, &sp));

            w.mobs[c].mob.carry[6] = mk_item(911, 0, 0, 0, 0, 0, 0);
            let del = MsgDeleteItemWire {
                slot: 6,
                item_index: 911,
            }
            .encode(c as i16, 0);
            with_ctx(w, data, use_soa, |ic| exec_msg_delete_item(ic, sink, c, &del));
        }

        for p in 0..PLAYER_COUNT {
            let c = w.players[p];
            w.mobs[c].mob.carry[8] = Item::empty();
            let shop_npc = w.npcs[16 + (p % 10)];
            let t_pos = if p % 6 == 1 {
                w.session_state.ext[c].donate = 20;
                1
            } else if p % 6 == 2 && round % 4 == 0 {
                3
            } else if p % 6 == 3 && round % 4 == 1 {
                2
            } else {
                0
            };
            let buy = MsgBuyWire {
                raw_size: 24,
                client_tick: 0,
                target_id: shop_npc as u16,
                target_carry_pos: t_pos,
                my_carry_pos: 8,
                coin: 0,
            }
            .encode(c as i16);
            with_ctx(w, data, use_soa, |ic| exec_msg_buy(ic, sink, c, &buy));

            let sell = MsgSellWire {
                id: c as i16,
                client_tick: 0,
                target_id: w.npcs[0] as u16,
                my_type: ITEM_PLACE_CARRY as i16,
                my_pos: if p.is_multiple_of(4) { 4 } else { 8 },
            }
            .encode();
            with_ctx(w, data, use_soa, |ic| exec_msg_sell(ic, sink, c, &sell));
        }

        let dropper = w.players[(round as usize) % 8];
        w.mobs[dropper].mob.carry[9] = mk_item(911, 0, 0, 0, 0, 0, 0);
        let dgx = 2112 + (round % 6) as u16;
        let dgy = 2112u16;
        let drop = MsgDropItemWire {
            sour_type: ITEM_PLACE_CARRY,
            sour_pos: 9,
            rotate: 1,
            grid_x: dgx,
            grid_y: dgy,
            item_id: 0,
        }
        .encode(dropper as i16, 0);
        with_ctx(w, data, use_soa, |ic| exec_msg_drop_item(ic, sink, dropper, &drop));

        let dropped_id = w.item_grid.get(i32::from(dgx), i32::from(dgy));
        if dropped_id > 0 {
            w.mobs[dropper].target_x = i32::from(dgx);
            w.mobs[dropper].target_y = i32::from(dgy);
            let gi = MsgGetItemWire {
                dest_type: ITEM_PLACE_CARRY,
                dest_pos: 9,
                item_id: 10000 + dropped_id,
                grid_x: dgx,
                grid_y: dgy,
            }
            .encode(dropper as i16, 0);
            with_ctx(w, data, use_soa, |ic| exec_msg_get_item(ic, sink, dropper, &gi));
            w.mobs[dropper].target_x = 2100 + (round % 6);
            w.mobs[dropper].target_y = 2100;
        }

        let sp_dropper = w.players[((round + 3) as usize) % 8];
        let gx = w.mobs[sp_dropper].target_x + 1;
        let gy = w.mobs[sp_dropper].target_y;
        w.mobs[sp_dropper].mob.carry[19] = Item::empty();
        let sit = if round % 3 == 0 {
            mk_item(470, 0, 0, 0, 0, 0, 0)
        } else if round % 3 == 1 {
            mk_item(495, 0, 0, 0, 0, 0, 0)
        } else {
            mk_item(910, EF_HWORDCOIN, 2, EF_LWORDCOIN, 50, 0, 0)
        };
        w.spawn_ground_direct(1820, gx, gy, sit);
        let sgi = MsgGetItemWire {
            dest_type: ITEM_PLACE_CARRY,
            dest_pos: 19,
            item_id: 11820,
            grid_x: gx as u16,
            grid_y: gy as u16,
        }
        .encode(sp_dropper as i16, 0);
        with_ctx(w, data, use_soa, |ic| exec_msg_get_item(ic, sink, sp_dropper, &sgi));

        let opener = w.players[1];
        w.ground_items[1810].state = STATE_LOCKED;
        w.mobs[opener].mob.carry[1] = mk_item(773, EF_KEYID, 1, 0, 0, 0, 0);
        let up = MsgUpdateItemWire {
            id: opener as i16,
            client_tick: 0,
            item_id: 10000 + 1810,
            state: STATE_LOCKED as i16,
            height: 0,
            dummy: 0,
        }
        .encode();
        with_ctx(w, data, use_soa, |ic| exec_msg_update_item(ic, sink, opener, &up));

        let cap = MsgStandardParmWire {
            msg_type: MSG_CAPSULE_INFO_OPCODE,
            id: opener as i16,
            client_tick: 0,
            parm: 42 + round,
        }
        .encode();
        with_ctx(w, data, use_soa, |ic| exec_msg_capsule_info(ic, sink, opener, &cap));

        if round % 5 == 0 {
            let sealer = w.players[20 + ((round as usize) % 4)];
            if w.users[sealer].mode == USER_PLAY {
                let mut mob_name = [0u8; NAME_LENGTH];
                let mut hbuf = *b"Hero00";
                hbuf[4] = b'0' + ((round % 10) / 10) as u8;
                hbuf[5] = b'0' + (round % 10) as u8;
                copy_cstr_prefix(&mut mob_name, &hbuf);
                let ps = MsgPutoutSealWire {
                    sour_type: ITEM_PLACE_CARRY,
                    sour_pos: 5,
                    dest_type: ITEM_PLACE_CARRY,
                    dest_pos: 7,
                    grid_x: 2100,
                    grid_y: 2100,
                    warp_id: 1,
                    mob_name,
                }
                .encode(sealer as i16, 0);
                with_ctx(w, data, use_soa, |ic| exec_msg_putout_seal(ic, sink, sealer, &ps));
            }
        }
    }

    for i in 0..PLAYER_COUNT {
        let c = w.players[i];
        sink.hash_i32(w.mobs[c].mob.coin);
        sink.hash_i32(w.users[c].coin);
        sink.hash_i32(w.session_state.ext[c].donate);
        sink.hash_i32(i32::from(w.mobs[c].mob.skill_bonus));
        sink.hash_i32(i32::from(w.mobs[c].extra.mortal_quests[3]));
        sink.hash_i32(w.users[c].num_error);
        sink.hash_i32(i32::from(w.mobs[c].mob.carry[0].index));
        sink.hash_i32(i32::from(w.mobs[c].mob.carry[8].index));
        sink.hash_i32(i32::from(w.mobs[c].mob.carry[9].index));
    }
    sink.hash_i32(w.item_state.cfg.guild_counter);
    for n in 20..25 {
        let npc = w.npcs[n];
        sink.hash_i32(w.mobs[npc].mob.exp as i32);
    }
    for m in 115..127 {
        sink.hash_i32(i32::from(w.mob_merc[m].stock[0]));
    }
    sink.hash
}

/// Executes `seeds * reps` iterations matching `legacy_tmsrv_slice15_bench.cpp` bit-for-bit.
pub fn run_workload_slice15(data: &Slice15GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice15WorldBuffers::new(use_soa);
    let mut sink = Slice15BenchSink::new();
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = 0xcbf2_9ce4_8422_2325u64;

    for r in 0..reps {
        combined = 0xcbf2_9ce4_8422_2325u64;
        for s in 0..seeds {
            let d = run_seed(&mut w, data, &mut sink, s, use_soa);
            if r == 0 {
                digests.push(d);
            }
            combined ^= d;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
