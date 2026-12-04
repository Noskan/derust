//! Zero-allocation SoA + `[u64; 7]` bitset anti-duplication item serial inference.
//!
//! Direct Safe Rust port of `server/dbsrv/persistence/W2DbClient.cpp` (`InferSerials`,
//! `ResolveHandoff`, `RecordDeparted`), storing 448 slots in contiguous `[u64; 448]`
//! arrays and sparse `[u64; 7]` bitmasks with zero per-save heap allocations.

pub mod tracker;
pub use tracker::SerialTracker;

use crate::protocol::account_types::AccountFile;
use crate::protocol::types::Item;
use crate::protocol::{ACCOUNTNAME_LENGTH, MAX_CARGO, MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT, TOTAL_ITEM_SLOTS};

/// Maximum departed items remembered per account for delayed trade serial resolution.
pub const MAX_DEPARTED_ITEMS: usize = 64;
const BITSET_WORDS: usize = 7; // 7 * 64 = 448 slots

/// Normalizes an account name buffer into an ASCII-uppercased key up to first NUL byte.
#[must_use]
pub fn normalize_account_key(raw: &[u8]) -> [u8; ACCOUNTNAME_LENGTH] {
    let mut key = [0u8; ACCOUNTNAME_LENGTH];
    for (i, &b) in raw.iter().take(ACCOUNTNAME_LENGTH).enumerate() {
        if b == 0 {
            break;
        }
        key[i] = b.to_ascii_uppercase();
    }
    key
}

/// Flattened `448`-slot item serial table (`Equip[4][16]`, `Carry[4][64]`, `Cargo[128]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialSlots {
    /// Item serial numbers across all `448` account slots (`0` = unassigned / new item).
    pub serials: [u64; TOTAL_ITEM_SLOTS],
}

impl Default for SerialSlots {
    fn default() -> Self {
        Self {
            serials: [0; TOTAL_ITEM_SLOTS],
        }
    }
}

impl SerialSlots {
    /// Returns the flat slot index (`0..448`) for equipment slot `(char_slot, equip_slot)`.
    #[inline]
    #[must_use]
    pub const fn equip_offset(char_slot: usize, equip_slot: usize) -> usize {
        char_slot * (MAX_EQUIP + MAX_CARRY) + equip_slot
    }

    /// Returns the flat slot index (`0..448`) for inventory carry slot `(char_slot, carry_slot)`.
    #[inline]
    #[must_use]
    pub const fn carry_offset(char_slot: usize, carry_slot: usize) -> usize {
        char_slot * (MAX_EQUIP + MAX_CARRY) + MAX_EQUIP + carry_slot
    }

    /// Returns the flat slot index (`0..448`) for storage chest slot `cargo_slot`.
    #[inline]
    #[must_use]
    pub const fn cargo_offset(cargo_slot: usize) -> usize {
        MOB_PER_ACCOUNT * (MAX_EQUIP + MAX_CARRY) + cargo_slot
    }
}

/// Item that left an account on a prior save, kept briefly so delayed trades still resolve its serial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepartedItem {
    /// Item descriptor at departure time.
    pub item: Item,
    /// Persistent `w2db` item serial number.
    pub serial: u64,
    /// Origin character slot (`-1` when from cargo).
    pub char_slot: i32,
    /// Origin carry slot (`-1` when from equip/cargo).
    pub carry_slot: i32,
}

/// Trade item incoming from another account with its resolved serial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IncomingHandoff {
    /// Traded item descriptor.
    pub item: Item,
    /// Serial transferred from the sending account.
    pub serial: u64,
}

/// Cache-aligned reusable workspace eliminating all per-save heap allocations in [`infer_serials_with_workspace`].
#[repr(align(64))]
#[derive(Debug, Clone)]
pub struct SerialWorkspace {
    /// `448`-bit mask of previous account slots whose serial has been claimed (`taken`).
    pub taken_bits: [u64; BITSET_WORDS],
    /// `448`-bit mask of current non-empty slots still needing a serial (`unassigned`).
    pub pending_bits: [u64; BITSET_WORDS],
    /// `448`-bit mask of previous non-zero serial slots still available for cross-slot matching.
    pub avail_prev_bits: [u64; BITSET_WORDS],
    /// Usage flags matching caller `incoming` handoff slice.
    pub used: Vec<bool>,
    pub(crate) incoming_buf: Vec<IncomingHandoff>,
}

