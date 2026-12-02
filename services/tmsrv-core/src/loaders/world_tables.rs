//! World boot table loaders (`InitItem`, `serverlist`, `Regions.txt`, `BaseSummon`).
//!
//! Ported from `server/common/BaseLoaders.cpp:906-987,1188-1275` and
//! `server/tmsrv/entities/CNPCGene.cpp:292-316,680-962`.

use std::path::Path;

use dbsrv_core::protocol::account_types::Mob;

use crate::strings::EnglishTable;
use crate::tables::{MAX_INITITEM, MAX_NPCGENERATOR, MAX_SERVERGROUP, MAX_SERVERNUMBER, MAX_SUMMONLIST};

use super::{next_ws_token, parse_c_int_bytes, read_mob_file, trim_c_eol, xor_bytes_simd};

/// Serialized size of a single `STRUCT_INITITEM` wire record (`8` bytes).
pub const INITITEM_RECORD_BYTES: usize = 8;

/// Static world ground-item entry (`STRUCT_INITITEM`, `8` bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InitItemEntry {
    pub pos_x: i16,
    pub pos_y: i16,
    pub index: i16,
    pub rotate: i16,
}

/// Rectangular drop-listing zone (`MAPREGION` from `CNPCGene.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapRegion {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
    pub name: [u8; 128],
}

impl Default for MapRegion {
    fn default() -> Self {
        Self {
            min_x: 0,
            min_y: 0,
            max_x: 0,
            max_y: 0,
            name: [0; 128],
        }
    }
}

/// Ordered list of 40 summon template names loaded by `CNPCSummon::Initialize`.
pub const SUMMON_TEMPLATE_NAMES: [&str; 40] = [
    "Condor",
    "Javali",
    "Lobo",
    "Urso",
    "Tigre",
    "Gorila",
    "Dragao_Negro",
    "Succubus",
    "Porco",
    "Javali_",
    "Porco",
    "Javali",
    "Lobo",
    "Dragao_menor",
    "Urso",
    "Dente_de_Sabre",
    "Sem_Sela_N",
    "Fantasma_N",
    "Leve_N",
    "Equip_N",
    "Andaluz_N",
    "Sem_Sela_B",
    "Fantasma_B",
    "Leve_B",
    "Equip_B",
    "Andaluz_B",
    "Fenrir",
    "Dragao",
    "FenrirSombra",
    "Tigre_de_Fogo",
    "Dragao_Vermelho",
    "Unicornio",
    "Pegasus",
    "Unisus",
    "Grifo",
    "Hipogrifo",
    "Grifo_Sangrento",
    "Svadilfire",
    "Sleipnir",
    "Pantera_Negra",
];

/// Owned `CNPCSummon` template table (`[Mob; MAX_SUMMONLIST]`).
#[derive(Debug, Clone)]
pub struct SummonTable {
    mobs: Vec<Mob>,
}

impl Default for SummonTable {
    fn default() -> Self {
        Self::new()
    }
}

impl SummonTable {
    /// Creates an empty 50-slot summon template array.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mobs: vec![Mob::default(); MAX_SUMMONLIST],
        }
    }

    /// Loads summon templates from `base_summon_dir` (`CNPCSummon::Initialize`).
    #[must_use]
    pub fn load_from_dir(base_summon_dir: &Path, english: Option<&EnglishTable>) -> (Self, usize) {
        let mut tbl = Self::new();
        let mut loaded = 0usize;
        for (i, name) in SUMMON_TEMPLATE_NAMES.iter().enumerate() {
            if let Some(mob) = read_mob_file(base_summon_dir, name, english) {
                tbl.mobs[i] = mob;
                loaded += 1;
            }
        }
        (tbl, loaded)
    }

    /// Reads summon template `idx` (`0..MAX_SUMMONLIST`).
    #[must_use]
    pub fn get(&self, idx: usize) -> Option<&Mob> {
        self.mobs.get(idx)
    }
}

