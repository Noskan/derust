//! Delegated client opcode router (`is_delegated_client_opcode` -> `tmsrv-core` Slices 14–22).

use dbsrv_core::protocol::market_wire::MSG_MARKET_REQ_OPCODE;
use tmsrv_core::packets::attack_wire::MSG_ATTACK_TWO_OPCODE;
use tmsrv_core::packets::combine_wire::{
    MSG_COMBINE_ITEM_AGATHA_OPCODE, MSG_COMBINE_ITEM_AILYN_OPCODE, MSG_COMBINE_ITEM_ALQUIMIA_OPCODE,
    MSG_COMBINE_ITEM_EHRE_OPCODE, MSG_COMBINE_ITEM_EXTRACAO_OPCODE, MSG_COMBINE_ITEM_LINDY_OPCODE,
    MSG_COMBINE_ITEM_ODIN_OPCODE, MSG_COMBINE_ITEM_ODIN2_OPCODE, MSG_COMBINE_ITEM_OPCODE,
    MSG_COMBINE_ITEM_SHANY_OPCODE, MSG_COMBINE_ITEM_TINY_OPCODE,
};
use tmsrv_core::packets::item_wire::{
    MSG_BUY_OPCODE, MSG_CAPSULE_INFO_OPCODE, MSG_DELETE_ITEM_OPCODE, MSG_DEPOSIT_OPCODE, MSG_DROP_ITEM_OPCODE,
    MSG_GET_ITEM_OPCODE, MSG_PUTOUT_SEAL_OPCODE, MSG_SELL_OPCODE, MSG_SPLIT_ITEM_OPCODE, MSG_WITHDRAW_OPCODE,
    MsgUpdateItemWire,
};
use tmsrv_core::packets::send_packets::MsgUpdateItem;
use tmsrv_core::packets::social_wire::{
    MSG_ACCEPT_PARTY_OPCODE, MSG_CHALLANGE_CONFIRM_OPCODE, MSG_CHALLANGE_OPCODE, MSG_GUILD_ALLY_OPCODE,
    MSG_INVITE_GUILD_OPCODE, MSG_MESSAGE_CHAT_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_SEND_REQ_PARTY_OPCODE,
    MSG_WAR_OPCODE,
};
use tmsrv_core::packets::trade_wire::{
    MSG_DEPRIVATE_OPCODE, MSG_QUIT_TRADE_OPCODE, MSG_REQ_BUY_OPCODE, MSG_REQ_SHOP_LIST_OPCODE,
    MSG_REQ_TRADE_LIST_OPCODE, MSG_TRADE_OPCODE, MSG_TRADING_ITEM_OPCODE,
};
use tmsrv_core::packets::use_item_wire::MSG_USE_ITEM_OPCODE;
use tmsrv_core::packets::whisper_wire::MSG_MESSAGE_WHISPER_OPCODE;
use tmsrv_core::packets::world_wire::{
    MSG_CHANGE_CITY_OPCODE, MSG_NO_VIEW_MOB_OPCODE, MSG_QUEST_OPCODE, MSG_REQ_RANKING_OPCODE, MSG_REQ_TELEPORT_OPCODE,
};
use tmsrv_core::systems::attack::exec_msg_attack;
use tmsrv_core::systems::castle_zakum::castle_open_gate;
use tmsrv_core::systems::combine_basic::{
    exec_msg_combine_agatha, exec_msg_combine_ailyn, exec_msg_combine_item, exec_msg_combine_tiny,
};
use tmsrv_core::systems::combine_craft::{
    exec_msg_combine_alquimia, exec_msg_combine_extracao, exec_msg_combine_lindy, exec_msg_combine_shany,
};
use tmsrv_core::systems::combine_ehre::exec_msg_combine_ehre;
use tmsrv_core::systems::combine_odin::exec_msg_combine_odin;
use tmsrv_core::systems::item_bank_inv::{
    exec_msg_capsule_info, exec_msg_delete_item, exec_msg_deposit, exec_msg_putout_seal, exec_msg_split_item,
    exec_msg_withdraw,
};
use tmsrv_core::systems::item_buy::exec_msg_buy;
use tmsrv_core::systems::item_pickup::exec_msg_get_item;
use tmsrv_core::systems::item_sell::exec_msg_sell;
use tmsrv_core::systems::item_world::{exec_msg_drop_item, exec_msg_update_item};
use tmsrv_core::systems::market::exec_msg_market_req;
use tmsrv_core::systems::qol_loot_filter::{MSG_QOL_LOOT_FILTER_OPCODE, exec_msg_qol_loot_filter};
use tmsrv_core::systems::qol_teleport::{MSG_QOL_TELEPORT_OPCODE, exec_msg_qol_teleport};
use tmsrv_core::systems::quest_ext_state::exec_msg_quest_ext;
use tmsrv_core::systems::social_chat::exec_msg_message_chat;
use tmsrv_core::systems::social_guild::{
    exec_msg_challange, exec_msg_challange_confirm, exec_msg_guild_ally, exec_msg_invite_guild, exec_msg_war,
};
use tmsrv_core::systems::social_party::{exec_msg_accept_party, exec_msg_remove_party, exec_msg_send_req_party};
use tmsrv_core::systems::trade_autotrade::{exec_msg_req_buy, exec_msg_send_auto_trade};
use tmsrv_core::systems::trade_misc::{
    exec_msg_deprivate, exec_msg_quit_trade, exec_msg_req_shop_list, exec_msg_req_trade_list,
};
use tmsrv_core::systems::trade_p2p::exec_msg_trade;
use tmsrv_core::systems::trade_swap::exec_msg_trading_item;
use tmsrv_core::systems::use_item_state::exec_msg_use_item;
use tmsrv_core::systems::whisper_chat::exec_msg_message_whisper;
use tmsrv_core::systems::world_misc::{
    exec_msg_change_city, exec_msg_no_view_mob, exec_msg_req_ranking, exec_msg_req_teleport,
};
use tmsrv_core::tables::spawn_tables::MSG_UPDATE_ITEM_OPCODE;
use tmsrv_core::tables::{MAX_ITEM, MSG_ATTACK_ONE_OPCODE, MSG_ATTACK_OPCODE, MSG_SEND_AUTO_TRADE_OPCODE};
use tmsrv_core::world::item_grid::in_half;

