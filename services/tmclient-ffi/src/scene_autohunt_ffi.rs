//! C ABI FFI entrypoints for `TMFieldScene::GameAuto` upkeep (`O(1)` `u128` auto-buff mask,
//! bounds-checked `nMountMaxHp`) and `TMHuman::MAutoAttack` (`VisibleArenaSoA`, exact `72`B
//! `MSG_AttackOne`, and wild-mob piercing) (`Wave 5 / Frente 1`, `legacy_compat = false`).

use std::slice;

use tmclient_combat::packets::MoveStopState;
use tmclient_common::assets::decode_mob_bytes;
use tmclient_common::types::{HeightGridInfo, Mob, SpellEntry};
use tmclient_scene::auto_hunt_soa::{
    AutoHuntAction, AutoHuntContext, AutoHuntState, VisibleHumanEntity, step_game_auto_upkeep,
};
use tmclient_scene::human_affects::AffectEntry;
use tmclient_scene::human_mount::resolve_gameauto_mount_max_hp;
use tmclient_scene::human_route::IVec2;
use tmclient_scene::item_look_soa::LookTableView;
use tmclient_scene::mauto_attack::{MAutoOutcome, evaluate_mauto_attack};

use crate::table_cache::{with_cached_look_view, with_cached_spells, with_visible_arena_scratch};

/// C-compatible persistent Combat Control (`C.C`) and `MAutoAttack` state.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TmAutoHuntStateC {
    pub game_auto_mode: i32,
    pub hp_pct_threshold: i32,
    pub mount_pct_threshold: i32,
    pub auto_hp_mp_mode: i32,
    pub position_mode: i32,
    pub anchor_x: i32,
    pub anchor_y: i32,
    pub auto_target_id: u32,
    pub scene_attack_delay: u32,
    pub human_attack_delay: u32,
    pub old_attack_time: u32,
    pub progress: u16,
    pub motion_index: u8,
    pub pad0: u8,
    pub skill_belt_switch: i32,
    pub vec_my_next_x: i32,
    pub vec_my_next_y: i32,
}

/// C-compatible per-tick context for `GameAuto` upkeep and `MAutoAttack`.
#[repr(C)]
pub struct TmAutoHuntCtxC {
    pub my_id: u32,
    pub scene_id: u16,
    pub war_guild: u16,
    pub my_x: i32,
    pub my_y: i32,
    pub last_send_target_x: i32,
    pub last_send_target_y: i32,
    pub move_stop_next_x: i32,
    pub move_stop_next_y: i32,
    pub my_motion: i32,
    pub server_time: u32,
    pub my_mantua: i8,
    pub my_merchant_nibble: u8,
    pub my_hide: u8,
    pub my_die: u8,
    pub my_delay_del: u8,
    pub my_skill_black: u8,
    pub my_jewel_glasses: u8,
    pub my_in_town: u8,
    pub has_pending_transition: u8,
    pub pk_enabled: u8,
    pub castle_war: u8,
    pub shift_held: u8,
    pub short_skills: [i8; 20],
    pub skill_last_time: [u32; 248],
    pub my_affects: [AffectEntry; 32],
}

/// Bounds-checked `nMountMaxHp` for `TMFieldScene::GameAuto` (`0` instead of OOB read on newer mounts).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_scene_gameauto_mount_max_hp(equip14_idx: i16) -> i32 {
    resolve_gameauto_mount_max_hp(equip14_idx, false)
}

