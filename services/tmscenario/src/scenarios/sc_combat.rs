//! Combat, level-up rewards, skill learning, movement, motion, PK, and bonus points (`sc_combat.cpp`).

use tmsrv_core::tables::client_message_tables::MSG_PK_MODE_OPCODE;
use tmsrv_core::tables::world_tables::NEXT_LEVEL;
use tmsrv_core::tables::{
    MAX_CARGO, MAX_MOB, MAX_USER, MOB_EMPTY, MSG_ACTION_OPCODE, MSG_ATTACK_ONE_OPCODE, MSG_MOTION_OPCODE,
    MSG_PK_INFO_OPCODE, MSG_UPDATE_ETC_OPCODE, MSG_UPDATE_SCORE_OPCODE,
};

use crate::harness::{CharSpec, ScenarioEnv};
use crate::packet::latin1_cstr;
use crate::packet_sc::{encode_motion, encode_set_short_skill};
use crate::scenarios::{NN_LEVEL_UP, NN_MAXIMUM_POINT_NOW};

const DEFAULT_TYPE: [usize; 4] = [1, 2, 1, 3];

pub fn combat_porco_kill_gives_exp(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let (px, py) = (env.px(p.id), env.py(p.id));
    let porco = env
        .find_mob("Porco", px, py, 40)
        .ok_or_else(|| format!("nenhum Porco a até 40 casas de {px},{py}"))?;
    let exp_before = env.world.mobs[p.id].mob.exp;
    let kill = env
        .kill(p.id, porco, 60)
        .ok_or_else(|| format!("o Porco {porco} não morreu"))?;
    let killer = usize::from(kill.rd_u16(18));
    let kill_exp = i64::from_le_bytes(kill.bytes[24..32].try_into().unwrap_or([0; 8]));
    env.check_eq(killer, p.id, "killer");
    env.check(kill_exp > exp_before, || {
        format!("EXP não subiu: {exp_before} -> {kill_exp}")
    });
    env.check_eq(env.world.mobs[p.id].mob.exp, kill_exp, "mob.exp");
    env.note(format!("Porco {porco} abatido; EXP {exp_before} -> {kill_exp}"));
    Ok(())
}

fn first_reward_level(env: &ScenarioEnv, cls: usize, kind: usize) -> Option<usize> {
    (1..400).find(|&lvl| env.world.spawn_level_items.slots[cls][kind][lvl][0].index != 0)
}

fn level_up_reward(env: &mut ScenarioEnv, cls: usize) -> Result<(), String> {
    let kind = DEFAULT_TYPE[cls];
    let level = first_reward_level(env, cls, kind)
        .ok_or_else(|| format!("o LevelItem.txt não tem recompensa para a classe {cls}, tipo {kind}"))?;

    let p = env.login(CharSpec {
        cls,
        level: level as i32,
        edit: Some(Box::new(move |mob, _| {
            mob.exp = NEXT_LEVEL[level] - 1;
            mob.base_score.str_stat = 20;
            mob.base_score.int_stat = 20;
            mob.base_score.dex_stat = 20;
            match kind {
                1 => mob.base_score.str_stat = 200,
                2 => mob.base_score.int_stat = 200,
                _ => mob.base_score.dex_stat = 200,
            }
        })),
        ..CharSpec::default()
    })?;
    env.check_eq(
        i32::from(env.world.mobs[p.id].mob.base_score.level),
        (level - 1) as i32,
        "base level before kill",
    );

    let (px, py) = (env.px(p.id), env.py(p.id));
    let porco = env
        .find_mob("Porco", px, py, 40)
        .ok_or_else(|| format!("nenhum Porco perto de {px},{py}"))?;
    env.world.mobs[porco].mob.current_score.hp = 1;
    env.world.mobs[porco].mob.exp = 2_000;
    env.kill(p.id, porco, 60)
        .ok_or_else(|| "o Porco não morreu".to_owned())?;

    env.check_eq(
        i32::from(env.world.mobs[p.id].mob.base_score.level),
        level as i32,
        "base level after kill",
    );
    env.check(env.saw_message(p.id, NN_LEVEL_UP), || {
        "esperado _NN_Level_Up".to_owned()
    });
    let rewards = env.world.spawn_level_items.slots[cls][kind][level];
    for want in rewards {
        if want.index == 0 {
            break;
        }
        let in_cargo = env.world.users[p.id].cargo[..MAX_CARGO].contains(&want);
        let name = env.item_name(i32::from(want.index));
        env.check(in_cargo, || {
            format!(
                "classe {cls} nível {}: {name} ({}) não chegou ao baú",
                level + 1,
                want.index
            )
        });
        env.check(env.saw_text(p.id, &name), || {
            format!("sem o aviso de item chegou para {name}")
        });
    }
    let first_name = env.item_name(i32::from(rewards[0].index));
    env.note(format!(
        "classe {cls}: nível {level} -> {}, recompensa {first_name}",
        level + 1
    ));
    Ok(())
}

