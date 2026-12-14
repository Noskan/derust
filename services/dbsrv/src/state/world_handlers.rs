//! Handlers for world, guild, ranking, bug-report, and TMSrv dispatch packets.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::protocol::MAX_RANK_INDEX;
use dbsrv_core::ranking::{OUT_OF_RANK, RANK_FIRST, RANK_LAST, RankConnId, RankEntry};
use dbsrv_core::sessions::SessionIdx;

use super::account_handlers::{handle_create_arch_character, handle_create_character, handle_delete_character};
use super::login_handlers::{handle_account_login, handle_character_login, handle_new_account};
use super::save_handlers::{handle_account_secure, handle_no_need_save, handle_save_mob, handle_server_change};
use super::{DbServerState, metric_idx};
use crate::storage::{StorageBackend, StoreStatus};
use crate::wire::misc_packets::{
    decode_message_db_imple, decode_message_db_record, decode_primary_account, decode_req_transper, encode_db_text_96,
};
use crate::wire::world_packets::{
    MsgDbBugReport, MsgGuildInfo, MsgSendExpRanking, MsgUpdateExpRanking, SZ_GUILD_INFO, SZ_SEND_EXP_RANKING,
    decode_guild_ally, decode_guild_zone_report, encode_db_set_index, encode_guild_report,
};
use crate::wire::{MsgHeader, encode_signal, opcodes, rd_i32, read_cstr};

/// Dispatches one decrypted `TMSrv` packet received on channel `conn`.
pub async fn dispatch_tmsrv_packet(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(hdr) = MsgHeader::decode(buf) else {
        return false;
    };
    match hdr.kind {
        opcodes::DB_NEW_ACCOUNT => Box::pin(handle_new_account(state, store, conn, buf)).await,
        opcodes::DB_ACCOUNT_LOGIN => Box::pin(handle_account_login(state, store, conn, buf)).await,
        opcodes::DB_CHARACTER_LOGIN => handle_character_login(state, conn, buf),
        opcodes::DB_CREATE_CHARACTER => Box::pin(handle_create_character(state, store, conn, buf)).await,
        opcodes::DB_DELETE_CHARACTER => Box::pin(handle_delete_character(state, store, conn, buf)).await,
        opcodes::DB_SAVE_MOB => Box::pin(handle_save_mob(state, store, conn, buf, false)).await,
        opcodes::SAVING_QUIT => Box::pin(handle_save_mob(state, store, conn, buf, true)).await,
        opcodes::DB_NO_NEED_SAVE => Box::pin(handle_no_need_save(state, store, conn, buf)).await,
        opcodes::ACCOUNT_SECURE => Box::pin(handle_account_secure(state, store, conn, buf)).await,
        opcodes::DB_CREATE_ARCH_CHARACTER => Box::pin(handle_create_arch_character(state, store, conn, buf)).await,
        opcodes::DB_SERVER_CHANGE => Box::pin(handle_server_change(state, store, conn, buf)).await,
        opcodes::DB_PRIMARY_ACCOUNT => {
            if let Ok((ph, mac, _ip)) = decode_primary_account(buf)
                && let Ok(idx) = SessionIdx::from_conn_user(conn, ph.id as usize)
                && let Some(sess) = state.sessions.get_mut(idx)
            {
                sess.mac = mac;
            }
            true
        }
        opcodes::DB_ACTIVATE_PIN_CODE
        | opcodes::DB_CAPSULE_INFO
        | opcodes::DB_PUT_IN_CAPSULE
        | opcodes::DB_OUT_CAPSULE => true,
        _ => dispatch_world_packet(state, store, conn, buf).await,
    }
}

