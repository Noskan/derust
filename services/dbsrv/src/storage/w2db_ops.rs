//! Auxiliary RPCs and trade handoff resolution for [`W2DbClient`].

use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::ItemHandoff;
use dbsrv_core::protocol::{MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT};
use dbsrv_core::serials::{IncomingHandoff, SerialSlots, normalize_account_key};

use super::StoreStatus;
use super::w2db_client::{SaveReplyMeta, W2DB_DEADLINE, W2DB_LOGIN_DEADLINE, W2DbClient};
use super::w2db_from_proto::proto_to_account;
use super::w2db_helpers::{map_status, rpc_err};
use crate::pb;
use crate::wire::{read_cstr, write_cstr};

impl W2DbClient {
    pub(crate) async fn load_ephemeral(
        &mut self,
        name: &str,
    ) -> (
        StoreStatus,
        Option<(u64, AccountFile, SerialSlots)>,
        Vec<(String, String)>,
    ) {
        let mut req = tonic::Request::new(pb::LoadAccountRequest {
            name: name.as_bytes().to_vec(),
        });
        req.set_timeout(W2DB_DEADLINE);
        let rep = match self.stub.load_account(req).await {
            Ok(r) => r.into_inner(),
            Err(st) => return (StoreStatus::Fail, None, vec![(rpc_err("load", &st), name.to_string())]),
        };
        let st = map_status(rep.status);
        if st != StoreStatus::Ok {
            return (st, None, Vec::new());
        }
        let Some(acc_pb) = rep.account else {
            return (StoreStatus::Invalid, None, Vec::new());
        };
        match proto_to_account(&acc_pb) {
            Ok((f, s)) => (StoreStatus::Ok, Some((acc_pb.version, f, s)), Vec::new()),
            Err(_) => (StoreStatus::Invalid, None, Vec::new()),
        }
    }

    pub async fn reset_sessions(&mut self) -> Vec<(String, String)> {
        let mut req = tonic::Request::new(pb::ResetSessionsRequest {});
        req.set_timeout(W2DB_DEADLINE);
        match self.stub.reset_sessions(req).await {
            Ok(_) => Vec::new(),
            Err(st) => vec![(rpc_err("reset sessions", &st), "-system".to_string())],
        }
    }

    pub(crate) async fn sync_numeric_after_save(
        &mut self,
        key: &[u8; 16],
        name: &str,
        file: &AccountFile,
        meta: &mut SaveReplyMeta,
        logs: &mut Vec<(String, String)>,
    ) -> Option<StoreStatus> {
        let tok = file.info.numeric_token;
        if tok[0] as i8 == -1 || tok[0] == 0 || self.numerics.get(key) == Some(&tok) {
            return None;
        }
        let mut nreq = tonic::Request::new(pb::SetNumericPasswordRequest {
            name: name.as_bytes().to_vec(),
            numeric: read_cstr(&tok).into_bytes(),
        });
        nreq.set_timeout(W2DB_LOGIN_DEADLINE);
        match self.stub.set_numeric_password(nreq).await {
            Ok(r) => {
                if map_status(r.into_inner().status) == StoreStatus::Ok {
                    self.numerics.insert(*key, tok);
                    None
                } else {
                    meta.w2db_failures += 1;
                    Some(StoreStatus::Fail)
                }
            }
            Err(st) => {
                meta.w2db_failures += 1;
                logs.push((rpc_err("numeric", &st), name.to_string()));
                Some(StoreStatus::Fail)
            }
        }
    }

    pub async fn create_account(
        &mut self,
        name: &str,
        password: &str,
        bonus: bool,
    ) -> (StoreStatus, Vec<(String, String)>) {
        let mut req = tonic::Request::new(pb::CreateAccountRequest {
            name: name.as_bytes().to_vec(),
            password: password.as_bytes().to_vec(),
            bonus,
            invite_code: String::new(),
        });
        req.set_timeout(W2DB_LOGIN_DEADLINE);
        match self.stub.create_account(req).await {
            Ok(r) => (map_status(r.into_inner().status), Vec::new()),
            Err(st) => (
                StoreStatus::Fail,
                vec![(rpc_err("create account", &st), name.to_string())],
            ),
        }
    }

