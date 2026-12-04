//! Guild War Tower schedule, capture, and combat restrictions (`server/tmsrv/systems/CWarTower.cpp`).

use crate::dispatch::broadcast::send_notice;
use crate::loaders::language::LangArg;
use crate::packets::send_packets::encode_guild_info;
use crate::systems::spawn::delete_mob;
use crate::systems::spawn_generate::generate_mob;
use crate::systems::spawn_soa::{SpawnContext, SpawnSink};
use crate::tables::spawn_tables::{
    DN_BASE_WAR_START, DN_CHANNELWAR_BEGIN, GTORRE, MSG_GUILD_INFO_OPCODE, SS_BASE_WAR_KILL_TOWER,
};
use crate::tables::{MAX_MOB, MAX_USER, MOB_EMPTY};

/// Calendar fields inspected by [`war_tower_guild_process`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WarTowerTime {
    pub wday: i32,
    pub hour: i32,
    pub min: i32,
}

/// Advances Guild War Tower state (`0 -> 1 -> 2 -> 0`), clearing arenas and awarding +100 fame (`CWarTower::GuildProcess`).
pub fn war_tower_guild_process(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink, time: WarTowerTime) {
    if ctx.war_tower.newbie_event_server != 1
        || time.wday == 0
        || time.wday == 6
        || time.hour != ctx.war_tower.gtorre_hour
    {
        return;
    }

    if ctx.war_tower.gtorre_state == 0 && time.min <= 5 {
        let msg = ctx.world.lang.format(DN_CHANNELWAR_BEGIN, &[LangArg::Int(5)]);
        send_notice(ctx.world, sink, &msg);
        ctx.war_tower.gtorre_state = 1;
        ctx.war_tower.gtorre_guild = 0;
    }

    if ctx.war_tower.gtorre_state == 1 && time.min >= 6 {
        sink.on_clear_area(2445, 1850, 2546, 1920);
        generate_mob(ctx, sink, GTORRE, 0, 0);
        if let Some(raw) = ctx.world.lang.get_raw(DN_BASE_WAR_START) {
            let notice = raw.to_vec();
            send_notice(ctx.world, sink, &notice);
        }
        ctx.war_tower.gtorre_state = 2;
    }

    if ctx.war_tower.gtorre_state == 2 && time.min == 59 {
        sink.on_clear_area(2445, 1850, 2546, 1920);

        let limit = MAX_MOB.min(ctx.world.mobs.len());
        let mut gtorre_ids: Vec<usize> = Vec::with_capacity(4);
        if let Some(sp) = ctx.spawn_soa.as_deref() {
            for &raw_id in &sp.gtorre_slots {
                gtorre_ids.push(usize::from(raw_id));
            }
            gtorre_ids.sort_unstable();
        } else {
            for (i, mob) in ctx.world.mobs.iter().enumerate().take(limit).skip(MAX_USER) {
                if mob.generate_index == GTORRE as i32 {
                    gtorre_ids.push(i);
                }
            }
        }

        for i in gtorre_ids {
            let us_guild = usize::from(ctx.world.mobs[i].mob.guild);
            if us_guild != 0 {
                let mut gname = [0u8; 32];
                ctx.world
                    .guild_names
                    .get_guild_name_into(ctx.world.server_group, us_guild as u16, &mut gname);
                if let Some(info) = ctx.guild_info.get_mut(us_guild) {
                    info.fame = info.fame.saturating_add(100);
                    let updated = *info;
                    let pkt = encode_guild_info(
                        MSG_GUILD_INFO_OPCODE,
                        0,
                        ctx.world.current_time,
                        us_guild as i32,
                        &updated,
                    );
                    sink.on_db_send_guild_info(&pkt);
                    sink.on_log(&format!("etc,war_tower1 guild:{us_guild} guild_fame:{}", updated.fame));
                }
            }
            delete_mob(ctx, sink, i, 1);
        }

        ctx.war_tower.gtorre_state = 0;
        ctx.war_tower.gtorre_guild = 0;
    }
}

/// Transfers tower ownership and respawns `GTORRE` when killed during active war (`CWarTower::MobKilled`).
pub fn war_tower_mob_killed(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    target: usize,
    conn: usize,
    _pos_x: i32,
    _pos_y: i32,
) {
    let Some(t_mob) = ctx.world.mobs.get(target) else {
        return;
    };
    if t_mob.generate_index != GTORRE as i32 || ctx.war_tower.gtorre_state == 0 {
        return;
    }
    if let Some(c_mob) = ctx.world.mobs.get(conn)
        && c_mob.mob.guild != 0
    {
        let us_guild = c_mob.mob.guild;
        let mut gname = [0u8; 32];
        ctx.world
            .guild_names
            .get_guild_name_into(ctx.world.server_group, us_guild, &mut gname);
        let msg = ctx.world.lang.format(
            SS_BASE_WAR_KILL_TOWER,
            &[LangArg::Str(&c_mob.mob.mob_name), LangArg::Str(&gname)],
        );
        send_notice(ctx.world, sink, &msg);
        ctx.war_tower.gtorre_guild = i32::from(us_guild);
    }
    sink.on_clear_area(2445, 1850, 2546, 1920);
    generate_mob(ctx, sink, GTORRE, 0, 0);
}

/// Applies the defending `gtorre_guild` when spawning `GTORRE` (`CWarTower::GGenerateMob`).
pub fn war_tower_generate_mob(ctx: &mut SpawnContext<'_, '_>, index: usize, _pos_x: i32, _pos_y: i32, tmob: usize) {
    if index == GTORRE
        && ctx.war_tower.gtorre_guild != 0
        && let Some(mob) = ctx.world.mobs.get_mut(tmob)
    {
        mob.mob.guild = ctx.war_tower.gtorre_guild as u16;
        mob.mob.guild_level = 0;
    }
}

/// Returns `false` if `conn` lacks a guild or belongs to the defending tower's guild (`CWarTower::TowerAttack`).
#[must_use]
pub fn war_tower_tower_attack(ctx: &SpawnContext<'_, '_>, conn: usize, idx: usize) -> bool {
    let (Some(attacker), Some(tower)) = (ctx.world.mobs.get(conn), ctx.world.mobs.get(idx)) else {
        return false;
    };
    if tower.mode == MOB_EMPTY && tower.generate_index != GTORRE as i32 {
        return true;
    }
    if tower.generate_index != GTORRE as i32 {
        return true;
    }
    attacker.mob.guild != 0 && attacker.mob.guild != tower.mob.guild
}
