//! Pure `#![forbid(unsafe_code)]` little-endian encoders for WYD 7662 client-to-server
//! UI, chat, trade, AutoTrade, bonus, party, guild, and modal packets.
//!
//! Every struct size and field offset is verified 1:1 against the C++17 `Structures.h`
//! and `protocol/Opcodes.h` ABI layout.

use tmclient_common::types::Item;

use crate::text_format::cstr_slice;

// WYD 7662 Client -> Server Opcodes
pub const MSG_APPLY_BONUS_OPCODE: u16 = 631;
pub const MSG_RECALL_OPCODE: u16 = 0x0289;
pub const MSG_QUEST_OPCODE: u16 = 651;
pub const MSG_REQ_MOB_BY_ID_OPCODE: u16 = 0x0369;
pub const MSG_DEPRIVATE_OPCODE: u16 = 652;
pub const MSG_CHALLENGE_OPCODE: u16 = 0x028E;
pub const MSG_CHALLENGE_CONFIRM_OPCODE: u16 = 655;
pub const MSG_REQ_TELEPORT_OPCODE: u16 = 656;
pub const MSG_HELL_BUY_OPCODE: u16 = 701;
pub const MSG_COMBINE_EXTRACAO_OPCODE: u16 = 724;
pub const MSG_DELETE_ITEM_OPCODE: u16 = 740;
pub const MSG_SPLIT_ITEM_OPCODE: u16 = 741;
pub const MSG_MESSAGE_CHAT_OPCODE: u16 = 819;
pub const MSG_MESSAGE_WHISPER_OPCODE: u16 = 820;
pub const MSG_ATTACK_MULTI_OPCODE: u16 = 871;
pub const MSG_SELL_OPCODE: u16 = 890;
pub const MSG_REMOVE_PARTY_OPCODE: u16 = 894;
pub const MSG_REQ_PARTY_OPCODE: u16 = 895;
pub const MSG_TRADE_OPCODE: u16 = 899;
pub const MSG_WITHDRAW_OPCODE: u16 = 903;
pub const MSG_DEPOSIT_OPCODE: u16 = 904;
pub const MSG_AUTO_TRADE_OPCODE: u16 = 919;
pub const MSG_REQ_BUY_OPCODE: u16 = 0x0398;
pub const MSG_REQ_TRADE_LIST_OPCODE: u16 = 0x039A;
pub const MSG_SET_PK_MODE_OPCODE: u16 = 0x0399;
pub const MSG_ATTACK_ONE_OPCODE: u16 = 925;
pub const MSG_REQ_RANKING_OPCODE: u16 = 927;
pub const MSG_CNF_PARTY2_OPCODE: u16 = 939;
pub const MSG_SYS_QUIT_OPCODE: u16 = 942;
pub const MSG_DELAY_START_OPCODE: u16 = 942;
pub const MSG_BET_COIN_OPCODE: u16 = 977;
pub const MSG_INVITE_GUILD_OPCODE: u16 = 981;
pub const MSG_WAR_OPCODE: u16 = 3598;
pub const MSG_GUILD_ALLY_OPCODE: u16 = 3602;
pub const MSG_DECLARATION_OF_WAR_OPCODE: u16 = 3799;
pub const MSG_ALLY_COIN_OPCODE: u16 = 3800;

// Chat channel selector button IDs (`ResourceControl.h`)
pub const B_CHAT_SELECT_NOMAL: u32 = 90129;
pub const B_CHAT_SELECT_WHISPER: u32 = 90130;
pub const B_CHAT_SELECT_PARTY: u32 = 90131;
pub const B_CHAT_SELECT_GUILD: u32 = 90132;
pub const B_CHAT_SELECT_GUILD2: u32 = 90133;
pub const B_CHAT_SELECT_CITY: u32 = 90134;
pub const B_CHAT_SELECT_KINGDOM: u32 = 90135;
pub const B_CHAT_SELECT_SHOUT: u32 = 90136;

#[inline]
fn write_header(buf: &mut [u8], opcode: u16, id: u16) {
    buf[4..6].copy_from_slice(&opcode.to_le_bytes());
    buf[6..8].copy_from_slice(&id.to_le_bytes());
}

