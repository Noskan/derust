//! Game-data sweep: client `Mixlist.bin` combine recipes against all NPC/alchemy handlers (`tests/scenario/sw_combine.cpp::combine`).

use std::collections::BTreeMap;

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL};
use tmsrv_core::tables::world_tables::NEXT_LEVEL;
use tmsrv_core::tables::{MAX_CARRY, MAX_COMBINE, MAX_ITEMLIST, MAX_LEVEL};

use crate::harness::{CharSpec, PlayerRef, ScenarioEnv};
use crate::packet::OP_COMBINE_COMPLETE;
use crate::sweeps::mixlist::{Recipe, Slot, build_pool, handler_name, read_mixlist, shape, submenu};

const MAX_TRIES: usize = 50_000;

#[derive(Clone, Copy)]
struct Profile {
    name: &'static str,
    class_master: i16,
    level: i32,
    cls: usize,
}

const PROFILES: [Profile; 7] = [
    Profile {
        name: "celestial",
        class_master: CLASS_MASTER_CELESTIAL,
        level: 0,
        cls: 0,
    },
    Profile {
        name: "mortal",
        class_master: CLASS_MASTER_MORTAL,
        level: 0,
        cls: 0,
    },
    Profile {
        name: "arch",
        class_master: CLASS_MASTER_ARCH,
        level: 0,
        cls: 0,
    },
    Profile {
        name: "sub",
        class_master: CLASS_MASTER_SCELESTIAL,
        level: 0,
        cls: 0,
    },
    Profile {
        name: "arch 355",
        class_master: CLASS_MASTER_ARCH,
        level: 355,
        cls: 0,
    },
    Profile {
        name: "arch 370",
        class_master: CLASS_MASTER_ARCH,
        level: 370,
        cls: 0,
    },
    Profile {
        name: "caçadora",
        class_master: CLASS_MASTER_CELESTIAL,
        level: 0,
        cls: 3,
    },
];

struct SearchRng(u64);

impl SearchRng {
    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) as usize) % bound
    }
}

fn try_combine(env: &mut ScenarioEnv, pid: usize, msg: u16, items: &[Item], snap: &Mob, extra: &MobExtra) -> i32 {
    env.world.mobs[pid].mob = snap.clone();
    env.world.mobs[pid].extra = *extra;
    env.world.mobs[pid].mob.carry = [Item::empty(); MAX_CARRY];
    let mut inv_pos = [-1i8; 8];
    for (i, &it) in items.iter().take(MAX_COMBINE).enumerate() {
        env.world.mobs[pid].mob.carry[i] = it;
        inv_pos[i] = i as i8;
    }
    env.clear_inbox(pid);
    env.combine_item(pid, msg, items, &inv_pos);
    env.last_packet(pid, OP_COMBINE_COMPLETE, |_| true)
        .map_or(-1, |pk| pk.rd_i32(12))
}

#[allow(clippy::too_many_arguments)]
fn search(
    env: &mut ScenarioEnv,
    pid: usize,
    r: &Recipe,
    slots: &[Slot],
    pool: &[i32],
    groups: &[Vec<i32>],
    snap: &Mob,
    extra: &MobExtra,
    tries: &mut usize,
    last_text: &mut String,
) -> i32 {
    let mut dims: BTreeMap<usize, &Slot> = BTreeMap::new();
    for s in slots {
        dims.entry(s.dim).or_insert(s);
    }
    let mut any = false;
    let mut product = 1usize;
    for s in dims.values() {
        any = any || s.any;
        if !s.any {
            product = product.saturating_mul(s.options.len().max(1)).min(MAX_TRIES + 1);
        }
    }

    let mut rng = SearchRng((r.idx as u64).wrapping_mul(7_919).wrapping_add(17));
    let mut at: BTreeMap<usize, usize> = dims.keys().map(|&d| (d, 0)).collect();
    let limit = if any { MAX_TRIES } else { product.min(MAX_TRIES) };
    let mut last = -1;

    for _ in 0..limit {
        let group = &groups[rng.next_usize(groups.len())];
        let same_pos = rng.next_usize(2) == 0;
        let mut pick: BTreeMap<usize, Item> = BTreeMap::new();
        for (&d, s) in &dims {
            let item = if s.any {
                let from = if same_pos { group.as_slice() } else { pool };
                let mut it = s.generic;
                it.index = from[rng.next_usize(from.len())] as i16;
                it
            } else {
                let idx = if any { rng.next_usize(s.options.len()) } else { at[&d] };
                s.options[idx]
            };
            pick.insert(d, item);
        }
        if !any {
            for (&d, idx) in &mut at {
                *idx += 1;
                if *idx < dims[&d].options.len() {
                    break;
                }
                *idx = 0;
            }
        }
        let items: Vec<Item> = slots.iter().map(|s| pick[&s.dim]).collect();
        last = try_combine(env, pid, r.msg, &items, snap, extra);
        *tries += 1;
        if let Some(txt) = env.texts(pid).pop() {
            *last_text = txt;
        }
        if matches!(last, 1 | 2 | -1) {
            return last;
        }
    }
    last
}

