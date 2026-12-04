//! Additional client-to-server wire packet encoders used by the 82 scenario suites (`sc_*.cpp`).

use dbsrv_core::protocol::types::Item;
use tmsrv_core::packets::client_packets::{
    MSG_ACCOUNT_SECURE_SIZE, MSG_CREATE_CHARACTER_SIZE, MSG_DELETE_CHARACTER_SIZE, MSG_MESSAGE_LOG_SIZE,
    MSG_MOTION_SIZE, MSG_REQ_TRANSPER_SIZE, MSG_SET_SHORT_SKILL_SIZE,
};
use tmsrv_core::packets::item_shop_wire::{MsgDropItemWire, MsgGetItemWire};
use tmsrv_core::packets::item_wire::{MsgDeleteItemWire, MsgPutoutSealWire, MsgSplitItemWire, MsgUpdateItemWire};
use tmsrv_core::packets::social_wire::{
    MSG_ACCEPT_PARTY_OPCODE, MSG_ACCEPT_PARTY_SIZE, MSG_GUILD_ALLY_OPCODE, MSG_SEND_REQ_PARTY_OPCODE,
    MsgSendReqPartyWire, MsgStandardParm2Wire,
};
use tmsrv_core::packets::trade_wire::{MsgReqBuyWire, MsgSendAutoTradeWire, MsgTradeWire, MsgTradingItemWire};
use tmsrv_core::packets::write_header;
use tmsrv_core::tables::client_message_tables::{
    MSG_ACCOUNT_SECURE_CLIENT_OPCODE, MSG_CREATE_CHARACTER_OPCODE, MSG_DELETE_CHARACTER_OPCODE, MSG_MESSAGE_LOG_OPCODE,
    MSG_REQ_TRANSPER_CLIENT_OPCODE, MSG_SET_SHORT_SKILL_OPCODE,
};
use tmsrv_core::tables::{
    MAX_AUTOTRADE, MAX_AUTOTRADETITLE, MAX_ROUTE, MAX_TRADE, MSG_ACTION_OPCODE, MSG_MOTION_OPCODE,
    MSG_SEND_AUTO_TRADE_OPCODE, NAME_LENGTH,
};

use crate::packet::write_cstr;

#[must_use]
pub fn encode_create_character(id: i16, tick: u32, slot: i32, name: &str, cls: i32) -> Vec<u8> {
    let mut b = vec![0u8; MSG_CREATE_CHARACTER_SIZE];
    write_header(
        &mut b,
        MSG_CREATE_CHARACTER_SIZE as u16,
        MSG_CREATE_CHARACTER_OPCODE,
        id,
        tick,
    );
    b[12..16].copy_from_slice(&slot.to_le_bytes());
    write_cstr(&mut b[16..32], name);
    b[32..36].copy_from_slice(&cls.to_le_bytes());
    b
}

#[must_use]
pub fn encode_delete_character(id: i16, tick: u32, slot: i32, name: &str, pass: &str) -> Vec<u8> {
    let mut b = vec![0u8; MSG_DELETE_CHARACTER_SIZE];
    write_header(
        &mut b,
        MSG_DELETE_CHARACTER_SIZE as u16,
        MSG_DELETE_CHARACTER_OPCODE,
        id,
        tick,
    );
    b[12..16].copy_from_slice(&slot.to_le_bytes());
    write_cstr(&mut b[16..32], name);
    write_cstr(&mut b[32..48], pass);
    b
}

#[must_use]
pub fn encode_account_secure(id: i16, tick: u32, token: &str, change: bool) -> Vec<u8> {
    let mut b = vec![0u8; MSG_ACCOUNT_SECURE_SIZE];
    write_header(
        &mut b,
        MSG_ACCOUNT_SECURE_SIZE as u16,
        MSG_ACCOUNT_SECURE_CLIENT_OPCODE,
        id,
        tick,
    );
    write_cstr(&mut b[12..20], token);
    b[28..32].copy_from_slice(&i32::from(change).to_le_bytes());
    b
}