#[inline]
fn write_fixed_cstr(dst: &mut [u8], src: &[u8]) {
    let clean = cstr_slice(src);
    let n = clean.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&clean[..n]);
    dst[n] = 0;
}

#[inline]
fn write_struct_item(dst: &mut [u8], item: &Item) {
    dst[..8].copy_from_slice(&item.to_le_bytes());
}

/// Encodes `MSG_STANDARD` (`12` bytes), e.g., `MSG_Recall_Opcode` (`0x0289`, revive/restart in town).
#[must_use]
pub fn encode_recall(id: u16) -> [u8; 12] {
    let mut b = [0_u8; 12];
    b[0..2].copy_from_slice(&12_u16.to_le_bytes());
    write_header(&mut b, MSG_RECALL_OPCODE, id);
    b
}

/// Encodes `MSG_REQMobByID` (`0x0369`, `16` bytes `MSG_STANDARDPARM`) to request an off-screen entity.
#[must_use]
pub fn encode_req_mob_by_id(id: u16, target_mob_id: i32) -> [u8; 16] {
    let mut b = encode_std_parm(MSG_REQ_MOB_BY_ID_OPCODE, id, target_mob_id);
    b[0..2].copy_from_slice(&16_u16.to_le_bytes());
    b
}

/// Encodes `MSG_STANDARDPARM` (`16` bytes).
#[must_use]
pub fn encode_std_parm(opcode: u16, id: u16, parm: i32) -> [u8; 16] {
    let mut b = [0_u8; 16];
    write_header(&mut b, opcode, id);
    b[12..16].copy_from_slice(&parm.to_le_bytes());
    b
}

/// Encodes `MSG_STANDARDPARM2` (`20` bytes).
#[must_use]
pub fn encode_std_parm2(opcode: u16, id: u16, parm1: i32, parm2: i32) -> [u8; 20] {
    let mut b = [0_u8; 20];
    write_header(&mut b, opcode, id);
    b[12..16].copy_from_slice(&parm1.to_le_bytes());
    b[16..20].copy_from_slice(&parm2.to_le_bytes());
    b
}

/// Encodes `MSG_STANDARDPARM3` (`24` bytes).
#[must_use]
pub fn encode_std_parm3(opcode: u16, id: u16, parm1: i32, parm2: i32, parm3: i32) -> [u8; 24] {
    let mut b = [0_u8; 24];
    write_header(&mut b, opcode, id);
    b[12..16].copy_from_slice(&parm1.to_le_bytes());
    b[16..20].copy_from_slice(&parm2.to_le_bytes());
    b[20..24].copy_from_slice(&parm3.to_le_bytes());
    b
}

/// Encodes `MSG_MessageChat` (`140` bytes).
#[must_use]
pub fn encode_message_chat(id: u16, msg: &[u8]) -> [u8; 140] {
    let mut b = [0_u8; 140];
    write_header(&mut b, MSG_MESSAGE_CHAT_OPCODE, id);
    write_fixed_cstr(&mut b[12..140], msg);
    b
}

/// Encodes `MSG_MessageWhisper` (`160` bytes).
///
/// # Examples
///
/// ```
/// use tmclient_ui::wire_packets::{MSG_MESSAGE_WHISPER_OPCODE, encode_message_whisper};
/// let pkt = encode_message_whisper(100, b"_RPS_", b"rock", 0);
/// assert_eq!(u16::from_le_bytes([pkt[4], pkt[5]]), MSG_MESSAGE_WHISPER_OPCODE);
/// assert_eq!(&pkt[12..17], b"_RPS_");
/// ```
#[must_use]
pub fn encode_message_whisper(id: u16, mob_name: &[u8], msg: &[u8], color: i16) -> [u8; 160] {
    let mut b = [0_u8; 160];
    write_header(&mut b, MSG_MESSAGE_WHISPER_OPCODE, id);
    write_fixed_cstr(&mut b[12..28], mob_name);
    write_fixed_cstr(&mut b[28..156], msg);
    b[156..158].copy_from_slice(&color.to_le_bytes());
    b
}

