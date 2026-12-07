//! Workload 5 (`GameAuto` + `MAutoAttack` + `GetRoute` SoA arena simulation) for
//! [`crate::workload::run_seed`].

use tmclient_combat::packets::{MoveStopState, OPCODE_ATTACK_ONE};
use tmclient_common::types::{HeightGridInfo, Mob};
use tmclient_common::world::get_distance;

use crate::auto_hunt_soa::{
    AutoHuntAction, AutoHuntContext, AutoHuntState, AutoHuntTickCache, FLAG_DIE, FLAG_HIDE, FLAG_MERCHANT,
    FLAG_PK_ZONE, FLAG_SHADOW, FLAG_SUMMONS, VisibleHumanEntity,
};
use crate::game_auto_loop::step_game_auto_full;
use crate::human_affects::{AffectEntry, build_active_buff_skill_mask};
use crate::human_get_route::{GetRouteState, OccupiedTile, plan_get_route};
use crate::human_route::{IVec2, Vec2f};
use crate::item_look_soa::LookTableView;
use crate::mauto_attack::resolve_ranged_weapon_skill;
use crate::workload::{FnvHash, Lcg, Wave5Assets, Wave5Rig};

const BUFF_SKILLS: [i8; 12] = [3, 5, 9, 11, 37, 41, 43, 44, 53, 56, 64, 71];