/// Evaluates `TMFieldScene::GameAuto` upkeep (potions, mount feed, `O(1)` `u128` auto-buff rotation),
/// returning `0 = ContinueToCombat`, `1 = StopTick`, `2 = FeedMount`, `3 = UseHpPotion`,
/// `4 = UseMpPotion`, `5 = CastBuffSlot(*out_slot)`.
///
/// # Safety
/// All state, context, mob (`1024`B), item table (`6500*140`B), and spell (`248*92`B) pointers must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_gameauto_upkeep(
    inout_state: *mut TmAutoHuntStateC,
    ctx_ptr: *const TmAutoHuntCtxC,
    mob_ptr: *const u8,
    item_list_bytes: *const u8,
    spell_bytes: *const u8,
    skip_potions: u8,
    out_slot: *mut u8,
) -> i32 {
    if inout_state.is_null()
        || ctx_ptr.is_null()
        || mob_ptr.is_null()
        || item_list_bytes.is_null()
        || spell_bytes.is_null()
    {
        return 1;
    }
    let cst = unsafe { &mut *inout_state };
    let cctx = unsafe { &*ctx_ptr };
    let mut mob = decode_mob_bytes(unsafe { &*mob_ptr.cast::<[u8; 1024]>() }).unwrap_or_default();
    if skip_potions != 0 {
        mob.current_score.hp = mob.current_score.max_hp;
        mob.current_score.mp = mob.current_score.max_mp;
        mob.equip[14] = tmclient_common::types::Item::empty();
    }
    let mut st = to_rust_auto_state(cst);
    let act = unsafe {
        with_cached_look_view(item_list_bytes, |look_table| {
            with_cached_spells(spell_bytes, |spells| {
                let empty_grid = HeightGridInfo {
                    pos_x: 0,
                    pos_y: 0,
                    width: 0,
                    height: 0,
                };
                let rctx = build_rust_auto_ctx(cctx, &mob, look_table, spells, empty_grid, &[]);
                step_game_auto_upkeep(&mut st, &rctx, true, false)
            })
        })
    };
    write_back_auto_state(cst, &st);
    match act {
        None => 0,
        Some(AutoHuntAction::None) => 1,
        Some(AutoHuntAction::FeedMount) => 2,
        Some(AutoHuntAction::UseHpPotion) => 3,
        Some(AutoHuntAction::UseMpPotion) => 4,
        Some(AutoHuntAction::CastBuffSlot(s)) => {
            if !out_slot.is_null() {
                unsafe { *out_slot = s };
            }
            5
        }
        Some(_) => 1,
    }
}

/// Evaluates `TMHuman::MAutoAttack` (`legacy_compat = false`: exact `72`B `MSG_AttackOne` & wild-mob piercing),
/// returning `0` (`Rejected`), `1` (`Attacked`: writes `out_wire168` + `out_local168`), or `2` (`Approaching`).
///
/// # Safety
/// All state, context, target, entity array, mob, item table, heightmap, and output pointers must be valid.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_mauto_attack(
    inout_state: *mut TmAutoHuntStateC,
    ctx_ptr: *const TmAutoHuntCtxC,
    target_ptr: *const VisibleHumanEntity,
    entities_ptr: *const VisibleHumanEntity,
    entity_count: usize,
    allow_move: u8,
    mob_ptr: *const u8,
    item_list_bytes: *const u8,
    h_pos_x: i32,
    h_pos_y: i32,
    h_width: i32,
    h_height: i32,
    hmap_ptr: *const i8,
    out_wire168: *mut u8,
    out_wire_len: *mut i32,
    out_local168: *mut u8,
) -> i32 {
    if inout_state.is_null()
        || ctx_ptr.is_null()
        || target_ptr.is_null()
        || mob_ptr.is_null()
        || item_list_bytes.is_null()
        || hmap_ptr.is_null()
        || out_wire168.is_null()
        || out_wire_len.is_null()
        || out_local168.is_null()
        || h_width <= 0
        || h_height <= 0
    {
        return 0;
    }
    let cst = unsafe { &mut *inout_state };
    let cctx = unsafe { &*ctx_ptr };
    let target = unsafe { *target_ptr };
    let ents = if entities_ptr.is_null() || entity_count == 0 {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(entities_ptr, entity_count) }
    };
    let mob = decode_mob_bytes(unsafe { &*mob_ptr.cast::<[u8; 1024]>() }).unwrap_or_default();
    let grid = HeightGridInfo {
        pos_x: h_pos_x,
        pos_y: h_pos_y,
        width: h_width,
        height: h_height,
    };
    let hmap = unsafe { slice::from_raw_parts(hmap_ptr, (h_width * h_height) as usize) };
    let mut st = to_rust_auto_state(cst);

    let outcome = with_visible_arena_scratch(|arena_soa| {
        arena_soa.load_from_slice(ents);
        unsafe {
            with_cached_look_view(item_list_bytes, |look_table| {
                let rctx = build_rust_auto_ctx(cctx, &mob, look_table, &[], grid, hmap);
                evaluate_mauto_attack(&mut st, &rctx, &target, Some(arena_soa), ents, allow_move != 0, false)
            })
        }
    });
    write_back_auto_state(cst, &st);
    match outcome {
        MAutoOutcome::Rejected => 0,
        MAutoOutcome::Attacked {
            wire_packet,
            local_packet,
        } => {
            let n = wire_packet.len().min(168);
            let wdst = unsafe { slice::from_raw_parts_mut(out_wire168, 168) };
            let ldst = unsafe { slice::from_raw_parts_mut(out_local168, 168) };
            wdst.fill(0);
            ldst.fill(0);
            wdst[..n].copy_from_slice(&wire_packet[..n]);
            ldst[..n].copy_from_slice(&local_packet[..n]);
            unsafe { *out_wire_len = n as i32 };
            1
        }
        MAutoOutcome::Approaching(_) => 2,
    }
}

