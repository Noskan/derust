//! Startup table and configuration bootstrap (`ClientBootstrapData`) over [`AssetVfs`].
//!
//! Loads `Config.bin`, `sn.bin`, `serverlist.bin`, `UI/strdef.bin` (or `Lang/PT/strdef.bin`),
//! `ItemList.bin`, `SkillData.bin`, and `Mixlist.bin` via [`tmclient_common`] with safe fallbacks.

use tmclient_common::{
    app_config::{
        AppConfig, SnTable, bgm_volume_db, decode_app_config, encode_app_config, parse_sn_bin, sound_volume_db,
    },
    basedef_loaders::{
        MESSAGE_TABLE_BYTES, MIXLIST_NEED_SECTION_BYTES, MIXLIST_RESULT_SECTION_BYTES, apply_initial_item_reprice_raw,
        apply_item_name_stream_raw, apply_item_price_stream_raw, decode_item_list_raw, decode_message_bin_raw,
        decode_mix_list_raw,
    },
    codecs::{
        ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES, decode_item_list_entry, decode_server_list_in_place,
        decode_skill_bin_bytes, decode_spell_entry, xor_5a_in_place,
    },
    item_soa::ItemTableSoA,
    types::{
        ItemListEntry, MAX_ITEMLIST, MAX_SERVERGROUP, MAX_SERVERNUMBER, MAX_SPELL_LIST, MAX_STRING, MAX_STRING_LENGTH,
        SpellEntry,
    },
};

use crate::vfs::AssetVfs;

/// Byte length of one `serverlist.bin` string cell (`64` bytes).
pub const SERVER_CELL_BYTES: usize = 64;
/// Total byte length of `serverlist.bin` (`10 * 11 * 64 = 7,040` bytes).
pub const SERVER_LIST_BYTES: usize = MAX_SERVERGROUP * MAX_SERVERNUMBER * SERVER_CELL_BYTES;

const GLOBAL_ITEM_BYTES: usize = 172;
const GLOBAL_ITEMLIST_BYTES: usize = 14_500 * GLOBAL_ITEM_BYTES;
const GLOBAL_EXTRAITEM_BYTES: usize = GLOBAL_ITEM_BYTES + 2;
const GLOBAL_SPELL_BYTES: usize = 104;
const GLOBAL_SKILLDATA_BYTES: usize = MAX_SPELL_LIST * GLOBAL_SPELL_BYTES;
#[rustfmt::skip]
const STRDEF_PATHS: [&str; 4] = ["UI/strdef.bin", "strdef.bin", "Lang/PT/strdef.bin", "Lang/EN/strdef.bin"];
const ITEMNAME_PATHS: [&str; 3] = ["Itemname.bin", "Lang/PT/Itemname.bin", "Lang/EN/Itemname.bin"];

const CP1252_80_9F: [char; 32] = [
    '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}',
    '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}',
    '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}',
    '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
];

/// Converts a NUL-terminated Windows-1252 byte slice into a UTF-8 [`String`].
#[must_use]
pub fn cp1252_to_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end]
        .iter()
        .map(|&b| match b {
            0x00..=0x7F | 0xA0..=0xFF => char::from(b),
            0x80..=0x9F => CP1252_80_9F[usize::from(b - 0x80)],
        })
        .collect()
}

/// Decoded `10 x 11 x 64` `serverlist.bin` matrix (`col 0` = HTTP status URL, `col 1..=10` = IPs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerListTable {
    /// Raw NUL-terminated 64-byte cells indexed by `[group][column]`.
    pub entries: [[[u8; SERVER_CELL_BYTES]; MAX_SERVERNUMBER]; MAX_SERVERGROUP],
}

impl Default for ServerListTable {
    fn default() -> Self {
        Self {
            entries: [[[0_u8; SERVER_CELL_BYTES]; MAX_SERVERNUMBER]; MAX_SERVERGROUP],
        }
    }
}

impl ServerListTable {
    /// Returns the `serv00.htm` HTTP status URL configured for `group` (`0..10`), if non-empty.
    #[must_use]
    pub fn status_url(&self, group: usize) -> Option<&str> {
        self.cell_str(group, 0)
    }

    /// Returns the server IP string for `group` (`0..10`) and 1-based `channel` (`1..=10`).
    #[must_use]
    pub fn channel_ip(&self, group: usize, channel_1based: usize) -> Option<&str> {
        if !(1..MAX_SERVERNUMBER).contains(&channel_1based) {
            return None;
        }
        self.cell_str(group, channel_1based)
    }

    fn cell_str(&self, group: usize, col: usize) -> Option<&str> {
        let cell = self.entries.get(group)?.get(col)?;
        let end = cell.iter().position(|&b| b == 0).unwrap_or(cell.len());
        (end > 0).then(|| core::str::from_utf8(&cell[..end]).ok()).flatten()
    }
}

