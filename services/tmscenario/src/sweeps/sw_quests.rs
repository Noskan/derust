//! Game-data sweep: all quest NPCs and unreachable quest handlers (`tests/scenario/sw_quests.cpp`).

use std::collections::{BTreeMap, BTreeSet};

use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL};
use tmsrv_core::tables::{MAX_MOB, MAX_USER, MOB_EMPTY};

use crate::harness::{CharSpec, Click, PlayerRef, ScenarioEnv, clean_ident, mob_key};
use crate::packet::{OP_MESSAGE_CHAT, OP_MESSAGE_PANEL, latin1_cstr};

const LEVELS: [i16; 19] = [
    0, 10, 39, 60, 99, 114, 120, 149, 160, 199, 220, 254, 260, 299, 330, 355, 369, 380, 399,
];
const CLASSES: [i16; 4] = [
    CLASS_MASTER_MORTAL,
    CLASS_MASTER_ARCH,
    CLASS_MASTER_CELESTIAL,
    CLASS_MASTER_SCELESTIAL,
];
const LIMIT_MSG_IDS: [i32; 4] = [298, 340, 180, 97]; // Level_limit, Level_Limit2, Need_Level, Too_High_Level
const NN_NO_HAVE_QUEST: i32 = 384;

#[derive(Default)]
struct Outcome {
    clicks: i32,
    answered: i32,
    beyond_limit: i32,
    no_quest: i32,
    signature: BTreeSet<String>,
}

fn is_limit_text(env: &ScenarioEnv, text: &str) -> bool {
    LIMIT_MSG_IDS
        .iter()
        .any(|&idx| env.world.lang.get_raw(idx).is_some_and(|raw| latin1_cstr(raw) == text))
}

