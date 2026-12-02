//! Per-entity affect tick processing: Aura da Vida, Poison, Trovao/Bestial AoE dispatch, and expiry (`AffectSystem.cpp`).

use dbsrv_core::protocol::types::Affect;

use crate::dispatch::DispatchWorld;
use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::entities::progression::compute_mob_current_score;
use crate::entities::{MobPosSoA, get_empty_affect};
use crate::packets::send_packets::encode_set_hp_dam;
use crate::systems::affect::{send_score_and_equip_if_face, set_req_hp, set_req_mp};
use crate::systems::affect_aura::{process_aura_attack, try_fada_attack};
use crate::systems::mount::link_mount_hp;
use crate::systems::sim_soa::{SimContext, SimTickSink, SimTickSoA};
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, RSV_BLOCK};
use crate::tables::spell::SpellTable;
use crate::tables::{MAX_AFFECT, MAX_LEVEL, MAX_MOB, MAX_SPELL_LIST, MAX_USER, MSG_SET_HP_DAM_OPCODE};

struct TickAcc {
    regen: bool,
    up_score: bool,
    face_change: bool,
    damage: i32,
}

fn process_poison_tick(
    ctx: &mut SimContext<'_, '_>,
    sink: &mut dyn SimTickSink,
    idx: usize,
    max_hp: i32,
    mut hp: i32,
) -> (i32, bool) {
    let mut affect_val = 100i32;
    let learned0 = ctx.world.mobs[idx].mob.learned_skill[0] as i32;
    if idx >= MAX_USER {
        affect_val -= learned0 / (MAX_USER as i32);
    }
    affect_val /= 10;
    let hp_lose = ((100 - affect_val) as f64 / 100.0) as i32;
    let perda = if idx >= MAX_USER {
        10 * (100 - learned0 / (MAX_USER as i32))
    } else {
        1000
    };
    let perda_max = hp - perda;
    hp = (f64::from(hp) * f64::from(hp_lose)) as i32;
    if hp < perda_max {
        hp = perda_max;
    }
    if hp < 1 {
        hp = 1;
    }
    if hp > max_hp {
        hp = max_hp;
    }
    let old_hp = ctx.world.mobs[idx].mob.current_score.hp;
    let changed = old_hp != hp;
    let damage = hp - old_hp;
    ctx.world.mobs[idx].mob.current_score.hp = hp;
    if idx > 0 && idx < MAX_USER {
        ctx.world.users[idx].req_hp += damage;
    }
    if idx > MAX_USER && ctx.world.mobs[idx].mob.clan == 4 {
        link_mount_hp(ctx.world, sink, idx);
    }
    (damage, changed)
}

fn step_affect_slot(
    ctx: &mut SimContext<'_, '_>,
    sink: &mut dyn SimTickSink,
    idx: usize,
    slot: usize,
    acc: &mut TickAcc,
) {
    let aff_kind = ctx.world.mobs[idx].affect[slot].kind;
    if aff_kind == 0 {
        return;
    }
    let max_hp = ctx.world.mobs[idx].mob.current_score.max_hp;
    let mut hp = ctx.world.mobs[idx].mob.current_score.hp;
    let affect_value = i32::from(ctx.world.mobs[idx].affect[slot].level);
    let affect_level = i32::from(ctx.world.mobs[idx].affect[slot].value);
    let mut level = i32::from(ctx.world.mobs[idx].mob.current_score.level);
    if ctx.world.mobs[idx].extra.class_master != CLASS_MASTER_MORTAL
        && ctx.world.mobs[idx].extra.class_master != CLASS_MASTER_ARCH
    {
        level += MAX_LEVEL;
    }

    match aff_kind {
        17 => {
            hp += affect_level / 2 + affect_value;
            if hp < 1 {
                hp = 1;
            }
            if hp > max_hp {
                hp = max_hp;
            }
            let old_hp = ctx.world.mobs[idx].mob.current_score.hp;
            if old_hp != hp {
                acc.up_score = true;
            }
            acc.damage = hp - old_hp;
            ctx.world.mobs[idx].mob.current_score.hp = hp;
            acc.regen = true;
        }
        20 => {
            let (dam, changed) = process_poison_tick(ctx, sink, idx, max_hp, hp);
            acc.damage = dam;
            if changed {
                acc.up_score = true;
            }
            acc.regen = true;
        }
        22 => process_aura_attack(ctx, sink, idx, 33, 500, level, affect_level),
        23 => process_aura_attack(ctx, sink, idx, 52, 5000, level, affect_level),
        _ => {}
    }

    // LessAffect:
    if ctx.world.mobs[idx].affect[slot].time < 32_400_000 {
        ctx.world.mobs[idx].affect[slot].time = ctx.world.mobs[idx].affect[slot].time.wrapping_sub(1);
    }
    if ctx.world.mobs[idx].affect[slot].time == 0 {
        if aff_kind == 16 {
            acc.face_change = true;
        }
        if aff_kind == 24 && idx >= MAX_USER {
            sink.on_delete_mob(idx, 3);
        }
        ctx.world.mobs[idx].affect[slot] = Affect::default();
        if let Some(sim) = ctx.sim_soa.as_deref_mut() {
            sim.clear_affect_bit(idx, slot);
        }
        acc.up_score = true;
    }
}

