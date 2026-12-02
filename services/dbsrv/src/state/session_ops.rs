//! Session lifecycle helpers: add/remove account, name swap, saving quit, and channel login.

use dbsrv_core::protocol::MOB_PER_ACCOUNT;
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::ranking::{RANK_FIRST, RANK_LAST, RankConnId, RankEntry};
use dbsrv_core::sessions::{AccountSession, SessionIdx};

use super::world_handlers::send_individual_rank;
use super::{DbServerState, metric_idx};
use crate::storage::{SaveReplyMeta, StorageBackend};
use crate::wire::account_packets::encode_db_saving_quit;
use crate::wire::login_packets::{MsgCnfCharacterLogin, SZ_CNF_CHARACTER_LOGIN};
use crate::wire::{MsgHeader, opcodes, read_cstr};

/// Inserts an authenticated session into memory and sets `online = true` in `w2db`.
pub async fn add_account_session(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    idx: SessionIdx,
    file: AccountFile,
    mac: [i32; 4],
) {
    let conn = idx.server_and_user().0;
    let acc_name = read_cstr(&file.info.account_name);
    if state.sessions.get(idx).is_some() {
        state.log_msg("err,addAccountlist - already added", &acc_name, 0);
        return;
    }
    state.record_channel_login(conn, 1);
    state.sessions.insert(AccountSession {
        idx,
        account_key: AccountSession::normalize_name(&file.info.account_name),
        slot: None,
        secure_pass: false,
        mac,
        file,
    });
    let logs = store.set_session(&acc_name, true).await;
    state.push_store_logs(logs);
}

/// Removes an account session from memory and marks `online = false` in `w2db`.
pub async fn remove_account_session(state: &mut DbServerState, store: &mut StorageBackend, idx: SessionIdx) {
    let Some(sess) = state.sessions.get(idx) else {
        return;
    };
    let acc_name = read_cstr(&sess.file.info.account_name);
    let conn = idx.server_and_user().0;
    state.sessions.remove(idx);
    state.record_channel_login(conn, -1);
    let logs = store.set_session(&acc_name, false).await;
    state.push_store_logs(logs);
    store.forget(&acc_name);
}

/// Sends `_MSG_DBSavingQuit` to evict or kick an online account on its owning `TMSrv`.
pub fn send_saving_quit(state: &mut DbServerState, idx: SessionIdx, mode: i32) {
    let Some(sess) = state.sessions.get(idx) else {
        return;
    };
    let (conn, id) = idx.server_and_user();
    if state.tmsrv_connected[conn] {
        let pkt = encode_db_saving_quit(id as u16, &sess.file.info.account_name, mode);
        state.send_tmsrv(conn, pkt);
    }
}

/// Sends `_MSG_DBCNFCharacterLogin` and updates the player's grind ranking connection ID.
pub fn send_char_login(state: &mut DbServerState, conn: usize, id: u16, idx: SessionIdx, slot: usize) -> bool {
    let Some(sess) = state.sessions.get(idx) else {
        return true;
    };
    let mob = &sess.file.chars[slot];
    if mob.mob_name[0] == 0 {
        state.log_msg(
            "err,charlogin mobname empty",
            read_cstr(&sess.file.info.account_name),
            0,
        );
        return true;
    }
    let mob_name = mob.mob_name;
    let mob_exp = mob.exp;
    let mob_lvl = mob.current_score.level;
    let mob_cls = mob.class;
    let cm = sess.file.mob_extra[slot].class_master;

    let pkt = MsgCnfCharacterLogin {
        header: MsgHeader::new(SZ_CNF_CHARACTER_LOGIN, opcodes::DB_CNF_CHARACTER_LOGIN, id),
        pos_x: mob.home_town_x,
        pos_y: mob.home_town_y,
        mob: mob.clone(),
        slot: slot as u16,
        client_id: 0,
        weather: 0,
        short_skill: sess.file.short_skill[slot],
        unk: [0; 2],
        unk2: [0; 765],
        affect: sess.file.affects[slot],
        mob_extra: sess.file.mob_extra[slot],
        donate: sess.file.donate,
    };
    let mut out = vec![0u8; SZ_CNF_CHARACTER_LOGIN];
    if pkt.encode(&mut out).is_ok() {
        state.send_tmsrv(conn, out);
    }

    let rank_id = state.ranking.find_index(&mob_name);
    if let Some(ri) = rank_id
        && (RANK_LAST..=RANK_FIRST).contains(&ri)
    {
        state
            .ranking
            .set_conn(ri, RankConnId::validated(conn as i32, id as i32));
    }
    let my_rank = RankEntry::from_parts(
        &mob_name,
        mob_exp,
        i32::from(cm),
        i32::from(mob_lvl),
        i32::from(mob_cls),
    );
    send_individual_rank(state, rank_id, conn, id, &my_rank);
    true
}

/// Applies the paired Equip[13] 774/775 character-name swap rule on login (`CFileDB_AccountPackets.cpp:305`).
pub async fn maybe_swap_character_names(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    file: &mut AccountFile,
    upper_name: &str,
) {
    let (mut left, mut right) = (None, None);
    for q in 0..MOB_PER_ACCOUNT {
        if file.chars[q].mob_name[0] != 0 {
            if file.chars[q].equip[13].index == 774 {
                left = Some(q);
            } else if file.chars[q].equip[13].index == 775 {
                right = Some(q);
            }
        }
    }
    if let (Some(l), Some(r)) = (left, right) {
        let tmp = file.chars[l].mob_name;
        file.chars[l].mob_name = file.chars[r].mob_name;
        file.chars[r].mob_name = tmp;
        file.chars[l].equip[13].index = 0;
        file.chars[r].equip[13].index = 0;
        let ln = read_cstr(&file.chars[l].mob_name);
        let rn = read_cstr(&file.chars[r].mob_name);
        state.log_msg(format!("etc,name swap {ln} {rn}"), upper_name, 0);
        let (_, _, logs) = store.save(file, false, &[]).await;
        state.push_store_logs(logs);
    }
}

/// Records save-related counter updates into `DbMetrics`.
pub fn record_save_metrics(state: &mut DbServerState, meta: &SaveReplyMeta) {
    state.metrics.add(metric_idx::SAVES, 1.0);
    if meta.w2db_failures > 0 {
        state.metrics.add(metric_idx::W2DB_FAILURES, meta.w2db_failures as f64);
    }
    if meta.w2db_pending > 0 {
        state.metrics.add(metric_idx::W2DB_PENDING, meta.w2db_pending as f64);
    }
    if meta.dupe_suspects > 0 {
        state.metrics.add(metric_idx::DUPE_SUSPECTS, meta.dupe_suspects as f64);
    }
}
