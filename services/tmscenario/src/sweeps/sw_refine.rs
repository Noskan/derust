//! Game-data sweep: PO, PL, and Âmago refinement rates vs `SancRate.txt` (`tests/scenario/sw_combine.cpp::refine`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::{get_item_ability, get_static_item_ability};
use tmsrv_core::items::sanc::{get_item_sanc, set_item_sanc};
use tmsrv_core::tables::effects::{EF_ITEMLEVEL, EF_MOBTYPE, EF_NOSANC, EF_SANC};
use tmsrv_core::tables::{MAX_ITEMLIST, MAX_LEVEL};

use crate::harness::{CharSpec, ScenarioEnv, make_item};

const TRIES: usize = 10_000;
const ITEM_PLACE_EQUIP: i32 = 0;

const DEFAULT_RATES: [[i32; 12]; 3] = [
    [100, 100, 100, 85, 70, 40, 10, 0, 0, 0, 0, 0],
    [100, 100, 100, 100, 100, 80, 70, 70, 50, 60, 0, 0],
    [100, 80, 60, 40, 20, 10, 10, 10, 5, 5, 5, 5],
];
const STONE_NAMES: [&str; 3] = ["PO", "PL", "AMAGO"];

fn read_sanc_rate(tree: &Path) -> Result<[BTreeMap<usize, i32>; 3], String> {
    let path = tree.join("Common").join("Settings").join("SancRate.txt");
    let raw = fs::read(&path).map_err(|_| format!("sem o SancRate.txt do mundo ({})", path.display()))?;
    let mut table: [BTreeMap<usize, i32>; 3] = Default::default();
    for line in raw.split(|&b| b == b'\n') {
        let mut parts = line.split(|&b| b.is_ascii_whitespace()).filter(|tok| !tok.is_empty());
        let (Some(name), Some(idx_b), Some(rate_b)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Ok(idx) = std::str::from_utf8(idx_b).unwrap_or("").parse::<usize>() else {
            continue;
        };
        let Ok(rate) = std::str::from_utf8(rate_b).unwrap_or("").parse::<i32>() else {
            continue;
        };
        let ascii: String = name
            .iter()
            .filter(|&&b| b < 0x80)
            .map(|&b| (b as char).to_ascii_uppercase())
            .collect();
        let stone = match ascii.as_str() {
            "PO" => Some(0),
            "PL" => Some(1),
            "MAGO" | "AMAGO" => Some(2),
            _ => None,
        };
        if let Some(s) = stone
            && idx < 12
        {
            table[s].insert(idx, rate);
        }
    }
    Ok(table)
}

fn table_rate(rates: &[BTreeMap<usize, i32>; 3], stone: usize, idx: usize) -> i32 {
    rates[stone].get(&idx).copied().unwrap_or(DEFAULT_RATES[stone][idx])
}

fn within_tolerance(hits: usize, p: f64) -> bool {
    let tries = TRIES as f64;
    let want = tries * p;
    let sd = (tries * p * (1.0 - p)).sqrt();
    ((hits as f64) - want).abs() <= 4.5 * sd + tries * 0.005
}

fn plain_weapon(env: &ScenarioEnv) -> Option<i16> {
    for i in 1..MAX_ITEMLIST {
        let Some(d) = env.world.item_list.get(i as i32) else {
            continue;
        };
        if d.name[0] == 0 || d.pos != 64 || d.req_lvl > 100 {
            continue;
        }
        let it = Item {
            index: i as i16,
            ..Item::empty()
        };
        if get_item_ability(&it, EF_ITEMLEVEL, &env.world.item_list) != 0
            || get_static_item_ability(&it, EF_NOSANC, &env.world.item_list) != 0
            || get_item_ability(&it, EF_MOBTYPE, &env.world.item_list) != 0
        {
            continue;
        }
        return Some(i as i16);
    }
    None
}

fn refine_stone(env: &mut ScenarioEnv, rates: &[BTreeMap<usize, i32>; 3], pid: usize, stone: usize, arma: i16) {
    let stone_item: i16 = if stone == 0 { 412 } else { 413 };
    let stone_name = env.item_name(i32::from(stone_item));
    for sanc in 0..=8usize {
        let key = format!("{}.+{sanc}", STONE_NAMES[stone]);
        env.case_ran();
        let rate = table_rate(rates, stone, sanc + 1);
        let want = if rate <= 0 {
            0.0
        } else {
            f64::from((rate + 1).min(100)) / 100.0
        };
        let mut hits = 0usize;
        let mut kept = 0usize;
        let mut last = String::new();
        for t in 0..TRIES {
            let mut dest = make_item(arma, EF_SANC, 0, 0, 0, 0, 0);
            set_item_sanc(&mut dest, sanc as i32, 0);
            env.world.mobs[pid].mob.equip[6] = dest;
            env.world.mobs[pid].mob.carry[0] = make_item(stone_item, 0, 0, 0, 0, 0, 0);
            env.clear_inbox(pid);
            env.use_item(pid, 0, ITEM_PLACE_EQUIP, 6, 0, 0);
            if get_item_sanc(&env.world.mobs[pid].mob.equip[6]) > sanc as i32 {
                hits += 1;
            }
            if env.world.mobs[pid].mob.carry[0].index == stone_item {
                kept += 1;
            }
            if t == 0
                && let Some(txt) = env.texts(pid).pop()
            {
                last = txt;
            }
        }
        env.note(format!(
            "{key}: {hits} de {TRIES} (a tabela dá {rate}%, chance {:.0}%), pedra devolvida {kept} vezes; {last}",
            want * 100.0
        ));
        if want == 0.0 {
            env.case_check(&key, kept == TRIES, || {
                format!(
                    "{stone_name} em +{sanc}: a taxa é 0 e a pedra foi gasta {} vezes em {TRIES} ({last})",
                    TRIES - kept
                )
            });
        } else {
            env.case_check(&key, within_tolerance(hits, want), || {
                format!(
                    "{stone_name} em +{sanc}: {hits} de {TRIES} ({:.2}%); a tabela dá {rate}%, chance de {:.0}%",
                    100.0 * (hits as f64) / (TRIES as f64),
                    want * 100.0
                )
            });
        }
    }
}

fn refine_amago(env: &mut ScenarioEnv, rates: &[BTreeMap<usize, i32>; 3], pid: usize) {
    const MOUNT: i16 = 2360;
    const AMAGO: i16 = 2390;
    let amago_name = env.item_name(i32::from(AMAGO));
    let hp_bytes = 20_000i16.to_le_bytes();
    for idx in 0..12usize {
        let level = (idx * 10) as u8;
        let key = format!("AMAGO.L{level}");
        env.case_ran();
        let rate = table_rate(rates, 2, idx);
        let want = if rate <= 0 {
            0.0
        } else {
            f64::from((rate + 1).min(101)) / 101.0
        };
        let mut hits = 0usize;
        for _ in 0..TRIES {
            let m = make_item(MOUNT, hp_bytes[0], hp_bytes[1], level, 1, 100, 0);
            env.world.mobs[pid].mob.equip[14] = m;
            env.world.mobs[pid].mob.carry[0] = make_item(AMAGO, 0, 0, 0, 0, 0, 0);
            env.clear_inbox(pid);
            env.use_item(pid, 0, ITEM_PLACE_EQUIP, 14, 0, 0);
            let eq = env.world.mobs[pid].mob.equip[14];
            if eq.index == MOUNT && eq.effects[1].effect > level {
                hits += 1;
            }
        }
        env.note(format!(
            "{key}: {hits} de {TRIES} (a tabela dá {rate}%, chance {:.1}%)",
            want * 100.0
        ));
        env.case_check(&key, within_tolerance(hits, want), || {
            format!(
                "{amago_name} na montaria nível {level}: {hits} de {TRIES} ({:.2}%); a tabela dá {rate}%, chance de {:.1}%",
                100.0 * (hits as f64) / (TRIES as f64),
                want * 100.0
            )
        });
    }
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    let rates = read_sanc_rate(&env.tree)?;
    let arma = plain_weapon(env).ok_or_else(|| "nenhuma arma simples no ItemList para refinar".to_owned())?;
    let arma_name = env.item_name(i32::from(arma));
    env.note(format!("arma: {arma} {arma_name}"));

    let p = env.login(CharSpec {
        level: MAX_LEVEL + 1,
        empty_carry: true,
        ..CharSpec::default()
    })?;
    refine_stone(env, &rates, p.id, 0, arma);
    refine_stone(env, &rates, p.id, 1, arma);
    refine_amago(env, &rates, p.id);
    env.logout(&p)?;
    Ok(())
}
