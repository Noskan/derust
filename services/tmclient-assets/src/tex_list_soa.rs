//! Struct-of-Arrays (SoA) texture list table and `O(1)` extension-agnostic stem index.
//!
//! Replaces `ReadTextureListFile`, `GetUITextureIndex`, `GetEffectTextureIndex`,
//! `GetModelTextureIndex`, and `ReleaseNotUsingTexture` from `TextureManager.cpp`.
//!
//! ## Latent Bugs Eliminated
//! - **In-place caller string mutation & negative `[-3]` OOB read** (`TextureManager.cpp:634,840,1096`):
//!   legacy code overwrote `szTextureName[len - 3]` using `sprintf` with `szFileName[len2 - 3]`
//!   as the format string, reading `szFileName[-3]` on empty entries.
//! - **`O(N)` linear scan per lookup**: replaced by a flat open-addressed FNV-1a stem table.

/// Byte length of each WYD Global binary texture list record (`UITextureListN.bin`, etc.).
pub const TEXTURE_LIST_RECORD_SIZE: usize = 528;
/// Maximum file name length stored in `stTextureListInfo::szFileName` (`255 - 1`).
pub const MAX_TEXTURE_FILENAME_LEN: usize = 254;
/// Byte offset of `cAlpha` inside a 528-byte WYD Global texture record.
pub const TEXTURE_RECORD_ALPHA_OFFSET: usize = 510;
/// Default alpha tag (`'N'` = `78`) assigned to unpopulated slots.
pub const DEFAULT_ALPHA_TAG: u8 = b'N';

/// Scalar Array-of-Structs texture metadata record used by the Stage 2 `safe_rust` baseline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScalarTextureEntry {
    /// Relative texture path (e.g., `mesh\ch010101.wys`).
    pub file_name: String,
    /// Alpha blending classification byte (`'A'`, `'a'`, `'C'`, `'N'`).
    pub alpha: u8,
    /// Last render timestamp in milliseconds.
    pub last_used_ms: u32,
    /// Retention TTL window in milliseconds.
    pub show_time_ms: u32,
    /// Whether the texture slot currently holds a resident GPU texture.
    pub loaded: bool,
}

impl Default for ScalarTextureEntry {
    fn default() -> Self {
        Self {
            file_name: String::new(),
            alpha: DEFAULT_ALPHA_TAG,
            last_used_ms: 0,
            show_time_ms: 0,
            loaded: false,
        }
    }
}