use super::TmWorld;
use crate::sink::LiveSink;

/// Dispatches all Slice 14–22 opcodes delegated by `client_message::process_client_message`.
pub fn dispatch_delegated_opcode(world: &mut TmWorld, sink: &mut LiveSink, opcode: u16, conn: usize, raw: &[u8]) {
    let op = opcode as i16;
    match op {
        MSG_MESSAGE_CHAT_OPCODE => world.with_social_ctx(|c| exec_msg_message_chat(c, sink, conn, raw)),
        MSG_MESSAGE_WHISPER_OPCODE => {
            world.with_whisper_ctx(|c| exec_msg_message_whisper(c, sink, conn, raw));
            world.sync_shared_scalars();
        }
        MSG_ATTACK_OPCODE | MSG_ATTACK_ONE_OPCODE | MSG_ATTACK_TWO_OPCODE => {
            world.with_attack_ctx(|c, hr| exec_msg_attack(c, sink, hr, conn, raw));
        }
        MSG_NO_VIEW_MOB_OPCODE => world.with_quest_ext_ctx(|c| exec_msg_no_view_mob(c.wq, sink, conn, raw)),
        MSG_REQ_RANKING_OPCODE => world.with_quest_ext_ctx(|c| exec_msg_req_ranking(c.wq, sink, conn, raw)),
        MSG_REQ_TELEPORT_OPCODE => world.with_quest_ext_ctx(|c| exec_msg_req_teleport(c.wq, sink, conn)),
        MSG_QOL_TELEPORT_OPCODE => {
            let g_torre_state = world.war_tower.gtorre_state;
            world.with_quest_ext_ctx(|c| exec_msg_qol_teleport(c.wq, sink, conn, raw, g_torre_state));
        }
        MSG_QOL_LOOT_FILTER_OPCODE => {
            world.with_quest_ext_ctx(|c| exec_msg_qol_loot_filter(c.wq, sink, conn, raw));
        }
        MSG_MARKET_REQ_OPCODE => world.with_trade_ctx(|c| exec_msg_market_req(c, sink, conn, raw)),
        MSG_CHANGE_CITY_OPCODE => world.with_quest_ext_ctx(|c| exec_msg_change_city(c.wq, sink, conn)),
        MSG_QUEST_OPCODE => world.with_quest_ext_ctx(|c| exec_msg_quest_ext(c, sink, conn, raw)),
        MSG_USE_ITEM_OPCODE => world.with_use_item_ctx(|c| exec_msg_use_item(c, sink, conn, raw)),
        MSG_GET_ITEM_OPCODE => world.with_item_handler_ctx(|c| exec_msg_get_item(c, sink, conn, raw)),
        MSG_DROP_ITEM_OPCODE => world.with_item_handler_ctx(|c| exec_msg_drop_item(c, sink, conn, raw)),
        MSG_BUY_OPCODE => world.with_item_handler_ctx(|c| exec_msg_buy(c, sink, conn, raw)),
        MSG_SELL_OPCODE => world.with_item_handler_ctx(|c| exec_msg_sell(c, sink, conn, raw)),
        MSG_WITHDRAW_OPCODE => world.with_item_handler_ctx(|c| exec_msg_withdraw(c, sink, conn, raw)),
        MSG_DEPOSIT_OPCODE => world.with_item_handler_ctx(|c| exec_msg_deposit(c, sink, conn, raw)),
        MSG_PUTOUT_SEAL_OPCODE => world.with_item_handler_ctx(|c| exec_msg_putout_seal(c, sink, conn, raw)),
        MSG_CAPSULE_INFO_OPCODE => world.with_item_handler_ctx(|c| exec_msg_capsule_info(c, sink, conn, raw)),
        MSG_DELETE_ITEM_OPCODE => world.with_item_handler_ctx(|c| exec_msg_delete_item(c, sink, conn, raw)),
        MSG_SPLIT_ITEM_OPCODE => world.with_item_handler_ctx(|c| exec_msg_split_item(c, sink, conn, raw)),
        MSG_UPDATE_ITEM_OPCODE => handle_update_item_or_castle_gate(world, sink, conn, raw),
        MSG_TRADING_ITEM_OPCODE => world.with_trade_ctx(|c| exec_msg_trading_item(c, sink, conn, raw)),
        MSG_TRADE_OPCODE => world.with_trade_ctx(|c| exec_msg_trade(c, sink, conn, raw)),
        MSG_QUIT_TRADE_OPCODE => world.with_trade_ctx(|c| exec_msg_quit_trade(c, sink, conn, raw)),
        MSG_REQ_SHOP_LIST_OPCODE => world.with_trade_ctx(|c| exec_msg_req_shop_list(c, sink, conn, raw)),
        MSG_DEPRIVATE_OPCODE => world.with_trade_ctx(|c| exec_msg_deprivate(c, sink, conn, raw)),
        MSG_SEND_AUTO_TRADE_OPCODE => world.with_trade_ctx(|c| exec_msg_send_auto_trade(c, sink, conn, raw)),
        MSG_REQ_BUY_OPCODE => world.with_trade_ctx(|c| exec_msg_req_buy(c, sink, conn, raw)),
        MSG_REQ_TRADE_LIST_OPCODE => world.with_trade_ctx(|c| exec_msg_req_trade_list(c, sink, conn, raw)),
        MSG_REMOVE_PARTY_OPCODE => world.with_social_ctx(|c| exec_msg_remove_party(c, sink, conn, raw)),
        MSG_SEND_REQ_PARTY_OPCODE => world.with_social_ctx(|c| exec_msg_send_req_party(c, sink, conn, raw)),
        MSG_ACCEPT_PARTY_OPCODE => world.with_social_ctx(|c| exec_msg_accept_party(c, sink, conn, raw)),
        MSG_CHALLANGE_OPCODE => world.with_social_ctx(|c| exec_msg_challange(c, sink, conn, raw)),
        MSG_CHALLANGE_CONFIRM_OPCODE => world.with_social_ctx(|c| exec_msg_challange_confirm(c, sink, conn, raw)),
        MSG_INVITE_GUILD_OPCODE => world.with_social_ctx(|c| exec_msg_invite_guild(c, sink, conn, raw)),
        MSG_WAR_OPCODE => world.with_social_ctx(|c| exec_msg_war(c, sink, conn, raw)),
        MSG_GUILD_ALLY_OPCODE => world.with_social_ctx(|c| exec_msg_guild_ally(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_item(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_AILYN_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_ailyn(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_AGATHA_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_agatha(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_TINY_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_tiny(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_LINDY_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_lindy(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_SHANY_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_shany(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_ODIN_OPCODE | MSG_COMBINE_ITEM_ODIN2_OPCODE => {
            world.with_combine_ctx(|c| exec_msg_combine_odin(c, sink, conn, raw));
        }
        MSG_COMBINE_ITEM_EHRE_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_ehre(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_EXTRACAO_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_extracao(c, sink, conn, raw)),
        MSG_COMBINE_ITEM_ALQUIMIA_OPCODE => world.with_combine_ctx(|c| exec_msg_combine_alquimia(c, sink, conn, raw)),
        _ => {
            let reason = format!("tipo_0x{opcode:x}");
            world.rejects.record_motivo(opcode, &reason);
        }
    }
}

fn handle_update_item_or_castle_gate(world: &mut TmWorld, sink: &mut LiveSink, conn: usize, raw: &[u8]) {
    if let Some(pkt) = MsgUpdateItemWire::decode(raw)
        && (0..=5).contains(&pkt.state)
        && pkt.item_id >= 10_000
        && pkt.item_id < 10_000 + MAX_ITEM as i32
        && conn > 0
        && conn < world.mobs.len()
    {
        let gate_id = (pkt.item_id - 10_000) as usize;
        if gate_id < world.ground_items.len() {
            let (cx, cy) = (world.mobs[conn].target_x, world.mobs[conn].target_y);
            let (gx, gy) = (world.ground_items[gate_id].pos_x, world.ground_items[gate_id].pos_y);
            if in_half(cx, cy, gx, gy) {
                let msg = MsgUpdateItem {
                    opcode: MSG_UPDATE_ITEM_OPCODE,
                    id: conn as i16,
                    tick: 0,
                    item_id: pkt.item_id,
                    state: pkt.state,
                    height: 0,
                };
                let opened = world.with_spawn_ctx(|sc| castle_open_gate(sc, sink, conn, gate_id, &msg));
                if opened {
                    return;
                }
            }
        }
    }
    world.with_item_handler_ctx(|c| exec_msg_update_item(c, sink, conn, raw));
}
