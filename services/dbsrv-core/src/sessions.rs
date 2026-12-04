//! SoA sparse active account session registry, validation guards, and ban checks.
//!
//! Splits hot lookup fields (`names`, `macs`, `idxs`) from the cold `8640`-byte
//! [`AccountFile`] payload so 512 active account names or MACs fit in an `8 KiB` L1-resident
//! vector scanned with 128-bit SIMD comparisons and zero hash allocations.

use crate::protocol::account_types::AccountFile;
use crate::protocol::{
    ACCOUNTNAME_LENGTH, MAX_DBACCOUNT, MAX_SERVER, MAX_USER, MOB_PER_ACCOUNT, NAME_LENGTH, ProtocolError,
};

/// Strong index into the DBSrv active-session table (`server_id * MAX_USER + user_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionIdx(usize);

impl SessionIdx {
    /// Constructs a validated [`SessionIdx`] in `0..MAX_DBACCOUNT`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidField`] if `raw >= MAX_DBACCOUNT`.
    pub fn from_raw(raw: usize) -> Result<Self, ProtocolError> {
        if raw >= MAX_DBACCOUNT {
            return Err(ProtocolError::InvalidField {
                field: "SessionIdx",
                reason: format!("{raw} >= {MAX_DBACCOUNT}"),
            });
        }
        Ok(Self(raw))
    }

    /// Computes a [`SessionIdx`] from `(conn_server_id, player_id)`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidField`] when `conn >= MAX_SERVER` or `id >= MAX_USER`.
    pub fn from_conn_user(conn: usize, id: usize) -> Result<Self, ProtocolError> {
        if conn >= MAX_SERVER || id >= MAX_USER {
            return Err(ProtocolError::InvalidField {
                field: "SessionIdx",
                reason: format!("conn={conn}, id={id} out of range"),
            });
        }
        Ok(Self(conn * MAX_USER + id))
    }

    /// Returns `(server_conn, player_id)` derived accurately from `self` (fixes `_MSG_ReqTransper` bug).
    #[must_use]
    pub const fn server_and_user(self) -> (usize, usize) {
        (self.0 / MAX_USER, self.0 % MAX_USER)
    }

    /// Returns the raw integer index `0..MAX_DBACCOUNT`.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

/// Validated character slot index (`0..MOB_PER_ACCOUNT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CharacterSlot(usize);

impl CharacterSlot {
    /// Validates that `slot` lies in `0..4`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidField`] if `slot < 0` or `slot >= 4`.
    pub fn new(slot: i32) -> Result<Self, ProtocolError> {
        if !(0..MOB_PER_ACCOUNT as i32).contains(&slot) {
            return Err(ProtocolError::InvalidField {
                field: "CharacterSlot",
                reason: format!("slot {slot} out of 0..{MOB_PER_ACCOUNT}"),
            });
        }
        Ok(Self(slot as usize))
    }

    /// Returns the underlying `0..4` index.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

/// Active authenticated account session held by DBSrv.
#[derive(Debug, Clone)]
pub struct AccountSession {
    /// Account-slot index (`server * MAX_USER + id`).
    pub idx: SessionIdx,
    /// Uppercased NUL-padded account name key for normalized matching.
    pub account_key: [u8; ACCOUNTNAME_LENGTH],
    /// Selected character slot (`None` at character select screen).
    pub slot: Option<CharacterSlot>,
    /// Verified numeric password token state (`true` once cleared).
    pub secure_pass: bool,
    /// Client machine MAC quad (`4 x i32`).
    pub mac: [i32; 4],
    /// Full persistent account data.
    pub file: AccountFile,
}

impl AccountSession {
    /// Normalizes a fixed account name buffer into uppercase ASCII up to the first NUL byte.
    #[must_use]
    pub fn normalize_name(name: &[u8]) -> [u8; ACCOUNTNAME_LENGTH] {
        let mut out = [0u8; ACCOUNTNAME_LENGTH];
        for (i, &b) in name.iter().take(ACCOUNTNAME_LENGTH).enumerate() {
            if b == 0 {
                break;
            }
            out[i] = b.to_ascii_uppercase();
        }
        out
    }