/// Processes active buffs, periodic regen/DoT, Fada/Aura attacks, and expiry (`ProcessAffect`).
pub fn process_affect(ctx: &mut SimContext<'_, '_>, sink: &mut dyn SimTickSink, idx: usize) -> bool {
    if idx >= MAX_MOB || idx >= ctx.world.mobs.len() {
        return false;
    }
    try_fada_attack(ctx, sink, idx);

    let mut acc = TickAcc {
        regen: false,
        up_score: false,
        face_change: false,
        damage: 0,
    };

    if let Some(mask) = ctx
        .sim_soa
        .as_deref()
        .and_then(|s| s.affect_active_mask.get(idx).copied())
    {
        let mut bits = mask;
        while bits != 0 {
            let slot = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            step_affect_slot(ctx, sink, idx, slot, &mut acc);
        }
    } else {
        for slot in 0..MAX_AFFECT {
            step_affect_slot(ctx, sink, idx, slot, &mut acc);
        }
    }

    if acc.regen {
        if idx > 0 && idx < MAX_USER {
            set_req_hp(ctx.world.users, ctx.world.mobs, idx);
            set_req_mp(ctx.world.users, ctx.world.mobs, idx);
        }
        let mut pkt = encode_set_hp_dam(
            MSG_SET_HP_DAM_OPCODE,
            idx as i16,
            ctx.world.current_time,
            ctx.world.mobs[idx].mob.current_score.hp,
            acc.damage,
        );
        let tx = ctx.world.mobs[idx].target_x;
        let ty = ctx.world.mobs[idx].target_y;
        grid_multicast_pos(ctx.world, sink, tx, ty, &mut pkt, 0);
    }

    if acc.up_score {
        send_score_and_equip_if_face(ctx, sink, idx, acc.face_change);
        return true;
    }
    false
}

#[inline]
fn sync_slot_all(world: &mut DispatchWorld<'_>, mob_pos_soa: Option<&mut MobPosSoA>, idx: usize) {
    if let Some(m) = world.mobs.get(idx) {
        if let Some(ps) = mob_pos_soa {
            ps.sync_slot(idx, m);
        }
        if idx < MAX_USER
            && let Some(b) = world.soa.as_deref_mut()
        {
            b.set_pos(idx, m.target_x, m.target_y);
            b.set_clan(idx, m.mob.clan);
        }
    }
}

