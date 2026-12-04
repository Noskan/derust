//! Stateful multi-account coordinator for item serial inference and trade handoffs.

use std::collections::{HashMap, HashSet};

use super::{
    AccountSerialState, DepartedItem, IncomingHandoff, MAX_DEPARTED_ITEMS, SerialSlots, SerialWorkspace,
    infer_serials_with_workspace, normalize_account_key, slot_meta,
};
use crate::protocol::types::{Item, ItemHandoff};
use crate::protocol::{ACCOUNTNAME_LENGTH, MAX_CARRY, MOB_PER_ACCOUNT, TOTAL_ITEM_SLOTS};

/// Coordinates serial states and cross-account trade handoffs across all online accounts.
#[derive(Debug, Default)]
pub struct SerialTracker {
    states: HashMap<[u8; ACCOUNTNAME_LENGTH], AccountSerialState>,
    claimed: HashSet<u64>,
    next_serial: u64,
    ws: SerialWorkspace,
}

impl SerialTracker {
    /// Creates an empty serial tracker with initial serial seed `1000`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
            claimed: HashSet::new(),
            next_serial: 1000,
            ws: SerialWorkspace::new(),
        }
    }

    /// Inserts or replaces an account's confirmed snapshot.
    pub fn insert_state(&mut self, account_name: &[u8], state: AccountSerialState) {
        self.states.insert(normalize_account_key(account_name), state);
    }

    /// Removes an account from active serial memory on logout (`W2DbForget`).
    pub fn forget(&mut self, account_name: &[u8]) {
        self.states.remove(&normalize_account_key(account_name));
    }

    /// Returns a reference to an account's current tracked serial state, if present.
    #[must_use]
    pub fn state(&self, account_name: &[u8]) -> Option<&AccountSerialState> {
        self.states.get(&normalize_account_key(account_name))
    }

    /// Allocates and returns the next synthetic serial (for standalone tests/simulations).
    pub fn alloc_serial(&mut self) -> u64 {
        let s = self.next_serial;
        self.next_serial += 1;
        s
    }

    /// Resolves the serial of an incoming trade item from the giver's live carry or `gone` list.
    pub fn resolve_handoff(&mut self, handoff: &ItemHandoff, self_key: &[u8; ACCOUNTNAME_LENGTH]) -> u64 {
        let from_key = normalize_account_key(&handoff.from_account);
        if &from_key == self_key {
            return 0;
        }
        let Some(giver) = self.states.get_mut(&from_key) else {
            return 0;
        };
        let target_bits = handoff.item.to_bits();

        if (0..MOB_PER_ACCOUNT as i32).contains(&handoff.from_char)
            && (0..MAX_CARRY as i32).contains(&handoff.from_carry)
        {
            let idx = SerialSlots::carry_offset(handoff.from_char as usize, handoff.from_carry as usize);
            let serial = giver.serials[idx];
            if serial != 0 && giver.items[idx] == target_bits && !self.claimed.contains(&serial) {
                self.claimed.insert(serial);
                return serial;
            }
        }

        let mut best: Option<usize> = None;
        for (i, d) in giver.gone.iter().enumerate() {
            if d.item.to_bits() != target_bits {
                continue;
            }
            best = Some(i);
            if d.char_slot == handoff.from_char && d.carry_slot == handoff.from_carry {
                break;
            }
        }
        if let Some(pos) = best {
            return giver.gone.remove(pos).serial;
        }
        0
    }

    /// Zero-allocation full `W2DbSave` step: resolves handoffs, infers serials, records departed
    /// items, assigns fresh serials to any newly spawned non-empty slots, and updates state.
    pub fn save_and_assign(
        &mut self,
        account_name: &[u8],
        now_items: &[u64; TOTAL_ITEM_SLOTS],
        handoffs: &[ItemHandoff],
    ) -> Option<(u64, u64)> {
        let self_key = normalize_account_key(account_name);
        let mut incoming = std::mem::take(&mut self.ws.incoming_buf);
        incoming.clear();
        let mut resolved_mask = 0u64;
        for (idx, h) in handoffs.iter().enumerate() {
            let s = self.resolve_handoff(h, &self_key);
            if s != 0 {
                incoming.push(IncomingHandoff {
                    item: h.item,
                    serial: s,
                });
                if idx < 64 {
                    resolved_mask |= 1u64 << idx;
                }
            }
        }

        let Some(state) = self.states.get_mut(&self_key) else {
            self.ws.incoming_buf = incoming;
            return None;
        };

        let mut out = SerialSlots::default();
        infer_serials_with_workspace(now_items, state, &incoming, &mut out, &mut self.ws);
        self.ws.incoming_buf = incoming;

        for (i, &prev_serial) in state.serials.iter().enumerate() {
            if prev_serial == 0 {
                continue;
            }
            let was_claimed = self.claimed.remove(&prev_serial);
            if self.ws.is_taken(i) || was_claimed {
                continue;
            }
            let (ch, carry) = slot_meta(i);
            state.gone.push(DepartedItem {
                item: Item::from_bits(state.items[i]),
                serial: prev_serial,
                char_slot: ch,
                carry_slot: carry,
            });
        }
        if state.gone.len() > MAX_DEPARTED_ITEMS {
            let drain_end = state.gone.len() - MAX_DEPARTED_ITEMS;
            state.gone.drain(..drain_end);
        }

        for (i, &bits) in now_items.iter().enumerate() {
            if bits != 0 && out.serials[i] == 0 {
                out.serials[i] = self.next_serial;
                self.next_serial += 1;
            }
        }

        state.version += 1;
        state.items = *now_items;
        state.serials = out.serials;
        Some((state.version, resolved_mask))
    }
}
