//! Field panel visibility & mutual-exclusion coordinator, NPC shop / cargo / P2P trade /
//! personal AutoTrade storefront state, and full `MixTableSoA` + `MixSession` + `CombineItem4`
//! (Tiny / Agatha / Odin / Aylin / Ehre / Shany) crafting engine (**Wave 19 Part A**).

#![forbid(unsafe_code)]

use tmclient_common::types::{Item, MAX_CARGO, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING, Mob};
use tmclient_gameplay::{
    mission_combine::*, mix_inventory::InventoryGrid as MixCarryGrid, mix_session::MixSession, mix_soa::MixTableSoA,
    mix_types::*,
};
use tmclient_scene::pkt_items::normalize_shop_skill_5027_order;
use tmclient_ui::{controls_dispatch::*, input_coin::*, panel_coordinator::*, wire_packets::*};

use super::{bars_affects::set_panel_visible, chat_modals::push_arr_pkt};
use crate::{
    bootstrap::{ClientBootstrapData, StrDefTable},
    scenes::new_wire_pkt,
    widgets::*,
};

/// Outbound `MSG_REQShopList` (`0x027B`) wire opcode.
pub const OPCODE_REQ_SHOP_LIST: u16 = 0x027B;
/// Outbound `MSG_CloseTrade` (`0x0384`) wire opcode.
pub const OPCODE_CLOSE_TRADE: u16 = 0x0384;

/// Classical crafting NPC stations producing 84-byte `MSG_CombineItem*` packets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[rustfmt::skip]
pub enum CombineNpcStation { GeneralAnct, TinyCombine4, Agatha, Odin, Aylin, Ehre, Shany }

impl CombineNpcStation {
    /// Resolves the exact `TMSrv` wire opcode (`0x03A6`, `0x03C0`, `0x03BA`, `0x02D2`, `0x03B5`, `0x02D3`, `0x02C4`).
    #[must_use]
    #[rustfmt::skip]
    pub const fn opcode(self) -> u16 {
        match self {
            Self::GeneralAnct => 0x03A6, Self::TinyCombine4 => 0x03C0, Self::Agatha => 0x03BA, Self::Odin => 0x02D2,
            Self::Aylin => 0x03B5, Self::Ehre => 0x02D3, Self::Shany => 0x02C4,
        }
    }

    /// Returns `true` when the station uses the 3-slot `CombineItem4` (`Tiny`) slot layout.
    #[must_use]
    #[rustfmt::skip]
    pub const fn is_three_slot(self) -> bool { matches!(self, Self::TinyCombine4) }
}
/// Decodes [`MixTableSoA`] from [`ClientBootstrapData`] (`545,600`-byte `Mixlist.bin`), falling back to empty tables.
#[must_use]
#[rustfmt::skip]
pub fn load_mix_table_soa(boot: &ClientBootstrapData) -> MixTableSoA {
    let raw = [boot.mix_results_raw.as_slice(), boot.mix_needs_raw.as_slice()].concat();
    let (r, n) = decode_mixlist_bytes(&raw).unwrap_or_else(|| (vec![MixResultRecipe::default(); MAX_MIX_RESULT], vec![MixNeedRule::default(); MAX_MIX_NEED]));
    MixTableSoA::from_aos(&r, &n)
}

/// Unified field panels, commerce (`Shop`, `Cargo`, `Trade`, `AutoTrade`), and crafting (`MixSession` + `CombineItem4`).
#[derive(Clone, Debug)]
#[rustfmt::skip]
pub struct FieldPanelsAndMix {
    pub char_id: u16, pub visible_mask: u32, pub present_mask: u32, pub inv_grid_mode: i32,
    pub inv_page: usize, pub cargo_page: usize, pub shop_type: i32, pub merchant_id: u16,
    pub cargo_id: u16, pub skill_master_id: u16, pub challenge_tid: u32, pub last_npc_click_ms: u32,
    pub shop_tax: i32, pub shop_items: [Item; 27], pub cargo_items: Vec<Item>, pub trade: TradePacketState,
    pub peer_trade_items: [Item; 15], pub peer_trade_money: i32, pub peer_trade_check: bool, pub my_trade_check: bool,
    pub last_trade_check_ms: u32, pub autotrade: AutoTradePacketState, pub autotrade_is_buyer: bool,
    pub autotrade_owner_id: u16, pub trade_my_name: [u8; 64], pub trade_peer_name: [u8; 64], pub mix_soa: MixTableSoA,
    pub mix_inv: MixCarryGrid, pub mix_session: MixSession, pub active_station: CombineNpcStation,
    pub combine_mode: i32, pub combine8_pkt: CombinePacket, pub combine4_pkt: CombinePacket,
    pub mission_no: i32, pub mission_pkt: CombinePacket,
}

