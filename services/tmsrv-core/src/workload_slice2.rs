//! Deterministic Slice 2 (`BaseItem` + `BASE_GetCurrentScore`) benchmark & differential parity harness.

use std::fs;
use std::path::{Path, PathBuf};

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item, Score};
use dbsrv_core::protocol::{MOB_SIZE, MOBEXTRA_SIZE};

use crate::items::ability::{
    get_bonus_item_ability, get_bonus_item_ability_nosanc, get_item_ability, get_item_ability_nosanc,
    get_item_ability_nosanc_soa, get_item_ability_soa, get_static_item_ability, get_static_item_ability_soa,
};
use crate::items::equip::can_equip;
use crate::items::inventory::{can_cargo, can_carry};
use crate::items::sanc::{
    get_growth_rate, get_item_gem, get_item_sanc, get_item_sanc_success, get_success_rate, set_item_sanc,
};
use crate::items::stack::{get_item_amount, set_item_amount};
use crate::items::visual::{visual_anct_code, visual_item_code, write_item_code_buf};
use crate::items::{get_item_guild, get_item_index, need_log};
use crate::scores::bonus_points::{get_bonus_score_point, get_bonus_skill_point, get_hp_mp};
use crate::scores::current_score::{get_current_score, get_current_score_soa};
use crate::scores::{get_max_ability, get_mob_ability, get_mob_checksum};
use crate::strings::EnglishTable;
use crate::tables::effects::{
    EF_AC, EF_ATTSPEED, EF_CLASS, EF_CON, EF_CRITICAL, EF_DAMAGE, EF_DEX, EF_HP, EF_INT, EF_MAGIC, EF_MP, EF_RANGE,
    EF_RUNSPEED, EF_SANC, EF_STR, EffectTable,
};
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{CARGOGRIDY, MAX_AFFECT, MAX_CARGO, MAX_CLEVEL, MAX_EQUIP, MAX_LEVEL};

const EFFS: [u8; 52] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 26, 27, 28, 42, 43, 44, 45, 46, 47, 48, 50, 53, 54, 59, 60, 61, 62, 63, 66, 67,
    68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125,
];

const ABILITY_TYPES: [u8; 16] = [
    EF_DAMAGE,
    EF_AC,
    EF_HP,
    EF_MP,
    EF_STR,
    EF_INT,
    EF_DEX,
    EF_CON,
    EF_CRITICAL,
    EF_ATTSPEED,
    EF_RANGE,
    EF_RUNSPEED,
    EF_MAGIC,
    EF_RANGE,
    EF_SANC,
    EF_CLASS,
];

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
    #[inline]
    fn new() -> Self {
        Self(1_469_598_103_934_665_603)
    }

    #[inline]
    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
        }
    }

    #[inline]
    fn i64(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }
}

/// Loaded real `ItemList`, `SpellTable`, and `Mob` templates from a `global_server_data.py` tree.
pub struct Slice2GameData {
    pub items: ItemList,
    pub populated_items: Vec<i16>,
    pub spells: SpellTable,
    pub mobs: Vec<Mob>,
}

fn read_mob_file(path: &Path, english: &EnglishTable) -> Mob {
    let raw = fs::read(path).expect("read mob file");
    let mut padded = [0u8; MOB_SIZE];
    let n = raw.len().min(MOB_SIZE);
    padded[..n].copy_from_slice(&raw[..n]);
    let mut mob = decode_mob(&padded);
    mob.mob_name[15] = 0;
    english.translate_in_place(&mut mob.mob_name);
    mob.base_score = mob.current_score;
    mob
}

fn read_mob_dir(dir: &Path, english: &EnglishTable, out: &mut Vec<Mob>) {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .expect("read mob dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    for p in paths {
        out.push(read_mob_file(&p, english));
    }
}

impl Slice2GameData {
    /// Loads `Common/{SkillData.csv,ItemEffect.h,itemlist.csv,extraitem.csv}` and all real mobs.
    pub fn load_game_tree(tree: &Path) -> std::io::Result<Self> {
        let common = tree.join("Common");
        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let eff_text = fs::read_to_string(common.join("ItemEffect.h"))?;
        let effects = EffectTable::parse_header(&eff_text);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let populated_items = items.populated_indices();

        let english = EnglishTable::new();
        let mut mobs = Vec::new();
        let dbsrv_mob = tree.join("DBSRV").join("Run").join("BaseMob");
        for cls in ["TK", "FM", "BM", "HT"] {
            mobs.push(read_mob_file(&dbsrv_mob.join(cls), &english));
        }
        let tmsrv_run = tree.join("TMSRV").join("Run");
        read_mob_dir(&tmsrv_run.join("BaseSummon"), &english, &mut mobs);
        read_mob_dir(&tmsrv_run.join("npc"), &english, &mut mobs);

        Ok(Self {
            items,
            populated_items,
            spells,
            mobs,
        })
    }
}