fn login_profile(env: &mut ScenarioEnv, prof: Profile) -> Result<PlayerRef, String> {
    let cm = prof.class_master;
    env.login(CharSpec {
        cls: prof.cls,
        level: if prof.level != 0 { prof.level } else { MAX_LEVEL + 1 },
        coin: 2_000_000_000,
        empty_carry: true,
        edit: Some(Box::new(move |mob, extra| {
            extra.class_master = cm;
            extra.fame = 10;
            mob.exp = NEXT_LEVEL[MAX_LEVEL as usize];
            mob.base_score.str_stat = 2000;
            mob.base_score.int_stat = 2000;
            mob.base_score.dex_stat = 2000;
            mob.base_score.con_stat = 2000;
        })),
        ..CharSpec::default()
    })
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    let (recipes, grids) = read_mixlist(env)?;
    let pool = build_pool(env);
    let mut by_pos: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for &idx in &pool {
        let pos = env.world.item_list.get(idx).map_or(0, |d| d.pos);
        by_pos.entry(i32::from(pos)).or_default().push(idx);
    }
    let groups: Vec<Vec<i32>> = by_pos.into_values().collect();
    env.note(format!(
        "{} receitas no Mixlist, {} representantes de equipamento",
        recipes.len(),
        pool.len()
    ));

    let mut ok = 0usize;
    for r in &recipes {
        let key = format!("r{}", r.idx);
        env.case_ran();
        let (slots, desc) = shape(env, &grids, r);
        let result = if r.result > 0 && (r.result as usize) < MAX_ITEMLIST {
            env.item_name(i32::from(r.result))
        } else {
            "?".to_owned()
        };
        if r.msg == 0 {
            env.case_fail(
                &key,
                format!(
                    "NPC {} ({},{}): a receita ({desc}) não tem tipo de mensagem; o painel manda o tipo 0",
                    r.head, r.x, r.y
                ),
            );
            continue;
        }
        if r.result <= 0 || (r.result as usize) >= MAX_ITEMLIST {
            env.case_fail(
                &key,
                format!(
                    "NPC {} ({},{}), {desc}: sem resultado ({}), o painel não mostra a receita",
                    r.head, r.x, r.y, r.result
                ),
            );
            continue;
        }
        let sub = submenu(r);
        if sub != 0 {
            let has = recipes.iter().any(|o| o.head == sub && o.x == 0 && o.y == 0);
            env.case_check(&key, has, || {
                format!(
                    "NPC {} ({},{}): o submenu abre as receitas da cabeça {sub}, e não há nenhuma",
                    r.head, r.x, r.y
                )
            });
            if has {
                ok += 1;
            }
            continue;
        }
        if slots.is_empty() || slots.len() > MAX_COMBINE {
            env.case_fail(
                &key,
                format!(
                    "NPC {} ({},{}), {result} ({desc}): o painel junta {} itens, e são {MAX_COMBINE} vagas",
                    r.head,
                    r.x,
                    r.y,
                    slots.len()
                ),
            );
            continue;
        }

        let mut got = -1;
        let mut tries = 0usize;
        let mut text = String::new();
        let mut who = "";
        for prof in PROFILES {
            let p = login_profile(env, prof)?;
            let snap = env.world.mobs[p.id].mob.clone();
            let extra = env.world.mobs[p.id].extra;
            got = search(
                env, p.id, r, &slots, &pool, &groups, &snap, &extra, &mut tries, &mut text,
            );
            if env.online(p.id) {
                env.logout(&p)?;
            }
            who = prof.name;
            if matches!(got, 1 | 2 | -1) {
                break;
            }
        }
        if got == 1 || got == 2 {
            ok += 1;
            env.note(format!(
                "{key}: NPC {} ({},{}) {} -> {result}: sai ({who}, {tries} tentativas)",
                r.head,
                r.x,
                r.y,
                handler_name(r.msg)
            ));
        } else if got == -1 {
            env.case_fail(
                &key,
                format!(
                    "NPC {} ({},{}), {result} ({desc}): o servidor não responde ao tipo 0x{:x} ({})",
                    r.head,
                    r.x,
                    r.y,
                    r.msg,
                    handler_name(r.msg)
                ),
            );
        } else {
            env.case_fail(
                &key,
                format!(
                    "NPC {} ({},{}), {result} ({desc}): o {} recusa todas as {tries} combinações ({text})",
                    r.head,
                    r.x,
                    r.y,
                    handler_name(r.msg)
                ),
            );
        }
    }
    env.note(format!("{ok} de {} receitas saem", recipes.len()));
    Ok(())
}
