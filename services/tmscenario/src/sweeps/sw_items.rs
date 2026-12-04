//! Game-data sweep: creating, equipping, using, and selling every item in `ItemList` (`tests/scenario/sw_items.cpp`).

use dbsrv_core::protocol::CLASS_MASTER_ARCH;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::get_item_ability;
use tmsrv_core::items::date::{ItemDate, set_item_date_at};
use tmsrv_core::items::stack::{get_item_amount, set_item_amount};
use tmsrv_core::tables::effects::{EF_CLASS, EF_VOLATILE};
use tmsrv_core::tables::{MAX_CARRY, MAX_EQUIP, MAX_ITEMLIST, MAX_LEVEL, MAX_MOB, MAX_USER, MOB_EMPTY};

use crate::harness::{CharSpec, Click, PlayerRef, ScenarioEnv};
use crate::packet::{OP_SEND_ITEM, latin1_cstr};

const CLASS_NAMES: [&str; 4] = ["TK", "FM", "BM", "HT"];
const ITEM_PLACE_EQUIP: u8 = 0;
const ITEM_PLACE_CARRY: u8 = 1;

struct RefSlot {
    p: PlayerRef,
    x: i32,
    y: i32,
}

fn class_mask(env: &ScenarioEnv, item: i32) -> i32 {
    if let Some(def) = env.world.item_list.get(item) {
        for e in &def.effects {
            if e.effect == i16::from(EF_CLASS) {
                return i32::from(e.value) & 0xF;
            }
        }
    }
    0xF
}

fn equip_slot(pos: i32) -> Option<usize> {
    (0..MAX_EQUIP).find(|&s| (pos & (1 << s)) != 0)
}

fn nearest_shop(env: &mut ScenarioEnv, x: i32, y: i32) -> Option<usize> {
    let mut best = None;
    let mut best_dist = i32::MAX;
    for i in MAX_USER..MAX_MOB {
        let m = &env.world.mobs[i];
        if m.mode == MOB_EMPTY || m.mob.merchant != 1 {
            continue;
        }
        let d = (m.target_x - x).abs() + (m.target_y - y).abs();
        if d < best_dist && env.client_click(i) == Click::Shop {
            best = Some(i);
            best_dist = d;
        }
    }
    best
}

fn fresh(env: &mut ScenarioEnv, shop: usize, cls: usize, arch: bool) -> Result<RefSlot, String> {
    let p = env.login(CharSpec {
        cls,
        level: MAX_LEVEL + 1,
        coin: 0,
        empty_carry: true,
        edit: Some(Box::new(move |mob, extra| {
            mob.base_score.str_stat = 2000;
            mob.base_score.int_stat = 2000;
            mob.base_score.dex_stat = 2000;
            mob.base_score.con_stat = 2000;
            mob.base_score.special = [320; 4];
            for e in mob.equip.iter_mut().skip(1) {
                *e = Item::empty();
            }
            if arch {
                mob.equip[0].index += 5;
                mob.learned_skill[0] |= 0x4000_0000;
                extra.class_master = CLASS_MASTER_ARCH;
            }
        })),
        ..CharSpec::default()
    })?;
    let sx = env.world.mobs[shop].target_x;
    let sy = env.world.mobs[shop].target_y;
    let shop_name = latin1_cstr(&env.world.mobs[shop].mob.mob_name);
    if !env.try_teleport(p.id, sx + 1 + cls as i32, sy + if arch { 3 } else { 1 }) {
        return Err(format!("sem casa ao lado da loja {shop_name}"));
    }
    let (x, y) = (env.px(p.id), env.py(p.id));
    Ok(RefSlot { p, x, y })
}

fn clear_carry(env: &mut ScenarioEnv, id: usize) {
    env.world.mobs[id].mob.carry = [Item::empty(); MAX_CARRY];
}

