//! Server-to-client packet decoder producing typed [`ServerPacket`] events.

use dbsrv_core::protocol::account_codec::{decode_item, decode_score};
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::mob_codec::decode_mob;
use dbsrv_core::protocol::types::{Item, Score};
use dbsrv_core::protocol::{ITEM_SIZE, MOB_SIZE, SCORE_SIZE};
use tmsrv_core::packets::attack_wire::MSG_ATTACK_TWO_OPCODE;
use tmsrv_core::packets::client_packets::{MSG_STANDARD_SIZE, MsgActionWire, decode_header};
use tmsrv_core::packets::combine_wire::MSG_COMBINE_COMPLETE_OPCODE;
use tmsrv_core::packets::item_shop_wire::{
    MSG_CNF_DROP_ITEM_SIZE, MSG_CNF_GET_ITEM_SIZE, MSG_DECAY_ITEM_SIZE, MSG_SELL_SIZE,
};
use tmsrv_core::packets::item_wire::{
    MSG_CLOSE_SHOP_OPCODE, MSG_CNF_DROP_ITEM_OPCODE, MSG_CNF_GET_ITEM_OPCODE, MSG_SELL_OPCODE,
};
use tmsrv_core::packets::send_packets::{
    MSG_CNF_MOB_KILL_SIZE, MSG_MESSAGE_PANEL_SIZE, MSG_SEND_ITEM_SIZE, MSG_SET_HP_DAM_SIZE, MSG_SET_HP_MP_SIZE,
    MSG_UPDATE_CARRY_SIZE, MSG_UPDATE_ETC_SIZE, MSG_UPDATE_SCORE_SIZE,
};
use tmsrv_core::packets::social_wire::{
    MSG_MESSAGE_CHAT_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_SEND_REQ_PARTY_OPCODE, MsgSendReqPartyWire,
    MsgStandardParmWire,
};
use tmsrv_core::packets::trade_wire::{MSG_CNF_CHECK_OPCODE, MSG_QUIT_TRADE_OPCODE, MSG_TRADE_OPCODE, MsgTradeWire};
use tmsrv_core::packets::whisper_wire::MSG_MESSAGE_WHISPER_OPCODE;
use tmsrv_core::packets::{MSG_CREATE_ITEM_SIZE, MSG_CREATE_MOB_SIZE};
use tmsrv_core::tables::client_message_tables::{
    MSG_ACCOUNT_SECURE_CLIENT_OPCODE, MSG_ACTION2_OPCODE, MSG_ACTION3_OPCODE,
};
use tmsrv_core::tables::db_message_tables::{
    MSG_CNF_ACCOUNT_LOGIN_OPCODE, MSG_CNF_CHARACTER_LOGIN_OPCODE, MSG_CNF_CHARACTER_LOGOUT_OPCODE,
};
use tmsrv_core::tables::{
    MAX_CARRY, MAX_TARGET, MSG_ACTION_OPCODE, MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE, MSG_CNF_ADD_PARTY_OPCODE,
    MSG_CNF_MOB_KILL_OPCODE, MSG_CREATE_ITEM_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_CREATE_MOB_TRADE_OPCODE,
    MSG_DECAY_ITEM_OPCODE, MSG_MESSAGE_PANEL_OPCODE, MSG_REMOVE_MOB_OPCODE, MSG_SEND_ITEM_OPCODE,
    MSG_SET_HP_DAM_OPCODE, MSG_SET_HP_MP_OPCODE, MSG_SHOP_LIST_OPCODE, MSG_UPDATE_CARRY_OPCODE, MSG_UPDATE_ETC_OPCODE,
    MSG_UPDATE_SCORE_OPCODE,
};

use super::MSG_ACCOUNT_SECURE_FAIL_OPCODE;
use crate::world::{clean_mob_name, latin1_cstr};

