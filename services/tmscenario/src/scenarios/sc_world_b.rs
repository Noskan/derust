//! World scenarios part B: Castle Zakum room, ChangeCity, NoViewMob, Ranking, King Sapphire, EmptyGrid, Action redirect (`sc_world.cpp`).

use tmsrv_core::packets::quest_wire::MSG_DB_UPDATE_SAPPHIRE_OPCODE;
use tmsrv_core::packets::world_wire::{MSG_CHANGE_CITY_OPCODE, MSG_NO_VIEW_MOB_OPCODE, MSG_REQ_RANKING_OPCODE};
use tmsrv_core::tables::client_message_tables::MSG_ACTION3_OPCODE;
use tmsrv_core::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_MOB, MAX_ROUTE, MAX_USER, MH, MOB_EMPTY, MSG_ACTION_OPCODE, MSG_CREATE_MOB_OPCODE,
    MSG_REMOVE_MOB_OPCODE, VIEWGRIDX, VIEWGRIDY,
};
use tmsrv_core::world::get_village;

use crate::harness::{CharSpec, ScenarioEnv, make_item};
use crate::packet::latin1_cstr;
use crate::packet_sc::encode_action_route;
use crate::scenarios::{DN_NEED_D_SAPPHIRE, NN_DENY_WHISPER};

pub fn world_castle_zakum_room_blocks_move(env: &mut ScenarioEnv) -> Result<(), String> {
    env.world.rejects.reset();
    let p = env.login(CharSpec::default())?;
    env.teleport(p.id, 2280, 1236)?;
    let (x, y) = (env.px(p.id), env.py(p.id));
    env.clear_inbox(p.id);
    let entered = env.walk(p.id, x, 1229);
    env.check(!entered, || "não deveria entrar na sala do Zakum".to_owned());
    let (nx, ny) = (env.px(p.id), env.py(p.id));
    env.check(nx == x && ny == y, || {
        format!("o jogador foi para {nx},{ny} (estava em {x},{y})")
    });
    env.check(
        env.got_packet(p.id, MSG_ACTION_OPCODE, |a| {
            a.rd_i32(16) == 1 && i32::from(a.rd_i16(48)) == x && i32::from(a.rd_i16(50)) == y
        }),
        || "esperado _MSG_Action Effect=1 na posição original".to_owned(),
    );
    env.check_eq(
        env.world.rejects.count("Action", Some("castelo_zakum")),
        1,
        "castelo_zakum reject",
    );
    let walked_outside = env.walk(p.id, x + 4, y + 2);
    env.check(walked_outside, || "fora da sala deveria andar".to_owned());
    Ok(())
}

pub fn world_change_city(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let before = env.world.mobs[p.id].mob.merchant;
    env.send_parm(p.id, MSG_CHANGE_CITY_OPCODE, 0);
    env.check_eq(env.world.mobs[p.id].mob.merchant, before, "outside village unchanged");

    env.teleport(p.id, 2460, 1990)?;
    env.check_eq(get_village(env.px(p.id), env.py(p.id)), 2, "in Erion");
    env.send_parm(p.id, MSG_CHANGE_CITY_OPCODE, 0);
    env.check_eq(env.world.mobs[p.id].mob.merchant >> 6, 2, "city bits=2");
    env.check_eq(
        env.world.mobs[p.id].mob.merchant & 0x3F,
        before & 0x3F,
        "low bits preserved",
    );
    Ok(())
}

pub fn world_no_view_mob(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let near = env
        .find_mob("Porco", env.px(p.id), env.py(p.id), 15)
        .ok_or_else(|| "nenhum Porco à vista do campo de treino".to_owned())?;
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_NO_VIEW_MOB_OPCODE, near as i32);
    env.check(
        env.got_packet(p.id, MSG_CREATE_MOB_OPCODE, |m| usize::from(m.rd_u16(16)) == near),
        || "não mandou _MSG_CreateMob do Porco próximo".to_owned(),
    );

    let all = env.find_mobs("Porco", env.px(p.id), env.py(p.id), -1);
    let far = all
        .into_iter()
        .find(|&i| {
            (env.world.mobs[i].target_x - env.px(p.id)).abs() > VIEWGRIDX
                || (env.world.mobs[i].target_y - env.py(p.id)).abs() > VIEWGRIDY
        })
        .ok_or_else(|| "nenhum Porco fora da vista".to_owned())?;
    env.clear_inbox(p.id);
    env.send_parm(p.id, MSG_NO_VIEW_MOB_OPCODE, far as i32);
    env.check(env.got_packet(p.id, MSG_REMOVE_MOB_OPCODE, |_| true), || {
        "não mandou _MSG_RemoveMob do Porco distante".to_owned()
    });
    Ok(())
}