/// Decoded `2,000 x 128`-byte localized message table (`strdef.bin` / `g_pMessageStringTable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrDefTable {
    entries: Vec<[u8; MAX_STRING_LENGTH]>,
}

impl Default for StrDefTable {
    fn default() -> Self {
        Self {
            entries: vec![[0_u8; MAX_STRING_LENGTH]; MAX_STRING],
        }
    }
}

impl StrDefTable {
    /// Returns the NUL-trimmed CP1252 byte slice for message `idx` (`0..2000`).
    #[must_use]
    pub fn get_bytes(&self, idx: usize) -> &[u8] {
        let Some(slot) = self.entries.get(idx) else {
            return &[];
        };
        &slot[..slot.iter().position(|&b| b == 0).unwrap_or(slot.len())]
    }

    /// Returns message `idx` (`0..2000`) decoded from Windows-1252 into UTF-8.
    #[must_use]
    pub fn get_string(&self, idx: usize) -> String {
        cp1252_to_string(self.get_bytes(idx))
    }

    /// Counts non-empty message slots in the table.
    #[must_use]
    pub fn non_empty_count(&self) -> usize {
        self.entries.iter().filter(|slot| slot[0] != 0).count()
    }
}

/// Decodes `serverlist.bin` (`7,040` bytes) via [`decode_server_list_in_place`].
#[must_use]
pub fn decode_server_list(bytes: &[u8]) -> Option<ServerListTable> {
    let mut buf = bytes.get(..SERVER_LIST_BYTES)?.to_vec();
    if !decode_server_list_in_place(&mut buf) {
        return None;
    }
    let mut table = ServerListTable::default();
    for (dst, src) in table
        .entries
        .as_flattened_mut()
        .iter_mut()
        .zip(buf.as_chunks::<SERVER_CELL_BYTES>().0)
    {
        *dst = *src;
        dst[SERVER_CELL_BYTES - 1] = 0;
    }
    Some(table)
}

/// Decodes checksummed XOR `UI/strdef.bin` (`256,004` B) or plain `Lang/*/strdef.bin` (`256,000` B).
#[must_use]
pub fn decode_strdef(bytes: &[u8]) -> Option<StrDefTable> {
    let mut flat = vec![0_u8; MESSAGE_TABLE_BYTES];
    if bytes.len() >= MESSAGE_TABLE_BYTES + 4 {
        if !decode_message_bin_raw(bytes, &mut flat) {
            return None;
        }
    } else if bytes.len() == MESSAGE_TABLE_BYTES {
        flat.copy_from_slice(bytes);
    } else {
        return None;
    }
    let mut entries = Vec::with_capacity(MAX_STRING);
    for c in flat.as_chunks::<MAX_STRING_LENGTH>().0 {
        let mut slot = *c;
        slot[MAX_STRING_LENGTH - 1] = 0;
        entries.push(slot);
    }
    Some(StrDefTable { entries })
}

fn pack_global_item_to_7662(src172: &[u8; GLOBAL_ITEM_BYTES], dst140: &mut [u8; ITEMLIST_ENTRY_BYTES]) {
    dst140[..132].copy_from_slice(&src172[..132]);
    for eff in dst140[80..128].as_chunks_mut::<4>().0 {
        if i16::from_le_bytes([eff[0], eff[1]]) == 255 && i16::from_le_bytes([eff[2], eff[3]]) == 0 {
            eff.fill(0);
        }
    }
    dst140[132..134].copy_from_slice(&src172[132..134]);
    dst140[134..136].copy_from_slice(&src172[136..138]);
    dst140[136..140].copy_from_slice(&src172[140..144]);
}

