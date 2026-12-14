//! Handlers for `_MSG_DBNewAccount`, `_MSG_DBAccountLogin`, and `_MSG_DBCharacterLogin`.

use chrono::Datelike;
use dbsrv_core::protocol::ACCOUNTNAME_LENGTH;
use dbsrv_core::protocol::account_types::{AccountFile, build_sel_char};
use dbsrv_core::protocol::types::Item;
use dbsrv_core::sessions::{CharacterSlot, SessionIdx};

use super::session_ops::{
    add_account_session, maybe_swap_character_names, record_save_metrics, send_char_login, send_saving_quit,
};
use super::{DbServerState, metric_idx};
use crate::storage::flatfile::sanitize_upper;
use crate::storage::{StorageBackend, StoreStatus};
use crate::wire::account_packets::MsgNewAccount;
use crate::wire::login_packets::{MsgAccountLogin, MsgCharacterLogin, MsgDbCnfAccountLogin, SZ_CNF_ACCOUNT_LOGIN};
use crate::wire::misc_packets::encode_check_primary_account;
use crate::wire::{MsgHeader, opcodes, read_cstr, write_cstr, write_upper_cstr};

/// Handles `_MSG_DBNewAccount` (`0x0801`).
pub async fn handle_new_account(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(msg) = MsgNewAccount::decode(buf) else {
        return false;
    };
    let raw_name = read_cstr(&msg.info.account_name);
    let Some(upper_name) = sanitize_upper(&raw_name) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, msg.header.id as usize) else {
        return true;
    };

    let mut template = AccountFile {
        info: msg.info,
        ..AccountFile::default()
    };
    template.info.account_name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(upper_name.as_bytes());
    let pass = read_cstr(&template.info.account_pass);

    let (st, logs) = store.create_account(&upper_name, &pass, Some(&template), false).await;
    state.push_store_logs(logs);
    if st != StoreStatus::Ok {
        state.send_signal(conn, opcodes::DB_NEW_ACCOUNT_FAIL, msg.header.id, &[]);
        return true;
    }

    let (lst, loaded, llogs) = store.load(&upper_name, true).await;
    state.push_store_logs(llogs);
    let mut file = (lst == StoreStatus::Ok).then_some(loaded).flatten().unwrap_or(template);
    file.info.account_name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(upper_name.as_bytes());
    file.info.account_pass = write_cstr(pass.as_bytes());

    let sel = build_sel_char(&file);
    add_account_session(state, store, idx, file.clone(), [0; 4]).await;

    let reply = MsgDbCnfAccountLogin {
        header: MsgHeader::new(SZ_CNF_ACCOUNT_LOGIN, opcodes::DB_CNF_ACCOUNT_LOGIN, msg.header.id),
        hash_key_table: [0; 16],
        unknow_28: 0,
        sel,
        cargo: [Item::empty(); dbsrv_core::protocol::MAX_CARGO],
        coin: 0,
        account_name: file.info.account_name,
        keys: [0; 12],
    };
    let mut out = vec![0u8; SZ_CNF_ACCOUNT_LOGIN];
    if reply.encode(&mut out).is_ok() {
        state.send_tmsrv(conn, out);
    }
    true
}