fn click_quest(
    env: &mut ScenarioEnv,
    p: &mut PlayerRef,
    npc: usize,
    level: i16,
    cls: i16,
    confirm: i32,
    out: &mut Outcome,
) -> Result<(), String> {
    let x0 = env.px(p.id);
    let y0 = env.py(p.id);
    let saved_mob = env.world.mobs[p.id].mob.clone();
    let saved_extra = env.world.mobs[p.id].extra;

    env.world.mobs[p.id].mob.base_score.level = level;
    env.world.mobs[p.id].mob.current_score.level = level;
    env.world.mobs[p.id].extra.class_master = cls;
    env.clear_inbox(p.id);
    env.click_npc(p.id, npc, confirm);
    out.clicks += 1;

    let no_quest = env
        .world
        .lang
        .get_raw(NN_NO_HAVE_QUEST)
        .map(latin1_cstr)
        .unwrap_or_default();
    let mut answered = false;
    let mut beyond = false;

    for pk in env.inbox(p.id).to_vec() {
        if pk.opcode() == OP_MESSAGE_PANEL && pk.cstr_latin1(12, 96) == no_quest {
            out.no_quest += 1;
            continue;
        }
        answered = true;
        if pk.opcode() != OP_MESSAGE_PANEL && pk.opcode() != OP_MESSAGE_CHAT {
            beyond = true;
            out.signature.insert(format!("tipo {}", pk.opcode()));
        }
    }
    for t in env.texts(p.id) {
        if !is_limit_text(env, &t) && t != no_quest {
            beyond = true;
            out.signature.insert(t);
        }
    }
    if env.online(p.id) && (env.px(p.id) != x0 || env.py(p.id) != y0) {
        beyond = true;
        out.signature.insert(format!(
            "teleporte {},{}",
            (env.px(p.id) + 8) / 16,
            (env.py(p.id) + 8) / 16
        ));
    }
    if answered {
        out.answered += 1;
    }
    if beyond {
        out.beyond_limit += 1;
    }

    if !env.online(p.id) || !env.in_play(p.id) {
        env.note(format!(
            "{}: o clique (nível {level}, classe {cls}, Parm2 {confirm}) tirou o personagem do jogo",
            mob_key(env, npc)
        ));
        if env.online(p.id) {
            env.logout(p)?;
        }
        *p = env.login(CharSpec {
            empty_carry: true,
            ..CharSpec::default()
        })?;
        return Ok(());
    }

    env.world.mobs[p.id].mob = saved_mob;
    env.world.mobs[p.id].extra = saved_extra;
    Ok(())
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut p = env.login(CharSpec {
        empty_carry: true,
        ..CharSpec::default()
    })?;

    let mut by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut quests = 0usize;
    let mut others = 0usize;

    for npc in MAX_USER..MAX_MOB {
        if env.world.mobs[npc].mode == MOB_EMPTY
            || env.world.mobs[npc].mob.merchant == 0
            || env.world.mobs[npc].generate_index < 0
        {
            continue;
        }
        let click = env.client_click(npc);
        if matches!(
            click,
            Click::Shop | Click::Cargo | Click::SkillMaster | Click::Panel | Click::Challenge
        ) {
            continue;
        }

        let key = mob_key(env, npc);
        let npc_name = latin1_cstr(&env.world.mobs[npc].mob.mob_name);
        let nx = env.world.mobs[npc].target_x;
        let ny = env.world.mobs[npc].target_y;
        let merchant = env.world.mobs[npc].mob.merchant;
        env.case_ran();

        if !env.try_teleport(p.id, nx + 1, ny + 1) {
            env.case_fail(
                &key,
                format!("{npc_name} em {nx},{ny}: sem casa livre em volta para chegar"),
            );
            continue;
        }
        let (px, py) = (env.px(p.id), env.py(p.id));
        let (typ, head) = env.visible_npc(npc);
        let mut out = Outcome::default();

        'probe: for &cls in &CLASSES {
            for &level in &LEVELS {
                for confirm in [0, 1] {
                    if env.world.mobs[npc].mode == MOB_EMPTY {
                        break 'probe;
                    }
                    click_quest(env, &mut p, npc, level, cls, confirm, &mut out)?;
                    if env.px(p.id) != px || env.py(p.id) != py {
                        let _ = env.try_teleport(p.id, px, py);
                    }
                }
            }
        }

        if click == Click::None {
            others += 1;
            env.case_check(&format!("{key}/inalcancavel"), out.answered == 0, || {
                format!(
                    "{npc_name} (Merchant {merchant}, tipo {typ} no cliente, cabeça {head}) responde ao _MSG_Quest, mas o cliente não o manda para esse tipo"
                )
            });
            continue;
        }

        quests += 1;
        if out.answered == 0 && out.no_quest > 0 {
            env.case_fail(
                &key,
                format!(
                    "{npc_name} (Merchant {merchant}, tipo {typ}) em {nx},{ny} não tem quest no servidor: só responde que não há quest em progresso"
                ),
            );
            continue;
        }
        if out.answered == 0 {
            env.case_fail(
                &key,
                format!(
                    "{npc_name} (Merchant {merchant}, tipo {typ}) em {nx},{ny} não responde ao _MSG_Quest em nenhum nível ou classe"
                ),
            );
            continue;
        }
        env.case_check(&key, out.beyond_limit > 0, || {
            format!(
                "{npc_name} (Merchant {merchant}) só recusa por nível ou classe, em todos os {} cliques",
                out.clicks
            )
        });

        let clean = clean_ident(&npc_name, true);
        let sig_str: String = out
            .signature
            .iter()
            .map(|t| format!(" | {}", t.chars().take(60).collect::<String>()))
            .collect();
        env.note(format!(
            "{key}: Merchant {merchant} tipo {typ}, {} de {} cliques respondidos, {} além da recusa:{sig_str}",
            out.answered, out.clicks, out.beyond_limit
        ));
        by_name.entry(clean).or_default().extend(out.signature);
    }

    let mut by_sig: BTreeMap<BTreeSet<String>, Vec<String>> = BTreeMap::new();
    for (name, sig) in by_name {
        if !sig.is_empty() {
            by_sig.entry(sig).or_default().push(name);
        }
    }
    for (sig, names) in by_sig {
        if names.len() < 2 {
            continue;
        }
        let id = names.join("~");
        let joined = names.join(", ");
        let sample: String = sig
            .iter()
            .next()
            .map(|s| s.chars().take(80).collect())
            .unwrap_or_default();
        env.case_ran();
        env.case_fail(
            &id,
            format!("{joined} dão a mesma resposta ({sample}): um roda a quest do outro"),
        );
    }

    if quests == 0 {
        return Err("nenhum NPC de quest no mundo".to_owned());
    }
    env.note(format!("{quests} NPCs de quest, {others} outros NPCs conferidos"));
    Ok(())
}
