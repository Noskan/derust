//! Character-selection 4-slot validation, creation/rename/delete guards, class & kingdom-flag
//! resolvers, and memory-safe virtual numeric keypad (`keypass`) accumulator (**Wave 11**).
//!
//! Replaces unsafe buffer manipulation in `client/src/scene/TMSelectCharScene.cpp`,
//! eliminating the overlapping `sprintf_s(keypass, "%s%d", keypass, keybuf[num])` Undefined
//! Behavior and unchecked `keybuf[num]` (`[10]`) indexing at line 1869, unsigned `strlen - 1`
//! wrap-around on empty names, and missing `< 4` upper-bound checks on `pReqTransper->Slot`.

use tmclient_common::strings::check_valid_string;

/// Number of character slots per account (`0..4`).
pub const MAX_CHAR_SLOTS: usize = 4;
/// Number of virtual numeric keypad buttons (`0..10`).
pub const VIRTUAL_KEY_COUNT: usize = 10;
/// Maximum digits accepted by the virtual numeric keypad (`paslen < 6`).
pub const MAX_KEYPASS_DIGITS: usize = 6;
/// Cooldown between character login clicks (`4612`, `2000` ms).
pub const CHAR_LOGIN_COOLDOWN_MS: u32 = 2000;
/// Watchdog delay to re-enable login/cancel/delete buttons (`3000` ms).
pub const CHAR_LOGIN_REENABLE_MS: u32 = 3000;
/// Watchdog delay to re-enable character creation button (`2000` ms).
pub const CHAR_CREATE_REENABLE_MS: u32 = 2000;

/// Base creation stat preview `(str, int, dex, con, focus_height)` for classes `0..4`.
pub const CREATE_CLASS_STATS: [([u8; 4], f32); MAX_CHAR_SLOTS] = [
    ([8, 4, 7, 6], 1.8),
    ([5, 8, 5, 5], 1.6),
    ([6, 6, 9, 5], 0.8),
    ([8, 9, 13, 6], 0.6),
];

/// Safe virtual numeric keypad & secondary-password state machine (`TMSelectCharScene`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualKeypadState {
    pub keybuf: [u8; VIRTUAL_KEY_COUNT],
    pub keypass: [u8; VIRTUAL_KEY_COUNT],
    pub keypass_len: usize,
    pub keypass_change: [u8; VIRTUAL_KEY_COUNT],
    pub keypass_change_len: usize,
    pub account_lock: u8,
}

impl Default for VirtualKeypadState {
    fn default() -> Self {
        Self {
            keybuf: [1, 2, 3, 4, 5, 6, 7, 8, 9, 0],
            keypass: [0; VIRTUAL_KEY_COUNT],
            keypass_len: 0,
            keypass_change: [0; VIRTUAL_KEY_COUNT],
            keypass_change_len: 0,
            account_lock: 0,
        }
    }
}

/// Result of pressing keypad confirm (`66433`) or change-PIN (`66435`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeypadSubmitOutcome {
    /// Ignored because fewer than 4 digits were entered or lock state disallows it.
    Ignored,
    /// Transmit `MSG_CharPassword` with `state` (`0` = unlock/verify, `1` = commit new PIN).
    SendPasswordPacket { password: [u8; 16], state: i32 },
    /// Prompt user to re-enter new PIN for confirmation (`g_UIString[239]`, `g_AccountLock = 5`).
    PromptConfirmNewPin,
    /// Confirmation PIN did not match; buffers cleared (`g_AccountLock` stays `5`).
    ConfirmMismatchCleared,
}

