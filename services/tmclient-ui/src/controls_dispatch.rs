//! Pure Safe Rust field UI control reducers for mastery/stat bonus distribution,
//! inventory/cargo/quest/help pagination, RPS minigame, guild display toggle, server channel switch,
//! and party list clicks (`TMFieldScene_Controls.cpp`).
//!
//! Player context menu actions (`OnControl_PlayerMenu*`) live in [`crate::player_menu`].

use tmclient_common::combat::{get_mana_spent, is_valid_skill};
use tmclient_common::types::{Mob, SpellEntry};

use crate::camera_preset::is_2nd_class;
use crate::hud_score::compute_mastery_caps;
use crate::wire_packets::{
    MSG_REMOVE_PARTY_OPCODE, MSG_SYS_QUIT_OPCODE, encode_apply_bonus, encode_attack_multi_heal, encode_cnf_party2,
    encode_message_chat, encode_message_whisper, encode_std_parm,
};

/// Result of clicking a mastery (`AddSpecial1..4`) or stat (`AddScore1..4`) button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddBonusOutcome {
    pub return_code: i32,
    pub packet_20: Option<[u8; 20]>,
    pub panel_notice_idx: Option<(usize, u32)>,
}

/// Evaluates `OnControl_AddSpecial1..4` (`slot` in `0..4`).
#[must_use]
pub fn eval_add_special(
    slot: usize,
    is_dead: bool,
    my_id: u16,
    mob: &Mob,
    special_bonus: i16,
    legacy_compat: bool,
) -> AddBonusOutcome {
    if is_dead {
        return AddBonusOutcome {
            return_code: 1,
            ..AddBonusOutcome::default()
        };
    }
    if special_bonus <= 0 || slot >= 4 {
        return AddBonusOutcome {
            return_code: 0,
            ..AddBonusOutcome::default()
        };
    }

    let class_tier = is_2nd_class(mob.equip[0].effects[1].value, mob.learned_skill[0]);
    let cur_level = i32::from(mob.current_score.level);
    let cap = if slot == 0 {
        if class_tier != 2 {
            let raw = 3 * (cur_level + 1) / 2;
            if legacy_compat { raw } else { raw.min(200) }
        } else if mob.class == 0 && is_valid_skill(205, mob.learned_skill) == 1 {
            280
        } else if mob.class == 2 && is_valid_skill(233, mob.learned_skill) == 1 {
            230
        } else {
            200
        }
    } else {
        compute_mastery_caps(mob.class, cur_level, class_tier, mob.learned_skill)[slot]
    };

    if i32::from(mob.current_score.special[slot]) < cap {
        AddBonusOutcome {
            return_code: 1,
            packet_20: Some(encode_apply_bonus(my_id, 1, slot as i16, 0)),
            panel_notice_idx: None,
        }
    } else {
        AddBonusOutcome {
            return_code: 1,
            packet_20: None,
            panel_notice_idx: Some((39, 2000)),
        }
    }
}

/// Evaluates `OnControl_AddScore1..4` (`slot` in `0..4`).
#[must_use]
pub fn eval_add_score(slot: usize, is_dead: bool, my_id: u16, score_bonus: i16) -> AddBonusOutcome {
    if is_dead {
        return AddBonusOutcome {
            return_code: 1,
            ..AddBonusOutcome::default()
        };
    }
    if score_bonus <= 0 || slot >= 4 {
        return AddBonusOutcome {
            return_code: 0,
            ..AddBonusOutcome::default()
        };
    }
    AddBonusOutcome {
        return_code: 1,
        packet_20: Some(encode_apply_bonus(my_id, 0, slot as i16, 0)),
        panel_notice_idx: None,
    }
}

