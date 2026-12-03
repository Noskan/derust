//! Deterministic `tmsrv-core` Slice 16 trade & autotrade workload matching `legacy_tmsrv_slice16_bench.cpp`.

use dbsrv_core::protocol::ITEM_SIZE;
use dbsrv_core::protocol::types::Item;

use crate::packets::item_wire::MsgStandardParmWire;
use crate::packets::trade_wire::{
    MSG_DEPRIVATE_OPCODE, MSG_QUIT_TRADE_OPCODE, MSG_REQ_TRADE_LIST_OPCODE, MSG_SEND_AUTO_TRADE_WIRE_SIZE,
    MSG_TRADE_SIZE, MsgReqBuyWire, MsgReqShopListWire, MsgSendAutoTradeWire, MsgTradeWire, MsgTradingItemWire,
};
use crate::packets::write_header;
use crate::systems::session_state::SessionContext;
use crate::systems::trade_autotrade::{exec_msg_req_buy, exec_msg_send_auto_trade};
use crate::systems::trade_misc::{
    exec_msg_deprivate, exec_msg_quit_trade, exec_msg_req_shop_list, exec_msg_req_trade_list,
};
use crate::systems::trade_p2p::exec_msg_trade;
use crate::systems::trade_state::{TradeContext, remove_trade_full};
use crate::systems::trade_swap::exec_msg_trading_item;
use crate::systems::world_event_state::WorldEventContext;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ITEM_PLACE_EQUIP, MAX_AUTOTRADE, MAX_GUILDZONE, MAX_TRADE};
pub use crate::workload_slice16_data::Slice16GameData;
use crate::workload_slice16_setup::{PLAYER_COUNT, Slice16WorldBuffers, xorshift32};
use crate::workload_slice16_sink::Slice16BenchSink;

