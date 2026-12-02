//! Stateless helper functions for `W2DbClient` serial packing, pending saves, and status mapping.

use std::path::Path;

use dbsrv_core::protocol::account_codec::encode_account_file;
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::{ACCOUNT_FILE_SIZE, MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT, TOTAL_ITEM_SLOTS};
use dbsrv_core::serials::{AccountSerialState, SerialSlots};

use super::StoreStatus;
use super::w2db_client::SaveReplyMeta;
use crate::pb;

pub(crate) const fn slot_meta(flat_idx: usize) -> (i32, i32) {
    let per_char = MAX_EQUIP + MAX_CARRY;
    if flat_idx >= MOB_PER_ACCOUNT * per_char {
        (-1, -1)
    } else {
        let ch = (flat_idx / per_char) as i32;
        let rem = flat_idx % per_char;
        let carry = if rem >= MAX_EQUIP { (rem - MAX_EQUIP) as i32 } else { -1 };
        (ch, carry)
    }
}

pub(crate) fn write_pending(
    run_dir: &Path,
    file: &AccountFile,
    name: &str,
    meta: &mut SaveReplyMeta,
    logs: &mut Vec<(String, String)>,
) {
    let dir = run_dir.join("w2db_pending");
    let _ = std::fs::create_dir_all(&dir);
    let up = name.to_ascii_uppercase();
    let path = dir.join(&up);
    let mut buf = vec![0u8; ACCOUNT_FILE_SIZE];
    if encode_account_file(file, &mut buf).is_ok() {
        let _ = std::fs::write(&path, buf);
    }
    let msg = format!("err,w2db save failed, account kept in ./w2db_pending/{up}");
    logs.push((msg.clone(), name.to_string()));
    eprintln!("[w2db] {msg}");
    meta.alerts.push(msg);
    meta.w2db_pending += 1;
}

pub(crate) fn rpc_err(what: &str, st: &tonic::Status) -> String {
    format!("err,w2db {what}: {} {}", st.code() as i32, st.message())
}

pub(crate) fn map_status(s: i32) -> StoreStatus {
    match pb::Status::try_from(s) {
        Ok(pb::Status::Ok) => StoreStatus::Ok,
        Ok(pb::Status::NoAccount) => StoreStatus::NoAccount,
        Ok(pb::Status::WrongPassword) => StoreStatus::WrongPassword,
        Ok(pb::Status::Locked) => StoreStatus::Locked,
        Ok(pb::Status::AccountExists) => StoreStatus::Exists,
        Ok(pb::Status::NameTaken) => StoreStatus::NameTaken,
        Ok(pb::Status::NumericNotSet) => StoreStatus::NumericNotSet,
        Ok(pb::Status::Invalid) => StoreStatus::Invalid,
        Ok(pb::Status::RateLimited) => StoreStatus::RateLimited,
        Ok(pb::Status::Banned) => StoreStatus::Banned,
        _ => StoreStatus::Fail,
    }
}

pub(crate) fn pack_items(file: &AccountFile) -> [u64; TOTAL_ITEM_SLOTS] {
    let mut out = [0u64; TOTAL_ITEM_SLOTS];
    for c in 0..MOB_PER_ACCOUNT {
        for e in 0..MAX_EQUIP {
            out[SerialSlots::equip_offset(c, e)] = file.chars[c].equip[e].to_bits();
        }
        for k in 0..MAX_CARRY {
            out[SerialSlots::carry_offset(c, k)] = file.chars[c].carry[k].to_bits();
        }
    }
    for i in 0..dbsrv_core::protocol::MAX_CARGO {
        out[SerialSlots::cargo_offset(i)] = file.cargo[i].to_bits();
    }
    out
}

pub(crate) fn build_serial_state(file: &AccountFile, serials: &SerialSlots, version: u64) -> AccountSerialState {
    AccountSerialState {
        version,
        items: pack_items(file),
        serials: serials.serials,
        gone: Vec::new(),
    }
}
