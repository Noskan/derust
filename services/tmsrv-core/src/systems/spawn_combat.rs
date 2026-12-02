//! NPC aggro engagement and basic attack resolution (`MobSpawnSystem.cpp::SetBattle`, `MobAttack`).

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_chat, send_score, send_set_hp_mp};
use crate::entities::add_enemy_list;
use crate::entities::progression::{get_exp_apply, get_parry_rate};
use crate::packets::MsgAttack;
use crate::systems::affect::{set_req_hp, set_req_mp};
use crate::systems::affect_tick::{set_affect_world, set_tick_world};
use crate::systems::mount::{link_mount_hp, process_adult_mount};
use crate::systems::spawn::delete_mob;
use crate::systems::spawn_soa::{SpawnContext, SpawnSink};
use crate::tables::item_tables::RSV_CAST;
use crate::tables::{
    MAX_AFFECT, MAX_MOB, MAX_PARTY, MAX_SKILL, MAX_SKILLINDEX, MAX_TARGET, MAX_USER, MOB_COMBAT, MOB_EMPTY, USER_PLAY,
};

/// Switches an NPC into `MOB_COMBAT` against `target` when in 23-tile range (`SetBattle`).
pub fn set_battle(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink, mob: usize, target: usize) {
    if mob == 0 || target == 0 || mob >= MAX_MOB || target >= MAX_MOB || mob == target {
        return;
    }
    if mob >= ctx.world.mobs.len() || target >= ctx.world.mobs.len() {
        return;
    }
    if ctx.world.mobs[mob].mode == MOB_EMPTY || ctx.world.mobs[target].mode == MOB_EMPTY {
        return;
    }
    let user_ok = target >= MAX_USER || (target < ctx.world.users.len() && ctx.world.users[target].mode == USER_PLAY);
    if mob < MAX_USER || !user_ok {
        return;
    }
    let mx = ctx.world.mobs[mob].target_x;
    let my = ctx.world.mobs[mob].target_y;
    let tx = ctx.world.mobs[target].target_x;
    let ty = ctx.world.mobs[target].target_y;
    if mx >= tx - 23 && mx <= tx + 23 && my >= ty - 23 && my <= ty + 23 {
        ctx.world.mobs[mob].mode = MOB_COMBAT;
        add_enemy_list(ctx.world.mobs, ctx.world.users, mob, target as i16);

        let gi = ctx.world.mobs[mob].generate_index;
        let say = (i32::from(ctx.rng.next_u16()) % 4) as usize;
        let has_leader = ctx.world.mobs[mob].leader != 0;
        if gi >= 0
            && (gi as usize) < ctx.npc_gen.len()
            && !has_leader
            && ctx.npc_gen[gi as usize].entry.fight_action[say][0] != 0
        {
            let line = ctx.npc_gen[gi as usize].entry.fight_action[say];
            send_chat(ctx.world, sink, mob, &line);
        }
        ctx.sync_mob_slot(mob);
    }
}

fn apply_target_damage(ctx: &mut SpawnContext<'_, '_>, sink: &mut dyn SpawnSink, target: usize, sm_damage: &mut i32) {
    let mut damage_now = *sm_damage;
    let mut mount_damage = 0i32;
    let mount_idx = ctx.world.mobs[target].mob.equip[14].index;
    if target < MAX_USER && (2360..2390).contains(&mount_idx) {
        let m_hp = i16::from_le_bytes([
            ctx.world.mobs[target].mob.equip[14].effects[0].effect,
            ctx.world.mobs[target].mob.equip[14].effects[0].value,
        ]);
        if m_hp > 0 {
            damage_now = (3 * (*sm_damage)) / 4;
            mount_damage = *sm_damage - damage_now;
            if damage_now <= 0 {
                damage_now = 1;
            }
            *sm_damage = damage_now;
        }
    }

    for c in 0..MAX_AFFECT {
        if ctx.world.mobs[target].affect[c].kind == 18 {
            let ten_pct = (ctx.world.mobs[target].mob.current_score.max_mp / 100) * 10;
            if ctx.world.mobs[target].mob.current_score.mp > ten_pct {
                let mut mana = ctx.world.mobs[target].mob.current_score.mp - (damage_now >> 1);
                if mana < 0 {
                    damage_now -= mana;
                    mana = 0;
                }
                ctx.world.mobs[target].mob.current_score.mp = mana;
                if target < MAX_USER {
                    ctx.world.users[target].req_mp -= damage_now >> 1;
                    set_req_mp(ctx.world.users, ctx.world.mobs, target);
                }
                damage_now = ((damage_now >> 1) + (damage_now << 4)) / 80;
                *sm_damage = damage_now;
            }
        }
    }

    let eq13 = ctx.world.mobs[target].mob.equip[13].index;
    if eq13 == 786 || eq13 == 1936 || eq13 == 1937 {
        let mut sanc = i32::from(ctx.world.mobs[target].mob.equip[13].effects[0].value).max(2);
        if eq13 == 1936 {
            sanc *= 10;
        } else if eq13 == 1937 {
            sanc *= 1000;
        }
        ctx.world.mobs[target].mob.current_score.hp -= *sm_damage / sanc;
    } else if ctx.world.mobs[target].mob.current_score.hp < *sm_damage {
        ctx.world.mobs[target].mob.current_score.hp = 0;
    } else {
        ctx.world.mobs[target].mob.current_score.hp -= *sm_damage;
    }

    if target > MAX_USER {
        send_score(ctx.world, sink, target);
        if ctx.world.mobs[target].mob.clan == 4 {
            link_mount_hp(ctx.world, sink, target);
        }
    }
    if mount_damage > 0 {
        process_adult_mount(ctx.world, sink, target, mount_damage);
    }
}

