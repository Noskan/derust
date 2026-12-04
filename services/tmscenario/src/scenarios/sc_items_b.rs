//! Item scenarios part B: pickup, sell, split, capsule, return scroll, silver bar, bag, gates (`sc_items.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::get_item_ability;
use tmsrv_core::items::inventory::carry_usable;
use tmsrv_core::items::stack::get_item_amount;
use tmsrv_core::packets::item_wire::{
    MSG_CAPSULE_INFO_OPCODE, MSG_CNF_GET_ITEM_OPCODE, MSG_DB_CAPSULE_INFO_OPCODE, MSG_DB_OUT_CAPSULE_OPCODE,
};
use tmsrv_core::tables::effects::{EF_AMOUNT, EF_KEYID, EF_VOLATILE};
use tmsrv_core::tables::spawn_tables::MSG_UPDATE_ITEM_OPCODE;
use tmsrv_core::tables::world_event_tables::STATE_LOCKED;
use tmsrv_core::tables::{
    HALFGRIDX, MAX_GUILDZONE, MAX_ITEM, MAX_ITEMLIST, MSG_ACTION_OPCODE, MSG_DECAY_ITEM_OPCODE, MSG_SEND_ITEM_OPCODE,
    MSG_UPDATE_CARRY_OPCODE, MSG_UPDATE_ETC_OPCODE, STATE_OPEN, USER_PLAY,
};
use tmsrv_core::world::get_village;

use crate::harness::{CharSpec, ScenarioEnv, make_item};
use crate::packet_sc::{encode_get_item, encode_putout_seal, encode_split_item, encode_update_item};
use crate::scenarios::{NN_CANT_SELL_POTION, NN_NO_KEY};

fn item_with_volatile(env: &ScenarioEnv, vol: i16) -> Option<i16> {
    for i in 1..MAX_ITEMLIST {
        if let Some(d) = env.world.item_list.get(i as i32)
            && d.effects
                .iter()
                .any(|e| e.effect == i16::from(EF_VOLATILE) && e.value == vol)
        {
            return Some(i as i16);
        }
    }
    None
}

pub fn items_get_item_from_ground(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let other = env.login(CharSpec::default())?;
    env.teleport(other.id, env.px(p.id) + 2, env.py(p.id))?;
    let it = make_item(413, EF_AMOUNT, 4, 0, 0, 0, 0);
    if !env.create_ground_item(env.px(p.id) + 1, env.py(p.id), &it, 0, 1) {
        return Err("CreateItem falhou".to_owned());
    }
    let idx = (1..MAX_ITEM)
        .find(|&i| {
            let g = &env.world.ground_items[i];
            g.mode != 0
                && g.item.index == 413
                && (g.pos_x - env.px(p.id)).abs() <= 2
                && (g.pos_y - env.py(p.id)).abs() <= 2
        })
        .ok_or_else(|| "o item criado não está em pItem".to_owned())?;
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga livre".to_owned())?;
    let (gx, gy) = (
        env.world.ground_items[idx].pos_x as u16,
        env.world.ground_items[idx].pos_y as u16,
    );
    env.clear_inbox(other.id);
    let pkt = encode_get_item(
        p.id as i16,
        env.sink.tick_ms(),
        1,
        slot as i32,
        (10_000 + idx) as u16,
        gx,
        gy,
    );
    env.send_raw(p.id, pkt);
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 413, "picked item");
    let amt = get_item_amount(&env.world.mobs[p.id].mob.carry[slot]);
    env.check_eq(amt, 4, "picked amount");
    env.check_eq(env.world.ground_items[idx].mode, 0, "ground item removed");
    env.check(env.got_packet(p.id, MSG_CNF_GET_ITEM_OPCODE, |_| true), || {
        "esperado _MSG_CNFGetItem".to_owned()
    });
    env.check(env.got_packet(other.id, MSG_DECAY_ITEM_OPCODE, |_| true), || {
        "other não recebeu _MSG_DecayItem".to_owned()
    });
    Ok(())
}