/// Decodes `ItemList.bin` (7662 `6500x140` or Global `14500x172`) plus optional overlays.
#[must_use]
pub fn decode_item_list(
    item_bytes: &[u8],
    extra_bytes: Option<&[u8]>,
    price_bytes: Option<&[u8]>,
    name_bytes: Option<&[u8]>,
) -> Option<Vec<ItemListEntry>> {
    let mut raw = vec![0_u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    if matches!(item_bytes.len(), GLOBAL_ITEMLIST_BYTES | 2_494_004) {
        let mut dec = item_bytes[..(MAX_ITEMLIST * GLOBAL_ITEM_BYTES)].to_vec();
        xor_5a_in_place(&mut dec);
        let dsts = raw.as_chunks_mut::<ITEMLIST_ENTRY_BYTES>().0;
        for (src, dst) in dec.as_chunks::<GLOBAL_ITEM_BYTES>().0.iter().zip(dsts.iter_mut()) {
            pack_global_item_to_7662(src, dst);
        }
        if let Some(extra) = extra_bytes
            && !extra.is_empty()
            && extra.len().is_multiple_of(GLOBAL_EXTRAITEM_BYTES)
        {
            let dsts = raw.as_chunks_mut::<ITEMLIST_ENTRY_BYTES>().0;
            for rec in extra.as_chunks::<GLOBAL_EXTRAITEM_BYTES>().0 {
                let idx = i16::from_le_bytes([rec[0], rec[1]]);
                if idx > 0
                    && let Some(dst) = dsts.get_mut(idx as usize)
                    && let Ok(src172) = rec[2..].try_into()
                {
                    pack_global_item_to_7662(src172, dst);
                }
            }
        }
    } else if !decode_item_list_raw(item_bytes, extra_bytes, &mut raw) {
        return None;
    }

    apply_initial_item_reprice_raw(&mut raw);
    if let Some(prices) = price_bytes {
        let _ = apply_item_price_stream_raw(prices, &mut raw);
    }
    if let Some(names) = name_bytes {
        let _ = apply_item_name_stream_raw(names, &mut raw);
    }
    let chunks = raw.as_chunks::<ITEMLIST_ENTRY_BYTES>().0;
    Some(chunks.iter().map(decode_item_list_entry).collect())
}

/// Decodes `SkillData.bin` (`248x96` 7662 layout or `248x104` raw WYD Global layout).
#[must_use]
pub fn decode_skill_data(bytes: &[u8]) -> Option<Vec<SpellEntry>> {
    if matches!(bytes.len(), GLOBAL_SKILLDATA_BYTES | 25_796) {
        let mut dec = bytes[..GLOBAL_SKILLDATA_BYTES].to_vec();
        xor_5a_in_place(&mut dec);
        dec.as_chunks::<GLOBAL_SPELL_BYTES>()
            .0
            .iter()
            .map(|rec| rec[..SPELL_ENTRY_BYTES].try_into().ok().map(decode_spell_entry))
            .collect()
    } else {
        decode_skill_bin_bytes(bytes)
    }
}

/// Complete client startup configuration and static game tables loaded through [`AssetVfs`].
#[derive(Clone)]
pub struct ClientBootstrapData {
    /// Startup resolution (`1..=11`), windowed mode, and audio settings from `Config.bin`.
    pub config: AppConfig,
    /// Server-group names and counts from `sn.bin`.
    pub sn_table: SnTable,
    /// Decoded `10 x 11 x 64` server URLs and channel IPs from `serverlist.bin`.
    pub server_list: ServerListTable,
    /// Decoded `2,000`-entry localized message string table (`strdef.bin`).
    pub strdef: StrDefTable,
    /// AoS static item definitions (`6,500` entries).
    pub items: Vec<ItemListEntry>,
    /// Precomputed Struct-of-Arrays item ability view (`6,500` entries).
    pub item_soa: ItemTableSoA,
    /// Static spell/skill definitions (`248` entries).
    pub spells: Vec<SpellEntry>,
    /// Raw `Mixlist.bin` 200-recipe result section (`532,800` bytes).
    pub mix_results_raw: Vec<u8>,
    /// Raw `Mixlist.bin` 200-grid ingredient section (`12,800` bytes).
    pub mix_needs_raw: Vec<u8>,
    /// True if `Config.bin` was present (`>= 30` B).
    pub has_config_bin: bool,
    /// True if `sn.bin` was present.
    pub has_sn_bin: bool,
    /// True if `serverlist.bin` decoded cleanly.
    pub has_server_list: bool,
    /// True if `strdef.bin` decoded cleanly.
    pub has_strdef: bool,
    /// True if `ItemList.bin` decoded cleanly.
    pub has_item_list: bool,
    /// True if `SkillData.bin` decoded cleanly.
    pub has_skill_data: bool,
    /// True if `Mixlist.bin` decoded cleanly (`545,600` B).
    pub has_mix_list: bool,
}

impl ClientBootstrapData {
    /// Loads all available startup tables from `vfs`, substituting safe defaults for absent files.
    #[must_use]
    pub fn load(vfs: &AssetVfs) -> Self {
        let first_of = |paths: &[&str]| paths.iter().find_map(|p| vfs.read(p).ok());
        let cfg = vfs.read("Config.bin").ok();
        let sn = vfs.read("sn.bin").ok();
        let srv = vfs.read("serverlist.bin").ok().as_deref().and_then(decode_server_list);
        let strdef = first_of(&STRDEF_PATHS).as_deref().and_then(decode_strdef);
        let names = first_of(&ITEMNAME_PATHS);
        let extra = vfs.read("ExtraItem.bin").ok();
        let prices = vfs.read("ItemPrice.bin").ok();
        let items_opt = vfs
            .read("ItemList.bin")
            .ok()
            .and_then(|b| decode_item_list(&b, extra.as_deref(), prices.as_deref(), names.as_deref()));
        let has_item_list = items_opt.is_some();
        let items = items_opt.unwrap_or_else(|| vec![ItemListEntry::default(); MAX_ITEMLIST]);
        let item_soa = ItemTableSoA::from_aos(&items);
        let spells = vfs.read("SkillData.bin").ok().as_deref().and_then(decode_skill_data);
        let mut mix_results_raw = vec![0_u8; MIXLIST_RESULT_SECTION_BYTES];
        let mut mix_needs_raw = vec![0_u8; MIXLIST_NEED_SECTION_BYTES];
        let has_mix_list = vfs
            .read("Mixlist.bin")
            .ok()
            .is_some_and(|b| decode_mix_list_raw(&b, &mut mix_results_raw, &mut mix_needs_raw));

        Self {
            has_config_bin: cfg.as_ref().is_some_and(|b| b.len() >= 30),
            config: decode_app_config(cfg.as_deref().unwrap_or(&[]), 0),
            has_sn_bin: sn.is_some(),
            sn_table: parse_sn_bin(sn.as_deref().unwrap_or(&[])),
            has_server_list: srv.is_some(),
            server_list: srv.unwrap_or_default(),
            has_strdef: strdef.is_some(),
            strdef: strdef.unwrap_or_default(),
            items,
            item_soa,
            has_skill_data: spells.is_some(),
            spells: spells.unwrap_or_else(|| vec![SpellEntry::default(); MAX_SPELL_LIST]),
            mix_results_raw,
            mix_needs_raw,
            has_item_list,
            has_mix_list,
        }
    }

    /// Returns `true` when `Config.bin` selected windowed mode (`fullscreen == 0`).
    #[must_use]
    pub const fn is_windowed(&self) -> bool {
        self.config.fullscreen == 0
    }

    /// Returns `(sfx_centibels, bgm_centibels)` computed from `Config.bin` audio levels.
    #[must_use]
    pub fn audio_volumes_centibels(&self) -> (i32, i32) {
        let sfx = sound_volume_db(self.config.sound_level);
        (sfx, bgm_volume_db(self.config.music_level))
    }
}

/// Persists `Config.bin` (`30` bytes) to `dir/Config.bin` (`D1-13`).
pub fn save_app_config(dir: &std::path::Path, cfg: &AppConfig) -> std::io::Result<()> {
    let mut raw = cfg.raw_config;
    raw[0] = cfg.res_index.clamp(1, 11) as i16;
    raw[2] = cfg.sound_level.clamp(0, 100) as i16;
    raw[3] = cfg.music_level.clamp(0, 100) as i16;
    raw[5] = cfg.bright.clamp(0, 100) as i16;
    raw[8] = i16::from(cfg.fullscreen == 0);
    raw[10] = i16::from(cfg.camera_rot != 0);
    let bytes = encode_app_config(cfg.version, &raw);
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("Config.bin"), bytes)
}