/// 64-byte Hangul additive cipher table from `BaseLoaders.cpp::BASE_InitializeServerList`.
pub const SERVERLIST_KEY: [u8; 64] = [
    0xA4, 0xA1, 0xA4, 0xA4, 0xA4, 0xA7, 0xA4, 0xA9, 0xA4, 0xB1, 0xA4, 0xB2, 0xA4, 0xB5, 0xA4, 0xB7, 0xA4, 0xB8, 0xA4,
    0xBA, 0xA4, 0xBB, 0xA4, 0xBC, 0xA4, 0xBD, 0xA4, 0xBE, 0xA4, 0xBF, 0xA4, 0xC1, 0xA4, 0xC3, 0xA4, 0xC5, 0xA4, 0xC7,
    0xA4, 0xCB, 0xA4, 0xCC, 0xA4, 0xD0, 0xA4, 0xD1, 0xA4, 0xD3, 0xA4, 0xBF, 0xA4, 0xC4, 0xA4, 0xD3, 0xA4, 0xC7, 0xA4,
    0xCC, 0xB0, 0xA1, 0xB3, 0xAA, 0xB4, 0xD9,
];

/// Server address directory (`MAX_SERVERGROUP x MAX_SERVERNUMBER x 64` bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerListTable {
    entries: [[[u8; 64]; MAX_SERVERNUMBER]; MAX_SERVERGROUP],
}

impl Default for ServerListTable {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerListTable {
    /// Creates an empty server list table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: [[[0u8; 64]; MAX_SERVERNUMBER]; MAX_SERVERGROUP],
        }
    }

    /// Parses `serverlist.txt` bytes safely fixing C++ `ServerNumber > MAX_SERVERNUMBER` OOB.
    #[must_use]
    pub fn from_txt_bytes(raw: &[u8]) -> Self {
        let mut table = Self::new();
        for raw_line in raw.split(|&b| b == b'\n') {
            let line = trim_c_eol(raw_line);
            let (t0, r0) = next_ws_token(line);
            let (t1, r1) = next_ws_token(r0);
            let (addr, _) = next_ws_token(r1);
            if t0.is_empty() || t1.is_empty() {
                break;
            }
            let group = parse_c_int_bytes(t0);
            let server = parse_c_int_bytes(t1);
            if group < 0 || group as usize >= MAX_SERVERGROUP || server < 0 || server as usize >= MAX_SERVERNUMBER {
                break;
            }
            let slot = &mut table.entries[group as usize][server as usize];
            slot.fill(0);
            let n = addr.len().min(63);
            slot[..n].copy_from_slice(&addr[..n]);
        }
        table
    }

    /// Looks up NUL-trimmed server address at `(group, server)`.
    #[must_use]
    pub fn get(&self, group: usize, server: usize) -> Option<&[u8]> {
        let slot = self.entries.get(group)?.get(server)?;
        let len = slot.iter().position(|&b| b == 0).unwrap_or(64);
        Some(&slot[..len])
    }

    /// Encodes a single 64-byte server address slot with the Hangul reverse key (`BaseLoaders.cpp:1251`).
    #[must_use]
    pub fn encode_slot(addr: &[u8]) -> [u8; 64] {
        let mut out = [0u8; 64];
        let n = addr.len().min(63);
        out[..n].copy_from_slice(&addr[..n]);
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = byte.wrapping_add(SERVERLIST_KEY[63 - i]);
        }
        out
    }

    /// Encodes the full table to `serverlist.bin` bytes.
    #[must_use]
    pub fn encode_bin(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(MAX_SERVERGROUP * MAX_SERVERNUMBER * 64);
        for grp in &self.entries {
            for srv in grp {
                out.extend_from_slice(&Self::encode_slot(srv));
            }
        }
        out
    }

    /// Decodes a `serverlist.bin` payload back into [`ServerListTable`].
    #[must_use]
    pub fn decode_bin(bin: &[u8]) -> Self {
        let mut table = Self::new();
        let mut chunks = bin.as_chunks::<64>().0.iter();
        for grp in &mut table.entries {
            for srv in grp {
                let Some(chunk) = chunks.next() else {
                    return table;
                };
                for (i, (dst, &b)) in srv.iter_mut().zip(chunk).enumerate() {
                    *dst = b.wrapping_sub(SERVERLIST_KEY[63 - i]);
                }
            }
        }
        table
    }
}