impl VirtualKeypadState {
    /// Permutes `[1, 2, 3, 4, 5, 6, 7, 8, 9, 0]` deterministically from 10 random words and clears `keypass`.
    pub fn reset_with_entropy(&mut self, rand_words: &[u32; VIRTUAL_KEY_COUNT]) {
        let mut pool: [u8; VIRTUAL_KEY_COUNT] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0];
        for (i, (&rnd, dst)) in rand_words.iter().zip(self.keybuf.iter_mut()).enumerate() {
            let rem = VIRTUAL_KEY_COUNT - i;
            let pick = (rnd as usize) % rem;
            *dst = pool[pick];
            pool.copy_within((pick + 1)..rem, pick);
        }
        self.clear_keypass();
    }

    /// Clears `keypass` to all zeros.
    pub fn clear_keypass(&mut self) {
        self.keypass.fill(0);
        self.keypass_len = 0;
    }

    /// Appends the digit mapped to button `button_idx` (`0..10`) into `keypass` without overlapping
    /// `sprintf_s` UB or out-of-bounds `keybuf` access (`TMSelectCharScene.cpp:1858-1873`).
    ///
    /// Returns `Some(new_len)` when a digit was appended and writes `new_len` `'*'` bytes into `mask_out`,
    /// or `None` when `button_idx` is out of `0..10` or `keypass` already holds `6` digits.
    ///
    /// ```
    /// use tmclient_scene::select_char_fsm::VirtualKeypadState;
    /// let mut kp = VirtualKeypadState::default();
    /// let mut mask = [0_u8; 10];
    /// assert_eq!(kp.push_button(-1, &mut mask), None);
    /// assert_eq!(kp.push_button(10, &mut mask), None);
    /// assert_eq!(kp.push_button(0, &mut mask), Some(1));
    /// assert_eq!(kp.push_button(9, &mut mask), Some(2));
    /// assert_eq!(&kp.keypass[..2], b"10");
    /// assert_eq!(&mask[..2], b"**");
    /// ```
    pub fn push_button(&mut self, button_idx: i32, mask_out: &mut [u8; VIRTUAL_KEY_COUNT]) -> Option<usize> {
        if !(0..VIRTUAL_KEY_COUNT as i32).contains(&button_idx) {
            return None;
        }
        let cur_len = self.keypass.iter().position(|&b| b == 0).unwrap_or(VIRTUAL_KEY_COUNT);
        self.keypass_len = cur_len;
        if cur_len >= MAX_KEYPASS_DIGITS {
            return None;
        }
        let digit = self.keybuf[button_idx as usize] % 10;
        self.keypass[cur_len] = b'0' + digit;
        let new_len = cur_len + 1;
        if new_len < VIRTUAL_KEY_COUNT {
            self.keypass[new_len] = 0;
        }
        self.keypass_len = new_len;
        mask_out.fill(0);
        mask_out[..new_len].fill(b'*');
        Some(new_len)
    }

    /// Evaluates button `66433` (unlock) or `66435` (change secondary password).
    pub fn submit(&mut self, is_change_btn: bool) -> KeypadSubmitOutcome {
        let cur_len = self
            .keypass
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.keypass_len)
            .min(MAX_KEYPASS_DIGITS);
        self.keypass_len = cur_len;
        if cur_len < 4 {
            return KeypadSubmitOutcome::Ignored;
        }
        let pack_pw = |src: &[u8], len: usize| -> [u8; 16] {
            let mut out = [0_u8; 16];
            let n = len.min(14);
            out[..n].copy_from_slice(&src[..n]);
            out
        };

        if !is_change_btn {
            if self.account_lock == 0 {
                self.account_lock = 2;
                return KeypadSubmitOutcome::SendPasswordPacket {
                    password: pack_pw(&self.keypass, cur_len),
                    state: 0,
                };
            }
            return KeypadSubmitOutcome::Ignored;
        }

        match self.account_lock {
            0 => {
                self.account_lock = 3;
                KeypadSubmitOutcome::SendPasswordPacket {
                    password: pack_pw(&self.keypass, cur_len),
                    state: 0,
                }
            }
            4 => {
                self.keypass_change.fill(0);
                self.keypass_change[..cur_len].copy_from_slice(&self.keypass[..cur_len]);
                self.keypass_change_len = cur_len;
                self.clear_keypass();
                self.account_lock = 5;
                KeypadSubmitOutcome::PromptConfirmNewPin
            }
            5 => {
                if self.keypass_change_len == cur_len && self.keypass_change[..cur_len] == self.keypass[..cur_len] {
                    KeypadSubmitOutcome::SendPasswordPacket {
                        password: pack_pw(&self.keypass, cur_len),
                        state: 1,
                    }
                } else {
                    self.clear_keypass();
                    self.keypass_change.fill(0);
                    self.keypass_change_len = 0;
                    KeypadSubmitOutcome::ConfirmMismatchCleared
                }
            }
            _ => KeypadSubmitOutcome::Ignored,
        }
    }
}

fn trim_c_bytes(src: &[u8]) -> &[u8] {
    let end = src.iter().position(|&b| b == 0).unwrap_or(src.len());
    &src[..end]
}