impl FieldPanelsAndMix {
    /// Constructs the panel, commerce, and crafting state machine from `boot` and `char_id`.
    #[must_use]
    #[rustfmt::skip]
    pub fn from_bootstrap(boot: &ClientBootstrapData, char_id: u16) -> Self {
        Self {
            char_id, visible_mask: 0, present_mask: 0x1FFF_FFFF, inv_grid_mode: GRID_MODE_DEFAULT, inv_page: 0, cargo_page: 0,
            shop_type: 0, merchant_id: 0, cargo_id: 0, skill_master_id: 0, challenge_tid: 0, last_npc_click_ms: 0,
            shop_tax: 0, shop_items: [Item::empty(); 27], cargo_items: vec![Item::empty(); MAX_CARGO],
            trade: mk_empty_trade(char_id), peer_trade_items: [Item::empty(); 15], peer_trade_money: 0,
            peer_trade_check: false, my_trade_check: false, last_trade_check_ms: 0, autotrade: mk_empty_autotrade(char_id),
            autotrade_is_buyer: false, autotrade_owner_id: 0, trade_my_name: [0; 64], trade_peer_name: [0; 64],
            mix_soa: load_mix_table_soa(boot), mix_inv: MixCarryGrid::new(), mix_session: MixSession::new(char_id),
            active_station: CombineNpcStation::GeneralAnct, combine_mode: 0, combine8_pkt: CombinePacket::new(char_id), combine4_pkt: CombinePacket::new(char_id),
            mission_no: 0, mission_pkt: CombinePacket::new(char_id),
        }
    }

    /// Returns `true` when `panel_bit` (`PNL_*`) is currently visible.
    #[must_use]
    pub const fn is_visible(&self, panel_bit: u32) -> bool {
        (self.visible_mask & panel_bit) != 0
    }

    /// Syncs carry (`0..60`) and cargo (`0..120`) items into the crafting and vault grids.
    #[rustfmt::skip]
    pub fn sync_carry_and_cargo(&mut self, carry: &[Item], cargo: &[Item], char_id: u16) {
        self.char_id = char_id;
        self.mix_session.take_it_resource(char_id);
        (self.combine8_pkt.char_id, self.combine4_pkt.char_id, self.mission_pkt.char_id, self.trade.header_id) = (char_id, char_id, char_id, char_id);
        self.mix_inv.clear();
        for (flat, &it) in carry.iter().take(60).enumerate().filter(|(_, it)| it.index > 0) { self.mix_inv.set_cell(flat / 15, (flat % 15) / 5, (flat % 15) % 5, Some(it)); }
        for (dst, &src) in self.cargo_items.iter_mut().zip(cargo) { *dst = src; }
    }

