//! World scenarios part A: Carbuncle, quests (Coveiro, Perzen, Sobrevivente, Juli, Jardineiro, Treinador), gates (`sc_world.cpp`).

use tmsrv_core::items::date::{ItemDate, check_item_date_at};
use tmsrv_core::packets::world_wire::MSG_REQ_TELEPORT_OPCODE;
use tmsrv_core::tables::effects::EF_GRADE0;
use tmsrv_core::tables::{
    MAX_MOB, MAX_USER, MOB_EMPTY, MSG_ACTION_OPCODE, MSG_SEND_AFFECT_OPCODE, MSG_SEND_ITEM_OPCODE,
    MSG_UPDATE_CARRY_OPCODE, MSG_UPDATE_SCORE_OPCODE,
};
use tmsrv_core::world::get_village;

use crate::harness::{CharSpec, ScenarioEnv, make_item};
use crate::packet::latin1_cstr;
use crate::scenarios::{
    NN_LEVEL_LIMIT, NN_LEVEL_LIMIT2, NN_NEWBIE_QUEST_ALREADY1, NN_NO_HAVE_QUEST, NN_NOT_ENOUGH_MONEY, SN_BRINGITEM,
    SN_CARBUNCLEMSG,
};

fn npcs_by_merchant(env: &ScenarioEnv, merchant: u8) -> Vec<usize> {
    env.world
        .mobs
        .iter()
        .enumerate()
        .take(MAX_MOB)
        .skip(MAX_USER)
        .filter(|(_, m)| m.mode != MOB_EMPTY && m.mob.merchant == merchant)
        .map(|(i, _)| i)
        .collect()
}

fn quest_npc(env: &ScenarioEnv, grade: u8) -> Option<usize> {
    npcs_by_merchant(env, 100).into_iter().find(|&i| {
        env.world.mobs[i].mob.equip[0]
            .effects
            .iter()
            .any(|e| e.effect == EF_GRADE0 && e.value == grade)
    })
}

fn talk_to(env: &mut ScenarioEnv, pid: usize, npc: usize) -> Result<(), String> {
    let (nx, ny) = (env.world.mobs[npc].target_x, env.world.mobs[npc].target_y);
    env.teleport(pid, nx + 1, ny + 1)?;
    env.clear_inbox(pid);
    env.click_npc(pid, npc, 0);
    Ok(())
}

fn has_affect(env: &ScenarioEnv, pid: usize, kind: u8) -> bool {
    env.world.mobs[pid].affect.iter().any(|a| a.kind == kind && a.time > 0)
}

pub fn world_carbuncle_wind_buffs_bug5(env: &mut ScenarioEnv) -> Result<(), String> {
    let carbs = npcs_by_merchant(env, 120);
    if carbs.is_empty() {
        return Err("nenhum Carbuncle_Wind (Merchant 120) no mundo".to_owned());
    }
    for &npc in &carbs {
        let p = env.login(CharSpec::default())?;
        let nname = latin1_cstr(&env.world.mobs[npc].mob.mob_name);
        let (nx, ny) = (env.world.mobs[npc].target_x, env.world.mobs[npc].target_y);
        let mut types = Vec::new();
        for k in 0..4 {
            let skill = env.world.mobs[npc].mob.short_skill[k];
            env.check(skill != 255, || {
                format!("{nname} ({npc}) com ShortSkill[{k}] 255: a correção dos dados não chegou")
            });
            if skill != 255
                && let Some(sp) = env.world.spells.get(i32::from(skill))
                && sp.affect_type > 0
            {
                types.push(sp.affect_type as u8);
            }
        }
        talk_to(env, p.id, npc)?;
        for &t in &types {
            env.check(has_affect(env, p.id, t), || {
                format!("{nname} em {nx},{ny} não deu o buff de tipo {t}")
            });
        }
        env.check(env.got_packet(p.id, MSG_UPDATE_SCORE_OPCODE, |_| true), || {
            "sem _MSG_UpdateScore".to_owned()
        });
        env.check(env.saw_message(p.id, SN_CARBUNCLEMSG), || {
            "esperado _SN_CARBUNCLEMSG".to_owned()
        });
        env.note(format!("{nname} em {nx},{ny}: {} buffs", types.len()));
    }

    let high = env.login(CharSpec {
        level: 101,
        ..CharSpec::default()
    })?;
    talk_to(env, high.id, carbs[0])?;
    env.check(env.saw_message(high.id, NN_LEVEL_LIMIT2), || {
        "esperado _NN_Level_Limit2".to_owned()
    });
    for a in env.world.mobs[high.id].affect {
        env.check_eq(a.kind, 0, "high-level got no buff");
    }
    Ok(())
}

