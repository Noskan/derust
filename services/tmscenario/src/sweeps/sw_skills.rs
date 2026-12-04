//! Game-data sweep: learning and casting every class skill (`tests/scenario/sw_skills.cpp`).

use tmsrv_core::tables::{MAX_LEVEL, MAX_MOB, MAX_USER, MOB_EMPTY};

use crate::harness::{CharSpec, Click, ScenarioEnv};
use crate::packet::{OP_ATTACK_ONE, latin1_cstr};

const CLASS_NAMES: [&str; 4] = ["TK", "FM", "BM", "HT"];

fn nearest_skill_master(env: &mut ScenarioEnv, x: i32, y: i32) -> Option<usize> {
    let mut best = None;
    let mut best_dist = i32::MAX;
    for i in MAX_USER..MAX_MOB {
        let m = &env.world.mobs[i];
        if m.mode == MOB_EMPTY || m.mob.merchant != 19 {
            continue;
        }
        let d = (m.target_x - x).abs() + (m.target_y - y).abs();
        if d < best_dist && env.client_click(i) == Click::SkillMaster {
            best = Some(i);
            best_dist = d;
        }
    }
    best
}

fn nearest_monster(env: &mut ScenarioEnv, x: i32, y: i32) -> Option<usize> {
    let mut best = None;
    let mut best_dist = i32::MAX;
    for i in MAX_USER..MAX_MOB {
        let m = &env.world.mobs[i];
        if m.mode == MOB_EMPTY
            || m.mob.merchant != 0
            || m.generate_index < 0
            || m.mob.current_score.hp <= 0
            || m.mob.clan == 3
        {
            continue;
        }
        let d = (m.target_x - x).abs() + (m.target_y - y).abs();
        if d < best_dist && env.client_click(i) == Click::None {
            best = Some(i);
            best_dist = d;
        }
    }
    best
}

fn run_group(env: &mut ScenarioEnv, cls: usize, first: usize) -> Result<(), String> {
    let p = env.login(CharSpec {
        cls,
        level: MAX_LEVEL + 1,
        coin: 2_000_000_000,
        empty_carry: true,
        edit: Some(Box::new(|mob, _| {
            mob.skill_bonus = 9999;
            mob.base_score.special = [320; 4];
            mob.learned_skill[0] = 0;
        })),
        ..CharSpec::default()
    })?;

    let (px, py) = (env.px(p.id), env.py(p.id));
    let Some(master) = nearest_skill_master(env, px, py) else {
        return Err("nenhum mestre de skill (Merchant 19, tipo 3 no cliente) no mundo".to_owned());
    };
    let master_name = latin1_cstr(&env.world.mobs[master].mob.mob_name);
    let (mx, my) = (env.world.mobs[master].target_x, env.world.mobs[master].target_y);
    if !env.try_teleport(p.id, mx + 1, my + 1) {
        return Err(format!("sem casa ao lado do mestre {master_name}"));
    }

    // Learn skills in order (skill 7/15/23 requires the preceding 7).
    for pos in first..first + 8 {
        let skill = cls * 24 + pos;
        let key = format!("{}.{skill}", CLASS_NAMES[cls]);
        env.case_ran();
        env.world.mobs[p.id].mob.current_score.special[1] = 320;
        env.world.mobs[p.id].mob.current_score.special[2] = 320;
        env.world.mobs[p.id].mob.current_score.special[3] = 320;
        let bonus = env.world.mobs[p.id].mob.skill_bonus;
        env.clear_inbox(p.id);
        env.apply_bonus(p.id, 2, (5000 + skill) as i16, master as u16);

        let learned = (env.world.mobs[p.id].mob.learned_skill[0] & (1u32 << pos)) != 0;
        let sname = env.item_name((5000 + skill) as i32);
        if !learned {
            let txt = env.last_text(p.id);
            env.case_fail(
                &key,
                format!("{sname} (skill {skill}) não foi aprendida do mestre {master_name}: {txt}"),
            );
            continue;
        }
        let cost = env.world.spells.as_slice()[skill].skill_point;
        let after = env.world.mobs[p.id].mob.skill_bonus;
        env.case_check(&key, i32::from(after) == i32::from(bonus) - cost, || {
            format!("{sname}: SkillBonus {bonus} -> {after}, o custo é {cost}")
        });
    }

    // Cast non-passive skills.
    for pos in first..first + 8 {
        let skill = cls * 24 + pos;
        let key = format!("{}.{skill}", CLASS_NAMES[cls]);
        let spell = env.world.spells.as_slice()[skill];
        if (env.world.mobs[p.id].mob.learned_skill[0] & (1u32 << pos)) == 0 || spell.passive != 0 {
            continue;
        }
        let sname = env.item_name((5000 + skill) as i32);
        let mut target = p.id;
        if spell.aggressive != 0 {
            let (px, py) = (env.px(p.id), env.py(p.id));
            let Some(mob) = nearest_monster(env, px, py) else {
                env.case_fail(&key, format!("sem monstro ao alcance para usar {sname}"));
                continue;
            };
            let (tx, ty) = (env.world.mobs[mob].target_x, env.world.mobs[mob].target_y);
            if !env.try_teleport(p.id, tx + 1, ty) {
                env.case_fail(&key, format!("sem monstro ao alcance para usar {sname}"));
                continue;
            }
            env.world.mobs[mob].mob.current_score.hp = env.world.mobs[mob].mob.current_score.max_hp;
            target = mob;
        }

        let wait_ms = (spell.delay.max(0) as u64 * 1000 + 50).max(1050);
        env.step(wait_ms);
        let max_mp = env.world.mobs[p.id].mob.current_score.max_mp;
        env.world.mobs[p.id].mob.current_score.mp = max_mp;
        env.world.users[p.id].req_mp = max_mp;
        let mp = env.world.mobs[p.id].mob.current_score.mp;
        env.clear_inbox(p.id);
        env.attack(p.id, target, skill as i16, false);

        let echo = env.got_packet(p.id, OP_ATTACK_ONE, |e| {
            usize::from(e.rd_u16(42)) == p.id && i32::from(e.rd_i16(56)) == skill as i32
        });
        env.case_ran();
        let mp_after = env.world.mobs[p.id].mob.current_score.mp;
        let extra = if spell.aggressive != 0 {
            format!(
                " | alvo hp {}/{}",
                env.world.mobs[target].mob.current_score.hp, env.world.mobs[target].mob.current_score.max_hp
            )
        } else {
            String::new()
        };
        env.note(format!(
            "{key} {sname}: {}, eco {}, MP {mp} -> {mp_after}{extra}",
            if spell.aggressive != 0 { "ataque" } else { "em si" },
            if echo { "sim" } else { "não" },
        ));
        let last_txt = env.last_text(p.id);
        env.case_check(&key, echo || mp_after < mp, || {
            format!(
                "{sname} (skill {skill}, {}) não saiu: sem eco e sem gasto de MP; {last_txt}",
                if spell.aggressive != 0 { "no monstro" } else { "em si" },
            )
        });
    }

    env.logout(&p)?;
    Ok(())
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    for cls in 0..4 {
        for first in (0..24).step_by(8) {
            run_group(env, cls, first)?;
        }
    }
    Ok(())
}
