//! Case-insensitive, separator-normalizing virtual file system (`AssetVfs`) for WYD assets.
//!
//! Legacy Windows client code mixes `\` and `/` path separators and inconsistent ASCII casing
//! relative to on-disk asset names (for example `"music\\khepraBoss.mp3"` vs
//! `music/KhepraBoss.mp3`, `"UI\\SelServerScene2.txt"`, and `"itemicon01.wyt"` vs
//! `ItemIcon01.wyt`). [`AssetVfs`] indexes a base asset directory plus an optional higher-priority
//! overlay directory (such as a `client-layer` built over `data/global`) into an in-memory map
//! keyed by normalized relative paths so asset resolution behaves identically on Linux `ext4` and
//! Windows `NTFS`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Maximum directory recursion depth permitted while indexing an asset tree.
const MAX_VFS_WALK_DEPTH: usize = 32;

/// Normalizes a legacy client relative path into a canonical lowercase `/` VFS lookup key.
///
/// - Truncates at the first NUL byte (`'\0'`) to tolerate fixed-length C string buffers.
/// - Converts Windows backslashes (`'\'`) to forward slashes (`'/'`).
/// - Collapses repeated slashes and strips leading/inline `"."` segments.
/// - Rejects empty paths and any `".."` parent-traversal segments by returning `None`.
/// - Folds ASCII uppercase letters (`'A'..='Z'`) to lowercase.
#[must_use]
pub fn normalize_rel_path(rel: &str) -> Option<String> {
    let nul_trimmed = rel.split('\0').next().unwrap_or("").trim();
    if nul_trimmed.is_empty() {
        return None;
    }

    let mut normalized = String::with_capacity(nul_trimmed.len());
    for raw_seg in nul_trimmed.split(['/', '\\']) {
        if raw_seg.is_empty() || raw_seg == "." {
            continue;
        }
        if raw_seg == ".." {
            return None;
        }
        if !normalized.is_empty() {
            normalized.push('/');
        }
        for ch in raw_seg.chars() {
            normalized.push(ch.to_ascii_lowercase());
        }
    }

    if normalized.is_empty() { None } else { Some(normalized) }
}

/// Case-insensitive, overlay-capable asset virtual file system backed by an in-memory path index.
#[derive(Clone, Debug)]
pub struct AssetVfs {
    base_dir: PathBuf,
    overlay_dir: Option<PathBuf>,
    entries: HashMap<String, PathBuf>,
    miss_log: Option<Arc<Mutex<BTreeMap<String, usize>>>>,
}

impl AssetVfs {
    /// Indexes `base` and an optional higher-precedence `overlay` directory recursively.
    ///
    /// Files present in `overlay` override files in `base` whose relative paths normalize to the
    /// same ASCII-lowercased `/` key.
    ///
    /// # Errors
    ///
    /// Returns an [`io::Error`] if `base` (or `overlay`, when `Some`) cannot be read as a
    /// directory.
    pub fn from_dirs(base: &Path, overlay: Option<&Path>) -> io::Result<Self> {
        let mut entries = HashMap::new();
        index_tree(base, &mut entries)?;
        if let Some(ov) = overlay {
            index_tree(ov, &mut entries)?;
        }
        Ok(Self {
            base_dir: base.to_path_buf(),
            overlay_dir: overlay.map(Path::to_path_buf),
            entries,
            miss_log: None,
        })
    }

    /// Enables thread-safe recording of relative paths requested via [`Self::read`] that were not found.
    pub fn enable_miss_tracking(&mut self) {
        if self.miss_log.is_none() {
            self.miss_log = Some(Arc::new(Mutex::new(BTreeMap::new())));
        }
    }

    /// Snapshot of missed [`Self::read`] paths (`normalized_or_raw -> count`) since tracking was enabled.
    #[must_use]
    pub fn missed_paths(&self) -> BTreeMap<String, usize> {
        self.miss_log
            .as_ref()
            .and_then(|m| m.lock().ok())
            .map_or_else(BTreeMap::new, |g| g.clone())
    }

    /// Indexes a single `base` directory without an overlay.
    ///
    /// # Errors
    ///
    /// Returns an [`io::Error`] if `base` cannot be read as a directory.
    pub fn from_dir(base: &Path) -> io::Result<Self> {
        Self::from_dirs(base, None)
    }

    /// Returns the base root directory indexed by this VFS.
    #[must_use]
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Returns the optional overlay directory indexed on top of [`Self::base_dir`].
    #[must_use]
    pub fn overlay_dir(&self) -> Option<&Path> {
        self.overlay_dir.as_deref()
    }

    /// Resolves a legacy relative path (case-insensitive, `\` or `/`) to its real host [`Path`].
    #[must_use]
    pub fn resolve(&self, rel: &str) -> Option<&Path> {
        let key = normalize_rel_path(rel)?;
        self.entries.get(&key).map(PathBuf::as_path)
    }

    /// Reads the entire contents of `rel` into memory via case-insensitive path resolution.
    ///
    /// # Errors
    ///
    /// Returns [`io::ErrorKind::NotFound`] when `rel` is invalid or absent from the index, or
    /// forwards any underlying [`fs::read`] I/O error.
    pub fn read(&self, rel: &str) -> io::Result<Vec<u8>> {
        let Some(real_path) = self.resolve(rel) else {
            if let Some(m) = &self.miss_log
                && let Ok(mut g) = m.lock()
            {
                let key = normalize_rel_path(rel).unwrap_or_else(|| rel.trim_matches('\0').to_owned());
                *g.entry(key).or_insert(0) += 1;
            }
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("asset not found in AssetVfs: {rel}"),
            ));
        };
        fs::read(real_path)
    }

    /// Returns `true` when `rel` resolves to an indexed file.
    #[must_use]
    pub fn exists(&self, rel: &str) -> bool {
        self.resolve(rel).is_some()
    }

    /// Returns the number of unique normalized file paths indexed across base and overlay roots.
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.entries.len()
    }
}

/// Iteratively walks `root` in deterministic lexicographic order and inserts normalized file keys.
fn index_tree(root: &Path, out: &mut HashMap<String, PathBuf>) -> io::Result<()> {
    let root_meta = fs::metadata(root)?;
    if !root_meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("AssetVfs root is not a directory: {}", root.display()),
        ));
    }

    let mut stack: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir_path, rel_prefix, depth)) = stack.pop() {
        let mut children: Vec<(String, PathBuf)> = Vec::new();
        for entry_res in fs::read_dir(&dir_path)? {
            let entry = entry_res?;
            let name = entry.file_name().to_string_lossy().into_owned();
            children.push((name, entry.path()));
        }
        // Sort descending before pushing onto LIFO stack (or iterate ascending for files) so
        // deterministic ascending path order wins consistently across filesystems.
        children.sort_by(|a, b| a.0.cmp(&b.0));

        let mut subdirs: Vec<(PathBuf, String, usize)> = Vec::new();
        for (name, full_path) in children {
            let Ok(meta) = fs::metadata(&full_path) else {
                continue;
            };
            let rel_candidate = if rel_prefix.is_empty() {
                name
            } else {
                format!("{rel_prefix}/{name}")
            };
            if meta.is_dir() {
                if depth < MAX_VFS_WALK_DEPTH {
                    subdirs.push((full_path, rel_candidate, depth + 1));
                }
            } else if meta.is_file()
                && let Some(key) = normalize_rel_path(&rel_candidate)
            {
                out.insert(key, full_path);
            }
        }
        for sub in subdirs.into_iter().rev() {
            stack.push(sub);
        }
    }
    Ok(())
}
