//! NPC combat attack, skill, parry, mount split, Mana Shield, and kill resolution (`MobAISystem.cpp`).

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_score, send_set_hp_mp};
use crate::entities::progression::get_parry_rate;
use crate::packets::MsgAttack;
use crate::packets::attack::{build_attack_area, build_attack_one};
use crate::systems::affect::{set_affect, set_req_hp, set_req_mp, set_tick};
use crate::systems::mount::{link_mount_hp, process_adult_mount};
use crate::systems::sim_soa::{SimContext, SimTickSink};
use crate::tables::{
    MAX_AFFECT, MAX_MOB, MAX_PARTY, MAX_SKILL, MAX_SKILLINDEX, MAX_USER, MOB_EMPTY, MSG_ATTACK_ONE_OPCODE,
};
use crate::world::get_village;
use crate::world::grid::{get_attribute, in_half};

fn apply_combat_aggro_and_damage(
    ctx: &mut SimContext<'_, '_>,
    sink: &mut dyn SimTickSink,
    index: usize,
    sm: &mut MsgAttack,
) {
    let target = usize::from(sm.dam[0].target_id);
    if target == 0 || target >= MAX_MOB || target >= ctx.world.mobs.len() {
        return;
    }

    if target < MAX_USER && sm.dam[0].damage > 0 {
        let mut attack_dex = i32::from(ctx.world.mobs[index].mob.current_score.dex_stat) / 5;
        if (ctx.world.mobs[index].mob.learned_skill[0] & 0x0100_0000) != 0 {
            attack_dex += 100;
        }
        if (ctx.world.mobs[index].mob.rsv & 0x40) != 0 {
            attack_dex += 500;
        }
        let mut parry_ret = get_parry_rate(
            &ctx.world.mobs[target].mob,
            ctx.world.mobs[target].parry,
            attack_dex,
            i32::from(ctx.world.mobs[index].mob.rsv),
        );
        if sm.skill_index == 79 || sm.skill_index == 22 {
            parry_ret = 30 * parry_ret / 100;
        }
        let rd = i32::from(ctx.rng.next_u16()) % 1000 + 1;
        if rd < parry_ret {
            sm.dam[0].damage = if (i32::from(ctx.world.mobs[target].mob.rsv) & 0x200) != 0 && rd < 100 {
                -4
            } else {
                -3
            };
        } else if ctx.world.mobs[index].mob.clan == 4 {
            sm.dam[0].damage = (2 * sm.dam[0].damage) / 5;
        }
    }

    if sm.dam[0].damage > 0 {
        let mut t_leader = ctx.world.mobs[target].leader;
        if t_leader <= 0 {
            t_leader = target as i32;
        }
        let tl = t_leader as usize;
        sink.on_set_battle(tl, index);
        if ctx.world.mobs[index].mob.clan != 4 {
            sink.on_set_battle(index, tl);
        }
        if tl < ctx.world.mobs.len() {
            for z in 0..MAX_PARTY {
                let p_raw = ctx.world.mobs[tl].party_list[z];
                let pc = p_raw as usize;
                if p_raw <= MAX_USER as i16 || pc >= ctx.world.mobs.len() {
                    continue;
                }
                if ctx.world.mobs[pc].mode == MOB_EMPTY || ctx.world.mobs[pc].mob.current_score.hp <= 0 {
                    if ctx.world.mobs[pc].mode != MOB_EMPTY {
                        ctx.world.mobs[pc].mob.current_score.hp = 0;
                        ctx.sync_mob_slot(pc);
                        sink.on_delete_mob(pc, 1);
                    }
                    ctx.world.mobs[tl].party_list[z] = 0;
                    continue;
                }
                sink.on_set_battle(pc, index);
                sink.on_set_battle(index, pc);
            }
        }
    }

    if sm.dam[0].damage > 0 || sm.dam[0].damage <= -5 {
        let mut damage_now = sm.dam[0].damage;
        let mut mount_dam = 0i32;
        let mount_idx = ctx.world.mobs[target].mob.equip[14].index;
        let mount_hp = i16::from_le_bytes([
            ctx.world.mobs[target].mob.equip[14].effects[0].effect,
            ctx.world.mobs[target].mob.equip[14].effects[0].value,
        ]);
        if target < MAX_USER && (2360..2390).contains(&mount_idx) && mount_hp > 0 {
            damage_now = (3 * sm.dam[0].damage) / 4;
            mount_dam = sm.dam[0].damage - damage_now;
            if damage_now <= 0 {
                damage_now = 1;
            }
            sm.dam[0].damage = damage_now;
        }

        if target < MAX_USER {
            for c in 0..MAX_AFFECT {
                if ctx.world.mobs[target].affect[c].kind == 18 {
                    let threshold = (ctx.world.mobs[target].mob.current_score.max_mp / 100) * 10;
                    if ctx.world.mobs[target].mob.current_score.mp > threshold {
                        let mut mana = ctx.world.mobs[target].mob.current_score.mp - (damage_now >> 1);
                        if mana < 0 {
                            damage_now -= mana;
                            mana = 0;
                        }
                        ctx.world.mobs[target].mob.current_score.mp = mana;
                        ctx.world.users[target].req_mp -= damage_now >> 1;
                        set_req_mp(ctx.world.users, ctx.world.mobs, target);
                        send_set_hp_mp(ctx.world, sink, target);
                        damage_now = ((damage_now >> 1) + (damage_now << 4)) / 80;
                        sm.dam[0].damage = damage_now;
                    }
                }
            }
        }

        let eq13 = &ctx.world.mobs[target].mob.equip[13];
        if eq13.index == 786 || eq13.index == 1936 || eq13.index == 1937 {
            let mut sanc = i32::from(eq13.effects[0].value).max(2);
            sanc *= match eq13.index {
                786 => 2,
                1936 => 10,
                _ => 1000,
            };
            ctx.world.mobs[target].mob.current_score.hp -= sm.dam[0].damage / sanc;
        } else {
            let hp = ctx.world.mobs[target].mob.current_score.hp;
            ctx.world.mobs[target].mob.current_score.hp = if hp < sm.dam[0].damage {
                0
            } else {
                hp - sm.dam[0].damage
            };
        }
        ctx.sync_mob_slot(target);

        if target > MAX_USER && ctx.world.mobs[target].mob.clan == 4 {
            link_mount_hp(ctx.world, sink, target);
        }
        if mount_dam > 0 {
            process_adult_mount(ctx.world, sink, target, mount_dam);
        }
    }
}

