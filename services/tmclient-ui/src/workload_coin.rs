//! Deterministic Workload 4 (`OnControl_Money`, `OnControl_CargoMoney`, `OnControl_InputOk`,
//! `OnControl_AutoTrade667`, and `OnControl_TradeCheck`) mirroring `bench_parity_legacy.cpp` 1:1.

use tmclient_common::effects::EF_AMOUNT;
use tmclient_common::types::{BonusEffect, Item};
use tmclient_inventory::grid_types::{GridItemType, GridKind, check_type};

use crate::input_coin::{
    InputOkContext, SplitItemContext, eval_autotrade_start, eval_cargo_money_button, eval_input_ok, eval_money_button,
    eval_trade_check,
};
use crate::text_format::{copy_cstr, write_padded_i64};
use crate::workload::{FnvHash, Lcg, Wave6Assets, Wave6Rig};

/// Runs Workload 4 and returns the updated `server_time`.
pub fn run_workload_4(
    rng: &mut Lcg,
    rig: &mut Wave6Rig,
    assets: &Wave6Assets,
    legacy_compat: bool,
    mut server_time: u32,
    h: &mut FnvHash,
) -> u32 {
    rig.mob_state.coin = 50_000_000 + rng.range(0, 40_000_000);
    let cargo_coin = 30_000_000 + rng.range(0, 20_000_000);
    let mut coin_msg_type = 0_i32;
    let mut last_check_time = 0_u32;
    let mut trade_check_btn = false;
    let mut edit_gold = [0_u8; 32];
    let mut autotrade_occ = [false; 10];
    let mut last_autotrade_pos = -1_i32;

    // 4a. Cargo deposit via OnControl_Money + "all" + InputOk
    let p_dep = eval_money_button(false, true, false, false, rig.trade.trade_money);
    if p_dep.opened {
        coin_msg_type = p_dep.coin_msg_type;
    }
    copy_cstr(&mut edit_gold, b"all");
    for _ in 0..2 {
        run_input_step(
            rig,
            &mut edit_gold,
            coin_msg_type,
            server_time,
            cargo_coin,
            &mut last_check_time,
            &mut last_autotrade_pos,
            &mut autotrade_occ,
            None,
            None,
            legacy_compat,
        );
    }

    // 4b. Cargo withdraw via OnControl_CargoMoney + numeric InputOk
    let p_wd = eval_cargo_money_button(false, rig.autotrade_visible, true);
    if p_wd.opened {
        coin_msg_type = p_wd.coin_msg_type;
    }
    write_num_cstr(&mut edit_gold, rng.range(1000, 15_000_000));
    run_input_step(
        rig,
        &mut edit_gold,
        coin_msg_type,
        server_time,
        cargo_coin,
        &mut last_check_time,
        &mut last_autotrade_pos,
        &mut autotrade_occ,
        None,
        None,
        legacy_compat,
    );

    // 4c. Trade gold + TradeCheck
    rig.trade.trade_money = 0;
    let p_tr = eval_money_button(false, false, false, true, rig.trade.trade_money);
    if p_tr.opened {
        coin_msg_type = p_tr.coin_msg_type;
    }
    write_num_cstr(&mut edit_gold, rng.range(1, 999));
    server_time += 2000;
    run_input_step(
        rig,
        &mut edit_gold,
        coin_msg_type,
        server_time,
        cargo_coin,
        &mut last_check_time,
        &mut last_autotrade_pos,
        &mut autotrade_occ,
        None,
        None,
        legacy_compat,
    );
    server_time += 3000;
    if let Ok(pkt) = eval_trade_check(&mut rig.trade, &mut trade_check_btn, &mut last_check_time, server_time) {
        rig.push_packet(&pkt);
    }

    // 4d. AutoTrade title (mode 3), item price placement (mode 4), and AutoTrade667
    let mut cargo_item = Item::empty();
    cargo_item.index = assets.valid_weapons[0];
    coin_msg_type = 3;
    copy_cstr(&mut edit_gold, b"Loja Segura");
    run_input_step(
        rig,
        &mut edit_gold,
        coin_msg_type,
        server_time,
        cargo_coin,
        &mut last_check_time,
        &mut last_autotrade_pos,
        &mut autotrade_occ,
        None,
        None,
        legacy_compat,
    );
    coin_msg_type = 4;
    last_autotrade_pos = 1;
    write_num_cstr(&mut edit_gold, rng.range(10_000, 50_000_000));
    run_input_step(
        rig,
        &mut edit_gold,
        coin_msg_type,
        server_time,
        cargo_coin,
        &mut last_check_time,
        &mut last_autotrade_pos,
        &mut autotrade_occ,
        Some(cargo_item),
        None,
        legacy_compat,
    );
    if let Ok(pkt) = eval_autotrade_start(&mut rig.autotrade, 100) {
        rig.push_packet(&pkt);
    }

    // 4e. Stack split (mode 12) + Bet/War/Ally (modes 7, 9, 10)
    let mut split_item = Item::empty();
    split_item.index = 401;
    split_item.effects[0] = BonusEffect {
        effect: EF_AMOUNT as u8,
        value: 10,
    };
    let split_ctx = SplitItemContext {
        item: split_item,
        cell_x: 2,
        cell_y: 1,
        grid_control_id: 67_072,
        check_type_result: check_type(GridItemType::None, GridKind::Default),
    };
    coin_msg_type = 12;
    write_num_cstr(&mut edit_gold, rng.range(1, 9));
    run_input_step(
        rig,
        &mut edit_gold,
        coin_msg_type,
        server_time,
        cargo_coin,
        &mut last_check_time,
        &mut last_autotrade_pos,
        &mut autotrade_occ,
        None,
        Some(split_ctx),
        legacy_compat,
    );

    for m in [7, 9, 10] {
        coin_msg_type = m;
        write_num_cstr(&mut edit_gold, rng.range(100, 50_000));
        run_input_step(
            rig,
            &mut edit_gold,
            coin_msg_type,
            server_time,
            cargo_coin,
            &mut last_check_time,
            &mut last_autotrade_pos,
            &mut autotrade_occ,
            None,
            None,
            legacy_compat,
        );
    }

    h.cstr(&rig.autotrade.desc);
    h.i32(rig.autotrade.trade_money[0]);
    h.i16(i16::from(rig.autotrade.carry_pos[0]));
    h.i32(rig.trade.trade_money);
    h.u8(rig.trade.my_check);

    server_time
}

