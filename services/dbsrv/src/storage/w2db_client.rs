//! Async `tonic` Unix-socket `w2db` client with exact `W2DbClient.cpp` anti-dupe tracking.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::{Item, ItemHandoff};
use dbsrv_core::protocol::{MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT};
use dbsrv_core::serials::{
    AccountSerialState, DepartedItem, MAX_DEPARTED_ITEMS, SerialSlots, SerialWorkspace, infer_serials_with_workspace,
    normalize_account_key,
};
use hyper_util::rt::TokioIo;
use tokio::net::UnixStream;
use tonic::transport::{Channel, Endpoint, Uri};
use tower::service_fn;

use super::w2db_helpers::{build_serial_state, map_status, pack_items, rpc_err, slot_meta, write_pending};
use super::{StorageError, StoreStatus, w2db_from_proto::proto_to_account, w2db_to_proto::account_to_proto};
use crate::pb;
use crate::wire::read_cstr;

pub(crate) const W2DB_DEADLINE: Duration = Duration::from_millis(2000);
pub(crate) const W2DB_LOGIN_DEADLINE: Duration = Duration::from_millis(5000);

/// Metrics and dupe alerts yielded by `W2DbClient::save`.
#[derive(Debug, Clone, Default)]
pub struct SaveReplyMeta {
    pub w2db_failures: u64,
    pub w2db_pending: u64,
    pub dupe_suspects: u64,
    pub alerts: Vec<String>,
}

/// Async gRPC client to `w2db` over Unix domain socket with trade handoff serial tracking.
#[derive(Debug)]
pub struct W2DbClient {
    pub(crate) stub: pb::w2_db_client::W2DbClient<Channel>,
    pub(crate) run_dir: PathBuf,
    pub(crate) states: HashMap<[u8; 16], AccountSerialState>,
    pub(crate) claimed: HashSet<u64>,
    pub(crate) ws: SerialWorkspace,
    pub(crate) numerics: HashMap<[u8; 16], [u8; 6]>,
}

impl W2DbClient {
    /// Connects over Unix domain socket `socket_path` and verifies `Health` (`database_ok == true`).
    pub async fn connect(socket_path: &str, run_dir: &Path) -> Result<(Self, String), StorageError> {
        let path_owned = socket_path.to_string();
        let channel = Endpoint::try_from("http://[::]:50051")
            .map_err(|e| StorageError::W2DbUnavailable(e.to_string()))?
            .connect_timeout(W2DB_DEADLINE)
            .timeout(W2DB_LOGIN_DEADLINE)
            .connect_with_connector(service_fn(move |_: Uri| {
                let p = path_owned.clone();
                async move {
                    let stream = UnixStream::connect(&p).await?;
                    Ok::<_, std::io::Error>(TokioIo::new(stream))
                }
            }))
            .await
            .map_err(|e| {
                let msg = format!("w2db fora do ar em {socket_path}: {e}");
                eprintln!("[w2db] {msg}");
                StorageError::W2DbUnavailable(msg)
            })?;

        let mut stub = pb::w2_db_client::W2DbClient::new(channel);
        let mut req = tonic::Request::new(pb::HealthRequest {});
        req.set_timeout(W2DB_DEADLINE);
        let rep = stub
            .health(req)
            .await
            .map_err(|st| {
                let msg = format!("w2db fora do ar em {socket_path}: {}", st.message());
                eprintln!("[w2db] {msg}");
                StorageError::W2DbUnavailable(msg)
            })?
            .into_inner();
        if !rep.database_ok {
            let msg = format!("w2db fora do ar em {socket_path}: banco indisponível");
            eprintln!("[w2db] {msg}");
            return Err(StorageError::W2DbUnavailable(msg));
        }
        Ok((
            Self {
                stub,
                run_dir: run_dir.to_path_buf(),
                states: HashMap::new(),
                claimed: HashSet::new(),
                ws: SerialWorkspace::new(),
                numerics: HashMap::new(),
            },
            rep.version,
        ))
    }