/// Evaluates `OnControl_InvPage1..4`, returning `(jpn_bag[4], button_textures[4])`.
///
/// # Examples
///
/// ```
/// use tmclient_ui::controls_dispatch::eval_inv_page;
/// let (bags, tex) = eval_inv_page(2, 3467, 0);
/// assert_eq!(bags, [0, 0, 1, 0]);
/// assert_eq!(tex, [528, 528, 527, 549]);
/// ```
#[must_use]
pub const fn eval_inv_page(page: usize, carry_60_idx: i16, carry_61_idx: i16) -> ([i32; 4], [i32; 4]) {
    let p = if page < 4 { page } else { 0 };
    let mut bags = [0_i32; 4];
    bags[p] = 1;

    let b1 = if p == 0 { 527 } else { 528 };
    let b2 = if p == 1 { 527 } else { 528 };
    let b3 = if p == 2 {
        if carry_60_idx == 3467 { 527 } else { 548 }
    } else if carry_60_idx == 3467 {
        528
    } else {
        549
    };
    let b4 = if p == 3 {
        if carry_61_idx == 3467 { 527 } else { 548 }
    } else if carry_61_idx == 3467 {
        528
    } else {
        549
    };
    (bags, [b1, b2, b3, b4])
}

/// Evaluates `OnControl_CargoPage1..3`, returning `store_button_textures[3]`.
#[must_use]
pub const fn eval_cargo_page(page: usize) -> [i32; 3] {
    match page {
        0 => [532, 533, 535],
        1 => [531, 534, 535],
        _ => [531, 533, 536],
    }
}

/// Evaluates `OnControl_QuestButton1..4` (`[bool; 4]` tab visibility).
#[must_use]
pub const fn eval_quest_tab(tab: usize) -> [bool; 4] {
    let t = if tab < 4 { tab } else { 0 };
    let mut v = [false; 4];
    v[t] = true;
    v
}

/// Evaluates `OnControl_HelpButton1..4` (`(help_interface_vis, list1_3_vis[3], clear_unread_memo)`).
#[must_use]
pub const fn eval_help_tab(tab: usize) -> (bool, [bool; 3], bool) {
    match tab {
        0 => (true, [false, false, false], false),
        1 => (false, [true, false, false], false),
        2 => (false, [false, true, false], false),
        _ => (false, [false, false, true], true),
    }
}

/// Evaluates `OnControl_GuildOnOff`, returning the 140-byte `MSG_MessageChat` (`"guildon"` / `"guildoff"`).
pub fn eval_guild_onoff(char_id: u16, btn_selected: Option<bool>, guild_on_off: &mut i8) -> [u8; 140] {
    let turn_on = if let Some(sel) = btn_selected {
        sel
    } else {
        *guild_on_off = i8::from(*guild_on_off == 0);
        *guild_on_off == 1
    };
    encode_message_chat(char_id, if turn_on { b"guildon" } else { b"guildoff" })
}

/// Evaluates `OnControl_SysQuit`.
pub fn eval_sys_quit(my_id: u16, start_quit_time: &mut u32, server_time: u32) -> Option<[u8; 16]> {
    if *start_quit_time != 0 {
        return None;
    }
    *start_quit_time = server_time;
    Some(encode_std_parm(MSG_SYS_QUIT_OPCODE, my_id, 0))
}

/// Evaluates `OnControl_RpsRock/Paper/Scissors` (`choice`: `0` rock, `1` paper, `2` scissor).
#[must_use]
pub fn eval_rps(char_id: u16, choice: u8) -> [u8; 160] {
    let word: &[u8] = match choice {
        0 => b"rock",
        1 => b"paper",
        _ => b"scissor",
    };
    encode_message_whisper(char_id, b"_RPS_", word, 0)
}

/// Evaluates `OnControl_ServerListSelect` (`500` capacity guard).
pub fn eval_server_select(
    event_idx: u32,
    current_players: i32,
    server_time: u32,
) -> Result<(i32, u32, i8), (usize, u32)> {
    if current_players < 500 {
        Ok(((event_idx + 1) as i32, server_time, 1))
    } else {
        Err((25, 4000))
    }
}

