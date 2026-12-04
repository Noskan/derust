//! Item scenarios part A: drops, shops, potions, bank, delete, refused-use, drop-disabled (`sc_items.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::stack::get_item_amount;
use tmsrv_core::packets::item_wire::{MSG_DEPOSIT_OPCODE, MSG_WITHDRAW_OPCODE};
use tmsrv_core::tables::mob_killed_tables::MSG_DB_ITEM_DAY_LOG_OPCODE;
use tmsrv_core::tables::{
    MAX_CARRY, MAX_ITEMLIST, MAX_MOB, MAX_SHOPLIST, MAX_USER, MOB_EMPTY, MSG_SEND_ITEM_OPCODE, MSG_SHOP_LIST_OPCODE,
    MSG_UPDATE_CARGO_COIN_OPCODE, USER_PLAY,
};

use crate::harness::{CharSpec, ScenarioEnv, make_item};
use crate::packet::latin1_cstr;
use crate::packet_sc::{encode_delete_item, encode_drop_item};
use crate::scenarios::{NN_CANT_DEPOSIT_THAT_MUCH, NN_CANT_WITHDRAW_THAT_MUCH, NN_NOT_ENOUGH_MONEY};

pub fn items_monster_drop_carry11(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut target = 0usize;
    let mut best = i32::MAX;
    for (i, m) in env.world.mobs.iter().enumerate().take(MAX_MOB).skip(MAX_USER) {
        let it = m.mob.carry[11];
        let level = i32::from(m.mob.current_score.level);
        if m.mode != MOB_EMPTY
            && m.mob.merchant == 0
            && m.mob.current_score.hp > 0
            && it.index > 390
            && (it.index as usize) < MAX_ITEMLIST
            && it.index != 454
            && m.generate_index > 0
            && level < best
        {
            target = i;
            best = level;
        }
    }
    if target == 0 {
        return Err("nenhum monstro no mundo com Carry[11] que pode cair".to_owned());
    }
    let item = env.world.mobs[target].mob.carry[11].index;
    let mname = latin1_cstr(&env.world.mobs[target].mob.mob_name);
    let eq13 = env.world.mobs[target].mob.equip[13].index;
    env.note(format!("{mname}: Equip[13] {eq13}"));
    env.world.mobs[target].mob.equip[13] = Item::empty();
    env.world.mobs[target].mob.current_score.hp = 1;
    env.world.mobs[target].mob.current_score.damage = 0;
    env.world.mobs[target].mob.current_score.int_stat = 0;
    env.world.mobs[target].mob.magic = 0;

    let p = env.login(CharSpec {
        level: 350,
        empty_carry: true,
        ..CharSpec::default()
    })?;
    env.world.mobs[p.id].mob.current_score.hp = env.world.mobs[p.id].mob.current_score.max_hp;
    let (tx, ty) = (env.world.mobs[target].target_x, env.world.mobs[target].target_y);
    env.teleport(p.id, tx + 1, ty)?;
    if env.kill(p.id, target, 60).is_none() {
        return Err(format!(
            "{mname} ({target}) não morreu (hp {}; jogador hp {})",
            env.world.mobs[target].mob.current_score.hp, env.world.mobs[p.id].mob.current_score.hp
        ));
    }
    let iname = env.item_name(i32::from(item));
    env.check(env.find_carry(p.id, item).is_some(), || {
        format!("{mname} não deixou {iname} ({item}) no inventário")
    });
    env.check(env.got_packet(p.id, MSG_SEND_ITEM_OPCODE, |_| true), || {
        "esperado _MSG_SendItem".to_owned()
    });
    let day_log = env
        .db_requests
        .iter()
        .any(|r| r.opcode() == MSG_DB_ITEM_DAY_LOG_OPCODE && r.rd_i32(12) == i32::from(item));
    env.check(day_log, || "o drop não foi para o DayLog do DBSrv".to_owned());
    env.note(format!("{mname} (nível {best}) deixou {iname}"));
    Ok(())
}

