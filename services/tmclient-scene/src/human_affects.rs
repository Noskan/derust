//! Pure status affect bitmask decoder (`TMHuman::CheckAffect`, `OnPacketUpdateAffect`),
//! `u128` active-skill bitmask for `O(1)` `GameAuto` buff queries, HUD timer formatter
//! (`TMFieldScene::GetTimeString`), and icon blink cadence (`TMFieldScene::Affect_Main`).
//!
//! Fixes the sticky `m_DilpunchJewel` bug (`TMHuman_Combat.cpp:1653`) where `CheckAffect`
//! reset 33 status flags at entry without clearing `m_DilpunchJewel`, leaving skill cooldowns
//! permanently skewed after affect type `8` expired.
//!
//! # Examples
//!
//! ```
//! use tmclient_scene::human_affects::{AffectEntry, HumanAffectFlags, evaluate_check_affect};
//!
//! let mut us_affect = [0u16; 32];
//! let mut st_affect = [AffectEntry::default(); 32];
//! us_affect[0] = (8u16 << 8) | 1;
//! st_affect[0] = AffectEntry { affect_type: 8, level: 0, value: 1, time: 50 };
//!
//! let mut flags = HumanAffectFlags::default();
//! evaluate_check_affect(&us_affect, &st_affect, 0, 1, 1, 0, 0, &mut flags, false);
//! assert_eq!(flags.dilpunch_jewel, 1);
//!
//! // Once affect type 8 expires, production mode clears `dilpunch_jewel` back to 0:
//! us_affect[0] = 0;
//! st_affect[0] = AffectEntry::default();
//! evaluate_check_affect(&us_affect, &st_affect, 0, 1, 1, 0, 0, &mut flags, false);
//! assert_eq!(flags.dilpunch_jewel, 0);
//! ```

use tmclient_inventory::cp1252_fmt::{FmtArg, InlineText, MessageTableView, c_snprintf};

use crate::item_look_soa::affect_skill_type_at;

/// 8-byte `STRUCT_AFFECT` entry (`Type@0: u8`, `Level@1: u8`, `Value@2..4: u16`, `Time@4..8: u32`)
/// matching `shared/protocol/GameStructs.h:77-83` and `tmsrv-core::packets::send_packets_state::encode_send_affect`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct AffectEntry {
    /// Affect category (`Type`, `u8`).
    pub affect_type: u8,
    /// Server-side affect level / skill value (`Level`, `u8`).
    pub level: u8,
    /// Affect magnitude or type-8 jewel bitfield (`Value`, `u16`).
    pub value: u16,
    /// Remaining ticks or YMD calendar stamp (`Time`, `u32`).
    pub time: u32,
}

/// All 35 status flags, 5 jewel flags, and weapon-swing flags computed by `CheckAffect`
/// and `OnPacketUpdateAffect`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct HumanAffectFlags {
    pub poison: i8,
    pub haste: i8,
    pub assert_flag: i8,
    pub freeze: i8,
    pub slow_slash: i8,
    pub power_up: i8,
    pub speed_up: i8,
    pub speed_down: i8,
    pub shield: i8,
    pub cancel: i8,
    pub aurora: i8,
    pub weapon: i8,
    pub skill_amp: i8,
    pub lighten: i8,
    pub waste: i8,
    pub protector: i8,
    pub enchant: i8,
    pub shadow: i8,
    pub life_drain: i8,
    pub dodge: i8,
    pub hunters_vision: i8,
    pub over_exp: i8,
    pub god_cos: i8,
    pub mana_control: i8,
    pub immunity: i8,
    pub armor_class: i8,
    pub coin_armor: i8,
    pub elimental: i8,
    pub cant_move: i8,
    pub critical_armor: i8,
    pub soul: i8,
    pub cant_attk: i8,
    pub shield2: i8,
    pub avatar: i8,
    pub dilpunch_jewel: i8,
    pub moonlight_jewel: i8,
    pub jewel_glasses: i8,
    pub blood_jewel: i8,
    pub red_jewel: i8,
    pub skill_black: i32,
    pub swing_hand_effect: i32,
    pub swing_magic_right: i8,
    pub swing_magic_left: i8,
}

