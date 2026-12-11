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
/// Inbound/outbound `MSG_RepurchaseItems` (`0x03E8`) wire opcode.
pub const OPCODE_REPURCHASE_ITEMS: u16 = 0x03E8;
/// Outbound `MSG_RandomQuizAnswer` (`0x02C7`) wire opcode.
pub const OPCODE_QUIZ_ANSWER: u16 = 0x02C7;

/// Active `0x01C6` (`MSG_RandomQuiz`) anti-bot/trivia question prompt (`D5-07`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RandomQuizState {
    pub question: Vec<u8>,
    pub answers: [Vec<u8>; 4],
}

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
    pub is_undo_shoplist: bool, pub repurchase_items: [(i32, Item, i32); 10], pub repurchase_indices: [i16; 10],
    pub rmb_coin: i32, pub rmb_shop_open: bool, pub item_price_overrides: [(i16, i32); 2],
    pub help_lines: Vec<Vec<u8>>, pub quest_lines: Vec<Vec<u8>>,
    pub active_quiz: Option<RandomQuizState>, pub event_banner: Option<(Vec<u8>, u32)>,
    pub quest_start_time_secs: i32, pub quest_start_ms: u32,
    pub long_msg_lines: Option<([Vec<u8>; 4], u32)>, pub server_change_pending: bool,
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
            is_undo_shoplist: false, repurchase_items: [(0, Item::empty(), 0); 10], repurchase_indices: [0; 10],
            rmb_coin: 0, rmb_shop_open: false, item_price_overrides: [(412, 0), (413, 0)],
            help_lines: Vec::new(), quest_lines: Vec::new(),
            active_quiz: None, event_banner: None, quest_start_time_secs: 0, quest_start_ms: 0,
            long_msg_lines: None, server_change_pending: false,
        }
    }

    /// Loads optional `UI/interface.txt`, `UI/command.txt`, `UI/etc.txt`, and `UI/Quest*.txt`
    /// documentation buffers from `vfs` for the Help (`H`) and Quest (`Q`) panels (`D5-07`).
    pub fn load_text_docs(&mut self, vfs: &crate::vfs::AssetVfs) {
        self.help_lines.clear();
        for path in ["UI/interface.txt", "UI/command.txt", "UI/etc.txt"] {
            if let Ok(raw) = vfs.read(path) {
                for line in raw.split(|&b| b == b'\n') {
                    let clean: Vec<u8> = line.iter().copied().filter(|&b| b != b'\r' && b != 0).collect();
                    if !clean.is_empty() && self.help_lines.len() < 48 {
                        self.help_lines.push(clean);
                    }
                }
            }
        }
        self.quest_lines.clear();
        for path in ["UI/Quest.txt", "UI/Quest1.txt", "UI/descskillm.txt", "UI/mix4desc.txt"] {
            if let Ok(raw) = vfs.read(path) {
                for line in raw.split(|&b| b == b'\n') {
                    let clean: Vec<u8> = line.iter().copied().filter(|&b| b != b'\r' && b != 0).collect();
                    if !clean.is_empty() && self.quest_lines.len() < 48 {
                        self.quest_lines.push(clean);
                    }
                }
            }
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
        if (t.actions & ACT_CLOSE_SHOP) != 0 {
            self.shop_items = [Item::empty(); 27];
            self.is_undo_shoplist = false;
            self.rmb_shop_open = false;
        }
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
        else { self.is_undo_shoplist = false; let _ = self.set_commerce_panel(PNL_SHOP, true, out); }
        true
    }

    /// Decodes inbound `0x03E8` (`MSG_RepurchaseItems`, `>= 176B`) buyback list and opens `PNL_SHOP` (`D6-11`).
    pub fn on_packet_repurchase_items(&mut self, pkt: &[u8], out: &mut Vec<Vec<u8>>) -> bool {
        if pkt.len() < 176 {
            return false;
        }
        let target = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
        if target > 0 {
            self.merchant_id = (target & 0xFFFF) as u16;
        }
        self.is_undo_shoplist = true;
        self.repurchase_items = [(0, Item::empty(), 0); 10];
        self.repurchase_indices = [0; 10];
        for i in 0..10 {
            let off = 16 + i * 16;
            let order = i32::from_le_bytes([pkt[off], pkt[off + 1], pkt[off + 2], pkt[off + 3]]);
            let it = Item::from_le_bytes([
                pkt[off + 4],
                pkt[off + 5],
                pkt[off + 6],
                pkt[off + 7],
                pkt[off + 8],
                pkt[off + 9],
                pkt[off + 10],
                pkt[off + 11],
            ]);
            let price = i32::from_le_bytes([pkt[off + 12], pkt[off + 13], pkt[off + 14], pkt[off + 15]]);
            self.repurchase_items[i] = (order, it, price);
            self.repurchase_indices[i] = it.index;
        }
        let _ = self.set_commerce_panel(PNL_SHOP, true, out);
        true
    }

    /// Encodes an outbound `0x03E8` (`MSG_RepurchaseItems`, 176B) buyback request for slot `0..10` (`D6-11`).
    #[must_use]
    pub fn encode_repurchase_request(&self, slot: usize) -> Option<Vec<u8>> {
        let (order, it, price) = *self.repurchase_items.get(slot)?;
        if it.index <= 0 {
            return None;
        }
        let mut pkt = vec![0_u8; 176];
        pkt[0..2].copy_from_slice(&176_u16.to_le_bytes());
        pkt[4..6].copy_from_slice(&OPCODE_REPURCHASE_ITEMS.to_le_bytes());
        pkt[6..8].copy_from_slice(&self.char_id.to_le_bytes());
        pkt[12..16].copy_from_slice(&i32::from(self.merchant_id).to_le_bytes());
        pkt[16..20].copy_from_slice(&order.to_le_bytes());
        pkt[20..28].copy_from_slice(&it.to_le_bytes());
        pkt[28..32].copy_from_slice(&price.to_le_bytes());
        Some(pkt)
    }

    /// Decodes inbound `0x01C6` (`MSG_RandomQuiz`, `>= 268B`) trivia modal (`D5-07`).
    pub fn on_packet_random_quiz(&mut self, pkt: &[u8]) -> bool {
        if pkt.len() < 268 {
            return false;
        }
        let q = tmclient_ui::text_format::cstr_slice(&pkt[12..140]).to_vec();
        let answers = core::array::from_fn(|i| {
            let off = 140 + i * 32;
            tmclient_ui::text_format::cstr_slice(&pkt[off..off + 32]).to_vec()
        });
        self.active_quiz = Some(RandomQuizState { question: q, answers });
        true
    }

    /// Answers an active `0x01C6` quiz with `answer_idx` (`0..4`), emitting `16B 0x02C7` (`D5-07`).
    pub fn answer_random_quiz(&mut self, answer_idx: i32, out: &mut Vec<Vec<u8>>) -> bool {
        if self.active_quiz.is_none() || !(0..4).contains(&answer_idx) {
            return false;
        }
        self.active_quiz = None;
        let mut pkt = encode_std_parm(OPCODE_QUIZ_ANSWER, self.char_id, answer_idx);
        pkt[0..2].copy_from_slice(&16_u16.to_le_bytes());
        out.push(pkt.to_vec());
        true
    }

    /// Decodes inbound `0x07B1` (`MSG_LongMessagePanel`, `>= 528B`) into 4 notice lines (`D5-07`).
    pub fn on_packet_long_message(&mut self, pkt: &[u8], now_ms: u32) -> bool {
        if pkt.len() < 528 {
            return false;
        }
        let lines = core::array::from_fn(|i| {
            let off = 16 + i * 128;
            tmclient_ui::text_format::cstr_slice(&pkt[off..off + 128]).to_vec()
        });
        self.long_msg_lines = Some((lines, now_ms.wrapping_add(12_000)));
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

    /// Emits readable overlays for secondary panels (`PNL_PARTY`, `PNL_HELP`, `PNL_QUEST`),
    /// active `0x01C6` Quiz modals, `0x07B1` long notices, and Quest/Event timer banners (`D5-07`).
    pub fn emit_secondary_overlays(
        &self,
        party_members: &[(u16, [u8; 16], i32, i32)],
        vp_wh: [u32; 2],
        now_ms: u32,
        out: &mut Vec<UiDrawPrimitive>,
    ) {
        let vw = vp_wh[0].max(320) as f32;
        let vh = vp_wh[1].max(240) as f32;
        if self.is_visible(PNL_PARTY) {
            let box_r = ScreenRect::new(
                (vw - 220.0).max(8.0),
                172.0,
                210.0,
                (36.0 + (party_members.len().max(1) as f32) * 24.0).min(240.0),
            );
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: box_r,
                color_argb: 0xCC12_1822,
            });
            push_mix_row(
                out,
                ScreenRect::new(box_r.x + 8.0, box_r.y + 4.0, box_r.width - 16.0, 16.0),
                format!("Party ({})", party_members.len()).into_bytes(),
                0xFFFF_DD77,
            );
            for (i, (id, name, hp, max_hp)) in party_members.iter().take(8).enumerate() {
                let y = box_r.y + 24.0 + (i as f32) * 24.0;
                let nm = tmclient_ui::text_format::cstr_slice(name);
                let label = if nm.is_empty() {
                    format!("#{id}  {hp}/{max_hp}")
                } else {
                    format!("{}  {hp}/{max_hp}", String::from_utf8_lossy(nm))
                };
                let frac = if *max_hp > 0 {
                    (*hp as f32 / *max_hp as f32).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                out.push(UiDrawPrimitive::SolidRect {
                    dst_rect: ScreenRect::new(box_r.x + 8.0, y + 14.0, box_r.width - 16.0, 4.0),
                    color_argb: 0xCC33_1414,
                });
                out.push(UiDrawPrimitive::SolidRect {
                    dst_rect: ScreenRect::new(box_r.x + 8.0, y + 14.0, (box_r.width - 16.0) * frac, 4.0),
                    color_argb: if frac < 0.3 { 0xFFFF_4444 } else { 0xFF44_DD66 },
                });
                push_mix_row(
                    out,
                    ScreenRect::new(box_r.x + 8.0, y, box_r.width - 16.0, 14.0),
                    label.into_bytes(),
                    0xFFEE_F4FF,
                );
            }
        }
        if self.is_visible(PNL_HELP) {
            let box_r = ScreenRect::new((vw - 360.0) * 0.5, (vh - 260.0) * 0.5, 360.0, 260.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: box_r,
                color_argb: 0xDC10_1622,
            });
            push_mix_row(
                out,
                ScreenRect::new(box_r.x + 10.0, box_r.y + 6.0, 340.0, 16.0),
                b"Help (H) [ESC to close]".to_vec(),
                0xFFFF_DD77,
            );
            let lines: &[Vec<u8>] = if self.help_lines.is_empty() {
                &[]
            } else {
                &self.help_lines
            };
            if lines.is_empty() {
                push_mix_row(
                    out,
                    ScreenRect::new(box_r.x + 10.0, box_r.y + 30.0, 340.0, 16.0),
                    b"I: Bag  C: Char  S: Skills  M: Map  P: Party  F5: QoL".to_vec(),
                    0xFFD8_E4F6,
                );
            } else {
                for (i, ln) in lines.iter().take(13).enumerate() {
                    push_mix_row(
                        out,
                        ScreenRect::new(box_r.x + 10.0, box_r.y + 28.0 + (i as f32) * 16.0, 340.0, 15.0),
                        ln.clone(),
                        0xFFD8_E4F6,
                    );
                }
            }
        }
        if self.is_visible(PNL_QUEST) {
            let box_r = ScreenRect::new((vw - 360.0) * 0.5, (vh - 240.0) * 0.5, 360.0, 240.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: box_r,
                color_argb: 0xDC10_1820,
            });
            push_mix_row(
                out,
                ScreenRect::new(box_r.x + 10.0, box_r.y + 6.0, 340.0, 16.0),
                b"Quest Log (Q) [ESC to close]".to_vec(),
                0xFFFF_DD77,
            );
            for (i, ln) in self.quest_lines.iter().take(12).enumerate() {
                push_mix_row(
                    out,
                    ScreenRect::new(box_r.x + 10.0, box_r.y + 28.0 + (i as f32) * 16.0, 340.0, 15.0),
                    ln.clone(),
                    0xFFCC_EEFF,
                );
            }
        }
        if let Some(quiz) = &self.active_quiz {
            let box_r = ScreenRect::new((vw - 380.0) * 0.5, 76.0, 380.0, 136.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: box_r,
                color_argb: 0xE614_1A28,
            });
            push_mix_row(
                out,
                ScreenRect::new(box_r.x + 10.0, box_r.y + 8.0, 360.0, 18.0),
                quiz.question.clone(),
                0xFFFF_EE77,
            );
            for (i, ans) in quiz.answers.iter().enumerate() {
                let rx = box_r.x + 12.0 + ((i % 2) as f32) * 182.0;
                let ry = box_r.y + 38.0 + ((i / 2) as f32) * 42.0;
                out.push(UiDrawPrimitive::SolidRect {
                    dst_rect: ScreenRect::new(rx, ry, 174.0, 32.0),
                    color_argb: 0xCC24_334E,
                });
                let mut lbl = format!("[{}] ", i + 1).into_bytes();
                lbl.extend_from_slice(ans);
                push_mix_row(out, ScreenRect::new(rx + 6.0, ry + 8.0, 162.0, 16.0), lbl, 0xFFFF_FFFF);
            }
        }
        if self.quest_start_time_secs > 0 {
            let elapsed = (now_ms.wrapping_sub(self.quest_start_ms) / 1000) as i32;
            let rem = (self.quest_start_time_secs - elapsed).max(0);
            let txt = format!("Event Time: {:02}:{:02}", rem / 60, rem % 60);
            let br = ScreenRect::new((vw - 180.0) * 0.5, 6.0, 180.0, 20.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: br,
                color_argb: 0xB810_1622,
            });
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: br,
                text_cp1252: txt.into_bytes(),
                color_argb: 0xFFFF_DD66,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
        }
        if let Some((banner, exp)) = &self.event_banner
            && now_ms.wrapping_sub(*exp) >= 0x8000_0000
        {
            let br = ScreenRect::new((vw - 220.0) * 0.5, 28.0, 220.0, 20.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: br,
                color_argb: 0xB810_1622,
            });
            out.push(UiDrawPrimitive::TextLabel {
                dst_rect: br,
                text_cp1252: banner.clone(),
                color_argb: 0xFFAA_FFCC,
                shadow: true,
                align: TextAlign::Center,
                check_zero: false,
            });
        }
        if let Some((lines, exp)) = &self.long_msg_lines
            && now_ms.wrapping_sub(*exp) >= 0x8000_0000
        {
            let br = ScreenRect::new((vw - 360.0) * 0.5, 52.0, 360.0, 74.0);
            out.push(UiDrawPrimitive::SolidRect {
                dst_rect: br,
                color_argb: 0xD014_1824,
            });
            for (i, ln) in lines.iter().enumerate() {
                if !ln.is_empty() {
                    push_mix_row(
                        out,
                        ScreenRect::new(br.x + 8.0, br.y + 6.0 + (i as f32) * 16.0, 344.0, 15.0),
                        ln.clone(),
                        0xFFCC_AAFF,
                    );
                }
            }
        }
    }
}