impl Default for SerialWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl SerialWorkspace {
    /// Pre-allocates a reusable workspace with zero subsequent allocations in hot paths.
    #[must_use]
    pub fn new() -> Self {
        Self {
            taken_bits: [0; BITSET_WORDS],
            pending_bits: [0; BITSET_WORDS],
            avail_prev_bits: [0; BITSET_WORDS],
            used: Vec::with_capacity(16),
            incoming_buf: Vec::with_capacity(16),
        }
    }

    /// Returns `true` if slot `idx` (`0..448`) was claimed by a current-snapshot item.
    #[inline]
    #[must_use]
    pub const fn is_taken(&self, idx: usize) -> bool {
        (self.taken_bits[idx >> 6] & (1u64 << (idx & 63))) != 0
    }
}

/// Per-account last persisted item snapshot and serial state (`State` in `W2DbClient.cpp`).
#[derive(Debug, Clone)]
pub struct AccountSerialState {
    /// Optimistic concurrency version in `w2db`.
    pub version: u64,
    /// Item contents (packed `u64` bits) from the last confirmed save/load across all `448` slots.
    pub items: [u64; TOTAL_ITEM_SLOTS],
    /// Assigned item serials matching `items`.
    pub serials: [u64; TOTAL_ITEM_SLOTS],
    /// Queue of recently removed items (capped at [`MAX_DEPARTED_ITEMS`]).
    pub gone: Vec<DepartedItem>,
}

impl Default for AccountSerialState {
    fn default() -> Self {
        Self {
            version: 0,
            items: [0; TOTAL_ITEM_SLOTS],
            serials: [0; TOTAL_ITEM_SLOTS],
            gone: Vec::new(),
        }
    }
}

/// Flattens an [`AccountFile`]'s items (`Equip`, `Carry`, `Cargo`) into canonical `448`-slot `u64` bits.
#[must_use]
pub fn flatten_account_items(file: &AccountFile) -> [u64; TOTAL_ITEM_SLOTS] {
    let mut flat = [0u64; TOTAL_ITEM_SLOTS];
    for c in 0..MOB_PER_ACCOUNT {
        for e in 0..MAX_EQUIP {
            flat[SerialSlots::equip_offset(c, e)] = file.chars[c].equip[e].to_bits();
        }
        for i in 0..MAX_CARRY {
            flat[SerialSlots::carry_offset(c, i)] = file.chars[c].carry[i].to_bits();
        }
    }
    for (i, item) in file.cargo.iter().enumerate().take(MAX_CARGO) {
        flat[SerialSlots::cargo_offset(i)] = item.to_bits();
    }
    flat
}

#[inline]
pub(crate) const fn slot_meta(flat_idx: usize) -> (i32, i32) {
    let per_char = MAX_EQUIP + MAX_CARRY;
    if flat_idx < MOB_PER_ACCOUNT * per_char {
        let ch = (flat_idx / per_char) as i32;
        let rem = flat_idx % per_char;
        if rem < MAX_EQUIP {
            (ch, -1)
        } else {
            (ch, (rem - MAX_EQUIP) as i32)
        }
    } else {
        (-1, -1)
    }
}

