//! Trade, equipment movement, storage NPC, personal shop, and Deprivate scenarios (`sc_trade.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::stack::get_item_amount;
use tmsrv_core::packets::trade_wire::{
    MSG_CNF_CHECK_OPCODE, MSG_DEPRIVATE_OPCODE, MSG_QUIT_TRADE_OPCODE, MSG_REQ_TRADE_LIST_OPCODE, MSG_TRADE_OPCODE,
    MSG_TRADING_ITEM_OPCODE,
};
use tmsrv_core::tables::db_message_tables::MSG_DB_SAVE_MOB_OPCODE;
use tmsrv_core::tables::effects::EF_AMOUNT;
use tmsrv_core::tables::{
    MAX_AUTOTRADE, MAX_MOB, MAX_TRADE, MAX_USER, MOB_PEACE, MSG_SEND_AUTO_TRADE_OPCODE, MSG_UPDATE_CARRY_OPCODE,
    MSG_UPDATE_EQUIP_OPCODE, MSG_UPDATE_SCORE_OPCODE,
};

use crate::harness::{CharSpec, ScenarioEnv, make_item};
use crate::packet::latin1_cstr;
use crate::packet_sc::{encode_req_buy, encode_send_auto_trade, encode_trade, encode_trading_item_warp};
use crate::scenarios::{
    NN_ITEM_SOLD, NN_NEWBIEEVENTSERVER, NN_NOT_CONNECTED, NN_ONLY_GUILD_MASTER_CAN_HI, NN_ONLY_VILLAGE,
};

fn build_offer(env: &ScenarioEnv, pid: usize, opponent: usize, slots: &[usize], money: i32, check: bool) -> Vec<u8> {
    let mut items = [Item::empty(); MAX_TRADE];
    let mut carry_pos = [-1i8; MAX_TRADE];
    for (i, &s) in slots.iter().take(MAX_TRADE).enumerate() {
        items[i] = env.world.mobs[pid].mob.carry[s];
        carry_pos[i] = s as i8;
    }
    encode_trade(
        pid as i16,
        env.sink.tick_ms(),
        items,
        carry_pos,
        money,
        u8::from(check),
        opponent as u16,
    )
}

pub fn trade_equip_weapon_from_carry(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        edit: Some(Box::new(|m, _| {
            m.carry[0] = m.equip[6];
            m.equip[6] = Item::empty();
        })),
        ..CharSpec::default()
    })?;
    let other = env.login(CharSpec::default())?;
    env.teleport(other.id, env.px(p.id) + 2, env.py(p.id))?;
    let blade = env.world.mobs[p.id].mob.carry[0];
    if blade.index <= 0 {
        return Err("o BaseMob TK sem arma em Equip[6]".to_owned());
    }
    env.clear_inbox(p.id);
    env.clear_inbox(other.id);
    env.move_item(p.id, 1, 0, 0, 6);
    env.check_eq(env.world.mobs[p.id].mob.equip[6].index, blade.index, "equipped");
    env.check_eq(env.world.mobs[p.id].mob.carry[0].index, 0, "carry[0] cleared");
    env.check(env.got_packet(p.id, MSG_TRADING_ITEM_OPCODE, |_| true), || {
        "sem eco _MSG_TradingItem".to_owned()
    });
    env.check(env.got_packet(p.id, MSG_UPDATE_SCORE_OPCODE, |_| true), || {
        "sem _MSG_UpdateScore".to_owned()
    });
    env.check(env.got_packet(other.id, MSG_UPDATE_EQUIP_OPCODE, |_| true), || {
        "other sem _MSG_UpdateEquip".to_owned()
    });

    env.move_item(p.id, 0, 6, 1, 0);
    env.check_eq(env.world.mobs[p.id].mob.carry[0].index, blade.index, "unequipped");
    env.check_eq(env.world.mobs[p.id].mob.equip[6].index, 0, "equip[6] cleared");

    env.clear_inbox(p.id);
    env.move_item(p.id, 1, 0, 1, 35);
    env.check_eq(
        env.world.mobs[p.id].mob.carry[0].index,
        blade.index,
        "locked slot refused",
    );
    env.check_eq(env.world.mobs[p.id].mob.carry[35].index, 0, "carry[35] empty");
    env.check(!env.got_packet(p.id, MSG_TRADING_ITEM_OPCODE, |_| true), || {
        "movimento bloqueado não deveria ecoar".to_owned()
    });
    Ok(())
}

