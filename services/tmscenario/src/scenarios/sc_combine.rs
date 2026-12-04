//! Combine NPC scenarios: Odin, Ehre, Alquimia, Compositor, Shany/Lindy/Ailyn/Tiny/Agatha, Extração (`sc_combine.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::get_item_ability;
use tmsrv_core::items::sanc::get_item_sanc;
use tmsrv_core::packets::combine_wire::{
    MSG_COMBINE_COMPLETE_OPCODE, MSG_COMBINE_ITEM_AGATHA_OPCODE, MSG_COMBINE_ITEM_AILYN_OPCODE,
    MSG_COMBINE_ITEM_ALQUIMIA_OPCODE, MSG_COMBINE_ITEM_EHRE_OPCODE, MSG_COMBINE_ITEM_EXTRACAO_OPCODE,
    MSG_COMBINE_ITEM_LINDY_OPCODE, MSG_COMBINE_ITEM_ODIN_OPCODE, MSG_COMBINE_ITEM_OPCODE,
    MSG_COMBINE_ITEM_SHANY_OPCODE, MSG_COMBINE_ITEM_TINY_OPCODE,
};
use tmsrv_core::tables::effects::{EF_CRITICAL, EF_DAMAGE, EF_ITEMLEVEL, EF_MOBTYPE, EF_SANC};
use tmsrv_core::tables::item_tables::SOUL_FC;
use tmsrv_core::tables::{MAX_ITEMLIST, MSG_SEND_ITEM_OPCODE};

use crate::harness::{CharSpec, ScenarioEnv, make_item};
use crate::packet_sc::encode_sell_op;
use crate::scenarios::{NN_PROCESSING_COMPLETE, NN_WRONG_COMBINATION};

fn with_items(items: Vec<Item>, cls: usize) -> CharSpec {
    CharSpec {
        cls,
        empty_carry: true,
        carry: items.into_iter().enumerate().collect(),
        ..CharSpec::default()
    }
}

fn send_combine(env: &mut ScenarioEnv, pid: usize, opcode: i16, slots: &[usize]) {
    let mut items = [Item::empty(); 8];
    let mut pos = [-1i8; 8];
    for (i, &s) in slots.iter().take(8).enumerate() {
        items[i] = env.world.mobs[pid].mob.carry[s];
        pos[i] = s as i8;
    }
    env.combine_item(pid, opcode as u16, &items, &pos);
}

fn complete_parm(env: &ScenarioEnv, pid: usize) -> i32 {
    env.last_packet(pid, MSG_COMBINE_COMPLETE_OPCODE, |_| true)
        .map_or(-1, |p| p.rd_i32(12))
}

pub fn combine_odin_seven_413(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(with_items(vec![make_item(413, 0, 0, 0, 0, 0, 0); 7], 0))?;
    send_combine(env, p.id, MSG_COMBINE_ITEM_ODIN_OPCODE, &[0, 1, 2, 3, 4, 5, 6]);
    env.check_eq(complete_parm(env, p.id), 1, "odin complete");
    env.check_eq(env.world.mobs[p.id].mob.carry[0].index, 5134, "carry[0]=5134");
    for i in 1..7 {
        env.check_eq(env.world.mobs[p.id].mob.carry[i].index, 0, "consumed slot");
    }
    env.check(env.saw_message(p.id, NN_PROCESSING_COMPLETE), || {
        "esperado _NN_Processing_Complete".to_owned()
    });
    Ok(())
}

pub fn combine_ehre_soul(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(with_items(vec![make_item(2441, 0, 0, 0, 0, 0, 0); 3], 0))?;
    send_combine(env, p.id, MSG_COMBINE_ITEM_EHRE_OPCODE, &[0, 1, 2]);
    env.check_eq(complete_parm(env, p.id), 1, "ehre complete");
    env.check_eq(env.world.mobs[p.id].extra.soul, SOUL_FC, "extra.soul");
    for i in 0..3 {
        env.check_eq(env.world.mobs[p.id].mob.carry[i].index, 0, "consumed slot");
    }
    Ok(())
}

pub fn combine_item_mismatch_refused(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(with_items(vec![make_item(413, 0, 0, 0, 0, 0, 0); 7], 0))?;
    let mut items = [Item::empty(); 8];
    let mut pos = [-1i8; 8];
    for i in 0..7 {
        items[i] = env.world.mobs[p.id].mob.carry[i];
        pos[i] = i as i8;
    }
    items[3] = make_item(412, 0, 0, 0, 0, 0, 0);
    env.combine_item(p.id, MSG_COMBINE_ITEM_ODIN_OPCODE as u16, &items, &pos);
    env.check_eq(complete_parm(env, p.id), 0, "mismatch refused");
    for i in 0..7 {
        env.check_eq(env.world.mobs[p.id].mob.carry[i].index, 413, "slot preserved");
    }
    Ok(())
}