/// Handles `_MSG_DBAccountLogin` (`0x0803`).
pub async fn handle_account_login(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgAccountLogin::decode(buf) else {
        return false;
    };
    let raw_name = read_cstr(&m.account_name);
    let Some(upper_name) = sanitize_upper(&raw_name) else {
        state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, m.header.id, &[]);
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };

    let mut change_server = false;
    let mut file_opt = None;
    if m.tid[0] != 0 {
        let (st, loaded, logs) = store.load(&upper_name, true).await;
        state.push_store_logs(logs);
        let Some(mut file) = (st == StoreStatus::Ok).then_some(loaded).flatten() else {
            state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, m.header.id, &[]);
            state.metrics.add(metric_idx::LOGIN_FAIL_NO_ACCOUNT, 1.0);
            return true;
        };
        if file.temp_key[0] != 0 && file.temp_key == m.tid {
            file.temp_key.fill(0);
            change_server = true;
            file_opt = Some(file);
        } else {
            file.temp_key.fill(0);
            let (_, _, s_logs) = store.save(&file, false, &[]).await;
            state.push_store_logs(s_logs);
            return true;
        }
    }

    let mut file = match file_opt {
        Some(f) => f,
        None => {
            let pass = read_cstr(&m.account_pass);
            let (st, loaded, _lock, logs) = store.login(&upper_name, &pass).await;
            state.push_store_logs(logs);
            match st {
                StoreStatus::Ok => match loaded {
                    Some(f) => f,
                    None => {
                        state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, m.header.id, &[]);
                        return true;
                    }
                },
                StoreStatus::NoAccount => {
                    state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, m.header.id, &[]);
                    state.metrics.add(metric_idx::LOGIN_FAIL_NO_ACCOUNT, 1.0);
                    return true;
                }
                StoreStatus::Fail | StoreStatus::Invalid => {
                    state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, m.header.id, &[]);
                    return true;
                }
                StoreStatus::Banned => {
                    state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_BLOCK, m.header.id, &[0]);
                    state.metrics.add(metric_idx::LOGIN_FAIL_BLOCKED, 1.0);
                    return true;
                }
                StoreStatus::Locked => {
                    state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_PASS, m.header.id, &[]);
                    state.metrics.add(metric_idx::LOGIN_FAIL_LOCKED, 1.0);
                    return true;
                }
                _ => {
                    state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_PASS, m.header.id, &[]);
                    state.metrics.add(metric_idx::LOGIN_FAIL_PASSWORD, 1.0);
                    return true;
                }
            }
        }
    };

    if file.coin < 0 {
        file.coin = 0;
    }
    let now = chrono::Local::now();
    if DbServerState::is_date_banned(&file, now.year() - 1900, now.ordinal0() as i32) {
        state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_BLOCK, m.header.id, &[0]);
        state.metrics.add(metric_idx::LOGIN_FAIL_BLOCKED, 1.0);
        return true;
    }

    let upper_fixed = write_upper_cstr::<ACCOUNTNAME_LENGTH>(upper_name.as_bytes());
    file.info.account_name = upper_fixed;

    if let Some(existing_idx) = state.sessions.find_by_account(&upper_fixed) {
        if existing_idx == idx {
            return true;
        }
        state.log_msg("err, desconectado. conexão anterior finalizada.", &upper_name, 0);
        if m.force == 0 {
            state.send_signal(conn, opcodes::DB_ALREADY_PLAYING, m.header.id, &[]);
            return true;
        }
        state.send_signal(conn, opcodes::DB_STILL_PLAYING, m.header.id, &[]);
        send_saving_quit(state, existing_idx, 0);
        return true;
    }

    maybe_swap_character_names(state, store, &mut file, &upper_name).await;

    let sel = build_sel_char(&file);
    let cargo = file.cargo;
    let coin = file.coin;
    add_account_session(state, store, idx, file, m.mac).await;

    let reply = MsgDbCnfAccountLogin {
        header: MsgHeader::new(SZ_CNF_ACCOUNT_LOGIN, opcodes::DB_CNF_ACCOUNT_LOGIN, m.header.id),
        hash_key_table: [0; 16],
        unknow_28: 0xCCCC_CCCDu32.wrapping_sub(1) as i32,
        sel,
        cargo,
        coin,
        account_name: upper_fixed,
        keys: [0; 12],
    };
    let mut out = vec![0u8; SZ_CNF_ACCOUNT_LOGIN];
    if reply.encode(&mut out).is_ok() {
        state.send_tmsrv(conn, out);
    }

    if state.sessions.count_by_mac(m.mac) <= 1 {
        let pa = encode_check_primary_account(0, &upper_fixed, &m.mac);
        state.broadcast_tmsrv(&pa);
    }

    if change_server
        && let Some(slot) = parse_server_change_slot(&m.tid)
        && let Ok(cslot) = CharacterSlot::new(slot)
        && let Some(sess) = state.sessions.get_mut(idx)
    {
        let file_clone = sess.file.clone();
        sess.secure_pass = true;
        sess.slot = Some(cslot);
        let (_, meta, slogs) = store.save(&file_clone, false, &[]).await;
        state.push_store_logs(slogs);
        record_save_metrics(state, &meta);
        let _ = send_char_login(state, conn, m.header.id, idx, cslot.get());
    }
    true
}

/// Handles `_MSG_DBCharacterLogin` (`0x0804`).
pub fn handle_character_login(state: &mut DbServerState, conn: usize, buf: &[u8]) -> bool {
    let Ok(m) = MsgCharacterLogin::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Ok(slot) = CharacterSlot::new(m.slot) else {
        let acc = state
            .sessions
            .get(idx)
            .map(|s| read_cstr(&s.file.info.account_name))
            .unwrap_or_default();
        state.log_msg("err,charlogin slot illegal", acc, 0);
        return true;
    };
    let Some(sess) = state.sessions.get_mut(idx) else {
        return true;
    };
    if !sess.secure_pass {
        let acc = read_cstr(&sess.file.info.account_name);
        state.log_msg("err,charlogin secure illegal", acc, 0);
        return true;
    }
    sess.slot = Some(slot);
    send_char_login(state, conn, m.header.id, idx, slot.get())
}

pub(crate) fn parse_server_change_slot(tid: &[u8; 52]) -> Option<i32> {
    let s = read_cstr(tid);
    let rest = s.strip_prefix('*')?;
    let mut parts = rest.split_whitespace();
    let mut last = None;
    for _ in 0..10 {
        last = parts.next();
    }
    last?.parse().ok()
}
