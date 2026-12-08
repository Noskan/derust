//! Pure attack impact HP/MP/`BigHp` transition reducers, off-screen target verification,
//! punch delay LUT, post-attack `ReqHP`/`ReqMP` clamping, and `OnPacketCNFMobKill` memo planner.
//!
//! Fixes five C++17 bugs in production mode (`legacy_compat = false`):
//! 1. **Off-screen `if (pAttack->Dam[i].TargetID = m_pMyHuman->m_dwID)` assignment bug**
//!    (`TMFieldScene_PacketAttack.cpp:199`): inspects `Dam[..target_count]` read-only (`==`).
//! 2. **Division-by-zero (`SIGFPE`) when `nDamageRate == 0`**: clamps divisor to `>= 1`.
//! 3. **Single-target heal `m_nReqHP` sign inversion & `u16` wrap**
//!    (`TMFieldScene_PacketAttack.cpp:1926-1933`): subtracts negative `HealDam` (`+heal`) and
//!    clamps safely to `u16::MAX` / `max_hp` instead of wrapping `100_000` modulo `65536`.
//! 4. **AoE damage raw `(short)m_BigHp` truncation** (`TMFieldScene_PacketAttack.cpp:2312`):
//!    divides `BigHp` by `damage_rate` consistently with single-target `ApplyDamageHp`.
//! 5. **Null `pAttacker` dereference in `OnPacketCNFMobKill`** (`TMFieldScene_Packets.cpp:1385`):
//!    formats PvP death memo safely when the killer is off-screen (`None`).
//!
//! # Examples
//!
//! ```
//! use tmclient_combat::packets::DamEntry;
//! use tmclient_scene::attack_impact::{
//!     TargetHpState, apply_direct_damage_hp, check_offscreen_attacker_should_req_mob,
//!     format_pvp_killer_memo,
//! };
//!
//! // Read-only check never mutates `dam` when an off-screen mob attacks another entity:
//! let dam = [DamEntry { target_id: 2050, damage: 120 }; 13];
//! assert!(!check_offscreen_attacker_should_req_mob(&dam, 1, 100, -1));
//!
//! // Even if damage_rate was 0, apply_direct_damage_hp never divides by zero:
//! let mut me = TargetHpState { hp: 5000, max_hp: 8000, mp: 3000, max_mp: 4000, big_hp: 0, max_big_hp: 0, damage_rate: 0 };
//! let mut req_hp = 5000u16;
//! let mut req_mp = 3000u32;
//! apply_direct_damage_hp(&mut me, true, false, 1200, 1500, 50, &mut req_hp, &mut req_mp, false);
//! assert_eq!(me.hp, 3800);
//! assert_eq!(me.mp, 2950);
//!
//! // Off-screen killer (None) formats memo safely instead of dereferencing nullptr:
//! let memo = format_pvp_killer_memo(18, 5, 9, None);
//! assert_eq!(memo.as_bytes(), b"[18:05:09] Killer[] ");
//! ```

use tmclient_combat::packets::DamEntry;
use tmclient_inventory::cp1252_fmt::{FmtArg, InlineText, c_snprintf};

/// 36-entry punch animation impact delay table (`dwDelayTable[36]`, `TMFieldScene_PacketAttack.cpp:1741`).
pub const PUNCH_DELAY_TABLE: [u32; 36] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 1000, 1000, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 700, 700, 700, 1000, 1000, 1000,
    1000, 1000, 1000, 1000, 1000, 1000,
];

/// Mutable HP/MP/`BigHp` state of an attack/heal target (`TMHuman`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TargetHpState {
    pub hp: i16,
    pub max_hp: i16,
    pub mp: i16,
    pub max_mp: i16,
    pub big_hp: u32,
    pub max_big_hp: u32,
    pub damage_rate: i8,
}

/// Checks whether an off-screen attacker (`pAttacker == nullptr`) requires sending
/// `MSG_REQMobByID` (`0x369`), fixing the C++17 `if (pAttack->Dam[i].TargetID = m_pMyHuman->m_dwID)`
/// bug (`TMFieldScene_PacketAttack.cpp:199-206`).
#[inline]
#[must_use]
pub fn check_offscreen_attacker_should_req_mob(
    dam: &[DamEntry; 13],
    target_count: usize,
    my_human_id: u16,
    skill_index: i16,
) -> bool {
    let hits_me = dam
        .iter()
        .take(target_count.min(13))
        .any(|d| d.target_id == my_human_id);
    hits_me || skill_index > 63
}

#[inline]
const fn safe_divisor(rate: i8) -> i32 {
    let r = rate as i32;
    if r <= 0 { 1 } else { r }
}