pub fn combine_alquimia_ht(env: &mut ScenarioEnv) -> Result<(), String> {
    let items = vec![
        make_item(413, 0, 0, 0, 0, 0, 0),
        make_item(2441, 0, 0, 0, 0, 0, 0),
        make_item(2442, 0, 0, 0, 0, 0, 0),
    ];
    let p = env.login(with_items(items.clone(), 3))?;
    env.world.mobs[p.id].mob.current_score.special[2] = 700;
    send_combine(env, p.id, MSG_COMBINE_ITEM_ALQUIMIA_OPCODE, &[0, 1, 2]);
    env.check_eq(complete_parm(env, p.id), 1, "alquimia complete");
    env.check_eq(env.world.mobs[p.id].mob.carry[0].index, 3200, "carry[0]=3200");
    env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "carry[1]=0");
    env.check_eq(env.world.mobs[p.id].mob.carry[2].index, 0, "carry[2]=0");

    let tk = env.login(with_items(items, 0))?;
    send_combine(env, tk.id, MSG_COMBINE_ITEM_ALQUIMIA_OPCODE, &[0, 1, 2]);
    env.check_eq(complete_parm(env, tk.id), 0, "tk alquimia refused");
    env.check_eq(env.world.mobs[tk.id].mob.carry[0].index, 413, "tk item preserved");
    Ok(())
}

pub fn combine_compositor_rolls(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut base = 0i16;
    for i in 1..MAX_ITEMLIST {
        let Some(d) = env.world.item_list.get(i as i32) else {
            continue;
        };
        let it = make_item(i as i16, 0, 0, 0, 0, 0, 0);
        if (41..=49).contains(&d.unique) && d.extra > 0 && get_item_ability(&it, EF_MOBTYPE, &env.world.item_list) != 3
        {
            base = i as i16;
            break;
        }
    }
    if base == 0 {
        return Err("nenhum item de compositor (nUnique 41-49 com nExtra) no ItemList".to_owned());
    }
    let extra = env.world.item_list.get(i32::from(base)).map_or(0, |d| d.extra);
    let bname = env.item_name(i32::from(base));

    let p = env.login(with_items(
        vec![make_item(base, 0, 0, 0, 0, 0, 0), make_item(2441, 0, 0, 0, 0, 0, 0)],
        0,
    ))?;
    send_combine(env, p.id, MSG_COMBINE_ITEM_OPCODE, &[0, 1]);
    let r = complete_parm(env, p.id);
    env.check(r == 1 || r == 2, || format!("{bname} + 2441: resposta {r}"));
    env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "stone consumed");
    if r == 1 {
        env.check_eq(env.world.mobs[p.id].mob.carry[0].index, extra, "result index");
        env.check_eq(get_item_sanc(&env.world.mobs[p.id].mob.carry[0]), 7, "result sanc");
    } else {
        env.check_eq(env.world.mobs[p.id].mob.carry[0].index, 0, "item consumed on fail");
    }
    env.note(format!("{bname} + 2441: {}", if r == 1 { "saiu" } else { "falhou" }));

    let q = env.login(with_items(
        vec![make_item(413, 0, 0, 0, 0, 0, 0), make_item(2441, 0, 0, 0, 0, 0, 0)],
        0,
    ))?;
    send_combine(env, q.id, MSG_COMBINE_ITEM_OPCODE, &[0, 1]);
    env.check_eq(complete_parm(env, q.id), 0, "wrong base refused");
    env.check(env.saw_message(q.id, NN_WRONG_COMBINATION), || {
        "esperado _NN_Wrong_Combination".to_owned()
    });
    env.check_eq(env.world.mobs[q.id].mob.carry[1].index, 2441, "stone kept");
    Ok(())
}