/// Executes an NPC attack frame across `sm.dam[0..MAX_TARGET]` (`MobSpawnSystem.cpp::MobAttack`).
pub fn mob_attack(
    ctx: &mut SpawnContext<'_, '_>,
    sink: &mut dyn SpawnSink,
    attacker: usize,
    sm: &mut MsgAttack,
    sm_opcode: i16,
) {
    if attacker >= ctx.world.mobs.len() {
        return;
    }
    let rd = i32::from(ctx.rng.next_u16()) % 100;
    if sm.skill_index == 109 {
        if rd < 40 {
            sm.skill_index = 110;
        } else if rd < 80 {
            sm.skill_index = 111;
        }
    }

    for i in 0..MAX_TARGET {
        let skill_base = sm.skill_index;
        let target = usize::from(sm.dam[i].target_id);
        if target == 0 || target >= MAX_MOB || target >= ctx.world.mobs.len() {
            continue;
        }
        if ctx.world.mobs[target].mob.current_score.hp <= 0 {
            continue;
        }
        sm.flag_local = 0;
        if skill_base != 109 {
            sm.dam[i].damage = 500 + (i32::from(ctx.rng.next_u16()) % 200);
        }
        sm.skill_index = skill_base;
        let skill = i32::from(sm.skill_index);
        if skill >= 0 && (skill as usize) < MAX_SKILLINDEX && sm.skill_parm == 0 {
            if skill == 33 {
                sm.motion = 253;
            }
            let kind = ((skill % (MAX_SKILL as i32)) / 8) + 1;
            if (1..=3).contains(&kind) {
                let special = i32::from(ctx.world.mobs[attacker].mob.current_score.special[kind as usize]);
                let mut need_update = set_affect_world(
                    ctx.world,
                    ctx.spells,
                    ctx.mob_pos_soa.as_deref_mut(),
                    ctx.sim_soa.as_deref_mut(),
                    target,
                    skill,
                    100,
                    special,
                );
                if set_tick_world(
                    ctx.world,
                    ctx.spells,
                    ctx.mob_pos_soa.as_deref_mut(),
                    ctx.sim_soa.as_deref_mut(),
                    target,
                    skill,
                    100,
                    special,
                ) {
                    need_update = true;
                }
                if need_update {
                    send_score(ctx.world, sink, target);
                }
            }
        }

        if target < MAX_USER && sm.dam[i].damage > 0 {
            let mut attack_dex = i32::from(ctx.world.mobs[attacker].mob.current_score.dex_stat) / 5;
            if (ctx.world.mobs[attacker].mob.learned_skill[0] & 0x0100_0000) != 0 {
                attack_dex += 100;
            }
            if (ctx.world.mobs[attacker].mob.rsv & RSV_CAST) != 0 {
                attack_dex += 500;
            }
            let mut parry = get_parry_rate(
                &ctx.world.mobs[target].mob,
                ctx.world.mobs[target].parry,
                attack_dex,
                i32::from(ctx.world.mobs[attacker].mob.rsv),
            );
            if sm.skill_index == 79 || sm.skill_index == 22 {
                parry = (30 * parry) / 100;
            }
            let roll = (i32::from(ctx.rng.next_u16()) % 1000) + 1;
            if roll < parry {
                sm.dam[i].damage = -3;
                if (i32::from(ctx.world.mobs[target].mob.rsv) & 0x200) != 0 && roll < 100 {
                    sm.dam[i].damage = -4;
                }
            } else if ctx.world.mobs[attacker].mob.clan == 4 {
                sm.dam[i].damage = (2 * sm.dam[i].damage) / 5;
            }
        }

        if sm.dam[i].damage > 0 {
            let mut target_leader = i32::from(ctx.world.mobs[target].current_target);
            if target_leader <= 0 || (target_leader as usize) >= ctx.world.mobs.len() {
                target_leader = target as i32;
            }
            let tlu = target_leader as usize;
            set_battle(ctx, sink, tlu, attacker);
            if ctx.world.mobs[attacker].mob.clan != 4 {
                set_battle(ctx, sink, attacker, tlu);
            }
            for z in 0..MAX_PARTY {
                let pc = i32::from(ctx.world.mobs[tlu].party_list[z]);
                if pc <= MAX_USER as i32 || (pc as usize) >= ctx.world.mobs.len() {
                    continue;
                }
                let pcu = pc as usize;
                if ctx.world.mobs[pcu].mode == MOB_EMPTY || ctx.world.mobs[pcu].mob.current_score.hp <= 0 {
                    if ctx.world.mobs[pcu].mode != MOB_EMPTY {
                        ctx.world.mobs[pcu].mob.current_score.hp = 0;
                        delete_mob(ctx, sink, pcu, 1);
                    }
                    ctx.world.mobs[tlu].party_list[z] = MOB_EMPTY as i16;
                    continue;
                }
                set_battle(ctx, sink, pcu, attacker);
                set_battle(ctx, sink, attacker, pcu);
            }

            let summoner = ctx.world.mobs[attacker].summoner;
            if ctx.world.mobs[attacker].mob.clan == 4
                && target >= MAX_USER
                && summoner > 0
                && (summoner as usize) < MAX_USER
                && ctx.world.users[summoner as usize].mode == USER_PLAY
            {
                let su = summoner as usize;
                let (px, py, num) = (ctx.world.mobs[su].target_x, ctx.world.mobs[su].target_y, 46);
                let (ax, ay) = (ctx.world.mobs[attacker].target_x, ctx.world.mobs[attacker].target_y);
                let max_hp = ctx.world.mobs[target].mob.current_score.max_hp;
                if ax > px - num && ax < px + num && ay > py - num && ay < py + num && max_hp > 0 {
                    let set_dam = ctx.world.mobs[target].mob.current_score.hp.min(sm.dam[i].damage);
                    let mut exp = ((ctx.world.mobs[target].mob.exp * i64::from(set_dam)) / i64::from(max_hp)) as i32;
                    if ctx.world.mobs[su].mob.current_score.level == ctx.world.mobs[attacker].mob.current_score.level {
                        exp = get_exp_apply(
                            &ctx.world.mobs[attacker].extra,
                            exp,
                            i32::from(ctx.world.mobs[attacker].mob.current_score.level),
                            i32::from(ctx.world.mobs[target].mob.current_score.level),
                        )
                        .min(12_000);
                        if ctx.world.mobs[target].mob.clan == 4 {
                            exp = 0;
                        }
                        ctx.world.mobs[su].mob.exp += i64::from(exp);
                    }
                }
            }
        }

        if sm.dam[i].damage > 0 || sm.dam[i].damage <= -5 {
            apply_target_damage(ctx, sink, target, &mut sm.dam[i].damage);
        }

        let (tx, ty) = (ctx.world.mobs[target].target_x, ctx.world.mobs[target].target_y);
        let mut raw = sm.encode_area(sm_opcode);
        grid_multicast_pos(ctx.world, sink, tx, ty, &mut raw, 0);

        if target > 0 && target < MAX_USER {
            let dam_val = sm.dam[i].damage;
            if ctx.world.users[target].req_hp < dam_val {
                ctx.world.users[target].req_hp = 0;
            } else {
                ctx.world.users[target].req_hp -= dam_val;
            }
            if sm.skill_index == 109 {
                ctx.world.mobs[target].mob.current_score.hp = 0;
                ctx.world.users[target].req_hp = 0;
            }
            set_req_hp(ctx.world.users, ctx.world.mobs, target);
            send_set_hp_mp(ctx.world, sink, target);
        }

        if ctx.world.mobs[target].mob.current_score.hp <= 0 {
            ctx.world.mobs[target].mob.current_score.hp = 0;
            sink.on_mob_killed(target, attacker, 0, 0);
        }
    }
}