/// Dispatches world, ranking, guild, bug, and notice packets (`CFileDB_WorldPackets.cpp`).
pub async fn dispatch_world_packet(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(hdr) = MsgHeader::decode(buf) else {
        return false;
    };
    match hdr.kind {
        opcodes::GUILD_ZONE_REPORT => {
            if let Ok((_, zones)) = decode_guild_zone_report(buf) {
                state.charged_guild_list[conn] = zones;
                let report = encode_guild_report(0, &state.charged_guild_list);
                state.broadcast_tmsrv(&report);
            }
            true
        }
        opcodes::GUILD_ALLY => {
            if let Ok((_, guild, ally)) = decode_guild_ally(buf)
                && (0..65_536).contains(&guild)
            {
                state.guild_ally[guild as usize] = ally as u16;
                store.persist_guild_ally(guild as u16, ally as u16);
                state.broadcast_tmsrv(&buf[..20.min(buf.len())]);
            }
            true
        }
        opcodes::WAR => {
            if buf.len() >= 20 {
                let guild = rd_i32(buf, 12);
                let war_guild = rd_i32(buf, 16);
                if (0..65_536).contains(&guild) {
                    state.guild_war[guild as usize] = war_guild as u16;
                    store.persist_guild_war(guild as u16, war_guild as u16);
                    state.broadcast_tmsrv(&buf[..20]);
                }
            }
            true
        }
        opcodes::GUILD_INFO => {
            if let Ok(m) = MsgGuildInfo::decode(buf)
                && (0..65_536).contains(&m.guild)
            {
                state.guild_info[m.guild as usize] = m.info;
                store.persist_guild_info(m.guild as u16, m.info);
                let mut pkt = vec![0u8; SZ_GUILD_INFO];
                if m.encode(&mut pkt).is_ok() {
                    state.broadcast_tmsrv(&pkt);
                }
            }
            true
        }
        opcodes::DB_UPDATE_SAPPHIRE => {
            if buf.len() >= 16 {
                let inc = rd_i32(buf, 12);
                state.config.sapphire = if inc == 1 {
                    (state.config.sapphire + 1).min(64)
                } else {
                    (state.config.sapphire - 1).max(0)
                };
                store.persist_world_config(state.server_index as i16, state.config);
                let pkt = encode_signal(opcodes::DB_UPDATE_SAPPHIRE, 0, &[state.config.sapphire]);
                state.broadcast_tmsrv(&pkt);
            }
            true
        }
        opcodes::DB_NOTICE => {
            if buf.len() >= 108 {
                state.broadcast_tmsrv(&buf[..108]);
            }
            true
        }
        opcodes::MAGIC_TRUMPET => {
            if buf.len() >= 160 {
                state.broadcast_tmsrv(&buf[..160]);
            }
            true
        }
        opcodes::MESSAGE_DB_IMPLE => {
            if let Ok((_, level, s)) = decode_message_db_imple(buf) {
                let txt = read_cstr(&s);
                state.log_msg(format!("imple {level} {txt}"), "-system", 0);
            }
            true
        }
        opcodes::MESSAGE_DB_RECORD => {
            if let Ok((rh, rec)) = decode_message_db_record(buf) {
                let acc = SessionIdx::from_conn_user(conn, rh.id as usize)
                    .ok()
                    .and_then(|i| state.sessions.get(i))
                    .map(|s| read_cstr(&s.file.info.account_name))
                    .unwrap_or_else(|| "-system".to_string());
                state.log_msg(read_cstr(&rec), acc, 0);
            }
            true
        }
        opcodes::UPDATE_EXP_RANKING => {
            if let Ok(m) = MsgUpdateExpRanking::decode(buf) {
                handle_update_exp_ranking(state, conn, &m);
            }
            true
        }
        opcodes::DB_ITEM_DAY_LOG => {
            if buf.len() >= 16 {
                let item_id = rd_i32(buf, 12);
                if (1..state.item_day_log.len() as i32).contains(&item_id) {
                    state.item_day_log[item_id as usize] += 1;
                } else {
                    state.log_msg("err,itemid invalid", "-system", 0);
                }
            }
            true
        }
        opcodes::DB_BUG_REPORT => handle_bug_report(state, store, buf).await,
        opcodes::REQ_TRANSPER => {
            if let Ok((rh, res, slot, old_n, new_n)) = decode_req_transper(buf) {
                let mut pkt = vec![0u8; 52];
                MsgHeader::new(52, opcodes::REQ_TRANSPER, rh.id).encode(&mut pkt);
                pkt[12..16].copy_from_slice(&res.to_le_bytes());
                pkt[16..20].copy_from_slice(&slot.to_le_bytes());
                pkt[20..36].copy_from_slice(&old_n);
                pkt[36..52].copy_from_slice(&new_n);
                state.send_tmsrv(conn, pkt);
            }
            true
        }
        _ => true,
    }
}

async fn handle_bug_report(state: &mut DbServerState, store: &mut StorageBackend, buf: &[u8]) -> bool {
    let Ok(m) = MsgDbBugReport::decode(buf) else {
        return true;
    };
    let acc = read_cstr(&m.account_name);
    let mob = read_cstr(&m.mob_name);
    let text = read_cstr(&m.text);
    state.log_msg(
        format!("etc,bug {mob} {} {},{}: {text}", m.server, m.pos_x, m.pos_y),
        &acc,
        0,
    );
    if !store.is_w2db() && !matches!(store, StorageBackend::Memory(_)) {
        return true;
    }
    let (st, logs) = store.report_bug(&acc, &mob, m.server, m.pos_x, m.pos_y, &text).await;
    state.push_store_logs(logs);
    match st {
        StoreStatus::Ok => state.metrics.add(metric_idx::BUG_REPORTS, 1.0),
        StoreStatus::RateLimited => state.log_msg("etc,bug report over the hourly limit", &acc, 0),
        _ => state.log_msg("err,bug report not saved in the w2db", &acc, 0),
    }
    true
}

