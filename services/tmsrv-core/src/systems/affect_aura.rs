//! Fada auto-attacks and AoE Aura ticks (Trovao / Aura Bestial) (`AffectSystem.cpp`).

use crate::packets::{DamageEntry, MsgAttack};
use crate::systems::sim_soa::{SimContext, SimTickSink};
use crate::tables::item_tables::CLASS_MASTER_MORTAL;
use crate::tables::{
    HALFGRIDX, HALFGRIDY, MAX_CLEVEL, MAX_GRIDX, MAX_GRIDY, MAX_LEVEL, MAX_MOB, MAX_TARGET, MAX_USER,
    MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE,
};
use crate::world::grid::get_attribute;

pub(crate) fn try_fada_attack(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, idx: usize) {
    let fada_idx = i32::from(ctx.world.mobs[idx].mob.equip[13].index);
    let target = i32::from(ctx.world.mobs[idx].current_target);
    if idx >= MAX_USER || (fada_idx != 753 && fada_idx != 769 && fada_idx != 1726) || target == 0 {
        return;
    }
    let tid = target as usize;
    if tid == idx {
        ctx.world.mobs[idx].current_target = 0;
        return;
    }
    if target <= 0 || tid >= MAX_MOB || tid >= ctx.world.mobs.len() || ctx.world.mobs[tid].mode == 0 {
        ctx.world.mobs[idx].current_target = 0;
        return;
    }

    let map_att = get_attribute(ctx.attr, ctx.world.mobs[idx].target_x, ctx.world.mobs[idx].target_y);
    if (map_att & 0x40) == 0 && !(tid >= MAX_USER && ctx.world.mobs[tid].mob.clan != 4) {
        ctx.world.mobs[idx].current_target = 0;
        return;
    }
    if ctx.world.users[idx].pk_mode == 0 && tid < MAX_USER {
        ctx.world.mobs[idx].current_target = 0;
        return;
    }

    let mut leader = ctx.world.mobs[idx].leader;
    if leader == 0 {
        leader = idx as i32;
    }
    let mut target_leader = ctx.world.mobs[tid].leader;
    if target_leader == 0 {
        target_leader = target;
    }
    let mut guild = if ctx.world.mobs[idx].guild_disable != 0 {
        0
    } else {
        i32::from(ctx.world.mobs[idx].mob.guild)
    };
    let mob_guild = if ctx.world.mobs[tid].guild_disable != 0 {
        0
    } else {
        i32::from(ctx.world.mobs[tid].mob.guild)
    };
    if guild == 0 && mob_guild == 0 {
        guild = -1;
    }
    if leader == target_leader || guild == mob_guild {
        ctx.world.mobs[idx].current_target = 0;
        return;
    }

    if tid < MAX_USER {
        // C++ reads map_att2 at target coordinates, then checks map_att (preserved for parity).
        let _map_att2 = get_attribute(ctx.attr, ctx.world.mobs[tid].target_x, ctx.world.mobs[tid].target_y);
        if (map_att & 0x40) == 0
            || (ctx.world.mobs[tid].mob.rsv & 0x10) != 0
            || (i32::from(ctx.world.mobs[tid].mob.base_score.level) >= MAX_LEVEL
                && (ctx.world.mobs[tid].mob.merchant & 1) != 0)
        {
            ctx.world.mobs[idx].current_target = 0;
            return;
        }
    }

    let clan = ctx.world.mobs[idx].mob.clan;
    let mob_clan = ctx.world.mobs[tid].mob.clan;
    let same_clan = (clan == 7 && mob_clan == 7) || (clan == 8 && mob_clan == 8);
    if !((!same_clan || ctx.world.users[idx].pk_mode != 0) && (!same_clan || tid < MAX_USER)) {
        return;
    }

    let mx = ctx.world.mobs[idx].target_x;
    let my = ctx.world.mobs[idx].target_y;
    let tx = ctx.world.mobs[tid].target_x;
    let ty = ctx.world.mobs[tid].target_y;
    // Preserves C++ `TargetY >= my - HALFGRIDY || TargetY <= my + HALFGRIDY`.
    if tx >= mx - HALFGRIDX && tx <= mx + HALFGRIDX && (ty >= my - HALFGRIDY || ty <= my + HALFGRIDY) {
        let mut dam = [DamageEntry::default(); MAX_TARGET];
        dam[0] = DamageEntry {
            target_id: tid as u16,
            damage: -1,
        };
        let skill_index = match fada_idx {
            769 => 34,
            1726 => 36,
            _ => 32,
        };
        let pkt = MsgAttack {
            id: idx as i16,
            client_tick: 0x0E0A_1ACA,
            motion: 254,
            target_x: mx as u16,
            target_y: my as u16,
            current_mp: -2,
            attacker_id: idx as u16,
            skill_index,
            dam,
            ..MsgAttack::default()
        };
        let raw = pkt.encode_one(MSG_ATTACK_ONE_OPCODE);
        sink.on_process_client_message(idx, &raw, true);
    } else {
        ctx.world.mobs[idx].current_target = 0;
    }
}