/// Zero-allocation four-pass serial inference over contiguous `[u64; 448]` SoA arrays and `[u64; 7]` bitsets.
pub fn infer_serials_with_workspace(
    now_items: &[u64; TOTAL_ITEM_SLOTS],
    before: &AccountSerialState,
    incoming: &[IncomingHandoff],
    out: &mut SerialSlots,
    ws: &mut SerialWorkspace,
) {
    out.serials.fill(0);
    ws.taken_bits.fill(0);
    ws.pending_bits.fill(0);
    ws.avail_prev_bits.fill(0);
    ws.used.clear();
    ws.used.resize(incoming.len(), false);

    // Pass 1: same slot + exact same 8-byte item, populating sparse bitsets for Passes 2..4.
    for (i, &now_b) in now_items.iter().enumerate().take(TOTAL_ITEM_SLOTS) {
        let prev_s = before.serials[i];
        let w = i >> 6;
        let bit = 1u64 << (i & 63);
        if now_b != 0 {
            if prev_s != 0 && now_b == before.items[i] {
                out.serials[i] = prev_s;
                ws.taken_bits[w] |= bit;
            } else {
                ws.pending_bits[w] |= bit;
                if prev_s != 0 {
                    ws.avail_prev_bits[w] |= bit;
                }
            }
        } else if prev_s != 0 {
            ws.avail_prev_bits[w] |= bit;
        }
    }

    // Pass 2: incoming items received via player trade (scan only pending non-empty slots).
    for (k, inc) in incoming.iter().enumerate() {
        let bits = inc.item.to_bits();
        'slot_search: for w in 0..BITSET_WORDS {
            let mut word = ws.pending_bits[w];
            while word != 0 {
                let tz = word.trailing_zeros() as usize;
                let idx = (w << 6) + tz;
                if now_items[idx] == bits {
                    out.serials[idx] = inc.serial;
                    ws.pending_bits[w] &= !(1u64 << tz);
                    ws.used[k] = true;
                    break 'slot_search;
                }
                word &= word - 1;
            }
        }
    }

    // Pass 3: same slot + same sIndex (intersection of pending_bits and avail_prev_bits).
    for w in 0..BITSET_WORDS {
        let mut word = ws.pending_bits[w] & ws.avail_prev_bits[w];
        while word != 0 {
            let tz = word.trailing_zeros() as usize;
            let idx = (w << 6) + tz;
            let mask = 1u64 << tz;
            if (now_items[idx] & 0xFFFF) == (before.items[idx] & 0xFFFF) {
                out.serials[idx] = before.serials[idx];
                ws.taken_bits[w] |= mask;
                ws.avail_prev_bits[w] &= !mask;
                ws.pending_bits[w] &= !mask;
            }
            word &= word - 1;
        }
    }

    // Pass 4: identical 8-byte item moved from another unclaimed non-zero previous slot.
    for w in 0..BITSET_WORDS {
        let mut pword = ws.pending_bits[w];
        while pword != 0 {
            let ptz = pword.trailing_zeros() as usize;
            let idx = (w << 6) + ptz;
            let now_b = now_items[idx];
            'prev_search: for pw in 0..BITSET_WORDS {
                let mut aword = ws.avail_prev_bits[pw];
                while aword != 0 {
                    let atz = aword.trailing_zeros() as usize;
                    let j = (pw << 6) + atz;
                    if now_b == before.items[j] {
                        let mask = 1u64 << atz;
                        out.serials[idx] = before.serials[j];
                        ws.taken_bits[pw] |= mask;
                        ws.avail_prev_bits[pw] &= !mask;
                        ws.pending_bits[w] &= !(1u64 << ptz);
                        break 'prev_search;
                    }
                    aword &= aword - 1;
                }
            }
            pword &= pword - 1;
        }
    }
}

/// Convenience wrapper performing 4-pass serial inference and returning `(taken, used)` vectors.
///
/// # Examples
///
/// ```rust
/// use dbsrv_core::protocol::types::{Item, ItemEffect};
/// use dbsrv_core::serials::{infer_serials, AccountSerialState, SerialSlots};
///
/// let mut state = AccountSerialState { version: 1, ..Default::default() };
/// let item = Item::new(412, [ItemEffect { effect: 61, value: 5 }, Default::default(), Default::default()]);
/// let src = SerialSlots::carry_offset(0, 2);
/// let dst = SerialSlots::carry_offset(0, 7);
/// state.items[src] = item.to_bits();
/// state.serials[src] = 9001;
///
/// let mut now = [0u64; 448];
/// now[dst] = item.to_bits();
/// let mut out = SerialSlots::default();
/// let (taken, _used) = infer_serials(&now, &state, &[], &mut out);
/// assert!(taken[src]);
/// assert_eq!(out.serials[dst], 9001);
/// ```
pub fn infer_serials(
    now_items: &[u64; TOTAL_ITEM_SLOTS],
    before: &AccountSerialState,
    incoming: &[IncomingHandoff],
    out: &mut SerialSlots,
) -> (Vec<bool>, Vec<bool>) {
    let mut ws = SerialWorkspace::new();
    infer_serials_with_workspace(now_items, before, incoming, out, &mut ws);
    let taken = (0..TOTAL_ITEM_SLOTS).map(|i| ws.is_taken(i)).collect();
    (taken, ws.used)
}
