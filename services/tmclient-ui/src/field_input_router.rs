//! Declarative hotkey, `WM_COMMAND` accelerator (`OnAccel`), 6-second transition lockout,
//! skill-belt selector, chat-size cycler, and numpad emote state table for `TMFieldScene`
//! (`client/src/scene/TMFieldScene_Input.cpp`, **Wave 11**).

/// 6000 ms input lockout window after logout/teleport/resurrect/town/whisper transitions.
pub const TRANSITION_LOCK_MS: u32 = 6000;
/// 1000 ms cooldown between NPC clicks (`m_dwNPCClickTime`).
pub const NPC_CLICK_LOCK_MS: u32 = 1000;
/// 500 ms cooldown between numpad emote / `F11` scroll packets (`m_dwKeyTime`).
pub const KEY_ACTION_COOLDOWN_MS: u32 = 500;

/// Legacy `ECHAR_MOTION` identifiers from `client/src/common/Enums.h`.
pub const MOTION_NONE: i32 = -1;
pub const MOTION_SEAT: i32 = 13;
pub const MOTION_PUNISH: i32 = 15;
pub const MOTION_SEATING: i32 = 24;
pub const MOTION_STAND03: i32 = 25;
pub const MOTION_PUNISHING: i32 = 26;
pub const MOTION_PUNEND: i32 = 27;

/// Eight transition timestamps checked at the entry of `OnCharEvent`, `OnKeyDownEvent`, and `OnMouseEvent`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldTransitionTimers {
    pub quit_game_ms: u32,
    pub last_logout_ms: u32,
    pub last_sel_server_ms: u32,
    pub last_town_ms: u32,
    pub last_resurrect_ms: u32,
    pub last_teleport_ms: u32,
    pub last_relo_ms: u32,
    pub last_whisper_ms: u32,
}

/// High-level action produced by `OnCharEvent` or `OnAccel` hotkey routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldHotkeyAction {
    None,
    BlockedByModalEnter,
    TriggerEsc,
    ToggleCameraView,
    QuickSlot(u8),
    AssignSkillShortcut(u8),
    SelectShortSkill(u8),
    CycleAutoSkill,
    CycleChatSize,
    TogglePk,
    ToggleNameLabel,
    ToggleAutoTarget,
    ToggleHelp,
    ToggleRunMode,
    FeedMount,
    UseHPotion,
    UseMPotion,
    UsePPotion,
    ToggleSkillPage,
    ToggleQuestLog,
    ToggleAutoRun,
    ToggleGuildOnOff,
    ToggleSkillPanel,
    ToggleInventory,
    ToggleCharInfo,
    ToggleMiniMap,
    ToggleParty,
    ToggleChatFocus,
    NumpadEmote(u32),
}

/// High-level action produced by `TMFieldScene::OnKeyDownEvent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKeyDownAction {
    None,
    SendWhisperTime,
    SelectInventoryTab(u8),
    ToggleQolHub,
    UseTeleportScrollF11,
    NumpadEmote(u32),
    ScrollChatUp,
    ScrollChatDown,
}

/// Returns `true` when `server_time` lies within the 6000 ms lockout of any transition timer.
///
/// Matches `dwServerTime < ts + 6000` (`u32::saturating_add`) across all 8 timers.
///
/// ```
/// use tmclient_ui::field_input_router::{FieldTransitionTimers, is_transition_input_locked};
/// let mut t = FieldTransitionTimers::default();
/// assert!(is_transition_input_locked(3000, &t));
/// assert!(!is_transition_input_locked(10_000, &t));
/// t.last_teleport_ms = 8000;
/// assert!(is_transition_input_locked(12_000, &t));
/// assert!(!is_transition_input_locked(14_000, &t));
/// ```
#[must_use]
pub const fn is_transition_input_locked(server_time: u32, t: &FieldTransitionTimers) -> bool {
    let slots = [
        t.quit_game_ms,
        t.last_logout_ms,
        t.last_sel_server_ms,
        t.last_town_ms,
        t.last_resurrect_ms,
        t.last_teleport_ms,
        t.last_relo_ms,
        t.last_whisper_ms,
    ];
    let mut i = 0;
    while i < slots.len() {
        if server_time < slots[i].wrapping_add(TRANSITION_LOCK_MS) {
            return true;
        }
        i += 1;
    }
    false
}

/// Maps `Shift + 1..0` shifted punctuation (US `^` and ABNT2 `0xA8` `'¨'`) to skill slot `0..10`.
#[must_use]
pub const fn shifted_digit_slot(ch: u8, allow_abnt2_diaeresis: bool) -> Option<u8> {
    match ch {
        b'!' => Some(0),
        b'@' => Some(1),
        b'#' => Some(2),
        b'$' => Some(3),
        b'%' => Some(4),
        b'^' => Some(5),
        0xA8 if allow_abnt2_diaeresis => Some(5),
        b'&' => Some(6),
        b'*' => Some(7),
        b'(' => Some(8),
        b')' => Some(9),
        _ => None,
    }
}