/// Validates a new or renamed character identifier (`4..=12` bytes, `BASE_CheckValidString`, no `0xA1 0xA1`).
///
/// Safely handles `0`- and `1`-byte inputs without the legacy `strlen(szName) - 1` unsigned wrap-around!
///
/// ```
/// use tmclient_scene::select_char_fsm::validate_character_name;
/// assert_eq!(validate_character_name(b"", b""), Err(15));
/// assert_eq!(validate_character_name(b"TooLongCharName", b"TooLongCharName"), Err(16));
/// assert_eq!(validate_character_name(b"Bad\xA1\xA1Name", b"Bad\xA1\xA1Name"), Err(17));
/// assert_eq!(validate_character_name(b"ArchKnight", b"ArchKnight"), Ok(()));
/// ```
pub fn validate_character_name(raw_name: &[u8], curse_filtered_name: &[u8]) -> Result<(), u16> {
    let name = trim_c_bytes(raw_name);
    if name.len() < 4 {
        return Err(15);
    }
    if name.len() > 12 {
        return Err(16);
    }
    if check_valid_string(name) == 0 {
        return Err(17);
    }
    let filtered = trim_c_bytes(curse_filtered_name);
    if filtered != name {
        return Err(17);
    }
    if filtered.windows(2).any(|w| w[0] == 0xA1 && w[1] == 0xA1) {
        return Err(17);
    }
    Ok(())
}

/// Validates character login (`4612`) slot bounds (`0..4`), cooldown, and slot occupancy.
pub fn validate_char_login(
    slot: i32,
    now_ms: u32,
    last_click_ms: u32,
    slot_occupied: &[bool; MAX_CHAR_SLOTS],
) -> Result<usize, Option<u16>> {
    if now_ms.wrapping_sub(last_click_ms) <= CHAR_LOGIN_COOLDOWN_MS && last_click_ms != 0 {
        return Err(None);
    }
    if !(0..MAX_CHAR_SLOTS as i32).contains(&slot) {
        return Err(Some(14));
    }
    let idx = slot as usize;
    if slot_occupied[idx] { Ok(idx) } else { Err(None) }
}

/// Finds the first unoccupied character slot (`0..4`) and validates `selected_class` (`0..4`).
pub fn resolve_char_creation_slot(
    slot_occupied: &[bool; MAX_CHAR_SLOTS],
    selected_class: i32,
) -> Result<(usize, usize), Option<u16>> {
    if !(0..MAX_CHAR_SLOTS as i32).contains(&selected_class) {
        return Err(Some(14));
    }
    match slot_occupied.iter().position(|&occ| !occ) {
        Some(slot) => Ok((slot, selected_class as usize)),
        None => Err(None),
    }
}

/// Validates a character slot index (`0..4`) for delete (`65886`) or transfer (`MSG_ReqTransper`).
#[must_use]
pub const fn validate_char_slot_index(slot: i32) -> Option<usize> {
    if slot >= 0 && slot < MAX_CHAR_SLOTS as i32 {
        Some(slot as usize)
    } else {
        None
    }
}

/// Resolves `(class_index_0_to_3, is_celestial_or_above, updated_battle_master)` from `Equip[slot][0].sIndex`.
#[must_use]
pub const fn resolve_selchar_class_display(equip0_sindex: i16, prev_battle_master: i32) -> (usize, bool, i32) {
    let idx = equip0_sindex as i32;
    let rem = idx % 10;
    let (mut class_a, bm) = if rem == 1 {
        (idx / 10, idx)
    } else if rem >= 6 {
        (rem - 6, idx)
    } else {
        (2, prev_battle_master)
    };
    if class_a < 0 || class_a > 3 {
        class_a = 0;
    }
    (class_a as usize, idx >= 40, bm)
}

/// Resolves kingdom flag texture index (`None` when hidden, `33` for royal helm override on mantle skin `2`).
#[must_use]
pub const fn resolve_kingdom_flag_texture(has_mantua: bool, mantua_skin0: u16, helm_sindex: i16) -> Option<u16> {
    if !has_mantua || mantua_skin0 == 19 {
        return None;
    }
    if helm_sindex >= 3503 && helm_sindex <= 3506 && mantua_skin0 == 2 {
        Some(33)
    } else {
        Some(mantua_skin0)
    }
}
