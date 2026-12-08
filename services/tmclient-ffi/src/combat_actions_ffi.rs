//! C ABI FFI tactical action entrypoints (`AutoSkillUse`, `SkillUse`, `MobAttack`) driving `CombatArenaSoA`.

use std::slice;

use tmclient_combat::autoskill_engine::auto_skill_use_with_move;
use tmclient_combat::melee_move::mob_attack;
use tmclient_combat::skill_engine::skill_use;
use tmclient_common::assets::decode_mob_bytes;
use tmclient_common::types::HeightGridInfo;

use crate::combat_ffi::{TmCombatEntityC, TmCombatStateC};
use crate::table_cache::{with_cached_items, with_cached_spells, with_combat_scratch};

/// C-compatible side-effect bundle returned by `AutoSkillUse`, `SkillUse`, and `MobAttack`.
#[repr(C)]
pub struct TmCombatEffectsC {
    pub num_sent_pkts: i32,
    pub sent_pkt_lens: [i32; 4],
    pub sent_pkts: [[u8; 168]; 4],
    pub has_local_attack: i32,
    pub local_attack_opcode: u16,
    pub pad0: u16,
    pub local_attack_168: [u8; 168],
    pub chat_msg_index: i32,
    pub trigger_approach_route: i32,
    pub panel_msg_index: i32,
    pub try_get_item_from_ground: i32,
    pub ignore_ground_item_ret: i32,
    pub clear_target_item: i32,
    pub toggle_mix_panel: i32,
}

