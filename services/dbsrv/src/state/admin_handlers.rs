//! Handlers for NP/Admin socket packets (`Server_Admin.cpp`).

use dbsrv_core::protocol::ACCOUNTNAME_LENGTH;
use dbsrv_core::sessions::SessionIdx;

use super::session_ops::send_saving_quit;
use super::{AdminOutPacket, DbServerState};
use crate::storage::{StorageBackend, StoreStatus};
use crate::wire::admin_packets::{
    MsgNpAccountInfo, MsgNpIdPass, MsgNpNotice, MsgNpReqAccount, SZ_NP_ACCOUNT_INFO, SZ_NP_NOTICE,
    decode_np_create_character, decode_np_donate, decode_np_enable, encode_np_create_character_reply,
};
use crate::wire::{MsgHeader, opcodes, read_cstr, write_cstr, write_upper_cstr};

/// Dispatches one decrypted Admin/NP packet on connection `admin_conn`.
pub async fn dispatch_admin_packet(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    admin_conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(hdr) = MsgHeader::decode(buf) else {
        return false;
    };
    match hdr.kind {
        opcodes::NP_ID_PASS => handle_np_id_pass(state, admin_conn, buf),
        opcodes::NP_REQ_ACCOUNT => Box::pin(handle_np_req_account(state, store, admin_conn, buf)).await,
        opcodes::NP_REQ_SAVE_ACCOUNT => Box::pin(handle_np_save_account(state, store, admin_conn, buf)).await,
        opcodes::NP_DISABLE => Box::pin(handle_np_disable(state, store, admin_conn, buf)).await,
        opcodes::NP_ENABLE => Box::pin(handle_np_enable(state, store, admin_conn, buf)).await,
        opcodes::NP_NOTICE => {
            if let Ok(m) = MsgNpNotice::decode(buf)
                && state.admins[admin_conn].level > 0
            {
                let mut pkt = vec![0u8; SZ_NP_NOTICE];
                if m.encode(&mut pkt).is_ok() {
                    state.broadcast_tmsrv(&pkt);
                }
            }
            true
        }
        opcodes::NP_DONATE => {
            if let Ok((_, acc, donate)) = decode_np_donate(buf)
                && state.admins[admin_conn].level > 0
            {
                let name = read_cstr(&acc).to_ascii_uppercase();
                if let (StoreStatus::Ok, Some(mut file), logs) = store.load(&name, false).await {
                    state.push_store_logs(logs);
                    file.donate = file.donate.saturating_add(donate);
                    let (_, _, slogs) = store.save(&file, false, &[]).await;
                    state.push_store_logs(slogs);
                }
            }
            true
        }
        opcodes::NP_CREATE_CHARACTER => {
            if let Ok((ch, slot, acc, _mob)) = decode_np_create_character(buf) {
                let fixed_acc = write_upper_cstr::<ACCOUNTNAME_LENGTH>(&acc);
                let reply = encode_np_create_character_reply(ch.id, slot, &fixed_acc, 0, &[0; 16]);
                send_admin(state, admin_conn, reply);
            }
            true
        }
        _ => true,
    }
}

fn handle_np_id_pass(state: &mut DbServerState, admin_conn: usize, buf: &[u8]) -> bool {
    let Ok(m) = MsgNpIdPass::decode(buf) else {
        return false;
    };
    let name = read_cstr(&m.account).to_ascii_uppercase();
    let pass = read_cstr(&m.pass);
    if let Some((_, _, lvl)) = state
        .admin_credentials
        .iter()
        .find(|(u, p, _)| u == &name && p == &pass)
    {
        state.admins[admin_conn].level = *lvl;
        state.admins[admin_conn].name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(name.as_bytes());
        send_admin_signal(state, admin_conn, opcodes::NP_STATE, 0);
        true
    } else {
        send_admin_notice(state, admin_conn, "Invalid Admin Account or Password");
        false
    }
}

async fn handle_np_req_account(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    admin_conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgNpReqAccount::decode(buf) else {
        return false;
    };
    if state.admins[admin_conn].level < 0 {
        return true;
    }
    let mut acc_name = read_cstr(&m.account).to_ascii_uppercase();
    if acc_name.is_empty() {
        let ch_name = read_cstr(&m.char_name);
        if let Some((owner, _)) = store.find_character(&ch_name).await {
            acc_name = owner.to_ascii_uppercase();
        }
    }
    let (st, loaded, logs) = store.load(&acc_name, false).await;
    state.push_store_logs(logs);
    let Some(file) = (st == StoreStatus::Ok).then_some(loaded).flatten() else {
        send_admin_signal(state, admin_conn, opcodes::NP_NOT_FOUND, 0);
        return true;
    };
    let session = state
        .sessions
        .find_by_account(&write_upper_cstr::<ACCOUNTNAME_LENGTH>(acc_name.as_bytes()))
        .map(|i| i.get() as i16)
        .unwrap_or(0);
    let state_code = if file.info.year != 0 || file.info.year_day != 0 {
        3
    } else {
        0
    };
    let msg = MsgNpAccountInfo {
        header: MsgHeader::new(SZ_NP_ACCOUNT_INFO, opcodes::NP_ACCOUNT_INFO, 0),
        account: file,
        session,
        state: state_code,
    };
    let mut out = vec![0u8; SZ_NP_ACCOUNT_INFO];
    if msg.encode(&mut out).is_ok() {
        send_admin(state, admin_conn, out);
    }
    true
}

