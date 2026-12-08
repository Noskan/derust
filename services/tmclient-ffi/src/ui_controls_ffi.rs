//! C ABI FFI entrypoints for `AddSpecial`/`AddScore`, `InvPage`/`CargoPage`, `Rps*`,
//! `GuildOnOff`, `PlayerMenu642/863`, and `OnMsgBoxEvent` `case 84` (`Wave 6 / Frente 2`).
//!
//! Eliminates **Latent Bugs #14 and #16** (`m_pPGTOver` null crash in `PlayerMenu642` and
//! `CurrentScore.Special[11]` OOB read in `OnMsgBoxEvent` `case 84`).

use std::slice;

use tmclient_common::combat::{get_mana_spent, is_valid_skill};
use tmclient_ui::controls_dispatch::{eval_add_score, eval_cargo_page, eval_guild_onoff, eval_inv_page, eval_rps};
use tmclient_ui::hud_score::compute_mastery_caps;
use tmclient_ui::player_menu::{PeerSnapshot, PlayerMenuContext, eval_player_menu};
use tmclient_ui::wire_packets::{
    MSG_COMBINE_EXTRACAO_OPCODE, TradePacketState, encode_apply_bonus, encode_attack_one, encode_sell,
};

use crate::table_cache::with_cached_spells;

/// Evaluates `OnControl_AddSpecial1..4` (`1` = packet written to `out_pkt20`, `2` = cap reached msg 39, `0` = no-op).
///
/// # Safety
/// `learned2_ptr` must point to `2` `u32`s and `out_pkt20` to `20` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_add_special(
    slot: usize,
    is_dead: i32,
    special_bonus: i16,
    cur_special_val: i16,
    class: u8,
    cur_level: i16,
    class_tier: i32,
    learned2_ptr: *const u32,
    my_id: u16,
    out_pkt20: *mut u8,
) -> i32 {
    if learned2_ptr.is_null() || out_pkt20.is_null() {
        return 0;
    }
    if is_dead != 0 {
        return 0;
    }
    if special_bonus <= 0 || slot >= 4 {
        return 0;
    }
    let l = unsafe { slice::from_raw_parts(learned2_ptr, 2) };
    let learned = [l[0], l[1]];
    let lvl = i32::from(cur_level);
    let cap = if slot == 0 {
        if class_tier != 2 {
            (3 * (lvl + 1) / 2).min(200)
        } else if class == 0 && is_valid_skill(205, learned) == 1 {
            280
        } else if class == 2 && is_valid_skill(233, learned) == 1 {
            230
        } else {
            200
        }
    } else {
        compute_mastery_caps(class, lvl, class_tier, learned)[slot]
    };

    if i32::from(cur_special_val) < cap {
        let pkt = encode_apply_bonus(my_id, 1, slot as i16, 0);
        unsafe { slice::from_raw_parts_mut(out_pkt20, 20).copy_from_slice(&pkt) };
        1
    } else {
        2
    }
}

/// Evaluates `OnControl_AddScore1..4` (`1` = packet written to `out_pkt20`, `0` = no-op).
///
/// # Safety
/// `out_pkt20` must point to `20` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_add_score(
    detail: i16,
    is_dead: i32,
    score_bonus: i16,
    _ctrl_held: i32,
    my_id: u16,
    out_pkt20: *mut u8,
) -> i32 {
    if out_pkt20.is_null() || !(0..4).contains(&detail) {
        return 0;
    }
    let out = eval_add_score(detail as usize, is_dead != 0, my_id, score_bonus);
    if let Some(pkt) = out.packet_20 {
        unsafe { slice::from_raw_parts_mut(out_pkt20, 20).copy_from_slice(&pkt) };
        1
    } else {
        0
    }
}

/// Evaluates `OnControl_InvPage1..4` and `OnControl_CargoPage1..3` button textures.
///
/// # Safety
/// `out_tex4` must point to `4` writable `i32`s (`3` used for cargo).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_page_buttons(
    is_cargo: i32,
    page: usize,
    bag60_idx: i16,
    bag61_idx: i16,
    out_tex4: *mut i32,
) -> i32 {
    if out_tex4.is_null() {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_tex4, 4) };
    if is_cargo != 0 {
        let tex = eval_cargo_page(page);
        dst[..3].copy_from_slice(&tex);
        page.min(2) as i32
    } else {
        let (_bags, tex) = eval_inv_page(page, bag60_idx, bag61_idx);
        dst.copy_from_slice(&tex);
        page.min(3) as i32
    }
}