fn rd_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn rd_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Parsed server-to-client packet relevant to bot state updates.
#[derive(Debug)]
pub enum ServerPacket {
    MessagePanel(String),
    CnfAccountLogin,
    AccountSecureOk,
    AccountSecureFail,
    CnfCharacterLogin {
        client_id: i32,
        pos_x: i32,
        pos_y: i32,
        mob: Box<Mob>,
        client_tick: u32,
    },
    CnfCharacterLogout,
    CreateMob {
        mob_id: i32,
        pos_x: i32,
        pos_y: i32,
        name: String,
        score: Option<Score>,
    },
    RemoveMob {
        mob_id: i32,
    },
    Action {
        opcode: i16,
        mob_id: i32,
        pos_x: i32,
        pos_y: i32,
        target_x: i32,
        target_y: i32,
        speed: i32,
        effect: i32,
    },
    CreateItem {
        item_id: u16,
        grid_x: i32,
        grid_y: i32,
        item: Item,
    },
    DecayItem {
        item_id: u16,
    },
    CnfGetItem {
        dest_type: i32,
        dest_pos: i32,
        item: Item,
    },
    CnfDropItem {
        sour_type: i32,
        sour_pos: i32,
    },
    Sell {
        my_type: i32,
        my_pos: i32,
    },
    SendItem {
        dest_type: i32,
        dest_pos: i32,
        item: Item,
    },
    UpdateCarry {
        carry: Box<[Item; MAX_CARRY]>,
        coin: i32,
    },
    UpdateEtc {
        coin: i32,
    },
    UpdateScore {
        mob_id: i32,
        score: Score,
    },
    SetHpMp {
        hp: i32,
    },
    SetHpDam {
        mob_id: i32,
        hp: i32,
    },
    Attack {
        hits: Vec<(i32, i32)>,
    },
    CnfMobKill {
        killed_mob: i32,
        killer: i32,
    },
    Trade {
        opponent_id: i32,
    },
    CnfCheck,
    QuitTrade,
    SendReqParty {
        leader_party_id: i32,
    },
    CnfAddParty,
    RemoveParty,
    CombineComplete {
        parm: i32,
    },
    ShopList,
    CloseShop,
    ChatRecv,
    Ignored,
}