    /// Normalizes an exact C string slice into fixed-width bytes truncated at the first NUL byte.
    #[must_use]
    pub fn normalize_cstr(name: &[u8]) -> [u8; ACCOUNTNAME_LENGTH] {
        let mut out = [0u8; ACCOUNTNAME_LENGTH];
        for (i, &b) in name.iter().take(ACCOUNTNAME_LENGTH).enumerate() {
            if b == 0 {
                break;
            }
            out[i] = b;
        }
        out
    }
}

/// Struct-of-Arrays active session registry separating `16B` hot scan arrays from `8.6 KiB` cold files.
#[derive(Debug)]
pub struct SessionRegistry {
    idxs: Vec<SessionIdx>,
    names: Vec<[u8; ACCOUNTNAME_LENGTH]>,
    macs: Vec<[i32; 4]>,
    sessions: Vec<AccountSession>,
    slot_pos: Vec<Option<usize>>,
}

impl Default for SessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionRegistry {
    /// Creates an empty sparse SoA registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            idxs: Vec::new(),
            names: Vec::new(),
            macs: Vec::new(),
            sessions: Vec::new(),
            slot_pos: vec![None; MAX_DBACCOUNT],
        }
    }

    /// Clears all active sessions while retaining heap vector allocations cleanly across batches.
    pub fn clear(&mut self) {
        for &idx in &self.idxs {
            self.slot_pos[idx.get()] = None;
        }
        self.idxs.clear();
        self.names.clear();
        self.macs.clear();
        self.sessions.clear();
    }

    /// Returns the number of currently logged-in accounts.
    #[must_use]
    pub fn online_count(&self) -> usize {
        self.sessions.len()
    }

    /// Inserts or replaces an active session in `O(1)`.
    pub fn insert(&mut self, session: AccountSession) {
        let idx = session.idx;
        if let Some(pos) = self.slot_pos[idx.get()] {
            self.names[pos] = AccountSession::normalize_cstr(&session.file.info.account_name);
            self.macs[pos] = session.mac;
            self.sessions[pos] = session;
            return;
        }
        let pos = self.sessions.len();
        self.slot_pos[idx.get()] = Some(pos);
        self.idxs.push(idx);
        self.names
            .push(AccountSession::normalize_cstr(&session.file.info.account_name));
        self.macs.push(session.mac);
        self.sessions.push(session);
    }

    /// Removes the session at `idx` in `O(1)`, returning `true` if present.
    pub fn remove(&mut self, idx: SessionIdx) -> bool {
        let Some(pos) = self.slot_pos[idx.get()].take() else {
            return false;
        };
        self.idxs.swap_remove(pos);
        self.names.swap_remove(pos);
        self.macs.swap_remove(pos);
        self.sessions.swap_remove(pos);
        if pos < self.idxs.len() {
            self.slot_pos[self.idxs[pos].get()] = Some(pos);
        }
        true
    }

    /// Finds an active account by exact name over L1-resident `[u8; 16]` SoA arrays (`O(1)` at cache line).
    ///
    /// # Examples
    ///
    /// ```rust
    /// use dbsrv_core::protocol::account_types::AccountFile;
    /// use dbsrv_core::sessions::{AccountSession, SessionIdx, SessionRegistry};
    ///
    /// let mut reg = SessionRegistry::new();
    /// let idx0 = SessionIdx::from_conn_user(0, 0).unwrap();
    /// let mut file = AccountFile::default();
    /// file.info.account_name[..5].copy_from_slice(b"ADMIN");
    /// reg.insert(AccountSession {
    ///     idx: idx0,
    ///     account_key: AccountSession::normalize_name(b"ADMIN"),
    ///     slot: None,
    ///     secure_pass: false,
    ///     mac: [1, 2, 3, 4],
    ///     file,
    /// });
    /// assert_eq!(reg.find_by_account(b"ADMIN"), Some(idx0));
    /// assert_eq!(reg.find_by_account(b"UNKNOWN"), None);
    /// ```
    #[must_use]
    pub fn find_by_account(&self, name: &[u8]) -> Option<SessionIdx> {
        let key = AccountSession::normalize_cstr(name);
        self.names
            .iter()
            .position(|&entry| entry == key)
            .map(|pos| self.idxs[pos])
    }

