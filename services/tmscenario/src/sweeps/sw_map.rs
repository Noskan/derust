//! Game-data sweep: map walkability for all portals, NPC generators, and cities (`tests/scenario/sw_map.cpp`).

use std::collections::BTreeSet;

use tmsrv_core::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use tmsrv_core::tables::{MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_LEVEL, MAX_SEGMENT};
use tmsrv_core::world::teleport::{TeleportContext, get_teleport_position};

use crate::harness::{CharSpec, ScenarioEnv, clean_ident, distance, make_item};
use crate::packet::{OP_REQ_TELEPORT, latin1_cstr};

const CITIES: [&str; MAX_GUILDZONE] = ["Armia", "Azran", "Erion", "Nippleheim", "Noatum"];

fn walkable(env: &ScenarioEnv, x: i32, y: i32) -> bool {
    x >= 0
        && y >= 0
        && x < MAX_GRIDX as i32
        && y < MAX_GRIDY as i32
        && env.world.heights.get(x, y).is_some_and(|h| h != 127)
}

fn walkable_in(env: &ScenarioEnv, x1: i32, y1: i32, x2: i32, y2: i32) -> (i32, i32) {
    let mut n = 0;
    let mut total = 0;
    for y in y1..=y2 {
        for x in x1..=x2 {
            total += 1;
            if walkable(env, x, y) {
                n += 1;
            }
        }
    }
    (n, total)
}

fn probe_portal(env: &mut ScenarioEnv, conn: usize, x: i32, y: i32) -> (i32, i32) {
    let ctx = TeleportContext {
        rvr_state: env.world.world_state.rvr_state,
        clan: env.world.mobs[conn].mob.clan as u8,
        equip13_index: env.world.mobs[conn].mob.equip[13].index,
        kefra_live: env.world.session.kefra_live,
        kefra_ticket: env.world.mobs[conn].extra.kefra_ticket as i16,
    };
    let out = get_teleport_position(x, y, ctx, &mut env.world.rng);
    (out.x, out.y)
}

