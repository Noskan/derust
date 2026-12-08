//! Pure `TMHuman::MAutoAttack` (`TMHuman_Combat.cpp:1821-2128`) physical & ranged auto-attack
//! state machine, projectile mesh parameter lookup, Huntress piercing scan, and step approach.
//!
//! Fixes two C++17 bugs in production mode (`legacy_compat = false`):
//! 1. **Oversized `168`-byte `sizeof(MSG_Attack)` frame stamped with `0x39D` (`MSG_AttackOne`)**
//!    for classes `0..=2` (`TMHuman_Combat.cpp:1985`): serializes exact `72`-byte `MSG_AttackOne`.
//! 2. **Operator-precedence bug `|| !pNode->m_usGuild`** (`TMHuman_Combat.cpp:2058`): allows
//!    Huntress piercing (`0x40`) to hit wild monsters (`m_usGuild == 0`).

use tmclient_combat::packets::{AttackPacket, OPCODE_ATTACK_ONE, OPCODE_ATTACK_TWO};
use tmclient_common::checksum::DEFAULT_HIT_RATE;
use tmclient_common::combat_mob::get_double_critical;
use tmclient_common::effects::EF_WTYPE;
use tmclient_common::raycast::get_hit_position;
use tmclient_common::world::get_distance;

use crate::auto_hunt_soa::{
    AutoHuntContext, AutoHuntState, FLAG_CASTLE_ZONE, FLAG_DIE, FLAG_HIDE, FLAG_MERCHANT, FLAG_PARTY, FLAG_PK_ZONE,
    FLAG_SHADOW, FLAG_SUMMONS, VisibleArenaSoA, VisibleHumanEntity,
};
use crate::human_route::IVec2;

/// Outcome of `TMHuman::MAutoAttack` (`0 = Rejected`, `1 = Attacked`, `2 = Approaching`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MAutoOutcome {
    Rejected,
    Attacked {
        wire_packet: Vec<u8>,
        local_packet: Vec<u8>,
    },
    Approaching(IVec2),
}

/// Resolves `(skill_index, skill_parm)` for ranged bow/crossbow/claw weapons (`TMHuman_Combat.cpp:1911-1971`).
#[must_use]
pub fn resolve_ranged_weapon_skill(ctx: &AutoHuntContext<'_>) -> (i16, i8) {
    let wtype = ctx.look_table.item_ability(&ctx.mob.equip[6], EF_WTYPE);
    let (mesh, _, _) = ctx.look_table.mesh_skin_grade(i32::from(ctx.mob.equip[6].index));
    match wtype {
        101 => (151, 0),
        102 => (152, if mesh == 872 { 1 } else { 0 }),
        103 => {
            let parm = match mesh {
                873 => 0,
                874 => 1,
                875 => 2,
                876 => 3,
                877 => 4,
                892 => 5,
                907 => 6,
                908 => 7,
                909 => 8,
                37 => 9,
                767 => 10,
                2814 => 11,
                _ => 0,
            };
            (153, parm)
        }
        104 => (104, if mesh == 879 { 1 } else { 0 }),
        _ => (-1, 0),
    }
}

fn check_pierce_candidate(
    ctx: &AutoHuntContext<'_>,
    cand: &VisibleHumanEntity,
    primary_id: u32,
    tx: i32,
    ty: i32,
    legacy_compat: bool,
) -> bool {
    if cand.id == ctx.my_id || cand.id == primary_id || cand.x != tx || cand.y != ty {
        return false;
    }
    if cand.id > 0 && cand.id < 1000 {
        if (cand.flags & FLAG_PK_ZONE) == 0 || (cand.flags & FLAG_PARTY) != 0 {
            return false;
        }
        if !ctx.pk_enabled {
            if !ctx.castle_war {
                if ctx.war_guild != cand.guild {
                    return false;
                }
            } else {
                if ctx.my_mantua > 0 && ctx.my_mantua == cand.mantua {
                    return false;
                }
                if (ctx.my_mantua == 3 && cand.id > 0 && cand.id < 1000) || (cand.mantua > 0 && cand.mantua != 4) {
                    return false;
                }
                if (cand.flags & FLAG_CASTLE_ZONE) == 0 {
                    return false;
                }
            }
        }
    } else if legacy_compat {
        if (!ctx.pk_enabled && (cand.flags & FLAG_SUMMONS) != 0 && ctx.war_guild != cand.guild && cand.guild != 0)
            || cand.guild == 0
        {
            return false;
        }
    } else if !ctx.pk_enabled && (cand.flags & FLAG_SUMMONS) != 0 && (cand.guild == 0 || ctx.war_guild != cand.guild) {
        return false;
    }
    true
}