pub fn items_sell_to_shop(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let npc = env
        .find_npc("Hefesto")
        .filter(|&n| env.world.mobs[n].mob.merchant == 1)
        .ok_or_else(|| "sem a loja Hefesto".to_owned())?;
    let (nx, ny) = (env.world.mobs[npc].target_x, env.world.mobs[npc].target_y);
    env.check_eq(get_village(nx, ny), MAX_GUILDZONE as i32, "Hefesto outside city");
    env.teleport(p.id, nx + 1, ny + 1)?;
    let sword = env
        .item_by_name("Froggy_Sword")
        .ok_or_else(|| "sem a Froggy_Sword no ItemList".to_owned())? as i16;
    let price = env.world.item_list.get(i32::from(sword)).map_or(0, |d| d.price);
    if price <= 0 {
        return Err("Froggy_Sword sem preço".to_owned());
    }
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga livre".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(sword, 0, 0, 0, 0, 0, 0);
    let coin = env.world.mobs[p.id].mob.coin;
    env.clear_inbox(p.id);
    env.sell(p.id, npc, slot as i16);
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 0, "sword sold");
    let got = env.world.mobs[p.id].mob.coin - coin;
    let base = price / 4;
    let sname = env.item_name(i32::from(sword));
    env.check(got >= base * 70 / 100 && got <= base, || {
        format!("recebeu {got} por {sname} (um quarto do preço: {base})")
    });
    env.check(env.got_packet(p.id, MSG_UPDATE_ETC_OPCODE, |_| true), || {
        "esperado _MSG_UpdateEtc".to_owned()
    });

    env.clear_inbox(p.id);
    env.sell(p.id, npc, 1);
    env.check(env.saw_message(p.id, NN_CANT_SELL_POTION), || {
        "esperado _NN_Cant_Sell_Potion".to_owned()
    });
    env.check(env.world.mobs[p.id].mob.carry[1].index > 0, || {
        "poção não deveria ser vendida".to_owned()
    });
    Ok(())
}

pub fn items_split_stack(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        empty_carry: true,
        carry: vec![
            (5, make_item(413, EF_AMOUNT, 10, 0, 0, 0, 0)),
            (6, make_item(400, 0, 0, 0, 0, 0, 0)),
        ],
        ..CharSpec::default()
    })?;
    env.clear_inbox(p.id);
    let pkt = encode_split_item(p.id as i16, env.sink.tick_ms(), 5, 413, 3);
    env.send_raw(p.id, pkt);
    let rem = get_item_amount(&env.world.mobs[p.id].mob.carry[5]);
    env.check_eq(rem, 7, "remaining stack");
    env.check_eq(env.world.mobs[p.id].mob.carry[0].index, 413, "split slot 0");
    let split = get_item_amount(&env.world.mobs[p.id].mob.carry[0]);
    env.check_eq(split, 3, "split amount");
    env.check_eq(env.all_packets(p.id, MSG_SEND_ITEM_OPCODE).len(), 2, "2 SendItem");

    let pkt2 = encode_split_item(p.id as i16, env.sink.tick_ms(), 6, 400, 1);
    env.send_raw(p.id, pkt2);
    env.check_eq(env.world.mobs[p.id].mob.carry[6].index, 400, "non-stack kept");
    env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "slot 1 still empty");
    Ok(())
}

pub fn items_capsule_info_and_seal(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let info = env.count_db(MSG_DB_CAPSULE_INFO_OPCODE);
    env.send_parm(p.id, MSG_CAPSULE_INFO_OPCODE, 1);
    env.check_eq(env.count_db(MSG_DB_CAPSULE_INFO_OPCODE), info + 1, "db capsule info");

    let out = env.count_db(MSG_DB_OUT_CAPSULE_OPCODE);
    let pkt = encode_putout_seal(p.id as i16, env.sink.tick_ms(), 1, 1, 1, 10, "Selado");
    env.send_raw(p.id, pkt);
    env.check_eq(
        env.count_db(MSG_DB_OUT_CAPSULE_OPCODE),
        out,
        "seal refused without 3443",
    );
    env.check_eq(env.world.users[p.id].mode, USER_PLAY, "still USER_PLAY");
    Ok(())
}

pub fn items_use_return_scroll(env: &mut ScenarioEnv) -> Result<(), String> {
    let scroll = item_with_volatile(env, 11).ok_or_else(|| "nenhum item com EF_VOLATILE 11".to_owned())?;
    let p = env.login(CharSpec::default())?;
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga livre".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(scroll, 0, 0, 0, 0, 0, 0);
    env.teleport(p.id, 2150, 2100)?;
    env.clear_inbox(p.id);
    env.use_item(p.id, slot as i32, 1, 0, 0, 0);
    let (px, py) = (env.px(p.id), env.py(p.id));
    let sname = env.item_name(i32::from(scroll));
    env.check((px - 2112).abs() <= 3 && (py - 2042).abs() <= 3, || {
        format!("{sname} levou para {px},{py}")
    });
    env.check(env.got_packet(p.id, MSG_ACTION_OPCODE, |a| a.rd_i32(16) == 1), || {
        "esperado _MSG_Action Effect=1".to_owned()
    });
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 0, "scroll consumed");
    Ok(())
}