    pub async fn set_password(&mut self, name: &str, password: &str) -> (StoreStatus, Vec<(String, String)>) {
        let mut req = tonic::Request::new(pb::SetPasswordRequest {
            name: name.as_bytes().to_vec(),
            password: password.as_bytes().to_vec(),
        });
        req.set_timeout(W2DB_LOGIN_DEADLINE);
        match self.stub.set_password(req).await {
            Ok(r) => (map_status(r.into_inner().status), Vec::new()),
            Err(st) => (
                StoreStatus::Fail,
                vec![(rpc_err("set password", &st), name.to_string())],
            ),
        }
    }

    pub async fn check_numeric(&mut self, name: &str, numeric: &str) -> (StoreStatus, Vec<(String, String)>) {
        let key = normalize_account_key(name.as_bytes());
        if let Some(cached) = self.numerics.get(&key)
            && cached[0] != 0
        {
            return if read_cstr(cached) == numeric {
                (StoreStatus::Ok, Vec::new())
            } else {
                (StoreStatus::WrongPassword, Vec::new())
            };
        }
        let mut req = tonic::Request::new(pb::CheckNumericPasswordRequest {
            name: name.as_bytes().to_vec(),
            numeric: numeric.as_bytes().to_vec(),
        });
        req.set_timeout(W2DB_LOGIN_DEADLINE);
        match self.stub.check_numeric_password(req).await {
            Ok(r) => {
                let st = map_status(r.into_inner().status);
                if st == StoreStatus::Ok {
                    self.numerics.insert(key, write_cstr(numeric.as_bytes()));
                }
                (st, Vec::new())
            }
            Err(st) => (
                StoreStatus::Fail,
                vec![(rpc_err("numeric check", &st), name.to_string())],
            ),
        }
    }

    pub async fn find_character(&mut self, name: &str) -> (StoreStatus, String, i32, Vec<(String, String)>) {
        let mut req = tonic::Request::new(pb::FindCharacterRequest {
            name: name.as_bytes().to_vec(),
        });
        req.set_timeout(W2DB_DEADLINE);
        match self.stub.find_character(req).await {
            Ok(r) => {
                let inner = r.into_inner();
                (
                    map_status(inner.status),
                    String::from_utf8_lossy(&inner.account_name).into_owned(),
                    inner.slot as i32,
                    Vec::new(),
                )
            }
            Err(st) => (
                StoreStatus::Fail,
                String::new(),
                -1,
                vec![(rpc_err("find character", &st), name.to_string())],
            ),
        }
    }

    pub async fn delete_character(&mut self, account: &str, slot: u32) -> (StoreStatus, Vec<(String, String)>) {
        let key = normalize_account_key(account.as_bytes());
        let mut logs = Vec::new();
        let mut expected_version = match self.states.get(&key) {
            Some(s) => s.version,
            None => {
                let (st, loaded, mut llogs) = self.load_ephemeral(account).await;
                logs.append(&mut llogs);
                let Some((v, _, _)) = loaded else {
                    return (st, logs);
                };
                v
            }
        };
        for _attempt in 0..2 {
            let mut req = tonic::Request::new(pb::DeleteCharacterRequest {
                account_name: account.as_bytes().to_vec(),
                expected_version,
                slot,
                residue: None,
            });
            req.set_timeout(W2DB_DEADLINE);
            match self.stub.delete_character(req).await {
                Ok(r) => {
                    let rep = r.into_inner();
                    if rep.status == pb::Status::VersionConflict as i32 {
                        expected_version = rep.version;
                        continue;
                    }
                    let st = map_status(rep.status);
                    if st == StoreStatus::Ok
                        && let Some(state) = self.states.get_mut(&key)
                    {
                        state.version = rep.version;
                        let eq_s = SerialSlots::equip_offset(slot as usize, 0);
                        let ca_s = SerialSlots::carry_offset(slot as usize, 0);
                        state.serials[eq_s..eq_s + MAX_EQUIP].fill(0);
                        state.serials[ca_s..ca_s + MAX_CARRY].fill(0);
                        state.items[eq_s..eq_s + MAX_EQUIP].fill(0);
                        state.items[ca_s..ca_s + MAX_CARRY].fill(0);
                    }
                    return (st, logs);
                }
                Err(gs) => {
                    logs.push((rpc_err("delete character", &gs), account.to_string()));
                    return (StoreStatus::Fail, logs);
                }
            }
        }
        (StoreStatus::Fail, logs)
    }