#[allow(clippy::too_many_arguments)]
fn run_input_step(
    rig: &mut Wave6Rig,
    edit_gold: &mut [u8; 32],
    coin_msg_type: i32,
    server_time: u32,
    cargo_coin: i32,
    last_check_time: &mut u32,
    last_autotrade_pos: &mut i32,
    autotrade_occ: &mut [bool; 10],
    cargo_item: Option<Item>,
    split_ctx: Option<SplitItemContext>,
    legacy_compat: bool,
) {
    let out = eval_input_ok(
        edit_gold,
        &mut rig.trade,
        &mut rig.autotrade,
        &mut rig.chat_router,
        &InputOkContext {
            coin_msg_type,
            my_id: 100,
            char_id: 100,
            my_name: b"Hero",
            peer_name: Some(b"Rival"),
            server_time,
            inv_coin: rig.mob_state.coin,
            cargo_coin,
            last_autotrade_pos: *last_autotrade_pos,
            autotrade_slot_occupied: *autotrade_occ,
            cargo_item_at_pos: cargo_item,
            split_ctx,
            curse_rules: &[],
            legacy_compat,
        },
    );
    if let Some(rep) = out.replace_edit_text {
        *edit_gold = rep;
    }
    if out.open_autotrade_setup {
        *autotrade_occ = [false; 10];
        rig.autotrade_visible = true;
    }
    if let Some((slot, _, _)) = out.placed_autotrade_slot {
        autotrade_occ[slot] = true;
    }
    if out.clear_last_autotrade_pos {
        *last_autotrade_pos = -1;
    }
    if let Some(ts) = out.updated_last_check_time {
        *last_check_time = ts;
    }
    if let Some(p16) = out.packet_16 {
        rig.push_packet(&p16);
    }
    if let Some(p24) = out.packet_24 {
        rig.push_packet(&p24);
    }
    if let Some(p156) = out.packet_156 {
        rig.push_packet(&p156);
    }
    if let Some(p160) = out.packet_160 {
        rig.push_packet(&p160);
    }
    if out.close_dialog {
        edit_gold[0] = 0;
    }
}

#[inline]
fn write_num_cstr(dst: &mut [u8; 32], val: i32) {
    let n = write_padded_i64(&mut dst[..28], i64::from(val), 0, b' ');
    dst[n] = 0;
}
