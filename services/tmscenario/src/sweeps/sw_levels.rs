//! Game-data sweep: leveling curve and `LevelItem.txt` rewards across all 4 classes × 3 builds (`tests/scenario/sw_levels.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::tables::item_spawn_tables::MAX_LEVEL_ITEM_PER_LEVEL;
use tmsrv_core::tables::world_tables::NEXT_LEVEL;
use tmsrv_core::tables::{MAX_CARGO, MAX_LEVEL, MAX_MOB, MAX_USER, MOB_EMPTY};

use crate::harness::{CharSpec, Click, ScenarioEnv, distance};
use crate::packet::{OP_CNF_MOB_KILL, latin1_cstr};

const CLASS_NAMES: [&str; 4] = ["TK", "FM", "BM", "HT"];
const BUILD_NAMES: [&str; 4] = ["livre", "str", "int", "dex"];
const DEFAULT_TYPE: [usize; 4] = [1, 2, 1, 3];
const NN_LEVEL_UP: i32 = 53;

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

fn reward_for(env: &ScenarioEnv, cls: usize, btype: usize, level: usize) -> Option<[Item; MAX_LEVEL_ITEM_PER_LEVEL]> {
    if level >= 400 {
        return None;
    }
    let slots = &env.world.spawn_level_items.slots;
    if slots[cls][btype][level][0].index != 0 {
        return Some(slots[cls][btype][level]);
    }
    if slots[cls][DEFAULT_TYPE[cls]][level][0].index != 0 {
        return Some(slots[cls][DEFAULT_TYPE[cls]][level]);
    }
    if slots[cls][0][level][0].index != 0 {
        return Some(slots[cls][0][level]);
    }
    None
}

fn climb(env: &mut ScenarioEnv, cls: usize, btype: usize) -> Result<(), String> {
    let who = format!("{}.{}", CLASS_NAMES[cls], BUILD_NAMES[btype]);
    let p = env.login(CharSpec {
        cls,
        level: 1,
        ..CharSpec::default()
    })?;
    let mut rewards = 0usize;

    let max_lvl = MAX_LEVEL as usize;
    for cur in 0..max_lvl {
        let key = format!("{who}.L{}", cur + 2);
        env.case_ran();

        let bonus = env.world.mobs[p.id].mob.score_bonus as i16;
        match btype {
            1 => {
                env.world.mobs[p.id].mob.base_score.str_stat =
                    env.world.mobs[p.id].mob.base_score.str_stat.wrapping_add(bonus)
            }
            2 => {
                env.world.mobs[p.id].mob.base_score.int_stat =
                    env.world.mobs[p.id].mob.base_score.int_stat.wrapping_add(bonus)
            }
            _ => {
                env.world.mobs[p.id].mob.base_score.dex_stat =
                    env.world.mobs[p.id].mob.base_score.dex_stat.wrapping_add(bonus)
            }
        }
        env.world.mobs[p.id].mob.score_bonus = 0;
        env.world.users[p.id].cargo = [Item::empty(); MAX_CARGO];

        let px = env.px(p.id);
        let py = env.py(p.id);
        let Some(target) = nearest_monster(env, px, py) else {
            env.case_fail(&key, format!("nenhum monstro perto de {px},{py} para o abate"));
            break;
        };
        let tx = env.world.mobs[target].target_x;
        let ty = env.world.mobs[target].target_y;
        let tname = latin1_cstr(&env.world.mobs[target].mob.mob_name);
        if distance(px, py, tx, ty) > 1 && !env.try_teleport(p.id, tx + 1, ty) {
            env.case_fail(&key, format!("sem casa livre ao lado de {tname} em {tx},{ty}"));
            break;
        }

        let gap = if cur + 2 <= max_lvl {
            NEXT_LEVEL[cur + 2] - NEXT_LEVEL[cur + 1]
        } else {
            400_000
        };
        {
            let tm = &mut env.world.mobs[target].mob;
            tm.current_score.hp = 1;
            tm.current_score.level = cur as i16;
            tm.base_score.level = cur as i16;
            tm.exp = (gap / 4).clamp(300, 100_000);
            tm.current_score.damage = 0;
            tm.equip[13] = Item::empty();
        }
        let skill = env.world.mobs[p.id].mob.skill_bonus;
        let special = env.world.mobs[p.id].mob.special_bonus;
        env.world.mobs[p.id].mob.exp = NEXT_LEVEL[cur + 1] - 1;
        env.world.mobs[p.id].mob.current_score.hp = env.world.mobs[p.id].mob.current_score.max_hp;

        env.clear_inbox(p.id);
        env.attack(p.id, target, -1, true);
        let killed = env.got_packet(p.id, OP_CNF_MOB_KILL, |e| usize::from(e.rd_u16(16)) == target);
        if !killed {
            env.case_fail(&key, format!("o abate de {tname} não aconteceu"));
            continue;
        }
        let got_lvl = i32::from(env.world.mobs[p.id].mob.base_score.level);
        if got_lvl != (cur + 1) as i32 {
            let exp_now = env.world.mobs[p.id].mob.exp;
            env.case_fail(
                &key,
                format!(
                    "com {exp_now} de EXP (a tabela pede {}), o nível ficou {}",
                    NEXT_LEVEL[cur + 1],
                    got_lvl + 1
                ),
            );
            env.world.mobs[p.id].mob.base_score.level = (cur + 1) as i16;
            continue;
        }

        let saw_up = env.saw_message(p.id, NN_LEVEL_UP);
        env.case_check(&key, saw_up, || "sem o aviso _NN_Level_Up".to_owned());
        let sb = env.world.mobs[p.id].mob.score_bonus;
        let skb = env.world.mobs[p.id].mob.skill_bonus;
        let spb = env.world.mobs[p.id].mob.special_bonus;
        env.case_check(&key, sb > 0, || "nenhum ponto de atributo".to_owned());
        env.case_check(&key, skb > skill, || {
            format!("nenhum ponto de skill (SkillBonus {skb})")
        });
        env.case_check(&key, spb > special, || {
            format!("nenhum ponto de maestria (SpecialBonus {spb})")
        });

        if let Some(want) = reward_for(env, cls, btype, cur + 1) {
            for item in want {
                if item.index == 0 {
                    break;
                }
                rewards += 1;
                let in_cargo = env.world.users[p.id].cargo.contains(&item);
                let iname = env.item_name(i32::from(item.index));
                env.case_check(&key, in_cargo, || {
                    format!("a recompensa {iname} ({}) não chegou ao baú", item.index)
                });
                let saw_reward = env.saw_text(p.id, &iname);
                env.case_check(&key, saw_reward, || format!("sem o aviso da recompensa {iname}"));
            }
        }
    }

    let final_lvl = i32::from(env.world.mobs[p.id].mob.base_score.level) + 1;
    env.note(format!(
        "{who}: nível {final_lvl}, {rewards} recompensas do LevelItem conferidas"
    ));
    env.logout(&p)?;
    Ok(())
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    for level in 1..=(MAX_LEVEL as usize) {
        env.case_ran();
        let key = format!("tabela.L{}", level + 1);
        env.case_check(&key, NEXT_LEVEL[level] > NEXT_LEVEL[level - 1], || {
            format!(
                "g_pNextLevel[{level}] = {} não passa de g_pNextLevel[{}] = {}",
                NEXT_LEVEL[level],
                level - 1,
                NEXT_LEVEL[level - 1]
            )
        });
    }
    for cls in 0..4 {
        for btype in 1..=3 {
            climb(env, cls, btype)?;
        }
    }
    Ok(())
}