pub fn combine_npc_refusals(env: &mut ScenarioEnv) -> Result<(), String> {
    let items = vec![make_item(413, 0, 0, 0, 0, 0, 0); 7];
    let slots = [0, 1, 2, 3, 4, 5, 6];

    let shany = env.login(with_items(items.clone(), 0))?;
    send_combine(env, shany.id, MSG_COMBINE_ITEM_SHANY_OPCODE, &slots);
    env.check_eq(complete_parm(env, shany.id), 0, "shany refused");
    env.check(env.saw_message(shany.id, NN_WRONG_COMBINATION), || {
        "shany msg".to_owned()
    });
    env.check_eq(env.world.mobs[shany.id].mob.carry[0].index, 413, "shany item kept");

    let mut poor_ailyn = with_items(items.clone(), 0);
    poor_ailyn.coin = 1_000;
    let ailyn = env.login(poor_ailyn)?;
    send_combine(env, ailyn.id, MSG_COMBINE_ITEM_AILYN_OPCODE, &slots);
    env.check_eq(complete_parm(env, ailyn.id), 0, "ailyn refused");
    env.check_eq(env.world.mobs[ailyn.id].mob.coin, 1_000, "ailyn coin kept");
    env.check_eq(env.world.mobs[ailyn.id].mob.carry[0].index, 413, "ailyn item kept");

    let mut poor_tiny = with_items(items.clone(), 0);
    poor_tiny.coin = 1_000;
    let tiny = env.login(poor_tiny)?;
    send_combine(env, tiny.id, MSG_COMBINE_ITEM_TINY_OPCODE, &slots);
    env.check_eq(complete_parm(env, tiny.id), 0, "tiny refused");
    env.check_eq(env.world.mobs[tiny.id].mob.coin, 1_000, "tiny coin kept");

    let agatha = env.login(with_items(items.clone(), 0))?;
    send_combine(env, agatha.id, MSG_COMBINE_ITEM_AGATHA_OPCODE, &slots);
    env.check_eq(complete_parm(env, agatha.id), 0, "agatha refused");
    env.check(env.saw_message(agatha.id, NN_WRONG_COMBINATION), || {
        "agatha msg".to_owned()
    });

    let lindy = env.login(with_items(items, 0))?;
    env.clear_inbox(lindy.id);
    send_combine(env, lindy.id, MSG_COMBINE_ITEM_LINDY_OPCODE, &slots);
    env.check_eq(complete_parm(env, lindy.id), 0, "lindy refused");
    env.check(env.saw_message(lindy.id, NN_WRONG_COMBINATION), || {
        "lindy msg".to_owned()
    });
    env.check_eq(env.world.mobs[lindy.id].mob.carry[0].index, 413, "lindy item kept");
    Ok(())
}

pub fn combine_extracao(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut armor = 0i16;
    for i in 1..MAX_ITEMLIST {
        let Some(d) = env.world.item_list.get(i as i32) else {
            continue;
        };
        let it = make_item(i as i16, 0, 0, 0, 0, 0, 0);
        let ilvl = get_item_ability(&it, EF_ITEMLEVEL, &env.world.item_list);
        if d.pos == 4 && get_item_ability(&it, EF_MOBTYPE, &env.world.item_list) == 0 && (1..5).contains(&ilvl) {
            armor = i as i16;
            break;
        }
    }
    if armor == 0 {
        return Err("nenhuma armadura (nPos 4) de nível 1 a 4 no ItemList".to_owned());
    }
    let plus9 = make_item(armor, EF_SANC, 9, 0, 0, 0, 0);
    if get_item_sanc(&plus9) != 9 {
        return Err("plus9 sanc != 9".to_owned());
    }

    let none = env.login(with_items(vec![plus9], 0))?;
    let pkt = encode_sell_op(
        none.id as i16,
        env.sink.tick_ms(),
        MSG_COMBINE_ITEM_EXTRACAO_OPCODE,
        0,
        0,
        0,
    );
    env.send_raw(none.id, pkt);
    env.check_eq(env.world.mobs[none.id].mob.carry[0].index, armor, "no 1774 keeps armor");

    let mut c = with_items(vec![plus9], 0);
    c.carry.push((5, make_item(1774, 0, 0, 0, 0, 0, 0)));
    let p = env.login(c)?;
    env.clear_inbox(p.id);
    env.world.mobs[p.id].mob.current_score.special[2] = 700;
    let pkt2 = encode_sell_op(
        p.id as i16,
        env.sink.tick_ms(),
        MSG_COMBINE_ITEM_EXTRACAO_OPCODE,
        0,
        0,
        0,
    );
    env.send_raw(p.id, pkt2);
    env.check_eq(env.world.mobs[p.id].mob.carry[5].index, 0, "1774 consumed");
    let out_idx = env.world.mobs[p.id].mob.carry[0].index;
    let aname = env.item_name(i32::from(armor));
    env.check(out_idx == 3022, || format!("{aname} (peça 4) virou o item {out_idx}"));
    env.check(env.got_packet(p.id, MSG_SEND_ITEM_OPCODE, |_| true), || {
        "esperado _MSG_SendItem".to_owned()
    });
    let oname = env.item_name(i32::from(out_idx));
    env.note(format!("{aname} +9 -> {oname}"));
    Ok(())
}