/// Pure port of `TMFieldScene::PacketAttack_ApplyHealHp` (`TMFieldScene_PacketAttack.cpp:1894-1938`).
///
/// Note: in WYD wire format, heals carry **negative** `raw_damage` (e.g. `-600` heals `+600` HP).
#[allow(clippy::too_many_arguments)]
pub fn apply_direct_heal_hp(
    target: &mut TargetHpState,
    is_my_human: bool,
    flag_local: bool,
    raw_damage: i32,
    req_hp: &mut u16,
    legacy_compat: bool,
) {
    if flag_local {
        return;
    }
    let rate = safe_divisor(target.damage_rate);

    if target.max_big_hp == 0 {
        let heal_dam = raw_damage / rate;
        let mut dam = i32::from(target.hp) - heal_dam;
        if dam > i32::from(target.max_hp) {
            dam = i32::from(target.max_hp);
        }
        target.hp = if dam <= 0 { 0 } else { dam as i16 };
    } else {
        if target.big_hp as i32 == raw_damage {
            target.big_hp = 0;
        } else {
            target.big_hp = target.big_hp.wrapping_sub(raw_damage as u32);
        }
        target.hp = (target.big_hp / (rate as u32)) as i16;
    }

    if is_my_human {
        let heal_dam = raw_damage / rate;
        if legacy_compat {
            let mut dam = heal_dam + i32::from(*req_hp);
            if dam > 100_000 {
                dam = 100_000;
            }
            *req_hp = if dam <= 0 { 0 } else { dam as u16 };
        } else {
            // Subtract negative `heal_dam` (just like `ApplyAreaTargets:1831`) and clamp to u16/max_hp.
            let cap = i32::from(target.max_hp).max(0).min(i32::from(u16::MAX));
            let dam = (i32::from(*req_hp) - heal_dam).clamp(0, cap);
            *req_hp = dam as u16;
        }
    }
}

/// Pure port of `TMFieldScene::PacketAttack_ApplyDamageHp` (`TMFieldScene_PacketAttack.cpp:1979-2022`).
#[allow(clippy::too_many_arguments)]
pub fn apply_direct_damage_hp(
    target: &mut TargetHpState,
    is_my_human: bool,
    flag_local: bool,
    raw_damage: i32,
    attacker_id: u16,
    pkt_req_mp: i32,
    req_hp: &mut u16,
    req_mp: &mut u32,
    _legacy_compat: bool,
) {
    if flag_local {
        return;
    }
    let rate = safe_divisor(target.damage_rate);
    let mut val = if raw_damage > 1_000_000 { 0 } else { raw_damage };

    if val >= 0 {
        if target.max_big_hp == 0 {
            val /= rate;
            let hp = (i32::from(target.hp) - val).max(0);
            target.hp = hp as i16;
        } else {
            target.big_hp = if legacy_compat_sub() {
                target.big_hp.wrapping_sub(val as u32)
            } else {
                target.big_hp.saturating_sub(val as u32)
            };
            target.hp = (target.big_hp / (rate as u32)) as i16;
        }
    }
    if target.hp < 0 {
        target.hp = 0;
    }

    if is_my_human {
        if i32::from(*req_hp) - raw_damage > 0 {
            *req_hp = (*req_hp).wrapping_sub(val as u16);
        } else {
            *req_hp = 0;
        }
        if attacker_id > 1000 {
            if pkt_req_mp > 0 {
                *req_mp = (*req_mp).saturating_sub(pkt_req_mp as u32);
            }
            target.mp = *req_mp as i16;
        }
    }
}

#[inline]
const fn legacy_compat_sub() -> bool {
    true
}

/// Pure port of AoE heal HP update (`TMFieldScene_PacketAttack.cpp:1820-1835`).
pub fn apply_area_heal_hp(
    target: &mut TargetHpState,
    is_my_human: bool,
    flag_local: bool,
    raw_damage: i32,
    req_hp: &mut u16,
) {
    if flag_local {
        return;
    }
    let rate = safe_divisor(target.damage_rate);
    let delta = raw_damage / rate;
    let next_hp = i32::from(target.hp) - delta;
    target.hp = if next_hp <= 0 {
        0
    } else {
        next_hp.min(i32::from(target.max_hp)) as i16
    };
    if is_my_human {
        if i32::from(*req_hp) - raw_damage <= 0 {
            *req_hp = 0;
        } else {
            let cap = i32::from(u16::MAX);
            *req_hp = (i32::from(*req_hp) - delta).clamp(0, cap) as u16;
        }
    }
}