pub fn world_ranking_request(env: &mut ScenarioEnv) -> Result<(), String> {
    let a = env.login(CharSpec::default())?;
    let b = env.login(CharSpec::default())?;
    env.clear_inbox(b.id);
    env.send_parm2(a.id, MSG_REQ_RANKING_OPCODE, b.id as i32, 0);
    let req = env
        .last_packet(b.id, MSG_REQ_RANKING_OPCODE, |_| true)
        .cloned()
        .ok_or_else(|| "o pedido de ranking não chegou".to_owned())?;
    env.check_eq(req.rd_i32(12) as usize, a.id, "Parm1 == a.id");
    env.check_eq(
        env.world.session.ext[a.id].ranking_target as usize,
        b.id,
        "ranking_target",
    );

    let c = env.login(CharSpec::default())?;
    env.world.session.ext[c.id].whisper = 1;
    env.clear_inbox(a.id);
    env.send_parm2(a.id, MSG_REQ_RANKING_OPCODE, c.id as i32, 0);
    env.check(env.saw_message(a.id, NN_DENY_WHISPER), || {
        "esperado _NN_Deny_Whisper".to_owned()
    });
    env.check(!env.got_packet(c.id, MSG_REQ_RANKING_OPCODE, |_| true), || {
        "C recusando sussurro não deveria receber pedido".to_owned()
    });
    Ok(())
}

pub fn world_king_mantle_sapphire(env: &mut ScenarioEnv) -> Result<(), String> {
    let king = env
        .world
        .mobs
        .iter()
        .enumerate()
        .take(MAX_MOB)
        .skip(MAX_USER)
        .find(|(_, m)| m.mode != MOB_EMPTY && (m.mob.merchant == 14 || m.mob.merchant == 15) && m.mob.clan != 0)
        .map(|(i, _)| i)
        .ok_or_else(|| "sem o Rei (Merchant 14 ou 15, com reino)".to_owned())?;
    let clan = env.world.mobs[king].mob.clan;
    if env.world.session.sapphire != 8 {
        return Err(format!("a taxa de safiras não é 8 ({})", env.world.session.sapphire));
    }

    let carry = (0..8).map(|i| (10 + i, make_item(697, 0, 0, 0, 0, 0, 0))).collect();
    let p = env.login(CharSpec {
        level: 260,
        carry,
        ..CharSpec::default()
    })?;
    let (kx, ky) = (env.world.mobs[king].target_x, env.world.mobs[king].target_y);
    env.teleport(p.id, kx + 1, ky + 1)?;
    env.clear_inbox(p.id);
    env.click_npc(p.id, king, 0);
    env.check(env.saw_message(p.id, DN_NEED_D_SAPPHIRE), || {
        "esperado _DN_Need_D_Sapphire".to_owned()
    });
    env.check_eq(env.find_carry(p.id, 697), Some(10), "sapphires untouched on confirm=0");

    let before = env.db_requests.len();
    env.clear_inbox(p.id);
    env.click_npc(p.id, king, 1);
    env.check_eq(env.find_carry(p.id, 697), None, "sapphires consumed");
    env.check_eq(
        env.world.mobs[p.id].mob.equip[15].index,
        if clan == 7 { 545 } else { 546 },
        "mantle equipped",
    );
    let update = env.db_requests[before..]
        .iter()
        .find(|r| r.opcode() == MSG_DB_UPDATE_SAPPHIRE_OPCODE)
        .cloned()
        .ok_or_else(|| "o Rei não avisou o DBSrv da taxa de safiras".to_owned())?;
    env.check_eq(update.len(), 16, "MSG_STANDARDPARM size");
    env.check_eq(update.rd_i32(12), i32::from(clan == 7), "sapphire parm");
    let kname = latin1_cstr(&env.world.mobs[king].mob.mob_name);
    env.note(format!("{kname} (reino {clan}) em {kx},{ky}"));
    Ok(())
}

