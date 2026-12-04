//! Legacy flat-file persistence store (`./account/<first>/<ACC>`, `./char/<first>/<CHAR>`).

use std::fs;
use std::path::{Path, PathBuf};

use dbsrv_core::protocol::ACCOUNT_FILE_SIZE;
use dbsrv_core::protocol::account_codec::{decode_account_file, encode_account_file};
use dbsrv_core::protocol::account_types::AccountFile;

use crate::wire::read_cstr;

/// Legacy binary flat-file persistence store for standalone non-`w2db` mode.
#[derive(Debug, Clone)]
pub struct FlatFileStore {
    root: PathBuf,
}

impl FlatFileStore {
    /// Creates a flat-file store rooted at `run_dir` (typically `DBSRV/Run`).
    #[must_use]
    pub fn new(run_dir: &Path) -> Self {
        Self {
            root: run_dir.to_path_buf(),
        }
    }

    /// Reads an `8640`-byte account file if present and valid.
    pub fn read_account(&self, account: &str) -> std::io::Result<Option<AccountFile>> {
        let Some(path) = self.account_path(account) else {
            return Ok(None);
        };
        if !path.is_file() {
            return Ok(None);
        }
        let raw = fs::read(path)?;
        if raw.len() != ACCOUNT_FILE_SIZE {
            return Ok(None);
        }
        Ok(decode_account_file(&raw).ok())
    }

    /// Writes an `8640`-byte account file atomically (write temp + rename).
    pub fn write_account(&self, file: &AccountFile) -> std::io::Result<()> {
        let name = read_cstr(&file.info.account_name);
        let Some(path) = self.account_path(&name) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid reserved account name",
            ));
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut buf = vec![0u8; ACCOUNT_FILE_SIZE];
        encode_account_file(file, &mut buf)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, &buf)?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    /// Creates `./char/<first>/<UPPER_CHAR>` storing the 16-byte account name if not already taken.
    #[must_use]
    pub fn create_character(&self, account: &str, char_name: &str) -> bool {
        let Some(path) = self.char_path(char_name) else {
            return false;
        };
        if path.exists() {
            return false;
        }
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let acc = crate::wire::write_upper_cstr::<16>(account.as_bytes());
        fs::write(path, acc).is_ok()
    }

    /// Deletes `./char/<first>/<UPPER_CHAR>`.
    #[must_use]
    pub fn delete_character(&self, char_name: &str) -> bool {
        let Some(path) = self.char_path(char_name) else {
            return false;
        };
        fs::remove_file(path).is_ok()
    }

    /// Looks up owning account name from `./char/<first>/<UPPER_CHAR>`.
    #[must_use]
    pub fn find_account_by_char(&self, char_name: &str) -> Option<String> {
        let path = self.char_path(char_name)?;
        let raw = fs::read(path).ok()?;
        let s = read_cstr(&raw);
        if s.is_empty() { None } else { Some(s) }
    }

    fn account_path(&self, account: &str) -> Option<PathBuf> {
        let up = sanitize_upper(account)?;
        Some(self.root.join("account").join(first_key(&up)).join(&up))
    }

    fn char_path(&self, char_name: &str) -> Option<PathBuf> {
        let up = sanitize_upper(char_name)?;
        Some(self.root.join("char").join(first_key(&up)).join(&up))
    }
}

/// Checks forbidden DOS device names (`COM0`..`COM9`, `LPT0`..`LPT9`) matching `CFileDB.cpp`.
#[must_use]
pub fn sanitize_upper(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches('\0');
    if trimmed.is_empty() || trimmed.len() >= 16 || trimmed.contains('/') || trimmed.contains('\\') {
        return None;
    }
    let up = trimmed.to_ascii_uppercase();
    let b = up.as_bytes();
    if b.len() == 4 && (up.starts_with("COM") || up.starts_with("LPT")) && b[3].is_ascii_digit() {
        return None;
    }
    Some(up)
}

/// Maps uppercased account/character name to bucket folder `'A'..='Z'` or `"etc"` (`BASE_GetFirstKey`).
#[must_use]
pub fn first_key(upper: &str) -> String {
    match upper.as_bytes().first().copied() {
        Some(c) if c.is_ascii_alphabetic() => (c as char).to_string(),
        _ => "etc".to_string(),
    }
}
