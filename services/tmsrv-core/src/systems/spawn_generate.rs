//! Group leader + formation follower spawning (`MobSpawnSystem.cpp::GenerateMob`).

use dbsrv_core::protocol::types::Affect;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::entities::progression::compute_mob_current_score;
use crate::packets::builders::build_create_mob;
use crate::systems::affect_tick::{set_affect_world, set_tick_world};
use crate::systems::spawn::{find_empty_grid, get_empty_npc_mob, sanitize_mob_name};
use crate::systems::spawn_soa::{SpawnContext, SpawnSink};
use crate::systems::war_tower::war_tower_generate_mob;
use crate::tables::spawn_tables::FORMATION_OFFSETS;
use crate::tables::{
    MAX_AFFECT, MAX_ENEMY, MAX_GUILDZONE, MAX_PARTY, MAX_SEGMENT, MAX_USER, MOB_EMPTY, MOB_PEACE,
    MSG_CREATE_MOB_OPCODE, USER_PLAY,
};

fn spawn_leader_segments(
    ctx: &mut SpawnContext<'_, '_>,
    index: usize,
    tmob: usize,
    pos_x: i32,
    pos_y: i32,
) -> (i32, i32) {
    let g = &ctx.npc_gen[index].entry;
    let (mut sx, mut sy, mut sw) = ([0i32; MAX_SEGMENT], [0i32; MAX_SEGMENT], [0i32; MAX_SEGMENT]);
    for i in 0..MAX_SEGMENT {
        if g.segment_list_x[i] != 0 {
            if g.segment_range[i] != 0 {
                let r = g.segment_range[i];
                sx[i] = g.segment_list_x[i] - r + (i32::from(ctx.rng.next_u16()) % (r + 1));
                sy[i] = g.segment_list_y[i] - r + (i32::from(ctx.rng.next_u16()) % (r + 1));
            } else {
                sx[i] = g.segment_list_x[i];
                sy[i] = g.segment_list_y[i];
            }
            sw[i] = g.segment_wait[i];
        }
    }
    if pos_x != 0 && pos_y != 0 {
        sx = [pos_x; MAX_SEGMENT];
        sy = [pos_y; MAX_SEGMENT];
    }
    let m = &mut ctx.world.mobs[tmob];
    m.segment_list_x = sx;
    m.segment_list_y = sy;
    m.segment_wait = sw;
    (sx[0], sy[0])
}

#[inline]
fn apply_npc_skill_buff(ctx: &mut SpawnContext<'_, '_>, tmob: usize, skillnum: i32) {
    if skillnum == 0 {
        return;
    }
    let (w, sp, pos, sim) = (
        &mut *ctx.world,
        ctx.spells,
        ctx.mob_pos_soa.as_deref_mut(),
        ctx.sim_soa.as_deref_mut(),
    );
    set_affect_world(w, sp, pos, sim, tmob, skillnum, 30_000, 200);
    set_tick_world(
        ctx.world,
        ctx.spells,
        ctx.mob_pos_soa.as_deref_mut(),
        ctx.sim_soa.as_deref_mut(),
        tmob,
        skillnum,
        30_000,
        200,
    );
}