    /// Toggles `PNL_INVEN` using [`eval_toggle_inventory`] mutual-exclusion rules.
    #[rustfmt::skip]
    pub fn toggle_inventory(&mut self, out: &mut Vec<Vec<u8>>) -> PanelTransitionOutcome {
        self.apply_transition(eval_toggle_inventory(self.visible_mask, self.present_mask), out)
    }
    /// Toggles a standalone panel (`PNL_CHAR`, `PNL_SKILL`, `PNL_PARTY`, `PNL_HELP`, `PNL_QUEST`, `PNL_SYSTEM`).
    #[rustfmt::skip]
    pub fn toggle_panel_bit(&mut self, bit: u32) -> bool {
        if matches!(bit, PNL_CHAR | PNL_SKILL) && (self.visible_mask & bit) == 0 {
            self.visible_mask &= !(PNL_SHOP | PNL_CARGO | PNL_CARGO1 | PNL_ITEMMIX | PNL_ITEMMIX4 | PNL_MRMIX | PNL_MISSION);
        }
        self.visible_mask ^= bit & self.present_mask;
        self.is_visible(bit)
    }
    /// Opens or closes a commerce panel (`PNL_SHOP`, `PNL_CARGO`, `PNL_TRADE`, `PNL_GAMBLE`).
    #[rustfmt::skip]
    pub fn set_commerce_panel(&mut self, bit: u32, show: bool, out: &mut Vec<Vec<u8>>) -> PanelTransitionOutcome {
        self.apply_transition(eval_set_commerce_panel(self.visible_mask, self.present_mask, bit, show, bit == PNL_TRADE && self.trade.opponent_id != 0), out)
    }
    /// Opens or closes a crafting station panel (`MrItemMix`, `MissionCombine`, `AilynMix`, `TinyCombine4`, `HellGateStore`).
    #[rustfmt::skip]
    pub fn set_station_panel(&mut self, kind: StationPanelKind, show: bool, out: &mut Vec<Vec<u8>>) -> PanelTransitionOutcome {
        self.apply_transition(eval_set_station_panel(self.visible_mask, self.present_mask, kind, show), out)
    }

    #[rustfmt::skip]
    fn apply_transition(&mut self, t: PanelTransitionOutcome, out: &mut Vec<Vec<u8>>) -> PanelTransitionOutcome {
        let id = self.char_id;
        (self.visible_mask, self.inv_grid_mode) = (t.visible_mask, t.inv_grid_mode);
        if (t.actions & ACT_CLEAR_COMBINE) != 0 { self.combine8_pkt = CombinePacket::new(id); }
        if (t.actions & ACT_CLEAR_COMBINE4) != 0 { self.combine4_pkt = CombinePacket::new(id); }
        if (t.actions & ACT_CLEAR_MRMIX) != 0 { self.mix_session.clear_grid_list(); self.mix_session.inv_clear(&mut self.mix_inv); }
        if (t.actions & ACT_CLOSE_SHOP) != 0 { self.shop_items = [Item::empty(); 27]; }
        if (t.actions & ACT_CLOSE_AUTOTRADE) != 0 { self.autotrade = mk_empty_autotrade(id); }
        if (t.actions & (ACT_CLOSE_TRADE | ACT_SEND_CLOSE_TRADE)) != 0 {
            if (t.actions & ACT_SEND_CLOSE_TRADE) != 0 || self.trade.opponent_id != 0 { out.push(new_wire_pkt(12, OPCODE_CLOSE_TRADE, id, 0)); }
            self.reset_trade();
        }
        t
    }

    /// Executes the 23-stage `ESC` priority close cascade ([`eval_esc_cascade`]).
    #[rustfmt::skip]
    pub fn handle_esc(&mut self, out: &mut Vec<Vec<u8>>) -> EscCascadeAction {
        let act = eval_esc_cascade(self.visible_mask);
        match act {
            EscCascadeAction::CloseInventory => _ = self.toggle_inventory(out), EscCascadeAction::CloseShop => _ = self.set_commerce_panel(PNL_SHOP, false, out),
            EscCascadeAction::CloseCargo => _ = self.set_commerce_panel(PNL_CARGO, false, out), EscCascadeAction::CloseTrade => _ = self.set_commerce_panel(PNL_TRADE, false, out),
            EscCascadeAction::CloseGamble => _ = self.set_commerce_panel(PNL_GAMBLE, false, out), EscCascadeAction::OpenSystemPanel => self.visible_mask |= PNL_SYSTEM & self.present_mask,
            EscCascadeAction::CloseSystemPanel => self.visible_mask &= !PNL_SYSTEM, other => self.visible_mask &= !esc_simple_bit(other),
        }
        act
    }

