//! Stateless helper functions for `PgStore` serial packing, atomic password-free pending saves,
//! and `w2db::model::Status` mapping.

use std::path::Path;

use chrono::Utc;
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::{MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT, TOTAL_ITEM_SLOTS};
use dbsrv_core::serials::{AccountSerialState, SerialSlots};
use w2db::model::{Account, PENDING_SCHEMA_VERSION, PendingAccountFile, Status};

use super::StoreStatus;
use super::pg_store::SaveReplyMeta;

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

/// Persiste atomicamente (`tmp` + `rename`) o estado sanitizado da conta em
/// `./w2db_pending/<CONTA>.json`, sem senha, sem senha numérica e sem dados pessoais.
pub fn write_pending(
    run_dir: &Path,
    account: &Account,
    logout: bool,
    reason: &str,
    name: &str,
    meta: &mut SaveReplyMeta,
    logs: &mut Vec<(String, String)>,
) {
    let dir = run_dir.join("w2db_pending");
    let up = name.to_ascii_uppercase();
    let target = dir.join(format!("{up}.json"));
    let tmp = dir.join(format!(".{up}.json.tmp"));

    let pending = PendingAccountFile {
        schema_version: PENDING_SCHEMA_VERSION,
        saved_at: Utc::now(),
        base_version: account.version,
        logout,
        reason: reason.to_string(),
        account: account.clone(),
    };

    let write_res = std::fs::create_dir_all(&dir)
        .and_then(|()| {
            serde_json::to_vec_pretty(&pending).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        })
        .and_then(|bytes| std::fs::write(&tmp, bytes))
        .and_then(|()| std::fs::rename(&tmp, &target));

    let msg = match write_res {
        Ok(()) => format!("err,w2db save failed, account kept in ./w2db_pending/{up}.json"),
        Err(e) => format!("err,w2db save failed AND pending write failed for {up}: {e}"),
    };
    logs.push((msg.clone(), name.to_string()));
    eprintln!("[w2db] {msg}");
    meta.alerts.push(msg);
    meta.w2db_pending += 1;
}

pub(crate) fn map_status(s: Status) -> StoreStatus {
    match s {
        Status::Ok => StoreStatus::Ok,
        Status::NoAccount => StoreStatus::NoAccount,
        Status::WrongPassword => StoreStatus::WrongPassword,
        Status::Locked => StoreStatus::Locked,
        Status::AccountExists => StoreStatus::Exists,
        Status::NameTaken => StoreStatus::NameTaken,
        Status::NumericNotSet => StoreStatus::NumericNotSet,
        Status::Invalid => StoreStatus::Invalid,
        Status::RateLimited => StoreStatus::RateLimited,
        Status::Banned => StoreStatus::Banned,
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