pub fn world_quest_coveiro(env: &mut ScenarioEnv) -> Result<(), String> {
    let npc = quest_npc(env, 0).ok_or_else(|| "sem o Coveiro (Merchant 100, grau 0)".to_owned())?;

    let low = env.login(CharSpec::default())?;
    talk_to(env, low.id, npc)?;
    env.check(env.saw_message(low.id, NN_LEVEL_LIMIT), || {
        "esperado _NN_Level_limit".to_owned()
    });

    let p = env.login(CharSpec {
        level: 50,
        ..CharSpec::default()
    })?;
    talk_to(env, p.id, npc)?;
    env.check(env.saw_message(p.id, SN_BRINGITEM), || {
        "esperado _SN_BRINGITEM".to_owned()
    });
    env.check_eq(env.world.mobs[p.id].quest_flag, 0, "quest_flag=0");

    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(4038, 0, 0, 0, 0, 0, 0);
    talk_to(env, p.id, npc)?;
    env.check_eq(env.world.mobs[p.id].quest_flag, 1, "quest_flag=1");
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 0, "4038 consumed");
    env.check(env.got_packet(p.id, MSG_SEND_ITEM_OPCODE, |_| true), || {
        "esperado _MSG_SendItem".to_owned()
    });
    let (px, py) = (env.px(p.id), env.py(p.id));
    env.check((px - 2398).abs() <= 3 && (py - 2105).abs() <= 3, || {
        format!("o Coveiro levou para {px},{py}")
    });
    Ok(())
}

pub fn world_quest_perzen_grade10(env: &mut ScenarioEnv) -> Result<(), String> {
    let npc = quest_npc(env, 10).ok_or_else(|| "sem o Perzen grau 10 (Merchant 100, grau 10)".to_owned())?;
    let p = env.login(CharSpec::default())?;
    talk_to(env, p.id, npc)?;
    env.check(env.saw_message(p.id, SN_BRINGITEM), || {
        "esperado _SN_BRINGITEM".to_owned()
    });
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(4110, 0, 0, 0, 0, 0, 0);
    talk_to(env, p.id, npc)?;
    let it = env.world.mobs[p.id].mob.carry[slot];
    env.check_eq(it.index, 3989, "Perzen gave 3989");
    let now = env.sink.wall_clock_parts();
    let today = ItemDate {
        year: now.year,
        month: now.month,
        day: now.mday,
    };
    env.check_eq(check_item_date_at(&it, today), false, "mount not expired");
    Ok(())
}

pub fn world_quest_sobrevivente(env: &mut ScenarioEnv) -> Result<(), String> {
    let npc = quest_npc(env, 22).ok_or_else(|| "sem o Sobrevivente (Merchant 100, grau 22)".to_owned())?;
    let p = env.login(CharSpec::default())?;
    talk_to(env, p.id, npc)?;
    env.check(env.saw_message(p.id, SN_BRINGITEM), || {
        "esperado _SN_BRINGITEM".to_owned()
    });
    let before = env.world.mobs[p.id].extra.kefra_ticket;
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(4127, 0, 0, 0, 0, 0, 0);
    talk_to(env, p.id, npc)?;
    env.check_eq(
        env.world.mobs[p.id].extra.kefra_ticket,
        before + 100,
        "kefra_ticket+100",
    );
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 0, "4127 consumed");
    Ok(())
}

pub fn world_quest_npc_without_quest(env: &mut ScenarioEnv) -> Result<(), String> {
    let npc = env
        .find_npc("Juli")
        .ok_or_else(|| "sem a Juli (Merchant 100, grau 12)".to_owned())?;
    let p = env.login(CharSpec::default())?;
    talk_to(env, p.id, npc)?;
    env.check(env.saw_message(p.id, NN_NO_HAVE_QUEST), || {
        "esperado _NN_NoHave_Quest".to_owned()
    });
    Ok(())
}

pub fn world_quest_jardineiro(env: &mut ScenarioEnv) -> Result<(), String> {
    let npc = quest_npc(env, 1).ok_or_else(|| "sem o Jardineiro (Merchant 100, grau 1)".to_owned())?;
    let p = env.login(CharSpec {
        level: 150,
        ..CharSpec::default()
    })?;
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(4039, 0, 0, 0, 0, 0, 0);
    talk_to(env, p.id, npc)?;
    env.check_eq(env.world.mobs[p.id].quest_flag, 2, "quest_flag=2");
    env.check_eq(env.world.mobs[p.id].mob.carry[slot].index, 0, "4039 consumed");
    let (px, py) = (env.px(p.id), env.py(p.id));
    env.check((px - 2234).abs() <= 3 && (py - 1714).abs() <= 3, || {
        format!("o Jardineiro levou para {px},{py}")
    });
    Ok(())
}