/// Evaluates `OnControl_ChatListOpen` (`MSG_RemoveParty` when chat list is hidden).
#[must_use]
pub fn eval_chat_list_open(chat_list_panel_visible: bool, my_id: u16) -> Option<[u8; 16]> {
    if !chat_list_panel_visible {
        Some(encode_std_parm(MSG_REMOVE_PARTY_OPCODE, my_id, 0))
    } else {
        None
    }
}

/// Return tuple of [`eval_party_list_click`]: `(cnf_party_pkt, kick_modal_char_id, heal_attack_pkt, notice_idx)`.
pub type PartyClickResult = (Option<[u8; 32]>, Option<u32>, Option<[u8; 168]>, Option<usize>);

/// Evaluates `OnControl_PartyListClick` with full bounds checks on `select_short_skill` and `skill_id`
/// (fixing **Latent Bug #7** negative `-1` indexing).
#[allow(clippy::too_many_arguments)]
pub fn eval_party_list_click(
    my_id: u16,
    item_state: i32,
    item_char_id: u32,
    item_select_enable: bool,
    item_name: &[u8],
    right_button: bool,
    ctrl_held: bool,
    select_short_skill: i8,
    short_skills: &[i8; 20],
    my_sanc: i32,
    has_dilpunch: bool,
    server_time: u32,
    old_attack_time: &mut u32,
    skill_last_time: &mut [u32; 248],
    mob: &Mob,
    spells: &[SpellEntry],
    pos_x: i32,
    pos_y: i32,
    target_in_range_and_los: bool,
) -> PartyClickResult {
    if item_state == 1 && !right_button {
        return (
            Some(encode_cnf_party2(my_id, item_char_id as u16, item_name)),
            None,
            None,
            None,
        );
    }
    if ctrl_held && item_select_enable && !right_button {
        if item_char_id < 1000 {
            return (None, Some(item_char_id), None, None);
        }
        return (None, None, None, None);
    }
    if !right_button || !(0..20).contains(&select_short_skill) {
        return (None, None, None, None);
    }
    let raw_u = short_skills[select_short_skill as usize] as u8;
    if raw_u >= 248 {
        return (None, None, None, None);
    }
    let skill_id = i32::from(if raw_u > 104 { raw_u.wrapping_add(95) } else { raw_u });
    if !(0..248).contains(&skill_id) {
        return (None, None, None, None);
    }
    let sk_idx = skill_id as usize;
    let mut delay = spells.get(sk_idx).map_or(1, |sp| sp.delay);
    if my_sanc >= 9 && delay >= 2 {
        delay -= 1;
    }
    if has_dilpunch {
        delay -= 1;
    }
    delay = delay.max(1);
    if server_time < skill_last_time[sk_idx].saturating_add(1000 * (delay as u32)) {
        return (None, None, None, None);
    }

    let mut special = i32::from(mob.current_score.level);
    if skill_id < 96 {
        let cls_id = skill_id - 24 * i32::from(mob.class);
        let sp_slot = cls_id.div_euclid(8) + 1;
        if (0..4).contains(&sp_slot) {
            special = i32::from(mob.current_score.special[sp_slot as usize]);
        }
    }
    if get_mana_spent(spells, skill_id, i32::from(mob.save_mana), special) > mob.current_score.mp {
        return (None, None, None, Some(30));
    }
    if server_time > old_attack_time.saturating_add(1000) && skill_id == 42 && item_char_id == u32::from(my_id) {
        return (None, None, None, Some(40));
    }
    if server_time > old_attack_time.saturating_add(1000)
        && matches!(skill_id, 13 | 25 | 27 | 42 | 43 | 44 | 45)
        && (skill_id == 42 || target_in_range_and_los)
    {
        *old_attack_time = server_time;
        skill_last_time[sk_idx] = server_time;
        let pkt = encode_attack_multi_heal(my_id, pos_x as i16, pos_y as i16, skill_id as i16, item_char_id as u16);
        return (None, None, Some(pkt), None);
    }
    (None, None, None, None)
}