/// Parses `InitItem.csv` bytes, skipping non-numeric headers and bounding to [`MAX_INITITEM`].
///
/// ```rust
/// use tmsrv_core::loaders::world_tables::parse_init_item_csv;
/// let entries = parse_init_item_csv(b"ItemIndex,PosX,PosY,Rotation\n471,217,215,1\n");
/// assert_eq!(entries.len(), 1);
/// assert_eq!(entries[0].index, 471);
/// ```
#[must_use]
pub fn parse_init_item_csv(raw: &[u8]) -> Vec<InitItemEntry> {
    let mut out = Vec::new();
    for raw_line in raw.split(|&b| b == b'\n') {
        if out.len() >= MAX_INITITEM {
            break;
        }
        let line = trim_c_eol(raw_line);
        let mut norm = [0u8; 256];
        let n = line.len().min(norm.len());
        for (dst, &b) in norm[..n].iter_mut().zip(&line[..n]) {
            *dst = if b == b',' { b' ' } else { b };
        }
        let (t0, r0) = next_ws_token(&norm[..n]);
        if !t0
            .first()
            .is_some_and(|b| b.is_ascii_digit() || *b == b'-' || *b == b'+')
        {
            continue;
        }
        let idx = parse_c_int_bytes(t0);
        if idx == -1 {
            continue;
        }
        let (t1, r1) = next_ws_token(r0);
        let (t2, r2) = next_ws_token(r1);
        let (t3, _) = next_ws_token(r2);
        out.push(InitItemEntry {
            pos_x: parse_c_int_bytes(t1) as i16,
            pos_y: parse_c_int_bytes(t2) as i16,
            index: idx as i16,
            rotate: parse_c_int_bytes(t3) as i16,
        });
    }
    out
}

/// Encodes `InitItem` entries into `0xFF`-XOR'd `InitItem.bin` payload (`256 * 8` bytes).
#[must_use]
pub fn encode_init_item_bin(entries: &[InitItemEntry]) -> Vec<u8> {
    let mut buf = vec![0u8; MAX_INITITEM * INITITEM_RECORD_BYTES];
    for (entry, out) in entries
        .iter()
        .take(MAX_INITITEM)
        .zip(buf.as_chunks_mut::<INITITEM_RECORD_BYTES>().0.iter_mut())
    {
        out[0..2].copy_from_slice(&entry.pos_x.to_le_bytes());
        out[2..4].copy_from_slice(&entry.pos_y.to_le_bytes());
        out[4..6].copy_from_slice(&entry.index.to_le_bytes());
        out[6..8].copy_from_slice(&entry.rotate.to_le_bytes());
    }
    xor_bytes_simd(&mut buf, 0xFF);
    buf
}

/// Decodes a `0xFF`-XOR'd `InitItem.bin` payload back into entries.
#[must_use]
pub fn decode_init_item_bin(enc: &[u8]) -> Vec<InitItemEntry> {
    let mut plain = enc[..enc.len().min(MAX_INITITEM * INITITEM_RECORD_BYTES)].to_vec();
    xor_bytes_simd(&mut plain, 0xFF);
    plain
        .as_chunks::<INITITEM_RECORD_BYTES>()
        .0
        .iter()
        .filter_map(|c| {
            let entry = InitItemEntry {
                pos_x: i16::from_le_bytes([c[0], c[1]]),
                pos_y: i16::from_le_bytes([c[2], c[3]]),
                index: i16::from_le_bytes([c[4], c[5]]),
                rotate: i16::from_le_bytes([c[6], c[7]]),
            };
            (entry.index != 0).then_some(entry)
        })
        .collect()
}

/// Parses `Regions.txt` (`minX, minY, maxX, maxY = RegionName`) safely (`CNPCGenerator::ReadRegion`).
#[must_use]
pub fn parse_regions_bytes(raw: &[u8]) -> Vec<MapRegion> {
    let mut regions = Vec::new();
    for raw_line in raw.split(|&b| b == b'\n') {
        if regions.len() >= MAX_NPCGENERATOR {
            break;
        }
        let line = trim_c_eol(raw_line);
        if line.is_empty() {
            continue;
        }
        let Some(eq_pos) = line.iter().position(|&b| b == b'=') else {
            continue;
        };
        let mut nums = [0i32; 4];
        let src = &line[..eq_pos];
        let mut norm = [0u8; 128];
        let n = src.len().min(norm.len());
        for (dst, &b) in norm[..n].iter_mut().zip(&src[..n]) {
            *dst = if b == b',' { b' ' } else { b };
        }
        let mut rest = &norm[..n];
        for slot in &mut nums {
            let (tok, nxt) = next_ws_token(rest);
            *slot = parse_c_int_bytes(tok);
            rest = nxt;
        }
        let (name_tok, _) = next_ws_token(&line[eq_pos + 1..]);
        let mut reg = MapRegion {
            min_x: nums[0],
            min_y: nums[1],
            max_x: nums[2],
            max_y: nums[3],
            name: [0; 128],
        };
        let copy_len = name_tok.len().min(127);
        reg.name[..copy_len].copy_from_slice(&name_tok[..copy_len]);
        regions.push(reg);
    }
    regions
}
