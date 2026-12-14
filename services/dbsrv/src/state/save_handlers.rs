//! Handlers for `_MSG_DBSaveMob`, `_MSG_SavingQuit`, `_MSG_DBNoNeedSave`, `_MSG_AccountSecure`, and `_MSG_DBServerChange`.

use dbsrv_core::protocol::types::ItemHandoff;
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, MAX_CARGO};
use dbsrv_core::sessions::SessionIdx;

use super::admin_handlers::complete_pending_disable;
use super::session_ops::{record_save_metrics, remove_account_session};
use super::{DbServerState, metric_idx};
use crate::storage::{StorageBackend, StoreStatus};
use crate::wire::account_packets::{MsgAccountSecure, MsgSaveMob};
use crate::wire::world_packets::{decode_server_change, encode_cnf_server_change};
use crate::wire::{MAX_ITEM_HANDOFF, MsgHeader, opcodes, read_cstr, write_cstr, write_numeric_token, write_upper_cstr};

/// Handles `_MSG_DBSaveMob` (`0x0807`) and `_MSG_SavingQuit` (`0x0806`).
pub async fn handle_save_mob(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
    is_quit: bool,
) -> bool {
    let Ok(m) = MsgSaveMob::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };

    let (slot, acc_name) = match state.sessions.get(idx) {
        Some(sess) => (sess.slot, read_cstr(&sess.file.info.account_name)),
        None => {
            state.log_msg(format!("err,savemob3 {} -1 {}", m.header.id, m.slot), "-system", 0);
            return true;
        }
    };
    let msg_acc = read_cstr(&m.account_name);
    if is_quit && msg_acc != acc_name {
        state.log_msg(
            format!("err,savenquit1 {} {} {acc_name} {msg_acc}", m.header.id, m.slot),
            "-system",
            0,
        );
        remove_account_session(state, store, idx).await;
        return true;
    }
    let Some(active_slot) = slot else {
        state.log_msg(
            format!("err,savemob1 {} -1 {} {acc_name} {msg_acc}", m.header.id, m.slot),
            "-system",
            0,
        );
        if is_quit {
            remove_account_session(state, store, idx).await;
        }
        return true;
    };
    let s = active_slot.get();
    if is_quit && s as i32 != m.slot {
        state.log_msg(
            format!("err,savenquit2 {} {s} {} {acc_name} {msg_acc}", m.header.id, m.slot),
            "-system",
            0,
        );
        remove_account_session(state, store, idx).await;
        return true;
    }

    let handoffs = resolve_packet_handoffs(state, m.handoff_count, &m.handoff);
    let Some(sess_mut) = state.sessions.get_mut(idx) else {
        return true;
    };
    sess_mut.file.donate = m.donate;
    sess_mut.file.chars[s] = m.mob;
    sess_mut.file.mob_extra[s] = m.extra;
    sess_mut.file.affects[s] = m.affect;
    sess_mut.file.cargo[..MAX_CARGO].copy_from_slice(&m.cargo);
    sess_mut.file.short_skill[s] = m.short_skill;
    sess_mut.file.coin = m.coin;
    let file_clone = sess_mut.file.clone();

    let (_, meta, slogs) = store.save(&file_clone, is_quit, &handoffs).await;
    state.push_store_logs(slogs);
    record_save_metrics(state, &meta);

    if is_quit {
        remove_account_session(state, store, idx).await;
        state.send_signal(conn, opcodes::DB_CNF_ACCOUNT_LOGOUT, m.header.id, &[]);
        complete_pending_disable(state, store, idx, &acc_name).await;
    }
    true
}

/// Handles `_MSG_DBNoNeedSave` (`0x0805`).
pub async fn handle_no_need_save(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(hdr) = MsgHeader::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, hdr.id as usize) else {
        return true;
    };
    let acc_name = state
        .sessions
        .get(idx)
        .map(|s| read_cstr(&s.file.info.account_name))
        .unwrap_or_default();
    remove_account_session(state, store, idx).await;
    complete_pending_disable(state, store, idx, &acc_name).await;
    true
}