pub fn trade_cargo_needs_storage_npc(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let keeper = env
        .world
        .mobs
        .iter()
        .enumerate()
        .take(MAX_MOB)
        .skip(MAX_USER)
        .find(|(_, m)| m.mode == MOB_PEACE && m.mob.merchant == 2)
        .map(|(i, _)| i)
        .ok_or_else(|| "nenhum NPC de baú (Merchant 2) no mundo".to_owned())?;
    let potion = env.world.mobs[p.id].mob.carry[1];

    let pkt = encode_trading_item_warp(p.id as i16, env.sink.tick_ms(), 1, 1, 2, 0, keeper as u16);
    env.send_raw(p.id, pkt.clone());
    env.check_eq(env.world.users[p.id].cargo[0].index, 0, "far cargo refused");

    let (kx, ky) = (env.world.mobs[keeper].target_x, env.world.mobs[keeper].target_y);
    env.teleport(p.id, kx + 1, ky + 1)?;
    env.send_raw(p.id, pkt);
    env.check_eq(env.world.users[p.id].cargo[0].index, potion.index, "deposited to cargo");
    env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "carry[1] emptied");
    let kname = latin1_cstr(&env.world.mobs[keeper].mob.mob_name);
    env.note(format!("baú: {kname} em {kx},{ky}"));
    Ok(())
}

pub fn trade_two_players_exchange(env: &mut ScenarioEnv) -> Result<(), String> {
    let a = env.login(CharSpec {
        coin: 5_000,
        carry: vec![(10, make_item(413, EF_AMOUNT, 4, 0, 0, 0, 0))],
        ..CharSpec::default()
    })?;
    let b = env.login(CharSpec {
        coin: 100,
        ..CharSpec::default()
    })?;
    env.teleport(b.id, env.px(a.id) + 1, env.py(a.id))?;

    let m = build_offer(env, a.id, b.id, &[], 0, false);
    env.send_raw(a.id, m);
    if !env.got_packet(b.id, MSG_TRADE_OPCODE, |_| true) {
        return Err("o pedido de troca não chegou a B".to_owned());
    }
    let r = build_offer(env, b.id, a.id, &[], 0, false);
    env.send_raw(b.id, r);
    if !env.got_packet(a.id, MSG_TRADE_OPCODE, |p| usize::from(p.rd_u16(154)) == b.id) {
        return Err("a resposta de B não chegou a A".to_owned());
    }

    let m2 = build_offer(env, a.id, b.id, &[10], 1_500, false);
    env.send_raw(a.id, m2);
    let b_seen_money = env
        .last_packet(b.id, MSG_TRADE_OPCODE, |_| true)
        .map_or(-1, |p| p.rd_i32(148));
    env.check_eq(b_seen_money, 1_500, "B saw TradeMoney");

    let m_chk = build_offer(env, a.id, b.id, &[10], 1_500, true);
    env.clear_inbox(a.id);
    env.send_raw(a.id, m_chk);
    env.check(env.got_packet(a.id, MSG_CNF_CHECK_OPCODE, |_| true), || {
        "A sem _MSG_CNFCheck".to_owned()
    });

    let saves = env.count_db(MSG_DB_SAVE_MOB_OPCODE);
    let r_chk = build_offer(env, b.id, a.id, &[], 0, true);
    env.send_raw(b.id, r_chk);
    env.check_eq(env.world.mobs[a.id].mob.carry[10].index, 0, "A carry[10] sent");
    env.check_eq(env.world.mobs[a.id].mob.coin, 3_500, "A coin=3500");
    env.check_eq(env.world.mobs[b.id].mob.coin, 1_600, "B coin=1600");
    let got_slot = env.find_carry(b.id, 413);
    let got_ok = got_slot.is_some_and(|s| get_item_amount(&env.world.mobs[b.id].mob.carry[s]) == 4);
    env.check(got_ok, || "B não recebeu a pilha".to_owned());
    env.check(env.got_packet(a.id, MSG_UPDATE_CARRY_OPCODE, |_| true), || {
        "A sem _MSG_UpdateCarry".to_owned()
    });
    env.check(env.got_packet(b.id, MSG_UPDATE_CARRY_OPCODE, |_| true), || {
        "B sem _MSG_UpdateCarry".to_owned()
    });
    env.check(env.got_packet(a.id, MSG_QUIT_TRADE_OPCODE, |_| true), || {
        "A sem _MSG_QuitTrade".to_owned()
    });
    env.check_eq(env.count_db(MSG_DB_SAVE_MOB_OPCODE), saves + 2, "2 DB saves");
    env.check_eq(env.world.trade.user_trades[a.id].opponent_id(), 0, "A trade cleared");
    Ok(())
}