fn make_item_instance(r: &mut Lcg, index: i16) -> Item {
    let mut it = Item { index, ..Item::empty() };
    for e in 0..3 {
        it.effects[e].effect = EFFS[r.range(0, (EFFS.len() - 1) as i32) as usize];
        it.effects[e].value = r.range(0, 255) as u8;
    }
    if (2360..2390).contains(&index) {
        it.effects[1].effect = r.range(0, 119) as u8;
    }
    it
}

fn make_extra(r: &mut Lcg) -> MobExtra {
    let mut buf = [0u8; MOBEXTRA_SIZE];
    for slot in &mut buf {
        *slot = r.range(0, 3) as u8;
    }
    let mut extra = decode_mob_extra(&buf);
    extra.class_master = r.range(0, 5) as i16;
    extra.citizen = r.range(0, 5) as i8;
    extra.fame = r.range(0, 100_000);
    extra.soul = r.range(0, 9) as i8;
    extra.mortal_face = r.range(0, 30) as i16;
    extra.celestial_levels[0] = r.range(0, MAX_LEVEL) as i16;
    extra.celestial_levels[1] = r.range(0, MAX_CLEVEL) as i16;
    extra.celestial_levels[2] = r.range(0, MAX_CLEVEL) as i16;
    extra
}

fn hash_score(h: &mut Hash64, s: &Score) {
    for v in [
        i64::from(s.level),
        i64::from(s.ac),
        i64::from(s.damage),
        i64::from(s.merchant),
        i64::from(s.attack_run),
        i64::from(s.direction),
        i64::from(s.chaos_rate),
        i64::from(s.max_hp),
        i64::from(s.max_mp),
        i64::from(s.hp),
        i64::from(s.mp),
        i64::from(s.str_stat),
        i64::from(s.int_stat),
        i64::from(s.dex_stat),
        i64::from(s.con_stat),
    ] {
        h.i64(v);
    }
    for &sp in &s.special {
        h.i64(i64::from(sp));
    }
}