    /// Evaluates inventory bag (`0..4`) or cargo vault (`0..3`) page selection.
    #[rustfmt::skip]
    pub fn select_inv_or_cargo_page(&mut self, is_cargo: bool, page: usize, c60: i16, c61: i16) -> [i32; 4] {
        if is_cargo { self.cargo_page = page.min(2); let t = eval_cargo_page(self.cargo_page); [t[0], t[1], t[2], 0] }
        else { self.inv_page = page.min(3); eval_inv_page(self.inv_page, c60, c61).1 }
    }

    /// Distributes a stat (`AddScore`) or mastery (`AddSpecial`) bonus point and queues `MSG_ApplyBonus`.
    #[rustfmt::skip]
    pub fn apply_bonus_point(&self, mastery: bool, slot: usize, dead: bool, mob: &Mob, bonus: i16, out: &mut Vec<Vec<u8>>) -> AddBonusOutcome {
        let res = if mastery { eval_add_special(slot, dead, self.char_id, mob, bonus, false) } else { eval_add_score(slot, dead, self.char_id, bonus) };
        push_arr_pkt(out, res.packet_20);
        res
    }

    /// Decodes inbound `0x017C` (`MSG_ShopList`, `>= 236` bytes) into `shop_items` and opens the shop/SkillMaster panel.
    #[rustfmt::skip]
    pub fn on_packet_shop_list(&mut self, pkt: &[u8], merchant_id: u16, out: &mut Vec<Vec<u8>>) -> bool {
        if pkt.len() < 236 { return false; }
        (self.merchant_id, self.shop_type, self.shop_tax) = (merchant_id, i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]), i32::from_le_bytes([pkt[232], pkt[233], pkt[234], pkt[235]]));
        for (dst, chunk) in self.shop_items.iter_mut().zip(pkt[16..232].as_chunks::<8>().0) { *dst = Item::from_le_bytes(*chunk); }
        if self.shop_type == 3 { normalize_shop_skill_5027_order(&mut self.shop_items); self.visible_mask |= PNL_SKILLM & self.present_mask; }
        else { let _ = self.set_commerce_panel(PNL_SHOP, true, out); }
        true
    }

    /// Requests an NPC shop inventory (`0x027B` `MSG_REQShopList`).
    #[rustfmt::skip]
    pub fn request_npc_shop(&self, npc_id: u16, out: &mut Vec<Vec<u8>>) {
        push_arr_pkt(out, Some(encode_std_parm(OPCODE_REQ_SHOP_LIST, self.char_id, i32::from(npc_id))));
    }

    /// Decodes inbound `0x0383` (`MSG_Trade`, `>= 156` bytes), resetting confirmation locks when items/gold change.
    #[rustfmt::skip]
    pub fn on_packet_trade(&mut self, pkt: &[u8], now_ms: u32, out: &mut Vec<Vec<u8>>) -> bool {
        if pkt.len() < 156 { return false; }
        let mut incoming = [Item::empty(); 15];
        for (dst, chunk) in incoming.iter_mut().zip(pkt[12..132].as_chunks::<8>().0) { *dst = Item::from_le_bytes(*chunk); }
        let (money, op_id) = (i32::from_le_bytes([pkt[148], pkt[149], pkt[150], pkt[151]]), u16::from_le_bytes([pkt[154], pkt[155]]));
        if incoming != self.peer_trade_items || money != self.peer_trade_money {
            (self.my_trade_check, self.peer_trade_check, self.trade.my_check, self.last_trade_check_ms) = (false, false, 0, now_ms);
        } else { self.peer_trade_check = pkt[152] != 0; }
        (self.peer_trade_items, self.peer_trade_money) = (incoming, money);
        if op_id != 0 { self.trade.opponent_id = op_id; }
        if !self.is_visible(PNL_TRADE) { let _ = self.set_commerce_panel(PNL_TRADE, true, out); }
        true
    }

    /// Resets P2P trade state (`0x0384` `MSG_CloseTrade`).
    #[rustfmt::skip]
    pub fn reset_trade(&mut self) {
        (self.trade, self.peer_trade_items, self.peer_trade_money) = (mk_empty_trade(self.char_id), [Item::empty(); 15], 0);
        (self.peer_trade_check, self.my_trade_check, self.visible_mask) = (false, false, self.visible_mask & !PNL_TRADE);
        (self.trade_my_name, self.trade_peer_name) = ([0; 64], [0; 64]);
    }

    /// Closes AutoTrade (`PNL_AUTOTRADE`), emits `12B 0x0384` (`MSG_CloseTrade`), and clears items (`D6-06`).
    #[rustfmt::skip]
    pub fn close_autotrade(&mut self, out: &mut Vec<Vec<u8>>) {
        if self.is_visible(PNL_AUTOTRADE) || !self.autotrade_is_buyer {
            out.push(new_wire_pkt(12, OPCODE_CLOSE_TRADE, self.char_id, 0));
        }
        self.autotrade = mk_empty_autotrade(self.char_id);
        self.autotrade_is_buyer = false;
        self.autotrade_owner_id = 0;
        self.visible_mask &= !PNL_AUTOTRADE;
    }

    /// Decodes inbound `0x0397` (`MSG_AutoTrade`, `>= 196` bytes) into `autotrade` and opens `PNL_AUTOTRADE` (`D6-06`).
    #[rustfmt::skip]
    pub fn on_packet_autotrade(&mut self, pkt: &[u8], owner_id: u16) -> bool {
        if pkt.len() < 192 { return false; }
        let mut st = mk_empty_autotrade(owner_id);
        st.desc.copy_from_slice(&pkt[12..36]);
        for (dst, chunk) in st.items.iter_mut().zip(pkt[36..132].as_chunks::<8>().0) { *dst = Item::from_le_bytes(*chunk); }
        for (dst, &b) in st.carry_pos.iter_mut().zip(&pkt[132..144]) { *dst = b as i8; }
        for (dst, chunk) in st.trade_money.iter_mut().zip(pkt[144..192].as_chunks::<4>().0) { *dst = i32::from_le_bytes(*chunk); }
        st.target_id = owner_id;
        self.autotrade = st;
        self.autotrade_owner_id = owner_id;
        self.autotrade_is_buyer = owner_id != 0 && owner_id != self.char_id;
        self.visible_mask |= PNL_AUTOTRADE & self.present_mask;
        true
    }

    /// Decodes inbound `0x039B` (`MSG_ItemSold`, `>= 20` bytes: `owner_id@12, pos@16`), clearing the sold slot (`D6-06`).
    #[rustfmt::skip]
    pub fn on_packet_item_sold(&mut self, pkt: &[u8]) -> Option<usize> {
        if pkt.len() < 20 { return None; }
        let owner = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]) as u16;
        let pos = i32::from_le_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]) as usize;
        if pos >= 12 || (self.autotrade_owner_id != 0 && owner != 0 && owner != self.autotrade_owner_id) {
            return None;
        }
        self.autotrade.items[pos] = Item::empty();
        self.autotrade.carry_pos[pos] = -1;
        self.autotrade.trade_money[pos] = 0;
        Some(pos)
    }

    /// Marks peer trade confirmation upon inbound `0x0386` (`MSG_CNFCheck`, `D6-05`).
    pub fn on_packet_trade_check(&mut self) {
        self.peer_trade_check = true;
    }

    /// Toggles local P2P trade confirmation lock (`2000 ms` anti-scam guard).
    #[rustfmt::skip]
    pub fn toggle_trade_lock(&mut self, now_ms: u32, out: &mut Vec<Vec<u8>>) -> Result<(), usize> {
        push_arr_pkt(out, Some(eval_trade_check(&mut self.trade, &mut self.my_trade_check, &mut self.last_trade_check_ms, now_ms)?));
        Ok(())
    }

    /// Validates and transmits the 196-byte `MSG_AutoTrade` (`0x0397`) personal storefront packet.
    #[rustfmt::skip]
    pub fn start_autotrade(&mut self, out: &mut Vec<Vec<u8>>) -> Result<(), usize> {
        let pkt = eval_autotrade_start(&mut self.autotrade, self.char_id)?;
        self.visible_mask |= PNL_AUTOTRADE & self.present_mask;
        push_arr_pkt(out, Some(pkt));
        Ok(())
    }

    /// Opens a `Mixlist.bin` NPC crafting session `(npc_head, npc_x, npc_y)` and populates result slots via [`MixTableSoA`].
    #[rustfmt::skip]
    pub fn open_mix_npc(&mut self, (head, x, y): (u32, i32, i32), sk87: bool, out: &mut Vec<Vec<u8>>) -> usize {
        self.mix_session.take_it_resource(self.char_id);
        self.mix_session.result_item_list_set_soa(head, x, y, sk87, &self.mix_soa);
        self.mix_session.combine_pkt.char_id = self.char_id;
        let _ = self.set_station_panel(StationPanelKind::MrItemMix, true, out);
        self.mix_session.result_slot_items.iter().flatten().count()
    }

    /// Selects a `Mixlist.bin` recipe slot (`0..24`), auto-scans carry inventory via `tzcnt` SoA, and formats ingredient rows.
    #[rustfmt::skip]
    pub fn select_and_scan_mix_recipe(&mut self, slot: usize, sk87: bool, boot: &ClientBootstrapData, msgs: &[[u8; 128]]) {
        self.mix_session.select_result_soa(Some(slot), 0, sk87, &self.mix_soa);
        self.mix_session.check_inv_soa(&mut self.mix_inv, &self.mix_soa, &boot.items, msgs);
        self.mix_session.combine_pkt.char_id = self.char_id;
    }

    /// Executes `MixSession::do_combine_soa` and queues the wire-exact `84`-byte `MSG_CombineItem` packet.
    #[rustfmt::skip]
    pub fn execute_mix_combine(&mut self, coin: i32, boot: &ClientBootstrapData, msgs: &[[u8; 128]], out: &mut Vec<Vec<u8>>) -> Option<[u8; MSG_COMBINE_ITEM_BYTES]> {
        self.mix_session.combine_pkt.char_id = self.char_id;
        let mut raw = self.mix_session.do_combine_soa(&self.mix_inv, coin, &self.mix_soa, &boot.item_soa, &boot.items, msgs)?;
        raw[0..2].copy_from_slice(&(MSG_COMBINE_ITEM_BYTES as u16).to_le_bytes()); raw[6..8].copy_from_slice(&self.char_id.to_le_bytes());
        out.push(raw.to_vec());
        Some(raw)
    }

    /// Opens one of the classical combine NPC stations (`Tiny` 3-slot `CombineItem4`, `Agatha`, `Odin`, `Aylin`, `Ehre`, `Shany`).
    #[rustfmt::skip]
    pub fn open_combine_station(&mut self, st: CombineNpcStation, mode: i32, out: &mut Vec<Vec<u8>>) {
        (self.active_station, self.combine_mode) = (st, mode);
        let _ = self.set_station_panel(if st.is_three_slot() { StationPanelKind::TinyCombine4 } else { StationPanelKind::AilynMix }, true, out);
    }

    /// Binds a carry item (`carry_pos` in `0..60`) into `slot` of the active `CombineItem4` (3-slot) or 8-slot station,
    /// rejecting duplicate `carry_pos` entries (`D4-16`).
    #[rustfmt::skip]
    pub fn bind_station_slot(&mut self, slot: usize, item: Item, carry_pos: i8) -> bool {
        let cap = if self.active_station.is_three_slot() { 3 } else { MIX_NEED_SLOTS };
        if slot >= cap || !(0..60).contains(&carry_pos) || item.index <= 0 { return false; }
        let dst = if self.active_station.is_three_slot() { &mut self.combine4_pkt } else { &mut self.combine8_pkt };
        if dst.carry_pos.iter().enumerate().any(|(i, &p)| i != slot && p == carry_pos) { return false; }
        (dst.items[slot], dst.carry_pos[slot]) = (item, carry_pos);
        true
    }

    /// Binds a carry item (`carry_pos` in `0..60`) into `CMission` slot `0..8` (`D4-08`), rejecting duplicates.
    #[rustfmt::skip]
    pub fn bind_mission_slot(&mut self, slot: usize, item: Item, carry_pos: i8) -> bool {
        if slot >= MISSION_NEED_SLOTS || !(0..60).contains(&carry_pos) || item.index <= 0 { return false; }
        if self.mission_pkt.carry_pos.iter().enumerate().any(|(i, &p)| i != slot && p == carry_pos) { return false; }
        (self.mission_pkt.items[slot], self.mission_pkt.carry_pos[slot]) = (item, carry_pos);
        true
    }

    /// Validates and encodes the active station's `84`-byte `MSG_CombineItem*` (`Tiny`/`Agatha`/`Odin`/`Aylin`/`Ehre`/`Shany`).
    #[rustfmt::skip]
    pub fn execute_station_combine(&mut self, out: &mut Vec<Vec<u8>>) -> Result<Option<[u8; MSG_COMBINE_ITEM_BYTES]>, u16> {
        let (three, opcode, id) = (self.active_station.is_three_slot(), self.active_station.opcode(), self.char_id);
        let pkt = if three { &mut self.combine4_pkt } else { &mut self.combine8_pkt };
        let idx: [i16; MIX_NEED_SLOTS] = core::array::from_fn(|i| pkt.items[i].index);
        if !(if three { validate_tiny_combine4(&idx, &pkt.carry_pos)? } else { validate_ailyn_combine(self.combine_mode, &idx, &pkt.carry_pos)? }) { return Ok(None); }
        (pkt.size, pkt.msg_type, pkt.char_id) = (MSG_COMBINE_ITEM_BYTES as u16, opcode, id);
        let wire = pkt.to_le_bytes();
        out.push(wire.to_vec());
        Ok(Some(wire))
    }

    /// Validates and queues an `88`-byte `CMission` combine packet ([`validate_and_encode_mission`]).
    #[rustfmt::skip]
    pub fn execute_mission_combine(&self, req: &MissionCombineRequest, out: &mut Vec<Vec<u8>>) -> Result<[u8; MSG_MISSION_BYTES], MissionCombineError> {
        let wire = validate_and_encode_mission(req)?;
        out.push(wire.to_vec());
        Ok(wire)
    }

    /// Closes all active crafting panels upon `MSG_CombineComplete` (`0x03A7` / `0x03A6` / `0x03B5`).
    #[rustfmt::skip]
    pub fn on_combine_complete(&mut self) {
        self.visible_mask &= !(PNL_ITEMMIX | PNL_ITEMMIX4 | PNL_MRMIX | PNL_MISSION | PNL_INVEN);
        (self.combine8_pkt, self.combine4_pkt, self.mission_pkt) = (CombinePacket::new(self.char_id), CombinePacket::new(self.char_id), CombinePacket::new(self.char_id));
        self.mix_session.clear_grid_list(); self.mix_session.inv_clear(&mut self.mix_inv);
    }

    /// Synchronizes `.rc.bin` panel visibilities and emits overlay headers for open commerce/crafting panels.
    #[rustfmt::skip]
    pub fn sync_and_emit(&self, arena: &mut WidgetArena, out: &mut Vec<UiDrawPrimitive>) {
        for (id, bit) in PANEL_WIDGET_MAP { set_panel_visible(arena, id, self.is_visible(bit)); }
        // `D6-05`: synchronize Trade P2P text widgets (`618` my money, `619` peer money, `602` my name, `603` peer name).
        if self.is_visible(PNL_TRADE) {
            let my_m = format!("{}", self.trade.trade_money);
            let op_m = format!("{}", self.peer_trade_money);
            let _ = arena.set_text_bytes(618, my_m.as_bytes());
            let _ = arena.set_text_bytes(619, op_m.as_bytes());
            let my_n = tmclient_ui::text_format::cstr_slice(&self.trade_my_name);
            let op_n = tmclient_ui::text_format::cstr_slice(&self.trade_peer_name);
            if !my_n.is_empty() { let _ = arena.set_text_bytes(602, my_n); }
            if !op_n.is_empty() { let _ = arena.set_text_bytes(603, op_n); }
        }
        if self.is_visible(PNL_MRMIX) {
            out.push(UiDrawPrimitive::SolidRect { dst_rect: ScreenRect::new(160.0, 35.0, 260.0, 220.0), color_argb: 0xCC18_202C });
            for (idx, row) in self.mix_session.rows.iter().enumerate().filter(|(_, r)| r.name_len > 0) {
                let txt = [self.mix_session.name_slice(idx), self.mix_session.vol_slice(idx)].concat();
                push_mix_row(out, ScreenRect::new(168.0, 60.0 + (idx as f32) * 18.0, 244.0, 16.0), txt, row.name_color);
            }
        }
    }
}

