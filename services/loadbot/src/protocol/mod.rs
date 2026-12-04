//! Exact WYD client-to-TMSrv wire packet encoders and server-to-client decoders.

mod decode;

pub use decode::{ServerPacket, decode_server_packet};

use dbsrv_core::protocol::types::Item;
use tmsrv_core::packets::client_packets::{MSG_ACCOUNT_LOGIN_SIZE, MSG_ACCOUNT_SECURE_SIZE, MSG_CHARACTER_LOGIN_SIZE};
use tmsrv_core::packets::combine_wire::{
    MSG_COMBINE_ITEM_EHRE_OPCODE, MSG_COMBINE_ITEM_ODIN_OPCODE, MsgCombineItemWire,
};
use tmsrv_core::packets::item_shop_wire::{MSG_BUY_SIZE, MsgBuyWire, MsgDropItemWire, MsgGetItemWire, MsgSellWire};
use tmsrv_core::packets::item_wire::MsgDeleteItemWire;
use tmsrv_core::packets::send_packets::{
    PartyMemberWire, encode_message_chat, encode_send_req_party, encode_standard, encode_standard_parm,
};
use tmsrv_core::packets::social_wire::{
    MSG_ACCEPT_PARTY_OPCODE, MSG_ACCEPT_PARTY_SIZE, MSG_MESSAGE_CHAT_OPCODE, MSG_REMOVE_PARTY_OPCODE,
    MSG_SEND_REQ_PARTY_OPCODE,
};
use tmsrv_core::packets::trade_wire::{MSG_QUIT_TRADE_OPCODE, MsgReqShopListWire, MsgTradeWire};
use tmsrv_core::packets::use_item_wire::{MSG_USE_ITEM_OPCODE, MSG_USE_ITEM_SIZE};
use tmsrv_core::packets::whisper_wire::MsgMessageWhisperWire;
use tmsrv_core::packets::{DamageEntry, MsgAction, MsgAttack, write_header};
use tmsrv_core::tables::client_message_tables::{
    APP_VERSION, MSG_ACCOUNT_LOGIN_OPCODE, MSG_ACCOUNT_SECURE_CLIENT_OPCODE, MSG_CHARACTER_LOGIN_OPCODE,
    MSG_CHARACTER_LOGOUT_OPCODE, MSG_RESTART_OPCODE,
};
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::{MAX_CARRY, MAX_COMBINE, MAX_TRADE, MSG_ACTION_OPCODE, MSG_ATTACK_ONE_OPCODE, NAME_LENGTH};

/// Opcode for `_MSG_AccountSecureFail` (`223 | 0x0F00`).
pub const MSG_ACCOUNT_SECURE_FAIL_OPCODE: i16 = 223 | 0x0F00;

pub const OP_LOGOUT: i16 = MSG_CHARACTER_LOGOUT_OPCODE;
pub const OP_RESTART: i16 = MSG_RESTART_OPCODE;
pub const OP_QUIT_TRADE: i16 = MSG_QUIT_TRADE_OPCODE;
pub const OP_COMBINE_ODIN: i16 = MSG_COMBINE_ITEM_ODIN_OPCODE;
pub const OP_COMBINE_EHRE: i16 = MSG_COMBINE_ITEM_EHRE_OPCODE;

fn wr_i16(b: &mut [u8], off: usize, v: i16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn copy_cstr(dst: &mut [u8], src: &str) {
    dst.fill(0);
    let b = src.as_bytes();
    let n = b.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&b[..n]);
}

/// Encodes `_MSG_AccountLogin` (`120B`) with per-account FNV-1a synthetic MAC.
#[must_use]
pub fn encode_account_login(account: &str, password: &str, tick: u32) -> Vec<u8> {
    let mut out = vec![0u8; MSG_ACCOUNT_LOGIN_SIZE];
    write_header(
        &mut out,
        MSG_ACCOUNT_LOGIN_SIZE as u16,
        MSG_ACCOUNT_LOGIN_OPCODE,
        0,
        tick,
    );
    copy_cstr(&mut out[12..24], password);
    copy_cstr(&mut out[28..44], account);
    wr_i32(&mut out, 96, APP_VERSION);
    wr_i32(&mut out, 100, 1);
    let mut h = 2_166_136_261u32;
    for &b in account.as_bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    wr_i32(&mut out, 104, h as i32);
    out
}

/// Encodes `_MSG_AccountSecure` (`32B`) numeric token verification.
#[must_use]
pub fn encode_account_secure(id: i16, numeric: &str, tick: u32) -> Vec<u8> {
    let mut out = vec![0u8; MSG_ACCOUNT_SECURE_SIZE];
    write_header(
        &mut out,
        MSG_ACCOUNT_SECURE_SIZE as u16,
        MSG_ACCOUNT_SECURE_CLIENT_OPCODE,
        id,
        tick,
    );
    let n = numeric.len().min(6);
    out[12..12 + n].copy_from_slice(&numeric.as_bytes()[..n]);
    out
}