/// Pure port of `TMHuman::CheckAffect` (`TMHuman_Combat.cpp:1581-1796`).
///
/// Preserves incoming `flags.speed_up` (which `CheckAffect` reads at line `1764` after setting
/// `m_cSpeedUp = 0` at line `1595`) and retains `flags.dodge` for `class_id == 34` or
/// `(class_id == 21 && face_mesh == 10)`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_check_affect(
    us_affect: &[u16; 32],
    st_affect: &[AffectEntry; 32],
    class_id: i32,
    face_mesh: i16,
    left_index: i16,
    right_index: i16,
    has_shield: i8,
    flags: &mut HumanAffectFlags,
    legacy_compat: bool,
) {
    let keep_dodge = if class_id == 34 || (class_id == 21 && face_mesh == 10) {
        flags.dodge
    } else {
        0
    };
    let keep_dilpunch = if legacy_compat { flags.dilpunch_jewel } else { 0 };
    let keep_moon = flags.moonlight_jewel;
    let keep_glasses = flags.jewel_glasses;
    let keep_blood = flags.blood_jewel;
    let keep_red = flags.red_jewel;

    *flags = HumanAffectFlags {
        dodge: keep_dodge,
        dilpunch_jewel: keep_dilpunch,
        moonlight_jewel: keep_moon,
        jewel_glasses: keep_glasses,
        blood_jewel: keep_blood,
        red_jewel: keep_red,
        ..HumanAffectFlags::default()
    };

    for i in 0..32 {
        match us_affect[i] >> 8 {
            1 => flags.freeze = 1,
            2 => flags.haste = 1,
            3 => flags.slow_slash = 1,
            4 => flags.power_up = 1,
            5 => flags.skill_black = 1,
            6 => flags.shield2 = 1,
            7 => flags.speed_down = 1,
            8 => {
                if (st_affect[i].value & 1) != 0 {
                    flags.dilpunch_jewel = 1;
                }
            }
            9 => flags.weapon = 1,
            10 => flags.waste = 1,
            11 => flags.shield = 1,
            13 => flags.assert_flag = 1,
            15 => flags.skill_amp = 1,
            17 => flags.aurora = 1,
            18 => flags.mana_control = 1,
            19 => flags.immunity = 1,
            20 => flags.poison = 1,
            21 => flags.armor_class = 1,
            22 => flags.lighten = 1,
            23 => flags.elimental = 1,
            24 => flags.critical_armor = 1,
            25 => flags.protector = 1,
            26 => flags.dodge = 1,
            27 => flags.enchant = 1,
            28 => flags.shadow = 1,
            29 => flags.avatar = 1,
            30 => flags.hunters_vision = 1,
            31 => flags.coin_armor = 1,
            32 => flags.cancel = 1,
            37 => flags.soul = 1,
            39 => flags.over_exp = 1,
            40 => {
                flags.cant_move = 1;
                flags.cant_attk = 1;
                flags.skill_black = 1;
            }
            44 => flags.cant_move = 1,
            45 => {
                flags.cant_move = 1;
                flags.cant_attk = 1;
            }
            _ => {}
        }
    }

    flags.swing_hand_effect = if flags.speed_up == 1 && flags.speed_down == 0 {
        1
    } else {
        0
    };
    if flags.weapon == 1 {
        flags.swing_magic_right = i8::from(right_index != 0 && has_shield == 0);
        flags.swing_magic_left = i8::from(left_index != 0);
    } else {
        flags.swing_magic_right = 0;
        flags.swing_magic_left = 0;
    }
}