/// Applies or updates a buff/debuff affect slot directly on world state (`SetAffect`).
#[allow(clippy::too_many_arguments)]
pub fn set_affect_world(
    world: &mut DispatchWorld<'_>,
    spells: &SpellTable,
    mob_pos_soa: Option<&mut MobPosSoA>,
    sim_soa: Option<&mut SimTickSoA>,
    conn: usize,
    skill_num: i32,
    time: i32,
    level: i32,
) -> bool {
    if conn == 0 || conn >= MAX_MOB || conn >= world.mobs.len() || skill_num < 0 || skill_num >= MAX_SPELL_LIST as i32 {
        return false;
    }
    if world.mobs[conn].mob.merchant == 1 || conn > MAX_USER {
        return false;
    }
    let Some(sp) = spells.get(skill_num) else {
        return false;
    };
    let s_affect_type = sp.affect_type;
    if (world.mobs[conn].mob.rsv & RSV_BLOCK) != 0 && sp.aggressive != 0 {
        return false;
    }
    let slot = get_empty_affect(&world.mobs[conn], s_affect_type as u8);
    if s_affect_type <= 0 || slot < 0 || slot as usize >= MAX_AFFECT {
        return false;
    }
    let su = slot as usize;
    let s_type = i32::from(world.mobs[conn].affect[su].kind);
    let mut s_time = (sp.affect_time + 1).wrapping_mul(time) / 100;
    if s_type == 1 || s_type == 3 || s_type == 10 {
        s_time = 4;
    }
    let stored_time = if time >= 2_139_062_143 {
        2_139_062_143
    } else {
        s_time as u32
    };

    world.mobs[conn].affect[su].kind = s_affect_type as u8;
    world.mobs[conn].affect[su].level = sp.affect_value as u8;
    world.mobs[conn].affect[su].time = stored_time;
    world.mobs[conn].affect[su].value = level as u16;
    if let Some(sim) = sim_soa {
        sim.set_affect_bit(conn, su);
    }

    let use_soa = world.soa.is_some();
    compute_mob_current_score(
        &mut world.mobs[conn],
        conn,
        world.users,
        world.npc_gen_resists,
        world.item_list,
        use_soa,
    );
    sync_slot_all(world, mob_pos_soa, conn);
    true
}

/// Applies or updates a periodic tick affect slot directly on world state (`SetTick`).
#[allow(clippy::too_many_arguments)]
pub fn set_tick_world(
    world: &mut DispatchWorld<'_>,
    spells: &SpellTable,
    mob_pos_soa: Option<&mut MobPosSoA>,
    sim_soa: Option<&mut SimTickSoA>,
    mob: usize,
    skill_num: i32,
    delay: i32,
    level: i32,
) -> bool {
    if mob == 0 || mob >= MAX_MOB || mob >= world.mobs.len() || skill_num < 0 || skill_num >= MAX_SPELL_LIST as i32 {
        return false;
    }
    if world.mobs[mob].mob.merchant == 1 && mob >= MAX_USER {
        return false;
    }
    let Some(sp) = spells.get(skill_num) else {
        return false;
    };
    let s_tick_type = sp.tick_type;
    if (world.mobs[mob].mob.rsv & RSV_BLOCK) != 0 && sp.aggressive != 0 {
        return false;
    }
    let slot = get_empty_affect(&world.mobs[mob], s_tick_type as u8);
    if s_tick_type <= 0 || slot < 0 || slot as usize >= MAX_AFFECT {
        return false;
    }
    let su = slot as usize;
    let mut t = (delay.wrapping_mul(sp.affect_time + 1)) / 100;
    if delay >= 500_000_000 {
        t = 500_000_000;
    }
    let mut tu = t as u32;
    if tu >= 3 && (s_tick_type == 1 || s_tick_type == 3 || s_tick_type == 10) {
        tu = 2;
    }

    world.mobs[mob].affect[su].kind = s_tick_type as u8;
    world.mobs[mob].affect[su].level = sp.tick_value as u8;
    world.mobs[mob].affect[su].time = tu;
    world.mobs[mob].affect[su].value = level as u16;
    if let Some(sim) = sim_soa {
        sim.set_affect_bit(mob, su);
    }

    let use_soa = world.soa.is_some();
    compute_mob_current_score(
        &mut world.mobs[mob],
        mob,
        world.users,
        world.npc_gen_resists,
        world.item_list,
        use_soa,
    );
    sync_slot_all(world, mob_pos_soa, mob);
    true
}