#[inline]
fn with_ctx(
    w: &mut Slice16WorldBuffers,
    data: &Slice16GameData,
    use_soa: bool,
    f: impl FnOnce(&mut TradeContext<'_, '_, '_>),
) {
    let guild_imposto_id = w.guild_imposto_id;
    let mut wctx = WorldEventContext {
        mobs: &mut w.mobs,
        users: &mut w.users,
        ground_items: &mut w.ground_items,
        mob_grid: &mut w.mob_grid,
        item_grid: &mut w.item_grid,
        heights: &w.heights,
        item_list: &data.items,
        lang: &data.lang,
        guild_names: &mut w.guild_names,
        rejects: &mut w.rejects,
        guild_info: &mut w.guild_info,
        guild_war: &mut w.guild_war,
        guild_ally: &mut w.guild_ally,
        pista: &mut w.pista,
        charged_guild_list: &w.charged_guild_list,
        tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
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
    let mut tctx = TradeContext {
        sess: &mut sctx,
        guild_imposto_id: &guild_imposto_id,
        state: &mut w.trade_state,
        slot_soa: w.slot_soa.as_mut(),
    };
    f(&mut tctx);
}

#[inline]
fn hash_item_slice(sink: &mut Slice16BenchSink, items: &[Item]) {
    let mut buf = [0u8; ITEM_SIZE];
    for it in items {
        dbsrv_core::protocol::account_codec::encode_item(it, &mut buf);
        sink.hash_bytes(&buf);
    }
}

fn run_one_seed(
    w: &mut Slice16WorldBuffers,
    sink: &mut Slice16BenchSink,
    data: &Slice16GameData,
    seed: u32,
    use_soa: bool,
) -> u64 {
    w.setup_seed(seed);
    sink.reset(100_000, PLAYER_COUNT);

    for round in 0..256usize {
        w.ws.current_time += 50;
        sink.current_time = w.ws.current_time;
        let c1 = 1 + (xorshift32(&mut w.seed_rng) % 24) as usize;
        let mut c2 = 1 + (xorshift32(&mut w.seed_rng) % 24) as usize;
        if c2 == c1 {
            c2 = (c1 % 24) + 1;
        }

        // 1. SendAutoTrade + ReqTradeList + ReqBuy
        let mut title = [0u8; 24];
        title[..4].copy_from_slice(b"Shop");
        title[4] = b'0' + (c1 / 10) as u8;
        title[5] = b'0' + (c1 % 10) as u8;
        let mut items = [Item::empty(); MAX_AUTOTRADE];
        let mut carry_pos = [0i8; MAX_AUTOTRADE];
        let mut coin = [0i32; MAX_AUTOTRADE];
        for i in 0..MAX_AUTOTRADE {
            let slot = (round * 2 + i) % 108;
            carry_pos[i] = slot as i8;
            items[i] = w.users[c1].cargo[slot];
            coin[i] = 150_000 + (i as i32) * 10_000;
        }
        let sat = MsgSendAutoTradeWire {
            title,
            items,
            carry_pos,
            coin,
            tax: 0,
            index: 0,
        }
        .encode(0, c1 as i16, 0);
        const _: usize = MSG_SEND_AUTO_TRADE_WIRE_SIZE;
        with_ctx(w, data, use_soa, |ctx| exec_msg_send_auto_trade(ctx, sink, c1, &sat));

        let rtl = MsgStandardParmWire {
            msg_type: MSG_REQ_TRADE_LIST_OPCODE,
            id: c2 as i16,
            client_tick: 0,
            parm: c1 as i32,
        }
        .encode();
        with_ctx(w, data, use_soa, |ctx| exec_msg_req_trade_list(ctx, sink, c2, &rtl));

        let buy_slot = round % MAX_AUTOTRADE;
        let rb = MsgReqBuyWire {
            pos: buy_slot as i32,
            target_id: c1 as u16,
            price: w.users[c1].auto_trade_coin[buy_slot],
            tax: i32::from(w.users[c1].auto_trade_tax),
            item: w.users[c1].auto_trade_items[buy_slot],
        }
        .encode(c2 as i16, 0);
        with_ctx(w, data, use_soa, |ctx| exec_msg_req_buy(ctx, sink, c2, &rb));

        // 2. TradingItem swaps (4 per round, hitting Cargo[126..127] compaction)
        for k in 0..4 {
            let (sp, ss, dp, ds) = match k {
                0 => (
                    ITEM_PLACE_CARRY as u8,
                    ((round * 3) % 45) as u8,
                    ITEM_PLACE_CARGO as u8,
                    ((round * 7) % 120) as u8,
                ),
                1 => (ITEM_PLACE_CARRY as u8, 0, ITEM_PLACE_CARRY as u8, 5),
                2 => (ITEM_PLACE_CARRY as u8, 3, ITEM_PLACE_EQUIP as u8, 14),
                _ => (
                    ITEM_PLACE_CARRY as u8,
                    ((round % 40) + 1) as u8,
                    ITEM_PLACE_CARGO as u8,
                    126,
                ),
            };
            let ti = MsgTradingItemWire {
                dest_place: dp,
                dest_slot: ds,
                src_place: sp,
                src_slot: ss,
                warp_id: 1001,
            }
            .encode(c2 as i16, 0);
            with_ctx(w, data, use_soa, |ctx| exec_msg_trading_item(ctx, sink, c2, &ti));
        }

        // 3. REQShopList & Deprivate
        let rsl = MsgReqShopListWire {
            target_id: (1000 + (round % 8)) as u16,
        }
        .encode(c2 as i16, 0);
        with_ctx(w, data, use_soa, |ctx| exec_msg_req_shop_list(ctx, sink, c2, &rsl));

        let dep = MsgStandardParmWire {
            msg_type: MSG_DEPRIVATE_OPCODE,
            id: c1 as i16,
            client_tick: 0,
            parm: c2 as i32,
        }
        .encode();
        with_ctx(w, data, use_soa, |ctx| exec_msg_deprivate(ctx, sink, c1, &dep));

        // 4. Real 5-step 2-player P2P Trade handshake + QuitTrade
        let p3 = ((c1 + 2) % 24) + 1;
        let p4 = ((c1 + 3) % 24) + 1;
        w.users[p3].trade_mode = 0;
        w.users[p4].trade_mode = 0;
        with_ctx(w, data, use_soa, |ctx| {
            remove_trade_full(ctx, sink, p3);
            remove_trade_full(ctx, sink, p4);
        });

        let t1_init = MsgTradeWire {
            key_word: 0,
            check_sum: 0,
            client_tick: 0,
            items: [Item::empty(); MAX_TRADE],
            carry_pos: [-1i8; MAX_TRADE],
            trade_money: 0,
            my_check: 0,
            opponent_id: p4 as u16,
        }
        .encode(p3 as i16);
        with_ctx(w, data, use_soa, |ctx| exec_msg_trade(ctx, sink, p3, &t1_init));

        let mut cp4 = [-1i8; MAX_TRADE];
        cp4[0] = 0;
        let mut it4 = [Item::empty(); MAX_TRADE];
        it4[0] = w.mobs[p4].mob.carry[0];
        let mut t2 = MsgTradeWire {
            key_word: 0,
            check_sum: 0,
            client_tick: 0,
            items: it4,
            carry_pos: cp4,
            trade_money: 25_000,
            my_check: 0,
            opponent_id: p3 as u16,
        };
        let t2_raw = t2.encode(p4 as i16);
        with_ctx(w, data, use_soa, |ctx| exec_msg_trade(ctx, sink, p4, &t2_raw));

        let mut cp3 = [-1i8; MAX_TRADE];
        cp3[0] = 0;
        let mut it3 = [Item::empty(); MAX_TRADE];
        it3[0] = w.mobs[p3].mob.carry[0];
        let mut t1 = MsgTradeWire {
            key_word: 0,
            check_sum: 0,
            client_tick: 0,
            items: it3,
            carry_pos: cp3,
            trade_money: 50_000,
            my_check: 0,
            opponent_id: p4 as u16,
        };
        let t1_raw = t1.encode(p3 as i16);
        with_ctx(w, data, use_soa, |ctx| exec_msg_trade(ctx, sink, p3, &t1_raw));

        t1.my_check = 1;
        t1.key_word = 7;
        t1.check_sum = 99;
        let t1c: [u8; MSG_TRADE_SIZE] = t1.encode(p3 as i16);
        with_ctx(w, data, use_soa, |ctx| exec_msg_trade(ctx, sink, p3, &t1c));

        t2.my_check = 1;
        t2.key_word = 7;
        t2.check_sum = 99;
        let t2c: [u8; MSG_TRADE_SIZE] = t2.encode(p4 as i16);
        with_ctx(w, data, use_soa, |ctx| exec_msg_trade(ctx, sink, p4, &t2c));

        let mut qt = [0u8; 12];
        write_header(&mut qt, 12, MSG_QUIT_TRADE_OPCODE, c1 as i16, 0);
        with_ctx(w, data, use_soa, |ctx| exec_msg_quit_trade(ctx, sink, c1, &qt));
    }

    for c in 1..=PLAYER_COUNT {
        sink.hash_i32(w.mobs[c].mob.coin);
        sink.hash_i32(w.users[c].coin);
        sink.hash_i32(w.users[c].trade_mode);
        sink.hash_i32(i32::from(w.trade_state.user_trades[c].opponent_id()));
        hash_item_slice(sink, &w.mobs[c].mob.equip);
        hash_item_slice(sink, &w.mobs[c].mob.carry);
        hash_item_slice(sink, &w.users[c].cargo);
    }
    sink.hash
}

/// Executes the Slice 16 deterministic parity/benchmark workload.
#[must_use]
pub fn run_workload_slice16(data: &Slice16GameData, seeds: u32, reps: u32, use_soa: bool) -> (Vec<u64>, u64) {
    let mut w = Slice16WorldBuffers::new(use_soa);
    if let Some(soa) = w.slot_soa.as_mut() {
        soa.init_grid_lut(&data.items);
    }
    let mut sink = Slice16BenchSink::new();
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = 0xcbf2_9ce4_8422_2325u64;

    for r in 0..reps {
        for s in 0..seeds {
            let h = run_one_seed(&mut w, &mut sink, data, s, use_soa);
            if r == 0 {
                digests.push(h);
            }
            combined ^= h;
            combined = combined.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (digests, combined)
}
