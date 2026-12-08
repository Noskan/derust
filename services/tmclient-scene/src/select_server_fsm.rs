//! Server-selection channel population classifier, `"FULL"` label formatter, alpha-fade
//! curves, demo choreography milestones, and login handshake state machine (**Wave 11**).
//!
//! Replaces imperative UI/socket logic in `client/src/scene/TMSelectServerScene.cpp`,
//! fixing the dead `for (n1 = len; n1 < len; ++n1)` `"FULL"` padding loop (lines 473, 496),
//! negative-float-to-uint UB in `SetAlphaServer` / `SetAlphaLogin`, and unchecked group rows.

use tmclient_common::app_config::is_castle;
use tmclient_common::codecs::parse_user_count;

/// Maximum server channels per group (`MAX_SERVERNUMBER = 11`, indices `1..=10`).
pub const MAX_CHANNEL_SLOTS: usize = 11;
/// Channel population threshold at or above which `B_SERVER_SEL_OK` rejects login (`600`).
pub const CHANNEL_FULL_CAP: i32 = 600;
/// Cooldown in milliseconds between `B_LOGIN_OK` packet transmissions (`1500` ms).
pub const LOGIN_COOLDOWN_MS: u32 = 1500;
/// Watchdog delay after scene start before password & login controls force-enable (`6000` ms).
pub const LOGIN_AUTO_ENABLE_MS: i32 = 6000;

/// Population load band of one game channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ChannelLoadBand {
    Offline = 0,
    Normal = 1,
    Busy = 2,
    Full = 3,
}

/// Resolved presentation descriptor for one channel row in `m_pNServerList`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelEntryView {
    pub channel_num: i32,
    pub clamped_users: i32,
    pub connected: bool,
    pub is_castle: bool,
    pub texture_set: i32,
    pub server_age: i32,
    pub band: ChannelLoadBand,
    pub color_argb: u32,
    pub label: [u8; 64],
    pub label_len: usize,
}

/// Login credential & cooldown validation result (`B_LOGIN_OK`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginAttemptOutcome {
    /// Still within the `1500` ms cooldown window; ignore click silently.
    CooldownActive,
    /// Rejects with `g_pMessageStringTable[msg_idx]` (`3` = ID short, `4` = ID long, `5` = PW short).
    InvalidInput { msg_table_idx: u16 },
    /// Validated; caller disables login controls and transmits `MSG_AccountLogin`.
    ReadyToConnect,
}

/// Evaluates channel castle status combining `serv00.htm` `asp_week`/`asp_day` with `IsCastle`.
#[must_use]
pub const fn eval_channel_castle(asp_week: i32, asp_day: i32, fallback_week: i32, channel_num: i32) -> bool {
    if asp_week == 1 {
        (channel_num % 2) == (((asp_day - 1) / 7 + 1) % 2)
    } else {
        is_castle(fallback_week, channel_num - 1)
    }
}

/// Classifies raw `serv00.htm` user count into a load band and ARGB label tint.
///
/// ```
/// use tmclient_scene::select_server_fsm::{ChannelLoadBand, classify_channel_load};
/// assert_eq!(classify_channel_load(-1), (ChannelLoadBand::Offline, 0xFF88_8888));
/// assert_eq!(classify_channel_load(120), (ChannelLoadBand::Normal, 0xFFFF_FFFF));
/// assert_eq!(classify_channel_load(480), (ChannelLoadBand::Busy, 0xFFFF_CC44));
/// assert_eq!(classify_channel_load(601), (ChannelLoadBand::Full, 0xFFFF_4444));
/// ```
#[must_use]
pub const fn classify_channel_load(raw_users: i32) -> (ChannelLoadBand, u32) {
    if raw_users < 0 {
        (ChannelLoadBand::Offline, 0xFF88_8888)
    } else if raw_users >= CHANNEL_FULL_CAP {
        (ChannelLoadBand::Full, 0xFFFF_4444)
    } else if raw_users >= 400 {
        (ChannelLoadBand::Busy, 0xFFFF_CC44)
    } else {
        (ChannelLoadBand::Normal, 0xFFFF_FFFF)
    }
}

fn trim_c_bytes(src: &[u8]) -> &[u8] {
    let end = src.iter().position(|&b| b == 0).unwrap_or(src.len());
    &src[..end]
}

fn write_u32_dec(mut val: u32, out: &mut [u8]) -> usize {
    if val == 0 {
        if let Some(first) = out.first_mut() {
            *first = b'0';
            return 1;
        }
        return 0;
    }
    let mut tmp = [0_u8; 10];
    let mut n = 0;
    while val > 0 {
        tmp[n] = b'0' + (val % 10) as u8;
        val /= 10;
        n += 1;
    }
    let copy_len = n.min(out.len());
    for (dst, &b) in out[..copy_len].iter_mut().zip(tmp[..copy_len].iter().rev()) {
        *dst = b;
    }
    copy_len
}