/// Encodes `MSG_ApplyBonus` (`20` bytes).
#[must_use]
pub fn encode_apply_bonus(id: u16, bonus_type: i16, detail: i16, target_id: u16) -> [u8; 20] {
    let mut b = [0_u8; 20];
    write_header(&mut b, MSG_APPLY_BONUS_OPCODE, id);
    b[12..14].copy_from_slice(&bonus_type.to_le_bytes());
    b[14..16].copy_from_slice(&detail.to_le_bytes());
    b[16..18].copy_from_slice(&target_id.to_le_bytes());
    b
}

/// Encodes `MSG_REQParty` (`44` bytes).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_req_party(
    id: u16,
    leader_class: u8,
    level: i16,
    max_hp: u16,
    hp: u16,
    leader_name: &[u8],
    target_id: u32,
) -> [u8; 44] {
    let mut b = [0_u8; 44];
    write_header(&mut b, MSG_REQ_PARTY_OPCODE, id);
    b[12] = leader_class;
    b[13] = 0;
    b[14..16].copy_from_slice(&level.to_le_bytes());
    b[16..18].copy_from_slice(&max_hp.to_le_bytes());
    b[18..20].copy_from_slice(&hp.to_le_bytes());
    b[20..22].copy_from_slice(&id.to_le_bytes());
    write_fixed_cstr(&mut b[22..38], leader_name);
    b[40..44].copy_from_slice(&target_id.to_le_bytes());
    b
}

/// Encodes `MSG_CNFParty2` (`32` bytes).
#[must_use]
pub fn encode_cnf_party2(id: u16, leader_id: u16, leader_name: &[u8]) -> [u8; 32] {
    let mut b = [0_u8; 32];
    write_header(&mut b, MSG_CNF_PARTY2_OPCODE, id);
    b[12..14].copy_from_slice(&leader_id.to_le_bytes());
    write_fixed_cstr(&mut b[14..30], leader_name);
    b
}

/// Encodes `MSG_HellBuy` (`24` bytes).
#[must_use]
pub fn encode_hell_buy(id: u16, target_id: u16, target_pos: u8, my_pos: i16) -> [u8; 24] {
    let mut b = [0_u8; 24];
    write_header(&mut b, MSG_HELL_BUY_OPCODE, id);
    b[12..14].copy_from_slice(&target_id.to_le_bytes());
    b[14..16].copy_from_slice(&u16::from(target_pos).to_le_bytes());
    b[16..18].copy_from_slice(&my_pos.to_le_bytes());
    b
}

/// Encodes `MSG_Sell` (`20` bytes) for NPC sell or item extraction (`MSG_CombineItemExtracao`).
#[must_use]
pub fn encode_sell(opcode: u16, id: u16, target_id: u16, my_type: i16, my_pos: i16) -> [u8; 20] {
    let mut b = [0_u8; 20];
    write_header(&mut b, opcode, id);
    b[12..14].copy_from_slice(&target_id.to_le_bytes());
    b[14..16].copy_from_slice(&my_type.to_le_bytes());
    b[16..18].copy_from_slice(&my_pos.to_le_bytes());
    b
}

/// Encodes `MSG_AttackOne` (`72` bytes) for single-target skill confirmation (e.g. `case 84`).
#[must_use]
pub fn encode_attack_one(id: u16, pos_x: i16, pos_y: i16, skill_index: i16) -> [u8; 72] {
    let mut b = [0_u8; 72];
    write_header(&mut b, MSG_ATTACK_ONE_OPCODE, id);
    b[34..36].copy_from_slice(&pos_x.to_le_bytes());
    b[36..38].copy_from_slice(&pos_y.to_le_bytes());
    b[38..40].copy_from_slice(&pos_x.to_le_bytes());
    b[40..42].copy_from_slice(&pos_y.to_le_bytes());
    b[42..44].copy_from_slice(&id.to_le_bytes());
    b[46] = 0xFF;
    b[49] = 0;
    b[52..56].copy_from_slice(&(-1_i32).to_le_bytes());
    b[56..58].copy_from_slice(&skill_index.to_le_bytes());
    b
}