/// Resolves `0..20` skill-belt selection from `'0'..='9'` or shifted digit symbols (`OnKeyShortSkill`).
///
/// ```
/// use tmclient_ui::field_input_router::resolve_short_skill_index;
/// assert_eq!(resolve_short_skill_index(b'1', false), Some(0));
/// assert_eq!(resolve_short_skill_index(b'0', false), Some(9));
/// assert_eq!(resolve_short_skill_index(0xA8, true), Some(15));
/// ```
#[must_use]
pub const fn resolve_short_skill_index(ch: u8, belt3_visible: bool) -> Option<u8> {
    let base = if ch >= b'1' && ch <= b'9' {
        ch - b'1'
    } else if ch == b'0' {
        9
    } else {
        match shifted_digit_slot(ch, true) {
            Some(s) => s,
            None => return None,
        }
    };
    Some(if belt3_visible { base + 10 } else { base })
}

/// Routes post-`TMScene::OnCharEvent` printable hotkeys according to `TMFieldScene::OnCharEvent`.
#[must_use]
pub const fn route_char_hotkey(
    ch: u8,
    key_type: i32,
    hp_alive: bool,
    skill_panel_visible: bool,
    event_mode: bool,
) -> FieldHotkeyAction {
    if ch == 27 {
        return FieldHotkeyAction::TriggerEsc;
    }
    if ch == 9 {
        return FieldHotkeyAction::ToggleCameraView;
    }
    if key_type != 0 {
        return FieldHotkeyAction::None;
    }
    match ch {
        b'q' | b'Q' => return FieldHotkeyAction::QuickSlot(0),
        b'w' | b'W' => return FieldHotkeyAction::QuickSlot(1),
        b'e' | b'E' => return FieldHotkeyAction::QuickSlot(2),
        b'r' | b'R' => return FieldHotkeyAction::QuickSlot(3),
        b't' | b'T' => return FieldHotkeyAction::QuickSlot(4),
        _ => {}
    }
    if skill_panel_visible && let Some(slot) = shifted_digit_slot(ch, false) {
        return FieldHotkeyAction::AssignSkillShortcut(slot);
    }
    match ch {
        b'-' | b'_' => return FieldHotkeyAction::CycleAutoSkill,
        b'=' | b'+' => return FieldHotkeyAction::CycleChatSize,
        b'k' | b'K' => return FieldHotkeyAction::TogglePk,
        b'n' | b'N' if !event_mode => return FieldHotkeyAction::ToggleNameLabel,
        b'y' | b'Y' => return FieldHotkeyAction::ToggleAutoTarget,
        b'h' | b'H' => return FieldHotkeyAction::ToggleHelp,
        b'v' | b'V' => return FieldHotkeyAction::FeedMount,
        _ => {}
    }
    if hp_alive {
        match ch {
            b'z' | b'Z' => return FieldHotkeyAction::ToggleSkillPage,
            b'x' | b'X' => return FieldHotkeyAction::ToggleQuestLog,
            b']' | b'}' => return FieldHotkeyAction::ToggleAutoRun,
            b'\'' | b'"' => return FieldHotkeyAction::ToggleGuildOnOff,
            _ => {
                if let Some(slot) = resolve_short_skill_index(ch, false) {
                    return FieldHotkeyAction::SelectShortSkill(slot);
                }
            }
        }
    }
    match ch {
        b's' | b'S' => FieldHotkeyAction::ToggleSkillPanel,
        b'i' | b'I' | b'g' | b'G' => FieldHotkeyAction::ToggleInventory,
        b'c' | b'C' => FieldHotkeyAction::ToggleCharInfo,
        b'm' | b'M' => FieldHotkeyAction::ToggleMiniMap,
        b'p' | b'P' => FieldHotkeyAction::ToggleParty,
        13 => FieldHotkeyAction::ToggleChatFocus,
        _ => FieldHotkeyAction::None,
    }
}

/// Routes virtual-key `OnKeyDownEvent` actions (`VK_INSERT`, `VK_F1..=VK_F5`, `VK_F11`, numpad, `PgUp`/`PgDn`).
#[must_use]
pub const fn route_keydown_hotkey(vk: u32, chat_focused: bool) -> FieldKeyDownAction {
    match vk {
        0x2D => FieldKeyDownAction::SendWhisperTime,
        0x70..=0x73 => FieldKeyDownAction::SelectInventoryTab((vk - 0x70) as u8),
        0x74 if !chat_focused => FieldKeyDownAction::ToggleQolHub,
        0x7A => FieldKeyDownAction::UseTeleportScrollF11,
        0x60..=0x69 => FieldKeyDownAction::NumpadEmote(vk),
        0x21 => FieldKeyDownAction::ScrollChatUp,
        0x22 => FieldKeyDownAction::ScrollChatDown,
        _ => FieldKeyDownAction::None,
    }
}

