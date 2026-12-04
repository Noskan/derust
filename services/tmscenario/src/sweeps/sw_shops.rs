//! Game-data sweep: NPC shops (`tests/scenario/sw_shops.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::get_item_ability;
use tmsrv_core::systems::item_handlers_state::EF_DONATE;
use tmsrv_core::tables::{MAX_ITEMLIST, MAX_MOB, MAX_SHOPLIST, MAX_USER, MOB_EMPTY};

use crate::harness::{CharSpec, ScenarioEnv, mob_key};
use crate::packet::{OP_SHOP_LIST, latin1_cstr};

fn needs_something_else(env: &ScenarioEnv, item: &Item) -> bool {
    let i = item.index;
    if matches!(i, 508 | 509 | 446 | 526..=531) {
        return true;
    }
    get_item_ability(item, EF_DONATE, &env.world.item_list) > 0
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        coin: 2_000_000_000,
        empty_carry: true,
        ..CharSpec::default()
    })?;
    let mut shops = 0usize;

    for npc in MAX_USER..MAX_MOB {
        if env.world.mobs[npc].mode == MOB_EMPTY || env.world.mobs[npc].mob.merchant != 1 {
            continue;
        }
        let key = mob_key(env, npc);
        let npc_name = latin1_cstr(&env.world.mobs[npc].mob.mob_name);
        let nx = env.world.mobs[npc].target_x;
        let ny = env.world.mobs[npc].target_y;
        shops += 1;
        env.case_ran();

        if !env.try_teleport(p.id, nx + 1, ny + 1) {
            env.case_fail(
                &key,
                format!("{npc_name} em {nx},{ny}: sem casa livre em volta para chegar"),
            );
            continue;
        }
        env.clear_inbox(p.id);
        env.open_shop(p.id, npc);
        let Some(sl) = env.last_packet(p.id, OP_SHOP_LIST, |_| true).cloned() else {
            env.case_fail(&key, format!("{npc_name} em {nx},{ny} não mandou a lista da loja"));
            continue;
        };

        let mut listed = 0usize;
        for i in 0..MAX_SHOPLIST {
            let pos = (i % 9) + (i / 9) * MAX_SHOPLIST;
            let sold = env.world.mobs[npc].mob.carry[pos];
            let sl_item = sl.rd_item(16 + i * 8);
            env.case_check(&key, sl_item.index == sold.index, || {
                format!(
                    "{npc_name}: a vaga {i} da lista tem o item {}, o inventário o {}",
                    sl_item.index, sold.index
                )
            });
            if sold.index <= 0 || sold.index as usize >= MAX_ITEMLIST {
                continue;
            }
            listed += 1;
            let item_key = format!("{key}/{}", sold.index);
            let item_name = env.item_name(i32::from(sold.index));
            env.case_ran();
            if needs_something_else(env, &sold) {
                continue;
            }

            env.world.mobs[p.id].mob.carry[0] = Item::empty();
            env.world.mobs[p.id].mob.coin = 2_000_000_000;
            let before = env.world.mobs[p.id].mob.coin;
            let price = env.world.item_list.get(i32::from(sold.index)).map_or(0, |e| e.price);
            env.clear_inbox(p.id);
            env.buy(p.id, npc, pos as i16, 0);
            if env.world.mobs[npc].mode == MOB_EMPTY {
                break;
            }
            if env.world.mobs[p.id].mob.carry[0].index != sold.index {
                let why = env.last_text(p.id);
                env.case_fail(
                    &item_key,
                    format!("{npc_name} não vendeu {item_name} (preço {price}): {why}"),
                );
                continue;
            }
            let paid = before - env.world.mobs[p.id].mob.coin;
            env.case_check(&item_key, paid >= price && paid <= price + price * 30 / 100 + 1, || {
                format!("{npc_name} vendeu {item_name} por {paid} (preço {price}, imposto até 30%)")
            });
        }
        env.case_check(&key, listed > 0, || format!("{npc_name} em {nx},{ny} tem loja vazia"));
    }

    if shops == 0 {
        return Err("nenhuma loja no mundo".to_owned());
    }
    env.note(format!("{shops} lojas"));
    Ok(())
}