pub fn run(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec {
        level: MAX_LEVEL + 1,
        coin: 2_000_000_000,
        empty_carry: true,
        equip: vec![(13, make_item(3916, 0, 0, 0, 0, 0, 0))],
        edit: Some(Box::new(|_, extra| {
            extra.kefra_ticket = 30_000;
        })),
        ..CharSpec::default()
    })?;

    let saved_kefra = env.world.session.kefra_live;
    env.world.session.kefra_live = 1;
    env.world.sec_timer.kefra_live = 1;
    env.world.world_quest.kefra_live = 1;

    let mut sources = Vec::new();
    for y in (0..MAX_GRIDY as i32).step_by(4) {
        for x in (0..MAX_GRIDX as i32).step_by(4) {
            let (tx, ty) = probe_portal(env, p.id, x, y);
            if tx != x || ty != y {
                sources.push((x, y));
            }
        }
    }

    for &(sx, sy) in &sources {
        let key = format!("tp.{sx},{sy}");
        env.case_ran();
        let mut dests = BTreeSet::new();
        for _ in 0..64 {
            dests.insert(probe_portal(env, p.id, sx, sy));
        }
        for &(dx, dy) in &dests {
            let (mut fx, mut fy) = (dx, dy);
            let empty = env
                .world
                .mob_grid
                .find_empty(p.id as u16, &mut fx, &mut fy, &env.world.heights);
            let h = env.world.heights.get(dx, dy).map_or(-1, i32::from);
            env.case_check(&key, empty, || {
                format!("o portal em {sx},{sy} leva a {dx},{dy} (altura {h}), sem casa livre e andável a até 4 casas")
            });
        }

        let mut on_portal = false;
        'find_tile: for cy in sy..sy + 4 {
            for cx in sx..sx + 4 {
                if !walkable(env, cx, cy) {
                    continue;
                }
                env.do_teleport(p.id, cx, cy);
                if (env.px(p.id) & !3) == sx && (env.py(p.id) & !3) == sy {
                    on_portal = true;
                    break 'find_tile;
                }
            }
        }
        if !on_portal {
            let (px, py) = (env.px(p.id), env.py(p.id));
            env.case_fail(
                &key,
                format!("o portal em {sx},{sy} não tem casa andável e livre para pisar (o DoTeleport deixou o personagem em {px},{py})"),
            );
            continue;
        }
        env.world.mobs[p.id].mob.coin = 2_000_000_000;
        env.world.mobs[p.id].extra.kefra_ticket = 30_000;
        env.clear_inbox(p.id);
        env.send_parm(p.id, OP_REQ_TELEPORT, 0);

        let (px, py) = (env.px(p.id), env.py(p.id));
        let best = dests
            .iter()
            .map(|&(dx, dy)| distance(px, py, dx, dy))
            .min()
            .unwrap_or(i32::MAX);
        let first = dests.iter().next().copied().unwrap_or((0, 0));
        env.case_check(&key, best <= 4, || {
            format!(
                "o _MSG_ReqTeleport no portal {sx},{sy} deixou o personagem em {px},{py}, longe do destino ({},{})",
                first.0, first.1
            )
        });
    }

    env.world.session.kefra_live = saved_kefra;
    env.world.sec_timer.kefra_live = saved_kefra;
    env.world.world_quest.kefra_live = saved_kefra;
    env.note(format!("{} portais", sources.len()));

    // NPC generators: spawn point and route segments.
    let mut segments = 0usize;
    let mut partial = 0usize;
    let gen_count = env.world.npc_gen_runtime.len();
    for g in 0..gen_count {
        let name = latin1_cstr(&env.world.npc_gen_runtime[g].leader.mob_name);
        if name.is_empty() {
            continue;
        }
        let seg_x = env.world.npc_gen_runtime[g].entry.segment_list_x;
        let seg_y = env.world.npc_gen_runtime[g].entry.segment_list_y;
        let seg_r = env.world.npc_gen_runtime[g].entry.segment_range;
        let clean = clean_ident(&name, true);
        for s in 0..MAX_SEGMENT {
            let x = seg_x[s];
            let y = seg_y[s];
            let r = seg_r[s].max(0);
            if x == 0 {
                continue;
            }
            let key = format!("{clean}.{g}.s{s}");
            env.case_ran();
            segments += 1;
            let (n, total) = walkable_in(env, x - r, y - r, x, y);
            if n > 0 && n < total {
                partial += 1;
            }
            let what = if s == 0 { "nascimento" } else { "ponto da rota" };
            env.case_check(&key, n > 0, || {
                format!(
                    "{name} (gerador {g}), {what} {s} em {x},{y} (alcance {r}): nenhuma casa andável na área {},{}-{x},{y}",
                    x - r,
                    y - r
                )
            });
        }
    }
    env.note(format!(
        "{segments} pontos de geradores, {partial} com parte da área fora do andável"
    ));

    // Cities.
    for (i, z) in DEFAULT_GUILD_ZONES.iter().enumerate() {
        let cname = CITIES[i];
        let city = format!("cidade.{cname}");
        env.case_ran();
        let guild_ok = walkable(env, z.guild_start_x, z.guild_start_y);
        env.case_check(&format!("{city}.guilda"), guild_ok, || {
            format!(
                "{cname}: o retorno da guilda dona ({},{}) não é andável",
                z.guild_start_x, z.guild_start_y
            )
        });
        let (n, total) = walkable_in(env, z.start_x, z.start_y, z.start_x + 14, z.start_y + 14);
        env.note(format!(
            "{cname}: retorno da cidade em {},{}, {n} de {total} casas andáveis",
            z.start_x, z.start_y
        ));
        env.case_ran();
        env.case_check(&format!("{city}.retorno"), n * 2 >= total, || {
            format!(
                "{cname}: o retorno da cidade ({},{} + 15x15) tem só {n} de {total} casas andáveis",
                z.start_x, z.start_y
            )
        });
        env.case_ran();
        let h_ok = walkable(env, z.hx, z.hy);
        let g_ok = walkable(env, z.gx, z.gy);
        env.case_check(&format!("{city}.guerra"), h_ok && g_ok, || {
            format!(
                "{cname}: entradas da guerra {},{} (dona) e {},{} (desafiante): {} e {}",
                z.hx,
                z.hy,
                z.gx,
                z.gy,
                if h_ok { "andável" } else { "não andável" },
                if g_ok { "andável" } else { "não andável" }
            )
        });
    }

    env.logout(&p)?;
    Ok(())
}