    /// Counts how many active sessions share `mac` via contiguous 16B SIMD-friendly MAC scan.
    #[must_use]
    pub fn count_by_mac(&self, mac: [i32; 4]) -> u32 {
        self.macs.iter().filter(|&&m| m == mac).count() as u32
    }

    /// Looks up a mutable session by `SessionIdx` in `O(1)`.
    #[must_use]
    pub fn get_mut(&mut self, idx: SessionIdx) -> Option<&mut AccountSession> {
        let pos = self.slot_pos[idx.get()]?;
        Some(&mut self.sessions[pos])
    }

    /// Looks up an immutable session by `SessionIdx` in `O(1)`.
    #[must_use]
    pub fn get(&self, idx: SessionIdx) -> Option<&AccountSession> {
        let pos = self.slot_pos[idx.get()]?;
        Some(&self.sessions[pos])
    }
}

fn c_str_len(s: &[u8]) -> usize {
    s.iter().position(|&b| b == 0).unwrap_or(s.len())
}

/// Checks reserved DOS device names (`COM0..=COM9`, `LPT0..=LPT9`).
#[must_use]
pub fn is_reserved_dos_name(raw: &[u8]) -> bool {
    let mut upper = [0u8; 6];
    let mut len = 0usize;
    for &b in raw {
        if b == 0 {
            break;
        }
        if len >= 5 {
            return false;
        }
        upper[len] = b.to_ascii_uppercase();
        len += 1;
    }
    len == 4 && (upper[..3] == *b"COM" || upper[..3] == *b"LPT") && upper[3].is_ascii_digit()
}

/// Validates a new character name against DOS devices, forbidden server commands, and invalid
/// double-`0xED` CP1252 sequences (`_MSG_DBCreateCharacter`).
#[must_use]
pub fn validate_character_name(raw: &[u8]) -> bool {
    let len = c_str_len(raw);
    if len == 0 || len >= NAME_LENGTH - 1 || is_reserved_dos_name(&raw[..len]) {
        return false;
    }
    let upper: Vec<u8> = raw[..len].iter().map(|b| b.to_ascii_uppercase()).collect();
    if matches!(upper.as_slice(), b"KING" | b"KINGDOM" | b"GRITAR" | b"RELO") {
        return false;
    }
    !raw[..len].windows(2).any(|w| w == [0xED, 0xED])
}

/// Evaluates whether an account is currently banned (fixes `_MSG_DBAccountLogin` precedence bug).
#[must_use]
pub const fn is_account_banned(ban_year: i32, ban_yday: i32, now_year: i32, now_yday: i32) -> bool {
    if ban_year == 0 && ban_yday == 0 {
        return false;
    }
    ban_year > now_year || (ban_year == now_year && ban_yday >= now_yday)
}

/// Checks if `name` contains any forbidden word while ignoring spaces, fixing `DBCheckImpleName` OOB reads.
#[must_use]
pub fn contains_forbidden_word(name: &[u8], banned_words: &[&[u8]]) -> bool {
    let compact: Vec<u8> = name
        .iter()
        .take_while(|&&b| b != 0)
        .copied()
        .filter(|&b| b != b' ')
        .collect();
    banned_words
        .iter()
        .filter(|w| !w.is_empty())
        .any(|w| compact.windows(w.len()).any(|win| win == *w))
}
