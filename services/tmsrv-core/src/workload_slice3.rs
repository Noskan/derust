//! Deterministic Slice 3 benchmark & differential parity harness (`--slice3`, `--soa`).

use std::fs;
use std::io;
use std::ops::Range;
use std::path::Path;

use crate::loaders::binary::{ITEMLIST_RECORD_BYTES, encode_item_list_bin};
use crate::loaders::guild_names::{GuildNameTable, get_first_key, get_kor_first};
use crate::loaders::language::{LANG_ENTRY_LEN, LanguageTable};
use crate::loaders::npc_gen::{NpcGenEntry, parse_npc_line_scalar, parse_npc_line_soa};
use crate::loaders::settings::SancRateConfig;
use crate::loaders::world_tables::{ServerListTable, parse_init_item_csv};
use crate::loaders::{
    get_sum_simd, get_sum2_simd, next_ws_token, parse_c_int_bytes, trim_c_eol, xor_bytes_scalar, xor_bytes_simd,
};
use crate::strings::{get_sum, get_sum2};
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::{MAX_ITEMLIST, MAX_STRING};
use crate::world::attribute_io::{apply_attribute_scalar, apply_attribute_soa, attribute_map_from_bytes};
use crate::world::terrain::{AttributeMap, HeightMap};

const KKEYS: [&[u8]; 6] = [b"Alpha", b"zeta", b"123", b"\xB0\xA1", b"\xC8\xAB", b"_sym"];

struct Lcg(u32);

impl Lcg {
    #[inline]
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }

    #[inline]
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % ((hi - lo + 1) as u32)) as i32
    }
}

struct Hash64(u64);

impl Hash64 {
    fn new() -> Self {
        Self(1_469_598_103_934_665_603)
    }

    #[inline]
    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(1_099_511_628_211);
        }
    }

    #[inline]
    fn i64(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }
}

/// Preloaded memory-resident `game-tree` payload for Slice 3 parity & benchmark workloads.
pub struct Slice3GameData {
    pub attr_map: AttributeMap,
    pub height_map: Vec<i8>,
    pub item_bin_enc: Vec<u8>,
    pub strdef_enc: Vec<u8>,
    pub language: LanguageTable,
    pub lang_indices: Vec<usize>,
    pub npc_raw: Vec<u8>,
    pub npc_lines: Vec<Range<usize>>,
    pub npc_block_starts: Vec<usize>,
    pub levelitem_raw: Vec<u8>,
    pub inititem_raw: Vec<u8>,
    pub sancrate_raw: Vec<u8>,
    pub guilds: GuildNameTable,
}

impl Slice3GameData {
    /// Loads all Slice 3 real game-tree tables once before benchmarking.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let common = tree.join("Common");
        let run = tree.join("TMSRV").join("Run");

        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let (mut item_bin_enc, _) = encode_item_list_bin(&items, 0, true);
        item_bin_enc.truncate(MAX_ITEMLIST * ITEMLIST_RECORD_BYTES);

        let lang_raw = fs::read(run.join("Language.txt"))?;
        let language = LanguageTable::from_txt_bytes(&lang_raw);
        let (mut strdef_enc, _) = language.encode_strdef_bin();
        strdef_enc.truncate(MAX_STRING * LANG_ENTRY_LEN);
        let lang_indices = language.populated_indices();

        let attr_raw = fs::read(run.join("AttributeMap.dat"))?;
        if attr_raw.len() < 1024 * 1024 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short AttributeMap.dat"));
        }
        let attr_map = attribute_map_from_bytes(&attr_raw);

        let hm_raw = fs::read(run.join("heightmap.dat"))?;
        if hm_raw.len() < 4096 * 4096 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short heightmap.dat"));
        }
        let height_map: Vec<i8> = hm_raw.into_iter().map(|b| b as i8).collect();

        let npc_raw = fs::read(run.join("NPCGener.txt"))?;
        let mut npc_lines = Vec::with_capacity(130_000);
        let mut npc_block_starts = Vec::with_capacity(2048);
        let mut start = 0usize;
        for (i, &b) in npc_raw.iter().enumerate() {
            if b == b'\n' {
                if start < i && npc_raw[start] == b'#' {
                    npc_block_starts.push(npc_lines.len());
                }
                npc_lines.push(start..i);
                start = i + 1;
            }
        }
        if start < npc_raw.len() {
            if npc_raw[start] == b'#' {
                npc_block_starts.push(npc_lines.len());
            }
            npc_lines.push(start..npc_raw.len());
        }
        if npc_lines.len() < 10_000 || npc_block_starts.is_empty() || lang_indices.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "incomplete game-tree"));
        }

        let levelitem_raw = fs::read(run.join("LevelItem.txt"))?;
        let inititem_raw = fs::read(common.join("InitItem.csv"))?;
        let sancrate_raw = fs::read(common.join("Settings").join("SancRate.txt"))?;

        let mut guilds = GuildNameTable::new();
        for g in 1..=64usize {
            let name = format!("Guild_{g:03}");
            guilds.set_server_guild_name(0, 0, g, name.as_bytes());
        }

        Ok(Self {
            attr_map,
            height_map,
            item_bin_enc,
            strdef_enc,
            language,
            lang_indices,
            npc_raw,
            npc_lines,
            npc_block_starts,
            levelitem_raw,
            inititem_raw,
            sancrate_raw,
            guilds,
        })
    }
}