fn run_slice2_seed(seed: u32, ops: usize, data: &Slice2GameData, use_soa: bool, cargo: &mut [Item; MAX_CARGO]) -> u64 {
    let mut h = Hash64::new();
    let mut r = Lcg(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
    let n_items = data.populated_items.len() as i32;
    let n_mobs = data.mobs.len() as i32;
    cargo.fill(Item::empty());
    for slot in cargo.iter_mut() {
        if r.range(0, 2) != 0 {
            let idx = data.populated_items[r.range(0, n_items - 1) as usize];
            *slot = make_item_instance(&mut r, idx);
        }
    }
    let mut code = [0u8; 256];
    let mut aff = [Affect::default(); MAX_AFFECT];

    for _ in 0..ops {
        for _ in 0..4 {
            let idx = data.populated_items[r.range(0, n_items - 1) as usize];
            let it = make_item_instance(&mut r, idx);
            for t in ABILITY_TYPES {
                if use_soa {
                    h.i64(i64::from(get_item_ability_soa(&it, t, &data.items)));
                    h.i64(i64::from(get_item_ability_nosanc_soa(&it, t, &data.items)));
                    h.i64(i64::from(get_static_item_ability_soa(&it, t, &data.items)));
                } else {
                    h.i64(i64::from(get_item_ability(&it, t, &data.items)));
                    h.i64(i64::from(get_item_ability_nosanc(&it, t, &data.items)));
                    h.i64(i64::from(get_static_item_ability(&it, t, &data.items)));
                }
                h.i64(i64::from(get_bonus_item_ability(&it, t, &data.items)));
                h.i64(i64::from(get_bonus_item_ability_nosanc(&it, t)));
            }
            h.i64(i64::from(get_item_sanc(&it)));
            h.i64(i64::from(get_item_sanc_success(&it)));
            h.i64(i64::from(get_item_gem(&it)));
            h.i64(i64::from(get_growth_rate(&it)));
            h.i64(i64::from(get_item_amount(&it)));
            let ori = r.range(0, 2);
            h.i64(i64::from(get_success_rate(&it, ori)));
            let money = r.range(0, 2_000_000_000);
            h.i64(i64::from(need_log(&it, money, &data.items)));
            h.i64(i64::from(get_item_guild(&it)));
            h.i64(i64::from(get_item_index(&it)));
            let mnt = r.range(0, 1);
            h.i64(i64::from(visual_item_code(&it, mnt)));
            h.i64(i64::from(visual_anct_code(&it)));
            write_item_code_buf(&it, &data.items, &mut code);
            h.bytes(&code);

            let mut mod_it = it;
            let amt = r.range(0, 200);
            set_item_amount(&mut mod_it, amt);
            let sanc = r.range(0, 15);
            let suc = r.range(0, 255);
            h.i64(i64::from(set_item_sanc(&mut mod_it, sanc, suc)));
            h.bytes(&mod_it.to_bits().to_le_bytes());
        }

        let mut m = data.mobs[r.range(0, n_mobs - 1) as usize].clone();
        let e = make_extra(&mut r);
        let eq_idx = data.populated_items[r.range(0, n_items - 1) as usize];
        let eq_it = make_item_instance(&mut r, eq_idx);
        let base_eq = m.equip;
        let face0 = i32::from(base_eq[0].index);
        let soul_lim = (m.learned_skill[0] & 0x4000_0000) != 0;
        for pos in 0..MAX_EQUIP {
            h.i64(i64::from(can_equip(
                &eq_it,
                &m.current_score,
                pos as i32,
                face0,
                &base_eq,
                face0,
                soul_lim,
                &data.items,
            )));
        }
        let (dx1, dy1) = (r.range(0, 8), r.range(0, 8));
        match can_carry(&eq_it, &m.carry, dx1, dy1, &data.items) {
            Ok(()) => {
                h.i64(1);
                h.i64(0);
            }
            Err(err) => {
                h.i64(0);
                h.i64(i64::from(err));
            }
        }
        let (dx2, dy2) = (r.range(0, 8), r.range(0, (CARGOGRIDY - 1) as i32));
        h.i64(i64::from(can_cargo(&eq_it, cargo, dx2, dy2, &data.items)));

        h.i64(i64::from(get_bonus_skill_point(&mut m, &e, &data.spells)));
        h.i64(i64::from(get_bonus_score_point(&mut m, &e)));
        h.i64(i64::from(get_hp_mp(&mut m, &e)));
        h.i64(i64::from(get_mob_checksum(&mut m)));
        for t in [EF_DAMAGE, EF_AC, EF_HP, EF_MP, EF_ATTSPEED, EF_MAGIC] {
            h.i64(i64::from(get_mob_ability(&m, t, &data.items)));
            h.i64(i64::from(get_max_ability(&m, t, &data.items)));
        }

        aff.fill(Affect::default());
        for a in &mut aff {
            if r.range(0, 2) == 0 {
                a.kind = r.range(1, 60) as u8;
                a.level = r.range(0, 255) as u8;
                a.value = r.range(0, 400) as u16;
                a.time = r.range(0, 10_000) as u32;
            }
        }
        let is_summon = r.range(0, 1) != 0;
        let out = if use_soa {
            get_current_score_soa(&mut m, &aff, &e, is_summon, &data.items)
        } else {
            get_current_score(&mut m, &aff, &e, is_summon, &data.items)
        };
        hash_score(&mut h, &m.current_score);
        for v in [
            out.exp_bonus,
            out.force_mob_damage,
            out.accuracy,
            out.abs_hp,
            out.force_damage,
        ] {
            h.i64(i64::from(v));
        }
    }
    h.0
}

/// Runs Slice 2 (`safe_rust` or `soa_simd`) workload across `0..seeds` and returns `(digests, combined)`.
#[must_use]
pub fn run_workload_slice2(seeds: u32, ops: usize, data: &Slice2GameData, use_soa: bool) -> (Vec<u64>, u64) {
    let mut digests = Vec::with_capacity(seeds as usize);
    let mut combined: u64 = 14_695_981_039_346_656_037;
    let mut cargo = [Item::empty(); MAX_CARGO];
    for s in 0..seeds {
        let d = run_slice2_seed(s, ops, data, use_soa, &mut cargo);
        combined ^= d;
        combined = combined.wrapping_mul(1_099_511_628_211);
        digests.push(d);
    }
    (digests, combined)
}