pub fn combine_tiny_ancient(env: &mut ScenarioEnv) -> Result<(), String> {
    let arch = env
        .item_by_name("Balmung_Axe(Ancient)")
        .ok_or_else(|| "sem Balmung_Axe(Ancient) no ItemList".to_owned())? as i16;
    let donor = env
        .item_by_name("Unique_Axe")
        .ok_or_else(|| "sem Unique_Axe no ItemList".to_owned())? as i16;
    let plain_arch = env
        .item_by_name("Balmung_Axe")
        .ok_or_else(|| "sem Balmung_Axe no ItemList".to_owned())? as i16;
    let gift = make_item(donor, EF_SANC, 9, EF_DAMAGE, 27, EF_CRITICAL, 30);

    let mut wrong = with_items(
        vec![
            make_item(plain_arch, EF_SANC, 9, 0, 0, 0, 0),
            gift,
            make_item(donor, EF_SANC, 9, 0, 0, 0, 0),
        ],
        0,
    );
    wrong.coin = 150_000_000;
    let w = env.login(wrong)?;
    send_combine(env, w.id, MSG_COMBINE_ITEM_TINY_OPCODE, &[0, 1, 2]);
    env.check_eq(complete_parm(env, w.id), 0, "non-ancient refused");
    env.check(env.saw_message(w.id, NN_WRONG_COMBINATION), || {
        "tiny wrong msg".to_owned()
    });
    env.check_eq(env.world.mobs[w.id].mob.coin, 150_000_000, "coin preserved");

    let mut c = with_items(
        vec![
            make_item(arch, EF_SANC, 9, 0, 0, 0, 0),
            gift,
            make_item(donor, EF_SANC, 9, 0, 0, 0, 0),
        ],
        0,
    );
    c.coin = 150_000_000;
    let p = env.login(c)?;
    env.world.runtime.local_server = 1;
    env.world.sync_shared_scalars();
    send_combine(env, p.id, MSG_COMBINE_ITEM_TINY_OPCODE, &[0, 1, 2]);
    env.world.runtime.local_server = 0;
    env.world.sync_shared_scalars();

    env.check_eq(complete_parm(env, p.id), 1, "tiny succeeded");
    let out = env.world.mobs[p.id].mob.carry[0];
    env.check_eq(out.index, arch, "arch index");
    env.check_eq(get_item_sanc(&out), 7, "arch sanc=7");
    let has_dmg = out.effects.iter().any(|e| e.effect == EF_DAMAGE && e.value == 27);
    let has_crit = out.effects.iter().any(|e| e.effect == EF_CRITICAL && e.value == 30);
    env.check(has_dmg && has_crit, || {
        "a arch não recebeu os adicionais da Unique".to_owned()
    });
    env.check_eq(env.world.mobs[p.id].mob.carry[1].index, 0, "slot 1 cleared");
    env.check_eq(env.world.mobs[p.id].mob.carry[2].index, 0, "slot 2 cleared");
    env.check_eq(env.world.mobs[p.id].mob.coin, 50_000_000, "coin after tiny");
    Ok(())
}

pub fn combine_ailyn_charges_once(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut base = 0i16;
    for i in 1..MAX_ITEMLIST {
        if let Some(d) = env.world.item_list.get(i as i32)
            && d.grade == 5
            && d.pos == 64
        {
            base = i as i16;
            break;
        }
    }
    if base == 0 {
        return Err("nenhuma arma (nPos 64) de grau 5 no ItemList".to_owned());
    }
    let mut c = with_items(
        vec![
            make_item(base, EF_SANC, 9, EF_DAMAGE, 18, 0, 0),
            make_item(base, EF_SANC, 9, EF_DAMAGE, 18, 0, 0),
            make_item(1774, 0, 0, 0, 0, 0, 0),
            make_item(2441, 0, 0, 0, 0, 0, 0),
            make_item(2441, 0, 0, 0, 0, 0, 0),
            make_item(2441, 0, 0, 0, 0, 0, 0),
            make_item(2441, 0, 0, 0, 0, 0, 0),
        ],
        0,
    );
    c.coin = 120_000_000;
    let p = env.login(c)?;
    env.world.runtime.local_server = 1;
    env.world.sync_shared_scalars();
    send_combine(env, p.id, MSG_COMBINE_ITEM_AILYN_OPCODE, &[0, 1, 2, 3, 4, 5, 6]);
    env.world.runtime.local_server = 0;
    env.world.sync_shared_scalars();

    env.check_eq(complete_parm(env, p.id), 1, "ailyn succeeded");
    env.check_eq(env.world.mobs[p.id].mob.coin, 70_000_000, "ailyn charged once");
    let kept = if env.world.mobs[p.id].mob.carry[0].index != 0 {
        0
    } else {
        1
    };
    env.check_eq(env.world.mobs[p.id].mob.carry[kept].index, base, "kept item");
    env.check_eq(env.world.mobs[p.id].mob.carry[1 - kept].index, 0, "other cleared");
    env.check_eq(get_item_sanc(&env.world.mobs[p.id].mob.carry[kept]), 10, "sanc=10");
    for i in 2..7 {
        env.check_eq(env.world.mobs[p.id].mob.carry[i].index, 0, "material cleared");
    }
    let bname = env.item_name(i32::from(base));
    env.note(format!("{bname} +9 x2 -> +10"));
    Ok(())
}