fn hash_npc_entry(h: &mut Hash64, e: &NpcGenEntry) {
    h.i64(i64::from(e.mode));
    h.i64(i64::from(e.minute_generate));
    h.i64(i64::from(e.max_num_mob));
    h.i64(i64::from(e.min_group));
    h.i64(i64::from(e.max_group));
    h.i64(i64::from(e.formation));
    h.i64(i64::from(e.route_type));
    for k in 0..5 {
        h.i64(i64::from(e.segment_list_x[k]));
        h.i64(i64::from(e.segment_list_y[k]));
        h.i64(i64::from(e.segment_range[k]));
        h.i64(i64::from(e.segment_wait[k]));
        h.bytes(&e.segment_action[k]);
    }
    h.bytes(&e.leader_name);
    h.bytes(&e.follower_name);
}

fn hash_level_item_rules(h: &mut Hash64, raw: &[u8]) {
    let mut count = 0i64;
    for raw_line in raw.split(|&b| b == b'\n') {
        let line = trim_c_eol(raw_line);
        let mut i = 0usize;
        while i < line.len() && (line[i] == b' ' || line[i] == b'\t') {
            i += 1;
        }
        let p = &line[i..];
        if p.is_empty() || p[0] == b'#' {
            continue;
        }
        let mut toks = [&[][..]; 10];
        let mut n = 0usize;
        let mut rest = p;
        while n < 10 {
            let (t, nxt) = next_ws_token(rest);
            if t.is_empty() {
                break;
            }
            toks[n] = t;
            n += 1;
            rest = nxt;
        }
        if n < 4 {
            continue;
        }
        let cls = parse_c_int_bytes(toks[0]);
        let kind = parse_c_int_bytes(toks[1]);
        let lvl = parse_c_int_bytes(toks[2]);
        let iv0 = parse_c_int_bytes(toks[3]);
        if (0..=4).contains(&cls)
            && (0..=4).contains(&kind)
            && (0..400).contains(&lvl)
            && iv0 > 0
            && iv0 < MAX_ITEMLIST as i32
        {
            h.i64(i64::from(cls));
            h.i64(i64::from(kind));
            h.i64(i64::from(lvl));
            h.i64(i64::from(iv0));
            for slot in toks.iter().take(10).skip(4) {
                h.i64(if slot.is_empty() {
                    0
                } else {
                    i64::from(parse_c_int_bytes(slot))
                });
            }
            count += 1;
        }
    }
    h.i64(count);
}