#[must_use]
pub fn encode_req_transper(id: i16, tick: u32, slot: i32, old_name: &str, new_name: &str) -> Vec<u8> {
    let mut b = vec![0u8; MSG_REQ_TRANSPER_SIZE];
    write_header(
        &mut b,
        MSG_REQ_TRANSPER_SIZE as u16,
        MSG_REQ_TRANSPER_CLIENT_OPCODE,
        id,
        tick,
    );
    b[16..20].copy_from_slice(&slot.to_le_bytes());
    write_cstr(&mut b[20..36], old_name);
    write_cstr(&mut b[36..52], new_name);
    b
}

#[must_use]
pub fn encode_message_log(id: i16, tick: u32, text: &str) -> Vec<u8> {
    let mut b = vec![0u8; MSG_MESSAGE_LOG_SIZE];
    write_header(&mut b, MSG_MESSAGE_LOG_SIZE as u16, MSG_MESSAGE_LOG_OPCODE, id, tick);
    write_cstr(&mut b[12..140], text);
    b
}

#[must_use]
pub fn encode_motion(id: i16, tick: u32, motion: i16) -> Vec<u8> {
    let mut b = vec![0u8; MSG_MOTION_SIZE];
    write_header(&mut b, MSG_MOTION_SIZE as u16, MSG_MOTION_OPCODE, id, tick);
    b[12..14].copy_from_slice(&motion.to_le_bytes());
    b
}

#[must_use]
pub fn encode_set_short_skill(id: i16, tick: u32, skills: &[u8; 20]) -> Vec<u8> {
    let mut b = vec![0u8; MSG_SET_SHORT_SKILL_SIZE];
    write_header(
        &mut b,
        MSG_SET_SHORT_SKILL_SIZE as u16,
        MSG_SET_SHORT_SKILL_OPCODE,
        id,
        tick,
    );
    b[12..32].copy_from_slice(skills);
    b
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_action_route(
    id: i16,
    tick: u32,
    pos_x: i16,
    pos_y: i16,
    target_x: i16,
    target_y: i16,
    speed: i32,
    route: &[u8; MAX_ROUTE],
) -> Vec<u8> {
    let mut b = vec![0u8; 52];
    write_header(&mut b, 52, MSG_ACTION_OPCODE, id, tick);
    b[12..14].copy_from_slice(&pos_x.to_le_bytes());
    b[14..16].copy_from_slice(&pos_y.to_le_bytes());
    b[20..24].copy_from_slice(&speed.to_le_bytes());
    b[24..48].copy_from_slice(route);
    b[48..50].copy_from_slice(&target_x.to_le_bytes());
    b[50..52].copy_from_slice(&target_y.to_le_bytes());
    b
}

#[must_use]
pub fn encode_sell_op(id: i16, tick: u32, opcode: i16, npc: u16, my_type: i16, my_pos: i16) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    write_header(&mut b, 20, opcode, id, tick);
    b[12..14].copy_from_slice(&npc.to_le_bytes());
    b[14..16].copy_from_slice(&my_type.to_le_bytes());
    b[16..18].copy_from_slice(&my_pos.to_le_bytes());
    b
}