/// Pure port of `TMHuman::MAutoAttack` (`TMHuman_Combat.cpp:1821-2128`).
pub fn evaluate_mauto_attack(
    state: &mut AutoHuntState,
    ctx: &AutoHuntContext<'_>,
    target: &VisibleHumanEntity,
    arena_soa: Option<&VisibleArenaSoA>,
    arena_aos: &[VisibleHumanEntity],
    allow_move: bool,
    legacy_compat: bool,
) -> MAutoOutcome {
    if state.human_attack_delay != 0 {
        if ctx.server_time.wrapping_sub(state.human_attack_delay) > 2000 {
            state.human_attack_delay = 0;
        }
        return MAutoOutcome::Rejected;
    }
    if target.class_id == 44 && target.head_index == 219 {
        return MAutoOutcome::Rejected;
    }
    if ctx.my_mantua != 0 && target.mantua == ctx.my_mantua {
        return MAutoOutcome::Rejected;
    }
    if (target.flags & (FLAG_DIE | FLAG_HIDE | FLAG_MERCHANT | FLAG_SUMMONS)) != 0 || ctx.my_delay_del {
        return MAutoOutcome::Rejected;
    }
    if target.id > 0 && target.id < 1000 {
        return MAutoOutcome::Rejected;
    }
    if ctx.my_merchant_nibble == 15 && ctx.my_mantua > 0 {
        return MAutoOutcome::Rejected;
    }
    if ctx.server_time < state.old_attack_time.wrapping_add(1000) {
        return MAutoOutcome::Rejected;
    }

    let spec_force = i32::from((ctx.mob.learned_skill[0] & 0x2000_0000) != 0);
    let (sx, sy) = (ctx.my_x, ctx.my_y);
    let (mut hit_tx, mut hit_ty) = (target.x, target.y);
    let dist = get_distance(sx, sy, hit_tx, hit_ty);
    let attack_range = ctx.tick_cache.map_or_else(
        || spec_force + ctx.look_table.mob_ability(ctx.mob, 27),
        |tc| tc.attack_range,
    );
    get_hit_position(sx, sy, &mut hit_tx, &mut hit_ty, ctx.height_grid, ctx.height_buf, 8);

    state.motion_index = (state.motion_index + 1) % 3;

    if !(0..=15).contains(&dist) || hit_tx == 0 || hit_ty == 0 {
        return MAutoOutcome::Rejected;
    }

    if dist <= attack_range
        && hit_tx == target.x
        && hit_ty == target.y
        && ctx.last_send_target.x == sx
        && ctx.last_send_target.y == sy
    {
        if (target.flags & FLAG_SHADOW) != 0 && target.class_id == 66 && !ctx.my_jewel_glasses {
            return MAutoOutcome::Rejected;
        }

        let (atk_px, atk_py) = if ctx.move_stop.next_x != 0 {
            (ctx.move_stop.next_x, ctx.move_stop.next_y)
        } else {
            (sx, sy)
        };
        let (skill_idx, skill_parm) = ctx
            .tick_cache
            .map_or_else(|| resolve_ranged_weapon_skill(ctx), |tc| tc.ranged_skill);
        let mut pkt = AttackPacket::new(OPCODE_ATTACK_ONE, ctx.my_id as u16, atk_px, atk_py, skill_idx);
        pkt.skill_parm = skill_parm;
        pkt.motion = (state.motion_index + 4) as i8;
        pkt.dam[0].target_id = target.id as u16;
        pkt.dam[0].damage = -2;
        pkt.progress = state.progress;
        let mut dc: i8 = 0;
        get_double_critical(&DEFAULT_HIT_RATE, ctx.mob, None, Some(&mut state.progress), &mut dc);
        pkt.double_critical = dc;
        pkt.target_x = target.x as u16;
        pkt.target_y = target.y as u16;

        let mut n_size = if legacy_compat { 168usize } else { 72usize };
        if ctx.mob.class == 3 && (ctx.mob.learned_skill[0] & 0x0020_0000) != 0 {
            pkt.opcode = OPCODE_ATTACK_TWO;
            n_size = 80;
        }

        if ctx.mob.class == 3 && (ctx.mob.learned_skill[0] & 0x40) != 0 {
            let ptx = target.x + (target.x - sx).signum();
            let pty = target.y + (target.y - sy).signum();

            let second_id = if let Some(soa) = arena_soa {
                (0..soa.len()).find_map(|idx| {
                    let cand = soa.get_entity(idx);
                    check_pierce_candidate(ctx, &cand, target.id, ptx, pty, legacy_compat).then_some(cand.id)
                })
            } else {
                arena_aos.iter().find_map(|cand| {
                    check_pierce_candidate(ctx, cand, target.id, ptx, pty, legacy_compat).then_some(cand.id)
                })
            };

            if let Some(id2) = second_id {
                pkt.dam[1].target_id = id2 as u16;
                pkt.dam[1].damage = -2;
            }
            if (ctx.mob.learned_skill[0] & 0x0020_0000) == 0 && pkt.dam[1].damage != -2 {
                pkt.opcode = OPCODE_ATTACK_ONE;
                n_size = 72;
            } else {
                pkt.opcode = OPCODE_ATTACK_TWO;
                n_size = 80;
            }
        }

        let wire_packet = pkt.to_wire_bytes(n_size);
        let mut local_pkt = pkt;
        local_pkt.header_id = ctx.scene_id;
        local_pkt.flag_local = 1;
        if (ctx.mob.learned_skill[0] & 0x2000_0000) != 0 {
            local_pkt.double_critical |= 4;
        }
        let local_packet = local_pkt.to_wire_bytes(n_size);
        state.old_attack_time = ctx.server_time;

        return MAutoOutcome::Attacked {
            wire_packet,
            local_packet,
        };
    }

    if !allow_move || ctx.shift_held {
        return MAutoOutcome::Rejected;
    }

    let (mut move_sx, mut move_sy) = (sx, sy);
    let plus_x = if sx > target.x { -1 } else { 1 };
    let plus_y = if sy > target.y { -1 } else { 1 };
    while get_distance(move_sx, move_sy, target.x, target.y) > attack_range {
        if move_sx != target.x {
            move_sx += plus_x;
        }
        if move_sy != target.y {
            move_sy += plus_y;
        }
    }

    let next = IVec2 { x: move_sx, y: move_sy };
    state.vec_my_next = next;
    MAutoOutcome::Approaching(next)
}