/// Maps all 37 `WM_COMMAND` accelerator IDs (`40027..=40113`) in `TMFieldScene::OnAccel`.
#[must_use]
pub const fn route_accel_command(cmd_id: i32, key_type: i32, hp_alive: bool) -> FieldHotkeyAction {
    if key_type != 1 {
        return FieldHotkeyAction::None;
    }
    match cmd_id {
        40075 => return FieldHotkeyAction::AssignSkillShortcut(0),
        40076 => return FieldHotkeyAction::AssignSkillShortcut(1),
        40077 => return FieldHotkeyAction::AssignSkillShortcut(2),
        40078 => return FieldHotkeyAction::AssignSkillShortcut(3),
        40079 => return FieldHotkeyAction::AssignSkillShortcut(4),
        40080 => return FieldHotkeyAction::AssignSkillShortcut(5),
        40081 => return FieldHotkeyAction::AssignSkillShortcut(6),
        40082 => return FieldHotkeyAction::AssignSkillShortcut(7),
        40083 => return FieldHotkeyAction::AssignSkillShortcut(8),
        40074 => return FieldHotkeyAction::AssignSkillShortcut(9),
        40048 => return FieldHotkeyAction::CycleAutoSkill,
        40047 => return FieldHotkeyAction::CycleChatSize,
        40092 => return FieldHotkeyAction::TogglePk,
        40094 => return FieldHotkeyAction::ToggleNameLabel,
        40099 => return FieldHotkeyAction::ToggleAutoTarget,
        40090 => return FieldHotkeyAction::ToggleHelp,
        40097 => return FieldHotkeyAction::ToggleRunMode,
        40100 => return FieldHotkeyAction::FeedMount,
        40098 => return FieldHotkeyAction::ToggleSkillPanel,
        40091 | 40085 => return FieldHotkeyAction::ToggleInventory,
        40086 => return FieldHotkeyAction::ToggleCharInfo,
        40093 => return FieldHotkeyAction::ToggleMiniMap,
        40095 => return FieldHotkeyAction::ToggleParty,
        _ => {}
    }
    if !hp_alive {
        return FieldHotkeyAction::None;
    }
    match cmd_id {
        40103 => FieldHotkeyAction::ToggleSkillPage,
        40102 => FieldHotkeyAction::ToggleQuestLog,
        40028 => FieldHotkeyAction::ToggleAutoRun,
        40029 => FieldHotkeyAction::ToggleGuildOnOff,
        40065..=40073 => FieldHotkeyAction::SelectShortSkill((cmd_id - 40065) as u8),
        40064 => FieldHotkeyAction::SelectShortSkill(9),
        40104..=40113 => FieldHotkeyAction::NumpadEmote((96 + (cmd_id - 40104)) as u32),
        _ => FieldHotkeyAction::None,
    }
}

/// Computes next chat-list height, visible line count, and visibility for `OnKeyPlus` (`size` in `0..4`).
#[must_use]
pub const fn next_chat_list_metrics(current_size: i32, height_ratio: f32) -> (i32, f32, i32, bool) {
    let next = (current_size.wrapping_add(1)).rem_euclid(4);
    let pixel_height = ((140 * next + 60) as f32) * height_ratio;
    let visible_count = 10 * next + 5;
    (next, pixel_height, visible_count, next != 3)
}

/// Resolves numpad `VK_NUMPAD0..=VK_NUMPAD9` (`0x60..=0x69`) emote `MSG_Motion` ID (`OnKeyNumPad`).
#[must_use]
pub const fn resolve_numpad_emote_motion(
    vk: u32,
    mounted: bool,
    dead: bool,
    send_motion: i32,
    cur_motion: i32,
) -> Option<i16> {
    if vk < 0x60 || vk > 0x69 || mounted || dead || send_motion != MOTION_NONE {
        return None;
    }
    if cur_motion == MOTION_SEAT
        || cur_motion == MOTION_PUNISH
        || cur_motion == MOTION_STAND03
        || cur_motion == MOTION_PUNEND
    {
        return None;
    }
    if vk == 0x69 {
        if cur_motion == MOTION_SEATING {
            Some(MOTION_STAND03 as i16)
        } else if cur_motion == MOTION_PUNISHING {
            None
        } else {
            Some(MOTION_SEAT as i16)
        }
    } else if vk == 0x60 {
        if cur_motion == MOTION_PUNISHING {
            Some(MOTION_PUNEND as i16)
        } else if cur_motion == MOTION_SEATING {
            None
        } else {
            Some(MOTION_PUNISH as i16)
        }
    } else {
        Some((vk - 81) as i16)
    }
}