fn setup_leader_post_spawn(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    index: usize,
    nindex: usize,
    tmob: usize,
    pos_x: i32,
    pos_y: i32,
) -> bool {
    let (mut sx0, mut sy0) = spawn_leader_segments(ctx, index, tmob, pos_x, pos_y);
    let eq0 = ctx.world.mobs[tmob].mob.equip[0].index;
    if eq0 == 220 || eq0 == 219 {
        let br = ctx.br_state;
        if br > 0
            && (br as usize) < MAX_USER
            && ctx.world.users[br as usize].mode == USER_PLAY
            && ctx.rvr_state == 0
            && ctx.war_tower.gtorre_state == 0
        {
            ctx.world.mobs[tmob].mob.equip[15] = ctx.world.mobs[br as usize].mob.equip[15];
            if eq0 == 219 {
                ctx.world.mobs[tmob].mob.guild = ctx.world.mobs[br as usize].mob.guild;
                if ctx.world.mobs[br as usize].mob.guild_level == 9 {
                    ctx.world.mobs[tmob].mob.guild_level = 0;
                }
            }
        }
    }
    war_tower_generate_mob(ctx, index, pos_x, pos_y, tmob);

    let level = {
        let g = &ctx.npc_gen[nindex].entry;
        let m = &mut ctx.world.mobs[tmob];
        m.generate_index = index as i32;
        m.formation = g.formation;
        m.route_type = g.route_type;
        m.mode = MOB_PEACE;
        m.segment_direction = 0;
        m.leader = 0;
        m.wait_sec = m.segment_wait[0];
        m.last_time = ctx.world.current_time as i32;
        let use_soa = ctx.world.soa.is_some();
        compute_mob_current_score(
            m,
            MAX_USER,
            ctx.world.users,
            ctx.world.npc_gen_resists,
            ctx.world.item_list,
            use_soa,
        );
        m.mob.current_score.hp = m.mob.current_score.max_hp;
        if ctx.war_tower.newbie_event_server != 0 && m.mob.current_score.level < 120 {
            m.mob.current_score.hp = 3 * m.mob.current_score.hp / 4;
        }
        m.segment_progress = 0;
        m.enemy_list = [0; MAX_ENEMY];
        if m.mob.clan == 1 && (i32::from(ctx.rng.next_u16()) % 10) == 1 {
            m.mob.clan = 2;
        }
        m.mob.current_score.level
    };

    if !find_empty_grid(ctx, tmob, &mut sx0, &mut sy0) {
        sink.on_log(&format!("err,No empty mobgrid(1): {index} {sx0} {sy0}"));
        let m = &mut ctx.world.mobs[tmob];
        m.mode = MOB_EMPTY;
        m.mob.mob_name[0] = 0;
        m.generate_index = -1;
        return false;
    }

    if ctx.world.mobs[tmob].mob.merchant == 6 && tmob >= MAX_USER {
        let lvl = i32::from(level);
        if lvl >= 0 && (lvl as usize) < MAX_GUILDZONE {
            ctx.guild_imposto_id[lvl as usize] = tmob;
            ctx.world.mobs[tmob].mob.guild = ctx.world.guild_zones_tax_charge[lvl as usize].2 as u16;
        }
    }

    let m = &mut ctx.world.mobs[tmob];
    m.segment_list_x[0] = sx0;
    m.segment_list_y[0] = sy0;
    m.segment_x = sx0;
    m.target_x = sx0;
    m.last_x = sx0;
    m.segment_y = sy0;
    m.target_y = sy0;
    m.last_y = sy0;

    let cur = ctx.npc_gen[nindex].entry.current_num_mob.max(0);
    ctx.set_gen_count(nindex, cur + 1);

    let skillnum = ctx.npc_gen[nindex].leader.base_score.max_mp;
    apply_npc_skill_buff(ctx, tmob, skillnum);

    let (mut sm, _) = build_create_mob(ctx.world.mobs, tmob, ctx.world.current_time, ctx.br_state);
    sm.create_type |= 2;
    let mut raw = sm.encode(MSG_CREATE_MOB_OPCODE);
    ctx.world.mob_grid.set(sx0, sy0, tmob as u16);
    grid_multicast_pos(ctx.world, sink, sx0, sy0, &mut raw, 0);
    ctx.sync_mob_slot(tmob);
    true
}