fn last_slot_update(env: &ScenarioEnv, id: usize, slot: usize) -> Option<Item> {
    env.last_packet(id, OP_SEND_ITEM, |pk| {
        pk.rd_i16(12) == i16::from(ITEM_PLACE_CARRY) && pk.rd_i16(14) == slot as i16
    })
    .map(|pk| pk.rd_item(16))
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    let shop = {
        let probe = env.login(CharSpec {
            empty_carry: true,
            ..CharSpec::default()
        })?;
        let (px, py) = (env.px(probe.id), env.py(probe.id));
        let found = nearest_shop(env, px, py);
        env.logout(&probe)?;
        found.ok_or_else(|| "nenhuma loja no mundo".to_owned())?
    };

    let mut mortals = Vec::with_capacity(4);
    let mut arches = Vec::with_capacity(4);
    for cls in 0..4 {
        mortals.push(fresh(env, shop, cls, false)?);
        arches.push(fresh(env, shop, cls, true)?);
    }

    let mut equipped = 0usize;
    let mut used = 0usize;
    let mut sold = 0usize;

    for item_idx in 1..MAX_ITEMLIST {
        let Some(def) = env.world.item_list.get(item_idx as i32).cloned() else {
            continue;
        };
        let def_name = latin1_cstr(&def.name);
        if def_name.is_empty() {
            continue;
        }
        let key = item_idx.to_string();
        env.case_ran();

        let mask = class_mask(env, item_idx as i32);
        let mut cls = 0usize;
        while cls < 3 && (mask & (1 << cls)) == 0 {
            cls += 1;
        }

        // Create item via PutItem.
        let pid = mortals[cls].p.id;
        clear_carry(env, pid);
        let mut it = Item {
            index: item_idx as i16,
            ..Item::empty()
        };
        if (3980..=3989).contains(&item_idx) {
            let w = env.sink.wall_clock_parts();
            set_item_date_at(
                &mut it,
                30,
                ItemDate {
                    year: w.year,
                    month: w.month,
                    day: w.mday,
                },
            );
        }
        env.clear_inbox(pid);
        let _ = env.put_item(pid, &it);
        let Some(mut slot) = env.find_carry(pid, item_idx as i16) else {
            env.case_fail(&key, format!("{def_name}: o PutItem não pôs no inventário"));
            continue;
        };
        let got_upd = last_slot_update(env, pid, slot).is_some();
        env.case_check(&key, got_upd, || {
            format!("{def_name}: o PutItem não mandou o _MSG_SendItem")
        });

        // Equip path (nPos != 0).
        if def.pos != 0 {
            let Some(eq) = equip_slot(i32::from(def.pos)) else {
                clear_carry(env, pid);
                continue;
            };
            if eq == 0 || eq == 15 {
                clear_carry(env, pid);
                continue;
            }
            let mut ok = false;
            let mut why = String::new();
            for c in 0..8 {
                if (mask & (1 << (c % 4))) == 0 {
                    continue;
                }
                let qid = if c < 4 { mortals[c].p.id } else { arches[c - 4].p.id };
                if qid != pid {
                    clear_carry(env, pid);
                    clear_carry(env, qid);
                    env.world.mobs[qid].mob.carry[0] = it;
                    slot = 0;
                }
                env.world.mobs[qid].mob.equip[eq] = Item::empty();
                env.clear_inbox(qid);
                env.move_item(qid, ITEM_PLACE_CARRY, slot as u8, ITEM_PLACE_EQUIP, eq as u8);
                ok = env.world.mobs[qid].mob.equip[eq].index == item_idx as i16;
                if !ok {
                    let msg = env.texts(qid).pop().unwrap_or_else(|| "recusa calada".to_owned());
                    let suffix = if c < 4 { "" } else { " arch" };
                    why.push_str(&format!("{}{suffix}: {msg}; ", CLASS_NAMES[c % 4]));
                }
                env.world.mobs[qid].mob.equip[eq] = Item::empty();
                clear_carry(env, qid);
                env.refresh_score(qid);
                if ok {
                    break;
                }
            }
            if ok {
                equipped += 1;
            }
            env.case_check(&key, ok, || {
                format!(
                    "{def_name} (nPos {}, vaga {eq}, nível {}, classes {mask:x}): ninguém equipa. {why}",
                    def.pos, def.req_lvl
                )
            });
            continue;
        }

        // Use path (nPos == 0).
        let saved_mob = env.world.mobs[pid].mob.clone();
        let saved_extra = env.world.mobs[pid].extra;
        let before = env.world.mobs[pid].mob.carry[slot];
        let (px, py) = (env.px(pid), env.py(pid));
        env.clear_inbox(pid);
        env.use_item(pid, slot as i32, i32::from(ITEM_PLACE_CARRY), slot as i32, px, py);
        used += 1;

        if !env.online(pid) || !env.in_play(pid) {
            env.note(format!("{item_idx} {def_name}: o uso tirou o personagem do jogo"));
            if env.online(pid) {
                let p_old = mortals[cls].p.clone();
                env.logout(&p_old)?;
            }
            mortals[cls] = fresh(env, shop, cls, false)?;
            continue;
        }

        let after = env.world.mobs[pid].mob.carry[slot];
        let mut predicted = before;
        let amount = get_item_amount(&predicted);
        if amount > 1 && !(2330..2390).contains(&item_idx) {
            set_item_amount(&mut predicted, amount - 1);
        } else {
            predicted = Item::empty();
        }
        let shown = last_slot_update(env, pid, slot).unwrap_or(predicted);
        let same = shown == after;
        let changed = before != after;
        if changed {
            env.case_check(&key, same, || {
                format!(
                    "{def_name}: o uso deixou a vaga {slot} com {} (quantidade {}) e o cliente mostra {} (quantidade {})",
                    after.index,
                    get_item_amount(&after),
                    shown.index,
                    get_item_amount(&shown)
                )
            });
        } else if get_item_ability(&before, EF_VOLATILE, &env.world.item_list) > 0 {
            let txt = env.texts(pid).pop().unwrap_or_else(|| "sem aviso".to_owned());
            env.case_check(&key, same, || {
                format!(
                    "{def_name} (consumível): o uso foi recusado sem reenviar a vaga {slot}, e o cliente já tirou o item ({txt})"
                )
            });
        }

        let left = env.world.mobs[pid].mob.carry[slot];
        env.world.mobs[pid].mob = saved_mob;
        env.world.mobs[pid].extra = saved_extra;
        env.world.mobs[pid].mob.carry[slot] = left;
        let (rx, ry) = (mortals[cls].x, mortals[cls].y);
        if env.px(pid) != rx || env.py(pid) != ry {
            let _ = env.try_teleport(pid, rx, ry);
        }

        // Sell whatever remained in the carry slot.
        if env.world.mobs[pid].mob.carry[slot].index > 0 {
            let rem_idx = env.world.mobs[pid].mob.carry[slot].index;
            env.world.mobs[pid].mob.coin = 0;
            env.clear_inbox(pid);
            env.sell(pid, shop, slot as i16);
            let gone = env.world.mobs[pid].mob.carry[slot].index == 0;
            if gone {
                sold += 1;
            }
            let has_text = !env.texts(pid).is_empty();
            let rem_name = env.item_name(i32::from(rem_idx));
            let shop_name = latin1_cstr(&env.world.mobs[shop].mob.mob_name);
            env.case_check(&key, gone || has_text || matches!(rem_idx, 3193 | 3194 | 747), || {
                format!("{rem_name}: a loja {shop_name} recusou a compra sem aviso")
            });
            if gone {
                let price = env.world.item_list.get(i32::from(rem_idx)).map_or(0, |e| e.price);
                let coin = env.world.mobs[pid].mob.coin;
                env.case_check(&key, coin > 0 || price / 4 == 0, || {
                    format!("{rem_name}: vendido sem gold (nPrice {price})")
                });
            }
        }
        clear_carry(env, pid);
    }

    env.note(format!("{equipped} equipados, {used} usados, {sold} vendidos"));
    Ok(())
}