    pub async fn login(
        &mut self,
        name: &str,
        password: &str,
    ) -> (StoreStatus, Option<AccountFile>, i32, Vec<(String, String)>) {
        let mut req = tonic::Request::new(pb::AccountLoginRequest {
            name: name.as_bytes().to_vec(),
            password: password.as_bytes().to_vec(),
            ip: String::new(),
        });
        req.set_timeout(W2DB_LOGIN_DEADLINE);
        let rep = match self.stub.account_login(req).await {
            Ok(r) => r.into_inner(),
            Err(st) => {
                return (
                    StoreStatus::Fail,
                    None,
                    0,
                    vec![(rpc_err("login", &st), name.to_string())],
                );
            }
        };
        let lock = rep.lock_seconds as i32;
        let st = map_status(rep.status);
        if st != StoreStatus::Ok {
            return (st, None, lock, Vec::new());
        }
        let Some(acc_pb) = rep.account else {
            return (StoreStatus::Invalid, None, lock, Vec::new());
        };
        let Ok((mut file, serials)) = proto_to_account(&acc_pb) else {
            return (StoreStatus::Invalid, None, lock, Vec::new());
        };
        file.info.account_pass = crate::wire::write_cstr(password.as_bytes());
        self.record_state(name, acc_pb.version, &file, &serials, true);
        (StoreStatus::Ok, Some(file), lock, Vec::new())
    }

    pub async fn load(&mut self, name: &str, keep: bool) -> (StoreStatus, Option<AccountFile>, Vec<(String, String)>) {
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
        let Ok((file, serials)) = proto_to_account(&acc_pb) else {
            return (StoreStatus::Invalid, None, Vec::new());
        };
        if keep {
            self.record_state(name, acc_pb.version, &file, &serials, false);
        }
        (StoreStatus::Ok, Some(file), Vec::new())
    }

    pub async fn save(
        &mut self,
        file: &AccountFile,
        logout: bool,
        handoffs: &[ItemHandoff],
    ) -> (StoreStatus, SaveReplyMeta, Vec<(String, String)>) {
        let name = read_cstr(&file.info.account_name);
        let key = normalize_account_key(name.as_bytes());
        let mut logs = Vec::new();
        let mut meta = SaveReplyMeta::default();

        let incoming = self.collect_incoming_handoffs(handoffs, &key, &name, &mut logs);
        let now_items = pack_items(file);

        for attempt in 0..2 {
            let have_cached = self.states.contains_key(&key) && attempt == 0;
            if !have_cached {
                let (st, loaded_opt, mut load_logs) = self.load_ephemeral(&name).await;
                logs.append(&mut load_logs);
                let Some((v, loaded_file, loaded_ser)) = loaded_opt else {
                    if st == StoreStatus::Fail {
                        meta.w2db_failures += 1;
                        write_pending(&self.run_dir, file, &name, &mut meta, &mut logs);
                    }
                    return (st, meta, logs);
                };
                self.record_state(&name, v, &loaded_file, &loaded_ser, false);
            }

            let Some(st_ref) = self.states.get(&key) else {
                return (StoreStatus::Fail, meta, logs);
            };
            let mut inferred = SerialSlots::default();
            infer_serials_with_workspace(&now_items, st_ref, &incoming, &mut inferred, &mut self.ws);

            let mut req = tonic::Request::new(pb::SaveAccountRequest {
                account: Some(account_to_proto(file, &inferred, st_ref.version)),
                logout,
                reason: if logout { "saída" } else { "gravação" }.to_string(),
                destroyed: Vec::new(),
            });
            req.set_timeout(W2DB_DEADLINE);

            let rep = match self.stub.save_account(req).await {
                Ok(r) => r.into_inner(),
                Err(st) => {
                    logs.push((rpc_err("save", &st), name.clone()));
                    meta.w2db_failures += 1;
                    write_pending(&self.run_dir, file, &name, &mut meta, &mut logs);
                    return (StoreStatus::Fail, meta, logs);
                }
            };
            if rep.status == pb::Status::VersionConflict as i32 {
                logs.push(("err,w2db version conflict, reloading".to_string(), name.clone()));
                continue;
            }
            let status = map_status(rep.status);
            if status != StoreStatus::Ok {
                return (status, meta, logs);
            }

            self.commit_saved_state(&key, &rep, now_items, &mut inferred);
            if !rep.dupe_suspects.is_empty() {
                let alert = format!(
                    "err,w2db {} dupe suspect(s) in {}, new serial {}",
                    rep.dupe_suspects.len(),
                    name,
                    rep.dupe_suspects[0]
                );
                logs.push((alert.clone(), name.clone()));
                eprintln!("[w2db] {alert}");
                meta.alerts.push(alert);
                meta.dupe_suspects += rep.dupe_suspects.len() as u64;
            }
            if let Some(st) = self
                .sync_numeric_after_save(&key, &name, file, &mut meta, &mut logs)
                .await
            {
                return (st, meta, logs);
            }
            return (StoreStatus::Ok, meta, logs);
        }

        logs.push(("err,w2db version conflict twice".to_string(), name.clone()));
        write_pending(&self.run_dir, file, &name, &mut meta, &mut logs);
        (StoreStatus::Fail, meta, logs)
    }