#[allow(clippy::too_many_arguments)]
fn spawn_follower(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    index: usize,
    nindex: usize,
    leader_mob: usize,
    slot_i: usize,
    pos_x: i32,
    pos_y: i32,
) -> bool {
    let tempmob = get_empty_npc_mob(ctx);
    if tempmob == 0 {
        ctx.world.mobs[leader_mob].party_list[slot_i] = 0;
        sink.on_log(&format!("err,no empty mob: {index}"));
        return true;
    }
    ctx.world.mobs[tempmob].party_list = [0; MAX_PARTY];
    ctx.world.mobs[leader_mob].party_list[slot_i] = tempmob as i16;

    let mut follower_mob = ctx.npc_gen[nindex].follower.clone();
    follower_mob.base_score.merchant = 0;
    sanitize_mob_name(&mut follower_mob.mob_name, false);

    let formation = ctx.npc_gen[nindex].entry.formation;
    let route_type = ctx.npc_gen[nindex].entry.route_type;
    let fmt = if (0..5).contains(&formation) {
        formation as usize
    } else {
        0
    };
    let (mut fx, mut fy, mut fw) = ([0i32; MAX_SEGMENT], [0i32; MAX_SEGMENT], [0i32; MAX_SEGMENT]);
    for j in 0..MAX_SEGMENT {
        if ctx.npc_gen[index].entry.segment_range[j] != 0 {
            fx[j] = i32::from(FORMATION_OFFSETS[fmt][slot_i][0]) + ctx.world.mobs[leader_mob].segment_list_x[j];
            fy[j] = i32::from(FORMATION_OFFSETS[fmt][slot_i][1]) + ctx.world.mobs[leader_mob].segment_list_y[j];
            fw[j] = ctx.npc_gen[index].entry.segment_wait[j];
        } else {
            fx[j] = ctx.npc_gen[index].entry.segment_list_x[j];
            fy[j] = ctx.npc_gen[index].entry.segment_list_y[j];
        }
    }
    if pos_x != 0 && pos_y != 0 {
        for k in 0..MAX_SEGMENT {
            fx[k] = pos_x + (i32::from(ctx.rng.next_u16()) % 5) - 2;
            fy[k] = pos_y + (i32::from(ctx.rng.next_u16()) % 5) - 2;
        }
    }

    {
        let m = &mut ctx.world.mobs[tempmob];
        m.mob = follower_mob;
        m.affect = [Affect::default(); MAX_AFFECT];
        m.segment_list_x = fx;
        m.segment_list_y = fy;
        m.segment_wait = fw;
        m.generate_index = index as i32;
        m.formation = formation;
        m.route_type = route_type;
        m.mode = MOB_PEACE;
        m.segment_progress = 0;
        m.leader = leader_mob as i32;
        m.last_time = ctx.world.current_time as i32;
        let use_soa = ctx.world.soa.is_some();
        compute_mob_current_score(
            m,
            MAX_USER,
            ctx.world.users,
            ctx.world.npc_gen_resists,
            ctx.world.item_list,
            use_soa,
        );
        m.mob.current_score.hp = m.mob.current_score.max_hp;
        if ctx.war_tower.newbie_event_server != 0 && m.mob.current_score.level < 120 {
            m.mob.current_score.hp = 3 * m.mob.current_score.hp / 4;
        }
        m.wait_sec = m.segment_wait[0];
        m.segment_direction = 0;
        m.enemy_list = [0; MAX_ENEMY];
        if m.mob.clan == 1 && (i32::from(ctx.rng.next_u16()) % 10) == 1 {
            m.mob.clan = 2;
        }
    }

    let (mut rx, mut ry) = (fx[0], fy[0]);
    if !find_empty_grid(ctx, tempmob, &mut rx, &mut ry) {
        sink.on_log(&format!("err,No empty mobgrid: {index} {rx} {ry}"));
        let m = &mut ctx.world.mobs[tempmob];
        m.mode = MOB_EMPTY;
        m.mob.mob_name[0] = 0;
        m.generate_index = -1;
        ctx.world.mobs[leader_mob].party_list[slot_i] = 0;
        return false;
    }

    let m = &mut ctx.world.mobs[tempmob];
    m.segment_list_x[0] = rx;
    m.segment_list_y[0] = ry;
    m.segment_x = rx;
    m.target_x = rx;
    m.last_x = rx;
    m.segment_y = ry;
    m.target_y = ry;
    m.last_y = ry;

    let skillnum = ctx.npc_gen[nindex].leader.base_score.max_mp;
    apply_npc_skill_buff(ctx, tempmob, skillnum);

    let (mut sm2, _) = build_create_mob(ctx.world.mobs, tempmob, ctx.world.current_time, ctx.br_state);
    sm2.create_type |= 2;
    let mut raw2 = sm2.encode(MSG_CREATE_MOB_OPCODE);
    ctx.world.mob_grid.set(rx, ry, tempmob as u16);
    grid_multicast_pos(ctx.world, sink, rx, ry, &mut raw2, 0);

    let cur = ctx.npc_gen[nindex].entry.current_num_mob.max(0);
    ctx.set_gen_count(nindex, cur + 1);
    ctx.sync_mob_slot(tempmob);
    true
}