fn scan_aura_pass(
    ctx: &SimContext<'_, '_>,
    idx: usize,
    radius: i32,
    npc_floor: usize,
    map_att: u8,
    alvos: &mut [usize; 6],
) {
    let clan = ctx.world.mobs[idx].mob.clan;
    let leader = if ctx.world.mobs[idx].leader <= 0 {
        idx as i32
    } else {
        ctx.world.mobs[idx].leader
    };
    let yv = ctx.world.mobs[idx].target_y - radius;
    let xv = ctx.world.mobs[idx].target_x - radius;
    let end_y = yv + radius;
    let end_x = xv + radius;

    for yy in yv..=end_y {
        for xx in xv..=end_x {
            if xx < 0 || xx >= MAX_GRIDX as i32 || yy < 0 || yy >= MAX_GRIDY as i32 {
                continue;
            }
            let tmob = usize::from(ctx.world.mob_grid.get(xx, yy));
            if tmob == 0 || tmob >= MAX_MOB || tmob >= ctx.world.mobs.len() {
                continue;
            }
            if ctx.world.mobs[tmob].mode == 0
                || ctx.world.mobs[tmob].mob.current_score.hp <= 0
                || leader == ctx.world.mobs[tmob].leader
            {
                continue;
            }
            let tclan = ctx.world.mobs[tmob].mob.clan;
            let same_clan = i32::from((clan == 7 && tclan == 7) || (clan == 8 && tclan == 8));
            if (ctx.world.mobs[tmob].mob.merchant & 1) != 0 || (get_attribute(ctx.attr, xx, yy) & 1) != 0 {
                continue;
            }
            if idx >= MAX_USER {
                return;
            }

            let pk_or_mob = ctx.world.users[idx].pk_mode != 0 || (tmob >= MAX_USER && tclan != 4 && same_clan != 1);
            let zone_or_mob = (map_att & 0x40) != 0 || (tmob >= npc_floor && tclan != 4 && same_clan != 1);
            let not_immune = (ctx.world.mobs[tmob].mob.rsv & 0x10) == 0;
            if !(pk_or_mob && zone_or_mob && not_immune) {
                continue;
            }
            if (same_clan == 1 && tmob >= MAX_USER) || tclan == 6 || tmob == idx {
                continue;
            }

            let idx_leader = if ctx.world.mobs[idx].leader == 0 {
                idx as i32
            } else {
                ctx.world.mobs[idx].leader
            };
            let mob_leader = if ctx.world.mobs[tmob].leader == 0 {
                tmob as i32
            } else {
                ctx.world.mobs[tmob].leader
            };
            let mut guild = if ctx.world.mobs[idx].guild_disable != 0 {
                0
            } else {
                i32::from(ctx.world.mobs[idx].mob.guild)
            };
            let mob_guild = if ctx.world.mobs[tmob].guild_disable != 0 {
                0
            } else {
                i32::from(ctx.world.mobs[tmob].mob.guild)
            };
            let ally_raw = i32::from(ctx.world.guild_ally.get(guild.max(0) as usize).copied().unwrap_or(0));
            let ally = if ally_raw == 0 { -2 } else { ally_raw };
            if guild == 0 && mob_guild == 0 {
                guild = -1;
            }
            if idx_leader == mob_leader || guild == mob_guild || ally == mob_guild {
                continue;
            }

            for slot in alvos.iter_mut() {
                if *slot == 0 {
                    *slot = tmob;
                    break;
                }
                if *slot == tmob {
                    break;
                }
            }
        }
    }
}

pub(crate) fn process_aura_attack(
    ctx: &mut SimContext<'_, '_>,
    sink: &mut dyn SimTickSink,
    idx: usize,
    skill_index: i16,
    base_calc: i32,
    level: i32,
    affect_level: i32,
) {
    let map_att = get_attribute(ctx.attr, ctx.world.mobs[idx].target_x, ctx.world.mobs[idx].target_y);
    if (map_att & 1) != 0 {
        return;
    }
    let mut alvos = [0usize; 6];
    scan_aura_pass(ctx, idx, 1, 100, map_att, &mut alvos);
    scan_aura_pass(ctx, idx, 4, MAX_USER, map_att, &mut alvos);

    if alvos[0] == 0 {
        return;
    }
    let rand100 = i32::from(ctx.rng.next_u16()) % 100;
    // Matches C++ duplicate `ClassMaster == MORTAL` branch faithfully.
    let lv_bonus = if ctx.world.mobs[idx].extra.class_master == CLASS_MASTER_MORTAL {
        level
    } else {
        level + MAX_CLEVEL
    };
    let calc = base_calc + rand100 + lv_bonus + affect_level;

    let mut dam = [DamageEntry::default(); MAX_TARGET];
    dam[0] = DamageEntry {
        target_id: alvos[0] as u16,
        damage: -1,
    };
    for (slot_i, &thr) in [300, 350, 400, 450, 500].iter().enumerate() {
        if calc > thr {
            dam[slot_i + 1] = DamageEntry {
                target_id: alvos[slot_i + 1] as u16,
                damage: -1,
            };
        }
    }

    if idx < MAX_USER {
        let pkt = MsgAttack {
            id: idx as i16,
            client_tick: 0x0E0A_1ACA,
            motion: 254,
            target_x: ctx.world.mobs[idx].target_x as u16,
            target_y: ctx.world.mobs[idx].target_y as u16,
            current_mp: if ctx.world.mobs[idx].mob.equip[0].index == 219 {
                -4
            } else {
                -2
            },
            attacker_id: idx as u16,
            skill_index,
            dam,
            ..MsgAttack::default()
        };
        let raw = pkt.encode_area(MSG_ATTACK_OPCODE);
        sink.on_process_client_message(idx, &raw, true);
    }
}