/// Encodes `_MSG_CharacterLogin` (`36B`) for character slot `0`.
#[must_use]
pub fn encode_character_login(id: i16, slot: i32, tick: u32) -> Vec<u8> {
    let mut out = vec![0u8; MSG_CHARACTER_LOGIN_SIZE];
    write_header(
        &mut out,
        MSG_CHARACTER_LOGIN_SIZE as u16,
        MSG_CHARACTER_LOGIN_OPCODE,
        id,
        tick,
    );
    wr_i32(&mut out, 12, slot);
    out
}

/// Encodes a 12-byte signal frame (`MSG_STANDARD`).
#[must_use]
pub fn encode_signal(opcode: i16, id: i16, tick: u32) -> Vec<u8> {
    encode_standard(opcode, id, tick).to_vec()
}

/// Encodes `_MSG_Action` (`52B`) movement request.
#[must_use]
pub fn encode_move(id: i16, from_x: i32, from_y: i32, to_x: i32, to_y: i32, speed: i32, tick: u32) -> Vec<u8> {
    MsgAction {
        id,
        client_tick: tick,
        pos_x: from_x as i16,
        pos_y: from_y as i16,
        effect: 0,
        speed,
        route: [0u8; 24],
        target_x: to_x as i16,
        target_y: to_y as i16,
    }
    .encode(MSG_ACTION_OPCODE)
    .to_vec()
}

/// Encodes `_MSG_AttackOne` (`72B`) melee attack request.
#[must_use]
pub fn encode_attack_one(id: i16, x: i32, y: i32, tx: i32, ty: i32, target: u16, tick: u32) -> Vec<u8> {
    let mut msg = MsgAttack {
        id,
        client_tick: tick,
        pos_x: x as u16,
        pos_y: y as u16,
        target_x: tx as u16,
        target_y: ty as u16,
        attacker_id: id as u16,
        motion: 4,
        skill_index: -1,
        ..MsgAttack::default()
    };
    msg.dam[0] = DamageEntry {
        target_id: target,
        damage: -2,
    };
    msg.encode_one(MSG_ATTACK_ONE_OPCODE).to_vec()
}

/// Encodes `_MSG_UseItem` (`36B`).
#[must_use]
pub fn encode_use_item(id: i16, slot: i32, dest_type: i32, dest_pos: i32, x: i32, y: i32, tick: u32) -> Vec<u8> {
    let mut out = vec![0u8; MSG_USE_ITEM_SIZE];
    write_header(&mut out, MSG_USE_ITEM_SIZE as u16, MSG_USE_ITEM_OPCODE, id, tick);
    wr_i32(&mut out, 12, ITEM_PLACE_CARRY);
    wr_i32(&mut out, 16, slot);
    wr_i32(&mut out, 20, dest_type);
    wr_i32(&mut out, 24, dest_pos);
    wr_u16(&mut out, 28, x as u16);
    wr_u16(&mut out, 30, y as u16);
    out
}

/// Encodes `_MSG_Trade` (`156B`).
#[must_use]
pub fn encode_trade(
    id: i16,
    opponent: u16,
    carry: &[Item; MAX_CARRY],
    slots: &[usize],
    money: i32,
    check: bool,
    tick: u32,
) -> Vec<u8> {
    let mut items = [Item::empty(); MAX_TRADE];
    let mut carry_pos = [-1i8; MAX_TRADE];
    for (i, &slot) in slots.iter().take(MAX_TRADE).enumerate() {
        items[i] = carry[slot];
        carry_pos[i] = slot as i8;
    }
    MsgTradeWire {
        key_word: 0,
        check_sum: 0,
        client_tick: tick,
        items,
        carry_pos,
        trade_money: money,
        my_check: u8::from(check),
        opponent_id: opponent,
    }
    .encode(id)
    .to_vec()
}

/// Encodes `_MSG_GetItem` (`28B`).
#[must_use]
pub fn encode_get_item(id: i16, item_id: u16, gx: i32, gy: i32, slot: usize, tick: u32) -> Vec<u8> {
    MsgGetItemWire {
        dest_type: ITEM_PLACE_CARRY,
        dest_pos: slot as i32,
        item_id,
        grid_x: gx as u16,
        grid_y: gy as u16,
    }
    .encode(id, tick)
    .to_vec()
}

/// Encodes `_MSG_DropItem` (`32B`).
#[must_use]
pub fn encode_drop_item(id: i16, slot: usize, x: i32, y: i32, tick: u32) -> Vec<u8> {
    MsgDropItemWire {
        sour_type: ITEM_PLACE_CARRY,
        sour_pos: slot as i32,
        rotate: 0,
        grid_x: x as u16,
        grid_y: y as u16,
        item_id: 0,
    }
    .encode(id, tick)
    .to_vec()
}