    fn commit_saved_state(
        &mut self,
        key: &[u8; 16],
        rep: &pb::SaveAccountReply,
        now_items: [u64; dbsrv_core::protocol::TOTAL_ITEM_SLOTS],
        inferred: &mut SerialSlots,
    ) {
        let Some(st) = self.states.get_mut(key) else {
            return;
        };
        for (i, &prev_ser) in st.serials.iter().enumerate() {
            if prev_ser == 0 {
                continue;
            }
            let was_claimed = self.claimed.remove(&prev_ser);
            if self.ws.is_taken(i) || was_claimed {
                continue;
            }
            let (ch, carry) = slot_meta(i);
            st.gone.push(DepartedItem {
                item: Item::from_bits(st.items[i]),
                serial: prev_ser,
                char_slot: ch,
                carry_slot: carry,
            });
        }
        if st.gone.len() > MAX_DEPARTED_ITEMS {
            let excess = st.gone.len() - MAX_DEPARTED_ITEMS;
            st.gone.drain(..excess);
        }
        for a in &rep.assigned {
            let (c, s) = (a.character_slot as usize, a.slot as usize);
            match pb::Container::try_from(a.container) {
                Ok(pb::Container::Equip) if c < MOB_PER_ACCOUNT && s < MAX_EQUIP => {
                    inferred.serials[SerialSlots::equip_offset(c, s)] = a.serial;
                }
                Ok(pb::Container::Carry) if c < MOB_PER_ACCOUNT && s < MAX_CARRY => {
                    inferred.serials[SerialSlots::carry_offset(c, s)] = a.serial;
                }
                Ok(pb::Container::Cargo) if s < dbsrv_core::protocol::MAX_CARGO => {
                    inferred.serials[SerialSlots::cargo_offset(s)] = a.serial;
                }
                _ => {}
            }
        }
        st.version = rep.version;
        st.items = now_items;
        st.serials = inferred.serials;
    }

    pub(crate) fn record_state(
        &mut self,
        name: &str,
        version: u64,
        file: &AccountFile,
        serials: &SerialSlots,
        clear_numeric: bool,
    ) {
        let key = normalize_account_key(name.as_bytes());
        let mut next = build_serial_state(file, serials, version);
        if let Some(prev) = self.states.get(&key) {
            next.gone = prev.gone.clone();
        }
        self.states.insert(key, next);
        if clear_numeric {
            self.numerics.remove(&key);
        }
    }

    pub fn forget(&mut self, account: &str) {
        let key = normalize_account_key(account.as_bytes());
        self.states.remove(&key);
        self.numerics.remove(&key);
    }
}
