//! Game-data sweep: combat balance curve across every monster kind (`tests/scenario/sw_monsters.cpp`).

use std::collections::BTreeMap;

use tmsrv_core::tables::{MAX_CARRY, MAX_LEVEL, MAX_MOB, MAX_USER, MOB_EMPTY};

use crate::harness::{CharSpec, Click, ScenarioEnv, clean_ident, distance};
use crate::packet::{OP_ATTACK, OP_ATTACK_ONE, OP_ATTACK_TWO, OP_CNF_MOB_KILL, Packet, latin1_cstr};

const ROUNDS: usize = 10;
const KILLS: usize = 3;
const NEIGHBORS: usize = 12;
const FACTOR: f64 = 8.0;

struct Kind {
    key: String,
    name: String,
    mob: usize,
    level: i32,
    max_hp: i32,
    instances: Vec<usize>,
    ref_damage: i32,
}

#[derive(Default)]
struct Measure {
    dealt: Vec<i32>,
    taken: Vec<i32>,
    swings: i32,
    misses: i32,
    attacks_on_me: i32,
    exp: i64,
    kills: usize,
    drops: i32,
    died: bool,
    reached: bool,
}

fn is_attack(op: i16) -> bool {
    op == OP_ATTACK || op == OP_ATTACK_ONE || op == OP_ATTACK_TWO
}

fn extract_damages(pk: &Packet) -> (usize, Vec<(usize, i32)>) {
    let attacker = usize::from(pk.rd_u16(42));
    let mut dams = Vec::new();
    let mut off = 60usize;
    while off + 8 <= pk.len() {
        let tid = usize::from(pk.rd_u16(off));
        let dmg = pk.rd_i32(off + 4);
        dams.push((tid, dmg));
        off += 8;
    }
    (attacker, dams)
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    if v.len() % 2 == 1 {
        v[mid]
    } else {
        f64::midpoint(v[mid - 1], v[mid])
    }
}

fn mean(v: &[i32]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let sum: f64 = v.iter().map(|&x| f64::from(x)).sum();
    sum / (v.len() as f64)
}

fn approach(env: &mut ScenarioEnv, pid: usize, mob: usize) -> bool {
    let (tx, ty) = (env.world.mobs[mob].target_x, env.world.mobs[mob].target_y);
    if distance(env.px(pid), env.py(pid), tx, ty) <= 1 {
        return true;
    }
    env.try_teleport(pid, tx + 1, ty) && distance(env.px(pid), env.py(pid), tx, ty) <= 2
}

fn read_inbox(env: &ScenarioEnv, pid: usize, mob: usize, m: &mut Measure) {
    for pk in env.inbox(pid) {
        if !is_attack(pk.opcode()) {
            continue;
        }
        let (attacker, dams) = extract_damages(pk);
        for (tid, dmg) in dams {
            if attacker == pid && tid == mob {
                if dmg > 0 {
                    m.dealt.push(dmg);
                } else {
                    m.misses += 1;
                }
            }
            if attacker == mob && tid == pid {
                m.attacks_on_me += 1;
                if dmg > 0 {
                    m.taken.push(dmg);
                }
            }
        }
    }
}

fn carried_count(env: &ScenarioEnv, pid: usize) -> i32 {
    env.world.mobs[pid].mob.carry[..MAX_CARRY]
        .iter()
        .filter(|it| it.index > 0)
        .count() as i32
}

