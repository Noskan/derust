//! Handlers for character creation, deletion, and Arch evolution packets.

use dbsrv_core::protocol::account_types::{MobExtra, build_sel_char};
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, MOB_PER_ACCOUNT, NAME_LENGTH};
use dbsrv_core::sessions::{CharacterSlot, SessionIdx};

use super::DbServerState;
use super::session_ops::record_save_metrics;
use crate::storage::flatfile::sanitize_upper;
use crate::storage::{StorageBackend, StoreStatus};
use crate::wire::account_packets::{
    MsgCreateCharacter, MsgDbCreateArchCharacter, MsgDeleteCharacter, SZ_CNF_NEW_CHARACTER, encode_cnf_sel_char,
};
use crate::wire::{opcodes, read_cstr, read_cstr_bytes, write_cstr};

/// Handles `_MSG_DBCreateCharacter` (`0x0802`).
pub async fn handle_create_character(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgCreateCharacter::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Some((acc_name, secure, slot_busy)) = state.sessions.get(idx).map(|s| {
        let busy = CharacterSlot::new(m.slot)
            .ok()
            .is_some_and(|cs| s.file.chars[cs.get()].mob_name[0] != 0);
        (read_cstr(&s.file.info.account_name), s.secure_pass, busy)
    }) else {
        return true;
    };

    let Ok(slot) = CharacterSlot::new(m.slot) else {
        state.log_msg("err,newchar  slot out of range", &acc_name, 0);
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    };
    if !(0..4).contains(&m.mob_class) {
        state.log_msg("err,newchar - class out of range", &acc_name, 0);
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }
    if !secure {
        state.log_msg("err,newchar secure illegal", &acc_name, 0);
        return true;
    }
    if !is_valid_char_name(&m.mob_name) {
        state.log_msg("err,newchar - cmd name", &acc_name, 0);
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return false;
    }
    let mob_name = write_cstr::<NAME_LENGTH>(&m.mob_name);
    let char_str = read_cstr(&mob_name);
    if slot_busy {
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        state.log_msg("err,newchar already charged", &acc_name, 0);
        return true;
    }

    let (ok, logs) = store.create_character(&acc_name, &char_str).await;
    state.push_store_logs(logs);
    if !ok {
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }

    let base_mob = state.base_mobs[m.mob_class as usize].clone();
    let Some(mut file_clone) = state.sessions.get(idx).map(|sess| sess.file.clone()) else {
        return true;
    };
    let s = slot.get();
    file_clone.chars[s] = base_mob;
    file_clone.chars[s].mob_name = mob_name;
    file_clone.mob_extra[s] = MobExtra {
        class_master: CLASS_MASTER_MORTAL,
        mortal_face: file_clone.chars[s].equip[0].index,
        ..MobExtra::default()
    };
    file_clone.affects[s].fill(Default::default());
    file_clone.short_skill[s].fill(0xFF);
    let sel = build_sel_char(&file_clone);

    let (st, meta, slogs) = store.save(&file_clone, false, &[]).await;
    state.push_store_logs(slogs);
    record_save_metrics(state, &meta);
    if st != StoreStatus::Ok {
        let _ = store.load(&acc_name, true).await;
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        state.log_msg("err,newchar fail - create file", &char_str, 0);
        return true;
    }
    if let Some(sess_mut) = state.sessions.get_mut(idx) {
        sess_mut.file = file_clone;
    }

    state.log_msg(format!("create character [{char_str}]"), &acc_name, 0);
    let mut out = vec![0u8; SZ_CNF_NEW_CHARACTER];
    if encode_cnf_sel_char(opcodes::DB_CNF_NEW_CHARACTER, m.header.id, &sel, &mut out).is_ok() {
        state.send_tmsrv(conn, out);
    }
    true
}