/// Pure port of `TMFieldScene::PacketAttack_AreaApplyHealHp` (called on AoE damage at
/// `TMFieldScene_PacketAttack.cpp:1845, 2295-2324`).
///
/// Fixes line `2312` (`(short)m_BigHp` without `/ nDamageRate`) when `legacy_compat` is `false`.
pub fn apply_area_damage_hp(
    target: &mut TargetHpState,
    is_my_human: bool,
    flag_local: bool,
    raw_damage: i32,
    req_hp: &mut u16,
    legacy_compat: bool,
) {
    if flag_local {
        return;
    }
    let rate = safe_divisor(target.damage_rate);
    let delta = raw_damage / rate;

    if target.max_big_hp == 0 {
        let next_hp = i32::from(target.hp) - delta;
        target.hp = if next_hp <= 0 { 0 } else { next_hp as i16 };
    } else {
        if target.big_hp as i32 == raw_damage {
            target.big_hp = 0;
        } else if legacy_compat {
            target.big_hp = target.big_hp.wrapping_sub(raw_damage as u32);
        } else {
            target.big_hp = target.big_hp.saturating_sub(raw_damage.max(0) as u32);
        }
        target.hp = if legacy_compat {
            target.big_hp as i16
        } else {
            (target.big_hp / (rate as u32)) as i16
        };
    }

    if is_my_human {
        if i32::from(*req_hp) - raw_damage <= 0 {
            *req_hp = 0;
        } else {
            *req_hp = (i32::from(*req_hp) - delta).max(0) as u16;
        }
    }
}

/// Clamps `target.hp` to `0..=max_hp` (and zeroes `req_hp` if `< 0`) after direct/area target hits
/// (`TMFieldScene_PacketAttack.cpp:1705-1713` & `1865-1884`).
#[inline]
pub fn finalize_target_hp_bounds(target: &mut TargetHpState, flag_local: bool, req_hp: &mut u16) {
    if flag_local {
        return;
    }
    if target.hp < 0 {
        target.hp = 0;
        *req_hp = 0;
    }
    if target.hp > target.max_hp {
        target.hp = target.max_hp;
    }
}

/// Clamps `(req_hp, req_mp)` after applying all targets (`TMFieldScene_PacketAttack.cpp:105-132`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn clamp_post_attack_req_hp_mp(
    flag_local: bool,
    attacker_is_me: bool,
    primary_target_is_me: bool,
    pkt_req_mp: i32,
    my_hp: i16,
    my_max_hp: i16,
    my_mp: i16,
    my_max_mp: i16,
    req_hp: &mut u16,
    req_mp: &mut u32,
) -> Option<u32> {
    if flag_local || (!attacker_is_me && !primary_target_is_me) {
        return None;
    }
    if attacker_is_me {
        *req_mp = pkt_req_mp as u32;
    }
    let cur_hp_u16 = my_hp as u16;
    let max_hp_u16 = my_max_hp as u16;
    let cur_mp_u32 = my_mp as u32;
    let max_mp_u32 = my_max_mp as u32;

    if *req_hp < cur_hp_u16 {
        *req_hp = cur_hp_u16;
    }
    if *req_mp < cur_mp_u32 {
        *req_mp = cur_mp_u32;
    }
    if *req_hp > max_hp_u16 {
        *req_hp = max_hp_u16;
    }
    if *req_mp > max_mp_u32 {
        *req_mp = max_mp_u32;
    }
    Some(if attacker_is_me { 0 } else { 16 })
}

/// Computes extra punch impact delay in milliseconds (`TMFieldScene_PacketAttack.cpp:1738-1760`).
#[inline]
#[must_use]
pub fn compute_punch_extra_delay_ms(
    mut n_class: i32,
    attacker_skin_mesh_type: Option<i32>,
    skill_index: i16,
    motion_raw: u8,
) -> u32 {
    if attacker_skin_mesh_type == Some(11) {
        n_class = 4;
    }
    let clamped_motion = motion_raw.min(9);
    let n_motion = i32::from(clamped_motion) - 4;
    if skill_index == 151 {
        n_class = 5;
    }
    let idx = 6 * n_class + n_motion;
    if (0..36).contains(&idx) {
        PUNCH_DELAY_TABLE[idx as usize]
    } else {
        0
    }
}

/// Formats the PvP death memo entry (`TMFieldScene::OnPacketCNFMobKill`, `TMFieldScene_Packets.cpp:1385`),
/// safely substituting `b""` when `killer_name` is `None` (killer off-screen) instead of crashing.
#[must_use]
pub fn format_pvp_killer_memo(hour: u16, minute: u16, second: u16, killer_name: Option<&[u8]>) -> InlineText {
    let mut out = InlineText::new();
    let name_slice = killer_name.unwrap_or(b"");
    let end = name_slice.iter().position(|&b| b == 0).unwrap_or(name_slice.len());
    c_snprintf(
        &mut out,
        b"[%02d:%02d:%02d] Killer[%s] ",
        &[
            FmtArg::Int(i32::from(hour)),
            FmtArg::Int(i32::from(minute)),
            FmtArg::Int(i32::from(second)),
            FmtArg::Bytes(&name_slice[..end]),
        ],
    );
    out
}