fn nearest_shop(env: &ScenarioEnv, x: i32, y: i32) -> Option<usize> {
    let mut best = None;
    let mut best_dist = i32::MAX;
    for (i, m) in env.world.mobs.iter().enumerate().take(MAX_MOB).skip(MAX_USER) {
        if m.mode == MOB_EMPTY || m.mob.merchant != 1 {
            continue;
        }
        let has_item = m.mob.carry[..MAX_CARRY].iter().any(|it| it.index > 0);
        let d = (m.target_x - x).abs() + (m.target_y - y).abs();
        if has_item && d < best_dist {
            best = Some(i);
            best_dist = d;
        }
    }
    best
}

pub fn items_shop_list_and_buy(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        coin: 2_000_000_000,
        empty_carry: true,
        ..CharSpec::default()
    })?;
    let npc = nearest_shop(env, env.px(p.id), env.py(p.id)).ok_or_else(|| "nenhuma loja no mundo".to_owned())?;
    let nname = latin1_cstr(&env.world.mobs[npc].mob.mob_name);
    let (nx, ny) = (env.world.mobs[npc].target_x, env.world.mobs[npc].target_y);
    env.teleport(p.id, nx + 1, ny + 1)?;
    env.clear_inbox(p.id);
    env.open_shop(p.id, npc);
    let list = env
        .last_packet(p.id, MSG_SHOP_LIST_OPCODE, |_| true)
        .cloned()
        .ok_or_else(|| format!("a loja {nname} não mandou a lista"))?;

    let mut shop_slot: Option<usize> = None;
    let mut npc_pos = 0i16;
    for i in 0..MAX_SHOPLIST {
        let pos = (i % 9) + (i / 9) * MAX_SHOPLIST;
        let sl_item = list.rd_item(16 + i * 8);
        let npc_item = env.world.mobs[npc].mob.carry[pos].index;
        env.check_eq(sl_item.index, npc_item, "shop slot item");
        if shop_slot.is_none()
            && sl_item.index > 0
            && env
                .world
                .item_list
                .get(i32::from(sl_item.index))
                .is_some_and(|d| d.price > 0)
        {
            shop_slot = Some(i);
            npc_pos = pos as i16;
        }
    }
    let shop_slot = shop_slot.ok_or_else(|| format!("a loja {nname} não vende nada com preço"))?;
    let item = list.rd_item(16 + shop_slot * 8).index;
    let coin_before = env.world.mobs[p.id].mob.coin;
    let price = env.world.item_list.get(i32::from(item)).map_or(0, |d| d.price);

    env.buy(p.id, npc, npc_pos, 0);
    env.check_eq(env.world.mobs[p.id].mob.carry[0].index, item, "bought item");
    let paid = coin_before - env.world.mobs[p.id].mob.coin;
    let iname = env.item_name(i32::from(item));
    env.check(paid >= price && paid <= price + price * 30 / 100 + 1, || {
        format!("pagou {paid} por {iname} (preço {price}, imposto até 30%)")
    });
    env.check(env.got_packet(p.id, MSG_SEND_ITEM_OPCODE, |_| true), || {
        "esperado _MSG_SendItem".to_owned()
    });
    env.note(format!("{nname} vendeu {iname} por {paid} (preço {price})"));

    env.world.mobs[p.id].mob.coin = 0;
    env.clear_inbox(p.id);
    env.buy(p.id, npc, npc_pos, 1);
    env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "buy without coin");
    env.check(env.saw_message(p.id, NN_NOT_ENOUGH_MONEY), || {
        "esperado _NN_Not_Enough_Money".to_owned()
    });
    Ok(())
}

pub fn items_use_potion_heals(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    if env.world.mobs[p.id].mob.carry[1].index != 400 {
        return Err("o BaseMob TK não tem a poção 400 em Carry[1]".to_owned());
    }
    let amount = get_item_amount(&env.world.mobs[p.id].mob.carry[1]);
    env.world.mobs[p.id].mob.current_score.hp = 1;
    env.world.users[p.id].req_hp = 1;
    env.step(2_000);
    env.use_item(p.id, 1, 1, 0, 0, 0);
    env.check(
        env.world.mobs[p.id].mob.current_score.hp > 1 || env.world.users[p.id].req_hp > 1,
        || "poção não curou".to_owned(),
    );
    if amount > 1 {
        let after = get_item_amount(&env.world.mobs[p.id].mob.carry[1]);
        env.check_eq(after, amount - 1, "potion amount");
    } else {
        env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "potion consumed");
    }
    Ok(())
}