pub fn combat_level_up_reward_tk(env: &mut ScenarioEnv) -> Result<(), String> {
    level_up_reward(env, 0)
}
pub fn combat_level_up_reward_fm(env: &mut ScenarioEnv) -> Result<(), String> {
    level_up_reward(env, 1)
}
pub fn combat_level_up_reward_bm(env: &mut ScenarioEnv) -> Result<(), String> {
    level_up_reward(env, 2)
}
pub fn combat_level_up_reward_ht(env: &mut ScenarioEnv) -> Result<(), String> {
    level_up_reward(env, 3)
}

fn nearest_skill_master(env: &ScenarioEnv, x: i32, y: i32) -> Option<usize> {
    let mut best = None;
    let mut best_dist = i32::MAX;
    for (i, m) in env.world.mobs.iter().enumerate().take(MAX_MOB).skip(MAX_USER) {
        if m.mode == MOB_EMPTY || m.mob.merchant != 19 {
            continue;
        }
        let d = (m.target_x - x).abs() + (m.target_y - y).abs();
        if d < best_dist {
            best = Some(i);
            best_dist = d;
        }
    }
    best
}

fn learn_and_use_skill(env: &mut ScenarioEnv, cls: usize) -> Result<(), String> {
    let mut skill: Option<usize> = None;
    for pos in 0..24 {
        let s = cls * 24 + pos;
        let Some(sp) = env.world.spells.get(s as i32) else {
            continue;
        };
        if pos == 7 || pos == 15 || pos == 23 || sp.passive != 0 || sp.aggressive == 0 || sp.mana_spent <= 0 {
            continue;
        }
        let Some(it) = env.world.item_list.get((5000 + s) as i32) else {
            continue;
        };
        if it.req_int != 0 || it.req_dex != 0 || it.req_con != 0 {
            continue;
        }
        skill = Some(s);
        break;
    }
    let skill = skill.ok_or_else(|| format!("classe {cls} sem skill de ataque sem requisito de maestria"))?;
    let req_level = i32::from(env.world.item_list.get((5000 + skill) as i32).map_or(0, |e| e.req_lvl));
    let skill_point = env.world.spells.get(skill as i32).map_or(0, |s| s.skill_point) as u16;

    let p = env.login(CharSpec {
        cls,
        level: req_level + 1,
        ..CharSpec::default()
    })?;
    if env.world.mobs[p.id].mob.skill_bonus < skill_point {
        env.world.mobs[p.id].mob.skill_bonus = skill_point;
    }
    let master = nearest_skill_master(env, env.px(p.id), env.py(p.id))
        .ok_or_else(|| "nenhum mestre de skill (Merchant 19) no mundo".to_owned())?;
    let bonus_before = env.world.mobs[p.id].mob.skill_bonus;
    let learn_bit = 1u32 << (skill % 24);

    env.apply_bonus(p.id, 2, (5000 + skill) as i16, 0);
    env.check((env.world.mobs[p.id].mob.learned_skill[0] & learn_bit) == 0, || {
        format!("aprendeu a skill {skill} com TargetID 0")
    });

    env.apply_bonus(p.id, 2, (5000 + skill) as i16, master as u16);
    if (env.world.mobs[p.id].mob.learned_skill[0] & learn_bit) == 0 {
        let sname = env.item_name((5000 + skill) as i32);
        let mname = latin1_cstr(&env.world.mobs[master].mob.mob_name);
        return Err(format!(
            "classe {cls}: a skill {skill} ({sname}) não foi aprendida do mestre {mname}"
        ));
    }
    env.check_eq(
        env.world.mobs[p.id].mob.skill_bonus,
        bonus_before - skill_point,
        "skill_bonus",
    );
    env.check(env.got_packet(p.id, MSG_UPDATE_ETC_OPCODE, |_| true), || {
        "esperado _MSG_UpdateEtc".to_owned()
    });

    let porco = env
        .find_mob("Porco", env.px(p.id), env.py(p.id), 60)
        .ok_or_else(|| "nenhum Porco perto".to_owned())?;
    let (tx, ty) = (env.world.mobs[porco].target_x, env.world.mobs[porco].target_y);
    env.teleport(p.id, tx + 1, ty)?;
    let max_mp = env.world.mobs[p.id].mob.current_score.max_mp;
    env.world.mobs[p.id].mob.current_score.mp = max_mp;
    env.world.users[p.id].req_mp = max_mp;
    let mp_before = max_mp;
    let hp_before = env.world.mobs[porco].mob.current_score.hp;
    env.clear_inbox(p.id);
    env.attack(p.id, porco, skill as i16, true);
    let echo = env.got_packet(p.id, MSG_ATTACK_ONE_OPCODE, |e| {
        usize::from(e.rd_u16(42)) == p.id && e.rd_i16(56) == skill as i16
    });
    env.check(echo, || {
        format!("classe {cls}: sem o eco do ataque com a skill {skill}")
    });
    let mp_after = env.world.mobs[p.id].mob.current_score.mp;
    env.check(mp_after < mp_before, || {
        format!("classe {cls}: a skill {skill} não gastou MP ({mp_before})")
    });
    env.check(
        env.world.mobs[porco].mob.current_score.hp < hp_before || env.world.mobs[porco].mode == MOB_EMPTY,
        || format!("classe {cls}: a skill {skill} não feriu o Porco"),
    );
    let sname = env.item_name((5000 + skill) as i32);
    env.note(format!(
        "classe {cls}: aprendeu e usou {sname} (skill {skill}, nível {}); MP {mp_before} -> {mp_after}",
        req_level + 1
    ));
    Ok(())
}