pub fn trade_quit_and_tamper(env: &mut ScenarioEnv) -> Result<(), String> {
    let a = env.login(CharSpec {
        carry: vec![
            (10, make_item(413, EF_AMOUNT, 4, 0, 0, 0, 0)),
            (11, make_item(413, EF_AMOUNT, 9, 0, 0, 0, 0)),
        ],
        ..CharSpec::default()
    })?;
    let b = env.login(CharSpec::default())?;
    env.teleport(b.id, env.px(a.id) + 1, env.py(a.id))?;
    let m = build_offer(env, a.id, b.id, &[], 0, false);
    env.send_raw(a.id, m);
    let r = build_offer(env, b.id, a.id, &[], 0, false);
    env.send_raw(b.id, r);
    if usize::from(env.world.trade.user_trades[a.id].opponent_id()) != b.id {
        return Err("troca não abriu".to_owned());
    }
    env.clear_inbox(a.id);
    env.clear_inbox(b.id);
    env.send_signal(a.id, MSG_QUIT_TRADE_OPCODE);
    env.check(env.got_packet(a.id, MSG_QUIT_TRADE_OPCODE, |_| true), || {
        "A sem _MSG_QuitTrade".to_owned()
    });
    env.check(env.got_packet(b.id, MSG_QUIT_TRADE_OPCODE, |_| true), || {
        "B sem _MSG_QuitTrade".to_owned()
    });
    env.check_eq(env.world.trade.user_trades[a.id].opponent_id(), 0, "A trade=0");
    env.check_eq(env.world.trade.user_trades[b.id].opponent_id(), 0, "B trade=0");

    env.step(1_000);
    let m2 = build_offer(env, a.id, b.id, &[], 0, false);
    env.send_raw(a.id, m2);
    let r2 = build_offer(env, b.id, a.id, &[], 0, false);
    env.send_raw(b.id, r2);
    let offered = build_offer(env, a.id, b.id, &[10], 0, false);
    env.send_raw(a.id, offered);
    env.clear_inbox(b.id);
    let swapped = build_offer(env, a.id, b.id, &[11], 0, false);
    env.send_raw(a.id, swapped);
    env.check(env.got_packet(b.id, MSG_QUIT_TRADE_OPCODE, |_| true), || {
        "tamper não fechou a troca".to_owned()
    });
    env.check_eq(env.world.trade.user_trades[a.id].opponent_id(), 0, "A trade cleared");
    env.check_eq(env.world.mobs[a.id].mob.carry[10].index, 413, "slot 10 kept");
    env.check_eq(env.world.mobs[a.id].mob.carry[11].index, 413, "slot 11 kept");
    Ok(())
}