fn to_rust_auto_state(c: &TmAutoHuntStateC) -> AutoHuntState {
    AutoHuntState {
        game_auto_mode: c.game_auto_mode,
        hp_pct_threshold: c.hp_pct_threshold,
        mount_pct_threshold: c.mount_pct_threshold,
        auto_hp_mp_mode: c.auto_hp_mp_mode,
        position_mode: c.position_mode,
        anchor: IVec2 {
            x: c.anchor_x,
            y: c.anchor_y,
        },
        auto_target_id: c.auto_target_id,
        scene_attack_delay: c.scene_attack_delay,
        human_attack_delay: c.human_attack_delay,
        old_attack_time: c.old_attack_time,
        progress: c.progress,
        motion_index: c.motion_index,
        skill_belt_switch: c.skill_belt_switch,
        vec_my_next: IVec2 {
            x: c.vec_my_next_x,
            y: c.vec_my_next_y,
        },
    }
}

fn write_back_auto_state(c: &mut TmAutoHuntStateC, s: &AutoHuntState) {
    c.anchor_x = s.anchor.x;
    c.anchor_y = s.anchor.y;
    c.auto_target_id = s.auto_target_id;
    c.scene_attack_delay = s.scene_attack_delay;
    c.human_attack_delay = s.human_attack_delay;
    c.old_attack_time = s.old_attack_time;
    c.progress = s.progress;
    c.motion_index = s.motion_index;
    c.skill_belt_switch = s.skill_belt_switch;
    c.vec_my_next_x = s.vec_my_next.x;
    c.vec_my_next_y = s.vec_my_next.y;
}

fn build_rust_auto_ctx<'a>(
    c: &'a TmAutoHuntCtxC,
    mob: &'a Mob,
    look_table: LookTableView<'a>,
    spells: &'a [SpellEntry],
    height_grid: HeightGridInfo,
    height_buf: &'a [i8],
) -> AutoHuntContext<'a> {
    AutoHuntContext {
        my_id: c.my_id,
        scene_id: c.scene_id,
        my_x: c.my_x,
        my_y: c.my_y,
        last_send_target: IVec2 {
            x: c.last_send_target_x,
            y: c.last_send_target_y,
        },
        move_stop: MoveStopState {
            next_x: c.move_stop_next_x,
            next_y: c.move_stop_next_y,
            ..MoveStopState::default()
        },
        my_mantua: c.my_mantua,
        my_merchant_nibble: c.my_merchant_nibble,
        my_hide: c.my_hide != 0,
        my_die: c.my_die != 0,
        my_delay_del: c.my_delay_del != 0,
        my_skill_black: c.my_skill_black != 0,
        my_jewel_glasses: c.my_jewel_glasses != 0,
        my_in_town: c.my_in_town != 0,
        my_motion: c.my_motion,
        has_pending_transition: c.has_pending_transition != 0,
        pk_enabled: c.pk_enabled != 0,
        castle_war: c.castle_war != 0,
        war_guild: c.war_guild,
        shift_held: c.shift_held != 0,
        server_time: c.server_time,
        short_skills: &c.short_skills,
        skill_last_time: &c.skill_last_time,
        my_affects: &c.my_affects,
        mob,
        look_table,
        spells,
        height_grid,
        height_buf,
        tick_cache: None,
    }
}