fn run_slice3_seed(
    seed: u32,
    reps: usize,
    data: &Slice3GameData,
    use_soa: bool,
    item_buf: &mut [u8],
    str_buf: &mut [u8],
    hm: &mut HeightMap,
) -> u64 {
    let mut h = Hash64::new();
    let mut r = Lcg(seed.wrapping_mul(2_654_435_761).wrapping_add(31));
    let n_blocks = data.npc_block_starts.len() as i32;
    let n_langs = data.lang_indices.len() as i32;
    let mut gname = [0u8; 32];

    for _ in 0..reps {
        item_buf.copy_from_slice(&data.item_bin_enc);
        if use_soa {
            xor_bytes_simd(item_buf, 0x5A);
        } else {
            xor_bytes_scalar(item_buf, 0x5A);
        }
        let sum_items = if use_soa {
            get_sum2_simd(item_buf)
        } else {
            get_sum2(item_buf)
        };
        h.i64(i64::from(sum_items));
        let item_slot = r.range(0, 6499) as usize;
        h.bytes(&item_buf[item_slot * ITEMLIST_RECORD_BYTES..(item_slot + 1) * ITEMLIST_RECORD_BYTES]);

        str_buf.copy_from_slice(&data.strdef_enc);
        if use_soa {
            xor_bytes_simd(str_buf, 0x5A);
        } else {
            xor_bytes_scalar(str_buf, 0x5A);
        }
        let sum_str = if use_soa {
            get_sum_simd(str_buf)
        } else {
            get_sum(str_buf)
        };
        h.i64(i64::from(sum_str));

        for _ in 0..4 {
            let px = r.range(0, 4096 - 256);
            let py = r.range(0, 4096 - 256);
            hm.pos_x = px;
            hm.pos_y = py;
            let dst = hm.cells_mut();
            let px_u = px as usize;
            let py_u = py as usize;
            for y in 0..256usize {
                let src_off = (py_u + y) * 4096 + px_u;
                dst[y * 256..(y + 1) * 256].copy_from_slice(&data.height_map[src_off..src_off + 256]);
            }
            if use_soa {
                apply_attribute_soa(&data.attr_map, hm, 256);
            } else {
                apply_attribute_scalar(&data.attr_map, hm, 256);
            }
            let mut row_fold = 0u64;
            for &c in hm.cells().iter().step_by(17) {
                row_fold = row_fold.wrapping_mul(131) ^ u64::from(c as u8);
            }
            h.i64(row_fold as i64);
        }

        let blk_idx = r.range(0, n_blocks - 1) as usize;
        let line_start = data.npc_block_starts[blk_idx];
        let line_end = (line_start + 3000).min(data.npc_lines.len());
        let mut cur = NpcGenEntry::default();
        let mut active = false;
        for rng in &data.npc_lines[line_start..line_end] {
            let ln = &data.npc_raw[rng.clone()];
            if ln.is_empty() {
                continue;
            }
            if ln[0] == b'#' {
                if active {
                    hash_npc_entry(&mut h, &cur);
                }
                cur = NpcGenEntry::default();
                active = true;
            } else if active && ln[0] != b'\r' {
                if use_soa {
                    parse_npc_line_soa(&mut cur, ln);
                } else {
                    parse_npc_line_scalar(&mut cur, ln);
                }
            }
        }
        if active {
            hash_npc_entry(&mut h, &cur);
        }

        let sanc = SancRateConfig::from_bytes(&data.sancrate_raw);
        for row in &sanc.sanc_rate {
            for &val in row {
                h.i64(i64::from(val));
            }
        }

        for _ in 0..32 {
            let src = KKEYS[r.range(0, 5) as usize];
            let fk = get_first_key(src);
            h.bytes(&fk);
            let ka = get_kor_first(r.range(0, 65535));
            h.i64(i64::from(ka));
        }

        for _ in 0..32 {
            let gid = r.range(0, 4095) as u16;
            data.guilds.get_guild_name_into(0, gid, &mut gname);
            h.bytes(&gname[..20]);
        }

        let sl_buf = ServerListTable::encode_slot(b"127.0.0.1");
        h.bytes(&sl_buf);

        for entry in parse_init_item_csv(&data.inititem_raw) {
            h.i64(i64::from(entry.index));
            h.i64(i64::from(entry.pos_x));
            h.i64(i64::from(entry.pos_y));
            h.i64(i64::from(entry.rotate));
        }

        hash_level_item_rules(&mut h, &data.levelitem_raw);

        for _ in 0..16 {
            let lidx = data.lang_indices[r.range(0, n_langs - 1) as usize];
            h.bytes(data.language.get_raw(lidx as i32).unwrap_or(&[]));
        }
    }
    h.0
}

/// Runs `seeds` Slice 3 deterministic workloads (`use_soa` toggles SIMD/row-banded/fast paths).
#[must_use]
pub fn run_workload_slice3(seeds: u32, reps: usize, data: &Slice3GameData, use_soa: bool) -> (Vec<u64>, u64) {
    let mut item_buf = vec![0u8; data.item_bin_enc.len()];
    let mut str_buf = vec![0u8; data.strdef_enc.len()];
    let mut hm = HeightMap::new(0, 0, 256, 256);
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined = 14_695_981_039_346_656_037u64;
    for seed in 0..seeds {
        let d = run_slice3_seed(seed, reps, data, use_soa, &mut item_buf, &mut str_buf, &mut hm);
        combined ^= d;
        combined = combined.wrapping_mul(1_099_511_628_211);
        digests.push(d);
    }
    (digests, combined)
}