pub fn world_quest_treinador1(env: &mut ScenarioEnv) -> Result<(), String> {
    let npcs = npcs_by_merchant(env, 36);
    let &npc = npcs
        .first()
        .ok_or_else(|| "sem o Treinador 1 (Merchant 36)".to_owned())?;
    let p = env.login(CharSpec::default())?;
    let slot = env.free_carry(p.id).ok_or_else(|| "sem vaga".to_owned())?;
    env.world.mobs[p.id].mob.carry[slot] = make_item(451, 0, 0, 0, 0, 0, 0);
    talk_to(env, p.id, npc)?;
    env.check_eq(env.world.mobs[p.id].extra.mortal_quests[0], 1, "Mortal.Newbie=1");
    env.check(env.find_carry(p.id, 682).is_some(), || "não deu o item 682".to_owned());
    env.check(env.find_carry(p.id, 451).is_some(), || "451 deveria ficar".to_owned());
    env.check(
        has_affect(env, p.id, 44) || env.got_packet(p.id, MSG_SEND_AFFECT_OPCODE, |_| true),
        || "sem buff 44 / SendAffect".to_owned(),
    );
    env.check(env.got_packet(p.id, MSG_UPDATE_CARRY_OPCODE, |_| true), || {
        "esperado _MSG_UpdateCarry".to_owned()
    });

    talk_to(env, p.id, npc)?;
    env.check(env.saw_message(p.id, NN_NEWBIE_QUEST_ALREADY1), || {
        "esperado _NN_NewbieQuest_Already1".to_owned()
    });
    Ok(())
}

pub fn world_teleport_gates(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        coin: 0,
        equip: vec![(15, make_item(543, 0, 0, 0, 0, 0, 0))],
        ..CharSpec::default()
    })?;
    if env.world.mobs[p.id].mob.clan != 7 {
        return Err(format!(
            "a capa 543 não deu o reino (Clan {})",
            env.world.mobs[p.id].mob.clan
        ));
    }
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_REQ_TELEPORT_OPCODE, 0);
    env.check(!env.got_packet(p.id, MSG_ACTION_OPCODE, |_| true), || {
        "fora de portão não deveria teleportar".to_owned()
    });

    env.teleport(p.id, 2141, 2069)?;
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_REQ_TELEPORT_OPCODE, 0);
    let (px, py) = (env.px(p.id), env.py(p.id));
    env.check((px - 2588).abs() <= 4 && (py - 2096).abs() <= 4, || {
        format!("o portão do campo levou para {px},{py}")
    });
    env.check(env.got_packet(p.id, MSG_ACTION_OPCODE, |a| a.rd_i32(16) == 1), || {
        "sem _MSG_Action Effect=1".to_owned()
    });

    env.teleport(p.id, 2117, 2101)?;
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_REQ_TELEPORT_OPCODE, 0);
    env.check(env.saw_message(p.id, NN_NOT_ENOUGH_MONEY), || {
        "esperado _NN_Not_Enough_Money".to_owned()
    });
    let (px, py) = (env.px(p.id), env.py(p.id));
    env.check((px - 2117).abs() <= 1 && (py - 2101).abs() <= 1, || {
        format!("não deveria ter saído de 2117,2101 ({px},{py})")
    });

    env.world.mobs[p.id].mob.coin = 1_000;
    env.send_parm(p.id, MSG_REQ_TELEPORT_OPCODE, 0);
    env.check_eq(env.world.mobs[p.id].mob.coin, 300, "paid 700");
    env.check_eq(get_village(env.px(p.id), env.py(p.id)), 4, "arrived Noatum");

    env.world.world_state.guild_zones[4].charge_clan = 0;
    let none = env.login(CharSpec {
        coin: 1_000,
        ..CharSpec::default()
    })?;
    env.teleport(none.id, 2117, 2101)?;
    env.send_parm(none.id, MSG_REQ_TELEPORT_OPCODE, 0);
    env.check_eq(env.world.mobs[none.id].mob.coin, 300, "clanless pays 700");
    env.check_eq(get_village(env.px(none.id), env.py(none.id)), 4, "clanless in Noatum");

    env.world.world_state.guild_zones[4].charge_clan = 7;
    let owner = env.login(CharSpec {
        coin: 1_000,
        equip: vec![(15, make_item(543, 0, 0, 0, 0, 0, 0))],
        ..CharSpec::default()
    })?;
    env.teleport(owner.id, 2117, 2101)?;
    env.send_parm(owner.id, MSG_REQ_TELEPORT_OPCODE, 0);
    env.check_eq(env.world.mobs[owner.id].mob.coin, 1_000, "owner free");
    env.check_eq(get_village(env.px(owner.id), env.py(owner.id)), 4, "owner in Noatum");
    Ok(())
}