pub fn world_empty_grid_checks_candidate(env: &mut ScenarioEnv) -> Result<(), String> {
    let p = env.login(CharSpec::default())?;
    let walkable = |e: &ScenarioEnv, x: i32, y: i32| e.world.heights.get(x, y).unwrap_or(127) != 127;

    let mut wall = None;
    'w: for y in 2..(MAX_GRIDY as i32 - 2) {
        for x in 2..(MAX_GRIDX as i32 - 2) {
            if !walkable(env, x, y) && walkable(env, x - 1, y - 1) && env.world.mob_grid.get(x - 1, y - 1) == 0 {
                wall = Some((x, y));
                break 'w;
            }
        }
    }
    let (wx, wy) = wall.ok_or_else(|| "nenhuma parede com vizinha andável no mapa".to_owned())?;
    let (mut tx, mut ty) = (wx, wy);
    let ok = env
        .world
        .mob_grid
        .find_empty(p.id as u16, &mut tx, &mut ty, &env.world.heights);
    env.check(ok, || "find_empty em parede falhou".to_owned());
    env.check(walkable(env, tx, ty), || "resultado não andável".to_owned());

    let mut occ = None;
    'o: for y in 2..(MAX_GRIDY as i32 - 2) {
        for x in 2..(MAX_GRIDX as i32 - 2) {
            if walkable(env, x, y)
                && env.world.mob_grid.get(x, y) == 0
                && !walkable(env, x - 1, y - 1)
                && env.world.mob_grid.get(x - 1, y - 1) == 0
            {
                occ = Some((x, y));
                break 'o;
            }
        }
    }
    let (ox, oy) = occ.ok_or_else(|| "nenhuma casa andável com parede em cima à esquerda".to_owned())?;
    env.world.mob_grid.set(ox, oy, (MAX_MOB - 1) as u16);
    tx = ox;
    ty = oy;
    let found = env
        .world
        .mob_grid
        .find_empty(p.id as u16, &mut tx, &mut ty, &env.world.heights);
    env.world.mob_grid.set(ox, oy, 0);
    env.check(found, || "find_empty em ocupada falhou".to_owned());
    env.check(walkable(env, tx, ty), || "resultado em parede".to_owned());
    Ok(())
}