async fn handle_np_save_account(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    admin_conn: usize,
    buf: &[u8],
) -> bool {
    if state.admins[admin_conn].level <= 2 {
        send_admin_notice(state, admin_conn, "Not allowed");
        return true;
    }
    let Ok(mut m) = MsgNpAccountInfo::decode(buf).map(Box::new) else {
        return false;
    };
    let acc_key = write_upper_cstr::<ACCOUNTNAME_LENGTH>(&m.account.info.account_name);
    if state.sessions.find_by_account(&acc_key).is_some() {
        send_admin_notice(state, admin_conn, "For saving, account should be disabled.");
        return true;
    }
    let acc_str = read_cstr(&acc_key);
    let (st, existing, logs) = store.load(&acc_str, false).await;
    state.push_store_logs(logs);
    let Some(cur) = (st == StoreStatus::Ok).then_some(existing).flatten() else {
        send_admin_notice(state, admin_conn, "There's no account with that account name");
        return true;
    };
    m.account.info.account_pass = cur.info.account_pass;
    let (_, _, slogs) = store.save(&m.account, false, &[]).await;
    state.push_store_logs(slogs);
    send_admin_notice(state, admin_conn, &format!("Saving account [{acc_str}] success"));
    true
}

async fn handle_np_disable(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    admin_conn: usize,
    buf: &[u8],
) -> bool {
    if state.admins[admin_conn].level <= 2 {
        return true;
    }
    let Ok((_, acc, year, yday)) = decode_np_enable(buf) else {
        return false;
    };
    let upper = write_upper_cstr::<ACCOUNTNAME_LENGTH>(&acc);
    let name = read_cstr(&upper);
    if let Some(idx) = state.sessions.find_by_account(&upper) {
        send_saving_quit(state, idx, 1);
        state.admins[admin_conn].disable_id = Some(idx);
        state.admins[admin_conn].year = year;
        state.admins[admin_conn].year_day = yday;
    } else {
        disable_account(state, store, admin_conn, &name, year, yday).await;
    }
    true
}

async fn handle_np_enable(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    admin_conn: usize,
    buf: &[u8],
) -> bool {
    if state.admins[admin_conn].level <= 2 {
        return true;
    }
    let Ok((_, acc, _, _)) = decode_np_enable(buf) else {
        return false;
    };
    let upper = write_upper_cstr::<ACCOUNTNAME_LENGTH>(&acc);
    let name = read_cstr(&upper);
    if state.sessions.find_by_account(&upper).is_some() {
        send_admin_notice(state, admin_conn, "Check session. already playing.");
        return true;
    }
    disable_account(state, store, admin_conn, &name, 0, 0).await;
    true
}

/// Completes a deferred admin ban once an online session saves & logs out.
pub async fn complete_pending_disable(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    idx: SessionIdx,
    acc_name: &str,
) {
    let mut pending = Vec::new();
    for (ai, adm) in state.admins.iter_mut().enumerate() {
        if adm.level > 2 && adm.disable_id == Some(idx) {
            adm.disable_id = None;
            pending.push((ai, adm.year, adm.year_day));
        }
    }
    for (ai, year, yday) in pending {
        disable_account(state, store, ai, acc_name, year, yday).await;
    }
}

async fn disable_account(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    admin_conn: usize,
    name: &str,
    year: i32,
    year_day: i32,
) {
    let (st, loaded, logs) = store.load(name, false).await;
    state.push_store_logs(logs);
    if let Some(mut file) = (st == StoreStatus::Ok).then_some(loaded).flatten() {
        file.info.year = year;
        file.info.year_day = year_day;
        let (_, _, slogs) = store.save(&file, false, &[]).await;
        state.push_store_logs(slogs);
        send_admin_notice(state, admin_conn, &format!("Account [{name}] updated"));
    } else {
        send_admin_notice(state, admin_conn, "Account not found");
    }
}

fn send_admin(state: &mut DbServerState, admin_conn: usize, payload: Vec<u8>) {
    state.admin_outbox.push_back(AdminOutPacket { admin_conn, payload });
}

fn send_admin_signal(state: &mut DbServerState, admin_conn: usize, kind: i16, id: u16) {
    send_admin(state, admin_conn, crate::wire::encode_signal(kind, id, &[]));
}

pub(crate) fn send_admin_notice(state: &mut DbServerState, admin_conn: usize, text: &str) {
    let mut pkt = vec![0u8; SZ_NP_NOTICE];
    let msg = MsgNpNotice {
        header: MsgHeader::new(SZ_NP_NOTICE, opcodes::NP_NOTICE, 0),
        parm1: 0,
        parm2: 0,
        account_name: [0; ACCOUNTNAME_LENGTH],
        text: write_cstr(text.as_bytes()),
    };
    if msg.encode(&mut pkt).is_ok() {
        send_admin(state, admin_conn, pkt);
    }
}