pub fn combat_learn_and_use_skill_tk(env: &mut ScenarioEnv) -> Result<(), String> {
    learn_and_use_skill(env, 0)
}
pub fn combat_learn_and_use_skill_fm(env: &mut ScenarioEnv) -> Result<(), String> {
    learn_and_use_skill(env, 1)
}
pub fn combat_learn_and_use_skill_bm(env: &mut ScenarioEnv) -> Result<(), String> {
    learn_and_use_skill(env, 2)
}
pub fn combat_learn_and_use_skill_ht(env: &mut ScenarioEnv) -> Result<(), String> {
    learn_and_use_skill(env, 3)
}

pub fn combat_walk_seen_by_others(env: &mut ScenarioEnv) -> Result<(), String> {
    let a = env.login(CharSpec::default())?;
    let b = env.login(CharSpec::default())?;
    env.teleport(b.id, env.px(a.id) + 2, env.py(a.id))?;
    env.clear_inbox(a.id);
    env.clear_inbox(b.id);
    let (x0, y0) = (env.px(a.id), env.py(a.id));
    if !env.walk(a.id, x0 + 3, y0 + 3) && env.px(a.id) == x0 && env.py(a.id) == y0 {
        return Err(format!("não andou de {x0},{y0}"));
    }
    env.check(
        env.got_packet(b.id, MSG_ACTION_OPCODE, |m| usize::from(m.rd_u16(6)) == a.id),
        || "B não viu o _MSG_Action de A".to_owned(),
    );
    env.check(
        !env.got_packet(a.id, MSG_ACTION_OPCODE, |m| usize::from(m.rd_u16(6)) == a.id),
        || "A não deveria receber eco do próprio passo".to_owned(),
    );
    Ok(())
}

pub fn combat_motion_broadcast(env: &mut ScenarioEnv) -> Result<(), String> {
    let a = env.login(CharSpec::default())?;
    let b = env.login(CharSpec::default())?;
    env.teleport(b.id, env.px(a.id) + 2, env.py(a.id))?;
    env.clear_inbox(b.id);
    let pkt = encode_motion(a.id as i16, env.sink.tick_ms(), 14);
    env.send_raw(a.id, pkt.clone());
    env.check(env.got_packet(a.id, MSG_MOTION_OPCODE, |_| true), || {
        "A não recebeu _MSG_Motion".to_owned()
    });
    env.check(
        env.got_packet(b.id, MSG_MOTION_OPCODE, |p| {
            usize::from(p.rd_u16(6)) == a.id && p.rd_i16(12) == 14
        }),
        || "B não recebeu _MSG_Motion(14) de A".to_owned(),
    );

    env.world.mobs[a.id].mob.current_score.hp = 0;
    env.clear_inbox(b.id);
    env.send_raw(a.id, pkt);
    env.check(!env.got_packet(b.id, MSG_MOTION_OPCODE, |_| true), || {
        "morto não deveria emitir emoção".to_owned()
    });
    Ok(())
}