#[rustfmt::skip]
fn mk_empty_trade(id: u16) -> TradePacketState { TradePacketState { header_id: id, carry_pos: [-1; 15], ..TradePacketState::default() } }
#[rustfmt::skip]
fn mk_empty_autotrade(id: u16) -> AutoTradePacketState { AutoTradePacketState { header_id: id, carry_pos: [-1; 12], ..AutoTradePacketState::default() } }
#[rustfmt::skip]
const PANEL_WIDGET_MAP: [(i32, u32); 23] = [
    (589_832, PNL_INVEN), (65_696, PNL_CHAR), (65_567, PNL_SKILL), (65_602, PNL_SKILLM),
    (65_692, PNL_SHOP), (65_686, PNL_CARGO), (576, PNL_TRADE), (646, PNL_AUTOTRADE),
    (65_857, PNL_ITEMMIX), (6_432, PNL_ITEMMIX4), (81_921, PNL_MRMIX), (86_017, PNL_MISSION),
    (6_185, PNL_HELLGATE), (6_400, PNL_GAMBLE), (65_879, PNL_SYSTEM), (475_136, PNL_PARTY),
    (864, PNL_HELP), (1_054_256, PNL_QUEST), (12_288, PNL_SERVER), (12_544, PNL_PORTAL),
    (8_705, PNL_FIREWORK), (8_961, PNL_TOTO), (669, PNL_MSG),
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