pub fn items_use_silver_bar(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        coin: 5,
        ..CharSpec::default()
    })?;
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga livre".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(4026, 0, 0, 0, 0, 0, 0);
    env.clear_inbox(p.id);
    env.use_item(p.id, slot as i32, 1, 0, 0, 0);
    env.check_eq(env.world.mobs[p.id].mob.coin, 1_000_005, "coin after silver bar");
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 0, "bar consumed");
    env.check(env.got_packet(p.id, MSG_UPDATE_ETC_OPCODE, |_| true), || {
        "esperado _MSG_UpdateEtc".to_owned()
    });
    Ok(())
}

pub fn items_use_bag_unlocks_slots(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    if carry_usable(&env.world.mobs[p.id].mob.carry, 30) {
        return Err("slot 30 já estava aberto".to_owned());
    }
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga livre".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(3467, 0, 0, 0, 0, 0, 0);
    env.clear_inbox(p.id);
    env.use_item(p.id, slot as i32, 1, 0, 0, 0);
    env.check_eq(env.world.mobs[p.id].mob.carry[60].index, 3467, "Carry[60]=3467");
    env.check(carry_usable(&env.world.mobs[p.id].mob.carry, 30), || {
        "slot 30 não abriu".to_owned()
    });
    env.check(!carry_usable(&env.world.mobs[p.id].mob.carry, 45), || {
        "slot 45 não deveria abrir".to_owned()
    });
    env.check(env.got_packet(p.id, MSG_UPDATE_CARRY_OPCODE, |_| true), || {
        "esperado _MSG_UpdateCarry".to_owned()
    });
    Ok(())
}

pub fn items_update_item_gates(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut gate = 0usize;
    let mut key = 0i16;
    'outer: for i in 1..MAX_ITEM {
        let g = &env.world.ground_items[i];
        if g.mode == 0 || g.state != STATE_LOCKED {
            continue;
        }
        let id = get_item_ability(&g.item, EF_KEYID, &env.world.item_list);
        if id == 0 {
            continue;
        }
        for k in 1..MAX_ITEMLIST {
            let it = make_item(k as i16, 0, 0, 0, 0, 0, 0);
            if get_item_ability(&it, EF_VOLATILE, &env.world.item_list) == 3
                && get_item_ability(&it, EF_KEYID, &env.world.item_list) == id
            {
                gate = i;
                key = k as i16;
                break 'outer;
            }
        }
    }
    if gate == 0 {
        return Err("nenhum portão trancado com item de chave no ItemList".to_owned());
    }
    let (gx, gy) = (env.world.ground_items[gate].pos_x, env.world.ground_items[gate].pos_y);

    let p = env.login(CharSpec::default())?;
    let far_slot = env.free_carry(p.id).ok_or_else(|| "sem vaga livre".to_owned())?;
    env.world.mobs[p.id].mob.carry[far_slot] = make_item(key, 0, 0, 0, 0, 0, 0);
    env.teleport(p.id, gx + HALFGRIDX + 4, gy)?;
    let pkt = encode_update_item(
        p.id as i16,
        env.sink.tick_ms(),
        (10_000 + gate) as i32,
        STATE_OPEN as i16,
    );
    env.send_raw(p.id, pkt.clone());
    env.check_eq(
        env.world.ground_items[gate].state,
        STATE_LOCKED,
        "far gate stays locked",
    );
    env.check_eq(env.world.mobs[p.id].mob.carry[far_slot].index, key, "far key kept");
    env.world.mobs[p.id].mob.carry[far_slot] = Item::empty();

    env.teleport(p.id, gx + 2, gy + 2)?;
    let other = env.login(CharSpec::default())?;
    env.teleport(other.id, gx - 2, gy - 2)?;
    env.clear_inbox(p.id);
    env.send_raw(p.id, pkt.clone());
    env.check(env.saw_message(p.id, NN_NO_KEY), || "esperado _NN_No_Key".to_owned());
    env.check_eq(env.world.ground_items[gate].state, STATE_LOCKED, "no-key stays locked");

    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga livre".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(key, 0, 0, 0, 0, 0, 0);
    env.clear_inbox(other.id);
    env.send_raw(p.id, pkt.clone());
    env.check_eq(env.world.ground_items[gate].state, STATE_OPEN, "gate opened");
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 0, "key consumed");
    env.check(env.got_packet(other.id, MSG_UPDATE_ITEM_OPCODE, |_| true), || {
        "other não recebeu _MSG_UpdateItem".to_owned()
    });

    env.clear_inbox(other.id);
    env.send_raw(p.id, pkt);
    env.check(!env.got_packet(other.id, MSG_UPDATE_ITEM_OPCODE, |_| true), || {
        "portão já aberto não deveria reenviar".to_owned()
    });
    let gname = env.item_name(i32::from(env.world.ground_items[gate].item.index));
    let kname = env.item_name(i32::from(key));
    env.note(format!("{gname} ({gate}) em {gx},{gy} aberto com {kname}"));
    Ok(())
}