/// Executes `AutoSkillUse` (`mode = 0`), `SkillUse` (`mode = 1`), or `MobAttack` (`mode = 2`) in Safe Rust.
///
/// Always passes `legacy_compat = false` so all 18 latent memory/tactical bug fixes are active in production.
///
/// # Safety
/// All table, entity, heightmap, attribute, and output pointers must reference valid client buffers.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_combat_execute_tactical(
    mode: i32,
    inout_state: *mut TmCombatStateC,
    entities_ptr: *const TmCombatEntityC,
    entity_count: usize,
    party_ids_ptr: *const u32,
    party_count: usize,
    target_idx: i32,
    w_param: u32,
    aim_x: f32,
    aim_z: f32,
    server_time: u32,
    b_moving: bool,
    mob_ptr: *const u8,
    item_list_bytes: *const u8,
    spell_bytes: *const u8,
    h_pos_x: i32,
    h_pos_y: i32,
    h_width: i32,
    h_height: i32,
    hmap_ptr: *const i8,
    attr_1024x1024_ptr: *const u8,
    out_effects: *mut TmCombatEffectsC,
) -> i32 {
    if inout_state.is_null()
        || mob_ptr.is_null()
        || item_list_bytes.is_null()
        || spell_bytes.is_null()
        || hmap_ptr.is_null()
        || attr_1024x1024_ptr.is_null()
        || out_effects.is_null()
        || h_width <= 0
        || h_height <= 0
    {
        return 0;
    }

    let st = unsafe { &mut *inout_state };
    let eff = unsafe { &mut *out_effects };
    eff.num_sent_pkts = 0;
    eff.has_local_attack = 0;
    eff.local_attack_opcode = 0;
    eff.chat_msg_index = -1;
    eff.trigger_approach_route = 0;
    eff.panel_msg_index = -1;
    eff.try_get_item_from_ground = 0;
    eff.ignore_ground_item_ret = 0;
    eff.clear_target_item = 0;
    eff.toggle_mix_panel = 0;

    let attr_ref = unsafe { &*attr_1024x1024_ptr.cast::<[[u8; 1024]; 1024]>() };
    let party_slice = if party_ids_ptr.is_null() || party_count == 0 {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(party_ids_ptr, party_count) }
    };
    let mob = decode_mob_bytes(unsafe { &*mob_ptr.cast::<[u8; 1024]>() }).unwrap_or_default();
    let hgrid = HeightGridInfo {
        pos_x: h_pos_x,
        pos_y: h_pos_y,
        width: h_width,
        height: h_height,
    };
    let hmap = unsafe { slice::from_raw_parts(hmap_ptr, (h_width * h_height) as usize) };

    let (mut caster, mut scene) = st.to_rust();
    let prev_next = scene.vec_my_next;
    let prev_move_tgt = (caster.has_move_target, caster.has_move_skill_target);
    let tidx_opt = (target_idx >= 0).then_some(target_idx as usize);

    let ret = with_combat_scratch(|arena, ents| {
        ents.clear();
        if !entities_ptr.is_null() && entity_count > 0 {
            for &ce in unsafe { slice::from_raw_parts(entities_ptr, entity_count) } {
                ents.push(ce.to_rust());
            }
        }
        arena.rebuild_from_slice(ents, attr_ref);
        unsafe {
            with_cached_items(item_list_bytes, |items, soa| {
                with_cached_spells(spell_bytes, |spells| match mode {
                    0 => auto_skill_use_with_move(
                        arena,
                        party_slice,
                        &mut caster,
                        &mut scene,
                        tidx_opt,
                        [aim_x, aim_z],
                        server_time,
                        b_moving,
                        &mob,
                        items,
                        Some(soa),
                        spells,
                        hgrid,
                        hmap,
                        attr_ref,
                        false,
                        false,
                    ),
                    1 => skill_use(
                        arena,
                        party_slice,
                        &mut caster,
                        &mut scene,
                        tidx_opt,
                        [aim_x, aim_z],
                        server_time,
                        b_moving,
                        &mob,
                        items,
                        Some(soa),
                        spells,
                        hgrid,
                        hmap,
                        attr_ref,
                        false,
                        false,
                    ),
                    2 => mob_attack(
                        arena,
                        &mut caster,
                        &mut scene,
                        w_param,
                        [aim_x, aim_z],
                        server_time,
                        &mob,
                        items,
                        Some(soa),
                        hgrid,
                        hmap,
                        attr_ref,
                        false,
                        false,
                    ),
                    _ => 0,
                })
            })
        }
    });

    if scene.sent_packets.is_empty()
        && (scene.request_approach_route
            || scene.vec_my_next != prev_next
            || (!prev_move_tgt.0 && caster.has_move_target)
            || (!prev_move_tgt.1 && caster.has_move_skill_target))
    {
        eff.trigger_approach_route = 1;
    }

    for (k, pkt) in scene.sent_packets.iter().take(4).enumerate() {
        let n = pkt.len().min(168);
        eff.sent_pkts[k][..n].copy_from_slice(&pkt[..n]);
        eff.sent_pkt_lens[k] = n as i32;
        eff.num_sent_pkts = (k + 1) as i32;

        if n >= 60 {
            let opcode = u16::from_le_bytes([pkt[4], pkt[5]]);
            if matches!(opcode, 0x367 | 0x39D | 0x39E) && scene.local_packet_events.contains(&u32::from(opcode)) {
                let mut local = [0u8; 168];
                local[..n].copy_from_slice(&pkt[..n]);
                local[6..8].copy_from_slice(&scene.scene_id.to_le_bytes());
                local[47] = 1; // MSG_Attack::FlagLocal (offset 47)
                if (mob.learned_skill[0] & 0x2000_0000) != 0 {
                    local[48] |= 8; // MSG_Attack::DoubleCritical (offset 48)
                }
                eff.has_local_attack = 1;
                eff.local_attack_opcode = opcode;
                eff.local_attack_168 = local;
            }
        }
    }

    if let Some(&msg_id) = scene.chat_messages.first() {
        eff.chat_msg_index = msg_id as i32;
    }
    if let Some(panel_id) = scene.panel_msg_index {
        eff.panel_msg_index = panel_id as i32;
    }
    eff.try_get_item_from_ground = i32::from(scene.try_get_item_from_ground);
    eff.ignore_ground_item_ret = i32::from(scene.ignore_ground_item_ret);
    eff.clear_target_item = i32::from(scene.clear_target_item);
    eff.toggle_mix_panel = i32::from(scene.toggle_mix_panel);

    st.write_back(&caster, &scene);
    ret
}