/// Handles `_MSG_AccountSecure` (`0x0FDE`).
pub async fn handle_account_secure(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgAccountSecure::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Some((acc_name, secure, stored_tok, unset)) = state.sessions.get(idx).map(|sess| {
        (
            read_cstr(&sess.file.info.account_name),
            sess.secure_pass,
            sess.file.info.numeric_token,
            sess.file.info.numeric_token[0] as i8 == -1,
        )
    }) else {
        return true;
    };
    let change = m.change_numeric;
    if change != 0 && !secure {
        state.log_msg("err,secureverify change error 1", &acc_name, 0);
        return true;
    }

    let tok_bytes: [u8; 6] = m.numeric_token[..6].try_into().unwrap_or([0; 6]);
    let tok_str = read_cstr(&tok_bytes);
    let clean_tok = write_numeric_token(tok_str.as_bytes());
    if unset || (change == 1 && secure) {
        let Some(fclone) = state.sessions.get_mut(idx).map(|smut| {
            smut.file.info.numeric_token = clean_tok;
            smut.file.clone()
        }) else {
            return true;
        };
        let (st, meta, slogs) = store.save(&fclone, false, &[]).await;
        state.push_store_logs(slogs);
        record_save_metrics(state, &meta);
        if st != StoreStatus::Ok {
            state.log_msg("err,save secure - create file", &acc_name, 0);
            return true;
        }
        if let Some(smut2) = state.sessions.get_mut(idx) {
            smut2.secure_pass = true;
        }
        state.send_signal(conn, opcodes::ACCOUNT_SECURE, m.header.id, &[]);
        return true;
    }

    let ok = if store.is_w2db() {
        if change == 0 && !secure {
            let (cst, clogs) = store.check_numeric(&acc_name, &tok_str).await;
            state.push_store_logs(clogs);
            cst == StoreStatus::Ok
        } else {
            false
        }
    } else {
        read_cstr(&stored_tok) == tok_str
    };
    if change == 0 && !secure && !ok {
        state.metrics.add(metric_idx::LOGIN_FAIL_NUMERIC, 1.0);
    }
    if change == 0 && !secure && ok {
        if let Some(smut) = state.sessions.get_mut(idx) {
            smut.secure_pass = true;
            if store.is_w2db() {
                smut.file.info.numeric_token = clean_tok;
            }
        }
        state.send_signal(conn, opcodes::ACCOUNT_SECURE, m.header.id, &[]);
    } else {
        if let Some(smut) = state.sessions.get_mut(idx) {
            smut.secure_pass = false;
        }
        state.send_signal(conn, opcodes::ACCOUNT_SECURE_FAIL, m.header.id, &[]);
    }
    true
}

/// Handles `_MSG_DBServerChange` (`0x0814`).
pub async fn handle_server_change(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok((hdr, new_srv, slot)) = decode_server_change(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, hdr.id as usize) else {
        return true;
    };
    let enc_str = format!("*{new_srv} 100 100 100 100 100 100 100 100 {slot}");
    let enc: [u8; 52] = write_cstr(enc_str.as_bytes());
    let Some(smut) = state.sessions.get_mut(idx) else {
        return true;
    };
    smut.file.temp_key = enc;
    let acc_fixed = smut.file.info.account_name;
    let fclone = smut.file.clone();
    let (_, meta, slogs) = store.save(&fclone, false, &[]).await;
    state.push_store_logs(slogs);
    record_save_metrics(state, &meta);
    let pkt = encode_cnf_server_change(hdr.id, &acc_fixed, &enc);
    state.send_tmsrv(conn, pkt);
    true
}

pub(crate) fn resolve_packet_handoffs(
    state: &DbServerState,
    count: i32,
    raw: &[ItemHandoff; MAX_ITEM_HANDOFF],
) -> Vec<ItemHandoff> {
    let n = count.clamp(0, MAX_ITEM_HANDOFF as i32) as usize;
    raw[..n]
        .iter()
        .map(|h| {
            let up = write_upper_cstr::<ACCOUNTNAME_LENGTH>(&h.from_account);
            let from_char = state
                .sessions
                .find_by_account(&up)
                .and_then(|gidx| state.sessions.get(gidx))
                .and_then(|gs| gs.slot.map(|cs| cs.get() as i32))
                .unwrap_or(-1);
            ItemHandoff {
                from_account: up,
                from_char,
                from_carry: h.from_carry,
                item: h.item,
            }
        })
        .collect()
}