/// Workload 5: 24-entity visible arena `GameAuto` + `MAutoAttack` + `GetRoute` x 12 ticks.
#[allow(clippy::too_many_arguments)]
pub fn run_workload5_gameauto(
    seed: u32,
    rng: &mut Lcg,
    h: &mut FnvHash,
    rig: &mut Wave5Rig,
    assets: &mut Wave5Assets,
    grid: HeightGridInfo,
    scalar_mode: bool,
    legacy_compat: bool,
) {
    rig.sent_packets.clear();
    rig.local_events.clear();

    let anchor_x = 2120 + rng.range(-15, 15);
    let anchor_y = 2120 + rng.range(-15, 15);
    assets.attr_map[((anchor_y / 4) as usize) * 1024 + ((anchor_x / 4) as usize)] &= !1u8;
    let look_table = if scalar_mode {
        LookTableView::Aos(&assets.items)
    } else {
        LookTableView::Soa(&assets.look_soa, &assets.item_soa)
    };

    let mut mob = Mob {
        class: rng.range(0, 3) as u8,
        ..Mob::default()
    };
    if mob.class == 3 {
        let hf = rng.range(0, 3);
        if (hf & 1) != 0 {
            mob.learned_skill[0] |= 0x0020_0000;
        }
        if (hf & 2) != 0 {
            mob.learned_skill[0] |= 0x40;
        }
    }
    if rng.range(0, 2) == 0 {
        mob.learned_skill[0] |= 0x2000_0000;
    }
    mob.critical = rng.range(0, 80) as u8;
    mob.current_score.hp = 8000;
    mob.current_score.max_hp = 10_000;
    mob.current_score.mp = 6000;
    mob.current_score.max_mp = 8000;
    mob.current_score.attack_run = 45;
    mob.current_score.special = [0, 100, 100, 100];
    let wp = rng.range(0, (assets.weapon_items.len() - 1) as i32) as usize;
    mob.equip[6].index = assets.weapon_items[wp];
    mob.equip[14].index = 2370;
    mob.equip[14].effects[0].value = 90;
    mob.equip[14].effects[1].value = 20;

    let mut short_skills = [-1i8; 20];
    let num_buffs = rng.range(0, 2) as usize;
    for slot in short_skills.iter_mut().take(num_buffs) {
        *slot = BUFF_SKILLS[rng.range(0, 11) as usize];
    }

    let mut arena_aos = [VisibleHumanEntity::default(); 24];
    for (i, node) in arena_aos.iter_mut().enumerate() {
        let id = if i < 4 { (200 + i) as u32 } else { (1200 + i) as u32 };
        let dx = rng.range(-11, 11);
        let dy = rng.range(-11, 11);
        let nx = (anchor_x + dx).clamp(2010, 2240);
        let ny = (anchor_y + dy).clamp(2010, 2240);
        let die = rng.range(0, 5) == 0;
        let hide = rng.range(0, 7) == 0;
        let summons = rng.range(0, 8) == 0;
        let cls = if rng.range(0, 12) == 0 { 66 } else { rng.range(1, 45) };
        let shadow = cls == 66 && rng.range(0, 1) == 1;
        let head = if rng.range(0, 10) == 0 { 54 } else { 1 };
        let guild = rng.range(0, 2) as u16;
        let pk_zone = (assets.attr_map[((ny / 4) as usize) * 1024 + ((nx / 4) as usize)] & 0x40) != 0;

        let mut flags = 0u8;
        if die {
            flags |= FLAG_DIE;
        }
        if hide {
            flags |= FLAG_HIDE;
        }
        if shadow {
            flags |= FLAG_SHADOW;
        }
        if summons {
            flags |= FLAG_SUMMONS;
        }
        if head == 54 {
            flags |= FLAG_MERCHANT;
        }
        if pk_zone {
            flags |= FLAG_PK_ZONE;
        }
        *node = VisibleHumanEntity {
            id,
            x: nx,
            y: ny,
            class_id: cls,
            head_index: head,
            guild,
            mantua: 0,
            flags,
        };
    }

    let mut state = AutoHuntState {
        game_auto_mode: if seed % 4 == 3 { 2 } else { 1 },
        hp_pct_threshold: 50,
        mount_pct_threshold: 40,
        position_mode: (seed % 3) as i32,
        anchor: IVec2 {
            x: anchor_x,
            y: anchor_y,
        },
        progress: (1 + (seed % 500)) as u16,
        motion_index: rig.motion_index,
        vec_my_next: rig.vec_my_next,
        ..AutoHuntState::default()
    };

    let mut server_time = 100_000u32.wrapping_add(seed.wrapping_mul(17));
    let mut skill_last_time = [0u32; 248];
    let my_affects = [AffectEntry::default(); 32];
    let my_pos = Vec2f {
        x: (anchor_x as f32) + 0.5,
        y: (anchor_y as f32) + 0.5,
    };
    let mut my_max_speed = 4.0f32;
    let mut my_route_bytes = [0u8; 48];
    let mut my_route_table = [my_pos; 48];
    let mut last_send_target = IVec2 {
        x: anchor_x,
        y: anchor_y,
    };
    let (mut last_move_stop, mut old_move_pkt_time) = (0i8, 0u32);
    let mut move_stop = MoveStopState::default();
    let (mut feed_cnt, mut hp_cnt, mut mp_cnt, mut buff_cnt, mut autoskill_cnt) = (0i32, 0i32, 0i32, 0i32, 0i32);

    if !scalar_mode {
        rig.arena_soa.load_from_slice(&arena_aos);
    }

    for tick in 0..12u32 {
        server_time = server_time.wrapping_add(1100);
        mob.current_score.hp = if tick == 3 { 3200 } else { 8500 };

        let soa_opt = if scalar_mode { None } else { Some(&rig.arena_soa) };
        let mut ctx = AutoHuntContext {
            my_id: 100,
            scene_id: 100,
            my_x: anchor_x,
            my_y: anchor_y,
            last_send_target,
            move_stop,
            my_mantua: 0,
            my_merchant_nibble: 0,
            my_hide: false,
            my_die: false,
            my_delay_del: false,
            my_skill_black: false,
            my_jewel_glasses: false,
            my_in_town: false,
            my_motion: 0,
            has_pending_transition: false,
            pk_enabled: (seed & 1) != 0,
            castle_war: false,
            war_guild: 0,
            shift_held: false,
            server_time,
            short_skills: &short_skills,
            skill_last_time: &skill_last_time,
            my_affects: &my_affects,
            mob: &mob,
            look_table,
            spells: &assets.spells,
            height_grid: grid,
            height_buf: &assets.height_patch,
            tick_cache: None,
        };
        if !scalar_mode {
            let sf = i32::from((mob.learned_skill[0] & 0x2000_0000) != 0);
            ctx.tick_cache = Some(AutoHuntTickCache {
                attack_range: sf + look_table.mob_ability(&mob, 27),
                ranged_skill: resolve_ranged_weapon_skill(&ctx),
                active_buff_mask: build_active_buff_skill_mask(&my_affects),
            });
        }

        let action = step_game_auto_full(
            &mut state,
            &ctx,
            soa_opt,
            &arena_aos,
            |st, cand, allow_move| {
                autoskill_cnt += 1;
                if (cand.flags & (FLAG_DIE | FLAG_HIDE | FLAG_MERCHANT | FLAG_SUMMONS)) != 0
                    || (cand.id > 0 && cand.id < 1000)
                {
                    return 0;
                }
                if get_distance(anchor_x, anchor_y, cand.x, cand.y) <= 6 {
                    st.old_attack_time = server_time;
                    1
                } else if allow_move {
                    st.vec_my_next = IVec2 { x: cand.x, y: cand.y };
                    2
                } else {
                    0
                }
            },
            legacy_compat,
        );

        match action {
            AutoHuntAction::FeedMount => feed_cnt += 1,
            AutoHuntAction::UseHpPotion => hp_cnt += 1,
            AutoHuntAction::UseMpPotion => mp_cnt += 1,
            AutoHuntAction::CastBuffSlot(sl) => {
                let sk = short_skills[sl as usize];
                if sk >= 0 {
                    skill_last_time[sk as usize] = server_time;
                    buff_cnt += 1;
                }
            }
            AutoHuntAction::PhysicalAttack { wire_packet, .. } => {
                rig.sent_packets.push(wire_packet);
                rig.local_events.push(u32::from(OPCODE_ATTACK_ONE));
            }
            AutoHuntAction::MoveTowards { next_pos, .. } | AutoHuntAction::ReturnToAnchor(next_pos) => {
                let mut occ = [OccupiedTile::default(); 24];
                for (k, e) in arena_aos.iter().enumerate() {
                    occ[k] = OccupiedTile {
                        x: e.x,
                        y: e.y,
                        alive: (e.flags & FLAG_DIE) == 0,
                    };
                }
                if matches!(action, AutoHuntAction::ReturnToAnchor(_)) {
                    let me_score = tmclient_common::types::Score::default();
                    my_max_speed = tmclient_common::combat::get_speed(&me_score) as f32;
                    rig.my_human_speed = my_max_speed as i32;
                }
                let mut gr = GetRouteState {
                    entity_id: 100,
                    is_my_human: true,
                    scene_type: 3,
                    pos: my_pos,
                    max_speed: my_max_speed,
                    my_human_speed: rig.my_human_speed,
                    progress_rate: 0.0,
                    last_route_index: 0,
                    route_bytes: &mut my_route_bytes,
                    route_table: &mut my_route_table,
                    cur_target_pos: IVec2::default(),
                    last_send_target_pos: &mut last_send_target,
                    last_move_stop: &mut last_move_stop,
                    old_move_packet_time: &mut old_move_pkt_time,
                    vec_my_next: &mut state.vec_my_next,
                    move_stop: &mut move_stop,
                    last_stop_opcode: &mut rig.last_stop_opcode,
                };
                let gout = plan_get_route(
                    &mut gr,
                    next_pos,
                    0,
                    server_time,
                    false,
                    grid,
                    &assets.height_patch,
                    &occ,
                    |wx, wy| {
                        let (lx, ly) = (wx - 2000, wy - 2000);
                        if (0..256).contains(&lx) && (0..256).contains(&ly) {
                            i32::from(assets.height_patch[(ly as usize) * 256 + (lx as usize)])
                        } else {
                            0
                        }
                    },
                    legacy_compat,
                );
                if let Some(pkt) = gout.wire_packet {
                    rig.sent_packets.push(pkt.to_vec());
                }
            }
            AutoHuntAction::None => {}
        }

        h.u32(state.auto_target_id);
        for v in [state.vec_my_next.x, state.vec_my_next.y, state.anchor.x, state.anchor.y] {
            h.i32(v);
        }
        h.u16(state.progress);
        for v in [feed_cnt, hp_cnt, mp_cnt, buff_cnt, autoskill_cnt] {
            h.i32(v);
        }
        h.u32(rig.sent_packets.len() as u32);
        for pkt in &rig.sent_packets {
            h.u32(pkt.len() as u32);
            h.bytes(pkt);
        }
        rig.sent_packets.clear();

        if state.auto_target_id != 0 && tick % 3 == 2 {
            for e in &mut arena_aos {
                if e.id == state.auto_target_id {
                    e.flags |= FLAG_DIE;
                }
            }
            if !scalar_mode {
                rig.arena_soa.mark_dead(state.auto_target_id);
            }
        }
    }

    rig.motion_index = state.motion_index;
    rig.vec_my_next = state.vec_my_next;
    h.u32(rig.local_events.len() as u32);
    for &ev in &rig.local_events {
        h.u32(ev);
    }
}