#[must_use]
pub fn encode_drop_item(id: i16, tick: u32, sour_type: i32, sour_pos: i32, gx: u16, gy: u16) -> Vec<u8> {
    MsgDropItemWire {
        sour_type,
        sour_pos,
        rotate: 0,
        grid_x: gx,
        grid_y: gy,
        item_id: 0,
    }
    .encode(id, tick)
    .to_vec()
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_get_item(id: i16, tick: u32, dest_type: i32, dest_pos: i32, item_id: u16, gx: u16, gy: u16) -> Vec<u8> {
    MsgGetItemWire {
        dest_type,
        dest_pos,
        item_id,
        grid_x: gx,
        grid_y: gy,
    }
    .encode(id, tick)
    .to_vec()
}

#[must_use]
pub fn encode_delete_item(id: i16, tick: u32, slot: i32, item_index: i32) -> Vec<u8> {
    MsgDeleteItemWire { slot, item_index }.encode(id, tick).to_vec()
}

#[must_use]
pub fn encode_split_item(id: i16, tick: u32, slot: i32, item_index: i32, num: i32) -> Vec<u8> {
    MsgSplitItemWire { slot, item_index, num }.encode(id, tick).to_vec()
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_putout_seal(
    id: i16,
    tick: u32,
    sour_type: i32,
    sour_pos: i32,
    dest_type: i32,
    dest_pos: i32,
    mob_name: &str,
) -> Vec<u8> {
    let mut name = [0u8; NAME_LENGTH];
    write_cstr(&mut name, mob_name);
    MsgPutoutSealWire {
        sour_type,
        sour_pos,
        dest_type,
        dest_pos,
        grid_x: 0,
        grid_y: 0,
        warp_id: 0,
        mob_name: name,
    }
    .encode(id, tick)
    .to_vec()
}

#[must_use]
pub fn encode_update_item(id: i16, tick: u32, item_id: i32, state: i16) -> Vec<u8> {
    MsgUpdateItemWire {
        id,
        client_tick: tick,
        item_id,
        state,
        height: 0,
        dummy: 0,
    }
    .encode()
    .to_vec()
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_trading_item_warp(
    id: i16,
    tick: u32,
    src_place: u8,
    src_slot: u8,
    dest_place: u8,
    dest_slot: u8,
    warp_id: u16,
) -> Vec<u8> {
    MsgTradingItemWire {
        dest_place,
        dest_slot,
        src_place,
        src_slot,
        warp_id,
    }
    .encode(id, tick)
    .to_vec()
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_trade(
    id: i16,
    tick: u32,
    items: [Item; MAX_TRADE],
    carry_pos: [i8; MAX_TRADE],
    trade_money: i32,
    my_check: u8,
    opponent_id: u16,
) -> Vec<u8> {
    MsgTradeWire {
        key_word: 0,
        check_sum: 0,
        client_tick: tick,
        items,
        carry_pos,
        trade_money,
        my_check,
        opponent_id,
    }
    .encode(id)
    .to_vec()
}

#[must_use]
pub fn encode_send_auto_trade(
    id: i16,
    tick: u32,
    title: &str,
    items: [Item; MAX_AUTOTRADE],
    carry_pos: [i8; MAX_AUTOTRADE],
    coin: [i32; MAX_AUTOTRADE],
) -> Vec<u8> {
    let mut t = [0u8; MAX_AUTOTRADETITLE];
    write_cstr(&mut t, title);
    MsgSendAutoTradeWire {
        title: t,
        items,
        carry_pos,
        coin,
        tax: 0,
        index: 0,
    }
    .encode(MSG_SEND_AUTO_TRADE_OPCODE, id, tick)
    .to_vec()
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn encode_req_buy(id: i16, tick: u32, pos: i32, target_id: u16, price: i32, tax: i32, item: Item) -> Vec<u8> {
    MsgReqBuyWire {
        pos,
        target_id,
        price,
        tax,
        item,
    }
    .encode(id, tick)
    .to_vec()
}

#[must_use]
pub fn encode_send_req_party(id: i16, tick: u32, party_id: i16, target_id: i32) -> Vec<u8> {
    MsgSendReqPartyWire::encode(MSG_SEND_REQ_PARTY_OPCODE, id, tick, party_id, &[], target_id).to_vec()
}

#[must_use]
pub fn encode_accept_party(id: i16, tick: u32, leader_id: i16, mob_name: &str) -> Vec<u8> {
    let mut b = vec![0u8; MSG_ACCEPT_PARTY_SIZE];
    write_header(&mut b, MSG_ACCEPT_PARTY_SIZE as u16, MSG_ACCEPT_PARTY_OPCODE, id, tick);
    b[12..14].copy_from_slice(&leader_id.to_le_bytes());
    write_cstr(&mut b[14..30], mob_name);
    b
}

#[must_use]
pub fn encode_guild_ally(id: i16, tick: u32, guild: i32, ally: i32) -> Vec<u8> {
    MsgStandardParm2Wire::encode(MSG_GUILD_ALLY_OPCODE, id, tick, guild, ally).to_vec()
}