pub fn items_cargo_deposit_withdraw(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        coin: 1_000,
        ..CharSpec::default()
    })?;
    env.send_parm(p.id, MSG_DEPOSIT_OPCODE, 400);
    env.check_eq(env.world.mobs[p.id].mob.coin, 600, "mob coin after deposit");
    env.check_eq(env.world.users[p.id].coin, 400, "cargo coin after deposit");
    env.check(
        env.got_packet(p.id, MSG_UPDATE_CARGO_COIN_OPCODE, |m| m.rd_i32(12) == 400),
        || "esperado _MSG_UpdateCargoCoin=400".to_owned(),
    );

    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_DEPOSIT_OPCODE, 601);
    env.check(env.saw_message(p.id, NN_CANT_DEPOSIT_THAT_MUCH), || {
        "esperado _NN_Cant_Deposit_That_Much".to_owned()
    });
    env.check_eq(env.world.mobs[p.id].mob.coin, 600, "coin unchanged");

    env.send_parm(p.id, MSG_WITHDRAW_OPCODE, 150);
    env.check_eq(env.world.mobs[p.id].mob.coin, 750, "mob coin after withdraw");
    env.check_eq(env.world.users[p.id].coin, 250, "cargo coin after withdraw");
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_WITHDRAW_OPCODE, 251);
    env.check(env.saw_message(p.id, NN_CANT_WITHDRAW_THAT_MUCH), || {
        "esperado _NN_Cant_Withdraw_That_Much".to_owned()
    });
    env.check_eq(env.world.users[p.id].coin, 250, "cargo unchanged");

    let q = env.relogin(&p)?;
    env.check_eq(env.world.users[q.id].coin, 250, "cargo coin after relogin");
    env.check_eq(env.world.mobs[q.id].mob.coin, 750, "mob coin after relogin");
    Ok(())
}

pub fn items_delete_item(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let idx = i32::from(env.world.mobs[p.id].mob.carry[1].index);
    if idx <= 0 {
        return Err("Carry[1] vazio".to_owned());
    }
    env.clear_inbox(p.id);
    let pkt = encode_delete_item(p.id as i16, env.sink.tick_ms(), 1, idx);
    env.send_raw(p.id, pkt);
    env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "Carry[1] deleted");
    env.check_eq(env.world.users[p.id].mode, USER_PLAY, "still USER_PLAY");
    Ok(())
}

pub fn items_use_refused_resends_slot(env: &mut ScenarioEnv) -> Result<(), String> {
    let shovel = env
        .item_by_name("Shovel")
        .ok_or_else(|| "sem a Shovel no ItemList".to_owned())? as i16;
    let p = env.login(CharSpec {
        empty_carry: true,
        carry: vec![(0, make_item(shovel, 0, 0, 0, 0, 0, 0))],
        ..CharSpec::default()
    })?;
    env.clear_inbox(p.id);
    env.use_item(p.id, 0, 1, 0, 0, 0);
    env.check_eq(env.world.mobs[p.id].mob.carry[0].index, shovel, "shovel kept");
    let up = env
        .last_packet(p.id, MSG_SEND_ITEM_OPCODE, |e| e.rd_i16(12) == 1 && e.rd_i16(14) == 0)
        .cloned()
        .ok_or_else(|| "o uso recusado não reenviou a vaga".to_owned())?;
    env.check_eq(up.rd_item(16).index, shovel, "resent item index");
    Ok(())
}

pub fn items_drop_disabled(env: &mut ScenarioEnv) -> Result<(), String> {
    if env.world.runtime.config.is_drop_item != 0 {
        return Err(format!(
            "o gameconfig liga o drop no chão (isDropItem {})",
            env.world.runtime.config.is_drop_item
        ));
    }
    let p = env.login(CharSpec::default())?;
    let before = env.world.mobs[p.id].mob.carry[1];
    let pkt = encode_drop_item(
        p.id as i16,
        env.sink.tick_ms(),
        1,
        1,
        env.px(p.id) as u16,
        env.py(p.id) as u16,
    );
    env.send_raw(p.id, pkt);
    env.check(env.saw_text(p.id, "dropar itens no ch"), || {
        "esperado aviso de drop desligado".to_owned()
    });
    env.check_eq(env.world.mobs[p.id].mob.carry[1], before, "Carry[1] unchanged");
    Ok(())
}
