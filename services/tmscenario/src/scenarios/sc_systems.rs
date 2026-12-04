//! World simulation timer scenarios: mob respawn, aggressive AI, city war, castle war (`sc_systems.cpp`).

use tmsrv_core::tables::{MAX_MOB, MAX_USER, MOB_EMPTY, MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE};

use crate::harness::{CharSpec, ScenarioEnv};
use crate::packet::latin1_cstr;
use crate::scenarios::{
    DN_CASTLE_CLOSED, DN_CASTLE_OPENED, DN_CASTLE_WILL_BE_CLOSED, DN_CASTLE_WILL_BE_OPEN, NN_GUILD_BATTLE_NOTICE1,
};

const MONDAY_UTC: i64 = 1_796_032_800 - 10 * 3_600; // 2026-11-30 00:00 UTC
const DAY_SECS: i64 = 86_400;

fn next_weekday(wday: i32, hour: i32, min: i32) -> i64 {
    let ahead = i64::from((wday - 1 + 7) % 7);
    MONDAY_UTC + ahead * DAY_SECS + i64::from(hour) * 3_600 + i64::from(min) * 60
}

pub fn systems_mob_respawn(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let porco = env
        .find_mob("Porco", env.px(p.id), env.py(p.id), 40)
        .ok_or_else(|| "nenhum Porco perto".to_owned())?;
    let gen_idx = env.world.mobs[porco].generate_index;
    let count_alive = |e: &ScenarioEnv| -> usize {
        e.world
            .mobs
            .iter()
            .take(MAX_MOB)
            .skip(MAX_USER)
            .filter(|m| m.mode != MOB_EMPTY && m.generate_index == gen_idx && m.mob.current_score.hp > 0)
            .count()
    };
    let before = count_alive(env);
    env.kill(p.id, porco, 60)
        .ok_or_else(|| "o Porco não morreu".to_owned())?;
    env.check_eq(count_alive(env), before - 1, "alive after kill");

    let mut waited_ms = 0u64;
    let back = env.step_until(20 * 60 * 1_000, |e| count_alive(e) >= before);
    if back {
        waited_ms = env.now_ms;
    }
    env.check(back, || {
        format!("o grupo {gen_idx} (Porco) não voltou a {before} em 20 minutos")
    });
    env.note(format!(
        "o grupo {gen_idx} voltou a {before} Porco(s) em {} s",
        waited_ms / 1_000
    ));
    Ok(())
}

pub fn systems_aggressive_mob_attacks(env: &mut ScenarioEnv) -> Result<(), String> {
    let lich = env
        .world
        .mobs
        .iter()
        .enumerate()
        .take(MAX_MOB)
        .skip(MAX_USER)
        .find(|(_, m)| m.mode != MOB_EMPTY && latin1_cstr(&m.mob.mob_name) == "Lich Batama")
        .map(|(i, _)| i)
        .ok_or_else(|| "sem o Lich Batama no mundo".to_owned())?;

    let p = env.login(CharSpec {
        level: 350,
        ..CharSpec::default()
    })?;
    let max_hp = env.world.mobs[p.id].mob.current_score.max_hp;
    env.world.mobs[p.id].mob.current_score.hp = max_hp;
    let (lx, ly) = (env.world.mobs[lich].target_x, env.world.mobs[lich].target_y);
    env.teleport(p.id, lx + 1, ly)?;
    env.clear_inbox(p.id);
    let hit = env.step_until(10_000, |e| e.world.mobs[p.id].mob.current_score.hp < max_hp);
    let cur_hp = env.world.mobs[p.id].mob.current_score.hp;
    env.check(hit, || format!("o Lich não atacou em 10 s (hp {cur_hp})"));
    let saw_atk = env.got_packet(p.id, MSG_ATTACK_ONE_OPCODE, |a| usize::from(a.rd_u16(42)) == lich)
        || env.got_packet(p.id, MSG_ATTACK_OPCODE, |a| usize::from(a.rd_u16(6)) == lich);
    env.check(saw_atk, || "sem pacote de ataque do Lich".to_owned());
    Ok(())
}

pub fn systems_city_war_schedule(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    env.world.world_state.force_week_mode = -1;
    env.world.world_state.week_mode = 0;
    let g_day = env.world.world_state.guild_day;
    let g_hour = env.world.world_state.guild_hour;
    let start = next_weekday(g_day, g_hour, 0);

    env.set_wall_clock(start);
    env.step(12_000);
    env.check_eq(env.world.world_state.week_mode, 1, "week_mode=1");
    env.check(env.saw_message(p.id, NN_GUILD_BATTLE_NOTICE1), || {
        "esperado _NN_Guild_Battle_Notice1".to_owned()
    });

    env.set_wall_clock(start + 3 * 60);
    env.step(12_000);
    env.check_eq(env.world.world_state.week_mode, 2, "week_mode=2");

    env.set_wall_clock(start + 6 * 60);
    env.step(12_000);
    env.check_eq(env.world.world_state.week_mode, 3, "week_mode=3");
    env.note(format!("guerra de cidades: dia {g_day} às {g_hour}h"));
    Ok(())
}

pub fn systems_castle_war(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let mut sunday = next_weekday(0, 21, 1);
    let srv_idx = i64::from(env.world.world_state.server_index);
    if ((sunday / DAY_SECS - 3) / 7) % 2 != srv_idx % 2 {
        sunday += 7 * DAY_SECS;
    }
    env.set_wall_clock(sunday);
    env.step(24_000);
    if env.world.world_state.castle_server != 1 {
        return Err(format!(
            "não é o domingo do castelo (CastleServer {})",
            env.world.world_state.castle_server
        ));
    }
    env.check_eq(env.world.world_state.castle_state, 1, "castle_state=1");
    env.check(env.saw_message(p.id, DN_CASTLE_WILL_BE_OPEN), || {
        "esperado _DN_Castle_will_be_open".to_owned()
    });

    env.set_wall_clock(sunday + 5 * 60);
    env.step(12_000);
    env.check_eq(env.world.world_state.castle_state, 2, "castle_state=2");
    env.check(env.saw_message(p.id, DN_CASTLE_OPENED), || {
        "esperado _DN_Castle_opened".to_owned()
    });
    for t in 0..3 {
        env.check_eq(env.world.world_state.live_tower[t], 1, "live_tower[t]=1");
    }

    env.set_wall_clock(sunday + 50 * 60);
    env.step(12_000);
    env.check_eq(env.world.world_state.castle_state, 3, "castle_state=3");
    env.check(env.saw_message(p.id, DN_CASTLE_WILL_BE_CLOSED), || {
        "esperado _DN_Castle_will_be_closed".to_owned()
    });

    env.set_wall_clock(sunday + 55 * 60);
    env.step(12_000);
    env.check_eq(env.world.world_state.castle_state, 0, "castle_state=0");
    env.check(env.saw_message(p.id, DN_CASTLE_CLOSED), || {
        "esperado _DN_Castle_closed".to_owned()
    });
    Ok(())
}