/// Encodes `MSG_Attack` (`168` bytes) for party right-click support/heal casts.
#[must_use]
pub fn encode_attack_multi_heal(id: u16, pos_x: i16, pos_y: i16, skill_index: i16, target_id: u16) -> [u8; 168] {
    let mut b = [0_u8; 168];
    write_header(&mut b, MSG_ATTACK_MULTI_OPCODE, id);
    b[34..36].copy_from_slice(&pos_x.to_le_bytes());
    b[36..38].copy_from_slice(&pos_y.to_le_bytes());
    b[38..40].copy_from_slice(&pos_x.to_le_bytes());
    b[40..42].copy_from_slice(&pos_y.to_le_bytes());
    b[42..44].copy_from_slice(&id.to_le_bytes());
    b[46] = 0xFF;
    b[49] = 0;
    b[52..56].copy_from_slice(&(-1_i32).to_le_bytes());
    b[56..58].copy_from_slice(&skill_index.to_le_bytes());
    b[60..62].copy_from_slice(&target_id.to_le_bytes());
    b[64..68].copy_from_slice(&(-1_i32).to_le_bytes());
    b
}

/// Value representation of `MSG_Trade` (`156` bytes).
#[derive(Clone, Debug)]
pub struct TradePacketState {
    pub header_id: u16,
    pub items: [Item; 15],
    pub carry_pos: [i8; 15],
    pub trade_money: i32,
    pub my_check: u8,
    pub opponent_id: u16,
}

impl Default for TradePacketState {
    fn default() -> Self {
        Self {
            header_id: 0,
            items: [Item::empty(); 15],
            carry_pos: [0; 15],
            trade_money: 0,
            my_check: 0,
            opponent_id: 0,
        }
    }
}

impl TradePacketState {
    /// Serializes `MSG_Trade` into `156` wire bytes.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 156] {
        let mut b = [0_u8; 156];
        write_header(&mut b, MSG_TRADE_OPCODE, self.header_id);
        for (slot, it) in b[12..132].as_chunks_mut::<8>().0.iter_mut().zip(self.items.iter()) {
            write_struct_item(slot, it);
        }
        for (dst, &cp) in b[132..147].iter_mut().zip(self.carry_pos.iter()) {
            *dst = cp as u8;
        }
        b[148..152].copy_from_slice(&self.trade_money.to_le_bytes());
        b[152] = self.my_check;
        b[154..156].copy_from_slice(&self.opponent_id.to_le_bytes());
        b
    }
}

/// Value representation of `MSG_AutoTrade` (`196` bytes).
#[derive(Clone, Debug)]
pub struct AutoTradePacketState {
    pub header_id: u16,
    pub desc: [u8; 24],
    pub items: [Item; 12],
    pub carry_pos: [i8; 12],
    pub trade_money: [i32; 12],
    pub tax: i16,
    pub target_id: u16,
}

impl Default for AutoTradePacketState {
    fn default() -> Self {
        Self {
            header_id: 0,
            desc: [0; 24],
            items: [Item::empty(); 12],
            carry_pos: [0; 12],
            trade_money: [0; 12],
            tax: 0,
            target_id: 0,
        }
    }
}

impl AutoTradePacketState {
    /// Serializes `MSG_AutoTrade` into `196` wire bytes.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 196] {
        let mut b = [0_u8; 196];
        write_header(&mut b, MSG_AUTO_TRADE_OPCODE, self.header_id);
        b[12..36].copy_from_slice(&self.desc);
        for (slot, it) in b[36..132].as_chunks_mut::<8>().0.iter_mut().zip(self.items.iter()) {
            write_struct_item(slot, it);
        }
        for (dst, &cp) in b[132..144].iter_mut().zip(self.carry_pos.iter()) {
            *dst = cp as u8;
        }
        for (slot, &m) in b[144..192]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.trade_money.iter())
        {
            slot.copy_from_slice(&m.to_le_bytes());
        }
        b[192..194].copy_from_slice(&self.tax.to_le_bytes());
        b[194..196].copy_from_slice(&self.target_id.to_le_bytes());
        b
    }
}