fn handle_update_exp_ranking(state: &mut DbServerState, conn: usize, m: &MsgUpdateExpRanking) {
    let rk = &m.rank_info;
    let existing = state.ranking.find_index(&rk.name);
    match existing {
        None => {
            let res = state.ranking.try_insert(
                &rk.name,
                rk.value,
                rk.class_master,
                rk.level,
                rk.class,
                RankConnId::validated(conn as i32, m.header.id as i32),
            );
            if let Some(new_id) = res.new_rank {
                if let Some((old_entry, old_conn)) = res.displaced
                    && old_conn.is_online()
                {
                    send_individual_rank(
                        state,
                        None,
                        old_conn.tmsrv_id as usize,
                        old_conn.player_id as u16,
                        &old_entry,
                    );
                }
                send_range_rank(state, RANK_LAST, new_id);
            }
        }
        Some(rank_id) => {
            let new_id = state.ranking.increase_value(rank_id, rk.value, rk.class_master);
            if new_id != rank_id {
                send_range_rank(state, rank_id, new_id);
            }
        }
    }
}

/// Sends a single player's neighbor ranking snapshot (`sendUpdateIndividualRank`).
pub fn send_individual_rank(
    state: &mut DbServerState,
    rank_id: Option<usize>,
    conn: usize,
    player_id: u16,
    fallback: &RankEntry,
) {
    let (pos, above, mid, under) = match rank_id {
        None => (OUT_OF_RANK, RankEntry::default(), *fallback, RankEntry::default()),
        Some(ri) => {
            let above = if ri < RANK_FIRST {
                state.ranking.entry(ri + 1)
            } else {
                RankEntry::default()
            };
            let under = if ri > RANK_LAST {
                state.ranking.entry(ri - 1)
            } else {
                RankEntry::default()
            };
            ((MAX_RANK_INDEX - ri) as i32, above, state.ranking.entry(ri), under)
        }
    };
    let pkt = MsgSendExpRanking {
        header: MsgHeader::new(SZ_SEND_EXP_RANKING, opcodes::GRIND_RANKING_DATA, player_id),
        rank_position: pos,
        player_above: above,
        player_rank: mid,
        player_under: under,
    };
    let mut out = vec![0u8; SZ_SEND_EXP_RANKING];
    if pkt.encode(&mut out).is_ok() {
        state.send_tmsrv(conn, out);
    }
}

fn send_range_rank(state: &mut DbServerState, init_id: usize, end_id: usize) {
    for (idx, rc) in state.ranking.affected_notification_indices(init_id, end_id) {
        let e = state.ranking.entry(idx);
        send_individual_rank(state, Some(idx), rc.tmsrv_id as usize, rc.player_id as u16, &e);
    }
}

/// Sends initial DB index and active guild/war/ally state upon accepting a `TMSrv` peer (`Server.cpp:721`).
pub fn on_tmsrv_accepted(state: &mut DbServerState, conn: usize) {
    state.tmsrv_connected[conn] = true;
    state.send_tmsrv(
        conn,
        encode_db_set_index(0, state.server_index as i32, state.config.sapphire, 0),
    );
    let mut gi_buf = vec![0u8; SZ_GUILD_INFO];
    for g in 0..65_536usize {
        let gi = state.guild_info[g];
        if gi != GuildInfo::default() {
            let msg = MsgGuildInfo {
                header: MsgHeader::new(SZ_GUILD_INFO, opcodes::GUILD_INFO, 0),
                guild: g as i32,
                info: gi,
            };
            if msg.encode(&mut gi_buf).is_ok() {
                state.send_tmsrv(conn, gi_buf.clone());
            }
        }
    }
    for g in 0..65_536usize {
        let war = state.guild_war[g];
        if war != 0 {
            state.send_signal(conn, opcodes::WAR, 0, &[g as i32, i32::from(war)]);
        }
        let ally = state.guild_ally[g];
        if ally != 0 {
            state.send_signal(conn, opcodes::GUILD_ALLY, 0, &[g as i32, i32::from(ally)]);
        }
    }
    let _ = encode_db_text_96;
}