/// Pure port of `TMHuman::OnPacketUpdateAffect` (`TMHuman_Packets.cpp:1090-1147`), returning
/// `true` when the client should request `"day"` via `MSG_MessageWhisper` (`0x334`).
#[allow(clippy::too_many_arguments)]
pub fn apply_packet_update_affect(
    incoming: &[AffectEntry; 32],
    current: &mut [AffectEntry; 32],
    start_times: &mut [u32; 32],
    flags: &mut HumanAffectFlags,
    server_time: u32,
    year: i32,
    days: i32,
    event_time: &mut u32,
) -> bool {
    flags.dilpunch_jewel = 0;
    flags.moonlight_jewel = 0;
    flags.blood_jewel = 0;
    flags.jewel_glasses = 0;
    flags.red_jewel = 0;

    for i in 0..32 {
        let inc = incoming[i];
        let elapsed_sec = server_time.wrapping_sub(start_times[i]) / 1000;
        let expected_ticks = (8i64 * i64::from(inc.time) - 8 - i64::from(elapsed_sec)) / 8;
        if expected_ticks != i64::from(inc.time) || current[i].affect_type != inc.affect_type {
            current[i] = inc;
            start_times[i] = server_time;
        }
        if inc.affect_type == 8 {
            if (inc.value & 0x01) != 0 {
                flags.dilpunch_jewel = 1;
            }
            if (inc.value & 0x02) != 0 {
                flags.moonlight_jewel = 1;
            }
            if (inc.value & 0x04) != 0 {
                flags.jewel_glasses = 1;
            }
            if (inc.value & 0x08) != 0 {
                flags.blood_jewel = 1;
            }
            if (inc.value & 0x10) != 0 {
                flags.red_jewel = 1;
            }
        }
    }

    if (year == 0 && days == 0) || (*event_time != 0 && server_time > event_time.wrapping_add(3_600_000)) {
        *event_time = server_time;
        true
    } else {
        false
    }
}

/// Precomputes a 128-bit active-skill bitmask (`Time > 3`) from `m_stAffect[32]` so `GameAuto`
/// tests active buffs in `O(1)` (`(mask & (1u128 << skill)) != 0`) instead of `O(25 x 32)` scans.
#[inline]
#[must_use]
pub fn build_active_buff_skill_mask(affects: &[AffectEntry; 32]) -> u128 {
    let mut mask = 0u128;
    for af in affects {
        if af.affect_type > 0 && af.time > 3 {
            let mapped = affect_skill_type_at(usize::from(af.affect_type));
            if (0..128).contains(&mapped) {
                mask |= 1u128 << (mapped as u32);
            }
        }
    }
    mask
}

/// Formats an affect duration string (`TMFieldScene::GetTimeString`, `TMFieldScene_HUD.cpp:1610-1645`).
#[must_use]
pub fn format_affect_time_string(
    s_time: i32,
    n_time: i32,
    affect_time_raw: u32,
    cur_year: i32,
    cur_days: i32,
    msgs: &MessageTableView<'_>,
) -> InlineText {
    let mut out = InlineText::new();
    if n_time >= 1_000_000 {
        let raw = affect_time_raw as i32;
        let add = raw / 1_000_000;
        let year = (raw % 1_000_000) / 10_000;
        let year_day = if year % 4 == 0 { 366 } else { 365 };
        let default_day = match add {
            4 => 7,
            5 => 15,
            6 => 30,
            _ => 0,
        };
        if add != 0 {
            let rem_days = default_day - year_day * (cur_year - year) - (cur_days - (raw % 10_000));
            c_snprintf(&mut out, msgs.get(291), &[FmtArg::Int(rem_days)]);
        }
    } else if s_time > 86_400 {
        c_snprintf(&mut out, msgs.get(291), &[FmtArg::Int(s_time / 86_400)]);
    } else if s_time > 3_600 {
        c_snprintf(&mut out, msgs.get(292), &[FmtArg::Int(s_time / 3_600)]);
    } else if s_time <= 600 {
        c_snprintf(&mut out, b"%5d", &[FmtArg::Int(s_time)]);
    } else {
        c_snprintf(&mut out, msgs.get(293), &[FmtArg::Int(s_time / 60)]);
    }
    out
}

/// Evaluates HUD expiring-buff icon visibility and blink timer (`TMFieldScene.cpp:570-588`).
pub fn step_affect_icon_blink(s_time: i32, n_time: i32, server_time: u32, blink_time: &mut u32, visible: &mut bool) {
    if *blink_time == 0 && s_time <= 10 && s_time > 1 {
        *blink_time = server_time;
    } else if *blink_time == 0 || s_time >= 10 {
        *visible = true;
    } else {
        let nt = n_time.max(0) as u32;
        let delay = 3u32.saturating_mul(nt).saturating_mul(nt).saturating_add(200);
        if server_time.wrapping_sub(*blink_time) >= delay {
            *visible = !*visible;
            *blink_time = server_time;
        }
    }
    if n_time >= 10 {
        *visible = true;
        *blink_time = 0;
    }
}