/// Spawns a leader and `MinGroup..=MaxGroup` formation followers from `NPCGener` (`GenerateMob`).
pub fn generate_mob(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    mut index: usize,
    pos_x: i32,
    pos_y: i32,
) {
    if index >= ctx.npc_gen.len() {
        return;
    }
    let nindex = index;
    for merc in ctx.mob_merc {
        if index as i32 == merc.generate_index && index != 0 {
            ctx.npc_gen[index].leader.carry = merc.carry;
            break;
        }
    }

    let generate_min = ctx.npc_gen[index].entry.minute_generate;
    if generate_min >= 500 {
        let segx = ctx.npc_gen[index].entry.segment_list_x[0];
        let segy = ctx.npc_gen[index].entry.segment_list_y[0];
        if segx - segy <= 0 {
            sink.on_log("err,end index < start index");
            return;
        }
        let reloc = (i32::from(ctx.rng.next_u16()) % segx) + segy;
        if reloc < 0 || reloc as usize >= ctx.npc_gen.len() {
            sink.on_log("err,wrong index relocation");
            return;
        }
        index = reloc as usize;
    }

    let mut qmob = ctx.npc_gen[nindex].entry.max_group - ctx.npc_gen[nindex].entry.min_group + 1;
    if qmob <= 0 {
        sink.on_log(&format!("err,zero divide : {index}"));
        qmob = 1;
    }
    let mut min_group = ctx.npc_gen[nindex].entry.min_group + (i32::from(ctx.rng.next_u16()) % qmob);
    if ctx.npc_gen[nindex].entry.current_num_mob >= ctx.npc_gen[nindex].entry.max_num_mob {
        return;
    }
    if ctx.npc_gen[nindex].entry.current_num_mob + min_group > ctx.npc_gen[nindex].entry.max_num_mob {
        min_group = ctx.npc_gen[nindex].entry.max_num_mob - ctx.npc_gen[nindex].entry.current_num_mob;
    }

    let tmob = get_empty_npc_mob(ctx);
    if tmob == 0 {
        return;
    }

    if ctx.npc_gen[index].leader.equip[0].index != 219
        && (2440..=2545).contains(&ctx.npc_gen[index].entry.segment_list_x[0])
        && (1845..=1921).contains(&ctx.npc_gen[index].entry.segment_list_y[0])
    {
        ctx.npc_gen[index].entry.minute_generate = -1;
        return;
    }

    let mut leader_mob = ctx.npc_gen[nindex].leader.clone();
    leader_mob.base_score.merchant = 0;
    sanitize_mob_name(&mut leader_mob.mob_name, true);
    ctx.world.mobs[tmob].party_list = [0; MAX_PARTY];
    ctx.world.mobs[tmob].mob = leader_mob;
    ctx.world.mobs[tmob].affect = [Affect::default(); MAX_AFFECT];

    if !setup_leader_post_spawn(ctx, sink, index, nindex, tmob, pos_x, pos_y) {
        return;
    }

    let count = (min_group.max(0) as usize).min(MAX_PARTY);
    for i in 0..count {
        if !spawn_follower(ctx, sink, index, nindex, tmob, i, pos_x, pos_y) {
            return;
        }
    }
}