pub fn world_action_occupied_target_redirects(env: &mut ScenarioEnv) -> Result<(), String> {
    let mut center = None;
    'scan: for y in 2080..=2140 {
        for x in 2080..=2140 {
            let ch = i32::from(env.world.heights.get(x, y).unwrap_or(127));
            if ch == 127 {
                continue;
            }
            let mut clear = true;
            'box_chk: for dy in -5..=5 {
                for dx in -5..=5 {
                    let h = i32::from(env.world.heights.get(x + dx, y + dy).unwrap_or(127));
                    if h == 127 || env.world.mob_grid.get(x + dx, y + dy) != 0 || (h - ch).abs() >= MH {
                        clear = false;
                        break 'box_chk;
                    }
                }
            }
            if clear {
                center = Some((x, y));
                break 'scan;
            }
        }
    }
    let (cx, cy) = center.ok_or_else(|| "nenhum bloco aberto 11x11 perto de Armia".to_owned())?;

    let a = env.login(CharSpec::default())?;
    let b = env.login(CharSpec::default())?;
    env.teleport(a.id, cx - 4, cy)?;
    env.teleport(b.id, cx, cy)?;

    let send_move = |e: &mut ScenarioEnv, route: [u8; MAX_ROUTE]| {
        let spd = i32::from(e.world.mobs[a.id].mob.current_score.attack_run & 0xF);
        let pkt = encode_action_route(
            a.id as i16,
            e.sink.tick_ms(),
            e.px(a.id) as i16,
            e.py(a.id) as i16,
            e.px(b.id) as i16,
            e.py(b.id) as i16,
            spd,
            &route,
        );
        e.send_raw(a.id, pkt);
    };

    // 1. Rota vazia
    env.step(1_000);
    env.clear_inbox(a.id);
    send_move(env, [0u8; MAX_ROUTE]);
    let (ax, ay) = (env.px(a.id), env.py(a.id));
    env.check(ax != cx - 4 || ay != cy, || "case 1: A não desviou".to_owned());
    env.check(!(ax == env.px(b.id) && ay == env.py(b.id)), || {
        "case 1: colidiu com B".to_owned()
    });
    env.check_eq(usize::from(env.world.mob_grid.get(ax, ay)), a.id, "case 1 mob_grid[a]");
    env.check_eq(usize::from(env.world.mob_grid.get(cx, cy)), b.id, "case 1 mob_grid[b]");
    env.check_eq(env.world.mob_grid.get(cx - 4, cy), 0, "case 1 old tile cleared");
    env.check(env.world.heights.get(ax, ay) != Some(127), || {
        "case 1 walkable".to_owned()
    });
    env.check(
        env.got_packet(a.id, MSG_ACTION_OPCODE, |p| {
            i32::from(p.rd_i16(48)) == ax && i32::from(p.rd_i16(50)) == ay && p.rd_i32(16) == 0 && p.rd_u8(24) != 0
        }),
        || "case 1: sem _MSG_Action com rota".to_owned(),
    );

    // 2. Rota preenchida
    env.teleport(a.id, cx - 4, cy)?;
    env.step(1_000);
    env.clear_inbox(a.id);
    let mut rx = env.px(b.id);
    let mut ry = env.py(b.id);
    let (_, route) = env
        .world
        .heights
        .compute_route(env.px(a.id), env.py(a.id), &mut rx, &mut ry, 4, MH);
    send_move(env, route);
    let (ax, ay) = (env.px(a.id), env.py(a.id));
    env.check(ax != cx - 4 || ay != cy, || "case 2: A não desviou".to_owned());
    env.check(!(ax == env.px(b.id) && ay == env.py(b.id)), || {
        "case 2: colidiu com B".to_owned()
    });
    env.check_eq(usize::from(env.world.mob_grid.get(ax, ay)), a.id, "case 2 mob_grid[a]");
    env.check(
        env.got_packet(a.id, MSG_ACTION_OPCODE, |p| {
            i32::from(p.rd_i16(48)) == ax && i32::from(p.rd_i16(50)) == ay && p.rd_i32(16) == 0 && p.rd_u8(24) != 0
        }),
        || "case 2: sem _MSG_Action com rota".to_owned(),
    );

    // 3. Alvo cercado sem nenhuma casa livre: devolve _MSG_Action3 na posição atual
    env.teleport(a.id, cx - 4, cy)?;
    let mut filled = Vec::new();
    for y in (cy - 4)..=(cy + 4) {
        for x in (cx - 4)..=(cx + 4) {
            if env.world.mob_grid.get(x, y) == 0 {
                env.world.mob_grid.set(x, y, (MAX_MOB - 1) as u16);
                filled.push((x, y));
            }
        }
    }
    env.step(1_000);
    env.clear_inbox(a.id);
    send_move(env, [0u8; MAX_ROUTE]);
    for (x, y) in filled {
        env.world.mob_grid.set(x, y, 0);
    }
    env.check_eq(env.px(a.id), cx - 4, "case 3 x unchanged");
    env.check_eq(env.py(a.id), cy, "case 3 y unchanged");
    env.check_eq(usize::from(env.world.mob_grid.get(cx - 4, cy)), a.id, "case 3 mob_grid");
    env.check(
        env.got_packet(a.id, MSG_ACTION3_OPCODE, |p| {
            p.rd_i32(16) == 1 && i32::from(p.rd_i16(48)) == cx - 4 && i32::from(p.rd_i16(50)) == cy
        }),
        || "case 3: sem _MSG_Action3".to_owned(),
    );

    // 4. Primeira casa do anel tem degrau de altura: escolhe outra vizinha no anel 1
    env.teleport(a.id, cx - 1, cy)?;
    let cell_idx = ((cy - 1) as usize) * MAX_GRIDX + ((cx - 1) as usize);
    let saved_h = env.world.heights.cells()[cell_idx];
    let base_h = i32::from(env.world.heights.get(cx, cy).unwrap_or(0));
    let step_h = if base_h <= 90 { base_h + 27 } else { base_h - 27 } as i8;
    env.world.heights.cells_mut()[cell_idx] = step_h;
    env.step(1_000);
    env.clear_inbox(a.id);
    send_move(env, [0u8; MAX_ROUTE]);
    env.world.heights.cells_mut()[cell_idx] = saved_h;
    let (ax, ay) = (env.px(a.id), env.py(a.id));
    env.check(ax != cx - 1 || ay != cy, || "case 4: não desviou".to_owned());
    env.check(!(ax == cx && ay == cy), || "case 4: colidiu com B".to_owned());
    env.check(!(ax == cx - 1 && ay == cy - 1), || "case 4: subiu no degrau".to_owned());
    env.check_eq(usize::from(env.world.mob_grid.get(ax, ay)), a.id, "case 4 mob_grid");
    env.check_eq(env.world.mob_grid.get(cx - 1, cy), 0, "case 4 old cleared");
    env.check(
        env.got_packet(a.id, MSG_ACTION_OPCODE, |p| {
            i32::from(p.rd_i16(48)) == ax && i32::from(p.rd_i16(50)) == ay && p.rd_i32(16) == 0
        }),
        || "case 4: sem _MSG_Action".to_owned(),
    );
    env.check(!env.got_packet(a.id, MSG_ACTION3_OPCODE, |_| true), || {
        "case 4: não deveria mandar _MSG_Action3".to_owned()
    });
    Ok(())
}