/// Formats `<group>-<sub>` or `<group>-<num>` and pads columns `len..14` with spaces before
/// appending `"FULL"` when `user_count > 600` (fixing the dead loop in `TMSelectServerScene.cpp:473`).
///
/// ```
/// use tmclient_scene::select_server_fsm::format_channel_label;
/// let mut buf = [0_u8; 64];
/// let n = format_channel_label(b"SEPHIRA\0", b"", 1, 650, &mut buf);
/// assert_eq!(&buf[..n], b"SEPHIRA-1     FULL");
/// ```
pub fn format_channel_label(
    group_name: &[u8],
    sub_name: &[u8],
    channel_num: i32,
    user_count: i32,
    out: &mut [u8; 64],
) -> usize {
    out.fill(0);
    let grp = trim_c_bytes(group_name);
    let sub = trim_c_bytes(sub_name);
    let mut pos = grp.len().min(32);
    out[..pos].copy_from_slice(&grp[..pos]);
    out[pos] = b'-';
    pos += 1;

    if !sub.is_empty() {
        let slen = sub.len().min(63 - pos);
        out[pos..pos + slen].copy_from_slice(&sub[..slen]);
        pos += slen;
    } else {
        let num_u32 = channel_num.max(0) as u32;
        pos += write_u32_dec(num_u32, &mut out[pos..60]);
        if user_count > CHANNEL_FULL_CAP {
            if pos < 14 {
                out[pos..14].fill(b' ');
            }
            out[14..18].copy_from_slice(b"FULL");
            pos = 18;
        }
    }
    pos
}

/// Input context for classifying all `1..=10` channels of a server group from `serv00.htm`.
pub struct GroupChannelQuery<'a> {
    pub serv_htm: &'a [u8],
    pub group_idx: usize,
    pub admit_enabled: bool,
    pub admit_group: i32,
    pub daily_channel: i32,
    pub fallback_week: i32,
    pub group_name: &'a [u8],
    pub sub_names: &'a [[u8; 9]; 10],
    pub channel_has_ip: &'a [bool; 10],
}

/// Parses `serv00.htm` text and builds up to `10` `ChannelEntryView` descriptors for a server group.
pub fn parse_and_classify_group_channels(q: &GroupChannelQuery<'_>, out_entries: &mut [ChannelEntryView; 10]) -> usize {
    let mut counts = [-1_i32; MAX_CHANNEL_SLOTS];
    let mut asp_week = -1_i32;
    let mut asp_day = -1_i32;
    let _ = parse_user_count(q.serv_htm, &mut counts, Some(&mut asp_week), Some(&mut asp_day));

    let mut written = 0;
    for (idx, (&has_ip, sub)) in q.channel_has_ip.iter().zip(q.sub_names.iter()).enumerate() {
        if !has_ip {
            continue;
        }
        let num = (idx + 1) as i32;
        let raw_users = counts[idx + 1];
        let (band, color_argb) = classify_channel_load(raw_users);
        let mut label = [0_u8; 64];
        let label_len = format_channel_label(q.group_name, sub, num, raw_users, &mut label);
        let texture_set = if q.admit_enabled && (q.daily_channel == num || q.group_idx as i32 == q.admit_group) {
            -2
        } else {
            -1
        };
        out_entries[written] = ChannelEntryView {
            channel_num: num,
            clamped_users: raw_users.max(0),
            connected: raw_users >= 0,
            is_castle: eval_channel_castle(asp_week, asp_day, q.fallback_week, num),
            texture_set,
            server_age: num,
            band,
            color_argb,
            label,
            label_len,
        };
        written += 1;
    }
    written
}

/// Validates channel selection (`B_SERVER_SEL_OK`), returning `Ok(())` or a `g_pMessageStringTable` error ID.
pub const fn validate_channel_selection(
    server_group_idx: i32,
    server_idx_1based: i32,
    item_present: bool,
    current_users: i32,
) -> Result<(), u16> {
    if !item_present
        || server_group_idx < 0
        || server_group_idx >= 10
        || server_idx_1based < 1
        || server_idx_1based > 10
    {
        Err(24)
    } else if current_users >= CHANNEL_FULL_CAP {
        Err(25)
    } else {
        Ok(())
    }
}