#[inline]
const fn ascii_lower_sep(b: u8) -> u8 {
    if b == b'/' {
        b'\\'
    } else if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Computes the normalized stem slice length (stripping a trailing `.xxx` 3-char extension)
/// and its 64-bit FNV-1a hash without allocating or mutating `raw`.
#[inline]
pub fn normalized_stem_len_and_hash(raw: &[u8]) -> Option<(usize, u64)> {
    if raw.len() < 4 {
        return None;
    }
    let stem_len = if raw[raw.len() - 4] == b'.' {
        raw.len() - 4
    } else {
        raw.len()
    };
    if stem_len == 0 {
        return None;
    }
    let mut h = 14695981039346656037_u64;
    for &b in &raw[..stem_len] {
        h ^= u64::from(ascii_lower_sep(b));
        h = h.wrapping_mul(1099511628211_u64);
    }
    Some((stem_len, h))
}

#[inline]
fn stems_eq_normalized(a: &[u8], a_stem_len: usize, b: &[u8], b_stem_len: usize) -> bool {
    if a_stem_len != b_stem_len {
        return false;
    }
    a[..a_stem_len]
        .iter()
        .zip(&b[..b_stem_len])
        .all(|(&x, &y)| ascii_lower_sep(x) == ascii_lower_sep(y))
}

/// Parses up to `max_entries` 528-byte texture records into a scalar `Vec<ScalarTextureEntry>`.
pub fn parse_texture_list_scalar(buf: &[u8], max_entries: usize) -> Vec<ScalarTextureEntry> {
    let mut out = vec![ScalarTextureEntry::default(); max_entries];
    let count = max_entries.min(buf.len() / TEXTURE_LIST_RECORD_SIZE);
    for (slot, rec) in out
        .iter_mut()
        .zip(buf.as_chunks::<TEXTURE_LIST_RECORD_SIZE>().0)
        .take(count)
    {
        let cap = MAX_TEXTURE_FILENAME_LEN.min(TEXTURE_RECORD_ALPHA_OFFSET - 1);
        let nlen = rec[..cap].iter().position(|&b| b == 0).unwrap_or(cap);
        slot.file_name = String::from_utf8_lossy(&rec[..nlen]).into_owned();
        slot.alpha = rec[TEXTURE_RECORD_ALPHA_OFFSET];
    }
    out
}

/// Scalar `O(N)` extension-agnostic texture index search (without mutating `query`).
pub fn find_texture_index_scalar(list: &[ScalarTextureEntry], query: &str) -> Option<usize> {
    let q_bytes = query.as_bytes();
    let (q_len, _) = normalized_stem_len_and_hash(q_bytes)?;
    for (idx, entry) in list.iter().enumerate() {
        let e_bytes = entry.file_name.as_bytes();
        if let Some((e_len, _)) = normalized_stem_len_and_hash(e_bytes)
            && stems_eq_normalized(e_bytes, e_len, q_bytes, q_len)
        {
            return Some(idx);
        }
    }
    None
}

/// Cache-friendly Struct-of-Arrays texture metadata bank with `O(1)` FNV-1a stem lookup.
///
/// # Examples
///
/// ```
/// use tmclient_assets::tex_list_soa::{TEXTURE_LIST_RECORD_SIZE, TextureTableSoA};
///
/// let mut raw = vec![0_u8; TEXTURE_LIST_RECORD_SIZE * 2];
/// raw[..18].copy_from_slice(b"mesh\\BL010101.wys\0");
/// raw[510] = b'A';
/// raw[TEXTURE_LIST_RECORD_SIZE..TEXTURE_LIST_RECORD_SIZE + 18]
///     .copy_from_slice(b"mesh\\Bownew1.wyt\0\0");
/// raw[TEXTURE_LIST_RECORD_SIZE + 510] = b'C';
///
/// let table = TextureTableSoA::from_global_bytes(&raw, 4);
/// assert_eq!(table.find_by_stem("MESH/bl010101.wyt"), Some(0));
/// assert_eq!(table.find_by_stem("mesh\\bownew1.wys"), Some(1));
/// assert_eq!(table.alpha_at(1), Some(b'C'));
/// ```
#[derive(Debug, Clone)]
pub struct TextureTableSoA {
    /// Flat byte arena storing all file names back-to-back.
    name_arena: Vec<u8>,
    /// Start byte offset in `name_arena` for each slot.
    name_offsets: Vec<u32>,
    /// Byte length of each slot's file name (`0` if empty).
    pub(crate) name_lens: Vec<u16>,
    /// Normalized stem length for each slot (`0` if `< 4` bytes).
    stem_lens: Vec<u16>,
    /// Alpha flag byte (`'A'`, `'a'`, `'C'`, `'N'`) per slot.
    pub alphas: Vec<u8>,
    /// Last-used timestamp (ms) per slot for cache eviction sweeps.
    pub last_used_ms: Vec<u32>,
    /// Retention duration (ms) per slot.
    pub show_time_ms: Vec<u32>,
    /// Residency bit (`0` = unloaded, `1` = resident) per slot.
    pub loaded: Vec<u8>,
    /// Open-addressed hash buckets storing `u32::MAX` for empty or slot index `0..N`.
    buckets: Vec<u32>,
    /// Precomputed hashes per slot.
    slot_hashes: Vec<u64>,
}

impl TextureTableSoA {
    /// Decodes up to `max_entries` 528-byte WYD Global records into a pre-indexed SoA table.
    pub fn from_global_bytes(buf: &[u8], max_entries: usize) -> Self {
        let bucket_cap = (max_entries.saturating_mul(2).max(8)).next_power_of_two();
        let mask = bucket_cap - 1;
        let mut table = Self {
            name_arena: Vec::with_capacity(max_entries * 24),
            name_offsets: vec![0; max_entries],
            name_lens: vec![0; max_entries],
            stem_lens: vec![0; max_entries],
            alphas: vec![DEFAULT_ALPHA_TAG; max_entries],
            last_used_ms: vec![0; max_entries],
            show_time_ms: vec![0; max_entries],
            loaded: vec![0; max_entries],
            buckets: vec![u32::MAX; bucket_cap],
            slot_hashes: vec![0; max_entries],
        };

        let count = max_entries.min(buf.len() / TEXTURE_LIST_RECORD_SIZE);
        for (idx, rec) in buf
            .as_chunks::<TEXTURE_LIST_RECORD_SIZE>()
            .0
            .iter()
            .take(count)
            .enumerate()
        {
            let cap = MAX_TEXTURE_FILENAME_LEN.min(TEXTURE_RECORD_ALPHA_OFFSET - 1);
            let nlen = rec[..cap].iter().position(|&b| b == 0).unwrap_or(cap);
            let start = table.name_arena.len();
            table.name_arena.extend_from_slice(&rec[..nlen]);
            table.name_offsets[idx] = start as u32;
            table.name_lens[idx] = nlen as u16;
            table.alphas[idx] = rec[TEXTURE_RECORD_ALPHA_OFFSET];

            if let Some((slen, hash)) = normalized_stem_len_and_hash(&rec[..nlen]) {
                table.stem_lens[idx] = slen as u16;
                table.slot_hashes[idx] = hash;
                // Keep first occurrence to match legacy 0..N linear scan tie-breaking.
                let mut probe = (hash as usize) & mask;
                loop {
                    let cur = table.buckets[probe];
                    if cur == u32::MAX {
                        table.buckets[probe] = idx as u32;
                        break;
                    }
                    let existing = cur as usize;
                    if table.slot_hashes[existing] == hash
                        && stems_eq_normalized(
                            table.name_bytes(existing),
                            usize::from(table.stem_lens[existing]),
                            &rec[..nlen],
                            slen,
                        )
                    {
                        break;
                    }
                    probe = (probe + 1) & mask;
                }
            }
        }
        table
    }

    /// Number of logical texture slots in this table.
    #[inline]
    pub fn len(&self) -> usize {
        self.alphas.len()
    }

    /// Returns `true` if the table has zero slots.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.alphas.is_empty()
    }

    /// Raw file name bytes for `index` (empty slice if out of bounds or unpopulated).
    #[inline]
    pub fn name_bytes(&self, index: usize) -> &[u8] {
        if index >= self.name_offsets.len() {
            return &[];
        }
        let start = self.name_offsets[index] as usize;
        let end = start + usize::from(self.name_lens[index]);
        &self.name_arena[start..end]
    }

    /// Alpha tag byte at `index`.
    #[inline]
    pub fn alpha_at(&self, index: usize) -> Option<u8> {
        self.alphas.get(index).copied()
    }

    /// Zero-allocation `O(1)` extension-agnostic stem lookup. Never mutates `query`.
    #[inline]
    pub fn find_by_stem(&self, query: &str) -> Option<usize> {
        self.find_by_stem_bytes(query.as_bytes())
    }

    /// Byte-slice variant of [`Self::find_by_stem`] for FFI and binary `.msa` stem queries.
    #[inline]
    pub fn find_by_stem_bytes(&self, q_bytes: &[u8]) -> Option<usize> {
        let (q_len, hash) = normalized_stem_len_and_hash(q_bytes)?;
        let mask = self.buckets.len() - 1;
        let mut probe = (hash as usize) & mask;
        loop {
            let slot = self.buckets[probe];
            if slot == u32::MAX {
                return None;
            }
            let idx = slot as usize;
            if self.slot_hashes[idx] == hash
                && stems_eq_normalized(self.name_bytes(idx), usize::from(self.stem_lens[idx]), q_bytes, q_len)
            {
                return Some(idx);
            }
            probe = (probe + 1) & mask;
        }
    }

    /// Sweeps all resident slots in tight contiguous SoA lanes and unloads entries whose
    /// `now_ms.wrapping_sub(last_used_ms) > show_time_ms`, returning the evicted count.
    pub fn evict_expired_soa(&mut self, now_ms: u32) -> u32 {
        let mut evicted = 0_u32;
        for ((loaded, &last_used), &ttl) in self.loaded.iter_mut().zip(&self.last_used_ms).zip(&self.show_time_ms) {
            if *loaded != 0 && now_ms.wrapping_sub(last_used) > ttl {
                *loaded = 0;
                evicted += 1;
            }
        }
        evicted
    }
}