fn fight(env: &mut ScenarioEnv, k: &Kind) -> Result<Measure, String> {
    let mut m = Measure {
        exp: -1,
        reached: true,
        ..Measure::default()
    };
    let p = env.login(CharSpec {
        cls: 0,
        level: (k.level + 1).clamp(1, MAX_LEVEL + 1),
        empty_carry: true,
        edit: Some(Box::new(|mob, _| {
            mob.base_score.con_stat = 30_000;
        })),
        ..CharSpec::default()
    })?;

    let mut mob = k.mob;
    if !approach(env, p.id, mob) {
        m.reached = false;
        env.logout(&p)?;
        return Ok(m);
    }

    for _ in 0..ROUNDS {
        if env.world.mobs[mob].mode == MOB_EMPTY || env.world.mobs[mob].mob.current_score.hp <= 0 {
            break;
        }
        if !approach(env, p.id, mob) {
            break;
        }
        env.world.mobs[p.id].mob.current_score.damage = k.ref_damage;
        env.world.mobs[p.id].mob.current_score.hp = env.world.mobs[p.id].mob.current_score.max_hp;
        env.clear_inbox(p.id);
        env.step(1_050);
        read_inbox(env, p.id, mob, &mut m);
        if env.world.mobs[p.id].mob.current_score.hp <= 0 {
            m.died = true;
            break;
        }
        env.world.mobs[mob].mob.current_score.hp = env.world.mobs[mob].mob.current_score.max_hp;
        env.world.mobs[p.id].mob.current_score.damage = k.ref_damage;
        env.world.mobs[p.id].mob.current_score.hp = env.world.mobs[p.id].mob.current_score.max_hp;
        env.clear_inbox(p.id);
        env.attack(p.id, mob, -1, false);
        m.swings += 1;
        read_inbox(env, p.id, mob, &mut m);
        if env.world.mobs[p.id].mob.current_score.hp <= 0 {
            m.died = true;
            break;
        }
    }

    for &inst in &k.instances {
        if m.kills >= KILLS || m.died {
            break;
        }
        mob = inst;
        if env.world.mobs[mob].mode == MOB_EMPTY
            || env.world.mobs[mob].mob.current_score.hp <= 0
            || !approach(env, p.id, mob)
        {
            continue;
        }
        let before_exp = env.world.mobs[p.id].mob.exp;
        let items_before = carried_count(env, p.id);
        let mut killed = false;
        for _ in 0..4 {
            if killed || !approach(env, p.id, mob) {
                break;
            }
            env.step(1_050);
            if env.world.mobs[mob].mode == MOB_EMPTY {
                break;
            }
            env.world.mobs[p.id].mob.current_score.damage = k.ref_damage;
            env.world.mobs[p.id].mob.current_score.hp = env.world.mobs[p.id].mob.current_score.max_hp;
            env.world.mobs[mob].mob.current_score.hp = 1;
            env.clear_inbox(p.id);
            env.attack(p.id, mob, -1, false);
            killed = env.got_packet(p.id, OP_CNF_MOB_KILL, |e| usize::from(e.rd_u16(16)) == mob);
            if killed {
                m.kills += 1;
                if m.exp < 0 {
                    m.exp = env.world.mobs[p.id].mob.exp - before_exp;
                }
                m.drops += carried_count(env, p.id) - items_before;
            }
        }
    }

    env.logout(&p)?;
    Ok(m)
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut kinds: BTreeMap<String, Kind> = BTreeMap::new();
    let mut variants: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for i in MAX_USER..MAX_MOB {
        if env.world.mobs[i].mode == MOB_EMPTY
            || env.world.mobs[i].mob.merchant != 0
            || env.world.mobs[i].generate_index < 0
            || env.world.mobs[i].mob.current_score.hp <= 0
        {
            continue;
        }
        if env.client_click(i) != Click::None {
            continue;
        }
        let mob = &env.world.mobs[i].mob;
        let name = latin1_cstr(&mob.mob_name);
        let lvl = i32::from(mob.current_score.level);
        let base = format!("{}.L{lvl}", clean_ident(&name, true));
        let stats = format!(
            "{}/{}/{}/{}",
            mob.current_score.max_hp, mob.current_score.damage, mob.current_score.ac, mob.exp
        );
        let vs = variants.entry(base.clone()).or_default();
        let v_idx = match vs.iter().position(|s| s == &stats) {
            Some(p) => p,
            None => {
                vs.push(stats);
                vs.len() - 1
            }
        };
        let key = if v_idx == 0 {
            base
        } else {
            format!("{base}.{}", v_idx + 1)
        };
        let entry = kinds.entry(key.clone()).or_insert_with(|| Kind {
            key,
            name,
            mob: i,
            level: lvl,
            max_hp: mob.current_score.max_hp,
            instances: Vec::new(),
            ref_damage: 0,
        });
        entry.instances.push(i);
    }

    if kinds.is_empty() {
        return Err("nenhum monstro no mundo".to_owned());
    }

    // AC median curve within +/- 20 levels.
    let ac_pairs: Vec<(i32, f64)> = kinds
        .values()
        .map(|k| (k.level, f64::from(env.world.mobs[k.mob].mob.current_score.ac)))
        .collect();
    for k in kinds.values_mut() {
        let acs: Vec<f64> = ac_pairs
            .iter()
            .filter(|&&(lvl, _)| (lvl - k.level).abs() <= 20)
            .map(|&(_, ac)| ac)
            .collect();
        k.ref_damage = (median(acs) as i32) + 100 + k.level;
    }

    struct Row {
        key: String,
        name: String,
        level: i32,
        m: Measure,
        dealt: f64,
        taken: f64,
        hits: f64,
    }

    let kind_list: Vec<Kind> = kinds.into_values().collect();
    let mut rows = Vec::with_capacity(kind_list.len());
    for k in &kind_list {
        env.case_ran();
        let m = fight(env, k)?;
        if !m.reached {
            let (tx, ty) = (env.world.mobs[k.mob].target_x, env.world.mobs[k.mob].target_y);
            env.case_fail(
                &k.key,
                format!(
                    "{} (nível {}) em {tx},{ty}: sem casa livre em volta para chegar",
                    k.name, k.level
                ),
            );
            continue;
        }
        let dealt = mean(&m.dealt);
        let taken = mean(&m.taken);
        let hits = if dealt > 0.0 { f64::from(k.max_hp) / dealt } else { 0.0 };
        let mb = &env.world.mobs[k.mob];
        env.note(format!(
            "{}: clan {} ac {} dmg {} ref {} | nível {} hp {} | dei {:.0} ({} de {}, {} erros) | levei {:.0} ({} de {} ataques) | golpes {:.0} | exp {} | abates {} drops {}{}",
            k.key,
            mb.mob.clan,
            mb.mob.current_score.ac,
            mb.mob.current_score.damage,
            k.ref_damage,
            k.level,
            k.max_hp,
            dealt,
            m.dealt.len(),
            m.swings,
            m.misses,
            taken,
            m.taken.len(),
            m.attacks_on_me,
            hits,
            m.exp,
            m.kills,
            m.drops,
            if m.died { " | MORREU" } else { "" }
        ));
        rows.push(Row {
            key: k.key.clone(),
            name: k.name.clone(),
            level: k.level,
            m,
            dealt,
            taken,
            hits,
        });
    }

    fn family(key: &str) -> &str {
        key.split(".L").next().unwrap_or(key)
    }
    type RowMetric = (&'static str, fn(&Row) -> bool, fn(&Row) -> f64);
    let metrics: [RowMetric; 4] = [
        ("dano recebido por golpe", |r| !r.m.taken.is_empty(), |r| r.taken),
        ("dano dado por golpe", |r| !r.m.dealt.is_empty(), |r| r.dealt),
        ("golpes até o abate", |r| !r.m.dealt.is_empty(), |r| r.hits.max(1.0)),
        ("EXP do abate", |r| r.m.exp >= 0, |r| r.m.exp as f64),
    ];

    for (ri, r) in rows.iter().enumerate() {
        env.case_check(&r.key, !r.m.died, || {
            format!(
                "{} (nível {}) matou a referência em {} golpes",
                r.name, r.level, r.m.swings
            )
        });
        for &(what, has, val) in &metrics {
            if !has(r) {
                continue;
            }
            let mut near: Vec<&Row> = rows
                .iter()
                .enumerate()
                .filter(|&(oi, o)| oi != ri && has(o) && family(&o.key) != family(&r.key))
                .map(|(_, o)| o)
                .collect();
            near.sort_by_key(|o| (o.level - r.level).abs());
            near.truncate(NEIGHBORS);
            if near.len() < 4 {
                continue;
            }
            let vals: Vec<f64> = near.iter().map(|o| val(o)).collect();
            let med = median(vals);
            if med <= 0.0 {
                continue;
            }
            let v = val(r);
            env.case_check(&r.key, v <= med * FACTOR && v >= med / FACTOR, || {
                format!(
                    "{} (nível {}): {what} {v:.0}, a mediana dos {} tipos de nível perto é {med:.0}",
                    r.name,
                    r.level,
                    near.len()
                )
            });
        }
    }

    env.note(format!("{} tipos de monstro", rows.len()));
    Ok(())
}