/// Encodes `_MSG_CombineItem*` (`84B`).
#[must_use]
pub fn encode_combine(opcode: i16, id: i16, carry: &[Item; MAX_CARRY], slots: &[usize], tick: u32) -> Vec<u8> {
    let mut items = [Item::empty(); MAX_COMBINE];
    let mut inven_pos = [-1i8; MAX_COMBINE];
    for (i, &slot) in slots.iter().take(MAX_COMBINE).enumerate() {
        items[i] = carry[slot];
        inven_pos[i] = slot as i8;
    }
    MsgCombineItemWire { items, inven_pos }
        .encode(opcode, id, tick)
        .to_vec()
}

/// Encodes `_MSG_REQShopList` (`16B`).
#[must_use]
pub fn encode_req_shop_list(id: i16, npc_id: u16, tick: u32) -> Vec<u8> {
    MsgReqShopListWire { target_id: npc_id }.encode(id, tick).to_vec()
}

/// Encodes `_MSG_Buy` (`24B`).
#[must_use]
pub fn encode_buy(id: i16, npc_id: u16, shop_pos: usize, carry_slot: usize, tick: u32) -> Vec<u8> {
    MsgBuyWire {
        raw_size: MSG_BUY_SIZE as u16,
        client_tick: tick,
        target_id: npc_id,
        target_carry_pos: shop_pos as i16,
        my_carry_pos: carry_slot as i16,
        coin: 0,
    }
    .encode(id)
    .to_vec()
}

/// Encodes `_MSG_Sell` (`20B`).
#[must_use]
pub fn encode_sell(id: i16, npc_id: u16, slot: usize, tick: u32) -> Vec<u8> {
    MsgSellWire {
        id,
        client_tick: tick,
        target_id: npc_id,
        my_type: ITEM_PLACE_CARRY as i16,
        my_pos: slot as i16,
    }
    .encode()
    .to_vec()
}

/// Encodes `_MSG_DeleteItem` (`20B`).
#[must_use]
pub fn encode_delete_item(id: i16, slot: usize, item_index: i16, tick: u32) -> Vec<u8> {
    MsgDeleteItemWire {
        slot: slot as i32,
        item_index: i32::from(item_index),
    }
    .encode(id, tick)
    .to_vec()
}

/// Encodes `_MSG_MessageChat` (`140B`).
#[must_use]
pub fn encode_chat(id: i16, text: &str, tick: u32) -> Vec<u8> {
    encode_message_chat(MSG_MESSAGE_CHAT_OPCODE, id, tick, text.as_bytes()).to_vec()
}

/// Encodes `_MSG_MessageWhisper` (`160B`).
#[must_use]
pub fn encode_whisper(id: i16, to: &str, text: &str, tick: u32) -> Vec<u8> {
    let mut mob_name = [0u8; NAME_LENGTH];
    copy_cstr(&mut mob_name, to);
    let mut msg = [0u8; 128];
    copy_cstr(&mut msg, text);
    MsgMessageWhisperWire {
        id,
        mob_name,
        text: msg,
        color: 0,
    }
    .encode(tick)
    .to_vec()
}

/// Encodes `_MSG_SendReqParty` (`44B`).
#[must_use]
pub fn encode_req_party(id: i16, cls: usize, level: i32, name: &str, target_id: i32, tick: u32) -> Vec<u8> {
    let mut mob_name = [0u8; NAME_LENGTH];
    copy_cstr(&mut mob_name, name);
    let leader = PartyMemberWire {
        class: cls as u8,
        party_pos: 0,
        level: level as i16,
        max_hp: 0,
        hp: 0,
        party_id: id,
        mob_name: &mob_name,
    };
    encode_send_req_party(MSG_SEND_REQ_PARTY_OPCODE, id, tick, &leader, target_id).to_vec()
}

/// Encodes `_MSG_AcceptParty` (`32B`).
#[must_use]
pub fn encode_accept_party(id: i16, leader_id: i16, leader_name: &str, tick: u32) -> Vec<u8> {
    let mut out = vec![0u8; MSG_ACCEPT_PARTY_SIZE];
    write_header(
        &mut out,
        MSG_ACCEPT_PARTY_SIZE as u16,
        MSG_ACCEPT_PARTY_OPCODE,
        id,
        tick,
    );
    wr_i16(&mut out, 12, leader_id);
    copy_cstr(&mut out[14..30], leader_name);
    out
}

/// Encodes `_MSG_RemoveParty` (`16B`).
#[must_use]
pub fn encode_remove_party(id: i16, tick: u32) -> Vec<u8> {
    encode_standard_parm(MSG_REMOVE_PARTY_OPCODE, id, tick, 0).to_vec()
}