/// Encodes `OnControl_Rps*` (`160`B `MSG_MessageWhisper`) or `OnControl_GuildOnOff` (`140`B `MSG_MessageChat`).
///
/// # Safety
/// `out_pkt` must point to `160` writable bytes for RPS (`mode 0..=2`) or `140` bytes for GuildOnOff (`mode == 3`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_encode_rps_or_guild(
    mode: i32,
    char_id: u16,
    has_btn: i32,
    btn_selected: i32,
    inout_guild_flag: *mut i8,
    out_pkt: *mut u8,
) -> i32 {
    if out_pkt.is_null() {
        return 0;
    }
    if (0..=2).contains(&mode) {
        let pkt = eval_rps(char_id, mode as u8);
        unsafe { slice::from_raw_parts_mut(out_pkt, 160).copy_from_slice(&pkt) };
        160
    } else if mode == 3 && !inout_guild_flag.is_null() {
        let flag = unsafe { &mut *inout_guild_flag };
        let pkt = eval_guild_onoff(char_id, if has_btn != 0 { Some(btn_selected != 0) } else { None }, flag);
        unsafe { slice::from_raw_parts_mut(out_pkt, 140).copy_from_slice(&pkt) };
        140
    } else {
        0
    }
}

/// Null-safe evaluation of `OnControl_PlayerMenu642` (`sub == 0`) and `863` (`sub == 1`),
/// preventing crashes when `m_pPGTOver == nullptr` (**Bug #14**).
///
/// # Safety
/// `out_vis16` must point to `16` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_player_submenu(
    sub: i32,
    has_my_human: i32,
    my_guild: u16,
    my_guild_level: i16,
    has_target: i32,
    target_guild: u16,
    target_guild_level: i16,
    out_vis16: *mut u8,
) -> i32 {
    if out_vis16.is_null() {
        return 0;
    }
    let dst = unsafe { &mut *out_vis16.cast::<[u8; 16]>() };
    *dst = [0; 16];
    if has_my_human == 0 && sub != 0 {
        return 0;
    }
    let peer = (has_target != 0).then_some(PeerSnapshot {
        id: 1,
        pos_x: 0,
        pos_y: 0,
        guild: target_guild,
        guild_level: target_guild_level,
        in_party: false,
    });
    let mut trade = TradePacketState::default();
    let ctx = PlayerMenuContext {
        my_id: 1,
        my_pos_x: 0,
        my_pos_y: 0,
        my_dead: false,
        my_skin_mesh_type: 1,
        my_level: 1,
        my_hp: 1,
        my_max_hp: 1,
        my_name: b"",
        my_guild,
        my_guild_level,
        my_coin: 0,
        op_id: 0,
        max_cam_len: 15.0,
        party_slot0_pending: false,
        trade_panel_visible: false,
        msgbox_visible: false,
        peer,
        op_human: None,
    };
    if sub == 0 {
        let out = eval_player_menu(642, 642, &mut trade, &ctx);
        let can_inv = has_my_human != 0 && out.show_guild_submenu_642 == Some(true);
        dst[8] = 1; // guild_drop
        dst[10] = 1; // guild_ally
        dst[11] = u8::from(can_inv); // guild_invite
        1
    } else {
        let out = eval_player_menu(863, 863, &mut trade, &ctx);
        if let Some((gi_common, gi_chiefs)) = out.show_guild_rank_863 {
            dst[12] = u8::from(gi_common);
            dst[13] = u8::from(gi_chiefs);
            dst[14] = u8::from(gi_chiefs);
            dst[15] = u8::from(gi_chiefs);
            1
        } else {
            0
        }
    }
}

/// Safe evaluation of `OnMsgBoxEvent` `case 84`, eliminating `CurrentScore.Special[11]` OOB reads
/// for non-Huntress classes (**Bug #16**) and encoding `MSG_AttackOne` (`72`B) + `MSG_Sell` (`20`B).
///
/// # Safety
/// `spell_bytes` (`248*92`B), `special4_ptr` (`4` `i16`s), `out_atk72` (`72`B), and `out_sell20` (`20`B) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_msgbox_case84(
    spell_bytes: *const u8,
    class: u8,
    save_mana: u8,
    cur_mp: i32,
    special4_ptr: *const i16,
    my_id: u16,
    next_x: i16,
    next_y: i16,
    dest_type: i16,
    dest_pos: i16,
    out_atk72: *mut u8,
    out_sell20: *mut u8,
) -> i32 {
    if spell_bytes.is_null() || special4_ptr.is_null() || out_atk72.is_null() || out_sell20.is_null() {
        return 0;
    }
    let sp4 = unsafe { slice::from_raw_parts(special4_ptr, 4) };
    let n_skill = 83 - 24 * i32::from(class);
    let slot = n_skill.div_euclid(8) + 1;
    let special = if (0..4).contains(&slot) {
        i32::from(sp4[slot as usize])
    } else {
        0
    };
    let mana = unsafe {
        with_cached_spells(spell_bytes, |spells| {
            get_mana_spent(spells, 83, i32::from(save_mana), special)
        })
    };
    if mana > cur_mp {
        return 0;
    }
    let atk = encode_attack_one(my_id, next_x, next_y, 83);
    let sell = encode_sell(MSG_COMBINE_EXTRACAO_OPCODE, my_id, 0, dest_type, dest_pos);
    unsafe {
        slice::from_raw_parts_mut(out_atk72, 72).copy_from_slice(&atk);
        slice::from_raw_parts_mut(out_sell20, 20).copy_from_slice(&sell);
    }
    1
}