/// Validates `B_LOGIN_OK` cooldown (`1500` ms) and ID/password byte lengths (`4..=12`, `>= 4`).
///
/// ```
/// use tmclient_scene::select_server_fsm::{LoginAttemptOutcome, evaluate_login_attempt};
/// assert_eq!(evaluate_login_attempt(1000, 500, b"user1", b"pass1"), LoginAttemptOutcome::CooldownActive);
/// assert_eq!(
///     evaluate_login_attempt(3000, 500, b"abc", b"pass1"),
///     LoginAttemptOutcome::InvalidInput { msg_table_idx: 3 }
/// );
/// assert_eq!(evaluate_login_attempt(3000, 500, b"hero01", b"secret"), LoginAttemptOutcome::ReadyToConnect);
/// ```
#[must_use]
pub fn evaluate_login_attempt(now_ms: u32, last_send_ms: u32, id: &[u8], pw: &[u8]) -> LoginAttemptOutcome {
    if last_send_ms.wrapping_add(LOGIN_COOLDOWN_MS) > now_ms && now_ms >= last_send_ms {
        return LoginAttemptOutcome::CooldownActive;
    }
    let id_len = trim_c_bytes(id).len();
    let pw_len = trim_c_bytes(pw).len();
    if id_len < 4 {
        LoginAttemptOutcome::InvalidInput { msg_table_idx: 3 }
    } else if id_len > 12 {
        LoginAttemptOutcome::InvalidInput { msg_table_idx: 4 }
    } else if pw_len < 4 {
        LoginAttemptOutcome::InvalidInput { msg_table_idx: 5 }
    } else {
        LoginAttemptOutcome::ReadyToConnect
    }
}

/// Computes saturating ARGB color for `SetAlphaServer` (`2x` alpha ramp, clamped `0..=255`).
#[must_use]
pub fn compute_server_panel_argb(start_ms: u32, now_ms: u32, term_ms: u32, fade_out: bool, play_demo: bool) -> u32 {
    let (off, on) = if fade_out { (0xFFFF_FFFF, 0) } else { (0, 0xFFFF_FFFF) };
    if start_ms == 0 || term_ms == 0 {
        return off;
    }
    let elapsed = now_ms.wrapping_sub(start_ms);
    if elapsed >= term_ms {
        return on;
    }
    let mut ratio = (elapsed as f32) / (term_ms as f32);
    if fade_out {
        ratio = 1.0 - ratio;
    }
    let base_alpha = if play_demo {
        (ratio.clamp(0.0, 1.0) * 255.0) as u32
    } else {
        255
    };
    let alpha2 = (base_alpha.saturating_mul(2)).min(255);
    (alpha2 << 24) | 0x00FF_FFFF
}

/// Computes saturating ARGB color for `SetAlphaLogin` (`1x` alpha ramp, clamped `0..=255`).
#[must_use]
pub fn compute_login_panel_argb(start_ms: u32, now_ms: u32, term_ms: u32, fade_out: bool) -> Option<u32> {
    if start_ms == 0 || term_ms == 0 {
        return Some(if fade_out { 0xFFFF_FFFF } else { 0 });
    }
    let elapsed = now_ms.wrapping_sub(start_ms);
    if elapsed >= term_ms {
        return None;
    }
    let mut ratio = (elapsed as f32) / (term_ms as f32);
    if fade_out {
        ratio = 1.0 - ratio;
    }
    let alpha = (ratio.clamp(0.0, 1.0) * 255.0) as u32;
    Some((alpha << 24) | 0x00FF_FFFF)
}

/// Strips `{`, `}`, and `-` from an adapter GUID string and parses up to four 32-bit hex words (`Mac[4]`).
#[must_use]
pub fn parse_adapter_guid_words(adapter_name: &[u8]) -> [u32; 4] {
    let mut hex_digits = [0_u8; 32];
    let mut len = 0;
    for &b in trim_c_bytes(adapter_name) {
        if b != b'{' && b != b'}' && b != b'-' && b.is_ascii_hexdigit() && len < 32 {
            hex_digits[len] = b;
            len += 1;
        }
    }
    let mut words = [0_u32; 4];
    for (slot, chunk) in words.iter_mut().zip(hex_digits[..len].chunks(8)) {
        if let Ok(s) = core::str::from_utf8(chunk)
            && let Ok(v) = u32::from_str_radix(s, 16)
        {
            *slot = v;
        }
    }
    words
}

/// Evaluates whether the 6000 ms post-camera watchdog should force-enable login controls.
#[must_use]
pub const fn should_force_enable_login(now_ms: u32, start_cam_ms: u32) -> bool {
    (now_ms.wrapping_sub(start_cam_ms) as i32) > LOGIN_AUTO_ENABLE_MS
}