pub fn combat_pk_mode(env: &mut ScenarioEnv) -> Result<(), String> {
    env.world.world_state.newbie_event_server = 0;
    env.world.sync_shared_scalars();
    let a = env.login(CharSpec::default())?;
    let b = env.login(CharSpec::default())?;
    env.teleport(b.id, env.px(a.id) + 2, env.py(a.id))?;
    env.clear_inbox(b.id);
    env.send_parm(a.id, MSG_PK_MODE_OPCODE, 1);
    env.check_eq(env.world.users[a.id].pk_mode, 1, "pk_mode=1");
    env.check(
        env.got_packet(b.id, MSG_PK_INFO_OPCODE, |p| {
            usize::from(p.rd_u16(6)) == a.id && p.rd_i32(12) == 1
        }),
        || "B não recebeu _MSG_PKInfo=1".to_owned(),
    );
    env.clear_inbox(a.id);
    env.send_parm(a.id, MSG_PK_MODE_OPCODE, 0);
    env.check_eq(env.world.users[a.id].pk_mode, 0, "pk_mode=0");
    env.check(env.got_packet(a.id, MSG_PK_INFO_OPCODE, |p| p.rd_i32(12) == 0), || {
        "A não recebeu _MSG_PKInfo=0".to_owned()
    });

    env.world.world_state.newbie_event_server = 1;
    env.world.sync_shared_scalars();
    env.clear_inbox(a.id);
    env.send_parm(a.id, MSG_PK_MODE_OPCODE, 0);
    env.check(env.got_packet(a.id, MSG_PK_INFO_OPCODE, |p| p.rd_i32(12) == 1), || {
        "em NewbieEventServer o PKInfo deveria sair como 1".to_owned()
    });
    Ok(())
}

pub fn combat_short_skill_bar_persists(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let skills: [u8; 20] = std::array::from_fn(|i| (i + 1) as u8);
    let pkt = encode_set_short_skill(p.id as i16, env.sink.tick_ms(), &skills);
    env.send_raw(p.id, pkt);
    env.check_eq(env.world.mobs[p.id].mob.short_skill[0], 1, "mob.short_skill[0]");
    env.check_eq(env.world.mobs[p.id].mob.short_skill[3], 4, "mob.short_skill[3]");
    env.check_eq(env.world.session.ext[p.id].short_skill[0], 5, "ext.short_skill[0]");
    env.check_eq(env.world.session.ext[p.id].short_skill[15], 20, "ext.short_skill[15]");
    let q = env.relogin(&p)?;
    env.check_eq(env.world.mobs[q.id].mob.short_skill[2], 3, "relogin short_skill[2]");
    env.check_eq(env.world.session.ext[q.id].short_skill[7], 12, "relogin ext[7]");
    Ok(())
}

pub fn combat_apply_bonus_points(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        level: 2,
        edit: Some(Box::new(|m, _| {
            m.special_bonus = 5;
            m.base_score.special[1] = 2;
        })),
        ..CharSpec::default()
    })?;
    let str_before = env.world.mobs[p.id].mob.base_score.str_stat;
    let points = env.world.mobs[p.id].mob.score_bonus;
    if points == 0 {
        return Err("nível 2 sem ponto de atributo".to_owned());
    }
    env.clear_inbox(p.id);
    env.apply_bonus(p.id, 0, 0, 0);
    env.check_eq(env.world.mobs[p.id].mob.base_score.str_stat, str_before + 1, "str+1");
    env.check_eq(env.world.mobs[p.id].mob.score_bonus, points - 1, "score_bonus-1");
    env.check(env.got_packet(p.id, MSG_UPDATE_SCORE_OPCODE, |_| true), || {
        "esperado _MSG_UpdateScore".to_owned()
    });
    env.check(env.got_packet(p.id, MSG_UPDATE_ETC_OPCODE, |_| true), || {
        "esperado _MSG_UpdateEtc".to_owned()
    });

    env.apply_bonus(p.id, 1, 1, 0);
    env.check_eq(env.world.mobs[p.id].mob.base_score.special[1], 3, "special[1]=3");
    env.check_eq(env.world.mobs[p.id].mob.special_bonus, 4, "special_bonus=4");

    env.clear_inbox(p.id);
    env.apply_bonus(p.id, 1, 1, 0);
    env.check_eq(env.world.mobs[p.id].mob.base_score.special[1], 3, "special[1] capped");
    env.check_eq(env.world.mobs[p.id].mob.special_bonus, 4, "special_bonus unchanged");
    env.check(env.saw_message(p.id, NN_MAXIMUM_POINT_NOW), || {
        "esperado _NN_Maximum_Point_Now".to_owned()
    });
    Ok(())
}