/// Persists `QolLootFilter.cfg` to `dir/QolLootFilter.cfg` (`D5-11`).
pub fn save_qol_loot_cfg(dir: &std::path::Path, content: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("QolLootFilter.cfg"), content.as_bytes())
}

/// Returns the current UTC `(day_of_month 1..=31, weekday 0=Sun..=6=Sat)` from [`std::time::SystemTime`] (`D1-10`).
#[must_use]
pub fn current_calendar_day_and_weekday() -> (u16, i32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_i64, |d| d.as_secs() as i64);
    let days = secs.div_euclid(86_400);
    let weekday = ((days + 4).rem_euclid(7)) as i32;
    // Howard Hinnant civil-from-days conversion (pure arithmetic, zero external crates).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1).clamp(1, 31) as u16;
    (day, weekday)
}

/// Returns real system wall-clock entropy (`u64`) for keypad shuffle and PRNG seeding (`D1-10`, `D1-11`).
#[must_use]
pub fn system_entropy_u64() -> u64 {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut x = d.as_secs().wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(d.subsec_nanos());
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Generates 10 mixed `u32` entropy words for [`tmclient_scene::select_char_fsm::VirtualKeypadState::reset_with_entropy`].
#[must_use]
pub fn system_entropy_words_10(salt: u64) -> [u32; 10] {
    let mut st = system_entropy_u64() ^ salt.wrapping_mul(0x517C_C1B7_2722_0A95);
    core::array::from_fn(|_| {
        st = st.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (st >> 32) as u32
    })
}