/// Handles `_MSG_DBDeleteCharacter` (`0x0809`).
pub async fn handle_delete_character(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgDeleteCharacter::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Ok(slot) = CharacterSlot::new(m.slot) else {
        state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    };
    let s = slot.get();
    let Some((acc_name, secure, mem_pass, cm, lvl, char_name)) = state.sessions.get(idx).map(|sess| {
        (
            read_cstr(&sess.file.info.account_name),
            sess.secure_pass,
            read_cstr(&sess.file.info.account_pass),
            sess.file.mob_extra[s].class_master,
            sess.file.chars[s].base_score.level,
            read_cstr(&sess.file.chars[s].mob_name),
        )
    }) else {
        return true;
    };
    if !secure {
        state.log_msg("err,deletechar secure illegal", &acc_name, 0);
        return true;
    }

    let given_pass = read_cstr(&m.password);
    let pass_ok = if !mem_pass.is_empty() {
        given_pass == mem_pass
    } else {
        let (lst, _, _, llogs) = store.login(&acc_name, &given_pass).await;
        state.push_store_logs(llogs);
        lst == StoreStatus::Ok
    };
    if !pass_ok {
        state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
        state.log_msg("err,deletechar password", &acc_name, 0);
        return true;
    }

    if (cm != CLASS_MASTER_MORTAL && cm != CLASS_MASTER_ARCH) || lvl >= 219 {
        state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }

    let (del_ok, dlogs) = store.delete_character(&acc_name, &char_name).await;
    state.push_store_logs(dlogs);
    if !del_ok && store.is_w2db() {
        state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }

    state.log_msg(format!("delete char [{char_name}]"), &acc_name, 0);
    let Some(sess_mut) = state.sessions.get_mut(idx) else {
        return true;
    };
    sess_mut.file.short_skill[s].fill(0);
    sess_mut.file.chars[s] = Default::default();
    sess_mut.file.mob_extra[s] = Default::default();
    let file_clone = sess_mut.file.clone();
    let sel = build_sel_char(&file_clone);

    if !store.is_w2db() {
        let (_, meta, slogs) = store.save(&file_clone, false, &[]).await;
        state.push_store_logs(slogs);
        record_save_metrics(state, &meta);
    }

    let mut out = vec![0u8; SZ_CNF_NEW_CHARACTER];
    if encode_cnf_sel_char(opcodes::DB_CNF_DELETE_CHARACTER, m.header.id, &sel, &mut out).is_ok() {
        state.send_tmsrv(conn, out);
    }
    true
}

/// Handles `_MSG_DBCreateArchCharacter` (`0x081F`).
pub async fn handle_create_arch_character(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgDbCreateArchCharacter::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Some((acc_name, slot)) = state.sessions.get(idx).and_then(|sess| {
        let slot = (0..MOB_PER_ACCOUNT).find(|&i| sess.file.chars[i].mob_name[0] == 0)?;
        Some((read_cstr(&sess.file.info.account_name), slot))
    }) else {
        state.send_signal(conn, opcodes::DB_CNF_ARCH_FAIL, m.header.id, &[]);
        return true;
    };
    if !(0..4).contains(&m.mob_class) || !is_valid_char_name(&m.mob_name) {
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }
    let mob_name = write_cstr::<NAME_LENGTH>(&m.mob_name);
    let char_str = read_cstr(&mob_name);
    let (ok, logs) = store.create_character(&acc_name, &char_str).await;
    state.push_store_logs(logs);
    if !ok {
        state.send_signal(conn, opcodes::DB_CNF_ARCH_FAIL, m.header.id, &[]);
        return true;
    }
    let base_mob = state.base_mobs[m.mob_class as usize].clone();
    let Some(mut file_clone) = state.sessions.get(idx).map(|s| s.file.clone()) else {
        return true;
    };
    file_clone.chars[slot] = base_mob;
    file_clone.chars[slot].mob_name = mob_name;
    file_clone.mob_extra[slot] = MobExtra {
        class_master: CLASS_MASTER_ARCH,
        mortal_face: m.mortal_face as i16,
        ..MobExtra::default()
    };
    file_clone.mob_extra[slot].arch_quests[0] = m.mortal_slot as i8;
    file_clone.affects[slot].fill(Default::default());
    file_clone.short_skill[slot].fill(0xFF);
    let (st, meta, slogs) = store.save(&file_clone, false, &[]).await;
    state.push_store_logs(slogs);
    record_save_metrics(state, &meta);
    if st != StoreStatus::Ok {
        let _ = store.load(&acc_name, true).await;
        state.send_signal(conn, opcodes::DB_CNF_ARCH_FAIL, m.header.id, &[]);
        state.log_msg("err,newarch fail - save", &char_str, 0);
        return true;
    }
    if let Some(smut) = state.sessions.get_mut(idx) {
        smut.file = file_clone;
    }
    state.send_signal(conn, opcodes::DB_CNF_ARCH_SUCCESS, m.header.id, &[slot as i32]);
    true
}

pub(crate) fn is_valid_char_name(raw: &[u8; NAME_LENGTH]) -> bool {
    let s = read_cstr(raw);
    if sanitize_upper(&s).is_none() {
        return false;
    }
    let up = s.to_ascii_uppercase();
    if matches!(up.as_str(), "KING" | "KINGDOM" | "GRITAR" | "RELO") {
        return false;
    }
    !read_cstr_bytes(raw).windows(2).any(|w| w == [0xED, 0xED])
}