pub(crate) fn execute_combat_attack(
    ctx: &mut SimContext<'_, '_>,
    sink: &mut dyn SimTickSink,
    index: usize,
    mut target: usize,
) -> bool {
    if target == 0
        || target >= MAX_MOB
        || target >= ctx.world.mobs.len()
        || ctx.world.mobs[target].mob.current_score.hp <= 0
    {
        return false;
    }

    let tx = ctx.world.mobs[target].target_x;
    let ty = ctx.world.mobs[target].target_y;
    let village = get_village(tx, ty);
    let mapatt = get_attribute(ctx.attr, tx, ty);
    if (0..=4).contains(&village) && target < MAX_USER && index >= MAX_USER && (mapatt & 4) == 0 && (mapatt & 0x40) == 0
    {
        sink.on_debug_attack_in_village(index, target);
    }

    let mut sm = build_attack_one(
        ctx.world.mobs,
        index,
        target,
        ctx.world.current_time,
        ctx.spells,
        ctx.attr,
        ctx.rng,
    );
    sm.flag_local = 0;
    let target_backup = target;
    target = usize::from(sm.dam[0].target_id);
    if target >= ctx.world.mobs.len()
        || !in_half(
            ctx.world.mobs[target].target_x,
            ctx.world.mobs[target].target_y,
            ctx.world.mobs[index].target_x,
            ctx.world.mobs[index].target_y,
        )
    {
        sink.on_debug_out_of_half(index, target_backup, target);
        return false;
    }

    let skill = i32::from(sm.skill_index);
    if skill == 109 || skill == 110 || skill == 111 {
        let area = build_attack_area(
            ctx.world.mobs,
            index,
            ctx.world.current_time,
            ctx.spells,
            ctx.attr,
            ctx.rng,
        );
        sink.on_mob_attack(index, &area);
        return true;
    }

    if (0..MAX_SKILLINDEX as i32).contains(&skill) && sm.skill_parm == 0 {
        if skill == 33 {
            sm.motion = 253;
        }
        let kind = (skill % MAX_SKILL as i32 / 8) + 1;
        if (1..=3).contains(&kind) {
            let special = i32::from(ctx.world.mobs[index].mob.current_score.special[kind as usize]);
            let mut need_update = false;
            if set_affect(ctx, target, skill, 100, special) {
                need_update = true;
            }
            if set_tick(ctx, target, skill, 100, special) {
                need_update = true;
            }
            if need_update {
                send_score(ctx.world, sink, target);
            }
        }
    }

    apply_combat_aggro_and_damage(ctx, sink, index, &mut sm);

    let mut raw = sm.encode_one(MSG_ATTACK_ONE_OPCODE);
    let t_x = ctx.world.mobs[target].target_x;
    let t_y = ctx.world.mobs[target].target_y;
    grid_multicast_pos(ctx.world, sink, t_x, t_y, &mut raw, 0);

    if target > 0 && target < MAX_USER {
        let req = ctx.world.users[target].req_hp;
        ctx.world.users[target].req_hp = if req < sm.dam[0].damage {
            0
        } else {
            req - sm.dam[0].damage
        };
        set_req_hp(ctx.world.users, ctx.world.mobs, target);
        send_set_hp_mp(ctx.world, sink, target);
    } else {
        send_score(ctx.world, sink, target);
    }

    if ctx.world.mobs[target].mob.current_score.hp <= 0 {
        ctx.world.mobs[target].mob.current_score.hp = 0;
        ctx.sync_mob_slot(target);
        sink.on_mob_killed(target, index, 0, 0);
    }
    true
}