    pub async fn report_bug(
        &mut self,
        account: &str,
        character: &str,
        server: i32,
        pos_x: i32,
        pos_y: i32,
        text: &str,
    ) -> (StoreStatus, Vec<(String, String)>) {
        let mut req = tonic::Request::new(pb::ReportBugRequest {
            account_name: account.as_bytes().to_vec(),
            character_name: character.as_bytes().to_vec(),
            server,
            pos_x,
            pos_y,
            text: text.as_bytes().to_vec(),
        });
        req.set_timeout(W2DB_DEADLINE);
        match self.stub.report_bug(req).await {
            Ok(r) => (map_status(r.into_inner().status), Vec::new()),
            Err(st) => (
                StoreStatus::Fail,
                vec![(rpc_err("bug report", &st), account.to_string())],
            ),
        }
    }

    pub async fn set_session(&mut self, account: &str, online: bool) -> Vec<(String, String)> {
        let mut req = tonic::Request::new(pb::SetSessionRequest {
            name: account.as_bytes().to_vec(),
            online,
        });
        req.set_timeout(W2DB_DEADLINE);
        if let Err(st) = self.stub.set_session(req).await {
            let label = if online { "session on" } else { "session off" };
            return vec![(rpc_err(label, &st), account.to_string())];
        }
        Vec::new()
    }

    pub(crate) fn collect_incoming_handoffs(
        &mut self,
        handoffs: &[ItemHandoff],
        self_key: &[u8; 16],
        name: &str,
        logs: &mut Vec<(String, String)>,
    ) -> Vec<IncomingHandoff> {
        let mut incoming = Vec::with_capacity(handoffs.len());
        for h in handoffs {
            let from_key = normalize_account_key(&h.from_account);
            let serial = if &from_key == self_key {
                0
            } else if let Some(giver) = self.states.get_mut(&from_key) {
                let target_bits = h.item.to_bits();
                let mut found = 0u64;
                if (0..MOB_PER_ACCOUNT as i32).contains(&h.from_char) && (0..MAX_CARRY as i32).contains(&h.from_carry) {
                    let idx = SerialSlots::carry_offset(h.from_char as usize, h.from_carry as usize);
                    let ser = giver.serials[idx];
                    if ser != 0 && giver.items[idx] == target_bits && !self.claimed.contains(&ser) {
                        self.claimed.insert(ser);
                        found = ser;
                    }
                }
                if found == 0 {
                    let mut best: Option<usize> = None;
                    for (i, d) in giver.gone.iter().enumerate() {
                        if d.item.to_bits() != target_bits {
                            continue;
                        }
                        best = Some(i);
                        if d.char_slot == h.from_char && d.carry_slot == h.from_carry {
                            break;
                        }
                    }
                    if let Some(pos) = best {
                        found = giver.gone.remove(pos).serial;
                    }
                }
                found
            } else {
                0
            };
            if serial != 0 {
                incoming.push(IncomingHandoff { item: h.item, serial });
            } else {
                logs.push((
                    format!(
                        "err,w2db handoff not resolved: item {} from {} carry {}",
                        h.item.index,
                        read_cstr(&h.from_account),
                        h.from_carry
                    ),
                    name.to_string(),
                ));
            }
        }
        incoming
    }
}