/// Decodes a decrypted server packet frame into a typed [`ServerPacket`].
#[must_use]
pub fn decode_server_packet(raw: &[u8]) -> ServerPacket {
    let Some(hdr) = decode_header(raw) else {
        return ServerPacket::Ignored;
    };
    let id = i32::from(hdr.id);
    match hdr.msg_type {
        MSG_MESSAGE_PANEL_OPCODE if raw.len() >= MSG_STANDARD_SIZE => {
            let end = raw.len().min(MSG_MESSAGE_PANEL_SIZE);
            ServerPacket::MessagePanel(latin1_cstr(&raw[12..end]))
        }
        MSG_CNF_ACCOUNT_LOGIN_OPCODE => ServerPacket::CnfAccountLogin,
        MSG_ACCOUNT_SECURE_CLIENT_OPCODE => ServerPacket::AccountSecureOk,
        MSG_ACCOUNT_SECURE_FAIL_OPCODE => ServerPacket::AccountSecureFail,
        MSG_CNF_CHARACTER_LOGIN_OPCODE if raw.len() >= 1044 => ServerPacket::CnfCharacterLogin {
            client_id: i32::from(rd_u16(raw, 1042)),
            pos_x: i32::from(rd_i16(raw, 12)),
            pos_y: i32::from(rd_i16(raw, 14)),
            mob: Box::new(decode_mob(&raw[16..16 + MOB_SIZE])),
            client_tick: hdr.client_tick,
        },
        MSG_CNF_CHARACTER_LOGOUT_OPCODE => ServerPacket::CnfCharacterLogout,
        MSG_CREATE_MOB_OPCODE | MSG_CREATE_MOB_TRADE_OPCODE if raw.len() >= MSG_CREATE_MOB_SIZE => {
            let score = (hdr.msg_type == MSG_CREATE_MOB_OPCODE).then(|| decode_score(&raw[136..136 + SCORE_SIZE]));
            ServerPacket::CreateMob {
                mob_id: i32::from(rd_u16(raw, 16)),
                pos_x: i32::from(rd_i16(raw, 12)),
                pos_y: i32::from(rd_i16(raw, 14)),
                name: clean_mob_name(&raw[18..34]),
                score,
            }
        }
        MSG_REMOVE_MOB_OPCODE => ServerPacket::RemoveMob { mob_id: id },
        MSG_ACTION_OPCODE | MSG_ACTION2_OPCODE | MSG_ACTION3_OPCODE => {
            let Some(act) = MsgActionWire::decode(raw) else {
                return ServerPacket::Ignored;
            };
            ServerPacket::Action {
                opcode: hdr.msg_type,
                mob_id: id,
                pos_x: i32::from(act.pos_x),
                pos_y: i32::from(act.pos_y),
                target_x: i32::from(act.target_x),
                target_y: i32::from(act.target_y),
                speed: act.speed,
                effect: act.effect,
            }
        }
        MSG_CREATE_ITEM_OPCODE if raw.len() >= MSG_CREATE_ITEM_SIZE => ServerPacket::CreateItem {
            item_id: rd_u16(raw, 16),
            grid_x: i32::from(rd_u16(raw, 12)),
            grid_y: i32::from(rd_u16(raw, 14)),
            item: decode_item(&raw[18..18 + ITEM_SIZE]),
        },
        MSG_DECAY_ITEM_OPCODE if raw.len() >= MSG_DECAY_ITEM_SIZE => ServerPacket::DecayItem {
            item_id: rd_i32(raw, 12) as u16,
        },
        MSG_CNF_GET_ITEM_OPCODE if raw.len() >= MSG_CNF_GET_ITEM_SIZE => ServerPacket::CnfGetItem {
            dest_type: rd_i32(raw, 12),
            dest_pos: rd_i32(raw, 16),
            item: decode_item(&raw[20..20 + ITEM_SIZE]),
        },
        MSG_CNF_DROP_ITEM_OPCODE if raw.len() >= MSG_CNF_DROP_ITEM_SIZE => ServerPacket::CnfDropItem {
            sour_type: rd_i32(raw, 12),
            sour_pos: rd_i32(raw, 16),
        },
        MSG_SELL_OPCODE if raw.len() >= MSG_SELL_SIZE => ServerPacket::Sell {
            my_type: i32::from(rd_i16(raw, 14)),
            my_pos: i32::from(rd_i16(raw, 16)),
        },
        MSG_SEND_ITEM_OPCODE if raw.len() >= MSG_SEND_ITEM_SIZE => ServerPacket::SendItem {
            dest_type: i32::from(rd_i16(raw, 12)),
            dest_pos: i32::from(rd_i16(raw, 14)),
            item: decode_item(&raw[16..16 + ITEM_SIZE]),
        },
        MSG_UPDATE_CARRY_OPCODE if raw.len() >= MSG_UPDATE_CARRY_SIZE => {
            let mut carry = Box::new([Item::empty(); MAX_CARRY]);
            for (i, slot) in carry.iter_mut().enumerate() {
                let off = 12 + i * ITEM_SIZE;
                *slot = decode_item(&raw[off..off + ITEM_SIZE]);
            }
            ServerPacket::UpdateCarry {
                carry,
                coin: rd_i32(raw, 524),
            }
        }
        MSG_UPDATE_ETC_OPCODE if raw.len() >= MSG_UPDATE_ETC_SIZE => ServerPacket::UpdateEtc { coin: rd_i32(raw, 40) },
        MSG_UPDATE_SCORE_OPCODE if raw.len() >= MSG_UPDATE_SCORE_SIZE => ServerPacket::UpdateScore {
            mob_id: id,
            score: decode_score(&raw[12..12 + SCORE_SIZE]),
        },
        MSG_SET_HP_MP_OPCODE if raw.len() >= MSG_SET_HP_MP_SIZE => ServerPacket::SetHpMp { hp: rd_i32(raw, 12) },
        MSG_SET_HP_DAM_OPCODE if raw.len() >= MSG_SET_HP_DAM_SIZE => ServerPacket::SetHpDam {
            mob_id: id,
            hp: rd_i32(raw, 12),
        },
        MSG_ATTACK_ONE_OPCODE | MSG_ATTACK_TWO_OPCODE | MSG_ATTACK_OPCODE => {
            let mut hits = Vec::new();
            if raw.len() > 60 {
                let count = ((raw.len() - 60) / 8).min(MAX_TARGET);
                for i in 0..count {
                    let base = 60 + i * 8;
                    let target = i32::from(rd_u16(raw, base));
                    let damage = rd_i32(raw, base + 4);
                    if damage > 0 {
                        hits.push((target, damage));
                    }
                }
            }
            ServerPacket::Attack { hits }
        }
        MSG_CNF_MOB_KILL_OPCODE if raw.len() >= MSG_CNF_MOB_KILL_SIZE => ServerPacket::CnfMobKill {
            killed_mob: i32::from(rd_u16(raw, 16)),
            killer: i32::from(rd_u16(raw, 18)),
        },
        MSG_TRADE_OPCODE => MsgTradeWire::decode(raw).map_or(ServerPacket::Ignored, |t| ServerPacket::Trade {
            opponent_id: i32::from(t.opponent_id),
        }),
        MSG_CNF_CHECK_OPCODE => ServerPacket::CnfCheck,
        MSG_QUIT_TRADE_OPCODE => ServerPacket::QuitTrade,
        MSG_SEND_REQ_PARTY_OPCODE => {
            MsgSendReqPartyWire::decode(raw).map_or(ServerPacket::Ignored, |p| ServerPacket::SendReqParty {
                leader_party_id: i32::from(p.party_id),
            })
        }
        MSG_CNF_ADD_PARTY_OPCODE => ServerPacket::CnfAddParty,
        MSG_REMOVE_PARTY_OPCODE => ServerPacket::RemoveParty,
        MSG_COMBINE_COMPLETE_OPCODE => MsgStandardParmWire::decode(raw).map_or(ServerPacket::Ignored, |p| {
            ServerPacket::CombineComplete { parm: p.parm }
        }),
        MSG_SHOP_LIST_OPCODE => ServerPacket::ShopList,
        MSG_CLOSE_SHOP_OPCODE => ServerPacket::CloseShop,
        MSG_MESSAGE_CHAT_OPCODE | MSG_MESSAGE_WHISPER_OPCODE => ServerPacket::ChatRecv,
        _ => ServerPacket::Ignored,
    }
}
