//! In-memory persistence backend used by unit and integration test suites.

use std::collections::HashMap;

use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH};

use super::StoreStatus;
use crate::wire::{read_cstr, write_cstr, write_upper_cstr};

/// Deterministic in-memory account, character, and bug-report store.
#[derive(Debug, Default)]
pub struct MemoryStore {
    pub accounts: HashMap<String, AccountFile>,
    pub chars: HashMap<String, String>,
    pub bug_reports: Vec<(String, String, i32, i32, i32, String)>,
}

impl MemoryStore {
    pub fn login(
        &self,
        account: &str,
        password: &str,
    ) -> (StoreStatus, Option<AccountFile>, i32, Vec<(String, String)>) {
        let key = account.to_ascii_uppercase();
        let Some(file) = self.accounts.get(&key) else {
            return (StoreStatus::NoAccount, None, 0, Vec::new());
        };
        if read_cstr(&file.info.account_pass) != password {
            return (StoreStatus::WrongPassword, None, 0, Vec::new());
        }
        (StoreStatus::Ok, Some(file.clone()), 0, Vec::new())
    }

    pub fn create_account(
        &mut self,
        account: &str,
        password: &str,
        info: Option<&AccountFile>,
    ) -> (StoreStatus, Vec<(String, String)>) {
        let key = account.to_ascii_uppercase();
        if self.accounts.contains_key(&key) {
            return (StoreStatus::Exists, Vec::new());
        }
        let mut acc = info.cloned().unwrap_or_default();
        acc.info.account_name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(account.as_bytes());
        acc.info.account_pass = write_cstr::<ACCOUNTPASS_LENGTH>(password.as_bytes());
        acc.info.numeric_token[0] = (-1i8) as u8;
        self.accounts.insert(key, acc);
        (StoreStatus::Ok, Vec::new())
    }

    pub fn set_password(&mut self, account: &str, password: &str) -> (StoreStatus, Vec<(String, String)>) {
        if let Some(acc) = self.accounts.get_mut(&account.to_ascii_uppercase()) {
            acc.info.account_pass = write_cstr::<ACCOUNTPASS_LENGTH>(password.as_bytes());
            (StoreStatus::Ok, Vec::new())
        } else {
            (StoreStatus::NoAccount, Vec::new())
        }
    }

    pub fn create_character(&mut self, account: &str, char_name: &str) -> bool {
        let key = char_name.to_ascii_uppercase();
        if self.chars.contains_key(&key) {
            return false;
        }
        self.chars.insert(key, account.to_ascii_uppercase());
        true
    }
}