pub fn trade_personal_shop(env: &mut ScenarioEnv) -> Result<(), String> {
    let seller = env.login(CharSpec::default())?;
    let stock = make_item(413, EF_AMOUNT, 5, 0, 0, 0, 0);
    env.world.users[seller.id].cargo[3] = stock;
    let mut items = [Item::empty(); MAX_AUTOTRADE];
    let mut carry_pos = [-1i8; MAX_AUTOTRADE];
    let mut coin = [0i32; MAX_AUTOTRADE];
    items[0] = stock;
    carry_pos[0] = 3;
    coin[0] = 1_000;
    let shop_pkt = encode_send_auto_trade(
        seller.id as i16,
        env.sink.tick_ms(),
        "Loja do cenario",
        items,
        carry_pos,
        coin,
    );

    env.world.world_state.newbie_event_server = 0;
    env.world.sync_shared_scalars();
    env.send_raw(seller.id, shop_pkt.clone());
    env.check(env.saw_message(seller.id, NN_NEWBIEEVENTSERVER), || {
        "esperado _NN_NEWBIEEVENTSERVER".to_owned()
    });

    env.world.world_state.newbie_event_server = 1;
    env.world.sync_shared_scalars();
    env.clear_inbox(seller.id);
    env.send_raw(seller.id, shop_pkt.clone());
    env.check(env.saw_message(seller.id, NN_ONLY_VILLAGE), || {
        "esperado _NN_OnlyVillage".to_owned()
    });
    env.check_eq(env.world.users[seller.id].trade_mode, 0, "trade_mode stays 0");

    env.teleport(seller.id, 2100, 2100)?;
    env.clear_inbox(seller.id);
    env.send_raw(seller.id, shop_pkt);
    if env.world.users[seller.id].trade_mode != 1 {
        return Err("a loja não abriu em Armia".to_owned());
    }
    env.check(env.got_packet(seller.id, MSG_SEND_AUTO_TRADE_OPCODE, |_| true), || {
        "seller sem _MSG_SendAutoTrade".to_owned()
    });

    let buyer = env.login(CharSpec {
        coin: 5_000,
        ..CharSpec::default()
    })?;
    env.teleport(buyer.id, 2102, 2100)?;
    env.clear_inbox(buyer.id);
    env.send_parm(buyer.id, MSG_REQ_TRADE_LIST_OPCODE, seller.id as i32);
    let list = env
        .last_packet(buyer.id, MSG_SEND_AUTO_TRADE_OPCODE, |_| true)
        .cloned()
        .ok_or_else(|| "a lista da loja pessoal não chegou".to_owned())?;
    env.check_eq(list.rd_item(36).index, 413, "list item[0]=413");
    env.check_eq(list.rd_i32(144), 1_000, "list coin[0]=1000");

    let tax = i32::from(env.world.users[seller.id].auto_trade_tax);
    let bad_buy = encode_req_buy(
        buyer.id as i16,
        env.sink.tick_ms(),
        0,
        seller.id as u16,
        999,
        tax,
        stock,
    );
    env.send_raw(buyer.id, bad_buy);
    env.check_eq(env.world.mobs[buyer.id].mob.coin, 5_000, "wrong price refused");

    let seller_cargo_coin = env.world.users[seller.id].coin;
    env.clear_inbox(seller.id);
    let ok_buy = encode_req_buy(
        buyer.id as i16,
        env.sink.tick_ms(),
        0,
        seller.id as u16,
        1_000,
        tax,
        stock,
    );
    env.send_raw(buyer.id, ok_buy);
    env.check_eq(env.world.mobs[buyer.id].mob.coin, 4_000, "buyer paid 1000");
    env.check(env.find_carry(buyer.id, 413).is_some(), || {
        "buyer não recebeu 413".to_owned()
    });
    env.check_eq(env.world.users[seller.id].cargo[3].index, 0, "seller cargo[3] cleared");
    env.check_eq(
        env.world.users[seller.id].coin,
        seller_cargo_coin + 1_000,
        "seller paid",
    );
    env.check(env.saw_message(seller.id, NN_ITEM_SOLD), || {
        "esperado _NN_ItemSold".to_owned()
    });
    Ok(())
}

pub fn trade_deprivate_needs_guild_master(env: &mut ScenarioEnv) -> Result<(), String> {
    let a = env.login(CharSpec::default())?;
    let b = env.login(CharSpec::default())?;
    env.send_parm(a.id, MSG_DEPRIVATE_OPCODE, b.id as i32);
    env.check(env.saw_message(a.id, NN_ONLY_GUILD_MASTER_CAN_HI), || {
        "esperado _NN_Only_Guild_Master_Can".to_owned()
    });
    env.clear_inbox(a.id);
    env.send_parm(a.id, MSG_DEPRIVATE_OPCODE, (MAX_USER - 1) as i32);
    env.check(env.saw_message(a.id, NN_NOT_CONNECTED), || {
        "esperado _NN_Not_Connected".to_owned()
    });
    Ok(())
}