#[rustfmt::skip]
fn mk_empty_trade(id: u16) -> TradePacketState { TradePacketState { header_id: id, carry_pos: [-1; 15], ..TradePacketState::default() } }
#[rustfmt::skip]
fn mk_empty_autotrade(id: u16) -> AutoTradePacketState { AutoTradePacketState { header_id: id, carry_pos: [-1; 12], ..AutoTradePacketState::default() } }
#[rustfmt::skip]
const PANEL_WIDGET_MAP: [(i32, u32); 16] = [
    (589_832, PNL_INVEN), (65_696, PNL_CHAR), (65_567, PNL_SKILL), (65_602, PNL_SKILLM),
    (65_692, PNL_SHOP), (65_686, PNL_CARGO), (576, PNL_TRADE), (646, PNL_AUTOTRADE),
    (65_857, PNL_ITEMMIX), (6_432, PNL_ITEMMIX4), (81_921, PNL_MRMIX), (86_017, PNL_MISSION),
    (6_185, PNL_HELLGATE), (6_400, PNL_GAMBLE), (65_879, PNL_SYSTEM), (475_136, PNL_PARTY),
];
#[rustfmt::skip]
fn esc_simple_bit(act: EscCascadeAction) -> u32 {
    match act {
        EscCascadeAction::SwitchWebBrowserOff => PNL_WEB, EscCascadeAction::CloseQolHub => PNL_QOL,
        EscCascadeAction::CloseAutoTrade => PNL_AUTOTRADE, EscCascadeAction::ClosePgt => PNL_PGT,
        EscCascadeAction::CloseQuest => PNL_QUEST, EscCascadeAction::CloseToto => PNL_TOTO,
        EscCascadeAction::CloseSkill => PNL_SKILL, EscCascadeAction::CloseCharInfo => PNL_CHAR,
        EscCascadeAction::ToggleParty => PNL_PARTY, EscCascadeAction::CloseInputGold => PNL_INPUTGOLD,
        EscCascadeAction::CloseMsgPanel => PNL_MSG, EscCascadeAction::CloseHelp => PNL_HELP,
        EscCascadeAction::CloseServerPanel => PNL_SERVER, EscCascadeAction::ClosePortal => PNL_PORTAL,
        EscCascadeAction::CloseMessageBox => PNL_MSGBOX, _ => 0,
    }
}
#[rustfmt::skip]
fn push_mix_row(out: &mut Vec<UiDrawPrimitive>, dst_rect: ScreenRect, text_cp1252: Vec<u8>, color_argb: u32) {
    out.push(UiDrawPrimitive::TextLabel { dst_rect, text_cp1252, color_argb, shadow: true, align: TextAlign::Left, check_zero: false });
}

/// Converts [`StrDefTable`] into a `2,000 x 128` byte array for [`MixSession`] ingredient formatting.
#[must_use]
#[rustfmt::skip]
pub fn build_mix_message_table(strdef: &StrDefTable) -> Vec<[u8; 128]> {
    (0..MAX_STRING).map(|i| { let (mut slot, src) = ([0_u8; 128], strdef.get_bytes(i)); let n = src.len().min(127); slot[..n].copy_from_slice(&src[..n]); slot }).collect()
}
